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
                    IpcResponse::Welcome { daemon_version, .. } => {
                        self.status_message = format!("已连接 dtm-daemon v{daemon_version}");
                    }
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
                    IpcResponse::Preflight(report) => {
                        self.status_message = format!(
                            "开工自检 [{}]: {}",
                            report.profile_id,
                            if report.all_passed { "全部通过" } else { "存在待处理项" }
                        );
                    }
                    IpcResponse::DockerDisk(disk) => {
                        self.status_message = format!(
                            "Docker 磁盘 [{}]: 镜像 {} (可回收 {})",
                            disk.profile_id, disk.images_size, disk.images_reclaimable
                        );
                    }
                    IpcResponse::ContainerLogs { container_name, .. } => {
                        self.status_message = format!("已拉取容器 {container_name} 最近日志");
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
                    IpcEvent::IdleContainerReminder {
                        container_name,
                        idle_mins,
                        ..
                    } => {
                        self.status_message = format!(
                            "[省内存提示] 容器 {container_name} 对应隧道已空闲 {idle_mins} 分钟，可按需停止释放内存"
                        );
                    }
                    IpcEvent::DiagnosticLog(entry) => {
                        self.snapshot.recent_logs.push(entry);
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

        let prev_tab = self.active_tab;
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
        if self.active_tab != prev_tab {
            self.ipc.send(IpcRequest::SetMonitorViewActive {
                active: self.active_tab == ActiveTab::Monitor,
            });
        }

        egui::CentralPanel::default().show(ctx, |ui| match self.active_tab {
            ActiveTab::Tunnels => {
                ui.heading("SSH 隧道管理");
                ui.separator();
                if self.snapshot.config.profiles.is_empty() {
                    ui.label("尚未配置服务器 Profile。请参考 config.example.toml 进行配置或导入 ~/.ssh/config。");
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
                ui.heading("远端服务器资源与 Docker 容器");
                ui.separator();
                ui.label("连接远端服务器后，将在此实时展示 CPU / 内存 / Swap / 磁盘趋势、容器级占用与 Docker 管控。");
            }
            ActiveTab::DataQuery => {
                ui.heading("轻量级只读数据查看与外联联动");
                ui.separator();
                ui.label("支持 PostgreSQL / Redis / Neo4j 只读查询、Snippets 收藏及外部客户端一键唤起。");
            }
            ActiveTab::Sync => {
                ui.heading("Git 式手动数据同步");
                ui.separator();
                ui.label("支持 Pull / Push、覆盖前自动快照、本地快照空间统计与异常善后清理。");
            }
            ActiveTab::Agent => {
                ui.heading("轻量级内置运维 Agent");
                ui.separator();
                ui.label("白名单 Tool Calling + L1/L2/L3 分级审批弹窗。");
            }
        });
    }
}
