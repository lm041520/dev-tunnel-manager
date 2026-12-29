# Contributing to DevTunnelManager

Thank you for your interest in contributing to **DevTunnelManager**!

## Development Setup

### Prerequisites
- Rust 1.85+ (`rustup`)
- Node.js 20+ & `npm`

### Running Tests & Checks

```bash
# Rust workspace tests
cargo test --workspace

# Rust clippy / check
cargo check --workspace

# Frontend type-check and production build
cd apps/desktop
npm install
npm run build
```

### Building Binaries

```bash
# Daemon & CLI
cargo build --release -p dtm-daemon -p dtm-cli

# Tauri Desktop GUI (shares the root target/ directory)
cd apps/desktop
npm run build
cd src-tauri
CARGO_TARGET_DIR=../../../target cargo build --release
```

## Architecture Guidelines

1. **Keep `dtm-gui` thin**: The desktop frontend and its Tauri wrapper must only depend on `dtm-common` and communicate with `dtm-daemon` over local IPC. Never embed SSH, Docker, database drivers, or keyring access inside the GUI process.
2. **Never store plaintext secrets in config**: Any password, passphrase, or API key must go through `SecretStore` (`keyring`) and only store a logical `*_secret_ref` in `config.toml`.
3. **Preserve safety boundaries**:
   - Database queries default to read-only unless explicitly unlocked by the user.
   - Ops Agent tools must remain strictly allowlisted (no arbitrary shell execution tool).
   - Safe Docker pruning must never remove volumes.
4. **No personal data or environment-specific paths**: Keep all source code, tests, defaults, and documentation generic and safe for public open-source distribution.

## Submitting Pull Requests

1. Fork the repository and create a feature or fix branch from `main`.
2. Add or update unit tests for core Rust logic in `crates/core`.
3. Ensure `cargo test --workspace` and `cd apps/desktop && npm run build` pass with zero errors.
4. Open a concise pull request describing the motivation and changes.
