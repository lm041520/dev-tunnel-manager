use dtm_common::config::{ForwardMode, ThemeMode, UiLanguage};
use dtm_common::ipc::{DockerOp, IpcEvent, IpcRequest, IpcResponse};
use dtm_common::models::{
    DiagnosticLevel, DockerDiskUsage, FullSnapshot, PreflightReport, PromptKind, TunnelState,
};
use egui::{CornerRadius, Frame, Margin, RichText, ScrollArea, Sense, Stroke, Ui, Vec2};

use crate::i18n::Text;
use crate::ipc_client::{DaemonUpdate, IpcClientHandle};
use crate::theme::{apply_theme, Palette};
use crate::widgets::{
    accent_button, card_frame, format_bytes, format_rate, format_uptime, mono_tag,
    slim_progress_bar, sparkline, status_pill, subtle_card_frame,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Tunnels,
    Monitor,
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
            active_tab: ActiveTab::Tunnels,
            selected_profile_id: None,
            snapshot: FullSnapshot::default(),
            theme_mode: ThemeMode::Dark,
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
                            format!("[{}] {}", res.profile_id, res.message),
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
                            format!("容器 {container_name} 已空闲 {idle_mins} 分钟，可按需停止释放内存"),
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
                        self.toast = Some((format!("{title}: {body}"), true));
                    }
                },
            }
        }
    }

    fn render_sidebar(&mut self, ui: &mut Ui, p: &Palette, txt: &Text) {
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            let (badge_rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
            ui.painter()
                .rect_filled(badge_rect, CornerRadius::same(7), p.accent);
            ui.painter().text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                "D",
                egui::FontId::proportional(14.0),
                egui::Color32::WHITE,
            );
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(RichText::new("DevTunnel").size(14.0).strong().color(p.text_primary));
                let sub = if self.connected {
                    self.daemon_version
                        .as_deref()
                        .map(|v| format!("daemon v{v}"))
                        .unwrap_or_else(|| "daemon online".to_string())
                } else {
                    txt.t("后台未连接", "daemon offline").to_string()
                };
                ui.label(
                    RichText::new(sub)
                        .size(10.5)
                        .color(if self.connected { p.success } else { p.danger }),
                );
            });
        });

        ui.add_space(18.0);

        let nav_items = [
            (ActiveTab::Tunnels, txt.t("SSH 隧道", "SSH Tunnels")),
            (ActiveTab::Monitor, txt.t("服务器看护", "Server & Docker")),
            (ActiveTab::Diagnostics, txt.t("诊断日志", "Diagnostics")),
            (ActiveTab::DataQuery, txt.t("轻量查库", "Data Query")),
            (ActiveTab::Sync, txt.t("数据同步", "Data Sync")),
            (ActiveTab::Agent, txt.t("运维 Agent", "Ops Agent")),
        ];

        let prev_tab = self.active_tab;
        for (tab, label) in nav_items {
            let selected = self.active_tab == tab;
            let fill = if selected { p.accent_soft } else { egui::Color32::TRANSPARENT };
            let text_color = if selected { p.accent } else { p.text_secondary };

            let resp = Frame::new()
                .fill(fill)
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (bar_rect, _) =
                            ui.allocate_exact_size(Vec2::new(3.0, 14.0), Sense::hover());
                        if selected {
                            ui.painter()
                                .rect_filled(bar_rect, CornerRadius::same(2), p.accent);
                        }
                        ui.label(RichText::new(label).size(13.0).color(text_color).strong());
                    });
                })
                .response
                .interact(Sense::click());

            if resp.clicked() {
                self.active_tab = tab;
            }
        }

        if self.active_tab != prev_tab {
            self.ipc.send(IpcRequest::SetMonitorViewActive {
                active: self.active_tab == ActiveTab::Monitor,
            });
        }

        // Bottom utility controls (Theme & Language)
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let theme_label = if p.is_dark {
                    txt.t("浅色", "Light")
                } else {
                    txt.t("深色", "Dark")
                };
                if ui.button(theme_label).clicked() {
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

                let lang_label = match self.language {
                    UiLanguage::ZhCn => "EN",
                    UiLanguage::EnUs => "中文",
                };
                if ui.button(lang_label).clicked() {
                    self.language = match self.language {
                        UiLanguage::ZhCn => UiLanguage::EnUs,
                        UiLanguage::EnUs => UiLanguage::ZhCn,
                    };
                    let mut ui_cfg = self.snapshot.config.ui.clone();
                    ui_cfg.language = self.language;
                    self.ipc.send(IpcRequest::UpdateUiConfig { ui: ui_cfg });
                }
            });
            ui.separator();
        });
    }

    fn render_top_bar(&mut self, ui: &mut Ui, p: &Palette, txt: &Text) {
        ui.horizontal_centered(|ui| {
            let active_id = self.current_profile_id();
            let active_label = active_id
                .as_deref()
                .and_then(|id| self.snapshot.config.profiles.iter().find(|pr| pr.id == id))
                .map(|pr| format!("{}  ({}@{})", pr.name, pr.username, pr.host))
                .unwrap_or_else(|| txt.t("暂无服务器 Profile", "No Server Profile").to_string());

            egui::ComboBox::from_id_salt("profile_selector")
                .selected_text(RichText::new(active_label).size(13.0).color(p.text_primary))
                .width(260.0)
                .show_ui(ui, |ui| {
                    for profile in &self.snapshot.config.profiles {
                        let label = format!("{} ({}@{})", profile.name, profile.username, profile.host);
                        if ui
                            .selectable_label(
                                self.selected_profile_id.as_deref() == Some(profile.id.as_str()),
                                label,
                            )
                            .clicked()
                        {
                            self.selected_profile_id = Some(profile.id.clone());
                        }
                    }
                });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(RichText::new(txt.t("断开全部", "Stop All")).color(p.danger))
                    .clicked()
                {
                    self.ipc.send(IpcRequest::StopAllTunnels);
                }

                if let Some(pid) = active_id {
                    if ui.button(txt.t("系统终端", "Terminal")).clicked() {
                        self.ipc
                            .send(IpcRequest::OpenSystemTerminal { profile_id: pid.clone() });
                    }
                    if ui.button(txt.t("测试连接", "Test SSH")).clicked() {
                        self.ipc
                            .send(IpcRequest::TestConnection { profile_id: pid.clone() });
                    }
                    if accent_button(ui, txt.t("一键自检", "Preflight"), p).clicked() {
                        self.ipc.send(IpcRequest::RunPreflight { profile_id: pid });
                    }
                }
            });
        });
    }

    fn render_tunnels_view(&mut self, ui: &mut Ui, p: &Palette, txt: &Text) {
        let active_profile_id = self.current_profile_id();
        let active_count = self
            .snapshot
            .tunnels
            .iter()
            .filter(|t| matches!(t.state, TunnelState::Connected))
            .count();
        let total_conns: u32 = self.snapshot.tunnels.iter().map(|t| t.active_connections).sum();
        let total_rate: u64 = self
            .snapshot
            .tunnels
            .iter()
            .map(|t| t.tx_rate_bps + t.rx_rate_bps)
            .sum();
        let mem_pct = active_profile_id
            .as_deref()
            .and_then(|pid| self.snapshot.metrics.iter().find(|m| m.profile_id == pid))
            .map(|m| format!("{:.0}%", m.mem_usage_percent()))
            .unwrap_or_else(|| "--".to_string());

        // KPI strip
        ui.columns(4, |cols| {
            render_kpi_card(
                &mut cols[0],
                txt.t("在线隧道", "Active Tunnels"),
                &active_count.to_string(),
                p.success,
                p,
            );
            render_kpi_card(
                &mut cols[1],
                txt.t("活跃连接", "Connections"),
                &total_conns.to_string(),
                p.accent,
                p,
            );
            render_kpi_card(
                &mut cols[2],
                txt.t("实时吞吐", "Throughput"),
                &format_rate(total_rate),
                p.text_primary,
                p,
            );
            render_kpi_card(
                &mut cols[3],
                txt.t("远端内存", "Remote RAM"),
                &mem_pct,
                p.warning,
                p,
            );
        });

        ui.add_space(16.0);

        if self.snapshot.config.profiles.is_empty() {
            card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(txt.t("开始配置你的第一台开发服务器", "Configure Your First Dev Server"))
                            .size(16.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(txt.t(
                            "可直接导入本机 ~/.ssh/config，或参考 config.example.toml 编辑配置。",
                            "Import directly from ~/.ssh/config or edit config.toml using config.example.toml.",
                        ))
                        .size(12.5)
                        .color(p.text_secondary),
                    );
                    ui.add_space(14.0);
                    if accent_button(ui, txt.t("导入 ~/.ssh/config", "Import ~/.ssh/config"), p)
                        .clicked()
                    {
                        self.ipc.send(IpcRequest::ImportSshConfig { path: None });
                    }
                });
                ui.add_space(16.0);
            });
            return;
        }

        let Some(profile) = active_profile_id
            .as_deref()
            .and_then(|pid| self.snapshot.config.profiles.iter().find(|pr| pr.id == pid))
            .cloned()
        else {
            return;
        };

        ui.horizontal(|ui| {
            ui.label(
                RichText::new(txt.t("端口转发规则", "Forwarding Rules"))
                    .size(14.5)
                    .strong()
                    .color(p.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(txt.t("导入 ~/.ssh/config", "Import SSH Config")).clicked() {
                    self.ipc.send(IpcRequest::ImportSshConfig { path: None });
                }
            });
        });

        ui.add_space(6.0);

        if profile.tunnels.is_empty() {
            subtle_card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(
                    RichText::new(txt.t(
                        "当前 Profile 尚未添加转发规则，请在 config.toml 中配置 [[profiles.tunnels]]。",
                        "No tunnel rules configured for this profile yet.",
                    ))
                    .color(p.text_secondary),
                );
            });
            return;
        }

        for rule in &profile.tunnels {
            let runtime = self
                .snapshot
                .tunnels
                .iter()
                .find(|t| t.profile_id == profile.id && t.tunnel_id == rule.id);

            let (state_text, state_color, is_running) = match runtime.map(|r| &r.state) {
                Some(TunnelState::Connected) => (txt.t("在线", "Online"), p.success, true),
                Some(TunnelState::Connecting) => (txt.t("连接中", "Connecting"), p.warning, true),
                Some(TunnelState::Reconnecting { .. }) => {
                    (txt.t("重连中", "Reconnecting"), p.warning, true)
                }
                Some(TunnelState::Error { .. }) => (txt.t("异常", "Error"), p.danger, false),
                _ => (txt.t("已停止", "Stopped"), p.text_muted, false),
            };

            let mode_badge = match rule.mode {
                ForwardMode::Local => "-L",
                ForwardMode::Remote => "-R",
                ForwardMode::DynamicSocks5 => "-D",
            };

            card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    mono_tag(ui, mode_badge, p);
                    ui.label(RichText::new(&rule.name).size(14.0).strong().color(p.text_primary));
                    status_pill(ui, state_text, state_color);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if is_running {
                            if ui.button(txt.t("停止", "Stop")).clicked() {
                                self.ipc.send(IpcRequest::StopTunnel {
                                    profile_id: profile.id.clone(),
                                    tunnel_id: rule.id.clone(),
                                });
                            }
                        } else if accent_button(ui, txt.t("启动", "Start"), p).clicked() {
                            self.ipc.send(IpcRequest::StartTunnel {
                                profile_id: profile.id.clone(),
                                tunnel_id: rule.id.clone(),
                            });
                        }
                    });
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let route = match rule.mode {
                        ForwardMode::Local => format!(
                            "{}:{}  →  {}:{}",
                            rule.local_host, rule.local_port, rule.remote_host, rule.remote_port
                        ),
                        ForwardMode::Remote => format!(
                            "{}:{}  ←  {}:{}",
                            rule.local_host, rule.local_port, rule.remote_host, rule.remote_port
                        ),
                        ForwardMode::DynamicSocks5 => {
                            format!("SOCKS5  {}:{}", rule.local_host, rule.local_port)
                        }
                    };
                    ui.label(RichText::new(route).monospace().size(12.0).color(p.text_secondary));

                    if let Some(rt) = runtime {
                        ui.separator();
                        ui.label(
                            RichText::new(format!(
                                "↑ {}  ↓ {}  ·  {}  ·  重连 {}",
                                format_rate(rt.tx_rate_bps),
                                format_rate(rt.rx_rate_bps),
                                format_uptime(rt.connected_since),
                                rt.reconnect_count
                            ))
                            .size(11.5)
                            .color(p.text_muted),
                        );
                    }
                });
            });
            ui.add_space(8.0);
        }
    }

    fn render_monitor_view(&mut self, ui: &mut Ui, p: &Palette, txt: &Text) {
        let active_pid = self.current_profile_id();
        let metrics = active_pid
            .as_deref()
            .and_then(|pid| self.snapshot.metrics.iter().find(|m| m.profile_id == pid))
            .cloned();

        // 3-column Sparkline Metric Cards
        ui.columns(3, |cols| {
            let cpu = metrics.as_ref().map(|m| m.cpu_percent).unwrap_or(0.0);
            let cpu_pts: Vec<f32> = metrics
                .as_ref()
                .map(|m| m.trend.iter().map(|pt| pt.cpu_percent).collect())
                .unwrap_or_default();
            card_frame(p).show(&mut cols[0], |ui| {
                ui.label(RichText::new("CPU").size(12.0).color(p.text_muted));
                ui.label(RichText::new(format!("{cpu:.1}%")).size(24.0).strong().color(p.text_primary));
                slim_progress_bar(ui, cpu / 100.0, p.accent, p);
                ui.add_space(8.0);
                sparkline(ui, &cpu_pts, 100.0, p.accent, 42.0, p);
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
            card_frame(p).show(&mut cols[1], |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(txt.t("内存", "Memory")).size(12.0).color(p.text_muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(mem_sub).monospace().size(11.0).color(p.text_secondary));
                    });
                });
                ui.label(
                    RichText::new(format!("{mem_pct:.1}%"))
                        .size(24.0)
                        .strong()
                        .color(mem_color),
                );
                slim_progress_bar(ui, mem_pct / 100.0, mem_color, p);
                ui.add_space(8.0);
                sparkline(ui, &mem_pts, 100.0, mem_color, 42.0, p);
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
            let swap_pts: Vec<f32> = metrics
                .as_ref()
                .map(|m| m.trend.iter().map(|pt| pt.swap_percent).collect())
                .unwrap_or_default();
            card_frame(p).show(&mut cols[2], |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(txt.t("系统盘", "Disk")).size(12.0).color(p.text_muted));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(disk_sub).monospace().size(11.0).color(p.text_secondary));
                    });
                });
                ui.label(
                    RichText::new(format!("{disk_pct:.1}%"))
                        .size(24.0)
                        .strong()
                        .color(p.text_primary),
                );
                slim_progress_bar(ui, disk_pct / 100.0, p.accent, p);
                ui.add_space(4.0);
                ui.label(RichText::new(swap_sub).size(11.0).color(p.text_muted));
                sparkline(ui, &swap_pts, 100.0, p.warning, 24.0, p);
            });
        });

        ui.add_space(16.0);

        // Docker Toolbar & Disk Usage Bar
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(txt.t("Docker 容器", "Docker Containers"))
                    .size(14.5)
                    .strong()
                    .color(p.text_primary),
            );
            if let Some(df) = &self.docker_disk {
                mono_tag(
                    ui,
                    &format!("Images {} (可回收 {})", df.images_size, df.images_reclaimable),
                    p,
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if let Some(pid) = active_pid.clone() {
                    if ui
                        .button(RichText::new(txt.t("安全清理", "Safe Prune")).color(p.warning))
                        .clicked()
                    {
                        self.confirm_prune_profile = Some(pid.clone());
                    }
                    if ui.button(txt.t("检查磁盘", "Check Disk")).clicked() {
                        self.ipc
                            .send(IpcRequest::QueryDockerDiskUsage { profile_id: pid });
                    }
                }
            });
        });

        ui.add_space(6.0);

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
        for c in &self.snapshot.containers {
            let running = c.state == "running";
            let (st_text, st_color) = if c.oom_killed {
                ("OOMKilled", p.danger)
            } else if running {
                (txt.t("运行中", "Running"), p.success)
            } else {
                (txt.t("已停止", "Stopped"), p.text_muted)
            };

            card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&c.name).size(13.5).strong().color(p.text_primary));
                    status_pill(ui, st_text, st_color);
                    mono_tag(ui, &c.image, p);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(txt.t("日志", "Logs")).clicked() {
                            self.ipc.send(IpcRequest::GetContainerLogs {
                                profile_id: pid_for_actions.clone(),
                                container_name: c.name.clone(),
                                tail: 100,
                            });
                        }
                        if running {
                            if ui.button(txt.t("重启", "Restart")).clicked() {
                                self.ipc.send(IpcRequest::DockerAction {
                                    profile_id: pid_for_actions.clone(),
                                    container_name: c.name.clone(),
                                    op: DockerOp::Restart,
                                });
                            }
                            if ui.button(txt.t("停止", "Stop")).clicked() {
                                self.ipc.send(IpcRequest::DockerAction {
                                    profile_id: pid_for_actions.clone(),
                                    container_name: c.name.clone(),
                                    op: DockerOp::Stop,
                                });
                            }
                        } else if accent_button(ui, txt.t("启动", "Start"), p).clicked() {
                            self.ipc.send(IpcRequest::DockerAction {
                                profile_id: pid_for_actions.clone(),
                                container_name: c.name.clone(),
                                op: DockerOp::Start,
                            });
                        }
                    });
                });

                if running {
                    if let (Some(cpu), Some(mem_used)) = (c.cpu_percent, c.mem_used_mb) {
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let limit_str = c
                                .mem_limit_mb
                                .map(|l| format!("{mem_used} / {l} MB"))
                                .unwrap_or_else(|| format!("{mem_used} MB"));
                            ui.label(
                                RichText::new(format!("CPU {cpu:.1}%  ·  MEM {limit_str}"))
                                    .monospace()
                                    .size(11.5)
                                    .color(p.text_secondary),
                            );
                        });
                    }
                }
            });
            ui.add_space(6.0);
        }
    }

    fn render_diagnostics_view(&mut self, ui: &mut Ui, p: &Palette, txt: &Text) {
        ui.label(
            RichText::new(txt.t("实时诊断日志", "Live Diagnostics"))
                .size(15.0)
                .strong()
                .color(p.text_primary),
        );
        ui.add_space(8.0);
        card_frame(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if self.snapshot.recent_logs.is_empty() {
                ui.label(RichText::new(txt.t("暂无日志记录。", "No diagnostic entries yet.")).color(p.text_muted));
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
        // 1. Pending interactive prompts (Host key verify & L3 approvals)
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
                                status_pill(ui, txt.t("警告：服务器指纹已变更", "WARNING: Host Key Changed"), p.danger);
                            } else {
                                status_pill(ui, txt.t("首次连接指纹确认", "Verify New SSH Host Key"), p.warning);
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
                            status_pill(ui, "L3 高危操作审批", p.danger);
                            ui.add_space(8.0);
                            ui.label(RichText::new(format!("{action}  →  {target}")).strong());
                            ui.label(RichText::new(summary).color(p.text_secondary));
                        }
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if accent_button(ui, txt.t("信任并继续", "Approve"), p).clicked() {
                                self.ipc.send(IpcRequest::ResolvePrompt {
                                    prompt_id: prompt.id.clone(),
                                    approved: true,
                                });
                            }
                            if ui.button(txt.t("拒绝", "Reject")).clicked() {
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
                                );
                                ui.label(RichText::new(&item.step).strong());
                            });
                            ui.label(RichText::new(&item.detail).size(12.0).color(p.text_secondary));
                            if let Some(hint) = &item.fix_hint {
                                ui.label(RichText::new(format!("建议: {hint}")).size(11.5).color(p.warning));
                            }
                        });
                        ui.add_space(6.0);
                    }
                });
            if !open {
                self.preflight_modal = None;
            }
        }

        // 3. Container logs modal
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

        // 4. Safe Docker Prune confirmation modal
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
                            if accent_button(ui, txt.t("确认清理", "Prune Now"), p).clicked() {
                                self.ipc.send(IpcRequest::PruneDockerSafe { profile_id: pid });
                                self.confirm_prune_profile = None;
                            }
                            if ui.button(txt.t("取消", "Cancel")).clicked() {
                                self.confirm_prune_profile = None;
                            }
                        });
                    });
                });
        }
    }
}

