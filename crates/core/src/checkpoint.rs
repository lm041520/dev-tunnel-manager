use std::collections::HashMap;
use std::sync::Arc;

use anyhow::{bail, Context, Result};
use chrono::Utc;
use dtm_common::config::ServerProfile;
use dtm_common::ipc::IpcEvent;
use dtm_common::models::{CloudCheckpointInfo, CloudCheckpointProgress};
use tokio::sync::{broadcast, RwLock};
use tracing::info;

use crate::secrets::SecretStore;
use crate::ssh::SshSessionPool;

const REMOTE_CHECKPOINTS_ROOT: &str = "$HOME/dtm-checkpoints";

/// Manages fast server-side database checkpoints (PostgreSQL + Neo4j) directly on the remote host.
/// Ideal for iterative algorithm/prompt experiments: snapshot before a run, rollback in ~15 seconds.
pub struct CloudCheckpointManager {
    cache: RwLock<HashMap<String, Vec<CloudCheckpointInfo>>>,
    progress: RwLock<Option<CloudCheckpointProgress>>,
}

impl CloudCheckpointManager {
    pub fn new() -> Self {
        Self {
            cache: RwLock::new(HashMap::new()),
            progress: RwLock::new(None),
        }
    }

    pub async fn cached_all(&self) -> HashMap<String, Vec<CloudCheckpointInfo>> {
        self.cache.read().await.clone()
    }

    pub async fn current_progress(&self) -> Option<CloudCheckpointProgress> {
        self.progress.read().await.clone()
    }

    async fn emit_progress(
        &self,
        events_tx: &broadcast::Sender<IpcEvent>,
        profile_id: &str,
        action: &str,
        message: impl Into<String>,
        percent: f32,
        is_running: bool,
    ) {
        let p = CloudCheckpointProgress {
            profile_id: profile_id.to_string(),
            action: action.to_string(),
            message: message.into(),
            percent,
            is_running,
            updated_at: Utc::now(),
        };
        *self.progress.write().await = Some(p.clone());
        let _ = events_tx.send(IpcEvent::CloudCheckpointProgressUpdated(p));
    }

