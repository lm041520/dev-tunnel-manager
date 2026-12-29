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

/// Redacts known secret values before sending text to logs or external LLM APIs.
pub fn redact_secrets(input: &str, known_secrets: &[&str]) -> String {
    let mut output = input.to_string();
    for secret in known_secrets {
        if !secret.is_empty() {
            output = output.replace(secret, "[REDACTED]");
        }
    }
    output
}
