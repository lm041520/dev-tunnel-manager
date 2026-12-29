use std::time::{Duration, Instant};

use dtm_common::config::{
    AuthMethod, DbKind, ForwardMode, ServerProfile, ServiceKind, ThemeMode, TunnelRule, UiLanguage,
};
use dtm_common::ipc::{DockerOp, IpcEvent, IpcRequest, IpcResponse};
use dtm_common::models::{
    DiagnosticLevel, DockerDiskUsage, FullSnapshot, PreflightReport, PromptKind, TunnelState,
};
use egui::{
    Color32, CornerRadius, Frame, Margin, Pos2, RichText, ScrollArea, Sense, Shadow, Stroke, Ui,
    Vec2, ViewportCommand,
};
use egui_phosphor::regular as icons;

use crate::agent_view::{
    render_agent_modals, render_agent_view, AgentNavTarget, AgentViewState,
};
use crate::data_view::{
    connection_url_for, render_data_query_view, render_db_settings_modal, DataQueryViewState,
};
use crate::i18n::Text;
use crate::ipc_client::{DaemonUpdate, IpcClientHandle};
use crate::sync_view::{render_sync_modals, render_sync_view, SyncViewState};
use crate::theme::{apply_theme, Palette};
use crate::widgets::{
    bento_card, bold_text, format_rate, format_uptime, ghost_button,
    grouped_list_frame, hairline_divider, mono_tag, primary_button, segment_pill, service_badge,
    slim_progress_bar, soft_button, sparkline, status_pill, styled_input, subtle_card_frame,
    toggle_switch,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Overview,
    Docker,
    Diagnostics,
    DataQuery,
    Sync,
    Agent,
}

struct ToastNotice {
    message: String,
    is_error: bool,
    created_at: Instant,
}

#[derive(Default)]
struct ProfileFormState {
    id: String,
    name: String,
    host: String,
    ssh_port: String,
    username: String,
    key_path: String,
}

#[derive(Default)]
struct TunnelFormState {
    profile_id: String,
    id: String,
    name: String,
    mode: ForwardMode,
    service: ServiceKind,
    local_port: String,
    remote_port: String,
    linked_container: String,
    auto_wake_container: bool,
}

pub struct DtmGuiApp {
    ipc: IpcClientHandle,
    connected: bool,
    daemon_version: Option<String>,
    toast: Option<ToastNotice>,
    active_tab: ActiveTab,
    selected_profile_id: Option<String>,
    snapshot: FullSnapshot,
    theme_mode: ThemeMode,
    language: UiLanguage,
    theme_dirty: bool,
    // Modals
    preflight_modal: Option<PreflightReport>,
    docker_disk: Option<DockerDiskUsage>,
    container_logs_modal: Option<(String, String)>,
    confirm_prune_profile: Option<String>,
    profile_form: Option<ProfileFormState>,
    tunnel_form: Option<TunnelFormState>,
    data_view: DataQueryViewState,
    sync_view: SyncViewState,
    agent_view: AgentViewState,
}

impl DtmGuiApp {
    pub fn new(ctx: egui::Context) -> Self {
        let ipc = IpcClientHandle::spawn(ctx);
        Self {
            ipc,
            connected: false,
            daemon_version: None,
            toast: None,
            active_tab: ActiveTab::Overview,
            selected_profile_id: None,
            snapshot: FullSnapshot::default(),
            theme_mode: ThemeMode::Light,
            language: UiLanguage::ZhCn,
            theme_dirty: true,
            preflight_modal: None,
            docker_disk: None,
            container_logs_modal: None,
            confirm_prune_profile: None,
            profile_form: None,
            tunnel_form: None,
            data_view: DataQueryViewState::default(),
            sync_view: SyncViewState::default(),
            agent_view: AgentViewState::default(),
        }
    }