    pub async fn list_checkpoints(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        secrets: &SecretStore,
        ssh_pool: &Arc<SshSessionPool>,
        events_tx: &broadcast::Sender<IpcEvent>,
    ) -> Result<Vec<CloudCheckpointInfo>> {
        let safe_pid = sanitize_id(&profile.id)?;
        let cmd = format!(
            "ROOT={REMOTE_CHECKPOINTS_ROOT}/{safe_pid}; \
             if [ ! -d \"$ROOT\" ]; then exit 0; fi; \
             for f in \"$ROOT\"/*/meta.json; do \
               [ -f \"$f\" ] && cat \"$f\" && printf '\\n---DTM_META_SEP---\\n'; \
             done"
        );
        let out = ssh_pool
            .exec_command(profile, all_profiles, secrets, &cmd)
            .await
            .context("读取远端实验快照列表失败")?;

        let mut items = parse_meta_stream(&out.stdout);
        items.sort_by(|a, b| b.created_at.cmp(&a.created_at));

        self.cache
            .write()
            .await
            .insert(profile.id.clone(), items.clone());
        let _ = events_tx.send(IpcEvent::CloudCheckpointsUpdated {
            profile_id: profile.id.clone(),
            items: items.clone(),
        });
        Ok(items)
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn create_checkpoint(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        secrets: &SecretStore,
        ssh_pool: &Arc<SshSessionPool>,
        events_tx: &broadcast::Sender<IpcEvent>,
        name: &str,
        note: &str,
        include_postgres: bool,
        include_neo4j: bool,
    ) -> Result<CloudCheckpointInfo> {
        if !include_postgres && !include_neo4j {
            bail!("请至少选择 PostgreSQL 或 Neo4j 中的一项进行快照");
        }
        let clean_name = name.trim();
        if clean_name.is_empty() {
            bail!("快照名称不能为空");
        }

        let safe_pid = sanitize_id(&profile.id)?;
        let ts = Utc::now();
        let slug = slugify_label(clean_name);
        let checkpoint_id = format!("{}_{}", ts.format("%Y%m%d_%H%M%S"), slug);
        let safe_cid = sanitize_id(&checkpoint_id)?;
        let remote_dir = format!("{REMOTE_CHECKPOINTS_ROOT}/{safe_pid}/{safe_cid}");

        self.emit_progress(
            events_tx,
            &profile.id,
            "create",
            format!("准备远端快照目录 ({checkpoint_id})..."),
            10.0,
            true,
        )
        .await;

        let mkdir_out = ssh_pool
            .exec_command(
                profile,
                all_profiles,
                secrets,
                &format!("mkdir -p \"{remote_dir}\" && chmod 777 \"{remote_dir}\""),
            )
            .await?;
        if mkdir_out.exit_code != Some(0) {
            self.emit_progress(
                events_tx,
                &profile.id,
                "create",
                format!("创建快照目录失败: {}", mkdir_out.stderr.trim()),
                100.0,
                false,
            )
            .await;
            bail!("创建远端快照目录失败: {}", mkdir_out.stderr.trim());
        }

        let mut pg_size = 0u64;
        let mut pg_container_used = None;
        let mut pg_db_used = None;

        if include_postgres {
            let pg_container = validate_container_name(&profile.sync.remote_pg_container)?;
            let pg_user = shell_single_quote(&profile.db.pg_user);
            let pg_db = shell_single_quote(&profile.db.pg_database);

            self.emit_progress(
                events_tx,
                &profile.id,
                "create",
                format!(
                    "正在云端导出 PostgreSQL ({} / {})...",
                    pg_container, profile.db.pg_database
                ),
                30.0,
                true,
            )
            .await;

            let pg_cmd = format!(
                "set -e; \
                 WAS_RUNNING=$(docker inspect -f '{{{{.State.Running}}}}' {pg_container}); \
                 if [ \"$WAS_RUNNING\" != \"true\" ]; then \
                   docker start {pg_container} >/dev/null; \
                   for i in $(seq 1 30); do \
                     docker exec {pg_container} pg_isready -U {pg_user} >/dev/null 2>&1 && break; \
                     sleep 1; \
                   done; \
                 fi; \
                 docker exec {pg_container} pg_dump -U {pg_user} -Fc -d {pg_db} -f /tmp/dtm_ckpt.dump; \
                 docker cp {pg_container}:/tmp/dtm_ckpt.dump \"{remote_dir}/pg.dump\"; \
                 docker exec {pg_container} rm -f /tmp/dtm_ckpt.dump; \
                 if [ \"$WAS_RUNNING\" != \"true\" ]; then docker stop {pg_container} >/dev/null; fi; \
                 stat -c%s \"{remote_dir}/pg.dump\""
            );

            let out = ssh_pool
                .exec_command(profile, all_profiles, secrets, &pg_cmd)
                .await?;
            if out.exit_code != Some(0) {
                let _ = ssh_pool
                    .exec_command(
                        profile,
                        all_profiles,
                        secrets,
                        &format!("rm -rf \"{remote_dir}\""),
                    )
                    .await;
                self.emit_progress(
                    events_tx,
                    &profile.id,
                    "create",
                    format!("PostgreSQL 导出失败: {}", out.stderr.trim()),
                    100.0,
                    false,
                )
                .await;
                bail!("PostgreSQL 导出失败: {}", out.stderr.trim());
            }
            pg_size = out
                .stdout
                .lines()
                .last()
                .and_then(|l| l.trim().parse::<u64>().ok())
                .unwrap_or(0);
            pg_container_used = Some(pg_container.to_string());
            pg_db_used = Some(profile.db.pg_database.clone());
        }

        let mut neo4j_size = 0u64;
        let mut neo4j_container_used = None;

        if include_neo4j {
            let neo_container = validate_container_name(&profile.sync.remote_neo4j_container)?;
            let neo_db = shell_single_quote(&profile.db.neo4j_database);

            self.emit_progress(
                events_tx,
                &profile.id,
                "create",
                format!("正在云端离线导出 Neo4j ({neo_container})，期间会短暂优雅停机..."),
                65.0,
                true,
            )
            .await;

            // Safely inspect image & /data volume, stop container cleanly, run neo4j-admin dump, then restore running state.
            let neo_cmd = format!(
                "set -e; \
                 IMG=$(docker inspect -f '{{{{.Config.Image}}}}' {neo_container}); \
                 VOL=$(docker inspect -f '{{{{range .Mounts}}}}{{{{if eq .Destination \"/data\"}}}}{{{{.Name}}}}{{{{end}}}}{{{{end}}}}' {neo_container}); \
                 SRC=$(docker inspect -f '{{{{range .Mounts}}}}{{{{if eq .Destination \"/data\"}}}}{{{{.Source}}}}{{{{end}}}}{{{{end}}}}' {neo_container}); \
                 MOUNT_SRC=\"${{VOL:-$SRC}}\"; \
                 if [ -z \"$MOUNT_SRC\" ]; then echo 'Cannot resolve Neo4j /data mount' >&2; exit 1; fi; \
                 WAS_RUNNING=$(docker inspect -f '{{{{.State.Running}}}}' {neo_container}); \
                 cleanup() {{ if [ \"$WAS_RUNNING\" = \"true\" ]; then docker start {neo_container} >/dev/null 2>&1 || true; fi; }}; \
                 trap cleanup EXIT; \
                 if [ \"$WAS_RUNNING\" = \"true\" ]; then docker stop -t 60 {neo_container} >/dev/null; fi; \
                 docker run --rm -v \"${{MOUNT_SRC}}:/data\" -v \"{remote_dir}:/backup\" \"$IMG\" \
                   neo4j-admin database dump {neo_db} --to-path=/backup --overwrite-destination=true >/dev/null; \
                 DUMP_FILE=\"{remote_dir}/{}.dump\"; \
                 stat -c%s \"$DUMP_FILE\"",
                profile.db.neo4j_database
            );

            let out = ssh_pool
                .exec_command(profile, all_profiles, secrets, &neo_cmd)
                .await?;
            if out.exit_code != Some(0) {
                let _ = ssh_pool
                    .exec_command(
                        profile,
                        all_profiles,
                        secrets,
                        &format!("rm -rf \"{remote_dir}\""),
                    )
                    .await;
                self.emit_progress(
                    events_tx,
                    &profile.id,
                    "create",
                    format!("Neo4j 导出失败: {}", out.stderr.trim()),
                    100.0,
                    false,
                )
                .await;
                bail!("Neo4j 导出失败: {}", out.stderr.trim());
            }
            neo4j_size = out
                .stdout
                .lines()
                .last()
                .and_then(|l| l.trim().parse::<u64>().ok())
                .unwrap_or(0);
            neo4j_container_used = Some(neo_container.to_string());
        }

        let item = CloudCheckpointInfo {
            id: checkpoint_id.clone(),
            profile_id: profile.id.clone(),
            name: clean_name.to_string(),
            note: note.trim().to_string(),
            created_at: ts,
            pg_container: pg_container_used,
            pg_database: pg_db_used,
            pg_size_bytes: pg_size,
            neo4j_container: neo4j_container_used,
            neo4j_size_bytes: neo4j_size,
            total_bytes: pg_size.saturating_add(neo4j_size),
        };

        let meta_json = serde_json::to_string_pretty(&item)?;
        let quoted_meta = shell_single_quote(&meta_json);
        let write_meta_cmd = format!("printf '%s' {quoted_meta} > \"{remote_dir}/meta.json\"");
        let meta_out = ssh_pool
            .exec_command(profile, all_profiles, secrets, &write_meta_cmd)
            .await?;
        if meta_out.exit_code != Some(0) {
            bail!("写入快照元数据失败: {}", meta_out.stderr.trim());
        }

        let _ = self
            .list_checkpoints(profile, all_profiles, secrets, ssh_pool, events_tx)
            .await;

        self.emit_progress(
            events_tx,
            &profile.id,
            "create",
            format!("实验快照 '{}' 创建完成", item.name),
            100.0,
            false,
        )
        .await;
        info!(profile_id = %profile.id, checkpoint_id = %item.id, "Cloud checkpoint created");
        Ok(item)
    }

    pub async fn restore_checkpoint(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        secrets: &SecretStore,
        ssh_pool: &Arc<SshSessionPool>,
        events_tx: &broadcast::Sender<IpcEvent>,
        checkpoint_id: &str,
    ) -> Result<CloudCheckpointInfo> {
        let safe_pid = sanitize_id(&profile.id)?;
        let safe_cid = sanitize_id(checkpoint_id)?;
        let remote_dir = format!("{REMOTE_CHECKPOINTS_ROOT}/{safe_pid}/{safe_cid}");

        self.emit_progress(
            events_tx,
            &profile.id,
            "restore",
            format!("读取实验快照 {checkpoint_id} 元数据..."),
            10.0,
            true,
        )
        .await;

        let meta_out = ssh_pool
            .exec_command(
                profile,
                all_profiles,
                secrets,
                &format!("cat \"{remote_dir}/meta.json\""),
            )
            .await?;
        if meta_out.exit_code != Some(0) {
            self.emit_progress(
                events_tx,
                &profile.id,
                "restore",
                "找不到指定快照元数据",
                100.0,
                false,
            )
            .await;
            bail!("找不到云端快照 '{checkpoint_id}'");
        }
        let item: CloudCheckpointInfo =
            serde_json::from_str(&meta_out.stdout).context("解析快照元数据失败")?;

        if let Some(pg_c) = &item.pg_container {
            let pg_container = validate_container_name(pg_c)?;
            let db_name = item
                .pg_database
                .as_deref()
                .unwrap_or(&profile.db.pg_database);
            let pg_user = shell_single_quote(&profile.db.pg_user);
            let pg_db = shell_single_quote(db_name);

            self.emit_progress(
                events_tx,
                &profile.id,
                "restore",
                format!("正在回滚云端 PostgreSQL ({pg_container} / {db_name})..."),
                35.0,
                true,
            )
            .await;

            let restore_pg_cmd = format!(
                "set -e; \
                 docker start {pg_container} >/dev/null 2>&1 || true; \
                 for i in $(seq 1 30); do \
                   docker exec {pg_container} pg_isready -U {pg_user} >/dev/null 2>&1 && break; \
                   sleep 1; \
                 done; \
                 docker cp \"{remote_dir}/pg.dump\" {pg_container}:/tmp/dtm_restore.dump; \
                 docker exec {pg_container} psql -U {pg_user} -d postgres -c \"SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname = {pg_db} AND pid <> pg_backend_pid();\" >/dev/null 2>&1 || true; \
                 docker exec {pg_container} pg_restore -U {pg_user} -d {pg_db} --clean --if-exists --no-owner --no-acl /tmp/dtm_restore.dump || true; \
                 docker exec {pg_container} rm -f /tmp/dtm_restore.dump"
            );
            let out = ssh_pool
                .exec_command(profile, all_profiles, secrets, &restore_pg_cmd)
                .await?;
            if out.exit_code != Some(0) {
                self.emit_progress(
                    events_tx,
                    &profile.id,
                    "restore",
                    format!("PostgreSQL 回滚失败: {}", out.stderr.trim()),
                    100.0,
                    false,
                )
                .await;
                bail!("PostgreSQL 回滚失败: {}", out.stderr.trim());
            }
        }

        if let Some(neo_c) = &item.neo4j_container {
            let neo_container = validate_container_name(neo_c)?;
            let neo_db = shell_single_quote(&profile.db.neo4j_database);

            self.emit_progress(
                events_tx,
                &profile.id,
                "restore",
                format!("正在回滚云端 Neo4j ({neo_container})，约 15 秒..."),
                72.0,
                true,
            )
            .await;

            let restore_neo_cmd = format!(
                "set -e; \
                 IMG=$(docker inspect -f '{{{{.Config.Image}}}}' {neo_container}); \
                 VOL=$(docker inspect -f '{{{{range .Mounts}}}}{{{{if eq .Destination \"/data\"}}}}{{{{.Name}}}}{{{{end}}}}{{{{end}}}}' {neo_container}); \
                 SRC=$(docker inspect -f '{{{{range .Mounts}}}}{{{{if eq .Destination \"/data\"}}}}{{{{.Source}}}}{{{{end}}}}{{{{end}}}}' {neo_container}); \
                 MOUNT_SRC=\"${{VOL:-$SRC}}\"; \
                 if [ -z \"$MOUNT_SRC\" ]; then echo 'Cannot resolve Neo4j /data mount' >&2; exit 1; fi; \
                 docker stop -t 60 {neo_container} >/dev/null 2>&1 || true; \
                 docker run --rm -v \"${{MOUNT_SRC}}:/data\" -v \"{remote_dir}:/backup\" \"$IMG\" \
                   neo4j-admin database load {neo_db} --from-path=/backup --overwrite-destination=true >/dev/null; \
                 docker start {neo_container} >/dev/null"
            );
            let out = ssh_pool
                .exec_command(profile, all_profiles, secrets, &restore_neo_cmd)
                .await?;
            if out.exit_code != Some(0) {
                self.emit_progress(
                    events_tx,
                    &profile.id,
                    "restore",
                    format!("Neo4j 回滚失败: {}", out.stderr.trim()),
                    100.0,
                    false,
                )
                .await;
                bail!("Neo4j 回滚失败: {}", out.stderr.trim());
            }
        }

        self.emit_progress(
            events_tx,
            &profile.id,
            "restore",
            format!("已回滚到实验快照 '{}'，容器已重新就绪", item.name),
            100.0,
            false,
        )
        .await;
        info!(profile_id = %profile.id, checkpoint_id = %item.id, "Cloud checkpoint restored");
        Ok(item)
    }

    pub async fn delete_checkpoint(
        &self,
        profile: &ServerProfile,
        all_profiles: &[ServerProfile],
        secrets: &SecretStore,
        ssh_pool: &Arc<SshSessionPool>,
        events_tx: &broadcast::Sender<IpcEvent>,
        checkpoint_id: &str,
    ) -> Result<()> {
        let safe_pid = sanitize_id(&profile.id)?;
        let safe_cid = sanitize_id(checkpoint_id)?;
        let remote_dir = format!("{REMOTE_CHECKPOINTS_ROOT}/{safe_pid}/{safe_cid}");

        let out = ssh_pool
            .exec_command(
                profile,
                all_profiles,
                secrets,
                &format!("rm -rf \"{remote_dir}\""),
            )
            .await?;
        if out.exit_code != Some(0) {
            bail!("删除远端快照失败: {}", out.stderr.trim());
        }

        let _ = self
            .list_checkpoints(profile, all_profiles, secrets, ssh_pool, events_tx)
            .await;
        Ok(())
    }
}

impl Default for CloudCheckpointManager {
    fn default() -> Self {
        Self::new()
    }
}

fn sanitize_id(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 80 {
        bail!("标识长度非法");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        bail!("标识仅允许字母、数字、'-' 与 '_': {trimmed}");
    }
    Ok(trimmed.to_string())
}

fn slugify_label(name: &str) -> String {
    let mut slug: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    while slug.contains("--") {
        slug = slug.replace("--", "-");
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "ckpt".to_string()
    } else {
        trimmed.chars().take(28).collect()
    }
}

fn validate_container_name(raw: &str) -> Result<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("未配置远端容器名称，请在同步设置中填写容器名");
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    {
        bail!("远端容器名包含非法字符: {trimmed}");
    }
    Ok(trimmed)
}

