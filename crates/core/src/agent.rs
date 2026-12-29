//! Built-in Ops Agent implementing an OpenAI-compatible tool-calling loop over allowlisted
//! `CoreFacade` operations with L1/L2/L3 permission enforcement and `audit.jsonl` logging.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use chrono::Utc;
use dtm_common::config::DbKind;
use dtm_common::ipc::{DockerOp, IpcEvent, IpcRequest, IpcResponse};
use dtm_common::models::{
    AgentChatMessage, AgentRole, AuditEntry, ConnectionTestResult, PromptKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::RwLock;

use crate::env::redact_url_password;
use crate::facade::CoreFacade;
use crate::secrets::redact_secrets;
use crate::sync::append_audit_log;

const MAX_TOOL_OUTPUT_BYTES: usize = 4096;
const MAX_CHAT_HISTORY: usize = 60;
const L3_APPROVAL_TIMEOUT_SECS: u64 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolLevel {
    L1ReadOnly,
    L2Reversible,
    L3HighImpact,
}

pub fn classify_tool_level(tool_name: &str) -> Option<ToolLevel> {
    match tool_name {
        "list_profiles_and_tunnels"
        | "get_server_metrics"
        | "list_docker_containers"
        | "get_container_logs"
        | "query_docker_disk_usage"
        | "run_preflight"
        | "run_readonly_db_query" => Some(ToolLevel::L1ReadOnly),
        "start_tunnel"
        | "stop_tunnel"
        | "docker_start_container"
        | "docker_restart_container" => Some(ToolLevel::L2Reversible),
        "docker_stop_container" | "prune_docker_safe" => Some(ToolLevel::L3HighImpact),
        _ => None,
    }
}

/// Returns the structured OpenAI function-calling schema for all allowlisted tools.
/// Generic shell execution is strictly excluded by design.
pub fn build_tool_schemas() -> Vec<Value> {
    vec![
        tool_def(
            "list_profiles_and_tunnels",
            "List configured server profiles, port forwarding rules, and live tunnel statuses (L1 read-only).",
            json!({ "type": "object", "properties": {}, "required": [] }),
        ),
        tool_def(
            "get_server_metrics",
            "Get latest CPU, RAM, Swap, and Disk metrics for a server profile (L1 read-only).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string", "description": "Target server profile ID (optional; defaults to active profile)." }
                },
                "required": []
            }),
        ),
        tool_def(
            "list_docker_containers",
            "List remote Docker containers with state, image, memory usage, and OOMKilled flag (L1 read-only).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" }
                },
                "required": []
            }),
        ),
        tool_def(
            "get_container_logs",
            "Fetch recent log lines from a remote Docker container (L1 read-only, capped at 120 lines).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "container_name": { "type": "string", "description": "Docker container name" },
                    "tail": { "type": "integer", "description": "Number of tail lines (10-120, default 60)" }
                },
                "required": ["container_name"]
            }),
        ),
        tool_def(
            "query_docker_disk_usage",
            "Run `docker system df` on the remote host to inspect reclaimable image and build cache space (L1 read-only).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" }
                },
                "required": []
            }),
        ),
        tool_def(
            "run_preflight",
            "Run the 5-step Environment Preflight Doctor check for a profile (L1 read-only).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" }
                },
                "required": []
            }),
        ),
        tool_def(
            "run_readonly_db_query",
            "Execute a strictly read-only query against PostgreSQL, Redis, or Neo4j via local tunnel (L1 read-only).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "db_kind": { "type": "string", "enum": ["postgres", "redis", "neo4j"] },
                    "query": { "type": "string", "description": "Read-only SQL, Redis command, or Cypher query" }
                },
                "required": ["db_kind", "query"]
            }),
        ),
        tool_def(
            "start_tunnel",
            "Start a configured SSH port forwarding tunnel (L2 reversible).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "tunnel_id": { "type": "string" }
                },
                "required": ["tunnel_id"]
            }),
        ),
        tool_def(
            "stop_tunnel",
            "Stop an active SSH port forwarding tunnel (L2 reversible).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "tunnel_id": { "type": "string" }
                },
                "required": ["tunnel_id"]
            }),
        ),
        tool_def(
            "docker_start_container",
            "Start a stopped remote Docker container (L2 reversible).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "container_name": { "type": "string" }
                },
                "required": ["container_name"]
            }),
        ),
        tool_def(
            "docker_restart_container",
            "Restart a remote Docker container (L2 reversible).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "container_name": { "type": "string" }
                },
                "required": ["container_name"]
            }),
        ),
        tool_def(
            "docker_stop_container",
            "Stop a running remote Docker container (L3 high-impact: requires explicit user approval).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "container_name": { "type": "string" }
                },
                "required": ["container_name"]
            }),
        ),
        tool_def(
            "prune_docker_safe",
            "Clean dangling Docker images and build cache without touching volumes (L3 high-impact: requires explicit user approval).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" }
                },
                "required": []
            }),
        ),
    ]
}

