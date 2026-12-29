use std::collections::HashMap;
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use dtm_common::config::{ForwardMode, ServerProfile, ServiceKind, TunnelRule};
use dtm_common::models::{EnvInspectionReport, EnvKeyDiff};

use crate::secrets::SecretStore;

/// Parses key-value pairs from a `.env` file while stripping optional `export ` and surrounding quotes.
pub fn parse_dotenv(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw_line in content.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let line = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim();
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        if key.is_empty() {
            continue;
        }
        let val = unquote_env_value(v.trim());
        map.insert(key.to_string(), val);
    }
    map
}

fn unquote_env_value(v: &str) -> String {
    if (v.starts_with('"') && v.ends_with('"') && v.len() >= 2)
        || (v.starts_with('\'') && v.ends_with('\'') && v.len() >= 2)
    {
        return v[1..v.len() - 1].to_string();
    }
    // Strip trailing unquoted `# comment`
    if let Some((head, _)) = v.split_once(" #") {
        return head.trim().to_string();
    }
    v.to_string()
}

/// Redacts embedded credentials in connection URLs (`scheme://user:SECRET@host:port/db`)
/// before displaying `.env` diffs in GUI or logs.
pub fn redact_url_password(val: &str) -> String {
    let Some(scheme_Idx) = val.find("://") else {
        return val.to_string();
    };
    let after_scheme = &val[scheme_Idx + 3..];
    let Some(at_idx) = after_scheme.rfind('@') else {
        return val.to_string();
    };
    let userinfo = &after_scheme[..at_idx];
    let hostpart = &after_scheme[at_idx..];
    if let Some((user, _pass)) = userinfo.split_once(':') {
        format!("{}://{user}:***{hostpart}", &val[..scheme_Idx])
    } else {
        val.to_string()
    }
}

/// Inspects a local `.env` file against the profile's tunnel ports and `env_cloud_overrides`.
pub fn inspect_env_file(profile: &ServerProfile, override_path: Option<&str>) -> EnvInspectionReport {
    let env_path = override_path
        .map(|s| s.to_string())
        .or_else(|| profile.env_file_path.clone())
        .unwrap_or_default();

    if env_path.trim().is_empty() {
        return EnvInspectionReport {
            profile_id: profile.id.clone(),
            env_path,
            exists: false,
            diffs: Vec::new(),
            summary: "尚未为当前 Profile 配置本地 .env 文件路径".to_string(),
        };
    }

    let path = Path::new(&env_path);
    if !path.exists() {
        return EnvInspectionReport {
            profile_id: profile.id.clone(),
            env_path: env_path.clone(),
            exists: false,
            diffs: Vec::new(),
            summary: format!("未找到 .env 文件: {env_path}"),
        };
    }

    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(err) => {
            return EnvInspectionReport {
                profile_id: profile.id.clone(),
                env_path,
                exists: false,
                diffs: Vec::new(),
                summary: format!("读取 .env 失败: {err}"),
            }
        }
    };

    let kv = parse_dotenv(&content);
    let mut diffs = Vec::new();

    // 1. Check explicit cloud overrides first.
    for (k, expected) in &profile.env_cloud_overrides {
        let cur = kv.get(k).cloned();
        let ok = cur.as_deref() == Some(expected.as_str());
        diffs.push(EnvKeyDiff {
            key: k.clone(),
            current_value: cur.as_deref().map(redact_url_password),
            expected_cloud: Some(redact_url_password(expected)),
            matches_tunnel: ok,
        });
    }

    // 2. Check common URL/port keys against configured tunnel local ports.
    let pg_port = profile
        .tunnels
        .iter()
        .find(|t| t.service == ServiceKind::Postgres)
        .map(|t| t.local_port)
        .unwrap_or(profile.db.pg_local_port);
    let redis_port = profile
        .tunnels
        .iter()
        .find(|t| t.service == ServiceKind::Redis)
        .map(|t| t.local_port)
        .unwrap_or(profile.db.redis_local_port);
    let neo4j_port = profile
        .tunnels
        .iter()
        .find(|t| t.service == ServiceKind::Neo4jBolt)
        .map(|t| t.local_port)
        .unwrap_or(7687);

    let well_known = [
        ("DATABASE_URL", pg_port),
        ("SQLALCHEMY_DATABASE_URI", pg_port),
        ("POSTGRES_PORT", pg_port),
        ("DB_PORT", pg_port),
        ("REDIS_URL", redis_port),
        ("CELERY_BROKER_URL", redis_port),
        ("REDIS_PORT", redis_port),
        ("NEO4J_URI", neo4j_port),
        ("NEO4J_URL", neo4j_port),
    ];

    for (key, expected_port) in well_known {
        if profile.env_cloud_overrides.contains_key(key) {
            continue;
        }
        if let Some(val) = kv.get(key) {
            let matches = value_points_to_local_port(val, expected_port);
            diffs.push(EnvKeyDiff {
                key: key.to_string(),
                current_value: Some(redact_url_password(val)),
                expected_cloud: Some(format!("127.0.0.1:{expected_port}")),
                matches_tunnel: matches,
            });
        }
    }

    let mismatched = diffs.iter().filter(|d| !d.matches_tunnel).count();
    let summary = if diffs.is_empty() {
        "已读取 .env，未检测到常见数据库连接键".to_string()
    } else if mismatched == 0 {
        format!("全部 {} 项数据库配置与当前本地隧道端口一致", diffs.len())
    } else {
        format!("共检测 {} 项，其中 {} 项与本地隧道端口不一致", diffs.len(), mismatched)
    };

    EnvInspectionReport {
        profile_id: profile.id.clone(),
        env_path,
        exists: true,
        diffs,
        summary,
    }
}

