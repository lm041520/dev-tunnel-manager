use std::path::PathBuf;

use directories::ProjectDirs;

use crate::APP_NAME;

#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub config_file: PathBuf,
    pub ipc_token_file: PathBuf,
    pub known_hosts_file: PathBuf,
    pub snapshots_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub audit_log_file: PathBuf,
    pub state_db_file: PathBuf,
    pub memory_dir: PathBuf,
}

impl AppPaths {
    pub fn resolve() -> Self {
        let data_dir = Self::resolve_portable_dir().unwrap_or_else(|| {
            ProjectDirs::from("io", "dtm", APP_NAME)
                .map(|d| d.config_dir().to_path_buf())
                .unwrap_or_else(|| PathBuf::from(".").join(APP_NAME))
        });

        let logs_dir = data_dir.join("logs");
        Self {
            config_file: data_dir.join("config.toml"),
            ipc_token_file: data_dir.join("ipc.token"),
            known_hosts_file: data_dir.join("known_hosts"),
            snapshots_dir: data_dir.join("snapshots"),
            audit_log_file: logs_dir.join("audit.jsonl"),
            state_db_file: data_dir.join("state.db"),
            memory_dir: data_dir.join("memory"),
            logs_dir,
            data_dir,
        }
    }

    /// Supports portable local `data/` directory (via `DTM_DATA_DIR`, `<exe_dir>/data`,
    /// or `<workspace_root>/data` when launched from `target/{debug,release}`).
    fn resolve_portable_dir() -> Option<PathBuf> {
        if let Ok(custom) = std::env::var("DTM_DATA_DIR") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
        if let Ok(exe) = std::env::current_exe() {
            if let Some(exe_dir) = exe.parent() {
                let beside_exe = exe_dir.join("data");
                if beside_exe.is_dir() {
                    return Some(beside_exe);
                }
                // Check workspace root when running from `target/{debug,release}`
                // or `apps/desktop/src-tauri/target/{debug,release}`.
                let mut cur = exe_dir;
                for _ in 0..5 {
                    let candidate = cur.join("data");
                    if candidate.is_dir() && (candidate.join("config.toml").exists() || candidate.join("ipc.token").exists()) {
                        return Some(candidate);
                    }
                    if let Some(parent) = cur.parent() {
                        cur = parent;
                    } else {
                        break;
                    }
                }
            }
        }
        None
    }

    pub fn ensure_dirs(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.data_dir)?;
        std::fs::create_dir_all(&self.snapshots_dir)?;
        std::fs::create_dir_all(&self.logs_dir)?;
        std::fs::create_dir_all(self.memory_dir.join("servers"))?;
        Ok(())
    }
}

/// Returns the platform-native local socket / named pipe name for IPC.
pub fn ipc_socket_name() -> String {
    #[cfg(windows)]
    {
        format!(r"\\.\pipe\{}", crate::IPC_PIPE_NAME)
    }
    #[cfg(not(windows))]
    {
        format!("/tmp/{}.sock", crate::IPC_PIPE_NAME)
    }
}
