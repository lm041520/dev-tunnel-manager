use dtm_common::config::{
    DbConnectionConfig, DbKind, ExternalToolsConfig, QuerySnippet, ServerProfile, ServiceKind,
};
use dtm_common::ipc::IpcRequest;
use dtm_common::models::{DbQueryResult, EnvInspectionReport};
use dtm_common::paths::AppPaths;
use egui::{Color32, CornerRadius, Frame, Margin, RichText, ScrollArea, Stroke, Ui, Vec2};
use egui_extras::{Column, TableBuilder};
use egui_phosphor::regular as icons;

use crate::i18n::Text;
use crate::ipc_client::IpcClientHandle;
use crate::theme::Palette;
use crate::widgets::{
    bento_card, bold_text, ghost_button, hairline_divider, mono_tag, primary_button, segment_pill,
    service_badge, soft_button, status_pill, styled_input, subtle_card_frame,
};

pub struct DataQueryViewState {
    pub active_db: DbKind,
    pub read_only_locked: bool,
    pub pg_query: String,
    pub redis_query: String,
    pub neo4j_query: String,
    pub is_loading: bool,
    pub last_result: Option<DbQueryResult>,
    pub env_report: Option<EnvInspectionReport>,
    pub snippet_name_draft: String,
    pub show_snippet_save: bool,
    pub settings_modal: Option<DbAndEnvSettingsDraft>,
}

pub struct DbAndEnvSettingsDraft {
    pub profile_id: String,
    pub db: DbConnectionConfig,
    pub pg_password: String,
    pub redis_password: String,
    pub neo4j_password: String,
    pub tools: ExternalToolsConfig,
    pub env_path: String,
}

impl Default for DataQueryViewState {
    fn default() -> Self {
        Self {
            active_db: DbKind::Postgres,
            read_only_locked: true,
            pg_query: "SELECT table_schema, table_name FROM information_schema.tables WHERE table_schema NOT IN ('pg_catalog', 'information_schema') ORDER BY table_schema, table_name LIMIT 50;".to_string(),
            redis_query: "INFO server".to_string(),
            neo4j_query: "MATCH (n) RETURN labels(n) AS label, count(n) AS count LIMIT 25".to_string(),
            is_loading: false,
            last_result: None,
            env_report: None,
            snippet_name_draft: String::new(),
            show_snippet_save: false,
            settings_modal: None,
        }
    }
}

impl DataQueryViewState {
    pub fn current_query_mut(&mut self) -> &mut String {
        match self.active_db {
            DbKind::Postgres => &mut self.pg_query,
            DbKind::Redis => &mut self.redis_query,
            DbKind::Neo4j => &mut self.neo4j_query,
        }
    }

    pub fn current_query(&self) -> &str {
        match self.active_db {
            DbKind::Postgres => &self.pg_query,
            DbKind::Redis => &self.redis_query,
            DbKind::Neo4j => &self.neo4j_query,
        }
    }
}

