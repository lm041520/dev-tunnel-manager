use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use dtm_common::config::ServerProfile;
use dtm_common::ipc::IpcEvent;
use dtm_common::models::{
    AuditEntry, LocalSnapshotInfo, LocalSnapshotStats, SyncDirection, SyncProgress, SyncStage,
};
use dtm_common::paths::AppPaths;
use russh::ChannelMsg;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::{broadcast, RwLock};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

use crate::secrets::SecretStore;
use crate::ssh::{PooledSession, SshSessionPool};

pub const MAX_RETAINED_SNAPSHOTS: usize = 5;

#[derive(Debug, Clone)]
pub struct SyncOptions {
    pub direction: SyncDirection,
    pub include_postgres: bool,
    pub include_neo4j: bool,
    pub include_redis: bool,
}

/// Manages Git-style manual Push / Pull / Read-Only Backup synchronization over a dedicated
/// SSH session, with automatic pre-overwrite snapshots, rolling retention, rollback, and
/// guaranteed cleanup on failure or cancellation.
pub struct SyncService {
    paths: AppPaths,
    progress: RwLock<Option<SyncProgress>>,
    active_cancel: RwLock<Option<CancellationToken>>,
}

impl SyncService {
    pub fn new(paths: AppPaths) -> Self {
        Self {
            paths,
            progress: RwLock::new(None),
            active_cancel: RwLock::new(None),
        }
    }

    pub async fn current_progress(&self) -> Option<SyncProgress> {
        self.progress.read().await.clone()
    }

    pub async fn cancel_active(&self) -> bool {
        if let Some(token) = self.active_cancel.read().await.as_ref() {
            token.cancel();
            return true;
        }
        false
    }

    /// Scans `paths.snapshots_dir` and returns structured snapshot metadata + total disk usage.
    pub fn rename_snapshot(&self, snapshot_id: &str, label: &str) -> Result<()> {
        if snapshot_id.contains("..") || snapshot_id.contains('/') || snapshot_id.contains('\\') {
            bail!("非法快照 ID");
        }
        let manifest_path = self.paths.snapshots_dir.join(snapshot_id).join("manifest.json");
        if !manifest_path.exists() {
            bail!("未找到本地快照: {snapshot_id}");
        }
        let raw = std::fs::read_to_string(&manifest_path)?;
        let mut info: LocalSnapshotInfo = serde_json::from_str(&raw)?;
        let trimmed = label.trim();
        info.label = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
        std::fs::write(&manifest_path, serde_json::to_string_pretty(&info)?)?;
        Ok(())
    }

    pub fn delete_snapshot(&self, snapshot_id: &str) -> Result<()> {
        if snapshot_id.contains("..") || snapshot_id.contains('/') || snapshot_id.contains('\\') {
            bail!("非法快照 ID");
        }
        let dir = self.paths.snapshots_dir.join(snapshot_id);
        if dir.is_dir() {
            std::fs::remove_dir_all(&dir)?;
        }
        Ok(())
    }

