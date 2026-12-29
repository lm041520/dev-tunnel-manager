//! Lightweight embedded SQLite state store (`state.db`, WAL mode) for persisting:
//! - Ops Agent multi-session conversation history
//! - Lightweight DB query execution history
//! - Audit logs & UI preferences

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use dtm_common::config::DbKind;
use dtm_common::models::{
    AgentChatMessage, AgentRole, AgentSessionSummary, AuditEntry, QueryHistoryEntry,
};
use rusqlite::{params, Connection};

const MAX_AGENT_SESSIONS: usize = 50;
const MAX_QUERY_HISTORY: usize = 150;

pub struct StateStore {
    conn: Mutex<Connection>,
}

impl StateStore {
    pub fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_path)
            .with_context(|| format!("Failed to open SQLite state store: {}", db_path.display()))?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        Self::init_schema(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn init_schema(conn: &Connection) -> Result<()> {
        conn.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS agent_sessions (
                id          TEXT PRIMARY KEY,
                title       TEXT NOT NULL,
                profile_id  TEXT,
                created_at  TEXT NOT NULL,
                updated_at  TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS agent_messages (
                id          TEXT PRIMARY KEY,
                session_id  TEXT NOT NULL REFERENCES agent_sessions(id) ON DELETE CASCADE,
                role        TEXT NOT NULL,
                content     TEXT NOT NULL,
                tool_name   TEXT,
                timestamp   TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_agent_messages_session ON agent_messages(session_id, timestamp);

            CREATE TABLE IF NOT EXISTS query_history (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                profile_id  TEXT NOT NULL,
                db_kind     TEXT NOT NULL,
                query       TEXT NOT NULL,
                elapsed_ms  INTEGER NOT NULL,
                row_count   INTEGER NOT NULL,
                ok          INTEGER NOT NULL,
                created_at  TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_query_history_created ON query_history(created_at DESC);

            CREATE TABLE IF NOT EXISTS audit_logs (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp   TEXT NOT NULL,
                actor       TEXT NOT NULL,
                level       TEXT NOT NULL,
                action      TEXT NOT NULL,
                target      TEXT NOT NULL,
                success     INTEGER NOT NULL,
                detail      TEXT
            );

            CREATE TABLE IF NOT EXISTS container_groups (
                profile_id  TEXT NOT NULL,
                group_name  TEXT NOT NULL,
                PRIMARY KEY (profile_id, group_name)
            );

            CREATE TABLE IF NOT EXISTS container_group_assignments (
                profile_id      TEXT NOT NULL,
                container_name  TEXT NOT NULL,
                group_name      TEXT NOT NULL,
                PRIMARY KEY (profile_id, container_name)
            );
            "#,
        )?;
        Ok(())
    }

    pub fn create_agent_session(
        &self,
        id: &str,
        title: &str,
        profile_id: Option<&str>,
    ) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO agent_sessions (id, title, profile_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, title, profile_id, now, now],
        )?;
        // Rolling retention: keep latest MAX_AGENT_SESSIONS
        conn.execute(
            "DELETE FROM agent_sessions WHERE id NOT IN (
                SELECT id FROM agent_sessions ORDER BY updated_at DESC LIMIT ?1
            )",
            params![MAX_AGENT_SESSIONS as i64],
        )?;
        Ok(())
    }

    pub fn update_agent_session_title(&self, session_id: &str, title: &str) -> Result<()> {
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE agent_sessions SET title = ?1, updated_at = ?2 WHERE id = ?3",
            params![title, now, session_id],
        )?;
        Ok(())
    }

    pub fn append_agent_message(&self, session_id: &str, msg: &AgentChatMessage) -> Result<()> {
        let role_str = match msg.role {
            AgentRole::User => "user",
            AgentRole::Assistant => "assistant",
            AgentRole::Tool => "tool",
        };
        let ts = msg.timestamp.to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO agent_messages (id, session_id, role, content, tool_name, timestamp)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![msg.id, session_id, role_str, msg.content, msg.tool_name, ts],
        )?;
        conn.execute(
            "UPDATE agent_sessions SET updated_at = ?1 WHERE id = ?2",
            params![ts, session_id],
        )?;
        Ok(())
    }

    pub fn list_agent_sessions(&self) -> Result<Vec<AgentSessionSummary>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT s.id, s.title, s.profile_id, s.updated_at, COUNT(m.id)
             FROM agent_sessions s
             LEFT JOIN agent_messages m ON m.session_id = s.id
             GROUP BY s.id
             ORDER BY s.updated_at DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![MAX_AGENT_SESSIONS as i64], |r| {
            let updated_str: String = r.get(3)?;
            let updated_at = DateTime::parse_from_rfc3339(&updated_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            let count: i64 = r.get(4)?;
            Ok(AgentSessionSummary {
                id: r.get(0)?,
                title: r.get(1)?,
                profile_id: r.get(2)?,
                updated_at,
                message_count: count.max(0) as usize,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn load_agent_messages(&self, session_id: &str) -> Result<Vec<AgentChatMessage>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, role, content, tool_name, timestamp
             FROM agent_messages
             WHERE session_id = ?1
             ORDER BY timestamp ASC, rowid ASC",
        )?;
        let rows = stmt.query_map(params![session_id], |r| {
            let role_str: String = r.get(1)?;
            let role = match role_str.as_str() {
                "user" => AgentRole::User,
                "tool" => AgentRole::Tool,
                _ => AgentRole::Assistant,
            };
            let ts_str: String = r.get(4)?;
            let timestamp = DateTime::parse_from_rfc3339(&ts_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            Ok(AgentChatMessage {
                id: r.get(0)?,
                role,
                content: r.get(2)?,
                tool_name: r.get(3)?,
                timestamp,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn clear_agent_session_messages(&self, session_id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM agent_messages WHERE session_id = ?1",
            params![session_id],
        )?;
        Ok(())
    }

    pub fn delete_agent_session(&self, session_id: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM agent_sessions WHERE id = ?1",
            params![session_id],
        )?;
        Ok(())
    }

    pub fn record_query_history(
        &self,
        profile_id: &str,
        db_kind: DbKind,
        query: &str,
        elapsed_ms: u32,
        row_count: usize,
        ok: bool,
    ) -> Result<()> {
        let kind_str = match db_kind {
            DbKind::Postgres => "postgres",
            DbKind::Redis => "redis",
            DbKind::Neo4j => "neo4j",
        };
        let now = Utc::now().to_rfc3339();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO query_history (profile_id, db_kind, query, elapsed_ms, row_count, ok, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                profile_id,
                kind_str,
                query.trim(),
                elapsed_ms as i64,
                row_count as i64,
                if ok { 1i64 } else { 0i64 },
                now
            ],
        )?;
        conn.execute(
            "DELETE FROM query_history WHERE id NOT IN (
                SELECT id FROM query_history ORDER BY id DESC LIMIT ?1
            )",
            params![MAX_QUERY_HISTORY as i64],
        )?;
        Ok(())
    }

    pub fn list_query_history(&self, limit: usize) -> Result<Vec<QueryHistoryEntry>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, profile_id, db_kind, query, elapsed_ms, row_count, ok, created_at
             FROM query_history
             ORDER BY id DESC
             LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            let kind_str: String = r.get(2)?;
            let db_kind = match kind_str.as_str() {
                "redis" => DbKind::Redis,
                "neo4j" => DbKind::Neo4j,
                _ => DbKind::Postgres,
            };
            let ts_str: String = r.get(7)?;
            let created_at = DateTime::parse_from_rfc3339(&ts_str)
                .map(|dt| dt.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            Ok(QueryHistoryEntry {
                id: r.get(0)?,
                profile_id: r.get(1)?,
                db_kind,
                query: r.get(3)?,
                elapsed_ms: r.get::<_, i64>(4)?.max(0) as u32,
                row_count: r.get::<_, i64>(5)?.max(0) as usize,
                ok: r.get::<_, i64>(6)? != 0,
                created_at,
            })
        })?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn clear_query_history(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM query_history", [])?;
        Ok(())
    }

    pub fn record_audit(&self, entry: &AuditEntry) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO audit_logs (timestamp, actor, level, action, target, success, detail)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                entry.timestamp.to_rfc3339(),
                entry.actor,
                entry.level,
                entry.action,
                entry.target,
                if entry.success { 1i64 } else { 0i64 },
                entry.detail
            ],
        )?;
        Ok(())
    }

    pub fn create_container_group(&self, profile_id: &str, group_name: &str) -> Result<()> {
        let name = group_name.trim();
        if name.is_empty() {
            anyhow::bail!("分组名称不能为空");
        }
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR IGNORE INTO container_groups (profile_id, group_name) VALUES (?1, ?2)",
            params![profile_id, name],
        )?;
        Ok(())
    }

    pub fn delete_container_group(&self, profile_id: &str, group_name: &str) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "DELETE FROM container_group_assignments WHERE profile_id = ?1 AND group_name = ?2",
            params![profile_id, group_name],
        )?;
        conn.execute(
            "DELETE FROM container_groups WHERE profile_id = ?1 AND group_name = ?2",
            params![profile_id, group_name],
        )?;
        Ok(())
    }

    pub fn assign_container_group(
        &self,
        profile_id: &str,
        container_name: &str,
        group_name: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        match group_name.map(str::trim).filter(|s| !s.is_empty()) {
            Some(g) => {
                conn.execute(
                    "INSERT OR IGNORE INTO container_groups (profile_id, group_name) VALUES (?1, ?2)",
                    params![profile_id, g],
                )?;
                conn.execute(
                    "INSERT OR REPLACE INTO container_group_assignments (profile_id, container_name, group_name)
                     VALUES (?1, ?2, ?3)",
                    params![profile_id, container_name, g],
                )?;
            }
            None => {
                conn.execute(
                    "DELETE FROM container_group_assignments WHERE profile_id = ?1 AND container_name = ?2",
                    params![profile_id, container_name],
                )?;
            }
        }
        Ok(())
    }

    pub fn list_container_groups(&self) -> Result<HashMap<String, Vec<String>>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT profile_id, group_name FROM container_groups ORDER BY group_name ASC",
        )?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for r in rows {
            let (pid, g) = r?;
            map.entry(pid).or_default().push(g);
        }
        Ok(map)
    }

    pub fn list_container_group_overrides(
        &self,
    ) -> Result<HashMap<String, HashMap<String, String>>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT profile_id, container_name, group_name FROM container_group_assignments",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        let mut map: HashMap<String, HashMap<String, String>> = HashMap::new();
        for r in rows {
            let (pid, cname, g) = r?;
            map.entry(pid).or_default().insert(cname, g);
        }
        Ok(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_agent_sessions_and_query_history_roundtrip() {
        let path = std::env::temp_dir().join("dtm_test_state_store.db");
        let _ = std::fs::remove_file(&path);
        let store = StateStore::open(&path).unwrap();

        store
            .create_agent_session("s1", "排查 PG 内存", Some("dev"))
            .unwrap();
        store
            .append_agent_message(
                "s1",
                &AgentChatMessage {
                    id: "m1".to_string(),
                    role: AgentRole::User,
                    content: "查一下内存".to_string(),
                    tool_name: None,
                    timestamp: Utc::now(),
                },
            )
            .unwrap();

        let sessions = store.list_agent_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].message_count, 1);

        let msgs = store.load_agent_messages("s1").unwrap();
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].content, "查一下内存");

        store
            .record_query_history("dev", DbKind::Postgres, "SELECT 1;", 12, 1, true)
            .unwrap();
        let qh = store.list_query_history(10).unwrap();
        assert_eq!(qh.len(), 1);
        assert_eq!(qh[0].query, "SELECT 1;");

        store.delete_agent_session("s1").unwrap();
        assert!(store.list_agent_sessions().unwrap().is_empty());

        drop(store);
        let _ = std::fs::remove_file(&path);
    }
}