pub fn connection_url_for(profile: &ServerProfile, kind: DbKind) -> String {
    match kind {
        DbKind::Postgres => {
            let port = profile
                .tunnels
                .iter()
                .find(|t| t.service == ServiceKind::Postgres)
                .map(|t| t.local_port)
                .unwrap_or(profile.db.pg_local_port);
            format!(
                "postgresql://{}@127.0.0.1:{}/{}",
                profile.db.pg_user, port, profile.db.pg_database
            )
        }
        DbKind::Redis => {
            let port = profile
                .tunnels
                .iter()
                .find(|t| t.service == ServiceKind::Redis)
                .map(|t| t.local_port)
                .unwrap_or(profile.db.redis_local_port);
            format!("redis://127.0.0.1:{}/{}", port, profile.db.redis_db)
        }
        DbKind::Neo4j => {
            let port = profile
                .tunnels
                .iter()
                .find(|t| t.service == ServiceKind::Neo4jBolt)
                .map(|t| t.local_port)
                .unwrap_or(7687);
            format!("bolt://127.0.0.1:{port}")
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn render_data_query_view(
    state: &mut DataQueryViewState,
    profile_opt: Option<&ServerProfile>,
    snippets: &[QuerySnippet],
    tools: &ExternalToolsConfig,
    ipc: &IpcClientHandle,
    ui: &mut Ui,
    p: &Palette,
    txt: &Text,
    mut on_toast: impl FnMut(String, bool),
) {
    // 1. Editorial Header + Read-Only Safety Lock Pill
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(bold_text(
                txt.t("轻量查库与外联联动", "Lightweight Data Query & Tools"),
                18.5,
                p.text_primary,
            ));
            ui.label(
                RichText::new(txt.t(
                    "80% 高频只读速查内置完成 · 20% 重型建模一键防呆唤起专业客户端",
                    "Read-only safety lock by default · One-click external client launch with tunnel preflight",
                ))
                .size(12.0)
                .color(p.text_secondary),
            );
        });

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (lock_icon, lock_text, lock_color) = if state.read_only_locked {
                (
                    icons::LOCK_KEY,
                    txt.t("只读安全锁：开启", "Read-Only Lock: ON"),
                    p.success,
                )
            } else {
                (
                    icons::LOCK_KEY_OPEN,
                    txt.t("写操作已解锁（谨慎）", "Write Mode Unlocked"),
                    p.warning,
                )
            };

            let bg = Color32::from_rgba_unmultiplied(
                lock_color.r(),
                lock_color.g(),
                lock_color.b(),
                if p.is_dark { 34 } else { 24 },
            );
            if ui
                .add(
                    egui::Button::new(
                        RichText::new(format!("{lock_icon}  {lock_text}"))
                            .size(12.0)
                            .color(lock_color)
                            .strong(),
                    )
                    .fill(bg)
                    .stroke(Stroke::new(1.0_f32, lock_color))
                    .corner_radius(CornerRadius::same(20)),
                )
                .clicked()
            {
                state.read_only_locked = !state.read_only_locked;
            }
        });
    });

    ui.add_space(14.0);

    let Some(profile) = profile_opt else {
        bento_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(txt.t("请先创建或选择一台服务器 Profile。", "Please select a server profile first."))
                    .color(p.text_secondary),
            );
        });
        return;
    };

    // 2. Service Switcher + External Tool / Copy DSN / .env Controls Bento Bar
    bento_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let svc_badge_kind = match state.active_db {
                DbKind::Postgres => ServiceKind::Postgres,
                DbKind::Redis => ServiceKind::Redis,
                DbKind::Neo4j => ServiceKind::Neo4jBolt,
            };
            service_badge(ui, svc_badge_kind);
            ui.add_space(4.0);

            if segment_pill(ui, "PostgreSQL", state.active_db == DbKind::Postgres, p).clicked() {
                state.active_db = DbKind::Postgres;
            }
            if segment_pill(ui, "Redis", state.active_db == DbKind::Redis, p).clicked() {
                state.active_db = DbKind::Redis;
            }
            if segment_pill(ui, "Neo4j", state.active_db == DbKind::Neo4j, p).clicked() {
                state.active_db = DbKind::Neo4j;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if soft_button(
                    ui,
                    icons::SLIDERS_HORIZONTAL,
                    txt.t("连接与 .env 设置", "DB & .env"),
                    p.text_primary,
                    p,
                )
                .clicked()
                {
                    state.settings_modal = Some(DbAndEnvSettingsDraft {
                        profile_id: profile.id.clone(),
                        db: profile.db.clone(),
                        pg_password: String::new(),
                        redis_password: String::new(),
                        neo4j_password: String::new(),
                        tools: tools.clone(),
                        env_path: profile.env_file_path.clone().unwrap_or_default(),
                    });
                }

                let ext_label = match state.active_db {
                    DbKind::Postgres => txt.t("唤起 PG 客户端", "Open PG Client"),
                    DbKind::Redis => txt.t("唤起 Redis 客户端", "Open Redis Client"),
                    DbKind::Neo4j => txt.t("打开 Neo4j Browser", "Neo4j Browser"),
                };
                if soft_button(ui, icons::ARROW_SQUARE_OUT, ext_label, p.accent, p).clicked() {
                    ipc.send(IpcRequest::LaunchExternalClient {
                        profile_id: profile.id.clone(),
                        db_kind: state.active_db,
                    });
                    on_toast(
                        txt.t(
                            "正在检查并自动拉起对应隧道与外部工具...",
                            "Ensuring tunnel is online and launching client...",
                        )
                        .to_string(),
                        false,
                    );
                }

                if soft_button(
                    ui,
                    icons::COPY,
                    txt.t("复制连接串", "Copy URL"),
                    p.text_secondary,
                    p,
                )
                .clicked()
                {
                    let url = connection_url_for(profile, state.active_db);
                    ui.ctx().copy_text(url.clone());
                    on_toast(format!("已复制连接串: {url}"), false);
                }
            });
        });

        // Optional compact .env quick mode bar if `.env` path is configured on this profile
        if let Some(env_path) = &profile.env_file_path {
            if !env_path.trim().is_empty() {
                ui.add_space(10.0);
                hairline_divider(ui, p);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(icons::FILE_CODE).size(14.0).color(p.text_muted));
                    mono_tag(ui, env_path, p);
                    if let Some(rep) = &state.env_report {
                        status_pill(
                            ui,
                            &rep.summary,
                            if rep.diffs.iter().all(|d| d.matches_tunnel) {
                                p.success
                            } else {
                                p.warning
                            },
                            p,
                        );
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ghost_button(
                            ui,
                            &format!("{} {}", icons::DESKTOP_TOWER, txt.t("切回本地 Docker", "Local Mode")),
                            p.text_secondary,
                        )
                        .clicked()
                        {
                            ipc.send(IpcRequest::SwitchEnvMode {
                                profile_id: profile.id.clone(),
                                to_cloud: false,
                            });
                            on_toast("已切换 .env 至本地模式（已自动备份 .env.bak）".to_string(), false);
                        }
                        if ghost_button(
                            ui,
                            &format!("{} {}", icons::CLOUD_ARROW_UP, txt.t("切到云端底座", "Cloud Mode")),
                            p.accent,
                        )
                        .clicked()
                        {
                            ipc.send(IpcRequest::SwitchEnvMode {
                                profile_id: profile.id.clone(),
                                to_cloud: true,
                            });
                            on_toast("已切换 .env 至云端底座模式（已自动备份 .env.bak）".to_string(), false);
                        }
                        if ghost_button(
                            ui,
                            &format!("{} {}", icons::MAGNIFYING_GLASS, txt.t("预检 .env", "Verify .env")),
                            p.text_secondary,
                        )
                        .clicked()
                        {
                            ipc.send(IpcRequest::InspectEnvFile {
                                profile_id: profile.id.clone(),
                                env_path: None,
                            });
                        }
                    });
                });
            }
        }
    });

    ui.add_space(12.0);

    // 3. Saved Query Snippets Chip Strip
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        ui.label(
            RichText::new(format!("{} {}", icons::BOOKMARK_SIMPLE, txt.t("快捷收藏:", "Snippets:")))
                .size(11.5)
                .color(p.text_muted),
        );

        let active_db = state.active_db;
        for snip in snippets.iter().filter(|s| s.db_kind == active_db) {
            let resp = ui.add(
                egui::Button::new(RichText::new(&snip.name).size(11.5).color(p.text_primary))
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0_f32, p.border))
                    .corner_radius(CornerRadius::same(14)),
            );
            if resp.clicked() {
                *state.current_query_mut() = snip.query.clone();
                state.is_loading = true;
                ipc.send(IpcRequest::RunDbQuery {
                    profile_id: profile.id.clone(),
                    db_kind: state.active_db,
                    query: snip.query.clone(),
                    allow_write: !state.read_only_locked,
                });
            }
            if resp.secondary_clicked() {
                ipc.send(IpcRequest::DeleteSnippet {
                    snippet_id: snip.id.clone(),
                });
                ipc.send(IpcRequest::GetSnapshot);
                on_toast(format!("已删除收藏: {}", snip.name), false);
            }
            resp.on_hover_text(txt.t("左键立即执行 · 右键删除收藏", "Left-click to run · Right-click to delete"));
        }

        if ghost_button(
            ui,
            &format!("{} {}", icons::PLUS, txt.t("收藏当前语句", "Save Snippet")),
            p.accent,
        )
        .clicked()
        {
            state.show_snippet_save = !state.show_snippet_save;
        }
    });

    if state.show_snippet_save {
        ui.add_space(6.0);
        subtle_card_frame(p).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(txt.t("收藏名称:", "Name:")).size(12.0));
                ui.add(
                    egui::TextEdit::singleline(&mut state.snippet_name_draft)
                        .hint_text(txt.t("例如：最近 10 条反思记录", "e.g. Latest 10 reflections"))
                        .desired_width(220.0),
                );
                if primary_button(ui, icons::CHECK, txt.t("保存", "Save"), p).clicked()
                    && !state.snippet_name_draft.trim().is_empty()
                {
                    let snippet = QuerySnippet {
                        id: format!("snip-{}", chrono::Utc::now().timestamp_millis()),
                        name: state.snippet_name_draft.trim().to_string(),
                        db_kind: state.active_db,
                        query: state.current_query().to_string(),
                    };
                    ipc.send(IpcRequest::UpsertSnippet { snippet });
                    ipc.send(IpcRequest::GetSnapshot);
                    state.snippet_name_draft.clear();
                    state.show_snippet_save = false;
                    on_toast("已保存到查询收藏夹".to_string(), false);
                }
            });
        });
    }

    ui.add_space(10.0);

    // 4. Monospace Query Editor Bento Card
    bento_card(p).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let hint = match state.active_db {
            DbKind::Postgres => "SELECT * FROM your_table LIMIT 50;",
            DbKind::Redis => "GET my_key   |   LLEN celery   |   INFO memory",
            DbKind::Neo4j => "MATCH (n) RETURN n LIMIT 25",
        };

        Frame::new()
            .fill(if p.is_dark { p.bg_subtle } else { p.bg_canvas })
            .stroke(Stroke::new(1.0_f32, p.border_strong))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(state.current_query_mut())
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(4)
                        .desired_width(f32::INFINITY)
                        .hint_text(hint)
                        .frame(false),
                );
            });

        let ctrl_enter = ui.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter));

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let guard_note = if state.read_only_locked {
                txt.t(
                    "只读保护生效中（Ctrl+Enter 快捷执行）",
                    "Read-only guard active (Ctrl+Enter to run)",
                )
            } else {
                txt.t(
                    "注意：当前允许执行写/变更语句",
                    "Warning: write statements are currently permitted",
                )
            };
            ui.label(RichText::new(guard_note).size(11.5).color(p.text_muted));

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let run_clicked = primary_button(
                    ui,
                    icons::PLAY,
                    if state.is_loading {
                        txt.t("查询中...", "Running...")
                    } else {
                        txt.t("执行查询", "Run Query")
                    },
                    p,
                )
                .clicked();

                if run_clicked || ctrl_enter {
                    state.is_loading = true;
                    ipc.send(IpcRequest::RunDbQuery {
                        profile_id: profile.id.clone(),
                        db_kind: state.active_db,
                        query: state.current_query().to_string(),
                        allow_write: !state.read_only_locked,
                    });
                }

                if let Some(res) = &state.last_result {
                    if !res.rows.is_empty()
                        && soft_button(
                            ui,
                            icons::DOWNLOAD_SIMPLE,
                            txt.t("导出 CSV", "Export CSV"),
                            p.text_primary,
                            p,
                        )
                        .clicked()
                    {
                        let csv = res.to_csv();
                        let exports_dir = AppPaths::resolve().data_dir.join("exports");
                        let _ = std::fs::create_dir_all(&exports_dir);
                        let filename = format!(
                            "query_{}.csv",
                            chrono::Local::now().format("%Y%m%d_%H%M%S")
                        );
                        let file_path = exports_dir.join(filename);
                        match std::fs::write(&file_path, &csv) {
                            Ok(()) => {
                                ui.ctx().copy_text(csv);
                                on_toast(
                                    format!("已导出 CSV 至 {}（并已复制到剪贴板）", file_path.display()),
                                    false,
                                );
                            }
                            Err(err) => {
                                on_toast(format!("导出 CSV 失败: {err}"), true);
                            }
                        }
                    }
                }
            });
        });
    });

    ui.add_space(14.0);

    // 5. Results Table Bento Card
    if let Some(res) = &state.last_result {
        bento_card(p).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(bold_text(txt.t("查询结果", "Query Results"), 13.5, p.text_primary));
                mono_tag(ui, &format!("{} 行 · {} ms", res.rows.len(), res.elapsed_ms), p);
                if res.truncated {
                    status_pill(
                        ui,
                        txt.t("已截断至前 500 行", "Truncated to 500 rows"),
                        p.warning,
                        p,
                    );
                }
                if let Some(notice) = &res.notice {
                    status_pill(ui, notice, p.success, p);
                }
            });

            ui.add_space(10.0);

            if res.columns.is_empty() && res.rows.is_empty() {
                ui.label(
                    RichText::new(txt.t("执行成功，无返回行。", "Executed successfully; 0 rows returned."))
                        .size(12.0)
                        .color(p.text_muted),
                );
                return;
            }

            let col_count = res.columns.len().max(1);
            ScrollArea::horizontal().show(ui, |ui| {
                let mut builder = TableBuilder::new(ui)
                    .striped(true)
                    .resizable(true)
                    .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
                    .max_scroll_height(280.0);

                for idx in 0..col_count {
                    builder = if idx + 1 == col_count {
                        builder.column(Column::remainder().at_least(120.0))
                    } else {
                        builder.column(Column::initial(160.0).at_least(80.0).clip(true))
                    };
                }

                builder
                    .header(26.0, |mut header| {
                        for col_name in &res.columns {
                            header.col(|ui| {
                                ui.label(bold_text(col_name, 12.0, p.text_primary));
                            });
                        }
                    })
                    .body(|body| {
                        body.rows(24.0, res.rows.len(), |mut row| {
                            let r_idx = row.index();
                            let r_data = &res.rows[r_idx];
                            for c_idx in 0..col_count {
                                let cell_val = r_data.get(c_idx).map(|s| s.as_str()).unwrap_or("");
                                row.col(|ui| {
                                    let color = if cell_val == "NULL" {
                                        p.text_muted
                                    } else {
                                        p.text_secondary
                                    };
                                    ui.label(RichText::new(cell_val).monospace().size(11.5).color(color));
                                });
                            }
                        });
                    });
            });
        });
    }
}

