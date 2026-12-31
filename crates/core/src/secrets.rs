use anyhow::Result;
use dtm_common::APP_NAME;
use keyring::Entry;

/// Wrapper around OS credential storage (Windows Credential Manager / macOS Keychain / Linux Secret Service).
pub struct SecretStore {
    service_name: String,
}

impl SecretStore {
    pub fn new() -> Self {
        Self {
            service_name: APP_NAME.to_string(),
        }
    }

    pub fn set(&self, secret_ref: &str, secret_value: &str) -> Result<()> {
        let entry = Entry::new(&self.service_name, secret_ref)?;
        entry.set_password(secret_value)?;
        Ok(())
    }

    pub fn get(&self, secret_ref: &str) -> Result<String> {
        let entry = Entry::new(&self.service_name, secret_ref)?;
        Ok(entry.get_password()?)
    }

    pub fn delete(&self, secret_ref: &str) -> Result<()> {
        let entry = Entry::new(&self.service_name, secret_ref)?;
        entry.delete_credential()?;
        Ok(())
    }
}

impl Default for SecretStore {
    fn default() -> Self {
        Self::new()
    }
}

const GENERIC_IDENTIFIER_WORDS: &[&str] = &[
    "postgres",
    "postgresql",
    "redis",
    "neo4j",
    "elastic",
    "elasticsearch",
    "mysql",
    "mongo",
    "mongodb",
    "docker",
    "admin",
    "root",
    "password",
    "local",
    "test",
    "dev",
];

fn is_identifier_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '-' || ch == '_'
}

/// Redacts a secret only when it is not embedded inside a hyphenated/underscored identifier
/// (e.g., prevents a dev password like `postgres` from corrupting `memorybear-postgres`).
fn redact_with_identifier_boundary(input: &str, secret: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut cursor = 0;
    while let Some(rel) = input[cursor..].find(secret) {
        let start = cursor + rel;
        let end = start + secret.len();
        let prev_is_ident = input[..start]
            .chars()
            .next_back()
            .is_some_and(is_identifier_char);
        let next_is_ident = input[end..]
            .chars()
            .next()
            .is_some_and(is_identifier_char);
        out.push_str(&input[cursor..start]);
        if prev_is_ident || next_is_ident {
            out.push_str(secret);
        } else {
            out.push_str("[REDACTED]");
        }
        cursor = end;
    }
    out.push_str(&input[cursor..]);
    out
}

/// Redacts known secret values before sending text to logs or external LLM APIs.
pub fn redact_secrets(input: &str, known_secrets: &[&str]) -> String {
    let mut output = input.to_string();
    for secret in known_secrets {
        if secret.is_empty() {
            continue;
        }
        let lower = secret.to_ascii_lowercase();
        let is_generic = GENERIC_IDENTIFIER_WORDS.contains(&lower.as_str());
        if is_generic {
            output = redact_with_identifier_boundary(&output, secret);
        } else {
            output = output.replace(secret, "[REDACTED]");
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redact_secrets_preserves_container_names_for_generic_dev_passwords() {
        let out = redact_secrets(
            "Docker Start succeeded for 'memorybear-postgres'; POSTGRES_PASSWORD=postgres; key=sk-real-secret-999",
            &["postgres", "sk-real-secret-999"],
        );
        assert!(out.contains("memorybear-postgres"));
        assert!(out.contains("POSTGRES_PASSWORD=[REDACTED]"));
        assert!(!out.contains("sk-real-secret-999"));
    }

    #[test]
    fn secret_store_roundtrip_persists_in_os_keyring() {
        let store = SecretStore::new();
        let test_ref = "dtm-unit-test-secret-roundtrip";
        store.set(test_ref, "s3cr3t-value").unwrap();
        let got = store.get(test_ref).unwrap();
        assert_eq!(got, "s3cr3t-value");
        store.delete(test_ref).unwrap();
    }
}