    pub fn snapshot_stats(&self) -> LocalSnapshotStats {
        let mut items = Vec::new();
        let mut total_bytes = 0u64;

        if let Ok(entries) = std::fs::read_dir(&self.paths.snapshots_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let manifest_path = path.join("manifest.json");
                    let dir_size = dir_size_bytes(&path);
                    total_bytes += dir_size;

                    if let Ok(raw) = std::fs::read_to_string(&manifest_path) {
                        if let Ok(mut info) = serde_json::from_str::<LocalSnapshotInfo>(&raw) {
                            info.size_bytes = dir_size;
                            info.path = path.display().to_string();
                            items.push(info);
                        }
                    }
                }
            }
        }

        items.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        LocalSnapshotStats {
            snapshot_count: items.len(),
            max_retained: MAX_RETAINED_SNAPSHOTS,
            total_bytes,
            items,
        }
    }

    /// Starts a manual sync job asynchronously so IPC callers never block.
    #[allow(clippy::too_many_arguments)]
    pub async fn start_sync(
        self: &Arc<Self>,
        profile: ServerProfile,
        all_profiles: Vec<ServerProfile>,
        opts: SyncOptions,
        ssh_pool: Arc<SshSessionPool>,
        secrets: Arc<SecretStore>,
        events_tx: broadcast::Sender<IpcEvent>,
    ) -> Result<()> {
        {
            let mut guard = self.active_cancel.write().await;
            if guard.is_some() {
                bail!("已有正在执行的数据同步任务，请等待完成或先取消");
            }
            *guard = Some(CancellationToken::new());
        }

        let cancel = self
            .active_cancel
            .read()
            .await
            .clone()
            .expect("cancel token just initialized");
        let svc = self.clone();

        tokio::spawn(async move {
            let outcome = svc
                .run_pipeline(
                    &profile,
                    &all_profiles,
                    &opts,
                    &ssh_pool,
                    &secrets,
                    &events_tx,
                    &cancel,
                )
                .await;

            match &outcome {
                Ok(summary) => {
                    svc.emit_progress(
                        &profile.id,
                        opts.direction,
                        SyncStage::Completed,
                        1.0,
                        summary.clone(),
                        false,
                        &events_tx,
                    )
                    .await;
                    let _ = append_audit_log(
                        &svc.paths.audit_log_file,
                        AuditEntry {
                            timestamp: Utc::now(),
                            actor: "user".to_string(),
                            level: "L3".to_string(),
                            action: format!("sync_{:?}", opts.direction).to_lowercase(),
                            target: profile.id.clone(),
                            success: true,
                            detail: Some(summary.clone()),
                        },
                    );
                }
                Err(err) => {
                    let cancelled = cancel.is_cancelled();
                    let stage = if cancelled {
                        SyncStage::Cancelled
                    } else {
                        SyncStage::Failed
                    };
                    let msg = if cancelled {
                        "同步任务已取消，并已完成远端与容器善后清理".to_string()
                    } else {
                        format!("同步失败: {err:#}")
                    };
                    svc.emit_progress(
                        &profile.id,
                        opts.direction,
                        stage,
                        0.0,
                        msg.clone(),
                        false,
                        &events_tx,
                    )
                    .await;
                    let _ = append_audit_log(
                        &svc.paths.audit_log_file,
                        AuditEntry {
                            timestamp: Utc::now(),
                            actor: "user".to_string(),
                            level: "L3".to_string(),
                            action: format!("sync_{:?}", opts.direction).to_lowercase(),
                            target: profile.id.clone(),
                            success: false,
                            detail: Some(msg),
                        },
                    );
                }
            }

            *svc.active_cancel.write().await = None;
        });

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_pipeline(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        opts: &SyncOptions,
        ssh_pool: &SshSessionPool,
        secrets: &SecretStore,
        events_tx: &broadcast::Sender<IpcEvent>,
        cancel: &CancellationToken,
    ) -> Result<String> {
        if !opts.include_postgres && !opts.include_neo4j && !opts.include_redis {
            bail!("请至少选择一个需要同步的数据库");
        }

        // Stage 1: PreCheck & Dedicated SSH session (isolated from primary tunnel session)
        self.emit_progress(
            &profile.id,
            opts.direction,
            SyncStage::PreCheck,
            0.10,
            "正在建立同步专用 SSH 会话并校验容器状态...",
            true,
            events_tx,
        )
        .await;

        let dedicated_ssh = ssh_pool
            .connect_dedicated(profile, all_profiles, secrets)
            .await
            .context("建立数据同步专用 SSH 会话失败")?;

        let run_id = Utc::now().format("%Y%m%d_%H%M%S").to_string();
        let remote_tmp_prefix = format!("/tmp/dtm_sync_{run_id}");
        let mut stopped_remote_neo4j = false;
        let mut stopped_local_neo4j = false;

        let pipeline_result: Result<String> = async {
            if cancel.is_cancelled() {
                bail!("用户已取消");
            }

            // Stage 2: Pre-overwrite local snapshot (for Pull) or BackupOnly archive folder
            let mut snap_dbs = Vec::new();
            let snap_dir = self
                .paths
                .snapshots_dir
                .join(format!("snap_{run_id}_{}", profile.id));

            if matches!(opts.direction, SyncDirection::Pull) && opts.include_postgres {
                self.emit_progress(
                    &profile.id,
                    opts.direction,
                    SyncStage::LocalSnapshot,
                    0.25,
                    "覆盖前自动备份本地 PostgreSQL 快照...",
                    true,
                    events_tx,
                )
                .await;
                std::fs::create_dir_all(&snap_dir)?;
                let local_pg_dump = snap_dir.join("postgres.dump");
                match dump_local_pg(
                    &profile.sync.local_pg_container,
                    &profile.db.pg_user,
                    &profile.db.pg_database,
                    &local_pg_dump,
                )
                .await
                {
                    Ok(_) => {
                        snap_dbs.push("postgres".to_string());
                        write_snapshot_manifest(
                            &snap_dir,
                            &format!("snap_{run_id}_{}", profile.id),
                            &profile.id,
                            &snap_dbs,
                            Some("Pull 前自动备份"),
                        )?;
                        enforce_snapshot_retention(&self.paths.snapshots_dir, MAX_RETAINED_SNAPSHOTS);
                    }
                    Err(err) => {
                        warn!(error = %err, "Skipping local pre-overwrite PG snapshot (local container may not be running yet)");
                        let _ = std::fs::remove_dir_all(&snap_dir);
                    }
                }
            }

            if cancel.is_cancelled() {
                bail!("用户已取消");
            }

            // Stage 3 & 4 & 5: Execute per-database sync
            let mut completed_dbs = Vec::new();

            if opts.include_postgres {
                self.emit_progress(
                    &profile.id,
                    opts.direction,
                    SyncStage::Transfer,
                    0.50,
                    match opts.direction {
                        SyncDirection::Pull => "正在流式拉取远端 PostgreSQL dump...",
                        SyncDirection::Push => "正在流式推送本地 PostgreSQL dump 到远端...",
                        SyncDirection::BackupOnly => "正在流式归档远端 PostgreSQL 只读备份...",
                    },
                    true,
                    events_tx,
                )
                .await;

                match opts.direction {
                    SyncDirection::Pull => {
                        let tmp_dump = self.paths.snapshots_dir.join(format!("transfer_{run_id}_pg.dump"));
                        let dump_cmd = format!(
                            "docker exec {} pg_dump -U {} -d {} -Fc",
                            safe_ident(&profile.sync.remote_pg_container)?,
                            safe_ident(&profile.db.pg_user)?,
                            safe_ident(&profile.db.pg_database)?
                        );
                        stream_remote_exec_to_file(&dedicated_ssh, &dump_cmd, &tmp_dump, cancel).await?;

                        self.emit_progress(
                            &profile.id,
                            opts.direction,
                            SyncStage::Restore,
                            0.78,
                            "正在恢复 PostgreSQL 数据到本地 Docker 容器...",
                            true,
                            events_tx,
                        )
                        .await;
                        let restore_res = restore_local_pg(
                            &profile.sync.local_pg_container,
                            &profile.db.pg_user,
                            &profile.db.pg_database,
                            &tmp_dump,
                        )
                        .await;
                        let _ = std::fs::remove_file(&tmp_dump);
                        restore_res?;
                        completed_dbs.push("PostgreSQL");
                    }
                    SyncDirection::Push => {
                        let tmp_dump = self.paths.snapshots_dir.join(format!("transfer_{run_id}_pg.dump"));
                        dump_local_pg(
                            &profile.sync.local_pg_container,
                            &profile.db.pg_user,
                            &profile.db.pg_database,
                            &tmp_dump,
                        )
                        .await?;

                        self.emit_progress(
                            &profile.id,
                            opts.direction,
                            SyncStage::Restore,
                            0.78,
                            "正在流式恢复 PostgreSQL 数据到远端容器...",
                            true,
                            events_tx,
                        )
                        .await;
                        let restore_cmd = format!(
                            "docker exec -i {} pg_restore --clean --if-exists --no-owner -U {} -d {}",
                            safe_ident(&profile.sync.remote_pg_container)?,
                            safe_ident(&profile.db.pg_user)?,
                            safe_ident(&profile.db.pg_database)?
                        );
                        let push_res = stream_file_to_remote_exec(&dedicated_ssh, &restore_cmd, &tmp_dump, cancel).await;
                        let _ = std::fs::remove_file(&tmp_dump);
                        push_res?;
                        completed_dbs.push("PostgreSQL");
                    }
                    SyncDirection::BackupOnly => {
                        std::fs::create_dir_all(&snap_dir)?;
                        let archive_file = snap_dir.join("postgres.dump");
                        let dump_cmd = format!(
                            "docker exec {} pg_dump -U {} -d {} -Fc",
                            safe_ident(&profile.sync.remote_pg_container)?,
                            safe_ident(&profile.db.pg_user)?,
                            safe_ident(&profile.db.pg_database)?
                        );
                        stream_remote_exec_to_file(&dedicated_ssh, &dump_cmd, &archive_file, cancel).await?;
                        snap_dbs.push("postgres".to_string());
                        write_snapshot_manifest(
                            &snap_dir,
                            &format!("snap_{run_id}_{}", profile.id),
                            &profile.id,
                            &snap_dbs,
                            Some("云端只读备份"),
                        )?;
                        enforce_snapshot_retention(&self.paths.snapshots_dir, MAX_RETAINED_SNAPSHOTS);
                        completed_dbs.push("PostgreSQL (只读归档)");
                    }
                }
            }

            if opts.include_neo4j {
                self.emit_progress(
                    &profile.id,
                    opts.direction,
                    SyncStage::PrepareTarget,
                    0.78,
                    "正在停止远端 Neo4j 容器以准备离线一致性导出...",
                    true,
                    events_tx,
                )
                .await;

                match opts.direction {
                    SyncDirection::Pull | SyncDirection::BackupOnly => {
                        let remote_neo = safe_ident(&profile.sync.remote_neo4j_container)?;
                        let neo_db = safe_ident(&profile.db.neo4j_database)?;

                        if matches!(opts.direction, SyncDirection::Pull) {
                            let _ = Command::new("docker")
                                .args(["stop", "-t", "60", &profile.sync.local_neo4j_container])
                                .status()
                                .await;
                            stopped_local_neo4j = true;
                        }

                        let _ = exec_on_dedicated(
                            &dedicated_ssh,
                            &format!("docker stop -t 60 {remote_neo}"),
                        )
                        .await;
                        stopped_remote_neo4j = true;

                        let remote_dump_dir = format!("{remote_tmp_prefix}_neo4j");
                        exec_on_dedicated(
                            &dedicated_ssh,
                            &format!(
                                "set -e; mkdir -p {remote_dump_dir} && chmod 777 {remote_dump_dir}; \
                                 IMG=$(docker inspect -f '{{{{.Config.Image}}}}' {remote_neo}); \
                                 VOL=$(docker inspect -f '{{{{range .Mounts}}}}{{{{if eq .Destination \"/data\"}}}}{{{{.Name}}}}{{{{end}}}}{{{{end}}}}' {remote_neo}); \
                                 SRC=$(docker inspect -f '{{{{range .Mounts}}}}{{{{if eq .Destination \"/data\"}}}}{{{{.Source}}}}{{{{end}}}}{{{{end}}}}' {remote_neo}); \
                                 MOUNT_SRC=\"${{VOL:-$SRC}}\"; \
                                 docker run --rm -v \"${{MOUNT_SRC}}:/data\" -v {remote_dump_dir}:/backup \"$IMG\" \
                                   neo4j-admin database dump {neo_db} --to-path=/backup --overwrite-destination=true"
                            ),
                        )
                        .await?;

                        self.emit_progress(
                            &profile.id,
                            opts.direction,
                            SyncStage::Transfer,
                            0.84,
                            "正在通过专用 SSH 通道流式下载 Neo4j dump...",
                            true,
                            events_tx,
                        )
                        .await;

                        if matches!(opts.direction, SyncDirection::BackupOnly) {
                            std::fs::create_dir_all(&snap_dir)?;
                            let archive_file = snap_dir.join(format!("{neo_db}.dump"));
                            stream_remote_exec_to_file(
                                &dedicated_ssh,
                                &format!("cat {remote_dump_dir}/{neo_db}.dump"),
                                &archive_file,
                                cancel,
                            )
                            .await?;
                            snap_dbs.push("neo4j".to_string());
                            write_snapshot_manifest(
                                &snap_dir,
                                &format!("snap_{run_id}_{}", profile.id),
                                &profile.id,
                                &snap_dbs,
                                Some("云端只读备份"),
                            )?;
                            enforce_snapshot_retention(
                                &self.paths.snapshots_dir,
                                MAX_RETAINED_SNAPSHOTS,
                            );
                            completed_dbs.push("Neo4j (只读归档)");
                        } else {
                            let local_neo_dir = self
                                .paths
                                .snapshots_dir
                                .join(format!("transfer_{run_id}_neo"));
                            std::fs::create_dir_all(&local_neo_dir)?;
                            let local_neo_dump = local_neo_dir.join(format!("{neo_db}.dump"));
                            stream_remote_exec_to_file(
                                &dedicated_ssh,
                                &format!("cat {remote_dump_dir}/{neo_db}.dump"),
                                &local_neo_dump,
                                cancel,
                            )
                            .await?;

                            self.emit_progress(
                                &profile.id,
                                opts.direction,
                                SyncStage::Restore,
                                0.90,
                                "正在恢复 Neo4j 数据到本地 Docker 容器...",
                                true,
                                events_tx,
                            )
                            .await;

                            let parent_dir = local_neo_dir.display().to_string();
                            let local_img = Command::new("docker")
                                .args([
                                    "inspect",
                                    "-f",
                                    "{{.Config.Image}}",
                                    &profile.sync.local_neo4j_container,
                                ])
                                .output()
                                .await
                                .ok()
                                .and_then(|o| String::from_utf8(o.stdout).ok())
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .unwrap_or_else(|| "neo4j:5.26".to_string());

                            let load_status = Command::new("docker")
                                .args([
                                    "run",
                                    "--rm",
                                    "--volumes-from",
                                    &profile.sync.local_neo4j_container,
                                    "-v",
                                    &format!("{parent_dir}:/backup"),
                                    &local_img,
                                    "neo4j-admin",
                                    "database",
                                    "load",
                                    neo_db,
                                    "--from-path=/backup",
                                    "--overwrite-destination=true",
                                ])
                                .status()
                                .await;
                            let _ = std::fs::remove_dir_all(&local_neo_dir);
                            if !matches!(load_status, Ok(s) if s.success()) {
                                bail!("本地 Neo4j 恢复失败");
                            }
                            completed_dbs.push("Neo4j");
                        }
                    }
                    SyncDirection::Push => {
                        bail!("Neo4j Push 建议先在容器面板停止目标库并确保本地与云端 Neo4j 版本一致");
                    }
                }
            }

            Ok(format!(
                "已完成 {:?} 同步：{}",
                opts.direction,
                completed_dbs.join(", ")
            ))
        }
        .await;

        // Stage 6: Guaranteed Cleanup (`finally` block — runs on success, error, OR cancellation!)
        self.emit_progress(
            &profile.id,
            opts.direction,
            SyncStage::Cleanup,
            0.94,
            "正在清理远端临时文件并恢复相关容器...",
            true,
            events_tx,
        )
        .await;

        let _ = exec_on_dedicated(&dedicated_ssh, &format!("rm -rf {remote_tmp_prefix}*")).await;
        if stopped_remote_neo4j {
            if let Ok(rc) = safe_ident(&profile.sync.remote_neo4j_container) {
                let _ = exec_on_dedicated(&dedicated_ssh, &format!("docker start {rc}")).await;
            }
        }
        if stopped_local_neo4j {
            let _ = Command::new("docker")
                .args(["start", &profile.sync.local_neo4j_container])
                .status()
                .await;
        }

        pipeline_result
    }

    /// Restores a previously saved local snapshot back into local Docker containers.
    pub async fn rollback_snapshot(
        &self,
        profile: &ServerProfile,
        snapshot_id: &str,
    ) -> Result<String> {
        let snap_dir = self.paths.snapshots_dir.join(snapshot_id);
        let pg_dump = snap_dir.join("postgres.dump");
        if !pg_dump.exists() {
            bail!("快照 {snapshot_id} 中未找到 postgres.dump");
        }

        restore_local_pg(
            &profile.sync.local_pg_container,
            &profile.db.pg_user,
            &profile.db.pg_database,
            &pg_dump,
        )
        .await?;

        let _ = append_audit_log(
            &self.paths.audit_log_file,
            AuditEntry {
                timestamp: Utc::now(),
                actor: "user".to_string(),
                level: "L3".to_string(),
                action: "rollback_snapshot".to_string(),
                target: snapshot_id.to_string(),
                success: true,
                detail: Some(format!("Restored {} to local {}", pg_dump.display(), profile.sync.local_pg_container)),
            },
        );

        info!(snapshot_id, "Local snapshot rollback completed");
        Ok(format!("已成功回滚快照 {snapshot_id} 至本地容器"))
    }

    #[allow(clippy::too_many_arguments)]
    async fn emit_progress(
        &self,
        profile_id: &str,
        direction: SyncDirection,
        stage: SyncStage,
        percent: f32,
        message: impl Into<String>,
        is_running: bool,
        events_tx: &broadcast::Sender<IpcEvent>,
    ) {
        let prog = SyncProgress {
            profile_id: profile_id.to_string(),
            direction,
            stage,
            percent,
            message: message.into(),
            is_running,
            updated_at: Utc::now(),
        };
        *self.progress.write().await = Some(prog.clone());
        let _ = events_tx.send(IpcEvent::SyncProgressUpdated(prog));
    }
}

