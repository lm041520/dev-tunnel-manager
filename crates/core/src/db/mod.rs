use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use dtm_common::config::{DbConnectionConfig, DbKind, ServiceKind};
use dtm_common::models::DbQueryResult;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_postgres::{NoTls, SimpleQueryMessage};

use crate::secrets::SecretStore;

pub const MAX_QUERY_ROWS: usize = 500;

pub struct DbQueryService {
    http_client: reqwest::Client,
}

impl DbQueryService {
    pub fn new() -> Self {
        let http_client = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { http_client }
    }

    pub async fn execute(
        &self,
        db_cfg: &DbConnectionConfig,
        secrets: &SecretStore,
        kind: DbKind,
        query: &str,
        allow_write: bool,
    ) -> Result<DbQueryResult> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            bail!("查询语句不能为空");
        }

        match kind {
            DbKind::Postgres => self.run_postgres(db_cfg, secrets, trimmed, allow_write).await,
            DbKind::Redis => self.run_redis(db_cfg, secrets, trimmed, allow_write).await,
            DbKind::Neo4j => self.run_neo4j(db_cfg, secrets, trimmed, allow_write).await,
        }
    }

    async fn run_postgres(
        &self,
        db_cfg: &DbConnectionConfig,
        secrets: &SecretStore,
        query: &str,
        allow_write: bool,
    ) -> Result<DbQueryResult> {
        if !allow_write {
            validate_sql_read_only(query)?;
        }

        let mut cfg = tokio_postgres::Config::new();
        cfg.host("127.0.0.1")
            .port(db_cfg.pg_local_port)
            .user(&db_cfg.pg_user)
            .dbname(&db_cfg.pg_database)
            .connect_timeout(Duration::from_secs(5));

        if let Some(sref) = &db_cfg.pg_password_secret_ref {
            if let Ok(pw) = secrets.get(sref) {
                cfg.password(pw);
            }
        }

        let start = Instant::now();
        let (client, connection) = cfg
            .connect(NoTls)
            .await
            .with_context(|| format!("连接本地 PostgreSQL 隧道 (127.0.0.1:{}) 失败", db_cfg.pg_local_port))?;

        tokio::spawn(async move {
            let _ = connection.await;
        });

        // Database-engine-level read-only session enforcement when Read-Only Safety Lock is active.
        if !allow_write {
            client
                .batch_execute("SET default_transaction_read_only = on;")
                .await
                .context("无法开启 PostgreSQL 会话只读保护")?;
        }

        let messages = client
            .simple_query(query)
            .await
            .map_err(|e| anyhow!("PostgreSQL 执行错误: {e}"))?;

        let elapsed_ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
        let mut columns: Vec<String> = Vec::new();
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut truncated = false;
        let mut affected_notice = None;

        for msg in messages {
            match msg {
                SimpleQueryMessage::RowDescription(desc) => {
                    if columns.is_empty() {
                        columns = desc.iter().map(|c| c.name().to_string()).collect();
                    }
                }
                SimpleQueryMessage::Row(row) => {
                    if columns.is_empty() {
                        columns = row
                            .columns()
                            .iter()
                            .map(|c| c.name().to_string())
                            .collect();
                    }
                    if rows.len() >= MAX_QUERY_ROWS {
                        truncated = true;
                        continue;
                    }
                    let mut cells = Vec::with_capacity(row.len());
                    for idx in 0..row.len() {
                        cells.push(row.get(idx).unwrap_or("NULL").to_string());
                    }
                    rows.push(cells);
                }
                SimpleQueryMessage::CommandComplete(count) => {
                    affected_notice = Some(format!("命令执行完成，影响 {count} 行"));
                }
                _ => {}
            }
        }

        Ok(DbQueryResult {
            columns,
            rows,
            elapsed_ms,
            truncated,
            notice: affected_notice,
        })
    }

    async fn run_redis(
        &self,
        db_cfg: &DbConnectionConfig,
        secrets: &SecretStore,
        raw_cmd: &str,
        allow_write: bool,
    ) -> Result<DbQueryResult> {
        let tokens = split_command_tokens(raw_cmd);
        let Some(cmd_name) = tokens.first() else {
            bail!("请输入有效的 Redis 命令");
        };
        let upper = cmd_name.to_ascii_uppercase();

        if !allow_write && !is_redis_read_only_cmd(&upper) {
            bail!(
                "只读安全锁已开启：禁止执行 Redis 写/高危命令 `{upper}`（如需执行请先解锁只读开关）"
            );
        }

        let url = match db_cfg
            .redis_password_secret_ref
            .as_deref()
            .and_then(|r| secrets.get(r).ok())
            .filter(|p| !p.is_empty())
        {
            Some(pw) => format!(
                "redis://:{pw}@127.0.0.1:{}/{}",
                db_cfg.redis_local_port, db_cfg.redis_db
            ),
            None => format!(
                "redis://127.0.0.1:{}/{}",
                db_cfg.redis_local_port, db_cfg.redis_db
            ),
        };

        let start = Instant::now();
        let client = redis::Client::open(url).context("无效的 Redis 连接参数")?;
        let mut conn = tokio::time::timeout(
            Duration::from_secs(5),
            client.get_multiplexed_async_connection(),
        )
        .await
        .map_err(|_| anyhow!("连接本地 Redis 隧道 (127.0.0.1:{}) 超时", db_cfg.redis_local_port))?
        .with_context(|| format!("连接本地 Redis 隧道 (127.0.0.1:{}) 失败", db_cfg.redis_local_port))?;

        let mut cmd = redis::cmd(&upper);
        for arg in &tokens[1..] {
            cmd.arg(arg);
        }

        let val: redis::Value = cmd
            .query_async(&mut conn)
            .await
            .map_err(|e| anyhow!("Redis 执行错误: {e}"))?;
        let elapsed_ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;

        let mut rows = Vec::new();
        let mut truncated = false;
        flatten_redis_value(&val, &mut rows, &mut truncated);

        Ok(DbQueryResult {
            columns: vec!["序号 / 字段".to_string(), "值".to_string()],
            rows,
            elapsed_ms,
            truncated,
            notice: None,
        })
    }

    async fn run_neo4j(
        &self,
        db_cfg: &DbConnectionConfig,
        secrets: &SecretStore,
        cypher: &str,
        allow_write: bool,
    ) -> Result<DbQueryResult> {
        if !allow_write {
            validate_cypher_read_only(cypher)?;
        }

        let endpoint = format!(
            "http://127.0.0.1:{}/db/{}/tx/commit",
            db_cfg.neo4j_http_local_port, db_cfg.neo4j_database
        );
        let password = db_cfg
            .neo4j_password_secret_ref
            .as_deref()
            .and_then(|r| secrets.get(r).ok())
            .unwrap_or_default();

        let body = json!({
            "statements": [{ "statement": cypher }]
        });

        let start = Instant::now();
        let resp = self
            .http_client
            .post(&endpoint)
            .basic_auth(&db_cfg.neo4j_user, Some(&password))
            .json(&body)
            .send()
            .await
            .with_context(|| {
                format!(
                    "连接本地 Neo4j HTTP 隧道 (127.0.0.1:{}) 失败",
                    db_cfg.neo4j_http_local_port
                )
            })?;

        let status = resp.status();
        let payload: Value = resp
            .json()
            .await
            .with_context(|| format!("Neo4j 返回非 JSON 响应 (HTTP {status})"))?;
        let elapsed_ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;

        if let Some(errs) = payload.get("errors").and_then(|e| e.as_array()) {
            if let Some(first_err) = errs.first() {
                let code = first_err.get("code").and_then(|v| v.as_str()).unwrap_or("Error");
                let msg = first_err
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Unknown Neo4j error");
                bail!("Neo4j [{code}]: {msg}");
            }
        }

        let first_res = payload
            .get("results")
            .and_then(|r| r.as_array())
            .and_then(|arr| arr.first());

        let columns: Vec<String> = first_res
            .and_then(|r| r.get("columns"))
            .and_then(|c| c.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|v| v.as_str().unwrap_or("").to_string())
                    .collect()
            })
            .unwrap_or_default();

        let mut rows = Vec::new();
        let mut truncated = false;
        if let Some(data_arr) = first_res
            .and_then(|r| r.get("data"))
            .and_then(|d| d.as_array())
        {
            for item in data_arr {
                if rows.len() >= MAX_QUERY_ROWS {
                    truncated = true;
                    break;
                }
                if let Some(row_arr) = item.get("row").and_then(|r| r.as_array()) {
                    let cells = row_arr
                        .iter()
                        .map(|cell| match cell {
                            Value::Null => "NULL".to_string(),
                            Value::String(s) => s.clone(),
                            other => other.to_string(),
                        })
                        .collect();
                    rows.push(cells);
                }
            }
        }

        Ok(DbQueryResult {
            columns,
            rows,
            elapsed_ms,
            truncated,
            notice: None,
        })
    }
}

