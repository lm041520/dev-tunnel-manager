use dtm_common::config::AgentConfig;
use dtm_common::ipc::IpcRequest;
use dtm_common::models::{AgentChatMessage, AgentRole};
use egui::{Color32, CornerRadius, Frame, Key, Margin, RichText, ScrollArea, Stroke, Ui, Vec2};
use egui_phosphor::regular as icons;

use crate::i18n::Text;
use crate::ipc_client::IpcClientHandle;
use crate::theme::Palette;
use crate::widgets::{
    bento_card, bold_text, ghost_button, mono_tag, primary_button, segment_pill, soft_button,
    status_pill, styled_input, subtle_card_frame,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentNavTarget {
    Agent,
    Sync,
    DataQuery,
}

#[derive(Default)]
pub struct AgentViewState {
    pub draft: String,
    pub settings_open: bool,
    pub edit_base_url: String,
    pub edit_model: String,
    pub edit_api_key: String,
    pub edit_max_steps: String,
    pub cmd_palette_open: bool,
    pub cmd_palette_query: String,
}

impl AgentViewState {
    pub fn open_settings(&mut self, cfg: &AgentConfig) {
        self.edit_base_url = cfg.base_url.clone();
        self.edit_model = cfg.model.clone();
        self.edit_api_key.clear();
        self.edit_max_steps = cfg.max_tool_steps.to_string();
        self.settings_open = true;
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_agent_view(
    state: &mut AgentViewState,
    agent_cfg: &AgentConfig,
    messages: &[AgentChatMessage],
    busy: bool,
    active_profile_id: Option<&str>,
    ipc: &IpcClientHandle,
    ui: &mut Ui,
    p: &Palette,
    txt: &Text,
    mut on_toast: impl FnMut(String, bool),
) {
    // 1. Page Header
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.horizontal(|ui| {
                ui.label(bold_text(
                    txt.t("轻量级内置运维 Agent", "Built-In Ops Agent"),
                    18.5,
                    p.text_primary,
                ));
                mono_tag(ui, &agent_cfg.model, p);
                if agent_cfg.api_key_secret_ref.is_some()
                    || agent_cfg.base_url.contains("localhost")
                    || agent_cfg.base_url.contains("127.0.0.1")
                {
                    status_pill(ui, txt.t("已就绪", "Ready"), p.success, p);
                } else {
                    status_pill(ui, txt.t("待配置 Key", "No Key"), p.warning, p);
                }
            });
            ui.label(
                RichText::new(txt.t(
                    "白名单结构化 Tool 诊断 · 严禁裸 Shell · L3 高危操作必须弹窗审批 · Ctrl+K 全局呼出",
                    "Allowlisted structured tools · No raw shell · L3 approval gate · Ctrl+K anywhere",
                ))
                .size(12.0)
                .color(p.text_secondary),
            );
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if soft_button(
                ui,
                icons::SLIDERS_HORIZONTAL,
                txt.t("API 配置", "API Settings"),
                p.text_primary,
                p,
            )
            .clicked()
            {
                state.open_settings(agent_cfg);
            }
            if !messages.is_empty()
                && soft_button(
                    ui,
                    icons::TRASH,
                    txt.t("清空", "Clear"),
                    p.text_secondary,
                    p,
                )
                .clicked()
            {
                ipc.send(IpcRequest::AgentClearHistory);
                ipc.send(IpcRequest::GetSnapshot);
            }
        });
    });

    ui.add_space(12.0);

    // 2. Chat Transcript Card
    let chat_height = (ui.available_height() - 108.0).max(240.0);
    bento_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(chat_height);

        ScrollArea::vertical()
            .id_salt("agent_chat_scroll")
            .max_height(chat_height)
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                if messages.is_empty() {
                    ui.add_space(26.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new(icons::SPARKLE)
                                .size(28.0)
                                .color(p.accent),
                        );
                        ui.add_space(6.0);
                        ui.label(bold_text(
                            txt.t("有什么可以帮你诊断或操作的？", "How can I help diagnose or operate?"),
                            14.5,
                            p.text_primary,
                        ));
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(txt.t(
                                "点击下方快捷指令，或直接输入自然语言问题",
                                "Click a quick prompt below or type your question",
                            ))
                            .size(12.0)
                            .color(p.text_muted),
                        );
                    });
                    ui.add_space(18.0);

                    let quick_prompts = [
                        (
                            icons::HEARTBEAT,
                            "检查云端服务器内存水位和 Docker 容器健康状况",
                        ),
                        (
                            icons::PLUGS_CONNECTED,
                            "列出当前所有 SSH 隧道状态，检查是否有异常或未就绪服务",
                        ),
                        (
                            icons::BROOM,
                            "检查远端 Docker 磁盘占用，看看有哪些缓存可以安全清理",
                        ),
                        (
                            icons::DATABASE,
                            "运行一次开发环境一键自检并告诉我需要修复什么",
                        ),
                    ];

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                        for (ic, prompt) in quick_prompts {
                            if soft_button(ui, ic, prompt, p.text_primary, p).clicked() && !busy {
                                ipc.send(IpcRequest::AgentSendMessage {
                                    profile_id: active_profile_id.map(str::to_string),
                                    message: prompt.to_string(),
                                });
                            }
                        }
                    });
                } else {
                    for msg in messages {
                        match msg.role {
                            AgentRole::User => {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::TOP),
                                    |ui| {
                                        Frame::new()
                                            .fill(p.primary_bg)
                                            .corner_radius(CornerRadius::same(12))
                                            .inner_margin(Margin::symmetric(14, 9))
                                            .show(ui, |ui| {
                                                ui.set_max_width(520.0);
                                                ui.label(
                                                    RichText::new(&msg.content)
                                                        .size(13.0)
                                                        .color(p.primary_fg),
                                                );
                                            });
                                    },
                                );
                            }
                            AgentRole::Tool => {
                                ui.horizontal(|ui| {
                                    Frame::new()
                                        .fill(p.bg_subtle)
                                        .stroke(Stroke::new(1.0_f32, p.border))
                                        .corner_radius(CornerRadius::same(8))
                                        .inner_margin(Margin::symmetric(10, 6))
                                        .show(ui, |ui| {
                                            ui.set_max_width(580.0);
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(icons::WRENCH)
                                                        .size(12.5)
                                                        .color(p.accent),
                                                );
                                                ui.label(
                                                    RichText::new(
                                                        msg.tool_name
                                                            .as_deref()
                                                            .unwrap_or("tool"),
                                                    )
                                                    .monospace()
                                                    .size(11.5)
                                                    .color(p.text_primary),
                                                );
                                            });
                                            ui.label(
                                                RichText::new(&msg.content)
                                                    .monospace()
                                                    .size(11.0)
                                                    .color(p.text_muted),
                                            );
                                        });
                                });
                            }
                            AgentRole::Assistant => {
                                Frame::new()
                                    .fill(p.bg_subtle)
                                    .corner_radius(CornerRadius::same(12))
                                    .inner_margin(Margin::symmetric(14, 10))
                                    .show(ui, |ui| {
                                        ui.set_max_width(640.0);
                                        ui.label(
                                            RichText::new(&msg.content)
                                                .size(13.0)
                                                .color(p.text_primary),
                                        );
                                    });
                            }
                        }
                        ui.add_space(8.0);
                    }

                    if busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(
                                RichText::new(txt.t(
                                    "Agent 正在调用工具分析中...",
                                    "Agent is analyzing with allowlisted tools...",
                                ))
                                .size(12.0)
                                .color(p.text_muted),
                            );
                        });
                    }
                }
            });
    });

    ui.add_space(10.0);

    // 3. Bottom Input Bar
    bento_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut send_now = false;
        ui.horizontal(|ui| {
            let input_width = (ui.available_width() - 96.0).max(200.0);
            let resp = ui.add_sized(
                [input_width, 32.0],
                egui::TextEdit::singleline(&mut state.draft)
                    .hint_text(txt.t(
                        "输入运维指令（Enter 发送，如：检查为什么连不上 PG / 查一下云端内存）",
                        "Ask an ops question (Enter to send)...",
                    ))
                    .frame(false),
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                send_now = true;
            }

            if primary_button(
                ui,
                icons::PAPER_PLANE_RIGHT,
                if busy {
                    txt.t("处理中", "Busy")
                } else {
                    txt.t("发送", "Send")
                },
                p,
            )
            .clicked()
            {
                send_now = true;
            }
        });

        if send_now && !busy {
            let trimmed = state.draft.trim().to_string();
            if trimmed.is_empty() {
                on_toast(txt.t("请输入内容", "Message is empty").to_string(), true);
            } else {
                state.draft.clear();
                ipc.send(IpcRequest::AgentSendMessage {
                    profile_id: active_profile_id.map(str::to_string),
                    message: trimmed,
                });
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub fn render_agent_modals(
    state: &mut AgentViewState,
    agent_cfg: &AgentConfig,
    active_profile_id: Option<&str>,
    ipc: &IpcClientHandle,
    ctx: &egui::Context,
    p: &Palette,
    txt: &Text,
    mut on_toast: impl FnMut(String, bool),
) -> Option<AgentNavTarget> {
    let mut nav_target = None;
    // Global Ctrl+K shortcut toggles quick command palette
    if ctx.input(|i| (i.modifiers.ctrl || i.modifiers.mac_cmd) && i.key_pressed(Key::K)) {
        state.cmd_palette_open = !state.cmd_palette_open;
        if state.cmd_palette_open {
            state.cmd_palette_query.clear();
        }
    }
    if state.cmd_palette_open && ctx.input(|i| i.key_pressed(Key::Escape)) {
        state.cmd_palette_open = false;
    }

    if !state.settings_open && !state.cmd_palette_open {
        return None;
    }

    // Backdrop scrim
    let screen_rect = ctx.screen_rect();
    egui::Area::new(egui::Id::new("agent_modal_backdrop"))
        .fixed_pos(screen_rect.min)
        .order(egui::Order::Middle)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(screen_rect.size(), egui::Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, Color32::from_black_alpha(75));
            if resp.clicked() && state.cmd_palette_open {
                state.cmd_palette_open = false;
            }
        });

    // 1. Agent API Settings Modal
    if state.settings_open {
        let mut close = false;
        let mut save = false;

        egui::Window::new("agent_settings_modal")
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
                    .inner_margin(Margin::same(22))
                    .shadow(p.card_shadow),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(bold_text(
                        txt.t("运维 Agent · OpenAI 兼容接口配置", "Ops Agent · OpenAI-Compatible API"),
                        15.0,
                        p.text_primary,
                    ));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ghost_button(ui, icons::X, p.text_muted).clicked() {
                            close = true;
                        }
                    });
                });
                ui.add_space(10.0);

                // Quick provider presets
                ui.horizontal(|ui| {
                    ui.label(RichText::new("快捷预设").size(12.0).color(p.text_muted));
                    if segment_pill(ui, "OpenAI", state.edit_base_url.contains("openai.com"), p)
                        .clicked()
                    {
                        state.edit_base_url = "https://api.openai.com/v1".to_string();
                        state.edit_model = "gpt-4o-mini".to_string();
                    }
                    if segment_pill(ui, "DeepSeek", state.edit_base_url.contains("deepseek"), p)
                        .clicked()
                    {
                        state.edit_base_url = "https://api.deepseek.com".to_string();
                        state.edit_model = "deepseek-flash".to_string();
                    }
                    if segment_pill(ui, "Ollama 本地", state.edit_base_url.contains("11434"), p)
                        .clicked()
                    {
                        state.edit_base_url = "http://127.0.0.1:11434/v1".to_string();
                        state.edit_model = "qwen2.5:7b".to_string();
                    }
                });

                ui.add_space(12.0);
                egui::Grid::new("agent_cfg_grid")
                    .num_columns(2)
                    .spacing([12.0, 10.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Base URL").size(12.5).color(p.text_secondary));
                        styled_input(
                            ui,
                            &mut state.edit_base_url,
                            "https://api.openai.com/v1",
                            true,
                            p,
                        );
                        ui.end_row();

                        ui.label(RichText::new("模型名称").size(12.5).color(p.text_secondary));
                        styled_input(ui, &mut state.edit_model, "gpt-4o-mini", true, p);
                        ui.end_row();

                        ui.label(RichText::new("API Key").size(12.5).color(p.text_secondary));
                        let hint = if agent_cfg.api_key_secret_ref.is_some() {
                            "已安全托管在系统钥匙串（留空保持不变）"
                        } else {
                            "sk-...（将写入系统钥匙串，不落明文）"
                        };
                        ui.add_sized(
                            [280.0, 28.0],
                            egui::TextEdit::singleline(&mut state.edit_api_key)
                                .password(true)
                                .hint_text(hint),
                        );
                        ui.end_row();

                        ui.label(RichText::new("最大工具步数").size(12.5).color(p.text_secondary));
                        styled_input(ui, &mut state.edit_max_steps, "6", true, p);
                        ui.end_row();
                    });

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if soft_button(
                        ui,
                        icons::LIGHTNING,
                        txt.t("测试连接", "Test Connection"),
                        p.accent,
                        p,
                    )
                    .clicked()
                    {
                        let key_opt = if state.edit_api_key.trim().is_empty() {
                            None
                        } else {
                            Some(state.edit_api_key.trim().to_string())
                        };
                        ipc.send(IpcRequest::TestAgentConnection {
                            base_url: state.edit_base_url.trim().to_string(),
                            model: state.edit_model.trim().to_string(),
                            api_key_override: key_opt,
                        });
                        on_toast(txt.t("正在测试 LLM 连接...", "Testing LLM connection...").to_string(), false);
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(ui, icons::CHECK, txt.t("保存配置", "Save"), p).clicked()
                        {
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
            let max_steps = state.edit_max_steps.trim().parse::<usize>().unwrap_or(6).clamp(1, 10);
            let mut next = agent_cfg.clone();
            next.base_url = state.edit_base_url.trim().to_string();
            next.model = state.edit_model.trim().to_string();
            next.max_tool_steps = max_steps;
            let key_opt = if state.edit_api_key.trim().is_empty() {
                None
            } else {
                Some(state.edit_api_key.trim().to_string())
            };
            ipc.send(IpcRequest::SaveAgentConfig {
                config: next,
                api_key: key_opt,
            });
            ipc.send(IpcRequest::GetSnapshot);
            state.edit_api_key.clear();
            state.settings_open = false;
            on_toast(txt.t("Agent API 配置已保存", "Agent config saved").to_string(), false);
        } else if close {
            state.settings_open = false;
        }
    }

    // 2. Spotlight-style Ctrl+K Quick Command Palette
    if state.cmd_palette_open {
        let mut close = false;
        egui::Window::new("ctrl_k_command_palette")
            .order(egui::Order::Foreground)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 96.0))
            .default_width(540.0)
            .frame(
                Frame::new()
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0_f32, p.border_strong))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(16))
                    .shadow(p.card_shadow),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::SPARKLE).size(16.0).color(p.accent));
                    let resp = ui.add_sized(
                        [ui.available_width() - 56.0, 30.0],
                        egui::TextEdit::singleline(&mut state.cmd_palette_query)
                            .hint_text(txt.t(
                                "输入运维问题直达 Agent，或点选下方快捷操作（ESC 关闭）",
                                "Ask Ops Agent or pick a quick action (ESC to close)...",
                            ))
                            .frame(false),
                    );
                    resp.request_focus();
                    mono_tag(ui, "ESC", p);
                });

                let enter_pressed = ui.input(|i| i.key_pressed(Key::Enter));
                if enter_pressed && !state.cmd_palette_query.trim().is_empty() {
                    let q = state.cmd_palette_query.trim().to_string();
                    state.cmd_palette_query.clear();
                    ipc.send(IpcRequest::AgentSendMessage {
                        profile_id: active_profile_id.map(str::to_string),
                        message: q,
                    });
                    nav_target = Some(AgentNavTarget::Agent);
                    close = true;
                }

                ui.add_space(10.0);
                subtle_card_frame(p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(txt.t("快捷操作", "Quick Actions")).size(11.0).color(p.text_muted));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
                        if let Some(pid) = active_profile_id {
                            if soft_button(ui, icons::SHIELD_CHECK, txt.t("一键自检", "Preflight"), p.text_primary, p).clicked() {
                                ipc.send(IpcRequest::RunPreflight { profile_id: pid.to_string() });
                                close = true;
                            }
                            if soft_button(ui, icons::TERMINAL_WINDOW, txt.t("打开终端 SSH", "Terminal SSH"), p.text_primary, p).clicked() {
                                ipc.send(IpcRequest::OpenSystemTerminal { profile_id: pid.to_string() });
                                close = true;
                            }
                        }
                        if soft_button(ui, icons::DATABASE, txt.t("前往轻量查库", "Data Query"), p.text_primary, p).clicked() {
                            nav_target = Some(AgentNavTarget::DataQuery);
                            close = true;
                        }
                        if soft_button(ui, icons::GIT_DIFF, txt.t("前往数据同步", "Data Sync"), p.text_primary, p).clicked() {
                            nav_target = Some(AgentNavTarget::Sync);
                            close = true;
                        }
                        if soft_button(ui, icons::POWER, txt.t("断开全部隧道", "Stop All Tunnels"), p.danger, p).clicked() {
                            ipc.send(IpcRequest::StopAllTunnels);
                            close = true;
                        }
                    });
                });
            });

        if close {
            state.cmd_palette_open = false;
        }
    }

    nav_target
}
