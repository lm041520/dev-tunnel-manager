use dtm_common::config::ServerProfile;
use dtm_common::ipc::IpcRequest;
use dtm_common::models::{LocalSnapshotStats, SyncDirection, SyncProgress, SyncStage};
use egui::{Color32, CornerRadius, Frame, Margin, RichText, Stroke, Ui, Vec2};
use egui_phosphor::regular as icons;

use crate::i18n::Text;
use crate::ipc_client::IpcClientHandle;
use crate::theme::Palette;
use crate::widgets::{
    bento_card, bold_text, format_bytes, ghost_button, grouped_list_frame, hairline_divider,
    mono_tag, primary_button, segment_pill, slim_progress_bar, soft_button, status_pill,
    styled_input, subtle_card_frame, toggle_switch,
};

pub struct SyncViewState {
    pub direction: SyncDirection,
    pub include_postgres: bool,
    pub include_neo4j: bool,
    pub include_redis: bool,
    pub confirm_sync_modal: bool,
    pub confirm_rollback_snapshot_id: Option<String>,
    pub settings_modal_open: bool,
    pub edit_local_pg: String,
    pub edit_remote_pg: String,
    pub edit_local_neo4j: String,
    pub edit_remote_neo4j: String,
    pub edit_daily_backup: bool,
}

impl Default for SyncViewState {
    fn default() -> Self {
        Self {
            direction: SyncDirection::Pull,
            include_postgres: true,
            include_neo4j: false,
            include_redis: false,
            confirm_sync_modal: false,
            confirm_rollback_snapshot_id: None,
            settings_modal_open: false,
            edit_local_pg: String::new(),
            edit_remote_pg: String::new(),
            edit_local_neo4j: String::new(),
            edit_remote_neo4j: String::new(),
            edit_daily_backup: false,
        }
    }
}

impl SyncViewState {
    fn open_settings(&mut self, profile: &ServerProfile) {
        self.edit_local_pg = profile.sync.local_pg_container.clone();
        self.edit_remote_pg = profile.sync.remote_pg_container.clone();
        self.edit_local_neo4j = profile.sync.local_neo4j_container.clone();
        self.edit_remote_neo4j = profile.sync.remote_neo4j_container.clone();
        self.edit_daily_backup = profile.sync.daily_readonly_backup;
        self.settings_modal_open = true;
    }