fn tool_def(name: &str, description: &str, parameters: Value) -> Value {
    json!({
        "type": "function",
        "function": {
            "name": name,
            "description": description,
            "parameters": parameters,
        }
    })
}

/// Normalizes an OpenAI-compatible base URL into a `/chat/completions` endpoint,
/// tolerating users pasting either `https://api.deepseek.com`, `https://api.deepseek.com/v1`,
/// or the full `https://api.deepseek.com/chat/completions` URL.
pub fn resolve_chat_completions_url(base_url: &str) -> String {
    let trimmed = base_url.trim().trim_end_matches('/');
    if trimmed.ends_with("/chat/completions") {
        trimmed.to_string()
    } else {
        format!("{trimmed}/chat/completions")
    }
}

/// Redacts secrets & URL credentials and truncates tool output to 4 KB before sending to an LLM.
pub fn sanitize_tool_output(raw: &str, known_secrets: &[&str]) -> String {
    let step1 = redact_secrets(raw, known_secrets);
    let step2 = step1
        .split_whitespace()
        .map(|tok| {
            if tok.contains("://") && tok.contains('@') {
                redact_url_password(tok)
            } else {
                tok.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    if step2.len() <= MAX_TOOL_OUTPUT_BYTES {
        return step2;
    }
    let mut end = MAX_TOOL_OUTPUT_BYTES;
    while end > 0 && !step2.is_char_boundary(end) {
        end -= 1;
    }
    format!(
        "{}\n...[truncated to {} bytes]",
        &step2[..end],
        MAX_TOOL_OUTPUT_BYTES
    )
}

pub struct OpsAgentService {
    messages: RwLock<Vec<AgentChatMessage>>,
    busy: AtomicBool,
    msg_counter: AtomicU64,
    http: reqwest::Client,
}

impl OpsAgentService {
    pub fn new() -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            messages: RwLock::new(Vec::new()),
            busy: AtomicBool::new(false),
            msg_counter: AtomicU64::new(1),
            http,
        }
    }

    pub async fn history(&self) -> Vec<AgentChatMessage> {
        self.messages.read().await.clone()
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Relaxed)
    }

    pub async fn clear_history(&self) {
        self.messages.write().await.clear();
    }

    /// Probes the configured (or draft) OpenAI-compatible endpoint with a minimal 1-token request.
    pub async fn test_connection(
        &self,
        facade: &CoreFacade,
        base_url: &str,
        model: &str,
        api_key_override: Option<&str>,
    ) -> ConnectionTestResult {
        let base = base_url.trim();
        let model_name = model.trim();
        if base.is_empty() || model_name.is_empty() {
            return ConnectionTestResult {
                profile_id: "agent".to_string(),
                ok: false,
                rtt_ms: None,
                message: "请先填写 Base URL 和模型名称".to_string(),
            };
        }

        let endpoint = resolve_chat_completions_url(base);
        let is_local_llm = base.contains("127.0.0.1") || base.contains("localhost");
        let api_key = api_key_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| {
                let sref = "agent-llm-api-key";
                facade.secrets().get(sref).ok()
            })
            .unwrap_or_default();

        if api_key.is_empty() && !is_local_llm {
            return ConnectionTestResult {
                profile_id: "agent".to_string(),
                ok: false,
                rtt_ms: None,
                message: "未提供 API Key（请填写后测试）".to_string(),
            };
        }

        let body = json!({
            "model": model_name,
            "messages": [{ "role": "user", "content": "ping" }],
            "max_tokens": 1,
        });

        let mut req = self.http.post(&endpoint).json(&body);
        if !api_key.is_empty() {
            req = req.bearer_auth(&api_key);
        }

        let start = Instant::now();
        match req.send().await {
            Ok(resp) => {
                let rtt = start.elapsed().as_millis() as u32;
                let status = resp.status();
                let raw = resp.text().await.unwrap_or_default();
                if status.is_success() {
                    ConnectionTestResult {
                        profile_id: "agent".to_string(),
                        ok: true,
                        rtt_ms: Some(rtt),
                        message: format!("Agent 连接成功 · {model_name} ({rtt} ms)"),
                    }
                } else {
                    let preview: String = raw.chars().take(180).collect();
                    ConnectionTestResult {
                        profile_id: "agent".to_string(),
                        ok: false,
                        rtt_ms: Some(rtt),
                        message: format!("HTTP {status} ({endpoint}): {preview}"),
                    }
                }
            }
            Err(err) => ConnectionTestResult {
                profile_id: "agent".to_string(),
                ok: false,
                rtt_ms: None,
                message: format!("请求失败 ({endpoint}): {err}"),
            },
        }
    }

    fn next_id(&self, prefix: &str) -> String {
        format!(
            "{prefix}-{}",
            self.msg_counter.fetch_add(1, Ordering::Relaxed)
        )
    }

    async fn push_message(
        &self,
        facade: &CoreFacade,
        role: AgentRole,
        content: impl Into<String>,
        tool_name: Option<String>,
    ) {
        let msg = AgentChatMessage {
            id: self.next_id("msg"),
            role,
            content: content.into(),
            tool_name,
            timestamp: Utc::now(),
        };
        {
            let mut list = self.messages.write().await;
            if list.len() >= MAX_CHAT_HISTORY {
                list.remove(0);
            }
            list.push(msg.clone());
        }
        facade.emit_event(IpcEvent::AgentMessageAdded(msg));
    }

    pub async fn send_message(
        self: &Arc<Self>,
        facade: Arc<CoreFacade>,
        profile_id: Option<String>,
        user_message: String,
    ) -> Result<()> {
        let trimmed = user_message.trim();
        if trimmed.is_empty() {
            bail!("消息不能为空");
        }
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            bail!("运维 Agent 正在处理上一条指令，请稍候");
        }

        facade.emit_event(IpcEvent::AgentBusyChanged { busy: true });
        self.push_message(&facade, AgentRole::User, trimmed, None)
            .await;

        let svc = self.clone();
        tokio::spawn(async move {
            if let Err(err) = svc.run_conversation_turn(&facade, profile_id).await {
                svc.push_message(
                    &facade,
                    AgentRole::Assistant,
                    format!("执行中断：{err:#}"),
                    None,
                )
                .await;
            }
            svc.busy.store(false, Ordering::SeqCst);
            facade.emit_event(IpcEvent::AgentBusyChanged { busy: false });
        });

        Ok(())
    }

    async fn run_conversation_turn(
        &self,
        facade: &Arc<CoreFacade>,
        active_profile_id: Option<String>,
    ) -> Result<()> {
        let snap = facade.snapshot().await;
        let agent_cfg = snap.config.agent.clone();
        let base_url = agent_cfg.base_url.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            bail!("尚未配置 Agent Base URL，请点击右上角“API 配置”进行设置");
        }

        let is_local_llm =
            base_url.contains("127.0.0.1") || base_url.contains("localhost");
        let api_key = agent_cfg
            .api_key_secret_ref
            .as_deref()
            .and_then(|sref| facade.secrets().get(sref).ok())
            .unwrap_or_default();

        if api_key.is_empty() && !is_local_llm {
            bail!("尚未配置 LLM API Key，请点击右上角“API 配置”填入（密钥仅存于系统钥匙串）");
        }

        let default_pid = active_profile_id
            .or_else(|| snap.config.profiles.first().map(|p| p.id.clone()));

        let mut known_secret_strings: Vec<String> = Vec::new();
        if !api_key.is_empty() {
            known_secret_strings.push(api_key.clone());
        }
        for p in &snap.config.profiles {
            for sref in [
                p.db.pg_password_secret_ref.as_deref(),
                p.db.redis_password_secret_ref.as_deref(),
                p.db.neo4j_password_secret_ref.as_deref(),
            ]
            .into_iter()
            .flatten()
            {
                if let Ok(val) = facade.secrets().get(sref) {
                    if !val.is_empty() {
                        known_secret_strings.push(val);
                    }
                }
            }
        }
        let known_secret_refs: Vec<&str> = known_secret_strings.iter().map(String::as_str).collect();

        let system_prompt = format!(
            "You are the built-in DevTunnelManager Ops Agent. \
            You help developers diagnose SSH tunnels, 4C4G cloud server memory/disk health, Docker containers, and read-only database queries. \
            Active server profile_id: {}. \
            Rules: \
            1. Always prefer calling structured tools to inspect real state instead of guessing. \
            2. Reply concisely in the user's language (default Chinese) with actionable next steps. \
            3. Never claim you executed a shell command; only allowlisted tools exist.",
            default_pid.as_deref().unwrap_or("(none)")
        );

        let mut oai_messages: Vec<Value> = vec![json!({
            "role": "system",
            "content": system_prompt,
        })];

        // Include recent User & Assistant turns for conversational context
        let history = self.messages.read().await.clone();
        for m in history.iter().rev().take(12).collect::<Vec<_>>().into_iter().rev() {
            match m.role {
                AgentRole::User => oai_messages.push(json!({
                    "role": "user",
                    "content": m.content,
                })),
                AgentRole::Assistant => oai_messages.push(json!({
                    "role": "assistant",
                    "content": m.content,
                })),
                AgentRole::Tool => {}
            }
        }

        let tools = build_tool_schemas();
        let max_steps = agent_cfg.max_tool_steps.clamp(1, 10);
        let endpoint = resolve_chat_completions_url(&base_url);

        for _step in 0..max_steps {
            let body = json!({
                "model": agent_cfg.model,
                "messages": oai_messages,
                "tools": tools,
                "tool_choice": "auto",
                "temperature": 0.2,
            });

            let mut req = self.http.post(&endpoint).json(&body);
            if !api_key.is_empty() {
                req = req.bearer_auth(&api_key);
            }

            let resp = req
                .send()
                .await
                .with_context(|| format!("请求 LLM 接口失败 ({endpoint})"))?;

            let status = resp.status();
            let raw_text = resp.text().await.unwrap_or_default();
            if !status.is_success() {
                let preview: String = raw_text.chars().take(300).collect();
                bail!("LLM 接口返回 HTTP {status}: {preview}");
            }

            let parsed: ChatCompletionResponse = serde_json::from_str(&raw_text)
                .context("无法解析 LLM 返回的 OpenAI 兼容 JSON")?;
            let Some(choice) = parsed.choices.into_iter().next() else {
                bail!("LLM 返回了空的 choices 列表");
            };

            let assistant_msg = choice.message;
            let tool_calls = assistant_msg.tool_calls.unwrap_or_default();

            if tool_calls.is_empty() {
                let reply = assistant_msg
                    .content
                    .unwrap_or_else(|| "（模型未返回文本内容）".to_string());
                self.push_message(facade, AgentRole::Assistant, reply, None)
                    .await;
                return Ok(());
            }

            // Record assistant tool_calls turn in OpenAI message list
            oai_messages.push(json!({
                "role": "assistant",
                "content": assistant_msg.content.unwrap_or_default(),
                "tool_calls": tool_calls,
            }));

            for tc in tool_calls {
                let tool_name = tc.function.name;
                let args: Value =
                    serde_json::from_str(&tc.function.arguments).unwrap_or_else(|_| json!({}));

                let raw_result = self
                    .execute_allowlisted_tool(facade, &tool_name, &args, default_pid.as_deref())
                    .await;
                let sanitized = sanitize_tool_output(&raw_result, &known_secret_refs);

                let ui_preview: String = sanitized.chars().take(240).collect();
                self.push_message(
                    facade,
                    AgentRole::Tool,
                    ui_preview,
                    Some(tool_name.clone()),
                )
                .await;

                oai_messages.push(json!({
                    "role": "tool",
                    "tool_call_id": tc.id,
                    "name": tool_name,
                    "content": sanitized,
                }));
            }
        }

        self.push_message(
            facade,
            AgentRole::Assistant,
            format!("已达到单轮最大工具调用步数（{max_steps} 步），请细化问题后继续。"),
            None,
        )
        .await;
        Ok(())
    }

    async fn execute_allowlisted_tool(
        &self,
        facade: &Arc<CoreFacade>,
        tool_name: &str,
        args: &Value,
        default_profile_id: Option<&str>,
    ) -> String {
        let Some(level) = classify_tool_level(tool_name) else {
            return format!("ERROR: tool '{tool_name}' is not in the allowlist.");
        };

        let resolve_pid = || -> Result<String, String> {
            args.get("profile_id")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .or_else(|| default_profile_id.map(str::to_string))
                .ok_or_else(|| "ERROR: no server profile_id available".to_string())
        };

        // L3 Approval Gate: wait for explicit user approval in GUI before executing!
        if level == ToolLevel::L3HighImpact {
            let target = args
                .get("container_name")
                .and_then(|v| v.as_str())
                .or_else(|| args.get("profile_id").and_then(|v| v.as_str()))
                .or(default_profile_id)
                .unwrap_or("unknown")
                .to_string();
            let prompt_id = self.next_id("agent-l3");
            let rx = facade
                .enqueue_prompt(
                    prompt_id.clone(),
                    PromptKind::L3Approval {
                        action: tool_name.to_string(),
                        target: target.clone(),
                        summary: format!(
                            "运维 Agent 请求执行高危操作 `{tool_name}`（目标：{target}），是否放行？"
                        ),
                    },
                )
                .await;

            let approved = matches!(
                tokio::time::timeout(Duration::from_secs(L3_APPROVAL_TIMEOUT_SECS), rx).await,
                Ok(Ok(true))
            );
            if !approved {
                let _ = append_audit_log(
                    &facade.paths().audit_log_file,
                    AuditEntry {
                        timestamp: Utc::now(),
                        actor: "agent".to_string(),
                        level: "L3".to_string(),
                        action: tool_name.to_string(),
                        target,
                        success: false,
                        detail: Some("User rejected or approval timed out".to_string()),
                    },
                );
                return "ERROR: User rejected L3 approval or approval timed out.".to_string();
            }
        }

        let (ok, output) = match tool_name {
            "list_profiles_and_tunnels" => {
                let snap = facade.snapshot().await;
                let summary: Vec<Value> = snap
                    .config
                    .profiles
                    .iter()
                    .map(|p| {
                        let rules: Vec<Value> = p
                            .tunnels
                            .iter()
                            .map(|t| {
                                let st = snap.tunnels.iter().find(|rt| {
                                    rt.profile_id == p.id && rt.tunnel_id == t.id
                                });
                                json!({
                                    "tunnel_id": t.id,
                                    "name": t.name,
                                    "local_port": t.local_port,
                                    "remote_port": t.remote_port,
                                    "linked_container": t.linked_container,
                                    "state": st.map(|s| format!("{:?}", s.state)).unwrap_or_else(|| "Stopped".to_string()),
                                    "service_healthy": st.and_then(|s| s.service_healthy),
                                })
                            })
                            .collect();
                        json!({
                            "profile_id": p.id,
                            "name": p.name,
                            "host": p.host,
                            "tunnels": rules,
                        })
                    })
                    .collect();
                (true, serde_json::to_string_pretty(&summary).unwrap_or_default())
            }
            "get_server_metrics" => match resolve_pid() {
                Ok(pid) => {
                    let snap = facade.snapshot().await;
                    if let Some(m) = snap.metrics.iter().find(|m| m.profile_id == pid) {
                        (
                            true,
                            json!({
                                "profile_id": m.profile_id,
                                "cpu_percent": m.cpu_percent,
                                "mem_used_mb": m.mem_used_mb,
                                "mem_total_mb": m.mem_total_mb,
                                "mem_usage_percent": m.mem_usage_percent(),
                                "swap_used_mb": m.swap_used_mb,
                                "swap_total_mb": m.swap_total_mb,
                                "disk_used_gb": m.disk_used_gb,
                                "disk_total_gb": m.disk_total_gb,
                            })
                            .to_string(),
                        )
                    } else {
                        (false, format!("No metrics collected yet for profile '{pid}'"))
                    }
                }
                Err(e) => (false, e),
            },
            "list_docker_containers" => {
                let snap = facade.snapshot().await;
                (
                    true,
                    serde_json::to_string_pretty(&snap.containers).unwrap_or_default(),
                )
            }
            "get_container_logs" => match resolve_pid() {
                Ok(pid) => {
                    let cname = args
                        .get("container_name")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default();
                    let tail = args
                        .get("tail")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(60)
                        .clamp(10, 120) as u32;
                    match facade.handle_request_boxed(IpcRequest::GetContainerLogs {
                        profile_id: pid,
                        container_name: cname.to_string(),
                        tail,
                    })
                    .await
                    {
                        IpcResponse::ContainerLogs { logs, .. } => (true, logs),
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    }
                }
                Err(e) => (false, e),
            },
            "query_docker_disk_usage" => match resolve_pid() {
                Ok(pid) => match facade.handle_request_boxed(IpcRequest::QueryDockerDiskUsage { profile_id: pid })
                .await
                {
                    IpcResponse::DockerDisk(disk) => {
                        (true, serde_json::to_string_pretty(&disk).unwrap_or_default())
                    }
                    IpcResponse::Error { message } => (false, message),
                    _ => (false, "Unexpected response".to_string()),
                },
                Err(e) => (false, e),
            },
            "run_preflight" => match resolve_pid() {
                Ok(pid) => match facade.handle_request_boxed(IpcRequest::RunPreflight { profile_id: pid })
                .await
                {
                    IpcResponse::Preflight(rep) => {
                        (true, serde_json::to_string_pretty(&rep).unwrap_or_default())
                    }
                    IpcResponse::Error { message } => (false, message),
                    _ => (false, "Unexpected response".to_string()),
                },
                Err(e) => (false, e),
            },
            "run_readonly_db_query" => match resolve_pid() {
                Ok(pid) => {
                    let kind_str = args
                        .get("db_kind")
                        .and_then(|v| v.as_str())
                        .unwrap_or("postgres");
                    let db_kind = match kind_str {
                        "redis" => DbKind::Redis,
                        "neo4j" => DbKind::Neo4j,
                        _ => DbKind::Postgres,
                    };
                    let query = args
                        .get("query")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    // Strictly read-only: allow_write is ALWAYS false for Ops Agent!
                    match facade.handle_request_boxed(IpcRequest::RunDbQuery {
                        profile_id: pid,
                        db_kind,
                        query,
                        allow_write: false,
                    })
                    .await
                    {
                        IpcResponse::DbQuery(res) => {
                            (true, serde_json::to_string(&res).unwrap_or_default())
                        }
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    }
                }
                Err(e) => (false, e),
            },
            "start_tunnel" => match resolve_pid() {
                Ok(pid) => {
                    let tid = args
                        .get("tunnel_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    match facade.handle_request_boxed(IpcRequest::StartTunnel {
                        profile_id: pid,
                        tunnel_id: tid.clone(),
                    })
                    .await
                    {
                        IpcResponse::Ok => (true, format!("Tunnel '{tid}' started")),
                        IpcResponse::PortConflict(c) => (
                            false,
                            format!(
                                "Port {} occupied by {} (PID {})",
                                c.port, c.process_name, c.pid
                            ),
                        ),
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    }
                }
                Err(e) => (false, e),
            },
            "stop_tunnel" => match resolve_pid() {
                Ok(pid) => {
                    let tid = args
                        .get("tunnel_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_string();
                    match facade.handle_request_boxed(IpcRequest::StopTunnel {
                        profile_id: pid,
                        tunnel_id: tid.clone(),
                    })
                    .await
                    {
                        IpcResponse::Ok => (true, format!("Tunnel '{tid}' stopped")),
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    }
                }
                Err(e) => (false, e),
            },
            "docker_start_container" | "docker_restart_container" | "docker_stop_container" => {
                match resolve_pid() {
                    Ok(pid) => {
                        let cname = args
                            .get("container_name")
                            .and_then(|v| v.as_str())
                            .unwrap_or_default()
                            .to_string();
                        let op = match tool_name {
                            "docker_start_container" => DockerOp::Start,
                            "docker_restart_container" => DockerOp::Restart,
                            _ => DockerOp::Stop,
                        };
                        match facade.handle_request_boxed(IpcRequest::DockerAction {
                            profile_id: pid,
                            container_name: cname.clone(),
                            op,
                        })
                        .await
                        {
                            IpcResponse::Ok => (true, format!("Docker {op:?} succeeded for '{cname}'")),
                            IpcResponse::Error { message } => (false, message),
                            _ => (false, "Unexpected response".to_string()),
                        }
                    }
                    Err(e) => (false, e),
                }
            }
            "prune_docker_safe" => match resolve_pid() {
                Ok(pid) => match facade.handle_request_boxed(IpcRequest::PruneDockerSafe { profile_id: pid })
                .await
                {
                    IpcResponse::Ok => {
                        (true, "Completed safe Docker prune (volumes untouched)".to_string())
                    }
                    IpcResponse::Error { message } => (false, message),
                    _ => (false, "Unexpected response".to_string()),
                },
                Err(e) => (false, e),
            },
            _ => (false, format!("Unknown tool '{tool_name}'")),
        };

        if matches!(level, ToolLevel::L2Reversible | ToolLevel::L3HighImpact) {
            let lvl_str = match level {
                ToolLevel::L2Reversible => "L2",
                ToolLevel::L3HighImpact => "L3",
                ToolLevel::L1ReadOnly => "L1",
            };
            let _ = append_audit_log(
                &facade.paths().audit_log_file,
                AuditEntry {
                    timestamp: Utc::now(),
                    actor: "agent".to_string(),
                    level: lvl_str.to_string(),
                    action: tool_name.to_string(),
                    target: args.to_string(),
                    success: ok,
                    detail: Some(output.chars().take(200).collect()),
                },
            );
        }

        output
    }
}