fn value_points_to_local_port(val: &str, expected_port: u16) -> bool {
    if let Ok(p) = val.trim().parse::<u16>() {
        return p == expected_port;
    }
    if let Some(parsed) = parse_dsn_parts(val) {
        let is_local = matches!(parsed.host.as_str(), "127.0.0.1" | "localhost");
        return is_local && parsed.port.unwrap_or(expected_port) == expected_port;
    }
    false
}

#[derive(Debug, Default)]
struct DsnParts {
    user: Option<String>,
    password: Option<String>,
    host: String,
    port: Option<u16>,
    database: Option<String>,
}

fn parse_dsn_parts(url: &str) -> Option<DsnParts> {
    let (_, rest) = url.split_once("://")?;
    let (authority, path_part) = match rest.split_once('/') {
        Some((a, p)) => (a, Some(p)),
        None => (rest, None),
    };
    let (userinfo, hostport) = match authority.rfind('@') {
        Some(idx) => (Some(&authority[..idx]), &authority[idx + 1..]),
        None => (None, authority),
    };

    let (user, password) = match userinfo {
        Some(ui) => match ui.split_once(':') {
            Some((u, p)) => (
                if u.is_empty() { None } else { Some(u.to_string()) },
                if p.is_empty() { None } else { Some(p.to_string()) },
            ),
            None => (Some(ui.to_string()), None),
        },
        None => (None, None),
    };

    let (host, port) = match hostport.rsplit_once(':') {
        Some((h, p)) => (h.to_string(), p.parse::<u16>().ok()),
        None => (hostport.to_string(), None),
    };

    let database = path_part
        .map(|p| p.split('?').next().unwrap_or(p).trim())
        .filter(|p| !p.is_empty())
        .map(|p| p.to_string());

    Some(DsnParts {
        user,
        password,
        host,
        port,
        database,
    })
}