    fn selected_dbs_summary(&self) -> String {
        let mut dbs = Vec::new();
        if self.include_postgres {
            dbs.push("PostgreSQL");
        }
        if self.include_neo4j {
            dbs.push("Neo4j");
        }
        if self.include_redis {
            dbs.push("Redis");
        }
        if dbs.is_empty() {
            "未选择".to_string()
        } else {
            dbs.join(" + ")
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_sync_view(
    state: &mut SyncViewState,
    profile: Option<&ServerProfile>,
    sync_progress: Option<&SyncProgress>,
    snapshot_stats: &LocalSnapshotStats,
    ipc: &IpcClientHandle,
    ui: &mut Ui,
    p: &Palette,
    txt: &Text,
    mut on_toast: impl FnMut(String, bool),
) {
    let is_running = sync_progress.map(|sp| sp.is_running).unwrap_or(false);

    // 1. Page Header
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(bold_text(
                txt.t("Git 式手动数据同步", "Git-Style Data Sync"),
                18.5,
                p.text_primary,
            ));
            ui.label(
                RichText::new(txt.t(
                    "显式方向拉取或推送，覆盖前自动生成本地可回滚快照，异常或取消自动善后清理",
                    "Explicit Pull/Push over dedicated SSH, automatic pre-overwrite snapshots, and guaranteed cleanup",
                ))
                .size(12.0)
                .color(p.text_secondary),
            );
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(prof) = profile {
                if soft_button(
                    ui,
                    icons::SLIDERS_HORIZONTAL,
                    txt.t("容器映射配置", "Container Mapping"),
                    p.text_primary,
                    p,
                )
                .clicked()
                {
                    state.open_settings(prof);
                }
            }
        });
    });

    ui.add_space(14.0);

    let Some(prof) = profile else {
        bento_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(txt.t(
                    "请先在左侧选择或添加一个服务器 Profile。",
                    "Select or add a server profile first.",
                ))
                .color(p.text_secondary),
            );
        });
        return;
    };

    // 2. Sync Control Bento Card
    bento_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());

        // Direction row
        ui.horizontal(|ui| {
            ui.label(bold_text(
                txt.t("同步方向", "Direction"),
                13.0,
                p.text_primary,
            ));
            ui.add_space(8.0);
            if segment_pill(
                ui,
                &format!("{}  {}", icons::ARROW_DOWN, txt.t("Pull 云端 → 本地", "Pull Cloud → Local")),
                state.direction == SyncDirection::Pull,
                p,
            )
            .clicked()
            {
                state.direction = SyncDirection::Pull;
            }
            if segment_pill(
                ui,
                &format!("{}  {}", icons::ARROW_UP, txt.t("Push 本地 → 云端", "Push Local → Cloud")),
                state.direction == SyncDirection::Push,
                p,
            )
            .clicked()
            {
                state.direction = SyncDirection::Push;
            }
            if segment_pill(
                ui,
                &format!("{}  {}", icons::ARCHIVE, txt.t("仅只读备份", "Read-Only Backup")),
                state.direction == SyncDirection::BackupOnly,
                p,
            )
            .clicked()
            {
                state.direction = SyncDirection::BackupOnly;
            }
        });

        ui.add_space(10.0);

        // Database selection row
        ui.horizontal(|ui| {
            ui.label(bold_text(
                txt.t("同步对象", "Databases"),
                13.0,
                p.text_primary,
            ));
            ui.add_space(8.0);
            if segment_pill(ui, "PostgreSQL", state.include_postgres, p).clicked() {
                state.include_postgres = !state.include_postgres;
            }
            if segment_pill(ui, "Neo4j", state.include_neo4j, p).clicked() {
                state.include_neo4j = !state.include_neo4j;
            }
            if segment_pill(ui, "Redis", state.include_redis, p).clicked() {
                state.include_redis = !state.include_redis;
            }
        });

        ui.add_space(12.0);

        // Route & Safety Preview Box
        subtle_card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (badge_txt, badge_color, route_desc) = match state.direction {
                SyncDirection::Pull => (
                    txt.t("拉取覆盖本地 · 自动备份快照", "Pull to Local · Auto-Snapshot"),
                    p.accent,
                    format!(
                        "云端 {} ({})  ──→  本地 Docker ({})",
                        prof.name, prof.sync.remote_pg_container, prof.sync.local_pg_container
                    ),
                ),
                SyncDirection::Push => (
                    txt.t("L3 高危 · 推送覆盖云端", "L3 Critical · Overwrites Cloud"),
                    p.danger,
                    format!(
                        "本地 Docker ({})  ──→  云端 {} ({})",
                        prof.sync.local_pg_container, prof.name, prof.sync.remote_pg_container
                    ),
                ),
                SyncDirection::BackupOnly => (
                    txt.t("安全只读归档 · 不覆盖任何库", "Read-Only Archive · Non-Destructive"),
                    p.success,
                    format!(
                        "云端 {} ({})  ──→  本地 snapshots/ 归档目录",
                        prof.name, prof.sync.remote_pg_container
                    ),
                ),
            };

            ui.horizontal(|ui| {
                status_pill(ui, badge_txt, badge_color, p);
                ui.add_space(6.0);
                ui.label(
                    RichText::new(route_desc)
                        .monospace()
                        .size(11.5)
                        .color(p.text_secondary),
                );
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(txt.t(
                    "传输通道：独立 SSH 专用会话（不阻塞业务隧道）· 容器原生 pg_dump / neo4j-admin 流式管道",
                    "Transport: dedicated SSH session (never blocks active tunnels) · container-native streaming",
                ))
                .size(11.5)
                .color(p.text_muted),
            );
        });

        ui.add_space(12.0);

        // Execute / Cancel row
        ui.horizontal(|ui| {
            if is_running {
                if soft_button(
                    ui,
                    icons::STOP_CIRCLE,
                    txt.t("取消同步并善后", "Cancel & Cleanup"),
                    p.danger,
                    p,
                )
                .clicked()
                {
                    ipc.send(IpcRequest::CancelSync);
                    on_toast(txt.t("已发送取消信号，正在善后清理...", "Cancelling sync...").to_string(), false);
                }
            } else {
                let (btn_icon, btn_label) = match state.direction {
                    SyncDirection::Pull => (icons::ARROW_DOWN, txt.t("开始 Pull 拉取", "Start Pull")),
                    SyncDirection::Push => (icons::ARROW_UP, txt.t("开始 Push 推送", "Start Push")),
                    SyncDirection::BackupOnly => {
                        (icons::ARCHIVE, txt.t("立即只读备份", "Backup Now"))
                    }
                };
                if primary_button(ui, btn_icon, btn_label, p).clicked() {
                    if !state.include_postgres && !state.include_neo4j && !state.include_redis {
                        on_toast(
                            txt.t("请至少选择一个需要同步的数据库", "Select at least one database")
                                .to_string(),
                            true,
                        );
                    } else if state.direction == SyncDirection::BackupOnly {
                        ipc.send(IpcRequest::StartSync {
                            profile_id: prof.id.clone(),
                            direction: state.direction,
                            include_postgres: state.include_postgres,
                            include_neo4j: state.include_neo4j,
                            include_redis: state.include_redis,
                        });
                    } else {
                        state.confirm_sync_modal = true;
                    }
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let daily_label = if prof.sync.daily_readonly_backup {
                    txt.t("每日自动只读备份：已开启", "Daily Backup: ON")
                } else {
                    txt.t("每日自动只读备份：未开启", "Daily Backup: OFF")
                };
                mono_tag(ui, daily_label, p);
            });
        });
    });

    // 3. Live Progress Card
    if let Some(prog) = sync_progress {
        ui.add_space(12.0);
        bento_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let (stage_label, stage_color) = match prog.stage {
                SyncStage::Idle => (txt.t("空闲", "Idle"), p.text_muted),
                SyncStage::PreCheck => (txt.t("预检与建链", "Pre-Check"), p.accent),
                SyncStage::LocalSnapshot => (txt.t("自动快照中", "Snapshotting"), p.accent),
                SyncStage::PrepareTarget => (txt.t("准备目标库", "Preparing"), p.accent),
                SyncStage::Transfer => (txt.t("流式传输中", "Transferring"), p.accent),
                SyncStage::Restore => (txt.t("安全恢复中", "Restoring"), p.warning),
                SyncStage::Cleanup => (txt.t("善后清理中", "Cleanup"), p.text_secondary),
                SyncStage::Completed => (txt.t("已完成", "Completed"), p.success),
                SyncStage::Failed => (txt.t("执行失败", "Failed"), p.danger),
                SyncStage::Cancelled => (txt.t("已取消", "Cancelled"), p.warning),
            };

            ui.horizontal(|ui| {
                status_pill(ui, stage_label, stage_color, p);
                ui.label(bold_text(
                    format!("{:.0}%", (prog.percent * 100.0).clamp(0.0, 100.0)),
                    13.0,
                    p.text_primary,
                ));
                ui.label(
                    RichText::new(&prog.message)
                        .size(12.5)
                        .color(p.text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(prog.updated_at.format("%H:%M:%S").to_string())
                            .monospace()
                            .size(11.0)
                            .color(p.text_muted),
                    );
                });
            });
            ui.add_space(8.0);
            slim_progress_bar(ui, prog.percent, stage_color, p);
        });
    }

    ui.add_space(16.0);

    // 4. Local Snapshots & Rollback Section
    ui.horizontal(|ui| {
        ui.label(bold_text(
            txt.t("本地自动快照与回滚", "Local Snapshots & Rollback"),
            14.0,
            p.text_primary,
        ));
        mono_tag(
            ui,
            &format!(
                "{}/{} 份 · {}",
                snapshot_stats.snapshot_count,
                snapshot_stats.max_retained,
                format_bytes(snapshot_stats.total_bytes)
            ),
            p,
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ghost_button(
                ui,
                &format!("{}  {}", icons::ARROWS_CLOCKWISE, txt.t("刷新", "Refresh")),
                p.text_secondary,
            )
            .clicked()
            {
                ipc.send(IpcRequest::GetSnapshot);
            }
        });
    });

    ui.add_space(8.0);

    if snapshot_stats.items.is_empty() {
        bento_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(icons::CLOCK_COUNTER_CLOCKWISE).size(24.0).color(p.text_muted));
                ui.add_space(4.0);
                ui.label(
                    RichText::new(txt.t(
                        "暂无本地快照。执行 Pull 或只读备份时会自动保留最近 5 份可回滚快照。",
                        "No local snapshots yet. Pull or Backup automatically keeps the latest 5 snapshots.",
                    ))
                    .size(12.0)
                    .color(p.text_muted),
                );
            });
            ui.add_space(10.0);
        });
    } else {
        grouped_list_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (idx, snap) in snapshot_stats.items.iter().enumerate() {
                if idx > 0 {
                    hairline_divider(ui, p);
                }
                Frame::new()
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(icons::ARCHIVE_BOX)
                                    .size(16.0)
                                    .color(p.accent),
                            );
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&snap.id)
                                            .monospace()
                                            .size(12.5)
                                            .color(p.text_primary),
                                    );
                                    mono_tag(ui, &snap.profile_id, p);
                                    for db in &snap.databases {
                                        mono_tag(ui, db, p);
                                    }
                                });
                                ui.label(
                                    RichText::new(format!(
                                        "{}  ·  {}",
                                        snap.created_at.format("%Y-%m-%d %H:%M:%S UTC"),
                                        format_bytes(snap.size_bytes)
                                    ))
                                    .size(11.0)
                                    .color(p.text_muted),
                                );
                            });

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if soft_button(
                                    ui,
                                    icons::CLOCK_COUNTER_CLOCKWISE,
                                    txt.t("回滚至本地", "Rollback"),
                                    p.warning,
                                    p,
                                )
                                .clicked()
                                {
                                    state.confirm_rollback_snapshot_id = Some(snap.id.clone());
                                }
                            });
                        });
                    });
            }
        });
    }
}