pub fn render_db_settings_modal(
    state: &mut DataQueryViewState,
    profile_opt: Option<&ServerProfile>,
    ipc: &IpcClientHandle,
    ctx: &egui::Context,
    p: &Palette,
    txt: &Text,
    mut on_toast: impl FnMut(String, bool),
) {
    let Some(mut draft) = state.settings_modal.take() else {
        return;
    };

    let mut keep_open = true;
    let mut save_clicked = false;
    let mut import_env_clicked = false;

    egui::Window::new("db_and_env_settings_modal")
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
                .corner_radius(CornerRadius::same(16))
                .inner_margin(Margin::same(22))
                .shadow(p.card_shadow),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(bold_text(
                    txt.t("数据库连接、外联工具与 .env 配置", "Database, External Clients & .env"),
                    15.0,
                    p.text_primary,
                ));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ghost_button(ui, icons::X, p.text_muted).clicked() {
                        keep_open = false;
                    }
                });
            });
            ui.label(
                RichText::new(txt.t(
                    "密码留空表示保持系统密钥链（keyring）中的现有值，绝不明文写入 config.toml",
                    "Passwords are stored exclusively in OS keyring; leave blank to keep existing",
                ))
                .size(11.5)
                .color(p.text_muted),
            );

            ui.add_space(12.0);

            // 1. Local .env path + Reverse Import
            subtle_card_frame(p).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(bold_text(txt.t("本地项目 .env 路径", "Local .env File Path"), 12.5, p.text_primary));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ghost_button(
                            ui,
                            &format!("{} {}", icons::DOWNLOAD_SIMPLE, txt.t("从 .env 反向导入", "Import from .env")),
                            p.accent,
                        )
                        .clicked()
                        {
                            import_env_clicked = true;
                        }
                    });
                });
                ui.add_space(4.0);
                styled_input(ui, &mut draft.env_path, "E:/Projects/my-app/.env", true, p);
            });

            ui.add_space(10.0);

            // 2. PostgreSQL / Redis / Neo4j credentials
            ui.columns(3, |cols| {
                cols[0].vertical(|ui| {
                    ui.label(RichText::new("PG 用户名").size(11.5).color(p.text_secondary));
                    styled_input(ui, &mut draft.db.pg_user, "postgres", true, p);
                });
                cols[1].vertical(|ui| {
                    ui.label(RichText::new("PG 数据库名").size(11.5).color(p.text_secondary));
                    styled_input(ui, &mut draft.db.pg_database, "postgres", true, p);
                });
                cols[2].vertical(|ui| {
                    ui.label(RichText::new("PG 密码 (keyring)").size(11.5).color(p.text_secondary));
                    styled_input(ui, &mut draft.pg_password, "留空不修改", true, p);
                });
            });

            ui.add_space(8.0);
            ui.columns(3, |cols| {
                cols[0].vertical(|ui| {
                    ui.label(RichText::new("Redis 密码 (keyring)").size(11.5).color(p.text_secondary));
                    styled_input(ui, &mut draft.redis_password, "无密码可留空", true, p);
                });
                cols[1].vertical(|ui| {
                    ui.label(RichText::new("Neo4j 用户名").size(11.5).color(p.text_secondary));
                    styled_input(ui, &mut draft.db.neo4j_user, "neo4j", true, p);
                });
                cols[2].vertical(|ui| {
                    ui.label(RichText::new("Neo4j 密码 (keyring)").size(11.5).color(p.text_secondary));
                    styled_input(ui, &mut draft.neo4j_password, "留空不修改", true, p);
                });
            });

            ui.add_space(10.0);

            // 3. External client executables
            let mut pg_exe = draft.tools.postgres_client_path.clone().unwrap_or_default();
            let mut rd_exe = draft.tools.redis_client_path.clone().unwrap_or_default();
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    ui.label(RichText::new("本地 PG 客户端路径 (Navicat/DBeaver)").size(11.5).color(p.text_secondary));
                    styled_input(ui, &mut pg_exe, "C:/Program Files/Navicat/navicat.exe", true, p);
                });
                cols[1].vertical(|ui| {
                    ui.label(RichText::new("本地 Redis 客户端路径").size(11.5).color(p.text_secondary));
                    styled_input(ui, &mut rd_exe, "C:/Program Files/RedisInsight/RedisInsight.exe", true, p);
                });
            });
            draft.tools.postgres_client_path = if pg_exe.trim().is_empty() {
                None
            } else {
                Some(pg_exe.trim().to_string())
            };
            draft.tools.redis_client_path = if rd_exe.trim().is_empty() {
                None
            } else {
                Some(rd_exe.trim().to_string())
            };

            ui.add_space(16.0);
            hairline_divider(ui, p);
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if primary_button(ui, icons::CHECK, txt.t("保存设置", "Save Settings"), p)
                        .clicked()
                    {
                        save_clicked = true;
                        keep_open = false;
                    }
                    if soft_button(ui, "", txt.t("取消", "Cancel"), p.text_secondary, p).clicked() {
                        keep_open = false;
                    }
                });
            });
        });

    if import_env_clicked && !draft.env_path.trim().is_empty() {
        ipc.send(IpcRequest::ImportFromEnvFile {
            profile_id: draft.profile_id.clone(),
            env_path: draft.env_path.trim().to_string(),
        });
        ipc.send(IpcRequest::GetSnapshot);
        on_toast("已从 .env 反向导入连接配置与密钥链凭据".to_string(), false);
        keep_open = false;
    } else if save_clicked {
        // Send UpsertProfile FIRST (only updating env_file_path) so it never clobbers
        // the `*_password_secret_ref` fields written by `SaveDbConnection` below.
        if let Some(existing) = profile_opt {
            let mut updated_profile = existing.clone();
            updated_profile.env_file_path = if draft.env_path.trim().is_empty() {
                None
            } else {
                Some(draft.env_path.trim().to_string())
            };
            ipc.send(IpcRequest::UpsertProfile {
                profile: updated_profile,
            });
        }
        ipc.send(IpcRequest::SaveDbConnection {
            profile_id: draft.profile_id.clone(),
            db: draft.db.clone(),
            pg_password: Some(draft.pg_password.clone()).filter(|s| !s.is_empty()),
            redis_password: Some(draft.redis_password.clone()).filter(|s| !s.is_empty()),
            neo4j_password: Some(draft.neo4j_password.clone()).filter(|s| !s.is_empty()),
        });
        ipc.send(IpcRequest::UpdateExternalTools {
            tools: draft.tools.clone(),
        });
        ipc.send(IpcRequest::GetSnapshot);
        on_toast("已保存数据库与外联配置".to_string(), false);
    }

    if keep_open {
        state.settings_modal = Some(draft);
    }
}