/// Reverse-imports DB connection metadata (and stores discovered passwords in OS `keyring`) from a `.env` file.
pub fn import_from_env_file(
    profile: &mut ServerProfile,
    env_path: &str,
    secrets: &SecretStore,
) -> Result<usize> {
    let path = Path::new(env_path);
    if !path.exists() {
        bail!("未找到 .env 文件: {env_path}");
    }
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("读取 .env 文件失败: {env_path}"))?;
    let kv = parse_dotenv(&content);
    let mut imported_items = 0usize;

    profile.env_file_path = Some(env_path.to_string());

    // 1. PostgreSQL
    if let Some(pg_url) = kv
        .get("DATABASE_URL")
        .or_else(|| kv.get("SQLALCHEMY_DATABASE_URI"))
    {
        if let Some(dsn) = parse_dsn_parts(pg_url) {
            if let Some(u) = dsn.user {
                profile.db.pg_user = u;
            }
            if let Some(db) = dsn.database {
                profile.db.pg_database = db;
            }
            if let Some(port) = dsn.port {
                profile.db.pg_local_port = port;
            }
            if let Some(pw) = dsn.password {
                let sref = format!("{}-pg-pass", profile.id);
                if secrets.set(&sref, &pw).is_ok() {
                    profile.db.pg_password_secret_ref = Some(sref);
                }
            }
            ensure_local_tunnel(profile, "pg-env", "PostgreSQL", ServiceKind::Postgres, profile.db.pg_local_port, 5432);
            imported_items += 1;
        }
    } else if kv.contains_key("POSTGRES_USER") || kv.contains_key("DB_USER") {
        if let Some(u) = kv.get("POSTGRES_USER").or_else(|| kv.get("DB_USER")) {
            profile.db.pg_user = u.clone();
        }
        if let Some(db) = kv.get("POSTGRES_DB").or_else(|| kv.get("DB_NAME")) {
            profile.db.pg_database = db.clone();
        }
        if let Some(port) = kv
            .get("POSTGRES_PORT")
            .or_else(|| kv.get("DB_PORT"))
            .and_then(|p| p.parse::<u16>().ok())
        {
            profile.db.pg_local_port = port;
        }
        if let Some(pw) = kv.get("POSTGRES_PASSWORD").or_else(|| kv.get("DB_PASSWORD")) {
            if !pw.is_empty() {
                let sref = format!("{}-pg-pass", profile.id);
                if secrets.set(&sref, pw).is_ok() {
                    profile.db.pg_password_secret_ref = Some(sref);
                }
            }
        }
        imported_items += 1;
    }

    // 2. Redis
    if let Some(redis_url) = kv.get("REDIS_URL").or_else(|| kv.get("CELERY_BROKER_URL")) {
        if let Some(dsn) = parse_dsn_parts(redis_url) {
            if let Some(port) = dsn.port {
                profile.db.redis_local_port = port;
            }
            if let Some(db_num) = dsn.database.and_then(|d| d.parse::<u8>().ok()) {
                profile.db.redis_db = db_num;
            }
            if let Some(pw) = dsn.password {
                let sref = format!("{}-redis-pass", profile.id);
                if secrets.set(&sref, &pw).is_ok() {
                    profile.db.redis_password_secret_ref = Some(sref);
                }
            }
            ensure_local_tunnel(profile, "redis-env", "Redis", ServiceKind::Redis, profile.db.redis_local_port, 6379);
            imported_items += 1;
        }
    }

    // 3. Neo4j
    if kv.contains_key("NEO4J_URI") || kv.contains_key("NEO4J_USER") {
        if let Some(u) = kv.get("NEO4J_USER").or_else(|| kv.get("NEO4J_USERNAME")) {
            profile.db.neo4j_user = u.clone();
        }
        if let Some(pw) = kv.get("NEO4J_PASSWORD") {
            if !pw.is_empty() {
                let sref = format!("{}-neo4j-pass", profile.id);
                if secrets.set(&sref, pw).is_ok() {
                    profile.db.neo4j_password_secret_ref = Some(sref);
                }
            }
        }
        imported_items += 1;
    }

    Ok(imported_items)
}

fn ensure_local_tunnel(
    profile: &mut ServerProfile,
    id: &str,
    name: &str,
    service: ServiceKind,
    local_port: u16,
    remote_port: u16,
) {
    if !profile.tunnels.iter().any(|t| t.service == service) {
        profile.tunnels.push(TunnelRule {
            id: id.to_string(),
            name: name.to_string(),
            mode: ForwardMode::Local,
            service,
            local_host: "127.0.0.1".to_string(),
            local_port,
            remote_host: "127.0.0.1".to_string(),
            remote_port,
            auto_start: false,
            linked_container: None,
            auto_wake_container: false,
            idle_remind_mins: None,
        });
    }
}