pub fn render_sync_modals(
    state: &mut SyncViewState,
    profile: Option<&ServerProfile>,
    ipc: &IpcClientHandle,
    ctx: &egui::Context,
    p: &Palette,
    txt: &Text,
    mut on_toast: impl FnMut(String, bool),
) {
    let any_open = state.confirm_sync_modal
        || state.confirm_rollback_snapshot_id.is_some()
        || state.settings_modal_open;
    if !any_open {
        return;
    }

    // Backdrop scrim
    let screen_rect = ctx.screen_rect();
    egui::Area::new(egui::Id::new("sync_modal_backdrop"))
        .fixed_pos(screen_rect.min)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen_rect.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(75));
        });

    let Some(prof) = profile else {
        state.confirm_sync_modal = false;
        state.confirm_rollback_snapshot_id = None;
        state.settings_modal_open = false;
        return;
    };

    // 1. L3 Sync Confirmation Modal
    if state.confirm_sync_modal {
        let mut close = false;
        let mut confirm = false;
        let is_push = state.direction == SyncDirection::Push;

        egui::Window::new("sync_l3_confirm_modal")
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(450.0)
            .frame(
                Frame::new()
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(22))
                    .shadow(p.card_shadow),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    status_pill(
                        ui,
                        if is_push {
                            txt.t("L3 高危确认 · 覆盖云端", "L3 Critical · Overwrites Cloud")
                        } else {
                            txt.t("L3 确认 · 覆盖本地", "L3 Confirm · Overwrites Local")
                        },
                        if is_push { p.danger } else { p.warning },
                        p,
                    );
                });
                ui.add_space(10.0);
                ui.label(bold_text(
                    if is_push {
                        txt.t("确认将本地数据推送并覆盖云端库？", "Push local data to overwrite cloud?")
                    } else {
                        txt.t("确认拉取云端数据覆盖本地容器？", "Pull cloud data to overwrite local?")
                    },
                    15.0,
                    p.text_primary,
                ));
                ui.add_space(8.0);
                subtle_card_frame(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(format!("目标服务器：{} ({})", prof.name, prof.host))
                            .size(12.0)
                            .color(p.text_primary),
                    );
                    ui.label(
                        RichText::new(format!("同步对象：{}", state.selected_dbs_summary()))
                            .size(12.0)
                            .color(p.text_secondary),
                    );
                    ui.label(
                        RichText::new(if is_push {
                            "安全提醒：Push 会覆盖云端数据库现有内容，操作将写入 audit.jsonl 审计日志。"
                        } else {
                            "安全保证：覆盖本地前会自动备份当前本地数据至 snapshots/（最多保留 5 份可回滚）。"
                        })
                        .size(11.5)
                        .color(if is_push { p.danger } else { p.text_muted }),
                    );
                });
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(
                            ui,
                            if is_push { icons::ARROW_UP } else { icons::ARROW_DOWN },
                            txt.t("确认执行", "Confirm Sync"),
                            p,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                        if soft_button(ui, "", txt.t("取消", "Cancel"), p.text_secondary, p)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
            });

        if confirm {
            ipc.send(IpcRequest::StartSync {
                profile_id: prof.id.clone(),
                direction: state.direction,
                include_postgres: state.include_postgres,
                include_neo4j: state.include_neo4j,
                include_redis: state.include_redis,
            });
            state.confirm_sync_modal = false;
            on_toast(txt.t("已启动数据同步任务", "Sync job started").to_string(), false);
        } else if close {
            state.confirm_sync_modal = false;
        }
    }

    // 2. L3 Rollback Confirmation Modal
    if let Some(snap_id) = state.confirm_rollback_snapshot_id.clone() {
        let mut close = false;
        let mut confirm = false;
        egui::Window::new("sync_rollback_modal")
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(420.0)
            .frame(
                Frame::new()
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(22))
                    .shadow(p.card_shadow),
            )
            .show(ctx, |ui| {
                status_pill(ui, txt.t("L3 回滚确认", "L3 Rollback"), p.warning, p);
                ui.add_space(10.0);
                ui.label(bold_text(
                    txt.t("确认回滚本地快照？", "Confirm Local Rollback?"),
                    15.0,
                    p.text_primary,
                ));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!(
                        "将使用快照 {snap_id} 恢复本地容器 `{}`。",
                        prof.sync.local_pg_container
                    ))
                    .size(12.5)
                    .color(p.text_secondary),
                );
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(
                            ui,
                            icons::CLOCK_COUNTER_CLOCKWISE,
                            txt.t("确认回滚", "Rollback Now"),
                            p,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                        if soft_button(ui, "", txt.t("取消", "Cancel"), p.text_secondary, p)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
            });

        if confirm {
            ipc.send(IpcRequest::RollbackSnapshot {
                profile_id: prof.id.clone(),
                snapshot_id: snap_id,
            });
            state.confirm_rollback_snapshot_id = None;
            on_toast(txt.t("正在回滚本地快照...", "Rolling back snapshot...").to_string(), false);
        } else if close {
            state.confirm_rollback_snapshot_id = None;
        }
    }

    // 3. Container Mapping Settings Modal
    if state.settings_modal_open {
        let mut close = false;
        let mut save = false;
        egui::Window::new("sync_settings_modal")
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .default_width(480.0)
            .frame(
                Frame::new()
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(22))
                    .shadow(p.card_shadow),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(bold_text(
                        txt.t("同步容器映射配置", "Sync Container Mapping"),
                        15.0,
                        p.text_primary,
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ghost_button(ui, icons::X, p.text_muted).clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(14.0);

                egui::Grid::new("sync_mapping_grid")
                    .num_columns(2)
                    .spacing([12.0, 10.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("本地 PG 容器名").size(12.5).color(p.text_secondary));
                        styled_input(ui, &mut state.edit_local_pg, "local-postgres", true, p);
                        ui.end_row();

                        ui.label(RichText::new("云端 PG 容器名").size(12.5).color(p.text_secondary));
                        styled_input(ui, &mut state.edit_remote_pg, "postgres", true, p);
                        ui.end_row();

                        ui.label(RichText::new("本地 Neo4j 容器名").size(12.5).color(p.text_secondary));
                        styled_input(ui, &mut state.edit_local_neo4j, "local-neo4j", true, p);
                        ui.end_row();

                        ui.label(RichText::new("云端 Neo4j 容器名").size(12.5).color(p.text_secondary));
                        styled_input(ui, &mut state.edit_remote_neo4j, "neo4j", true, p);
                        ui.end_row();

                        ui.label(RichText::new("每日自动只读备份").size(12.5).color(p.text_secondary));
                        if toggle_switch(ui, state.edit_daily_backup, p).clicked() {
                            state.edit_daily_backup = !state.edit_daily_backup;
                        }
                        ui.end_row();
                    });

                ui.add_space(18.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(ui, icons::CHECK, txt.t("保存配置", "Save"), p).clicked() {
                            save = true;
                        }
                        if soft_button(ui, "", txt.t("取消", "Cancel"), p.text_secondary, p)
                            .clicked()
                        {
                            close = true;
                        }
                    });
                });
            });

        if save {
            let mut updated = prof.clone();
            updated.sync.local_pg_container = state.edit_local_pg.trim().to_string();
            updated.sync.remote_pg_container = state.edit_remote_pg.trim().to_string();
            updated.sync.local_neo4j_container = state.edit_local_neo4j.trim().to_string();
            updated.sync.remote_neo4j_container = state.edit_remote_neo4j.trim().to_string();
            updated.sync.daily_readonly_backup = state.edit_daily_backup;
            ipc.send(IpcRequest::UpsertProfile { profile: updated });
            ipc.send(IpcRequest::GetSnapshot);
            state.settings_modal_open = false;
            on_toast(txt.t("同步容器映射已保存", "Sync mapping saved").to_string(), false);
        } else if close {
            state.settings_modal_open = false;
        }
    }
}
