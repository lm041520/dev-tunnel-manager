use dtm_common::config::{ForwardMode, ThemeMode, UiLanguage};
use dtm_common::ipc::{DockerOp, IpcEvent, IpcRequest, IpcResponse};
use dtm_common::models::{
    DiagnosticLevel, DockerDiskUsage, FullSnapshot, PreflightReport, PromptKind, TunnelState,
};
use egui::{
    Color32, CornerRadius, Frame, Margin, Pos2, RichText, ScrollArea, Sense, Shadow, Stroke, Ui,
    Vec2, ViewportCommand,
};
use egui_phosphor::regular as icons;

use crate::i18n::Text;
use crate::ipc_client::{DaemonUpdate, IpcClientHandle};
use crate::theme::{apply_theme, Palette};
use crate::widgets::{
    bento_card, bold_text, format_bytes, format_rate, format_uptime, ghost_button,
    grouped_list_frame, hairline_divider, mono_tag, primary_button, service_badge,
    slim_progress_bar, soft_button, sparkline, status_pill, subtle_card_frame, toggle_switch,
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

pub struct DtmGuiApp {
    ipc: IpcClientHandle,
    connected: bool,
    daemon_version: Option<String>,
    toast: Option<(String, bool)>,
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
        }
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
                    self.toast = Some((reason, true));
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
                        self.toast = Some((
                            format!(
                                "端口 {} 被 {} (PID {}) 占用",
                                conflict.port, conflict.process_name, conflict.pid
                            ),
                            true,
                        ));
                    }
                    IpcResponse::Error { message } => {
                        self.toast = Some((message, true));
                    }
                    IpcResponse::ConnectionTest(res) => {
                        self.toast = Some((
                            format!("{} · {}", res.profile_id, res.message),
                            !res.ok,
                        ));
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
                        self.toast = Some(("已导出脱敏配置".to_string(), false));
                    }
                    IpcResponse::ImportedProfiles { count } => {
                        self.toast = Some((format!("已导入 {count} 个服务器配置"), false));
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
                        self.toast = Some((
                            format!("容器 {container_name} 已空闲 {idle_mins} 分钟，可停止释放内存"),
                            false,
                        ));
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
                    IpcEvent::ResyncRequired => {
                        self.ipc.send(IpcRequest::GetSnapshot);
                    }
                    IpcEvent::Alert { title, body } => {
                        self.toast = Some((format!("{title} · {body}"), true));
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

                    let (is_running, status_footer, status_color) = match runtime.map(|r| &r.state)
                    {
                        Some(TunnelState::Connected) => {
                            let rt = runtime.unwrap();
                            (
                                true,
                                format!(
                                    "●  ↑ {} · ↓ {}",
                                    format_rate(rt.tx_rate_bps),
                                    format_rate(rt.rx_rate_bps)
                                ),
                                p.success,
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
                                        format_uptime(runtime.and_then(|r| r.connected_since))
                                    } else {
                                        txt.t("已停止", "Stopped").to_string()
                                    };
                                    ui.label(
                                        RichText::new(right_label)
                                            .monospace()
                                            .size(11.0)
                                            .color(p.text_muted),
                                    );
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

    fn render_modals(&mut self, ctx: &egui::Context, p: &Palette, txt: &Text) {
        if let Some(prompt) = self.snapshot.pending_prompts.first().cloned() {
            egui::Window::new(txt.t("安全确认", "Security Confirmation"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(460.0)
                .show(ctx, |ui| {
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
                            ui.add_space(8.0);
                            ui.label(format!("{host}:{port}  ({algorithm})"));
                            subtle_card_frame(p).show(ui, |ui| {
                                ui.label(RichText::new(fingerprint_sha256).monospace().size(12.0));
                            });
                        }
                        PromptKind::L3Approval {
                            action,
                            target,
                            summary,
                        } => {
                            status_pill(ui, "L3 高危操作审批", p.danger, p);
                            ui.add_space(8.0);
                            ui.label(RichText::new(format!("{action}  →  {target}")).strong());
                            ui.label(RichText::new(summary).color(p.text_secondary));
                        }
                    }
                    ui.add_space(12.0);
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

        if let Some(report) = self.preflight_modal.clone() {
            let mut open = true;
            egui::Window::new(txt.t("开发环境一键自检", "Environment Preflight"))
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(500.0)
                .show(ctx, |ui| {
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
                                ui.label(RichText::new(&item.step).strong());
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
            if !open {
                self.preflight_modal = None;
            }
        }

        if let Some((cname, logs)) = self.container_logs_modal.clone() {
            let mut open = true;
            egui::Window::new(format!("Logs · {cname}"))
                .open(&mut open)
                .resizable(true)
                .default_size([720.0, 420.0])
                .show(ctx, |ui| {
                    ScrollArea::both().stick_to_bottom(true).show(ui, |ui| {
                        ui.label(RichText::new(&logs).monospace().size(11.5).color(p.text_secondary));
                    });
                });
            if !open {
                self.container_logs_modal = None;
            }
        }

        if let Some(pid) = self.confirm_prune_profile.clone() {
            egui::Window::new(txt.t("确认安全清理 Docker 缓存", "Confirm Safe Docker Prune"))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .default_width(420.0)
                .show(ctx, |ui| {
                    ui.label(txt.t(
                        "将执行 `docker image prune -f && docker builder prune -f` 清理悬空镜像与构建缓存。\n\n安全保证：绝不会清理任何数据卷（Volumes）或运行中容器。",
                        "Runs `docker image prune -f && docker builder prune -f`.\n\nSafety guarantee: Volumes and active containers are never touched.",
                    ));
                    ui.add_space(12.0);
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
                        if let Some((msg, is_err)) = self.toast.clone() {
                            let color = if is_err { palette.danger } else { palette.success };
                            let icon = if is_err {
                                icons::WARNING_CIRCLE
                            } else {
                                icons::CHECK_CIRCLE
                            };
                            Frame::new()
                                .fill(palette.bg_card)
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::symmetric(12, 8))
                                .shadow(palette.card_shadow)
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(icon).size(14.5).color(color));
                                        ui.label(
                                            RichText::new(&msg)
                                                .size(12.0)
                                                .color(palette.text_primary),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ghost_button(ui, icons::X, palette.text_muted)
                                                    .clicked()
                                                {
                                                    self.toast = None;
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(12.0);
                        }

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
                                    bento_card(&palette).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(icons::DATABASE)
                                                    .size(16.0)
                                                    .color(palette.accent),
                                            );
                                            ui.label(bold_text(
                                                txt.t(
                                                    "轻量只读查库与外联联动",
                                                    "Lightweight Data Query",
                                                ),
                                                14.5,
                                                palette.text_primary,
                                            ));
                                        });
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new(txt.t(
                                                "支持默认只读锁的 PostgreSQL / Redis / Neo4j 查询、Snippets 收藏与外部客户端一键联动。",
                                                "Read-only-by-default PostgreSQL, Redis, and Neo4j queries with snippets and external client launch.",
                                            ))
                                            .color(palette.text_secondary),
                                        );
                                    });
                                }
                                ActiveTab::Sync => {
                                    let st = &self.snapshot.snapshot_stats;
                                    bento_card(&palette).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(icons::GIT_DIFF)
                                                    .size(16.0)
                                                    .color(palette.accent),
                                            );
                                            ui.label(bold_text(
                                                txt.t("Git 式手动数据同步", "Git-Style Data Sync"),
                                                14.5,
                                                palette.text_primary,
                                            ));
                                            mono_tag(
                                                ui,
                                                &format!(
                                                    "本地快照 {}/{} · {}",
                                                    st.snapshot_count,
                                                    st.max_retained,
                                                    format_bytes(st.total_bytes)
                                                ),
                                                &palette,
                                            );
                                        });
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new(txt.t(
                                                "支持明确方向的手动 Pull / Push、覆盖前自动快照回滚与异常自动善后清理。",
                                                "Explicit manual Pull/Push with pre-overwrite local snapshots and guaranteed failure cleanup.",
                                            ))
                                            .color(palette.text_secondary),
                                        );
                                    });
                                }
                                ActiveTab::Agent => {
                                    bento_card(&palette).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(icons::SPARKLE)
                                                    .size(16.0)
                                                    .color(palette.accent),
                                            );
                                            ui.label(bold_text(
                                                txt.t("轻量级内置运维 Agent", "Built-In Ops Agent"),
                                                14.5,
                                                palette.text_primary,
                                            ));
                                        });
                                        ui.add_space(6.0);
                                        ui.label(
                                            RichText::new(txt.t(
                                                "基于白名单 Tool 与 L1/L2/L3 审批闸门执行运维诊断与操作，严禁裸 Shell。",
                                                "Allowlisted tool calling with L1/L2/L3 approval gates; no raw shell execution.",
                                            ))
                                            .color(palette.text_secondary),
                                        );
                                    });
                                }
                            });
                    });
            });

        self.render_modals(ctx, &palette, &txt);
    }
}
