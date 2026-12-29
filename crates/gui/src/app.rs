use dtm_common::ipc::{IpcEvent, IpcRequest, IpcResponse};
use dtm_common::models::FullSnapshot;
use egui::{Color32, RichText};

use crate::ipc_client::{DaemonUpdate, IpcClientHandle};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Tunnels,
    Monitor,
    DataQuery,
    Sync,
    Agent,
}

pub struct DtmGuiApp {
    ipc: IpcClientHandle,
    connected: bool,
    status_message: String,
    active_tab: ActiveTab,
    snapshot: FullSnapshot,
}

impl DtmGuiApp {
    pub fn new(ctx: egui::Context) -> Self {
        let ipc = IpcClientHandle::spawn(ctx);
        Self {
            ipc,
            connected: false,
            status_message: "正在连接后台守护进程 (dtm-daemon)...".to_string(),
            active_tab: ActiveTab::Tunnels,
            snapshot: FullSnapshot::default(),
        }
    }

    fn drain_ipc_updates(&mut self) {
        while let Ok(update) = self.ipc.updates_rx.try_recv() {
            match update {
                DaemonUpdate::Connected => {
                    self.connected = true;
                    self.status_message = "已连接 dtm-daemon".to_string();
                }
                DaemonUpdate::Disconnected(reason) => {
                    self.connected = false;
                    self.status_message = format!("未连接 dtm-daemon ({reason})");
                }
                DaemonUpdate::Response(resp) => match resp {
                    IpcResponse::Snapshot(snap) => {
                        self.snapshot = snap;
                    }
                    IpcResponse::PortConflict(conflict) => {
                        self.status_message = format!(
                            "端口冲突: 端口 {} 已被 {} (PID {}) 占用",
                            conflict.port, conflict.process_name, conflict.pid
                        );
                    }
                    IpcResponse::Error { message } => {
                        self.status_message = format!("错误: {message}");
                    }
                    IpcResponse::ConnectionTest(res) => {
                        self.status_message = format!(
                            "连接测试 [{}]: {} ({})",
                            res.profile_id,
                            if res.ok { "成功" } else { "失败" },
                            res.message
                        );
                    }
                    IpcResponse::ExportedConfig { .. } => {
                        self.status_message = "配置已导出（已脱敏）".to_string();
                    }
                    IpcResponse::ImportedProfiles { count } => {
                        self.status_message = format!("已导入 {count} 个服务器配置");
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
                    IpcEvent::DiagnosticLog(entry) => {
                        self.snapshot.recent_logs.push(entry);
                    }
                    IpcEvent::Alert { title, body } => {
                        self.status_message = format!("[告警] {title}: {body}");
                    }
                },
            }
        }
    }
}

impl eframe::App for DtmGuiApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_ipc_updates();

        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("DevTunnelManager");
                ui.separator();

                let (dot, color) = if self.connected {
                    ("● 在线", Color32::from_rgb(46, 204, 113))
                } else {
                    ("● 离线", Color32::from_rgb(231, 76, 60))
                };
                ui.label(RichText::new(dot).color(color));
                ui.label(&self.status_message);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("断开全部隧道").clicked() {
                        self.ipc.send(IpcRequest::StopAllTunnels);
                    }
                    if ui.button("刷新状态").clicked() {
                        self.ipc.send(IpcRequest::GetSnapshot);
                    }
                });
            });
        });

        egui::SidePanel::left("nav_panel")
            .resizable(false)
            .default_width(150.0)
            .show(ctx, |ui| {
                ui.add_space(6.0);
                ui.selectable_value(&mut self.active_tab, ActiveTab::Tunnels, "SSH 隧道");
                ui.selectable_value(&mut self.active_tab, ActiveTab::Monitor, "远端资源与容器");
                ui.selectable_value(&mut self.active_tab, ActiveTab::DataQuery, "轻量查库");
                ui.selectable_value(&mut self.active_tab, ActiveTab::Sync, "数据同步");
                ui.selectable_value(&mut self.active_tab, ActiveTab::Agent, "运维 Agent");
            });

        egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
            ActiveTab::Tunnels => {
                ui.heading("SSH 隧道管理 (Phase 1)");
                ui.separator();
                if self.snapshot.config.profiles.is_empty() {
                    ui.label("尚未配置服务器 Profile。请编辑 config.toml 或等待配置向导接入。");
                } else {
                    for profile in &self.snapshot.config.profiles {
                        ui.group(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{} ({}@{}:{})",
                                    profile.name, profile.username, profile.host, profile.ssh_port
                                ))
                                .strong(),
                            );
                            for rule in &profile.tunnels {
                                ui.horizontal(|ui| {
                                    ui.label(format!(
                                        "{}: {}:{} -> {}:{}",
                                        rule.name,
                                        rule.local_host,
                                        rule.local_port,
                                        rule.remote_host,
                                        rule.remote_port
                                    ));
                                });
                            }
                        });
                    }
                }
            }
            ActiveTab::Monitor => {
                ui.heading("远端服务器资源与 Docker 容器 (Phase 1)");
                ui.separator();
                ui.label("接入共享 SSH 会话后，将在此实时展示远端 CPU / 内存 / Swap / 磁盘与容器状态。");
            }
            ActiveTab::DataQuery => {
                ui.heading("轻量级只读数据查看与外联联动 (Phase 2)");
                ui.separator();
                ui.label("支持 PostgreSQL / Redis / Neo4j 只读查询、Snippets 收藏及外部客户端一键唤起。");
            }
            ActiveTab::Sync => {
                ui.heading("Git 式手动数据同步 (Phase 2)");
                ui.separator();
                ui.label("支持 Pull / Push、覆盖前自动快照与异常善后清理。");
            }
            ActiveTab::Agent => {
                ui.heading("轻量级内置运维 Agent (Phase 3)");
                ui.separator();
                ui.label("白名单 Tool Calling + L1/L2/L3 分级审批弹窗。");
            }
        });
    }
}
