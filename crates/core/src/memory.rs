//! Local-first Markdown long-term memory store for the built-in Ops Agent.
//!
//! Layout under `<data_dir>/memory/`:
//! - `MEMORY.md`: global user preferences & cross-server conventions (capped at 24 KB in prompt)
//! - `servers/<profile_id>.md`: per-server topology facts & troubleshooting lessons (capped at 24 KB)
//! - `projects/<project_id>.md`: per-project architecture, data model, query playbooks & lessons (capped at 24 KB)
//!
//! Every write is scrubbed via `redact_secrets` + `redact_url_password` so credentials never touch disk.

use std::path::{Path, PathBuf};

use anyhow::{bail, Result};
use chrono::Utc;

use crate::env::redact_url_password;
use crate::secrets::redact_secrets;

const MAX_PROMPT_SECTION_BYTES: usize = 24576;

pub const DEFAULT_MEMORY_TEMPLATE: &str = "\
## 用户偏好

## 环境与容器事实

## 排障经验
";

pub const DEFAULT_PROJECT_MEMORY_TEMPLATE: &str = "\
## 项目概览与服务架构

## 数据模型与字段约定

## 高频查询与核对套路

## 排障经验与已知现象
";

pub struct MemoryStore {
    memory_dir: PathBuf,
}

impl MemoryStore {
    pub fn new(memory_dir: PathBuf) -> Self {
        let _ = std::fs::create_dir_all(memory_dir.join("servers"));
        let _ = std::fs::create_dir_all(memory_dir.join("projects"));
        Self { memory_dir }
    }

    /// Resolves `"global"`, `"server:<profile_id>"`, or `"project:<project_id>"` to a safe path under `memory_dir`.
    pub fn resolve_scope_path(&self, scope: &str) -> Result<PathBuf> {
        let trimmed = scope.trim();
        if trimmed.is_empty() || trimmed == "global" {
            return Ok(self.memory_dir.join("MEMORY.md"));
        }
        if let Some(pid) = trimmed.strip_prefix("server:") {
            let clean = pid.trim();
            if clean.is_empty()
                || !clean
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
                || clean.contains("..")
            {
                bail!("非法的服务器记忆标识: '{clean}'");
            }
            return Ok(self.memory_dir.join("servers").join(format!("{clean}.md")));
        }
        if let Some(proj) = trimmed.strip_prefix("project:") {
            let clean = proj.trim();
            if clean.is_empty()
                || clean.contains("..")
                || clean.contains('/')
                || clean.contains('\\')
                || !clean
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
            {
                bail!("非法的项目记忆标识: '{clean}'（仅支持中英文、数字、-、_、.）");
            }
            return Ok(self.memory_dir.join("projects").join(format!("{clean}.md")));
        }
        bail!("不支持的记忆作用域: '{trimmed}'（仅支持 global / server:<id> / project:<id>）");
    }