impl Default for OpsAgentService {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatAssistantMessage,
}

#[derive(Debug, Deserialize)]
struct ChatAssistantMessage {
    content: Option<String>,
    tool_calls: Option<Vec<ChatToolCall>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ChatToolCall {
    id: String,
    #[serde(rename = "type")]
    call_type: Option<String>,
    function: ChatFunctionCall,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ChatFunctionCall {
    name: String,
    arguments: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_schema_contains_no_shell_exec() {
        let schemas = build_tool_schemas();
        assert!(schemas.len() >= 10);
        for s in &schemas {
            let name = s["function"]["name"].as_str().unwrap_or("");
            assert!(!name.contains("shell"));
            assert!(!name.contains("exec"));
            assert!(classify_tool_level(name).is_some());
        }
        assert!(classify_tool_level("exec_shell").is_none());
    }

    #[test]
    fn agent_approval_level_classification() {
        assert_eq!(
            classify_tool_level("get_server_metrics"),
            Some(ToolLevel::L1ReadOnly)
        );
        assert_eq!(
            classify_tool_level("run_readonly_db_query"),
            Some(ToolLevel::L1ReadOnly)
        );
        assert_eq!(
            classify_tool_level("docker_restart_container"),
            Some(ToolLevel::L2Reversible)
        );
        assert_eq!(
            classify_tool_level("docker_stop_container"),
            Some(ToolLevel::L3HighImpact)
        );
        assert_eq!(
            classify_tool_level("prune_docker_safe"),
            Some(ToolLevel::L3HighImpact)
        );
    }

    #[test]
    fn resolve_url_handles_full_and_base_paths() {
        assert_eq!(
            resolve_chat_completions_url("https://api.deepseek.com"),
            "https://api.deepseek.com/chat/completions"
        );
        assert_eq!(
            resolve_chat_completions_url("https://api.deepseek.com/v1/"),
            "https://api.deepseek.com/v1/chat/completions"
        );
        assert_eq!(
            resolve_chat_completions_url("https://api.deepseek.com/chat/completions"),
            "https://api.deepseek.com/chat/completions"
        );
    }

    #[test]
    fn truncate_and_redact_tool_output() {
        let secret = "sk-super-secret-token-123";
        let raw = format!(
            "Using key {secret} and postgres://admin:dbpass@127.0.0.1:5432/app {}",
            "x".repeat(5000)
        );
        let out = sanitize_tool_output(&raw, &[secret]);
        assert!(!out.contains(secret));
        assert!(!out.contains("dbpass"));
        assert!(out.contains("[REDACTED]"));
        assert!(out.contains("truncated to 4096 bytes"));
    }
}