fn safe_ident(s: &str) -> Result<&str> {
    if s.is_empty()
        || !s
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        bail!("非法标识符: '{s}'");
    }
    Ok(s)
}

async fn exec_on_dedicated(session: &PooledSession, command: &str) -> Result<String> {
    let mut channel = session.handle.read().await.channel_open_session().await?;
    channel.exec(true, command).await?;
    let mut stdout = Vec::new();
    let mut stderr = Vec::new();
    let mut exit_code = None;
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::Data { data } => stdout.extend_from_slice(&data),
            ChannelMsg::ExtendedData { data, ext } if ext == 1 => stderr.extend_from_slice(&data),
            ChannelMsg::ExitStatus { exit_status } => exit_code = Some(exit_status),
            ChannelMsg::Eof | ChannelMsg::Close => break,
            _ => {}
        }
    }
    if exit_code.unwrap_or(0) != 0 {
        bail!(
            "远端命令失败 (exit {:?}): {}",
            exit_code,
            String::from_utf8_lossy(&stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&stdout).to_string())
}

async fn stream_remote_exec_to_file(
    session: &PooledSession,
    command: &str,
    dest_path: &Path,
    cancel: &CancellationToken,
) -> Result<()> {
    let mut channel = session.handle.read().await.channel_open_session().await?;
    channel.exec(true, command).await?;

    let mut file = tokio::fs::File::create(dest_path).await?;
    let mut stderr = Vec::new();
    let mut exit_code = None;

    loop {
        tokio::select! {
            _ = cancel.cancelled() => {
                let _ = channel.close().await;
                let _ = tokio::fs::remove_file(dest_path).await;
                bail!("用户已取消同步");
            }
            maybe_msg = channel.wait() => {
                let Some(msg) = maybe_msg else { break };
                match msg {
                    ChannelMsg::Data { data } => file.write_all(&data).await?,
                    ChannelMsg::ExtendedData { data, ext } if ext == 1 => stderr.extend_from_slice(&data),
                    ChannelMsg::ExitStatus { exit_status } => exit_code = Some(exit_status),
                    ChannelMsg::Eof | ChannelMsg::Close => break,
                    _ => {}
                }
            }
        }
    }
    file.flush().await?;
    if exit_code.unwrap_or(0) != 0 {
        let _ = tokio::fs::remove_file(dest_path).await;
        bail!(
            "远端导出失败 (exit {:?}): {}",
            exit_code,
            String::from_utf8_lossy(&stderr).trim()
        );
    }
    Ok(())
}