    fn show_toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.toast = Some(ToastNotice {
            message: message.into(),
            is_error,
            created_at: Instant::now(),
        });
    }

    fn current_profile_id(&self) -> Option<String> {
        if let Some(id) = &self.selected_profile_id {
            if self.snapshot.config.profiles.iter().any(|p| &p.id == id) {
                return Some(id.clone());
            }
        }
        self.snapshot.config.profiles.first().map(|p| p.id.clone())
    }

    fn drain_ipc_updates(&mut self) {
        while let Ok(update) = self.ipc.updates_rx.try_recv() {
            match update {
                DaemonUpdate::Connected => {
                    self.connected = true;
                }
                DaemonUpdate::Disconnected(reason) => {
                    self.connected = false;
                    self.show_toast(reason, true);
                }
                DaemonUpdate::Response(resp) => match resp {
                    IpcResponse::Welcome { daemon_version, .. } => {
                        self.daemon_version = Some(daemon_version);
                    }
                    IpcResponse::Snapshot(snap) => {
                        let new_theme = snap.config.ui.theme;
                        if new_theme != self.theme_mode {
                            self.theme_mode = new_theme;
                            self.theme_dirty = true;
                        }
                        self.language = snap.config.ui.language;
                        if self.selected_profile_id.is_none() {
                            self.selected_profile_id =
                                snap.config.profiles.first().map(|p| p.id.clone());
                        }
                        self.snapshot = snap;
                    }
                    IpcResponse::PortConflict(conflict) => {
                        self.show_toast(
                            format!(
                                "端口 {} 被 {} (PID {}) 占用",
                                conflict.port, conflict.process_name, conflict.pid
                            ),
                            true,
                        );
                    }
                    IpcResponse::Error { message } => {
                        self.data_view.is_loading = false;
                        self.show_toast(message, true);
                    }
                    IpcResponse::DbQuery(res) => {
                        self.data_view.is_loading = false;
                        self.data_view.last_result = Some(res);
                    }
                    IpcResponse::EnvInspection(rep) => {
                        let summary = rep.summary.clone();
                        self.data_view.env_report = Some(rep);
                        self.show_toast(summary, false);
                    }
                    IpcResponse::ConnectionTest(res) => {
                        self.show_toast(
                            format!("{} · {}", res.profile_id, res.message),
                            !res.ok,
                        );
                    }
                    IpcResponse::Preflight(report) => {
                        self.preflight_modal = Some(report);
                    }
                    IpcResponse::DockerDisk(disk) => {
                        self.docker_disk = Some(disk);
                    }
                    IpcResponse::ContainerLogs {
                        container_name,
                        logs,
                    } => {
                        self.container_logs_modal = Some((container_name, logs));
                    }
                    IpcResponse::ExportedConfig { .. } => {
                        self.show_toast("已导出脱敏配置", false);
                    }
                    IpcResponse::ImportedProfiles { count } => {
                        self.show_toast(format!("已导入 {count} 个服务器配置"), false);
                        self.ipc.send(IpcRequest::GetSnapshot);
                    }
                    IpcResponse::Pong | IpcResponse::Ok => {}
                },
                DaemonUpdate::Event(event) => match event {
                    IpcEvent::TunnelStatusChanged(st) => {
                        if let Some(existing) = self.snapshot.tunnels.iter_mut().find(|t| {
                            t.profile_id == st.profile_id && t.tunnel_id == st.tunnel_id
                        }) {
                            *existing = st;
                        } else {
                            self.snapshot.tunnels.push(st);
                        }
                    }
                    IpcEvent::MetricsUpdated(m) => {
                        if let Some(existing) = self
                            .snapshot
                            .metrics
                            .iter_mut()
                            .find(|x| x.profile_id == m.profile_id)
                        {
                            *existing = m;
                        } else {
                            self.snapshot.metrics.push(m);
                        }
                    }
                    IpcEvent::ContainersUpdated { containers, .. } => {
                        self.snapshot.containers = containers;
                    }
                    IpcEvent::IdleContainerReminder {
                        container_name,
                        idle_mins,
                        ..
                    } => {
                        self.show_toast(
                            format!("容器 {container_name} 已空闲 {idle_mins} 分钟，可停止释放内存"),
                            false,
                        );
                    }
                    IpcEvent::DiagnosticLog(entry) => {
                        self.snapshot.recent_logs.push(entry);
                        if self.snapshot.recent_logs.len() > 200 {
                            self.snapshot.recent_logs.remove(0);
                        }
                    }
                    IpcEvent::PromptAdded(prompt) => {
                        self.snapshot.pending_prompts.push(prompt);
                    }
                    IpcEvent::PromptResolved { prompt_id } => {
                        self.snapshot
                            .pending_prompts
                            .retain(|p| p.id != prompt_id);
                    }
                    IpcEvent::SyncProgressUpdated(prog) => {
                        let finished = !prog.is_running;
                        self.snapshot.sync_progress = Some(prog);
                        if finished {
                            self.ipc.send(IpcRequest::GetSnapshot);
                        }
                    }
                    IpcEvent::AgentMessageAdded(msg) => {
                        self.snapshot.agent_messages.push(msg);
                        if self.snapshot.agent_messages.len() > 60 {
                            self.snapshot.agent_messages.remove(0);
                        }
                    }
                    IpcEvent::AgentBusyChanged { busy } => {
                        self.snapshot.agent_busy = busy;
                    }
                    IpcEvent::ResyncRequired => {
                        self.ipc.send(IpcRequest::GetSnapshot);
                    }
                    IpcEvent::Alert { title, body } => {
                        self.show_toast(format!("{title} · {body}"), true);
                    }
                },
            }
        }
    }

    fn render_custom_titlebar_contents(
        &mut self,
        ctx: &egui::Context,
        ui: &mut Ui,
        p: &Palette,
        txt: &Text,
    ) {
        let rect = ui.max_rect();
        ui.painter().line_segment(
            [
                Pos2::new(rect.left() - 16.0, rect.bottom()),
                Pos2::new(rect.right() + 16.0, rect.bottom()),
            ],
            Stroke::new(1.0_f32, p.border),
        );

        ui.horizontal_centered(|ui| {
                    // Brand emblem
                    let (emblem_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                    ui.painter().rect_filled(
                        emblem_rect,
                        CornerRadius::same(7),
                        Color32::from_rgb(79, 108, 245),
                    );
                    ui.painter().text(
                        emblem_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        icons::PLUGS_CONNECTED,
                        egui::FontId::proportional(13.5),
                        Color32::WHITE,
                    );

                    ui.label(bold_text("DevTunnelManager", 13.5, p.text_primary));

                    let daemon_label = if self.connected {
                        self.daemon_version
                            .as_deref()
                            .map(|v| format!("daemon v{v}"))
                            .unwrap_or_else(|| "daemon".to_string())
                    } else {
                        txt.t("离线", "offline").to_string()
                    };
                    status_pill(
                        ui,
                        &daemon_label,
                        if self.connected { p.success } else { p.danger },
                        p,
                    );

                    ui.add_space(12.0);

                    // Profile selector pill embedded neatly in titlebar
                    let active_id = self.current_profile_id();
                    let active_label = active_id
                        .as_deref()
                        .and_then(|id| self.snapshot.config.profiles.iter().find(|pr| pr.id == id))
                        .map(|pr| format!("{} · {}", pr.name, pr.host))
                        .unwrap_or_else(|| txt.t("选择服务器", "Select Server").to_string());

                    egui::ComboBox::from_id_salt("titlebar_profile_selector")
                        .selected_text(
                            RichText::new(active_label)
                                .size(12.0)
                                .color(p.text_secondary),
                        )
                        .width(230.0)
                        .show_ui(ui, |ui| {
                            for profile in &self.snapshot.config.profiles {
                                let label = format!(
                                    "{} ({}@{})",
                                    profile.name, profile.username, profile.host
                                );
                                if ui
                                    .selectable_label(
                                        self.selected_profile_id.as_deref()
                                            == Some(profile.id.as_str()),
                                        label,
                                    )
                                    .clicked()
                                {
                                    self.selected_profile_id = Some(profile.id.clone());
                                }
                            }
                        });

                    if ghost_button(ui, icons::PLUS, p.text_secondary)
                        .on_hover_text(txt.t("新增服务器 Profile", "Add Server Profile"))
                        .clicked()
                    {
                        self.profile_form = Some(ProfileFormState {
                            ssh_port: "22".to_string(),
                            username: "ubuntu".to_string(),
                            key_path: "~/.ssh/id_rsa".to_string(),
                            ..Default::default()
                        });
                    }

                    // Subtle Ctrl+K command palette trigger
                    if ghost_button(ui, &format!("{}  Ctrl+K", icons::MAGNIFYING_GLASS), p.text_muted)
                        .on_hover_text(txt.t("全局快捷指令栏 (Ctrl+K)", "Quick Command Bar (Ctrl+K)"))
                        .clicked()
                    {
                        self.agent_view.cmd_palette_open = true;
                        self.agent_view.cmd_palette_query.clear();
                    }

                    // Draggable spacer
                    let drag_w = (ui.available_width() - 104.0).max(24.0);
                    let (_, drag_resp) =
                        ui.allocate_exact_size(Vec2::new(drag_w, 40.0), Sense::click_and_drag());
                    if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }
                    if drag_resp.double_clicked() {
                        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
                    }

                    // Minimal window controls
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(icons::X).size(14.0).color(p.text_secondary),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(30.0, 26.0))
                                .corner_radius(CornerRadius::same(7)),
                            )
                            .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(icons::SQUARE)
                                        .size(11.5)
                                        .color(p.text_secondary),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(30.0, 26.0))
                                .corner_radius(CornerRadius::same(7)),
                            )
                            .clicked()
                        {
                            let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                            ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
                        }
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(icons::MINUS)
                                        .size(14.0)
                                        .color(p.text_secondary),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(30.0, 26.0))
                                .corner_radius(CornerRadius::same(7)),
                            )
                            .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                        }
                    });
                });
    }

    fn render_sidebar(&mut self, ui: &mut Ui, p: &Palette, txt: &Text) {
        let rect = ui.max_rect();
        ui.painter().line_segment(
            [
                Pos2::new(rect.right(), rect.top()),
                Pos2::new(rect.right(), rect.bottom()),
            ],
            Stroke::new(1.0_f32, p.border),
        );

        let active_tunnels = self
            .snapshot
            .tunnels
            .iter()
            .filter(|t| matches!(t.state, TunnelState::Connected))
            .count();
        let container_count = self.snapshot.containers.len();

        ui.add_space(6.0);
        ui.label(
            RichText::new(txt.t("工作区", "WORKSPACE"))
                .size(10.5)
                .color(p.text_muted)
                .strong(),
        );
        ui.add_space(4.0);

        let prev_tab = self.active_tab;
        self.render_nav_item(
            ui,
            ActiveTab::Overview,
            icons::SQUARES_FOUR,
            txt.t("总览与隧道", "Overview"),
            Some((
                active_tunnels.to_string(),
                if active_tunnels > 0 { p.success } else { p.text_muted },
            )),
            p,
        );
        self.render_nav_item(
            ui,
            ActiveTab::Docker,
            icons::STACK,
            txt.t("容器与磁盘", "Containers"),
            if container_count > 0 {
                Some((container_count.to_string(), p.text_muted))
            } else {
                None
            },
            p,
        );
        self.render_nav_item(
            ui,
            ActiveTab::Diagnostics,
            icons::LIST_BULLETS,
            txt.t("诊断日志", "Diagnostics"),
            None,
            p,
        );

        ui.add_space(16.0);
        ui.label(
            RichText::new(txt.t("数据与智能", "DATA & AI"))
                .size(10.5)
                .color(p.text_muted)
                .strong(),
        );
        ui.add_space(4.0);

        self.render_nav_item(
            ui,
            ActiveTab::DataQuery,
            icons::DATABASE,
            txt.t("轻量查库", "Data Query"),
            None,
            p,
        );
        self.render_nav_item(
            ui,
            ActiveTab::Sync,
            icons::GIT_DIFF,
            txt.t("数据同步", "Data Sync"),
            None,
            p,
        );
        self.render_nav_item(
            ui,
            ActiveTab::Agent,
            icons::SPARKLE,
            txt.t("运维 Agent", "Ops Agent"),
            None,
            p,
        );

        if self.active_tab != prev_tab {
            self.ipc.send(IpcRequest::SetMonitorViewActive {
                active: self.active_tab == ActiveTab::Docker,
            });
        }

        // Bottom: Mini Server RAM Health Card + Theme/Language toggle
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let (t_icon, t_label) = if p.is_dark {
                    (icons::SUN, txt.t("浅色", "Light"))
                } else {
                    (icons::MOON, txt.t("深色", "Dark"))
                };
                if ghost_button(ui, &format!("{t_icon}  {t_label}"), p.text_secondary).clicked() {
                    self.theme_mode = if p.is_dark {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    };
                    self.theme_dirty = true;
                    let mut ui_cfg = self.snapshot.config.ui.clone();
                    ui_cfg.theme = self.theme_mode;
                    self.ipc.send(IpcRequest::UpdateUiConfig { ui: ui_cfg });
                }

                let lang_text = match self.language {
                    UiLanguage::ZhCn => format!("{}  EN", icons::TRANSLATE),
                    UiLanguage::EnUs => format!("{}  中文", icons::TRANSLATE),
                };
                if ghost_button(ui, &lang_text, p.text_secondary).clicked() {
                    self.language = match self.language {
                        UiLanguage::ZhCn => UiLanguage::EnUs,
                        UiLanguage::EnUs => UiLanguage::ZhCn,
                    };
                    let mut ui_cfg = self.snapshot.config.ui.clone();
                    ui_cfg.language = self.language;
                    self.ipc.send(IpcRequest::UpdateUiConfig { ui: ui_cfg });
                }

                let auto_on = self.snapshot.config.ui.auto_launch;
                if ghost_button(
                    ui,
                    icons::ROCKET_LAUNCH,
                    if auto_on { p.success } else { p.text_muted },
                )
                .on_hover_text(if auto_on {
                    txt.t("开机自启：已开启", "Auto-launch: ON")
                } else {
                    txt.t("开机自启：已关闭", "Auto-launch: OFF")
                })
                .clicked()
                {
                    let mut ui_cfg = self.snapshot.config.ui.clone();
                    ui_cfg.auto_launch = !auto_on;
                    self.snapshot.config.ui.auto_launch = !auto_on;
                    self.ipc.send(IpcRequest::UpdateUiConfig { ui: ui_cfg });
                    self.show_toast(
                        if !auto_on {
                            txt.t("已开启开机自启", "Auto-launch enabled")
                        } else {
                            txt.t("已关闭开机自启", "Auto-launch disabled")
                        },
                        false,
                    );
                }
            });

            ui.add_space(6.0);

            // Mini Remote RAM Health Card in sidebar footer (signature Nordic Studio detail!)
            let active_pid = self.current_profile_id();
            let metrics = active_pid
                .as_deref()
                .and_then(|pid| self.snapshot.metrics.iter().find(|m| m.profile_id == pid));

            let (mem_pct, mem_used, mem_total) = metrics
                .map(|m| (m.mem_usage_percent(), m.mem_used_mb, m.mem_total_mb))
                .unwrap_or((0.0, 0, 0));
            let mem_color = if mem_pct >= 85.0 {
                p.danger
            } else if mem_pct >= 70.0 {
                p.warning
            } else {
                p.success
            };

            Frame::new()
                .fill(p.bg_card)
                .stroke(Stroke::new(1.0_f32, p.border))
                .corner_radius(CornerRadius::same(11))
                .inner_margin(Margin::same(11))
                .shadow(if p.is_dark {
                    Shadow::NONE
                } else {
                    Shadow {
                        offset: [0, 2],
                        blur: 8,
                        spread: 0,
                        color: Color32::from_black_alpha(10),
                    }
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), 52.0),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(txt.t("云端底座内存", "Remote RAM"))
                                        .size(11.5)
                                        .color(p.text_secondary),
                                );
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(bold_text(
                                        if mem_total > 0 {
                                            format!("{mem_pct:.1}%")
                                        } else {
                                            "--".to_string()
                                        },
                                        11.5,
                                        mem_color,
                                    ));
                                });
                            });
                            ui.add_space(4.0);
                            slim_progress_bar(ui, mem_pct / 100.0, mem_color, p);
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                let used_s = if mem_total > 0 {
                                    format!("{mem_used} MB")
                                } else {
                                    "--".to_string()
                                };
                                let tot_s = if mem_total > 0 {
                                    format!("{:.1} GB", mem_total as f32 / 1024.0)
                                } else {
                                    "--".to_string()
                                };
                                ui.label(RichText::new(used_s).monospace().size(10.5).color(p.text_muted));
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(RichText::new(tot_s).monospace().size(10.5).color(p.text_muted));
                                });
                            });
                        },
                    );
                });
        });
    }

    fn render_nav_item(
        &mut self,
        ui: &mut Ui,
        tab: ActiveTab,
        icon: &str,
        label: &str,
        badge: Option<(String, Color32)>,
        p: &Palette,
    ) {
        let selected = self.active_tab == tab;
        let fill = if selected {
            p.bg_nav_active
        } else {
            Color32::TRANSPARENT
        };
        let shadow = if selected && !p.is_dark {
            Shadow {
                offset: [0, 1],
                blur: 4,
                spread: 0,
                color: Color32::from_black_alpha(12),
            }
        } else {
            Shadow::NONE
        };

        let resp = Frame::new()
            .fill(fill)
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 7))
            .shadow(shadow)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 9.0;
                    ui.label(RichText::new(icon).size(15.0).color(if selected {
                        p.text_primary
                    } else {
                        p.text_muted
                    }));
                    ui.label(RichText::new(label).size(12.5).color(if selected {
                        p.text_primary
                    } else {
                        p.text_secondary
                    }));
                    if let Some((btext, bcolor)) = badge {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                RichText::new(btext)
                                    .monospace()
                                    .size(11.0)
                                    .strong()
                                    .color(bcolor),
                            );
                        });
                    }
                });
            })
            .response
            .interact(Sense::click());

        if resp.clicked() {
            self.active_tab = tab;
        }
    }

    fn render_overview_view(&mut self, ui: &mut Ui, p: &Palette, txt: &Text) {
        let active_pid = self.current_profile_id();

        // Editorial Page Header + Compact Action Buttons
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(bold_text(
                    txt.t("总览与 SSH 隧道", "Overview & SSH Tunnels"),
                    18.5,
                    p.text_primary,
                ));
                ui.label(
                    RichText::new(txt.t(
                        "主会话复用中 · 断网与休眠自动重连已就绪",
                        "Multiplexed primary SSH session · Auto-reconnect enabled",
                    ))
                    .size(12.0)
                    .color(p.text_secondary),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if soft_button(ui, icons::POWER, txt.t("断开全部", "Stop All"), p.danger, p)
                    .clicked()
                {
                    self.ipc.send(IpcRequest::StopAllTunnels);
                }
                if let Some(pid) = active_pid.clone() {
                    if soft_button(
                        ui,
                        icons::TERMINAL_WINDOW,
                        txt.t("终端 SSH", "Terminal"),
                        p.text_primary,
                        p,
                    )
                    .clicked()
                    {
                        self.ipc
                            .send(IpcRequest::OpenSystemTerminal { profile_id: pid.clone() });
                    }
                    if soft_button(
                        ui,
                        icons::LIGHTNING,
                        txt.t("测速", "Test"),
                        p.text_primary,
                        p,
                    )
                    .clicked()
                    {
                        self.ipc
                            .send(IpcRequest::TestConnection { profile_id: pid.clone() });
                    }
                    if primary_button(ui, icons::SHIELD_CHECK, txt.t("一键自检", "Preflight"), p)
                        .clicked()
                    {
                        self.ipc.send(IpcRequest::RunPreflight { profile_id: pid });
                    }
                }
            });
        });

        ui.add_space(16.0);

        // Top Bento Row: 3 Elevated White Telemetry Cards
        let metrics = active_pid
            .as_deref()
            .and_then(|pid| self.snapshot.metrics.iter().find(|m| m.profile_id == pid))
            .cloned();

        ui.columns(3, |cols| {
            let cpu = metrics.as_ref().map(|m| m.cpu_percent).unwrap_or(0.0);
            let cpu_pts: Vec<f32> = metrics
                .as_ref()
                .map(|m| m.trend.iter().map(|pt| pt.cpu_percent).collect())
                .unwrap_or_default();
            bento_card(p).show(&mut cols[0], |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(txt.t("CPU 负载", "CPU Load")).size(12.0).color(p.text_secondary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        mono_tag(ui, txt.t("实时", "Live"), p);
                    });
                });
                ui.add_space(2.0);
                ui.label(bold_text(format!("{cpu:.1}%"), 24.0, p.text_primary));
                ui.add_space(6.0);
                sparkline(ui, &cpu_pts, 100.0, p.accent, 38.0, p);
            });

            let mem_pct = metrics.as_ref().map(|m| m.mem_usage_percent()).unwrap_or(0.0);
            let mem_sub = metrics
                .as_ref()
                .map(|m| format!("{} / {} MB", m.mem_used_mb, m.mem_total_mb))
                .unwrap_or_else(|| "-- / -- MB".to_string());
            let mem_pts: Vec<f32> = metrics
                .as_ref()
                .map(|m| m.trend.iter().map(|pt| pt.mem_percent).collect())
                .unwrap_or_default();
            let mem_color = if mem_pct >= 85.0 {
                p.danger
            } else if mem_pct >= 70.0 {
                p.warning
            } else {
                p.success
            };
            bento_card(p).show(&mut cols[1], |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(txt.t("内存水位", "Memory")).size(12.0).color(p.text_secondary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(mem_sub).monospace().size(11.0).color(p.text_muted));
                    });
                });
                ui.add_space(2.0);
                ui.label(bold_text(format!("{mem_pct:.1}%"), 24.0, mem_color));
                ui.add_space(6.0);
                sparkline(ui, &mem_pts, 100.0, mem_color, 38.0, p);
            });

            let (disk_pct, disk_sub, swap_sub) = metrics
                .as_ref()
                .map(|m| {
                    let dp = if m.disk_total_gb > 0.0 {
                        (m.disk_used_gb / m.disk_total_gb) * 100.0
                    } else {
                        0.0
                    };
                    (
                        dp,
                        format!("{:.1} / {:.1} GB", m.disk_used_gb, m.disk_total_gb),
                        format!("Swap {} / {} MB", m.swap_used_mb, m.swap_total_mb),
                    )
                })
                .unwrap_or((0.0, "-- / -- GB".to_string(), "Swap --".to_string()));
            bento_card(p).show(&mut cols[2], |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(txt.t("系统盘 & Swap", "Disk & Swap")).size(12.0).color(p.text_secondary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(disk_sub).monospace().size(11.0).color(p.text_muted));
                    });
                });
                ui.add_space(2.0);
                ui.label(bold_text(format!("{disk_pct:.1}%"), 24.0, p.text_primary));
                ui.add_space(10.0);
                slim_progress_bar(ui, disk_pct / 100.0, p.accent, p);
                ui.add_space(8.0);
                ui.label(RichText::new(swap_sub).monospace().size(11.0).color(p.text_muted));
            });
        });

        ui.add_space(20.0);

        if self.snapshot.config.profiles.is_empty() {
            bento_card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_space(18.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(icons::PLUGS_CONNECTED).size(28.0).color(p.text_muted));
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(txt.t("尚未配置服务器 Profile", "No Server Profile Yet"))
                            .size(15.0)
                            .strong(),
                    );
                    ui.add_space(6.0);
                    if primary_button(
                        ui,
                        icons::DOWNLOAD_SIMPLE,
                        txt.t("导入 ~/.ssh/config", "Import ~/.ssh/config"),
                        p,
                    )
                    .clicked()
                    {
                        self.ipc.send(IpcRequest::ImportSshConfig { path: None });
                    }
                });
                ui.add_space(18.0);
            });
            return;
        }

        let Some(profile) = active_pid
            .as_deref()
            .and_then(|pid| self.snapshot.config.profiles.iter().find(|pr| pr.id == pid))
            .cloned()
        else {
            return;
        };

        // Tunnel Grid Section Header
        ui.horizontal(|ui| {
            ui.label(bold_text(
                txt.t("端口转发服务", "Port Forwarding Services"),
                14.0,
                p.text_primary,
            ));
            ui.label(
                RichText::new(format!("· {} 条规则", profile.tunnels.len()))
                    .size(12.0)
                    .color(p.text_muted),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ghost_button(
                    ui,
                    &format!("{}  {}", icons::PLUS, txt.t("新增转发", "Add Rule")),
                    p.text_primary,
                )
                .clicked()
                {
                    self.tunnel_form = Some(TunnelFormState {
                        profile_id: profile.id.clone(),
                        mode: ForwardMode::Local,
                        service: ServiceKind::Postgres,
                        local_port: "5432".to_string(),
                        remote_port: "5432".to_string(),
                        auto_wake_container: true,
                        ..Default::default()
                    });
                }
                if ghost_button(
                    ui,
                    &format!("{}  {}", icons::DOWNLOAD_SIMPLE, txt.t("导入 ~/.ssh/config", "Import SSH Config")),
                    p.text_secondary,
                )
                .clicked()
                {
                    self.ipc.send(IpcRequest::ImportSshConfig { path: None });
                }
            });
        });

        ui.add_space(8.0);

        // 2x2 Elevated Bento Tunnel Cards with vivid colored service badges!
        for pair in profile.tunnels.chunks(2) {
            ui.columns(2, |cols| {
                for (col_idx, rule) in pair.iter().enumerate() {
                    let runtime = self
                        .snapshot
                        .tunnels
                        .iter()
                        .find(|t| t.profile_id == profile.id && t.tunnel_id == rule.id);
                    let connected_since = runtime.and_then(|r| r.connected_since);

                    let (is_running, status_footer, status_color) = match runtime.map(|r| &r.state)
                    {
                        Some(TunnelState::Connected) => {
                            let rt = runtime.unwrap();
                            let probe_tag = match rt.service_healthy {
                                Some(true) => " · 服务活",
                                Some(false) => " · 服务未就绪",
                                None => "",
                            };
                            (
                                true,
                                format!(
                                    "●  ↑ {} · ↓ {}{probe_tag}",
                                    format_rate(rt.tx_rate_bps),
                                    format_rate(rt.rx_rate_bps)
                                ),
                                if rt.service_healthy == Some(false) {
                                    p.warning
                                } else {
                                    p.success
                                },
                            )
                        }
                        Some(TunnelState::Connecting) => {
                            (true, txt.t("●  正在建立 SSH 通道...", "●  Connecting...").to_string(), p.warning)
                        }
                        Some(TunnelState::Reconnecting { attempt }) => (
                            true,
                            format!("●  自动重连中 (#{attempt})"),
                            p.warning,
                        ),
                        Some(TunnelState::Error { message }) => {
                            (false, format!("●  {message}"), p.danger)
                        }
                        _ => {
                            let hint = if rule.auto_wake_container {
                                txt.t("空闲 · 自动唤醒容器已开启", "Idle · Auto-wake enabled")
                            } else {
                                txt.t("空闲 · 点击右侧开关启动", "Idle · Toggle to start")
                            };
                            (false, hint.to_string(), p.text_muted)
                        }
                    };

                    let mode_badge = match rule.mode {
                        ForwardMode::Local => "-L",
                        ForwardMode::Remote => "-R",
                        ForwardMode::DynamicSocks5 => "-D",
                    };

                    bento_card(p).show(&mut cols[col_idx], |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            service_badge(ui, rule.service);
                            ui.add_space(4.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 3.0;
                                ui.horizontal(|ui| {
                                    ui.label(bold_text(&rule.name, 14.0, p.text_primary));
                                    mono_tag(ui, mode_badge, p);
                                });
                                let route = match rule.mode {
                                    ForwardMode::Local => format!(
                                        "{}:{} → {}",
                                        rule.local_host, rule.local_port, rule.remote_port
                                    ),
                                    ForwardMode::Remote => format!(
                                        "{}:{} ← {}",
                                        rule.local_host, rule.local_port, rule.remote_port
                                    ),
                                    ForwardMode::DynamicSocks5 => {
                                        format!("SOCKS5 {}:{}", rule.local_host, rule.local_port)
                                    }
                                };
                                ui.label(
                                    RichText::new(route)
                                        .monospace()
                                        .size(11.5)
                                        .color(p.text_secondary),
                                );
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if toggle_switch(ui, is_running, p).clicked() {
                                        if is_running {
                                            self.ipc.send(IpcRequest::StopTunnel {
                                                profile_id: profile.id.clone(),
                                                tunnel_id: rule.id.clone(),
                                            });
                                        } else {
                                            self.ipc.send(IpcRequest::StartTunnel {
                                                profile_id: profile.id.clone(),
                                                tunnel_id: rule.id.clone(),
                                            });
                                        }
                                    }
                                },
                            );
                        });

                        ui.add_space(10.0);
                        hairline_divider(ui, p);
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&status_footer)
                                    .monospace()
                                    .size(11.0)
                                    .color(status_color),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let right_label = if is_running {
                                        format_uptime(connected_since)
                                    } else {
                                        txt.t("已停止", "Stopped").to_string()
                                    };
                                    ui.label(
                                        RichText::new(right_label)
                                            .monospace()
                                            .size(11.0)
                                            .color(p.text_muted),
                                    );

                                    // Quick external client & copy connection URL buttons on DB/UI tunnel cards
                                    let linked_db = match rule.service {
                                        ServiceKind::Postgres => Some(DbKind::Postgres),
                                        ServiceKind::Redis => Some(DbKind::Redis),
                                        ServiceKind::Neo4jHttp | ServiceKind::Neo4jBolt => {
                                            Some(DbKind::Neo4j)
                                        }
                                        _ => None,
                                    };
                                    if let Some(dbk) = linked_db {
                                        if ghost_button(ui, icons::ARROW_SQUARE_OUT, p.text_muted)
                                            .on_hover_text(txt.t("一键拉起隧道并打开外部工具", "Auto-start tunnel & launch external tool"))
                                            .clicked()
                                        {
                                            self.ipc.send(IpcRequest::LaunchExternalClient {
                                                profile_id: profile.id.clone(),
                                                db_kind: dbk,
                                            });
                                            self.show_toast(
                                                txt.t("正在检查隧道并唤起外部工具...", "Launching external tool..."),
                                                false,
                                            );
                                        }
                                        if ghost_button(ui, icons::COPY, p.text_muted)
                                            .on_hover_text(txt.t("复制本地连接串", "Copy local connection URL"))
                                            .clicked()
                                        {
                                            let url = connection_url_for(&profile, dbk);
                                            ui.ctx().copy_text(url.clone());
                                            self.show_toast(format!("已复制: {url}"), false);
                                        }
                                    }
                                },
                            );
                        });
                    });
                }
            });
            ui.add_space(12.0);
        }
    }

    fn render_docker_view(&mut self, ui: &mut Ui, p: &Palette, txt: &Text) {
        let active_pid = self.current_profile_id();

        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    RichText::new(txt.t("Docker 容器与磁盘看护", "Docker Containers & Disk"))
                        .size(17.5)
                        .strong()
                        .color(p.text_primary),
                );
                ui.label(
                    RichText::new(txt.t(
                        "仅在打开本页时按需采集容器级资源占用，关闭即停省算力",
                        "Per-container stats collected on demand while this tab is open",
                    ))
                    .size(12.0)
                    .color(p.text_secondary),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(pid) = active_pid.clone() {
                    if soft_button(ui, icons::BROOM, txt.t("安全清理", "Safe Prune"), p.warning, p)
                        .clicked()
                    {
                        self.confirm_prune_profile = Some(pid.clone());
                    }
                    if soft_button(
                        ui,
                        icons::HARD_DRIVE,
                        txt.t("检查磁盘", "Check Disk"),
                        p.text_primary,
                        p,
                    )
                    .clicked()
                    {
                        self.ipc
                            .send(IpcRequest::QueryDockerDiskUsage { profile_id: pid });
                    }
                }
            });
        });

        ui.add_space(14.0);

        if let Some(df) = &self.docker_disk {
            bento_card(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::HARD_DRIVE).size(18.0).color(p.warning));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        ui.label(
                            RichText::new(format!(
                                "镜像 {}（可回收 {}） · 构建缓存 {}",
                                df.images_size, df.images_reclaimable, df.build_cache_size
                            ))
                            .size(13.0)
                            .strong(),
                        );
                        ui.label(
                            RichText::new(txt.t(
                                "安全清理仅回收悬空镜像与构建缓存，绝不触碰数据卷（Volumes）",
                                "Safe prune only reclaims dangling images and build cache; volumes are protected",
                            ))
                            .size(11.5)
                            .color(p.text_muted),
                        );
                    });
                });
            });
            ui.add_space(12.0);
        }

        if self.snapshot.containers.is_empty() {
            subtle_card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(txt.t(
                        "尚未采集到远端容器，连接服务器后将自动展示。",
                        "No remote containers reported yet.",
                    ))
                    .color(p.text_secondary),
                );
            });
            return;
        }

        let pid_for_actions = active_pid.unwrap_or_default();
        grouped_list_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            for (idx, c) in self.snapshot.containers.iter().enumerate() {
                if idx > 0 {
                    hairline_divider(ui, p);
                }
                let running = c.state == "running";
                let (st_text, st_color) = if c.oom_killed {
                    ("OOMKilled", p.danger)
                } else if running {
                    (txt.t("运行中", "Running"), p.success)
                } else {
                    (txt.t("已停止", "Stopped"), p.text_muted)
                };

                Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(icons::CUBE)
                                    .size(15.0)
                                    .color(if running { p.success } else { p.text_muted }),
                            );
                            ui.label(
                                RichText::new(&c.name)
                                    .size(13.0)
                                    .strong()
                                    .color(p.text_primary),
                            );
                            status_pill(ui, st_text, st_color, p);
                            mono_tag(ui, &c.image, p);

                            if running {
                                if let (Some(cpu), Some(mem_used)) = (c.cpu_percent, c.mem_used_mb) {
                                    let limit_str = c
                                        .mem_limit_mb
                                        .map(|l| format!("{mem_used}/{l}MB"))
                                        .unwrap_or_else(|| format!("{mem_used}MB"));
                                    ui.label(
                                        RichText::new(format!("{cpu:.1}% · {limit_str}"))
                                            .monospace()
                                            .size(11.0)
                                            .color(p.text_muted),
                                    );
                                }
                            }

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ghost_button(
                                        ui,
                                        &format!("{} {}", icons::FILE_TEXT, txt.t("日志", "Logs")),
                                        p.text_secondary,
                                    )
                                    .clicked()
                                    {
                                        self.ipc.send(IpcRequest::GetContainerLogs {
                                            profile_id: pid_for_actions.clone(),
                                            container_name: c.name.clone(),
                                            tail: 100,
                                        });
                                    }
                                    if running {
                                        if ghost_button(
                                            ui,
                                            &format!("{} {}", icons::ARROWS_CLOCKWISE, txt.t("重启", "Restart")),
                                            p.text_secondary,
                                        )
                                        .clicked()
                                        {
                                            self.ipc.send(IpcRequest::DockerAction {
                                                profile_id: pid_for_actions.clone(),
                                                container_name: c.name.clone(),
                                                op: DockerOp::Restart,
                                            });
                                        }
                                        if ghost_button(
                                            ui,
                                            &format!("{} {}", icons::STOP, txt.t("停止", "Stop")),
                                            p.danger,
                                        )
                                        .clicked()
                                        {
                                            self.ipc.send(IpcRequest::DockerAction {
                                                profile_id: pid_for_actions.clone(),
                                                container_name: c.name.clone(),
                                                op: DockerOp::Stop,
                                            });
                                        }
                                    } else if ghost_button(
                                        ui,
                                        &format!("{} {}", icons::PLAY, txt.t("启动", "Start")),
                                        p.success,
                                    )
                                    .clicked()
                                    {
                                        self.ipc.send(IpcRequest::DockerAction {
                                            profile_id: pid_for_actions.clone(),
                                            container_name: c.name.clone(),
                                            op: DockerOp::Start,
                                        });
                                    }
                                },
                            );
                        });
                    });
            }
        });
    }

    fn render_diagnostics_view(&mut self, ui: &mut Ui, p: &Palette, txt: &Text) {
        ui.label(
            RichText::new(txt.t("实时诊断日志", "Live Diagnostics"))
                .size(17.5)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(12.0);
        bento_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.snapshot.recent_logs.is_empty() {
                ui.label(
                    RichText::new(txt.t("暂无日志记录。", "No diagnostic entries yet."))
                        .color(p.text_muted),
                );
            } else {
                for entry in self.snapshot.recent_logs.iter().rev() {
                    let (lvl, color) = match entry.level {
                        DiagnosticLevel::Info => ("INFO", p.accent),
                        DiagnosticLevel::Warn => ("WARN", p.warning),
                        DiagnosticLevel::Error => ("ERR ", p.danger),
                    };
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(entry.timestamp.format("%H:%M:%S").to_string())
                                .monospace()
                                .size(11.5)
                                .color(p.text_muted),
                        );
                        ui.label(RichText::new(lvl).monospace().size(11.5).color(color).strong());
                        mono_tag(ui, &entry.source, p);
                        ui.label(RichText::new(&entry.message).size(12.0).color(p.text_primary));
                    });
                }
            }
        });
    }

    fn render_floating_toast(&mut self, ctx: &egui::Context, p: &Palette) {
        let Some(notice) = &self.toast else {
            return;
        };
        let ttl = if notice.is_error {
            Duration::from_secs(7)
        } else {
            Duration::from_secs(4)
        };
        let elapsed = notice.created_at.elapsed();
        if elapsed >= ttl {
            self.toast = None;
            return;
        }
        ctx.request_repaint_after(ttl.saturating_sub(elapsed));

        let msg = notice.message.clone();
        let is_err = notice.is_error;
        let color = if is_err { p.danger } else { p.success };
        let icon = if is_err {
            icons::WARNING_CIRCLE
        } else {
            icons::CHECK_CIRCLE
        };

        let mut dismiss = false;
        egui::Area::new(egui::Id::new("floating_toast_area"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-22.0, -20.0))
            .show(ctx, |ui| {
                Frame::new()
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(11))
                    .inner_margin(Margin::symmetric(14, 10))
                    .shadow(Shadow {
                        offset: [0, 8],
                        blur: 24,
                        spread: 0,
                        color: Color32::from_black_alpha(if p.is_dark { 110 } else { 28 }),
                    })
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            ui.label(RichText::new(icon).size(15.0).color(color));
                            ui.label(RichText::new(&msg).size(12.5).color(p.text_primary));
                            if ghost_button(ui, icons::X, p.text_muted).clicked() {
                                dismiss = true;
                            }
                        });
                    });
            });
        if dismiss {
            self.toast = None;
        }
    }

    fn render_modal_backdrop(&self, ctx: &egui::Context, p: &Palette) {
        let screen = ctx.screen_rect();
        egui::Area::new(egui::Id::new("modal_backdrop_scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(screen.min)
            .show(ctx, |ui| {
                let (_rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
                ui.painter().rect_filled(
                    screen,
                    CornerRadius::same(14),
                    Color32::from_black_alpha(if p.is_dark { 145 } else { 68 }),
                );
            });
    }

    fn render_modals(&mut self, ctx: &egui::Context, p: &Palette, txt: &Text) {
        let has_modal = !self.snapshot.pending_prompts.is_empty()
            || self.preflight_modal.is_some()
            || self.container_logs_modal.is_some()
            || self.confirm_prune_profile.is_some()
            || self.profile_form.is_some()
            || self.tunnel_form.is_some()
            || self.data_view.settings_modal.is_some();

        if has_modal {
            self.render_modal_backdrop(ctx, p);
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.preflight_modal = None;
                self.container_logs_modal = None;
                self.confirm_prune_profile = None;
                self.profile_form = None;
                self.tunnel_form = None;
                self.data_view.settings_modal = None;
            }
        }

        // 1. Security confirmation modal (title_bar(false) modern Nordic sheet)
        if let Some(prompt) = self.snapshot.pending_prompts.first().cloned() {
            egui::Window::new("security_prompt_modal")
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
                        .inner_margin(Margin::same(20))
                        .shadow(p.card_shadow),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(bold_text(
                            txt.t("安全确认", "Security Confirmation"),
                            15.5,
                            p.text_primary,
                        ));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ghost_button(ui, icons::X, p.text_muted).clicked() {
                                self.ipc.send(IpcRequest::ResolvePrompt {
                                    prompt_id: prompt.id.clone(),
                                    approved: false,
                                });
                            }
                        });
                    });
                    ui.add_space(10.0);

                    match &prompt.detail {
                        PromptKind::HostKeyVerify {
                            host,
                            port,
                            algorithm,
                            fingerprint_sha256,
                            fingerprint_changed,
                            ..
                        } => {
                            if *fingerprint_changed {
                                status_pill(
                                    ui,
                                    txt.t("警告：服务器指纹已变更", "WARNING: Host Key Changed"),
                                    p.danger,
                                    p,
                                );
                            } else {
                                status_pill(
                                    ui,
                                    txt.t("首次连接指纹确认", "Verify New SSH Host Key"),
                                    p.warning,
                                    p,
                                );
                            }
                            ui.add_space(10.0);
                            ui.label(
                                RichText::new(format!("{host}:{port}  ({algorithm})"))
                                    .size(13.0)
                                    .color(p.text_secondary),
                            );
                            ui.add_space(6.0);
                            subtle_card_frame(p).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(RichText::new(fingerprint_sha256).monospace().size(11.5));
                            });
                        }
                        PromptKind::L3Approval {
                            action,
                            target,
                            summary,
                        } => {
                            status_pill(ui, "L3 高危操作审批", p.danger, p);
                            ui.add_space(10.0);
                            ui.label(bold_text(format!("{action}  →  {target}"), 13.5, p.text_primary));
                            ui.label(RichText::new(summary).color(p.text_secondary));
                        }
                    }
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_button(ui, icons::CHECK, txt.t("信任并继续", "Approve"), p)
                                .clicked()
                            {
                                self.ipc.send(IpcRequest::ResolvePrompt {
                                    prompt_id: prompt.id.clone(),
                                    approved: true,
                                });
                            }
                            if soft_button(ui, icons::X, txt.t("拒绝", "Reject"), p.text_secondary, p)
                                .clicked()
                            {
                                self.ipc.send(IpcRequest::ResolvePrompt {
                                    prompt_id: prompt.id.clone(),
                                    approved: false,
                                });
                            }
                        });
                    });
                });
        }

        // 2. Preflight Doctor modal
        if let Some(report) = self.preflight_modal.clone() {
            let mut close_it = false;
            egui::Window::new("preflight_modal")
                .order(egui::Order::Foreground)
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(500.0)
                .frame(
                    Frame::new()
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0_f32, p.border_strong))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(20))
                        .shadow(p.card_shadow),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(bold_text(
                            txt.t("开发环境一键自检", "Environment Preflight"),
                            15.5,
                            p.text_primary,
                        ));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ghost_button(ui, icons::X, p.text_muted).clicked() {
                                close_it = true;
                            }
                        });
                    });
                    ui.add_space(12.0);
                    for item in &report.items {
                        subtle_card_frame(p).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                status_pill(
                                    ui,
                                    if item.ok { "PASS" } else { "FAIL" },
                                    if item.ok { p.success } else { p.danger },
                                    p,
                                );
                                ui.label(bold_text(&item.step, 13.0, p.text_primary));
                            });
                            ui.label(RichText::new(&item.detail).size(12.0).color(p.text_secondary));
                            if let Some(hint) = &item.fix_hint {
                                ui.label(
                                    RichText::new(format!("建议: {hint}"))
                                        .size(11.5)
                                        .color(p.warning),
                                );
                            }
                        });
                        ui.add_space(6.0);
                    }
                });
            if close_it {
                self.preflight_modal = None;
            }
        }

        // 3. Container logs modal
        if let Some((cname, logs)) = self.container_logs_modal.clone() {
            let mut close_it = false;
            egui::Window::new("container_logs_modal")
                .order(egui::Order::Foreground)
                .title_bar(false)
                .resizable(true)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_size([720.0, 440.0])
                .frame(
                    Frame::new()
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0_f32, p.border_strong))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(18))
                        .shadow(p.card_shadow),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(bold_text(format!("容器日志 · {cname}"), 14.5, p.text_primary));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ghost_button(ui, icons::X, p.text_muted).clicked() {
                                close_it = true;
                            }
                        });
                    });
                    ui.add_space(10.0);
                    subtle_card_frame(p).show(ui, |ui| {
                        ScrollArea::both()
                            .max_height(360.0)
                            .stick_to_bottom(true)
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&logs)
                                        .monospace()
                                        .size(11.5)
                                        .color(p.text_secondary),
                                );
                            });
                    });
                });
            if close_it {
                self.container_logs_modal = None;
            }
        }

        // 4. Safe Docker Prune confirmation modal
        if let Some(pid) = self.confirm_prune_profile.clone() {
            egui::Window::new("prune_confirm_modal")
                .order(egui::Order::Foreground)
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(430.0)
                .frame(
                    Frame::new()
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0_f32, p.border_strong))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(Margin::same(20))
                        .shadow(p.card_shadow),
                )
                .show(ctx, |ui| {
                    ui.label(bold_text(
                        txt.t("确认安全清理 Docker 缓存", "Confirm Safe Docker Prune"),
                        15.0,
                        p.text_primary,
                    ));
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new(txt.t(
                            "将执行 `docker image prune -f && docker builder prune -f` 清理悬空镜像与构建缓存。\n\n安全保证：绝不会清理任何数据卷（Volumes）或运行中容器。",
                            "Runs `docker image prune -f && docker builder prune -f`.\n\nSafety guarantee: Volumes and active containers are never touched.",
                        ))
                        .size(12.5)
                        .color(p.text_secondary),
                    );
                    ui.add_space(16.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_button(ui, icons::BROOM, txt.t("确认清理", "Prune Now"), p)
                                .clicked()
                            {
                                self.ipc.send(IpcRequest::PruneDockerSafe { profile_id: pid });
                                self.confirm_prune_profile = None;
                            }
                            if soft_button(ui, "", txt.t("取消", "Cancel"), p.text_secondary, p)
                                .clicked()
                            {
                                self.confirm_prune_profile = None;
                            }
                        });
                    });
                });
        }

        // 5. Add Server Profile modal (Nordic Studio refined form)
        if let Some(mut form) = self.profile_form.take() {
            let mut keep_open = true;
            let mut submit = false;
            egui::Window::new("profile_form_modal")
                .order(egui::Order::Foreground)
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(460.0)
                .frame(
                    Frame::new()
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0_f32, p.border_strong))
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin::same(22))
                        .shadow(p.card_shadow),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        let (icon_tile, _) =
                            ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                        ui.painter()
                            .rect_filled(icon_tile, CornerRadius::same(10), p.primary_bg);
                        ui.painter().text(
                            icon_tile.center(),
                            egui::Align2::CENTER_CENTER,
                            icons::HARD_DRIVES,
                            egui::FontId::proportional(16.0),
                            p.primary_fg,
                        );
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(bold_text(
                                txt.t("新增服务器 Profile", "New Server Profile"),
                                15.0,
                                p.text_primary,
                            ));
                            ui.label(
                                RichText::new(txt.t(
                                    "支持私钥与系统 ssh-agent，凭据零明文落盘",
                                    "Private key & ssh-agent supported, zero plaintext secrets",
                                ))
                                .size(11.5)
                                .color(p.text_muted),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ghost_button(ui, icons::X, p.text_muted).clicked() {
                                keep_open = false;
                            }
                        });
                    });

                    ui.add_space(16.0);

                    ui.label(RichText::new(txt.t("显示名称", "Display Name")).size(11.5).color(p.text_secondary));
                    ui.add_space(3.0);
                    styled_input(ui, &mut form.name, txt.t("例如：腾讯云开发底座", "e.g. Cloud Dev Server"), false, p);

                    ui.add_space(10.0);
                    ui.columns(3, |cols| {
                        cols[0].vertical(|ui| {
                            ui.label(RichText::new(txt.t("主机 IP / 域名", "Host")).size(11.5).color(p.text_secondary));
                            ui.add_space(3.0);
                            styled_input(ui, &mut form.host, "203.0.113.10", true, p);
                        });
                        cols[1].vertical(|ui| {
                            ui.label(RichText::new(txt.t("登录用户名", "Username")).size(11.5).color(p.text_secondary));
                            ui.add_space(3.0);
                            styled_input(ui, &mut form.username, "ubuntu", true, p);
                        });
                        cols[2].vertical(|ui| {
                            ui.label(RichText::new(txt.t("SSH 端口", "Port")).size(11.5).color(p.text_secondary));
                            ui.add_space(3.0);
                            styled_input(ui, &mut form.ssh_port, "22", true, p);
                        });
                    });

                    ui.add_space(10.0);
                    ui.label(RichText::new(txt.t("私钥路径（留空则使用系统 ssh-agent）", "Private Key Path (empty = ssh-agent)")).size(11.5).color(p.text_secondary));
                    ui.add_space(3.0);
                    styled_input(ui, &mut form.key_path, "~/.ssh/id_rsa", true, p);

                    ui.add_space(18.0);
                    hairline_divider(ui, p);
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_button(ui, icons::CHECK, txt.t("保存服务器", "Save Server"), p).clicked()
                            {
                                submit = true;
                                keep_open = false;
                            }
                            if soft_button(ui, "", txt.t("取消", "Cancel"), p.text_secondary, p)
                                .clicked()
                            {
                                keep_open = false;
                            }
                        });
                    });
                });

            if submit && !form.host.trim().is_empty() {
                let id = if form.id.is_empty() {
                    form.name
                        .trim()
                        .to_lowercase()
                        .replace(' ', "-")
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                        .collect::<String>()
                } else {
                    form.id.clone()
                };
                let final_id = if id.is_empty() {
                    format!("srv-{}", chrono::Utc::now().timestamp())
                } else {
                    id
                };
                let auth = if form.key_path.trim().is_empty() {
                    AuthMethod::SshAgent
                } else {
                    AuthMethod::PrivateKey {
                        path: form.key_path.trim().to_string(),
                        passphrase_secret_ref: None,
                    }
                };
                let profile = ServerProfile {
                    id: final_id.clone(),
                    name: if form.name.trim().is_empty() {
                        form.host.trim().to_string()
                    } else {
                        form.name.trim().to_string()
                    },
                    host: form.host.trim().to_string(),
                    ssh_port: form.ssh_port.trim().parse().unwrap_or(22),
                    username: if form.username.trim().is_empty() {
                        "ubuntu".to_string()
                    } else {
                        form.username.trim().to_string()
                    },
                    auth,
                    jump_host_profile_id: None,
                    tunnels: Vec::new(),
                    env_file_path: None,
                    env_cloud_overrides: Default::default(),
                    env_local_overrides: Default::default(),
                    db: Default::default(),
                    sync: Default::default(),
                };
                self.ipc.send(IpcRequest::UpsertProfile { profile });
                self.ipc.send(IpcRequest::GetSnapshot);
                self.selected_profile_id = Some(final_id);
                self.show_toast(txt.t("已保存服务器配置", "Server profile saved"), false);
            } else if keep_open {
                self.profile_form = Some(form);
            }
        }

        // 6. Add Tunnel Rule modal (Nordic Studio refined form with live service badge & segmented controls)
        if let Some(mut form) = self.tunnel_form.take() {
            let mut keep_open = true;
            let mut submit = false;
            egui::Window::new("tunnel_form_modal")
                .order(egui::Order::Foreground)
                .title_bar(false)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(470.0)
                .frame(
                    Frame::new()
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0_f32, p.border_strong))
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(Margin::same(22))
                        .shadow(p.card_shadow),
                )
                .show(ctx, |ui| {
                    // Header with live preview of colored service badge
                    ui.horizontal(|ui| {
                        service_badge(ui, form.service);
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.label(bold_text(
                                txt.t("新增端口转发规则", "New Tunnel Rule"),
                                15.0,
                                p.text_primary,
                            ));
                            let preview_route = match form.mode {
                                ForwardMode::Local => format!(
                                    "127.0.0.1:{}  →  127.0.0.1:{}",
                                    form.local_port, form.remote_port
                                ),
                                ForwardMode::Remote => format!(
                                    "127.0.0.1:{}  ←  127.0.0.1:{}",
                                    form.local_port, form.remote_port
                                ),
                                ForwardMode::DynamicSocks5 => {
                                    format!("SOCKS5  127.0.0.1:{}", form.local_port)
                                }
                            };
                            ui.label(
                                RichText::new(preview_route)
                                    .monospace()
                                    .size(11.5)
                                    .color(p.text_muted),
                            );
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ghost_button(ui, icons::X, p.text_muted).clicked() {
                                keep_open = false;
                            }
                        });
                    });

                    ui.add_space(16.0);

                    // Service preset segmented pills (auto-fills default port!)
                    ui.label(RichText::new(txt.t("服务预设", "Service Preset")).size(11.5).color(p.text_secondary));
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                        let presets = [
                            (ServiceKind::Postgres, "PostgreSQL", "5432"),
                            (ServiceKind::Redis, "Redis", "6379"),
                            (ServiceKind::Neo4jBolt, "Neo4j", "7687"),
                            (ServiceKind::Neo4jHttp, "Neo4j UI", "7474"),
                            (ServiceKind::Socks5, "SOCKS5", "1080"),
                            (ServiceKind::Custom, txt.t("自定义", "Custom"), ""),
                        ];
                        for (kind, label, default_port) in presets {
                            if segment_pill(ui, label, form.service == kind, p).clicked() {
                                form.service = kind;
                                if form.name.is_empty() || presets.iter().any(|(_, l, _)| *l == form.name) {
                                    form.name = label.to_string();
                                }
                                if !default_port.is_empty() {
                                    form.local_port = default_port.to_string();
                                    form.remote_port = default_port.to_string();
                                }
                                if kind == ServiceKind::Socks5 {
                                    form.mode = ForwardMode::DynamicSocks5;
                                } else if form.mode == ForwardMode::DynamicSocks5 {
                                    form.mode = ForwardMode::Local;
                                }
                            }
                        }
                    });

                    ui.add_space(12.0);

                    // Name + Mode side by side
                    ui.columns(2, |cols| {
                        cols[0].vertical(|ui| {
                            ui.label(RichText::new(txt.t("规则名称", "Rule Name")).size(11.5).color(p.text_secondary));
                            ui.add_space(3.0);
                            styled_input(ui, &mut form.name, "PostgreSQL", false, p);
                        });
                        cols[1].vertical(|ui| {
                            ui.label(RichText::new(txt.t("转发模式", "Forward Mode")).size(11.5).color(p.text_secondary));
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                if segment_pill(ui, "-L 本地", form.mode == ForwardMode::Local, p).clicked() {
                                    form.mode = ForwardMode::Local;
                                }
                                if segment_pill(ui, "-R 远程", form.mode == ForwardMode::Remote, p).clicked() {
                                    form.mode = ForwardMode::Remote;
                                }
                                if segment_pill(ui, "-D 代理", form.mode == ForwardMode::DynamicSocks5, p).clicked() {
                                    form.mode = ForwardMode::DynamicSocks5;
                                }
                            });
                        });
                    });

                    ui.add_space(10.0);

                    // Ports 2-column pair
                    ui.columns(2, |cols| {
                        cols[0].vertical(|ui| {
                            ui.label(RichText::new(txt.t("本地监听端口", "Local Port")).size(11.5).color(p.text_secondary));
                            ui.add_space(3.0);
                            styled_input(ui, &mut form.local_port, "5432", true, p);
                        });
                        cols[1].vertical(|ui| {
                            let rlabel = if form.mode == ForwardMode::DynamicSocks5 {
                                txt.t("远端端口（SOCKS5 无需填写）", "Remote Port (unused)")
                            } else {
                                txt.t("远端目标端口", "Remote Port")
                            };
                            ui.label(RichText::new(rlabel).size(11.5).color(p.text_secondary));
                            ui.add_space(3.0);
                            ui.add_enabled_ui(form.mode != ForwardMode::DynamicSocks5, |ui| {
                                styled_input(ui, &mut form.remote_port, "5432", true, p);
                            });
                        });
                    });

                    ui.add_space(12.0);

                    // Inset sub-card for Docker Auto-Wake linkage
                    subtle_card_frame(p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(bold_text(
                                    txt.t("关联远端容器按需唤醒", "Auto-Wake Linked Container"),
                                    12.5,
                                    p.text_primary,
                                ));
                                ui.label(
                                    RichText::new(txt.t(
                                        "启动隧道时若容器已停止，自动执行 docker start",
                                        "Starts linked remote container automatically if stopped",
                                    ))
                                    .size(11.0)
                                    .color(p.text_muted),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if toggle_switch(ui, form.auto_wake_container, p).clicked() {
                                    form.auto_wake_container = !form.auto_wake_container;
                                }
                            });
                        });
                        ui.add_space(8.0);
                        styled_input(
                            ui,
                            &mut form.linked_container,
                            txt.t("容器名，例如 comet-postgres（可选）", "Container name, e.g. postgres (optional)"),
                            true,
                            p,
                        );
                    });

                    ui.add_space(16.0);
                    hairline_divider(ui, p);
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_button(ui, icons::CHECK, txt.t("保存规则", "Save Rule"), p).clicked()
                            {
                                submit = true;
                                keep_open = false;
                            }
                            if soft_button(ui, "", txt.t("取消", "Cancel"), p.text_secondary, p)
                                .clicked()
                            {
                                keep_open = false;
                            }
                        });
                    });
                });

            if submit {
                let local_port: u16 = form.local_port.trim().parse().unwrap_or(5432);
                let remote_port: u16 = form.remote_port.trim().parse().unwrap_or(local_port);
                let id = if form.id.is_empty() {
                    format!("tun-{}-{}", local_port, chrono::Utc::now().timestamp() % 10000)
                } else {
                    form.id.clone()
                };
                let rule = TunnelRule {
                    id,
                    name: if form.name.trim().is_empty() {
                        format!("Port {local_port}")
                    } else {
                        form.name.trim().to_string()
                    },
                    mode: form.mode,
                    service: form.service,
                    local_host: "127.0.0.1".to_string(),
                    local_port,
                    remote_host: "127.0.0.1".to_string(),
                    remote_port,
                    auto_start: false,
                    linked_container: if form.linked_container.trim().is_empty() {
                        None
                    } else {
                        Some(form.linked_container.trim().to_string())
                    },
                    auto_wake_container: form.auto_wake_container,
                    idle_remind_mins: None,
                };
                self.ipc.send(IpcRequest::UpsertTunnel {
                    profile_id: form.profile_id,
                    rule,
                });
                self.ipc.send(IpcRequest::GetSnapshot);
                self.show_toast(txt.t("已保存转发规则", "Tunnel rule saved"), false);
            } else if keep_open {
                self.tunnel_form = Some(form);
            }
        }
    }
}

