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
    AgentChatMessage, AgentRole, AgentSessionSummary, AgentTokenUsage, AuditEntry,
    ConnectionTestResult, PromptKind,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::{Mutex, RwLock};
use tracing::warn;

use crate::env::redact_url_password;
use crate::facade::CoreFacade;
use crate::secrets::redact_secrets;
use crate::storage::StateStore;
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
        | "list_local_services"
        | "get_local_service_logs"
        | "list_cloud_checkpoints"
        | "inspect_env"
        | "test_ssh_connection"
        | "query_docker_disk_usage"
        | "run_preflight"
        | "run_readonly_db_query"
        | "read_memory"
        | "search_memory" => Some(ToolLevel::L1ReadOnly),
        "start_tunnel"
        | "stop_tunnel"
        | "docker_start_container"
        | "docker_restart_container"
        | "create_cloud_checkpoint"
        | "backup_cloud_to_local"
        | "start_preset"
        | "start_local_service"
        | "stop_local_service"
        | "restart_local_service"
        | "save_memory" => Some(ToolLevel::L2Reversible),
        "docker_stop_container"
        | "prune_docker_safe"
        | "restore_cloud_checkpoint"
        | "sync_databases"
        | "switch_env_mode"
        | "stop_all_shutdown"
        | "kill_process_by_pid" => Some(ToolLevel::L3HighImpact),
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
            "list_local_services",
            "List configured local managed dev services (microservices, workers, frontend servers) and their live runtime status & PIDs (L1 read-only).",
            json!({ "type": "object", "properties": {}, "required": [] }),
        ),
        tool_def(
            "get_local_service_logs",
            "Fetch recent log lines from a local managed service by service_id or service_name (L1 read-only, capped at 120 lines).",
            json!({
                "type": "object",
                "properties": {
                    "service_id": { "type": "string", "description": "Local service ID or display name (e.g. 'API Server')" },
                    "tail": { "type": "integer", "description": "Number of tail lines (10-120, default 60)" }
                },
                "required": ["service_id"]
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
        tool_def(
            "list_cloud_checkpoints",
            "List saved server-side cloud experiment checkpoints (PG / Neo4j) for a server profile (L1 read-only).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" }
                },
                "required": []
            }),
        ),
        tool_def(
            "create_cloud_checkpoint",
            "Create a fast server-side cloud database checkpoint (PG and/or Neo4j) before an experiment (L2 reversible).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "name": { "type": "string", "description": "Short checkpoint name (e.g. 'before-exp-v2')" },
                    "note": { "type": "string", "description": "Optional note describing what this checkpoint is for" },
                    "include_postgres": { "type": "boolean", "description": "Include PostgreSQL dump (default true)" },
                    "include_neo4j": { "type": "boolean", "description": "Include Neo4j dump (default false)" }
                },
                "required": ["name"]
            }),
        ),
        tool_def(
            "restore_cloud_checkpoint",
            "Restore cloud PG/Neo4j back to a saved server-side checkpoint by checkpoint_id or name (L3 high-impact: overwrites current cloud DB; requires explicit user approval).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "checkpoint_id": { "type": "string", "description": "Checkpoint ID or name from list_cloud_checkpoints" }
                },
                "required": ["checkpoint_id"]
            }),
        ),
        tool_def(
            "backup_cloud_to_local",
            "Run a read-only backup of remote PG/Neo4j into local rolling snapshots without overwriting local containers (L2 reversible).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "include_postgres": { "type": "boolean", "description": "Backup PostgreSQL (default true)" },
                    "include_neo4j": { "type": "boolean", "description": "Backup Neo4j (default false)" }
                },
                "required": []
            }),
        ),
        tool_def(
            "sync_databases",
            "Sync PostgreSQL / Neo4j / Redis between cloud and local Docker ('pull' = cloud->local, 'push' = local->cloud; L3 high-impact: requires explicit user approval).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "direction": { "type": "string", "enum": ["pull", "push"] },
                    "include_postgres": { "type": "boolean" },
                    "include_neo4j": { "type": "boolean" },
                    "include_redis": { "type": "boolean" }
                },
                "required": ["direction"]
            }),
        ),
        tool_def(
            "start_preset",
            "Launch a named startup scene preset (waking remote container groups, opening tunnels, and starting local service groups) (L2 reversible).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "preset_id": { "type": "string", "description": "Preset ID or display name" }
                },
                "required": ["preset_id"]
            }),
        ),
        tool_def(
            "start_local_service",
            "Start a managed local dev service by ID or name (L2 reversible).",
            json!({
                "type": "object",
                "properties": {
                    "service_id": { "type": "string", "description": "Local service ID or display name" }
                },
                "required": ["service_id"]
            }),
        ),
        tool_def(
            "stop_local_service",
            "Stop a running local dev service by ID or name (L2 reversible).",
            json!({
                "type": "object",
                "properties": {
                    "service_id": { "type": "string", "description": "Local service ID or display name" }
                },
                "required": ["service_id"]
            }),
        ),
        tool_def(
            "restart_local_service",
            "Restart a local dev service by ID or name (L2 reversible).",
            json!({
                "type": "object",
                "properties": {
                    "service_id": { "type": "string", "description": "Local service ID or display name" }
                },
                "required": ["service_id"]
            }),
        ),
        tool_def(
            "inspect_env",
            "Inspect the local project's .env file alignment against current SSH tunnel ports (L1 read-only).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" }
                },
                "required": []
            }),
        ),
        tool_def(
            "switch_env_mode",
            "Switch the local project's .env file between 'cloud' and 'local' override modes (L3 high-impact: rewrites .env; requires explicit user approval).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "to_cloud": { "type": "boolean", "description": "true = cloud mode, false = local Docker mode" }
                },
                "required": ["to_cloud"]
            }),
        ),
        tool_def(
            "test_ssh_connection",
            "Test SSH connectivity and measure RTT latency to the cloud server (L1 read-only).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" }
                },
                "required": []
            }),
        ),
        tool_def(
            "stop_all_shutdown",
            "Disconnect all tunnels and optionally stop local dev services and pause running remote cloud containers (L3 high-impact: requires explicit user approval).",
            json!({
                "type": "object",
                "properties": {
                    "profile_id": { "type": "string" },
                    "pause_containers": { "type": "boolean", "description": "Also stop running remote containers (default true)" },
                    "stop_local_services": { "type": "boolean", "description": "Also stop local managed services (default true)" }
                },
                "required": []
            }),
        ),
        tool_def(
            "kill_process_by_pid",
            "Force-terminate a local process by PID to resolve a port conflict (L3 high-impact: requires explicit user approval).",
            json!({
                "type": "object",
                "properties": {
                    "pid": { "type": "integer", "description": "Local OS process ID to terminate" }
                },
                "required": ["pid"]
            }),
        ),
        tool_def(
            "read_memory",
            "Read a local Markdown long-term memory file ('global', 'server:<profile_id>', or 'project:<project_id>') (L1 read-only).",
            json!({
                "type": "object",
                "properties": {
                    "scope": { "type": "string", "description": "'global', 'server:<profile_id>', or 'project:<project_id>'" }
                },
                "required": ["scope"]
            }),
        ),
        tool_def(
            "search_memory",
            "Search across all local Markdown memory files (global, server, and project memories) for a keyword (L1 read-only).",
            json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Keyword to search in local memory" }
                },
                "required": ["query"]
            }),
        ),
        tool_def(
            "save_memory",
            "Save or update a durable fact, user preference, server note, or project query/architecture experience into local Markdown memory (L2 reversible; never store secrets).",
            json!({
                "type": "object",
                "properties": {
                    "scope": { "type": "string", "description": "'global' for user preferences, 'server:<profile_id>' for server facts, or 'project:<project_id>' for project architecture, schemas & query playbooks" },
                    "section": { "type": "string", "enum": ["preferences", "facts", "incidents", "overview", "schema", "queries"] },
                    "content": { "type": "string", "description": "One concise sentence summarizing the durable fact or query playbook" },
                    "replace_old": { "type": "string", "description": "Optional substring of an outdated entry to replace in place" }
                },
                "required": ["scope", "section", "content"]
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
    store: Arc<StateStore>,
    active_session_id: RwLock<Option<String>>,
    messages: RwLock<Vec<AgentChatMessage>>,
    session_usage: RwLock<AgentTokenUsage>,
    busy: AtomicBool,
    active_abort: Mutex<Option<tokio::task::AbortHandle>>,
    msg_counter: AtomicU64,
    http: reqwest::Client,
}

impl OpsAgentService {
    pub fn new(store: Arc<StateStore>) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());

        // Restore the most recent persisted session on daemon startup.
        let (initial_sid, initial_msgs) = match store.list_agent_sessions() {
            Ok(list) if !list.is_empty() => {
                let sid = list[0].id.clone();
                let msgs = store.load_agent_messages(&sid).unwrap_or_default();
                (Some(sid), msgs)
            }
            _ => (None, Vec::new()),
        };

        Self {
            store,
            active_session_id: RwLock::new(initial_sid),
            messages: RwLock::new(initial_msgs),
            session_usage: RwLock::new(AgentTokenUsage::default()),
            busy: AtomicBool::new(false),
            active_abort: Mutex::new(None),
            msg_counter: AtomicU64::new(1),
            http,
        }
    }

    pub async fn session_usage(&self) -> AgentTokenUsage {
        self.session_usage.read().await.clone()
    }

    pub async fn cancel(&self, facade: &CoreFacade) {
        let handle = self.active_abort.lock().await.take();
        if let Some(h) = handle {
            h.abort();
        }
        if self.busy.swap(false, Ordering::SeqCst) {
            self.push_message(facade, AgentRole::Assistant, "已手动停止本次执行。", None)
                .await;
            facade.emit_event(IpcEvent::AgentBusyChanged { busy: false });
        }
    }

    pub async fn history(&self) -> Vec<AgentChatMessage> {
        self.messages.read().await.clone()
    }

    pub async fn active_session_id(&self) -> Option<String> {
        self.active_session_id.read().await.clone()
    }

    pub fn list_sessions(&self) -> Vec<AgentSessionSummary> {
        self.store.list_agent_sessions().unwrap_or_default()
    }

    pub async fn new_session(&self, profile_id: Option<&str>) -> String {
        let sid = format!("sess-{}", Utc::now().timestamp_millis());
        let _ = self.store.create_agent_session(&sid, "新对话", profile_id);
        *self.active_session_id.write().await = Some(sid.clone());
        self.messages.write().await.clear();
        *self.session_usage.write().await = AgentTokenUsage::default();
        sid
    }

    pub async fn select_session(&self, session_id: &str) -> Result<()> {
        let msgs = self.store.load_agent_messages(session_id)?;
        *self.active_session_id.write().await = Some(session_id.to_string());
        *self.messages.write().await = msgs;
        *self.session_usage.write().await = AgentTokenUsage::default();
        Ok(())
    }

    pub async fn delete_session(&self, session_id: &str) -> Result<()> {
        self.store.delete_agent_session(session_id)?;
        let current = self.active_session_id.read().await.clone();
        if current.as_deref() == Some(session_id) {
            let next_list = self.list_sessions();
            if let Some(first) = next_list.first() {
                let msgs = self.store.load_agent_messages(&first.id).unwrap_or_default();
                *self.active_session_id.write().await = Some(first.id.clone());
                *self.messages.write().await = msgs;
            } else {
                *self.active_session_id.write().await = None;
                self.messages.write().await.clear();
            }
        }
        Ok(())
    }

    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::Relaxed)
    }

    pub async fn clear_history(&self) {
        if let Some(sid) = self.active_session_id.read().await.clone() {
            let _ = self.store.clear_agent_session_messages(&sid);
        }
        self.messages.write().await.clear();
        *self.session_usage.write().await = AgentTokenUsage::default();
    }

    /// On-demand LLM reflection & pruning: deduplicates, removes contradictions/outdated entries,
    /// and compacts a local Markdown memory file back within budget.
    pub async fn consolidate_memory(
        &self,
        facade: &CoreFacade,
        scope: &str,
    ) -> Result<(std::path::PathBuf, String)> {
        let (_, current_md) = facade.memory().read_scope(scope)?;
        let snap = facade.snapshot().await;
        let agent_cfg = snap.config.agent;
        let base_url = agent_cfg.base_url.trim().trim_end_matches('/').to_string();
        if base_url.is_empty() {
            bail!("尚未配置 Agent Base URL");
        }
        let is_local_llm = base_url.contains("127.0.0.1") || base_url.contains("localhost");
        let api_key = agent_cfg
            .api_key_secret_ref
            .as_deref()
            .and_then(|sref| facade.secrets().get(sref).ok())
            .unwrap_or_default();
        if api_key.is_empty() && !is_local_llm {
            bail!("尚未配置 LLM API Key");
        }

        let endpoint = resolve_chat_completions_url(&base_url);
        let headings_rule = if scope.trim().starts_with("project:") {
            "1. 严格保留 4 个二级标题：`## 项目概览与服务架构`、`## 数据模型与字段约定`、`## 高频查询与核对套路`、`## 排障经验与已知现象`。"
        } else {
            "1. 严格保留 3 个二级标题：`## 用户偏好`、`## 环境与容器事实`、`## 排障经验`。"
        };
        let prompt = format!(
            "你是运维记忆整理助手。请整理下面的本地 Markdown 记忆文件：\n\
            {headings_rule}\n\
            2. 合并重复条目，剔除已过时或互相矛盾的旧记录（保留最新日期的事实）。\n\
            3. 每条用 `- [YYYY-MM-DD] 精简一句话` 格式，总长度控制在 6000 字符以内。\n\
            4. 严禁输出任何密码/Token/密钥，只输出整理后的纯 Markdown 内容，不要加代码块包裹。\n\n\
            当前内容：\n{current_md}"
        );

        let body = json!({
            "model": agent_cfg.model,
            "messages": [{ "role": "user", "content": prompt }],
            "temperature": 0.1,
        });

        let mut req = self.http.post(&endpoint).json(&body);
        if !api_key.is_empty() {
            req = req.bearer_auth(&api_key);
        }
        let resp = req.send().await.context("请求 LLM 整理记忆失败")?;
        if !resp.status().is_success() {
            bail!("LLM 整理记忆返回 HTTP {}", resp.status());
        }
        let parsed: ChatCompletionResponse = resp.json().await.context("解析整理结果失败")?;
        let cleaned = parsed
            .choices
            .into_iter()
            .next()
            .and_then(|c| c.message.content)
            .unwrap_or(current_md);

        let secrets_vec = facade.collect_known_secrets().await;
        let secret_refs: Vec<&str> = secrets_vec.iter().map(String::as_str).collect();
        facade
            .memory()
            .write_scope_sanitized(scope, cleaned.trim(), &secret_refs)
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
            "{prefix}-{}-{}",
            Utc::now().timestamp_millis(),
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
        let content_str = content.into();
        let msg = AgentChatMessage {
            id: self.next_id("msg"),
            role,
            content: content_str,
            tool_name,
            timestamp: Utc::now(),
        };
        let mut is_first_user = false;
        {
            let mut list = self.messages.write().await;
            if role == AgentRole::User && !list.iter().any(|m| m.role == AgentRole::User) {
                is_first_user = true;
            }
            if list.len() >= MAX_CHAT_HISTORY {
                list.remove(0);
            }
            list.push(msg.clone());
        }
        if let Some(sid) = self.active_session_id.read().await.clone() {
            let _ = self.store.append_agent_message(&sid, &msg);
            if is_first_user {
                let title: String = msg.content.chars().take(18).collect();
                let _ = self.store.update_agent_session_title(&sid, &title);
            }
        }
        facade.emit_event(IpcEvent::AgentMessageAdded(msg));
    }

    pub async fn send_message(
        self: &Arc<Self>,
        facade: Arc<CoreFacade>,
        profile_id: Option<String>,
        user_message: String,
        images: Vec<String>,
    ) -> Result<()> {
        let trimmed = user_message.trim();
        let clean_images: Vec<String> = images
            .into_iter()
            .filter(|u| u.starts_with("data:image/"))
            .take(4)
            .collect();
        if trimmed.is_empty() && clean_images.is_empty() {
            bail!("消息不能为空");
        }
        if self
            .busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            bail!("运维 Agent 正在处理上一条指令，请稍候");
        }

        let effective_text = if trimmed.is_empty() {
            "请帮我分析这张截图中的问题并给出排查建议"
        } else {
            trimmed
        };
        let display_text = if clean_images.is_empty() {
            effective_text.to_string()
        } else {
            format!("{effective_text}\n\n[已附带 {} 张截图]", clean_images.len())
        };

        // Ensure an active persisted session exists before pushing the user message.
        if self.active_session_id.read().await.is_none() {
            let title: String = effective_text.chars().take(18).collect();
            let sid = format!("sess-{}", Utc::now().timestamp_millis());
            let _ = self
                .store
                .create_agent_session(&sid, &title, profile_id.as_deref());
            *self.active_session_id.write().await = Some(sid);
        }

        facade.emit_event(IpcEvent::AgentBusyChanged { busy: true });
        self.push_message(&facade, AgentRole::User, display_text, None)
            .await;

        let svc = self.clone();
        let has_images = !clean_images.is_empty();
        let facade_for_task = facade.clone();
        let join_handle = tokio::spawn(async move {
            if let Err(err) = svc
                .run_conversation_turn(&facade_for_task, profile_id, clean_images)
                .await
            {
                let mut err_msg = format!("执行中断：{err:#}");
                if has_images && (err_msg.contains("400") || err_msg.contains("422") || err_msg.contains("image")) {
                    err_msg.push_str("\n\n提示：当前配置的模型可能不支持图片输入，可在右上角「API 配置」换用多模态模型（如 gpt-4o-mini / gemini / qwen-vl），或直接点击日志中的「问 Agent」发送文本。");
                }
                svc.push_message(&facade_for_task, AgentRole::Assistant, err_msg, None)
                    .await;
            }
            *svc.active_abort.lock().await = None;
            svc.busy.store(false, Ordering::SeqCst);
            facade_for_task.emit_event(IpcEvent::AgentBusyChanged { busy: false });
        });
        *self.active_abort.lock().await = Some(join_handle.abort_handle());

        Ok(())
    }

    async fn run_conversation_turn(
        &self,
        facade: &Arc<CoreFacade>,
        active_profile_id: Option<String>,
        attached_images: Vec<String>,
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

        let memory_block = facade
            .memory()
            .build_prompt_context(default_pid.as_deref(), agent_cfg.active_project.as_deref());

        // Prefix-cache optimization:
        // Layer 1 (Message 0): 100% static immutable system prompt (byte-identical across all
        // sessions, profiles, and tool steps so tools + Message 0 always hit LLM KV prefix cache).
        const STATIC_SYSTEM_PROMPT: &str = "\
You are the built-in DevTunnelManager Ops Agent for a \"Cloud Middleware + Local Development\" desktop workbench.

Core Rules:
1. Lead directly with the answer/conclusion in 2-4 concise, natural lines. NEVER prefix replies with labels like '摘要：' or '总结：'. Do NOT dump raw logs or long essays unless explicitly requested.
2. For casual greetings (e.g. '你好', 'hi'), reply briefly in 1-2 friendly sentences WITHOUT calling any tools.
3. Call only the minimal necessary allowlisted tools. Never fabricate metrics, logs, or claim you ran raw shell commands.
4. When the user mentions `@name`, match it to the corresponding remote Docker container, local managed service, or SSH tunnel and inspect/operate on it directly.
5. Safety tiers are enforced by the host: L1 tools are read-only, L2 tools are reversible (e.g. creating checkpoints, starting presets/services, read-only backups), and L3 tools (stopping containers, restoring checkpoints, Pull/Push sync, switching .env, full shutdown, killing PIDs) trigger an interactive user approval modal.
6. Before risky database experiments or migrations, proactively offer or run `create_cloud_checkpoint` when asked, and restore via `restore_cloud_checkpoint` on request.
7. When the user asks to remember a preference/rule, or when you discover a reusable server fact/fix, call `save_memory` (never store passwords, tokens, or API keys).
8. Presentation: Format multi-row database results, table inventories, row counts, and container/service summaries as clean Markdown tables instead of dense prose. For Neo4j entity-relationship graphs, schema relations, or service topologies, render a compact ```mermaid flowchart LR``` diagram (quote node labels containing special characters). Wrap runnable SQL, Cypher, or Redis commands in fenced `sql` / `cypher` / `redis` code blocks so the user can open them directly in the DB Console.";

        let mut oai_messages: Vec<Value> = vec![json!({
            "role": "system",
            "content": STATIC_SYSTEM_PROMPT,
        })];

        // Layer 2 (Message 1): Semi-static runtime context (active profile + local Markdown memory,
        // zero timestamps or volatile metrics so multi-step tool loops & multi-turn chats hit cache).
        let runtime_context = format!(
            "Active server profile_id: {}\nActive project memory: {}{}",
            default_pid.as_deref().unwrap_or("(none)"),
            agent_cfg.active_project.as_deref().unwrap_or("(none)"),
            memory_block
        );
        oai_messages.push(json!({
            "role": "system",
            "content": runtime_context,
        }));

        // Layer 3 (Append-only conversation history; keep up to 24 clean messages to avoid
        // shifting the prefix window on every turn and invalidating the KV cache).
        let history = self.messages.read().await.clone();
        for m in history.iter().rev().take(24).collect::<Vec<_>>().into_iter().rev() {
            match m.role {
                AgentRole::User => oai_messages.push(json!({
                    "role": "user",
                    "content": m.content,
                })),
                AgentRole::Assistant if !m.content.starts_with("执行中断：") => {
                    oai_messages.push(json!({
                        "role": "assistant",
                        "content": m.content,
                    }));
                }
                _ => {}
            }
        }

        // Attach multimodal vision parts to the latest user message when screenshots are provided.
        if !attached_images.is_empty() {
            if let Some(last_user) = oai_messages
                .iter_mut()
                .rev()
                .find(|m| m.get("role").and_then(|r| r.as_str()) == Some("user"))
            {
                let text = last_user
                    .get("content")
                    .and_then(|c| c.as_str())
                    .unwrap_or("")
                    .to_string();
                let mut parts: Vec<Value> = vec![json!({ "type": "text", "text": text })];
                for img_url in &attached_images {
                    parts.push(json!({
                        "type": "image_url",
                        "image_url": { "url": img_url }
                    }));
                }
                last_user["content"] = Value::Array(parts);
            }
        }

        let tools = build_tool_schemas();
        let max_steps = agent_cfg.max_tool_steps.clamp(1, 50);
        let endpoint = resolve_chat_completions_url(&base_url);

        for _step in 0..max_steps {
            let body = json!({
                "model": agent_cfg.model,
                "messages": oai_messages,
                "tools": tools,
                "tool_choice": "auto",
                "temperature": 0.2,
            });

            // Automatic retry (up to 3 attempts) on transient network errors, HTTP 429, or HTTP 5xx.
            let mut raw_text = String::new();
            let mut last_err: Option<String> = None;
            for attempt in 1..=3u8 {
                let mut req = self.http.post(&endpoint).json(&body);
                if !api_key.is_empty() {
                    req = req.bearer_auth(&api_key);
                }
                match req.send().await {
                    Ok(resp) => {
                        let status = resp.status();
                        let text = resp.text().await.unwrap_or_default();
                        if status.is_success() {
                            raw_text = text;
                            last_err = None;
                            break;
                        }
                        let retryable = status.is_server_error() || status.as_u16() == 429;
                        let preview: String = text.chars().take(240).collect();
                        last_err = Some(format!("LLM 接口返回 HTTP {status}: {preview}"));
                        if !retryable || attempt == 3 {
                            break;
                        }
                        warn!(attempt, %status, "Transient LLM HTTP error; retrying");
                    }
                    Err(err) => {
                        last_err = Some(format!("请求 LLM 接口失败 ({endpoint}): {err}"));
                        if attempt == 3 {
                            break;
                        }
                        warn!(attempt, error = %err, "Transient LLM network error; retrying");
                    }
                }
                tokio::time::sleep(Duration::from_millis(if attempt == 1 { 600 } else { 1500 })).await;
            }

            if let Some(err_msg) = last_err {
                bail!("{err_msg}");
            }

            let parsed: ChatCompletionResponse = serde_json::from_str(&raw_text)
                .context("无法解析 LLM 返回的 OpenAI 兼容 JSON")?;
            if let Some(usage) = parsed.usage {
                let cached = usage
                    .prompt_cache_hit_tokens
                    .or_else(|| {
                        usage
                            .prompt_tokens_details
                            .and_then(|d| d.cached_tokens)
                    })
                    .unwrap_or(0);
                let total = if usage.total_tokens > 0 {
                    usage.total_tokens
                } else {
                    usage.prompt_tokens + usage.completion_tokens
                };
                let updated = {
                    let mut acc = self.session_usage.write().await;
                    acc.prompt_tokens = acc.prompt_tokens.saturating_add(usage.prompt_tokens);
                    acc.cached_tokens = acc.cached_tokens.saturating_add(cached);
                    acc.completion_tokens = acc.completion_tokens.saturating_add(usage.completion_tokens);
                    acc.total_tokens = acc.total_tokens.saturating_add(total);
                    acc.requests = acc.requests.saturating_add(1);
                    acc.clone()
                };
                facade.emit_event(IpcEvent::AgentUsageUpdated(updated));
            }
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

                let ui_preview: String = sanitized.chars().take(4096).collect();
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
                .or_else(|| args.get("checkpoint_id").and_then(|v| v.as_str()))
                .or_else(|| args.get("direction").and_then(|v| v.as_str()))
                .map(|s| s.to_string())
                .or_else(|| args.get("pid").and_then(|v| v.as_u64()).map(|p| format!("PID {p}")))
                .or_else(|| args.get("to_cloud").and_then(|v| v.as_bool()).map(|b| if b { ".env -> 云端" } else { ".env -> 本地" }.to_string()))
                .or_else(|| args.get("profile_id").and_then(|v| v.as_str()).map(|s| s.to_string()))
                .or_else(|| default_profile_id.map(|s| s.to_string()))
                .unwrap_or_else(|| "unknown".to_string());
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
            "list_local_services" => {
                let snap = facade.snapshot().await;
                let items: Vec<Value> = snap
                    .config
                    .local_services
                    .iter()
                    .map(|s| {
                        let rt = snap.local_services_runtime.iter().find(|r| r.id == s.id);
                        json!({
                            "id": s.id,
                            "name": s.name,
                            "group": s.group,
                            "port": s.port,
                            "state": rt.map(|r| &r.state),
                            "pid": rt.and_then(|r| r.pid),
                            "port_ready": rt.and_then(|r| r.port_ready),
                            "log_count": rt.map(|r| r.log_count).unwrap_or(0),
                        })
                    })
                    .collect();
                (
                    true,
                    serde_json::to_string_pretty(&items).unwrap_or_default(),
                )
            }
            "get_local_service_logs" => {
                let query = args
                    .get("service_id")
                    .or_else(|| args.get("service_name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .trim();
                let tail = args
                    .get("tail")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(60)
                    .clamp(10, 120) as usize;
                let snap = facade.snapshot().await;
                let q_lower = query.to_lowercase();
                let matched = snap
                    .config
                    .local_services
                    .iter()
                    .find(|s| s.id == query || s.name.eq_ignore_ascii_case(query))
                    .or_else(|| {
                        snap.config
                            .local_services
                            .iter()
                            .find(|s| s.name.to_lowercase().contains(&q_lower))
                    });
                match matched {
                    Some(svc) => match facade
                        .handle_request_boxed(IpcRequest::GetLocalServiceLogs {
                            service_id: svc.id.clone(),
                            tail,
                        })
                        .await
                    {
                        IpcResponse::LocalServiceLogs { lines, .. } => {
                            if lines.is_empty() {
                                (true, format!("本地服务 '{}' 暂无日志输出。", svc.name))
                            } else {
                                (true, lines.join("\n"))
                            }
                        }
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    },
                    None => (
                        false,
                        format!("未找到名为 '{query}' 的本地服务，可先调用 list_local_services 查看列表。"),
                    ),
                }
            }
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
                Ok(pid) => match facade
                    .handle_request_boxed(IpcRequest::PruneDockerSafe { profile_id: pid })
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
            "list_cloud_checkpoints" => match resolve_pid() {
                Ok(pid) => match facade
                    .handle_request_boxed(IpcRequest::ListCloudCheckpoints { profile_id: pid })
                    .await
                {
                    IpcResponse::CloudCheckpoints { items, .. } => (
                        true,
                        serde_json::to_string_pretty(&items).unwrap_or_default(),
                    ),
                    IpcResponse::Error { message } => (false, message),
                    _ => (false, "Unexpected response".to_string()),
                },
                Err(e) => (false, e),
            },
            "create_cloud_checkpoint" => match resolve_pid() {
                Ok(pid) => {
                    let name = args
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("agent-checkpoint")
                        .to_string();
                    let note = args
                        .get("note")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                    let include_postgres = args
                        .get("include_postgres")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    let include_neo4j = args
                        .get("include_neo4j")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    match facade
                        .handle_request_boxed(IpcRequest::CreateCloudCheckpoint {
                            profile_id: pid,
                            name: name.clone(),
                            note,
                            include_postgres,
                            include_neo4j,
                        })
                        .await
                    {
                        IpcResponse::CloudCheckpointCreated { item: info } => (
                            true,
                            serde_json::to_string_pretty(&info).unwrap_or_default(),
                        ),
                        IpcResponse::Ok => (true, format!("Cloud checkpoint '{name}' created")),
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    }
                }
                Err(e) => (false, e),
            },
            "restore_cloud_checkpoint" => match resolve_pid() {
                Ok(pid) => {
                    let query = args
                        .get("checkpoint_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .trim();
                    let resolved_id = match facade
                        .handle_request_boxed(IpcRequest::ListCloudCheckpoints {
                            profile_id: pid.clone(),
                        })
                        .await
                    {
                        IpcResponse::CloudCheckpoints { items, .. } => items
                            .into_iter()
                            .find(|c| {
                                c.id == query
                                    || c.name.eq_ignore_ascii_case(query)
                                    || c.id.contains(query)
                            })
                            .map(|c| c.id)
                            .unwrap_or_else(|| query.to_string()),
                        _ => query.to_string(),
                    };
                    match facade
                        .handle_request_boxed(IpcRequest::RestoreCloudCheckpoint {
                            profile_id: pid,
                            checkpoint_id: resolved_id.clone(),
                        })
                        .await
                    {
                        IpcResponse::Ok => (
                            true,
                            format!("Successfully restored cloud checkpoint '{resolved_id}'"),
                        ),
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    }
                }
                Err(e) => (false, e),
            },
            "backup_cloud_to_local" => match resolve_pid() {
                Ok(pid) => {
                    let include_postgres = args
                        .get("include_postgres")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    let include_neo4j = args
                        .get("include_neo4j")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    match facade
                        .handle_request_boxed(IpcRequest::StartSync {
                            profile_id: pid,
                            direction: dtm_common::models::SyncDirection::BackupOnly,
                            include_postgres,
                            include_neo4j,
                            include_redis: false,
                        })
                        .await
                    {
                        IpcResponse::Ok => (
                            true,
                            "Started read-only cloud-to-local backup task (check Sync tab for progress)"
                                .to_string(),
                        ),
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    }
                }
                Err(e) => (false, e),
            },
            "sync_databases" => match resolve_pid() {
                Ok(pid) => {
                    let dir = match args
                        .get("direction")
                        .and_then(|v| v.as_str())
                        .unwrap_or("pull")
                        .to_lowercase()
                        .as_str()
                    {
                        "push" => dtm_common::models::SyncDirection::Push,
                        _ => dtm_common::models::SyncDirection::Pull,
                    };
                    let include_postgres = args
                        .get("include_postgres")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    let include_neo4j = args
                        .get("include_neo4j")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    let include_redis = args
                        .get("include_redis")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false);
                    match facade
                        .handle_request_boxed(IpcRequest::StartSync {
                            profile_id: pid,
                            direction: dir,
                            include_postgres,
                            include_neo4j,
                            include_redis,
                        })
                        .await
                    {
                        IpcResponse::Ok => (
                            true,
                            format!("Started database sync ({dir:?}) task"),
                        ),
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    }
                }
                Err(e) => (false, e),
            },
            "start_preset" => match resolve_pid() {
                Ok(pid) => {
                    let query = args
                        .get("preset_id")
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .trim();
                    let snap = facade.snapshot().await;
                    let q_lower = query.to_lowercase();
                    let resolved = snap
                        .config
                        .profiles
                        .iter()
                        .find(|p| p.id == pid)
                        .and_then(|p| {
                            p.presets
                                .iter()
                                .find(|pr| {
                                    pr.id == query
                                        || pr.name.eq_ignore_ascii_case(query)
                                        || pr.name.to_lowercase().contains(&q_lower)
                                })
                                .map(|pr| pr.id.clone())
                        })
                        .unwrap_or_else(|| query.to_string());
                    match facade
                        .handle_request_boxed(IpcRequest::StartPreset {
                            profile_id: pid,
                            preset_id: resolved.clone(),
                        })
                        .await
                    {
                        IpcResponse::Ok => (true, format!("Scene preset '{resolved}' started")),
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    }
                }
                Err(e) => (false, e),
            },
            "start_local_service" | "stop_local_service" | "restart_local_service" => {
                let query = args
                    .get("service_id")
                    .or_else(|| args.get("service_name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .trim();
                let snap = facade.snapshot().await;
                let q_lower = query.to_lowercase();
                let matched = snap
                    .config
                    .local_services
                    .iter()
                    .find(|s| s.id == query || s.name.eq_ignore_ascii_case(query))
                    .or_else(|| {
                        snap.config
                            .local_services
                            .iter()
                            .find(|s| s.name.to_lowercase().contains(&q_lower))
                    });
                match matched {
                    Some(svc) => {
                        let req = match tool_name {
                            "start_local_service" => IpcRequest::StartLocalService {
                                service_id: svc.id.clone(),
                            },
                            "stop_local_service" => IpcRequest::StopLocalService {
                                service_id: svc.id.clone(),
                            },
                            _ => IpcRequest::RestartLocalService {
                                service_id: svc.id.clone(),
                            },
                        };
                        match facade.handle_request_boxed(req).await {
                            IpcResponse::Ok => {
                                (true, format!("{tool_name} succeeded for '{}'", svc.name))
                            }
                            IpcResponse::Error { message } => (false, message),
                            _ => (false, "Unexpected response".to_string()),
                        }
                    }
                    None => (
                        false,
                        format!("未找到名为 '{query}' 的本地服务，请先调用 list_local_services 查看列表。"),
                    ),
                }
            }
            "inspect_env" => match resolve_pid() {
                Ok(pid) => match facade
                    .handle_request_boxed(IpcRequest::InspectEnvFile {
                        profile_id: pid,
                        env_path: None,
                    })
                    .await
                {
                    IpcResponse::EnvInspection(rep) => (
                        true,
                        serde_json::to_string_pretty(&rep).unwrap_or_default(),
                    ),
                    IpcResponse::Error { message } => (false, message),
                    _ => (false, "Unexpected response".to_string()),
                },
                Err(e) => (false, e),
            },
            "switch_env_mode" => match resolve_pid() {
                Ok(pid) => {
                    let to_cloud = args
                        .get("to_cloud")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    match facade
                        .handle_request_boxed(IpcRequest::SwitchEnvMode {
                            profile_id: pid,
                            to_cloud,
                        })
                        .await
                    {
                        IpcResponse::Ok => (
                            true,
                            format!(
                                "Switched .env to {} mode",
                                if to_cloud { "cloud" } else { "local Docker" }
                            ),
                        ),
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    }
                }
                Err(e) => (false, e),
            },
            "test_ssh_connection" => match resolve_pid() {
                Ok(pid) => match facade
                    .handle_request_boxed(IpcRequest::TestConnection { profile_id: pid })
                    .await
                {
                    IpcResponse::ConnectionTest(res) => (
                        res.ok,
                        serde_json::to_string_pretty(&res).unwrap_or_default(),
                    ),
                    IpcResponse::Error { message } => (false, message),
                    _ => (false, "Unexpected response".to_string()),
                },
                Err(e) => (false, e),
            },
            "stop_all_shutdown" => match resolve_pid() {
                Ok(pid) => {
                    let pause_containers = args
                        .get("pause_containers")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    let stop_local_services = args
                        .get("stop_local_services")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    match facade
                        .handle_request_boxed(IpcRequest::StopAllWithContainers {
                            profile_id: pid,
                            pause_containers,
                            stop_local_services,
                        })
                        .await
                    {
                        IpcResponse::Ok => (
                            true,
                            format!(
                                "Shutdown complete (pause_containers={pause_containers}, stop_local_services={stop_local_services})"
                            ),
                        ),
                        IpcResponse::Error { message } => (false, message),
                        _ => (false, "Unexpected response".to_string()),
                    }
                }
                Err(e) => (false, e),
            },
            "kill_process_by_pid" => {
                let pid = args.get("pid").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                match facade
                    .handle_request_boxed(IpcRequest::KillProcess { pid })
                    .await
                {
                    IpcResponse::Ok => (true, format!("Terminated process PID {pid}")),
                    IpcResponse::Error { message } => (false, message),
                    _ => (false, "Unexpected response".to_string()),
                }
            }
            "read_memory" => {
                let scope = args
                    .get("scope")
                    .and_then(|v| v.as_str())
                    .unwrap_or("global");
                match facade.memory().read_scope(scope) {
                    Ok((_, text)) => (true, text),
                    Err(err) => (false, format!("{err:#}")),
                }
            }
            "search_memory" => {
                let q = args
                    .get("query")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                (true, facade.memory().search(q))
            }
            "save_memory" => {
                let scope = args
                    .get("scope")
                    .and_then(|v| v.as_str())
                    .unwrap_or("global");
                let section = args
                    .get("section")
                    .and_then(|v| v.as_str())
                    .unwrap_or("facts");
                let content = args
                    .get("content")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default();
                let replace_old = args.get("replace_old").and_then(|v| v.as_str());
                let secrets_vec = facade.collect_known_secrets().await;
                let secret_refs: Vec<&str> = secrets_vec.iter().map(String::as_str).collect();
                match facade
                    .memory()
                    .upsert_entry(scope, section, content, replace_old, &secret_refs)
                {
                    Ok(msg) => (true, msg),
                    Err(err) => (false, format!("{err:#}")),
                }
            }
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

impl OpsAgentService {
    // Removed Default impl since OpsAgentService requires StateStore
}

#[derive(Debug, Deserialize)]
struct ChatCompletionResponse {
    choices: Vec<ChatChoice>,
    #[serde(default)]
    usage: Option<ChatUsage>,
}

#[derive(Debug, Deserialize)]
struct ChatUsage {
    #[serde(default)]
    prompt_tokens: u64,
    #[serde(default)]
    completion_tokens: u64,
    #[serde(default)]
    total_tokens: u64,
    #[serde(default)]
    prompt_cache_hit_tokens: Option<u64>,
    #[serde(default)]
    prompt_tokens_details: Option<ChatPromptTokensDetails>,
}

#[derive(Debug, Deserialize)]
struct ChatPromptTokensDetails {
    #[serde(default)]
    cached_tokens: Option<u64>,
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