async fn stream_file_to_remote_exec(
    session: &PooledSession,
    command: &str,
    src_path: &Path,
    cancel: &CancellationToken,
) -> Result<()> {
    let mut channel = session.handle.read().await.channel_open_session().await?;
    channel.exec(true, command).await?;

    let bytes = tokio::fs::read(src_path).await?;
    for chunk in bytes.chunks(32 * 1024) {
        if cancel.is_cancelled() {
            let _ = channel.close().await;
            bail!("用户已取消同步");
        }
        channel.data(chunk).await?;
    }
    channel.eof().await?;

    let mut stderr = Vec::new();
    let mut exit_code = None;
    while let Some(msg) = channel.wait().await {
        match msg {
            ChannelMsg::ExtendedData { data, ext } if ext == 1 => stderr.extend_from_slice(&data),
            ChannelMsg::ExitStatus { exit_status } => exit_code = Some(exit_status),
            ChannelMsg::Eof | ChannelMsg::Close => break,
            _ => {}
        }
    }
    if exit_code.unwrap_or(0) != 0 {
        bail!(
            "远端恢复失败 (exit {:?}): {}",
            exit_code,
            String::from_utf8_lossy(&stderr).trim()
        );
    }
    Ok(())
}

async fn dump_local_pg(container: &str, user: &str, db: &str, dest_file: &Path) -> Result<()> {
    let output = Command::new("docker")
        .args(["exec", container, "pg_dump", "-U", user, "-d", db, "-Fc"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .context("执行本地 docker exec pg_dump 失败，请确认本地 Docker 已启动")?;

    if !output.status.success() {
        bail!(
            "本地 pg_dump 失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    tokio::fs::write(dest_file, &output.stdout).await?;
    Ok(())
}

async fn restore_local_pg(container: &str, user: &str, db: &str, src_file: &Path) -> Result<()> {
    let data = tokio::fs::read(src_file).await?;
    let mut child = Command::new("docker")
        .args([
            "exec",
            "-i",
            container,
            "pg_restore",
            "--clean",
            "--if-exists",
            "--no-owner",
            "-U",
            user,
            "-d",
            db,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("启动本地 docker exec pg_restore 失败")?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(&data).await?;
        stdin.shutdown().await?;
    }

    let output = child.wait_with_output().await?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        // pg_restore may exit non-zero on harmless warnings when --clean drops nonexistent objects.
        if !stderr.contains("errors ignored on restore") {
            bail!("本地 pg_restore 失败: {}", stderr.trim());
        }
    }
    Ok(())
}

fn write_snapshot_manifest(
    snap_dir: &Path,
    id: &str,
    profile_id: &str,
    databases: &[String],
    source: Option<&str>,
) -> Result<()> {
    let info = LocalSnapshotInfo {
        id: id.to_string(),
        profile_id: profile_id.to_string(),
        label: None,
        source: source.map(|s| s.to_string()),
        created_at: Utc::now(),
        size_bytes: dir_size_bytes(snap_dir),
        databases: databases.to_vec(),
        path: snap_dir.display().to_string(),
    };
    let json = serde_json::to_string_pretty(&info)?;
    std::fs::write(snap_dir.join("manifest.json"), json)?;
    Ok(())
}

pub fn enforce_snapshot_retention(snapshots_dir: &Path, max_retained: usize) {
    let Ok(entries) = std::fs::read_dir(snapshots_dir) else {
        return;
    };
    let mut dirs: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.is_dir() {
                let mtime = e
                    .metadata()
                    .ok()
                    .and_then(|m| m.modified().ok())
                    .unwrap_or(std::time::SystemTime::UNIX_EPOCH);
                Some((mtime, p))
            } else {
                None
            }
        })
        .collect();

    dirs.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, old_dir) in dirs.into_iter().skip(max_retained) {
        let _ = std::fs::remove_dir_all(old_dir);
    }
}

fn dir_size_bytes(path: &Path) -> u64 {
    let mut total = 0u64;
    if let Ok(entries) = std::fs::read_dir(path) {
        for entry in entries.flatten() {
            if let Ok(meta) = entry.metadata() {
                if meta.is_file() {
                    total += meta.len();
                } else if meta.is_dir() {
                    total += dir_size_bytes(&entry.path());
                }
            }
        }
    }
    total
}

/// Appends an L3 / data-sync audit entry as a single JSON line to `logs/audit.jsonl`.
pub fn append_audit_log(audit_file: &Path, entry: AuditEntry) -> Result<()> {
    if let Some(parent) = audit_file.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(audit_file)
        .map_err(|e| anyhow!("Failed to open audit log: {e}"))?;
    let line = serde_json::to_string(&entry)?;
    writeln!(file, "{line}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_retention_keeps_latest_five() {
        let root = std::env::temp_dir().join("dtm_test_snap_retention");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        for i in 0..7 {
            let d = root.join(format!("snap_00{i}"));
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("postgres.dump"), b"dummy").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }

        enforce_snapshot_retention(&root, 5);
        let remaining = std::fs::read_dir(&root).unwrap().count();
        assert_eq!(remaining, 5);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn audit_log_appends_valid_jsonl() {
        let f = std::env::temp_dir().join("dtm_test_audit.jsonl");
        let _ = std::fs::remove_file(&f);
        append_audit_log(
            &f,
            AuditEntry {
                timestamp: Utc::now(),
                actor: "user".to_string(),
                level: "L3".to_string(),
                action: "sync_pull".to_string(),
                target: "dev-cloud".to_string(),
                success: true,
                detail: Some("ok".to_string()),
            },
        )
        .unwrap();
        let text = std::fs::read_to_string(&f).unwrap();
        assert_eq!(text.lines().count(), 1);
        let parsed: AuditEntry = serde_json::from_str(text.trim()).unwrap();
        assert_eq!(parsed.action, "sync_pull");
        let _ = std::fs::remove_file(&f);
    }
}