impl Default for DbQueryService {
    fn default() -> Self {
        Self::new()
    }
}

/// Application-layer two-layer health probe verifying that the remote database/service
/// behind a local forwarded port is genuinely alive (zero credentials required).
pub async fn probe_local_service(service: ServiceKind, host: &str, port: u16) -> Option<(bool, u32)> {
    let start = Instant::now();
    let res = tokio::time::timeout(Duration::from_secs(3), async {
        let mut stream = TcpStream::connect((host, port)).await?;
        match service {
            ServiceKind::Postgres => {
                // Send harmless 8-byte PostgreSQL SSLRequest packet; live PG replies 'S' or 'N'.
                stream
                    .write_all(&[0, 0, 0, 8, 0x04, 0xd2, 0x16, 0x2f])
                    .await?;
                let mut reply = [0u8; 1];
                stream.read_exact(&mut reply).await?;
                Ok::<bool, std::io::Error>(reply[0] == b'S' || reply[0] == b'N')
            }
            ServiceKind::Redis => {
                stream.write_all(b"*1\r\n$4\r\nPING\r\n").await?;
                let mut buf = [0u8; 16];
                let n = stream.read(&mut buf).await?;
                let text = String::from_utf8_lossy(&buf[..n]);
                Ok(text.starts_with("+PONG") || text.starts_with("-NOAUTH"))
            }
            ServiceKind::Neo4jBolt => {
                // Send 20-byte Neo4j Bolt magic preamble + versions [5.0, 4.4, 4.0, 0].
                let handshake: [u8; 20] = [
                    0x60, 0x60, 0xB0, 0x17, 0, 0, 0, 5, 0, 0, 4, 4, 0, 0, 0, 4, 0, 0, 0, 0,
                ];
                stream.write_all(&handshake).await?;
                let mut ver = [0u8; 4];
                stream.read_exact(&mut ver).await?;
                Ok(ver != [0, 0, 0, 0])
            }
            ServiceKind::Neo4jHttp => {
                stream
                    .write_all(b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
                    .await?;
                let mut buf = [0u8; 16];
                let n = stream.read(&mut buf).await?;
                Ok(buf[..n].starts_with(b"HTTP/1."))
            }
            ServiceKind::Socks5 | ServiceKind::Custom => Ok(true),
        }
    })
    .await;

    let rtt_ms = start.elapsed().as_millis().min(u32::MAX as u128) as u32;
    match res {
        Ok(Ok(healthy)) => Some((healthy, rtt_ms)),
        _ => Some((false, rtt_ms)),
    }
}

pub fn validate_sql_read_only(sql: &str) -> Result<()> {
    let cleaned = strip_sql_comments(sql);
    const FORBIDDEN: &[&str] = &[
        "INSERT", "UPDATE", "DELETE", "DROP", "ALTER", "TRUNCATE", "CREATE", "GRANT", "REVOKE",
        "VACUUM", "REINDEX", "CLUSTER", "CALL", "DO", "COPY",
    ];
    for token in cleaned.split(|c: char| !c.is_ascii_alphabetic() && c != '_') {
        if token.is_empty() {
            continue;
        }
        let up = token.to_ascii_uppercase();
        if FORBIDDEN.contains(&up.as_str()) {
            bail!(
                "只读安全锁已开启：检测到写/变更关键字 `{up}`（如需执行请先关闭顶部只读锁）"
            );
        }
    }
    Ok(())
}

pub fn validate_cypher_read_only(cypher: &str) -> Result<()> {
    let cleaned = strip_sql_comments(cypher);
    const FORBIDDEN: &[&str] = &[
        "CREATE", "MERGE", "DELETE", "DETACH", "SET", "REMOVE", "DROP", "FOREACH",
    ];
    for token in cleaned.split(|c: char| !c.is_ascii_alphabetic() && c != '_') {
        if token.is_empty() {
            continue;
        }
        let up = token.to_ascii_uppercase();
        if FORBIDDEN.contains(&up.as_str()) {
            bail!(
                "只读安全锁已开启：检测到 Cypher 变更子句 `{up}`（如需执行请先关闭顶部只读锁）"
            );
        }
    }
    Ok(())
}

fn strip_sql_comments(input: &str) -> String {
    input
        .lines()
        .map(|l| match l.find("--") {
            Some(idx) => &l[..idx],
            None => l,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_redis_read_only_cmd(upper: &str) -> bool {
    matches!(
        upper,
        "PING"
            | "ECHO"
            | "INFO"
            | "DBSIZE"
            | "TIME"
            | "GET"
            | "MGET"
            | "STRLEN"
            | "TTL"
            | "PTTL"
            | "TYPE"
            | "EXISTS"
            | "SCAN"
            | "KEYS"
            | "LLEN"
            | "LRANGE"
            | "LINDEX"
            | "HLEN"
            | "HGET"
            | "HMGET"
            | "HGETALL"
            | "HKEYS"
            | "HVALS"
            | "HEXISTS"
            | "HSCAN"
            | "SCARD"
            | "SMEMBERS"
            | "SISMEMBER"
            | "SSCAN"
            | "ZCARD"
            | "ZCOUNT"
            | "ZRANGE"
            | "ZREVRANGE"
            | "ZSCORE"
            | "ZSCAN"
            | "XLEN"
            | "XRANGE"
            | "XREVRANGE"
            | "XINFO"
    )
}

fn split_command_tokens(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;

    for ch in raw.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => current.push(ch),
            None if ch == '"' || ch == '\'' => quote = Some(ch),
            None if ch.is_whitespace() => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            None => current.push(ch),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn flatten_redis_value(val: &redis::Value, rows: &mut Vec<Vec<String>>, truncated: &mut bool) {
    if rows.len() >= MAX_QUERY_ROWS {
        *truncated = true;
        return;
    }
    match val {
        redis::Value::Nil => rows.push(vec!["(nil)".to_string(), "NULL".to_string()]),
        redis::Value::Int(i) => rows.push(vec!["(integer)".to_string(), i.to_string()]),
        redis::Value::BulkString(bytes) => {
            let text = String::from_utf8_lossy(bytes).to_string();
            if text.contains('\n') {
                for (idx, line) in text.lines().enumerate() {
                    if rows.len() >= MAX_QUERY_ROWS {
                        *truncated = true;
                        break;
                    }
                    if line.trim().is_empty() || line.starts_with('#') {
                        continue;
                    }
                    if let Some((k, v)) = line.split_once(':') {
                        rows.push(vec![k.trim().to_string(), v.trim().to_string()]);
                    } else {
                        rows.push(vec![format!("#{}", idx + 1), line.to_string()]);
                    }
                }
            } else {
                rows.push(vec!["value".to_string(), text]);
            }
        }
        redis::Value::SimpleString(s) => rows.push(vec!["status".to_string(), s.clone()]),
        redis::Value::Okay => rows.push(vec!["status".to_string(), "OK".to_string()]),
        redis::Value::Array(items) => {
            for (idx, item) in items.iter().enumerate() {
                if rows.len() >= MAX_QUERY_ROWS {
                    *truncated = true;
                    break;
                }
                rows.push(vec![format!("[{idx}]"), format_redis_scalar(item)]);
            }
        }
        other => rows.push(vec!["value".to_string(), format!("{other:?}")]),
    }
}

fn format_redis_scalar(v: &redis::Value) -> String {
    match v {
        redis::Value::Nil => "NULL".to_string(),
        redis::Value::Int(i) => i.to_string(),
        redis::Value::BulkString(b) => String::from_utf8_lossy(b).to_string(),
        redis::Value::SimpleString(s) => s.clone(),
        redis::Value::Okay => "OK".to_string(),
        redis::Value::Array(arr) => {
            let parts: Vec<String> = arr.iter().map(format_redis_scalar).collect();
            format!("[{}]", parts.join(", "))
        }
        other => format!("{other:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_read_only_guard_blocks_mutations() {
        assert!(validate_sql_read_only("SELECT id, content FROM reflections LIMIT 10;").is_ok());
        assert!(validate_sql_read_only("DELETE FROM reflections WHERE id = 1;").is_err());
        assert!(validate_sql_read_only("WITH t AS (UPDATE users SET a=1 RETURNING *) SELECT * FROM t").is_err());
    }

    #[test]
    fn cypher_read_only_guard_blocks_mutations() {
        assert!(validate_cypher_read_only("MATCH (n:Memory) RETURN n LIMIT 10").is_ok());
        assert!(validate_cypher_read_only("MATCH (n) DETACH DELETE n").is_err());
    }

    #[test]
    fn redis_read_only_allowlist() {
        assert!(is_redis_read_only_cmd("LLEN"));
        assert!(is_redis_read_only_cmd("GET"));
        assert!(!is_redis_read_only_cmd("DEL"));
        assert!(!is_redis_read_only_cmd("FLUSHALL"));
    }
}