fn shell_single_quote(raw: &str) -> String {
    format!("'{}'", raw.replace('\'', "'\"'\"'"))
}

fn parse_meta_stream(stdout: &str) -> Vec<CloudCheckpointInfo> {
    stdout
        .split("---DTM_META_SEP---")
        .filter_map(|chunk| {
            let trimmed = chunk.trim();
            if trimmed.is_empty() {
                return None;
            }
            serde_json::from_str::<CloudCheckpointInfo>(trimmed).ok()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_id_blocks_path_traversal() {
        assert!(sanitize_id("20261229_220000_before-dedup").is_ok());
        assert!(sanitize_id("../etc/passwd").is_err());
        assert!(sanitize_id("foo;rm -rf /").is_err());
        assert!(sanitize_id("").is_err());
    }

    #[test]
    fn slugify_handles_cjk_and_ascii() {
        assert_eq!(slugify_label("before dedup v2!"), "before-dedup-v2");
        assert_eq!(slugify_label("反思实验一"), "ckpt");
    }

    #[test]
    fn parse_meta_stream_reads_multiple_entries() {
        let m1 = CloudCheckpointInfo {
            id: "ckpt_1".into(),
            profile_id: "tencent-dev".into(),
            name: "Baseline".into(),
            note: "Initial".into(),
            created_at: Utc::now(),
            pg_container: Some("memorybear-postgres".into()),
            pg_database: Some("redbear-mem-lm".into()),
            pg_size_bytes: 1024,
            neo4j_container: Some("memorybear-neo4j".into()),
            neo4j_size_bytes: 2048,
            total_bytes: 3072,
        };
        let raw = format!(
            "{}\n---DTM_META_SEP---\n{}\n---DTM_META_SEP---\n",
            serde_json::to_string(&m1).unwrap(),
            serde_json::to_string(&m1).unwrap()
        );
        let parsed = parse_meta_stream(&raw);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].total_bytes, 3072);
    }
}