    pub fn list_projects(&self) -> Vec<String> {
        let mut items = Vec::new();
        if let Ok(entries) = std::fs::read_dir(self.memory_dir.join("projects")) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()) == Some("md") {
                    if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                        items.push(stem.to_string());
                    }
                }
            }
        }
        items.sort();
        items
    }

    pub fn delete_project(&self, project_id: &str) -> Result<()> {
        let path = self.resolve_scope_path(&format!("project:{project_id}"))?;
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        Ok(())
    }

    pub fn read_scope(&self, scope: &str) -> Result<(PathBuf, String)> {
        let path = self.resolve_scope_path(scope)?;
        if !path.exists() {
            let tpl = if scope.trim().starts_with("project:") {
                DEFAULT_PROJECT_MEMORY_TEMPLATE
            } else {
                DEFAULT_MEMORY_TEMPLATE
            };
            return Ok((path, tpl.to_string()));
        }
        let content = std::fs::read_to_string(&path)?;
        Ok((path, content))
    }

    pub fn write_scope_sanitized(
        &self,
        scope: &str,
        raw_content: &str,
        known_secrets: &[&str],
    ) -> Result<(PathBuf, String)> {
        let path = self.resolve_scope_path(scope)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let sanitized = scrub_memory_text(raw_content, known_secrets);
        std::fs::write(&path, &sanitized)?;
        Ok((path, sanitized))
    }

    /// Appends a dated bullet (`- [YYYY-MM-DD] ...`) under the chosen section heading,
    /// or replaces an existing matching line when `replace_old` is provided.
    pub fn upsert_entry(
        &self,
        scope: &str,
        section: &str,
        entry_text: &str,
        replace_old: Option<&str>,
        known_secrets: &[&str],
    ) -> Result<String> {
        let clean_entry = scrub_memory_text(entry_text.trim(), known_secrets)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        if clean_entry.is_empty() {
            bail!("记忆内容不能为空");
        }

        let today = Utc::now().format("%Y-%m-%d").to_string();
        let formatted_bullet = format!("- [{today}] {clean_entry}");

        let (path, mut content) = self.read_scope(scope)?;
        let is_project = scope.trim().starts_with("project:");
        if content.trim().is_empty() {
            content = if is_project {
                DEFAULT_PROJECT_MEMORY_TEMPLATE
            } else {
                DEFAULT_MEMORY_TEMPLATE
            }
            .to_string();
        }

        // 1. Temporal overwrite path: replace an outdated line containing `replace_old`.
        if let Some(old_pat) = replace_old.map(str::trim).filter(|s| !s.is_empty()) {
            let mut replaced = false;
            let mut new_lines: Vec<String> = Vec::new();
            for line in content.lines() {
                if !replaced && line.contains(old_pat) {
                    new_lines.push(formatted_bullet.clone());
                    replaced = true;
                } else {
                    new_lines.push(line.to_string());
                }
            }
            if replaced {
                let updated = format!("{}\n", new_lines.join("\n").trim_end());
                self.write_raw(&path, &updated)?;
                return Ok(format!("已更新记忆条目: {formatted_bullet}"));
            }
        }

        // 2. Deduplicate exact same body text before appending.
        if content.contains(&clean_entry) {
            return Ok(format!("记忆中已存在相同条目，无需重复写入: {clean_entry}"));
        }

        let heading = normalize_section_heading(section, is_project);
        let mut lines: Vec<String> = content.lines().map(str::to_string).collect();
        if let Some(pos) = lines.iter().position(|l| l.trim() == heading) {
            // Insert right after the last bullet under this section
            let mut insert_at = pos + 1;
            while insert_at < lines.len() && !lines[insert_at].trim_start().starts_with("## ") {
                insert_at += 1;
            }
            while insert_at > pos + 1 && lines[insert_at - 1].trim().is_empty() {
                insert_at -= 1;
            }
            lines.insert(insert_at, formatted_bullet.clone());
        } else {
            if !lines.is_empty() && !lines.last().unwrap().trim().is_empty() {
                lines.push(String::new());
            }
            lines.push(heading.to_string());
            lines.push(formatted_bullet.clone());
        }

        let updated = format!("{}\n", lines.join("\n").trim_end());
        self.write_raw(&path, &updated)?;
        Ok(format!("已写入记忆 ({scope} / {heading}): {formatted_bullet}"))
    }

    /// Searches across `MEMORY.md` and `servers/*.md` for lines matching `query`.
    pub fn search(&self, query: &str) -> String {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return "请提供搜索关键词".to_string();
        }
        let mut hits: Vec<String> = Vec::new();

        let global_path = self.memory_dir.join("MEMORY.md");
        collect_matches("global", &global_path, &q, &mut hits);

        if let Ok(entries) = std::fs::read_dir(self.memory_dir.join("servers")) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()) == Some("md") {
                    let label = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(|s| format!("server:{s}"))
                        .unwrap_or_else(|| "server".to_string());
                    collect_matches(&label, &p, &q, &mut hits);
                }
            }
        }

        if let Ok(entries) = std::fs::read_dir(self.memory_dir.join("projects")) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().and_then(|s| s.to_str()) == Some("md") {
                    let label = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .map(|s| format!("project:{s}"))
                        .unwrap_or_else(|| "project".to_string());
                    collect_matches(&label, &p, &q, &mut hits);
                }
            }
        }

        if hits.is_empty() {
            format!("未在本地记忆中找到与 '{query}' 相关的记录")
        } else {
            hits.join("\n")
        }
    }

    /// Builds a token-budgeted `<long_term_memory>` block for System Prompt injection.
    pub fn build_prompt_context(
        &self,
        active_profile_id: Option<&str>,
        active_project: Option<&str>,
    ) -> String {
        let mut sections = Vec::new();

        if let Ok((_, global_raw)) = self.read_scope("global") {
            let trimmed = strip_empty_template(&global_raw);
            if !trimmed.is_empty() {
                sections.push(format!(
                    "[Global MEMORY.md]\n{}",
                    truncate_utf8(&trimmed, MAX_PROMPT_SECTION_BYTES)
                ));
            }
        }

        if let Some(pid) = active_profile_id {
            if let Ok((_, srv_raw)) = self.read_scope(&format!("server:{pid}")) {
                let trimmed = strip_empty_template(&srv_raw);
                if !trimmed.is_empty() {
                    sections.push(format!(
                        "[Server Memory: {pid}]\n{}",
                        truncate_utf8(&trimmed, MAX_PROMPT_SECTION_BYTES)
                    ));
                }
            }
        }

        if let Some(proj) = active_project.map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok((_, proj_raw)) = self.read_scope(&format!("project:{proj}")) {
                let trimmed = strip_empty_template(&proj_raw);
                if !trimmed.is_empty() {
                    sections.push(format!(
                        "[Project Experience: {proj}]\n{}",
                        truncate_utf8(&trimmed, MAX_PROMPT_SECTION_BYTES)
                    ));
                }
            }
        }

        if sections.is_empty() {
            String::new()
        } else {
            format!(
                "\n<long_term_memory>\n{}\n</long_term_memory>",
                sections.join("\n\n")
            )
        }
    }

    fn write_raw(&self, path: &Path, content: &str) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, content)?;
        Ok(())
    }
}