impl eframe::App for DtmGuiApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_ipc_updates();

        let palette = Palette::for_mode(self.theme_mode, ctx);
        if self.theme_dirty {
            apply_theme(ctx, &palette);
            self.theme_dirty = false;
        }
        let txt = Text::new(self.language);

        // Rounded outer desktop window shell (14px smooth corners on transparent viewport)
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(palette.bg_canvas)
                    .stroke(Stroke::new(1.0_f32, palette.border_strong))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(1)),
            )
            .show(ctx, |ui| {
                egui::TopBottomPanel::top("nordic_titlebar_inner")
                    .exact_height(46.0)
                    .frame(
                        Frame::new()
                            .fill(palette.bg_sidebar)
                            .corner_radius(CornerRadius {
                                nw: 13,
                                ne: 13,
                                sw: 0,
                                se: 0,
                            })
                            .inner_margin(Margin::symmetric(16, 0)),
                    )
                    .show_inside(ui, |ui| {
                        self.render_custom_titlebar_contents(ctx, ui, &palette, &txt);
                    });

                egui::SidePanel::left("nordic_sidebar_inner")
                    .resizable(false)
                    .exact_width(204.0)
                    .frame(
                        Frame::new()
                            .fill(palette.bg_sidebar)
                            .corner_radius(CornerRadius {
                                nw: 0,
                                ne: 0,
                                sw: 13,
                                se: 0,
                            })
                            .inner_margin(Margin::symmetric(12, 12)),
                    )
                    .show_inside(ui, |ui| {
                        self.render_sidebar(ui, &palette, &txt);
                    });

                egui::CentralPanel::default()
                    .frame(
                        Frame::new()
                            .fill(palette.bg_canvas)
                            .corner_radius(CornerRadius {
                                nw: 0,
                                ne: 0,
                                sw: 0,
                                se: 13,
                            })
                            .inner_margin(Margin::symmetric(24, 20)),
                    )
                    .show_inside(ui, |ui| {
                        ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| match self.active_tab {
                                ActiveTab::Overview => {
                                    self.render_overview_view(ui, &palette, &txt)
                                }
                                ActiveTab::Docker => self.render_docker_view(ui, &palette, &txt),
                                ActiveTab::Diagnostics => {
                                    self.render_diagnostics_view(ui, &palette, &txt)
                                }
                                ActiveTab::DataQuery => {
                                    let active_profile = self
                                        .current_profile_id()
                                        .and_then(|pid| {
                                            self.snapshot
                                                .config
                                                .profiles
                                                .iter()
                                                .find(|pr| pr.id == pid)
                                                .cloned()
                                        });
                                    let snippets = self.snapshot.config.snippets.clone();
                                    let tools = self.snapshot.config.external_tools.clone();
                                    let mut pending_toast: Option<(String, bool)> = None;
                                    render_data_query_view(
                                        &mut self.data_view,
                                        active_profile.as_ref(),
                                        &snippets,
                                        &tools,
                                        &self.ipc,
                                        ui,
                                        &palette,
                                        &txt,
                                        |msg, is_err| pending_toast = Some((msg, is_err)),
                                    );
                                    if let Some((msg, is_err)) = pending_toast {
                                        self.show_toast(msg, is_err);
                                    }
                                }
                                ActiveTab::Sync => {
                                    let active_profile = self.current_profile_id().and_then(|pid| {
                                        self.snapshot
                                            .config
                                            .profiles
                                            .iter()
                                            .find(|pr| pr.id == pid)
                                            .cloned()
                                    });
                                    let sync_progress = self.snapshot.sync_progress.clone();
                                    let snapshot_stats = self.snapshot.snapshot_stats.clone();
                                    let mut pending_toast: Option<(String, bool)> = None;
                                    render_sync_view(
                                        &mut self.sync_view,
                                        active_profile.as_ref(),
                                        sync_progress.as_ref(),
                                        &snapshot_stats,
                                        &self.ipc,
                                        ui,
                                        &palette,
                                        &txt,
                                        |msg, is_err| pending_toast = Some((msg, is_err)),
                                    );
                                    if let Some((msg, is_err)) = pending_toast {
                                        self.show_toast(msg, is_err);
                                    }
                                }
                                ActiveTab::Agent => {
                                    let active_pid = self.current_profile_id();
                                    let agent_cfg = self.snapshot.config.agent.clone();
                                    let messages = self.snapshot.agent_messages.clone();
                                    let busy = self.snapshot.agent_busy;
                                    let mut pending_toast: Option<(String, bool)> = None;
                                    render_agent_view(
                                        &mut self.agent_view,
                                        &agent_cfg,
                                        &messages,
                                        busy,
                                        active_pid.as_deref(),
                                        &self.ipc,
                                        ui,
                                        &palette,
                                        &txt,
                                        |msg, is_err| pending_toast = Some((msg, is_err)),
                                    );
                                    if let Some((msg, is_err)) = pending_toast {
                                        self.show_toast(msg, is_err);
                                    }
                                }
                            });
                    });
            });

        self.render_modals(ctx, &palette, &txt);
        {
            let active_profile = self.current_profile_id().and_then(|pid| {
                self.snapshot
                    .config
                    .profiles
                    .iter()
                    .find(|pr| pr.id == pid)
                    .cloned()
            });
            let mut pending_toast: Option<(String, bool)> = None;
            render_db_settings_modal(
                &mut self.data_view,
                active_profile.as_ref(),
                &self.ipc,
                ctx,
                &palette,
                &txt,
                |msg, is_err| pending_toast = Some((msg, is_err)),
            );
            render_sync_modals(
                &mut self.sync_view,
                active_profile.as_ref(),
                &self.ipc,
                ctx,
                &palette,
                &txt,
                |msg, is_err| pending_toast = Some((msg, is_err)),
            );
            let active_pid = self.current_profile_id();
            let agent_cfg = self.snapshot.config.agent.clone();
            if let Some(nav) = render_agent_modals(
                &mut self.agent_view,
                &agent_cfg,
                active_pid.as_deref(),
                &self.ipc,
                ctx,
                &palette,
                &txt,
                |msg, is_err| pending_toast = Some((msg, is_err)),
            ) {
                self.active_tab = match nav {
                    AgentNavTarget::Agent => ActiveTab::Agent,
                    AgentNavTarget::Sync => ActiveTab::Sync,
                    AgentNavTarget::DataQuery => ActiveTab::DataQuery,
                };
            }
            if let Some((msg, is_err)) = pending_toast {
                self.show_toast(msg, is_err);
            }
        }
        self.render_floating_toast(ctx, &palette);
    }
}