fn render_kpi_card(ui: &mut Ui, label: &str, value: &str, value_color: egui::Color32, p: &Palette) {
    card_frame(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(label).size(11.5).color(p.text_muted));
        ui.add_space(2.0);
        ui.label(RichText::new(value).size(20.0).strong().color(value_color));
    });
}

impl eframe::App for DtmGuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_ipc_updates();

        let palette = Palette::for_mode(self.theme_mode, ctx);
        if self.theme_dirty {
            apply_theme(ctx, &palette);
            self.theme_dirty = false;
        }
        let txt = Text::new(self.language);

        egui::SidePanel::left("nav_rail")
            .resizable(false)
            .exact_width(196.0)
            .frame(
                Frame::new()
                    .fill(palette.bg_sidebar)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .inner_margin(Margin::symmetric(12, 10)),
            )
            .show(ctx, |ui| {
                self.render_sidebar(ui, &palette, &txt);
            });

        egui::TopBottomPanel::top("top_toolbar")
            .exact_height(52.0)
            .frame(
                Frame::new()
                    .fill(palette.bg_canvas)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .inner_margin(Margin::symmetric(20, 8)),
            )
            .show(ctx, |ui| {
                self.render_top_bar(ui, &palette, &txt);
            });

        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(palette.bg_canvas)
                    .inner_margin(Margin::same(20)),
            )
            .show(ctx, |ui| {
                if let Some((msg, is_err)) = self.toast.clone() {
                    let accent = if is_err { palette.danger } else { palette.success };
                    Frame::new()
                        .fill(egui::Color32::from_rgba_unmultiplied(
                            accent.r(),
                            accent.g(),
                            accent.b(),
                            22,
                        ))
                        .stroke(Stroke::new(1.0_f32, accent))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&msg).size(12.5).color(palette.text_primary));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("×").clicked() {
                                            self.toast = None;
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(12.0);
                }

                ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.active_tab {
                    ActiveTab::Tunnels => self.render_tunnels_view(ui, &palette, &txt),
                    ActiveTab::Monitor => self.render_monitor_view(ui, &palette, &txt),
                    ActiveTab::Diagnostics => self.render_diagnostics_view(ui, &palette, &txt),
                    ActiveTab::DataQuery => {
                        card_frame(&palette).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(txt.t("轻量只读查库与外联联动", "Lightweight Data Query"))
                                    .size(15.0)
                                    .strong(),
                            );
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
                        card_frame(&palette).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(txt.t("Git 式手动数据同步", "Git-Style Data Sync"))
                                        .size(15.0)
                                        .strong(),
                                );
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
                        card_frame(&palette).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(txt.t("轻量级内置运维 Agent", "Built-In Ops Agent"))
                                    .size(15.0)
                                    .strong(),
                            );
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

        self.render_modals(ctx, &palette, &txt);
    }
}