/// Switches a local `.env` file between Cloud Base and Local Docker key overrides,
/// creating an automatic `<env_path>.bak` backup and rewriting atomically.
pub fn switch_env_mode(profile: &ServerProfile, to_cloud: bool) -> Result<usize> {
    let env_path = profile
        .env_file_path
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| anyhow!("当前 Profile 未设置本地 .env 文件路径"))?;

    let overrides = if to_cloud {
        &profile.env_cloud_overrides
    } else {
        &profile.env_local_overrides
    };

    if overrides.is_empty() {
        bail!(
            "尚未在 Profile 中配置 {} 模式的 .env 覆盖键值",
            if to_cloud { "云端底座" } else { "本地 Docker" }
        );
    }

    let path = Path::new(env_path);
    if !path.exists() {
        bail!("未找到 .env 文件: {env_path}");
    }

    let original = std::fs::read_to_string(path)
        .with_context(|| format!("读取 .env 失败: {env_path}"))?;

    // 1. Always create `.env.bak` backup before modifying.
    let bak_path = format!("{env_path}.bak");
    std::fs::write(&bak_path, &original)
        .with_context(|| format!("创建备份文件失败: {bak_path}"))?;

    // 2. Losslessly rewrite matching keys in place and append any missing keys at the end.
    let rewritten = rewrite_dotenv_lossless(&original, overrides);

    let tmp_path = format!("{env_path}.dtm.tmp");
    std::fs::write(&tmp_path, rewritten)?;
    std::fs::rename(&tmp_path, path)?;

    Ok(overrides.len())
}

fn rewrite_dotenv_lossless(original: &str, overrides: &HashMap<String, String>) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut out_lines: Vec<String> = Vec::new();

    for raw_line in original.lines() {
        let trimmed = raw_line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            out_lines.push(raw_line.to_string());
            continue;
        }
        let has_export = trimmed.starts_with("export ");
        let body = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim();
        if let Some((k, _)) = body.split_once('=') {
            let key = k.trim();
            if let Some(new_val) = overrides.get(key) {
                seen.insert(key.to_string());
                let formatted = format_env_value(new_val);
                if has_export {
                    out_lines.push(format!("export {key}={formatted}"));
                } else {
                    out_lines.push(format!("{key}={formatted}"));
                }
                continue;
            }
        }
        out_lines.push(raw_line.to_string());
    }

    let mut missing: Vec<(&String, &String)> = overrides
        .iter()
        .filter(|(k, _)| !seen.contains(*k))
        .collect();
    missing.sort_by_key(|(k, _)| k.as_str());
    for (k, v) in missing {
        out_lines.push(format!("{k}={}", format_env_value(v)));
    }

    out_lines.join("\n") + "\n"
}

fn format_env_value(v: &str) -> String {
    if v.contains(' ') || v.contains('#') {
        format!("\"{v}\"")
    } else {
        v.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_connection_urls_safely() {
        assert_eq!(
            redact_url_password("postgresql://admin:s3cr3t@127.0.0.1:5432/memorybear"),
            "postgresql://admin:***@127.0.0.1:5432/memorybear"
        );
        assert_eq!(
            redact_url_password("redis://:my_redis_pw@127.0.0.1:6379/0"),
            "redis://:***@127.0.0.1:6379/0"
        );
    }

    #[test]
    fn lossless_dotenv_rewrite_preserves_comments() {
        let src = "# Database settings\nDB_HOST=localhost\nDB_PORT=15432\nKEEP_ME=true\n";
        let mut ov = HashMap::new();
        ov.insert("DB_HOST".to_string(), "127.0.0.1".to_string());
        ov.insert("DB_PORT".to_string(), "5432".to_string());
        ov.insert("NEW_FLAG".to_string(), "cloud".to_string());

        let out = rewrite_dotenv_lossless(src, &ov);
        assert!(out.contains("# Database settings"));
        assert!(out.contains("DB_HOST=127.0.0.1"));
        assert!(out.contains("DB_PORT=5432"));
        assert!(out.contains("KEEP_ME=true"));
        assert!(out.contains("NEW_FLAG=cloud"));
    }
}