fn normalize_section_heading(section: &str, is_project: bool) -> &'static str {
    let s = section.trim().to_lowercase();
    if is_project {
        if s.contains("overview") || s.contains("arch") || s.contains("概览") || s.contains("架构") {
            "## 项目概览与服务架构"
        } else if s.contains("schema") || s.contains("model") || s.contains("数据") || s.contains("字段") || s.contains("表") {
            "## 数据模型与字段约定"
        } else if s.contains("query") || s.contains("sql") || s.contains("cypher") || s.contains("查询") || s.contains("核对") || s.contains("套路") {
            "## 高频查询与核对套路"
        } else if s.contains("incident") || s.contains("trouble") || s.contains("排障") || s.contains("经验") || s.contains("现象") {
            "## 排障经验与已知现象"
        } else {
            "## 高频查询与核对套路"
        }
    } else if s.contains("pref") || s.contains("偏好") || s.contains("习惯") {
        "## 用户偏好"
    } else if s.contains("incident") || s.contains("排障") || s.contains("经验") || s.contains("trouble") {
        "## 排障经验"
    } else {
        "## 环境与容器事实"
    }
}

fn scrub_memory_text(input: &str, known_secrets: &[&str]) -> String {
    let step1 = redact_secrets(input, known_secrets);
    step1
        .lines()
        .map(|line| {
            line.split(' ')
                .map(|tok| {
                    if tok.contains("://") && tok.contains('@') {
                        redact_url_password(tok)
                    } else {
                        tok.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn strip_empty_template(content: &str) -> String {
    let has_bullet = content
        .lines()
        .any(|l| !l.trim().is_empty() && !l.trim_start().starts_with("## "));
    if has_bullet {
        content.trim().to_string()
    } else {
        String::new()
    }
}

fn truncate_utf8(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn collect_matches(label: &str, path: &Path, query_lower: &str, out: &mut Vec<String>) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    for line in text.lines() {
        if line.to_lowercase().contains(query_lower) {
            out.push(format!("[{label}] {}", line.trim()));
            if out.len() >= 25 {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_append_and_replace_under_section() {
        let dir = std::env::temp_dir().join("dtm_test_memory_store");
        let _ = std::fs::remove_dir_all(&dir);
        let store = MemoryStore::new(dir.clone());

        store
            .upsert_entry("server:dev-1", "facts", "PG 端口为 5432", None, &[])
            .unwrap();
        let (_, text) = store.read_scope("server:dev-1").unwrap();
        assert!(text.contains("## 环境与容器事实"));
        assert!(text.contains("PG 端口为 5432"));

        store
            .upsert_entry(
                "server:dev-1",
                "facts",
                "PG 端口已改为 5433",
                Some("PG 端口为 5432"),
                &[],
            )
            .unwrap();
        let (_, updated) = store.read_scope("server:dev-1").unwrap();
        assert!(!updated.contains("PG 端口为 5432"));
        assert!(updated.contains("PG 端口已改为 5433"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn memory_redacts_secrets_before_writing() {
        let dir = std::env::temp_dir().join("dtm_test_memory_redact");
        let _ = std::fs::remove_dir_all(&dir);
        let store = MemoryStore::new(dir.clone());

        store
            .upsert_entry(
                "global",
                "preferences",
                "连接串 postgresql://admin:topsecret@127.0.0.1:5432/app 密钥 sk-live-999",
                None,
                &["sk-live-999"],
            )
            .unwrap();

        let (_, text) = store.read_scope("global").unwrap();
        assert!(!text.contains("topsecret"));
        assert!(!text.contains("sk-live-999"));
        assert!(text.contains("[REDACTED]"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn memory_rejects_path_traversal() {
        let dir = std::env::temp_dir().join("dtm_test_memory_traversal");
        let store = MemoryStore::new(dir);
        assert!(store.resolve_scope_path("server:../../etc/passwd").is_err());
        assert!(store.resolve_scope_path("server:../secret").is_err());
        assert!(store.resolve_scope_path("project:../secret").is_err());
    }

    #[test]
    fn memory_project_scope_roundtrip_and_prompt_injection() {
        let dir = std::env::temp_dir().join("dtm_test_memory_project");
        let _ = std::fs::remove_dir_all(&dir);
        let store = MemoryStore::new(dir.clone());

        store
            .upsert_entry(
                "project:demo-app",
                "queries",
                "核对图谱边重复时需把谓词 type(r) 纳入分组键",
                None,
                &[],
            )
            .unwrap();
        assert_eq!(store.list_projects(), vec!["demo-app".to_string()]);
        let ctx = store.build_prompt_context(None, Some("demo-app"));
        assert!(ctx.contains("[Project Experience: demo-app]"));
        assert!(ctx.contains("谓词 type(r)"));

        store.delete_project("demo-app").unwrap();
        assert!(store.list_projects().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
