<div align="center">

# DevTunnelManager

**A lightweight, split-process desktop & CLI developer operations assistant for the "Cloud Middleware + Local Development" workflow.**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange.svg)](https://www.rust-lang.org/)
[![Tauri 2](https://img.shields.io/badge/Tauri-2.x-24C8D8.svg)](https://v2.tauri.app/)
[![React 19](https://img.shields.io/badge/React-19-61DAFB.svg)](https://react.dev/)

English | [简体中文](./README_CN.md)

<br/>

<img src="./docs/screenshots/overview.png" alt="DevTunnelManager Overview & SSH Tunnels" width="900" />

</div>

---

## Screenshots

| Local Process Runner | Remote Docker & Drag-and-Drop Grouping |
| :---: | :---: |
| ![Local Services](./docs/screenshots/local-services.png) | ![Docker Containers](./docs/screenshots/docker.png) |

| Lightweight DB Console (SQL / Cypher / Redis) | Data Sync & Cloud Checkpoints |
| :---: | :---: |
| ![Data Query](./docs/screenshots/data-query.png) | ![Data Sync](./docs/screenshots/sync.png) |

| Built-In Ops Agent (Tool Groups, Tables, Project Memory & Token Cache) |
| :---: |
| ![Ops Agent](./docs/screenshots/agent.png) |

---

## Why DevTunnelManager?

Running PostgreSQL, Neo4j, Redis, and Elasticsearch locally in Docker easily eats 6–10 GB of RAM on a dev laptop. Hosting those databases on an affordable cloud VPS (e.g. 4C4G) bound strictly to `127.0.0.1` and connecting over SSH tunnels keeps your laptop cool and your databases invisible to the public internet—but manually juggling SSH commands, Docker containers, local microservices, `.env` files, and database rollbacks every day gets tedious fast.

**DevTunnelManager** unifies the entire daily loop into a single ultra-lightweight desktop + CLI tool:

- **Resident headless Rust daemon (`dtm-daemon`)**: stays in the system tray (~3 MB private RAM), keeping tunnels, local dev processes, and monitoring alive even when the GUI window is closed.
- **Ephemeral Tauri 2 + React 19 GUI (`dtm-gui`)**: Liquid Glass UI launched on demand from the tray; closing the window immediately frees WebView memory.
- **Lightweight CLI (`dtm`)**: scriptable control over the same local IPC pipe.

---

## Core Features

### 1. SSH Tunnels, Scene Presets & One-Click Shutdown
- Supports Local (`-L`), Remote (`-R`), and Dynamic SOCKS5 (`-D`) port forwarding plus multi-hop `ProxyJump` bastions.
- Multiplexes tunnels & low-overhead telemetry over a shared `russh` session per host with fast wake-from-sleep reconnect and port-conflict detection (shows PID & process name).
- **Scene Presets**: define named tunnel groups (e.g., *Core Dev* vs. *Full Stack*) to wake linked remote Docker containers and open all required tunnels in one click.
- **One-Click Shutdown**: disconnect all tunnels and optionally `docker stop` linked remote containers to immediately reclaim cloud RAM.
- Import profiles from `~/.ssh/config` (automatically skips Git hosting aliases) and open an embedded interactive SSH terminal (`xterm.js` + PTY).

### 2. Local Process Runner (`Local Services`)
- Manage multiple local microservices, workers, and frontend dev servers inside `dtm-daemon` without spawning cluttered terminal windows.
- Silent background execution (`CREATE_NO_WINDOW` on Windows) with full process-tree cleanup on stop (`taskkill /T /F`), 2-second TCP port readiness probes, ANSI-stripped real-time log drawer with keyword filtering, and drag-and-drop reordering across groups.

### 3. Remote Server & Docker Watchdog
- Lightweight periodic CPU, RAM, Swap, and Disk telemetry with in-memory sparklines and threshold desktop alerts.
- On-demand per-container `docker stats` (only polled while the Containers tab is open), project grouping with custom groups and drag-and-drop ordering, container logs drawer, `docker system df`, and L3-confirmed safe cache pruning (never touches volumes).
- 5-step **Preflight Doctor** (`SSH → Port Conflicts → Remote Containers → Service Probes → .env Alignment`).

### 4. Lightweight Database Console & External Tool Launcher
- Read-only-locked-by-default console for **PostgreSQL**, **Redis**, and **Neo4j** with SQL / Cypher / Redis syntax highlighting, CSV export, and SQLite-persisted query history.
- **Parameterized Snippets (`{{param}}`)** and **Baseline Diffing (Pin Baseline)**: pin a query result before running an experiment, re-run afterward, and instantly see numeric `Δ` badges highlighted in green/red.
- Foolproof external client launcher (Navicat, DBeaver, Redis Insight, Neo4j Browser): verifies and starts the required tunnel before launching.
- `.env` inspection, reverse import, and Cloud / Local mode switching (with automatic `.env.bak` backup).

### 5. Cloud Experiment Checkpoints & Git-Style Data Sync
- **Cloud Checkpoints**: snapshot PostgreSQL (`pg_dump -Fc`) and Neo4j (`neo4j-admin database dump`) directly on the remote server's local disk—zero public bandwidth transfer—and roll back in seconds between experiments.
- **Git-Style Push / Pull / Read-Only Backup**: explicit directional sync over a dedicated isolated SSH session, automatic rolling local snapshots (last 5 kept) before overwrite, and guaranteed cleanup on failure or cancellation.

### 6. Built-In Ops Agent with Local Markdown Memory
- OpenAI-compatible Ops Agent (works with DeepSeek, OpenAI, or any compatible endpoint) with 25+ allowlisted structured tools covering tunnels, Docker, local services, DB queries, cloud checkpoints, sync, and `.env` switching—**no raw shell access**.
- Tiered L1 / L2 / L3 permission model with explicit approval prompts for high-impact operations and `audit.jsonl` logging.
- Cascading `@` mentions (containers, local services, tunnels), `Ctrl+V` screenshot vision input, floating selection quote pill (`Ctrl+L`), formatted tool result tables, and bilingual **English / 中文** UI toggle.
- SQLite-backed multi-session history and transparent local Markdown long-term memory (`memory/MEMORY.md` & `memory/servers/<id>.md`) with on-demand LLM deduplication/consolidation.

---

## Architecture

```text
dtm-daemon (Rust, Tokio 2-worker, System Tray, Named Pipe / Unix Socket IPC)
  ├── ssh / tunnel / terminal (russh 0.50 multiplexed sessions + PTY)
  ├── monitor                 (CPU/RAM/Disk sparklines, Docker control)
  ├── runner                  (Local process tree manager + ring-buffered logs)
  ├── db / env                (PG/Redis/Neo4j read-only console + .env sync)
  ├── sync / checkpoint       (Git-style sync + remote server-side checkpoints)
  ├── agent / memory / store  (Allowlisted Ops Agent, SQLite WAL, Markdown memory)
  └── secrets                 (OS native credential vault via keyring)
        ▲
        │ Length-prefixed JSON over local IPC (authenticated via random ipc.token)
        ├──────────────────────────────┐
        ▼                              ▼
dtm-gui (Tauri 2 + React 19)       dtm (Lightweight CLI)
```

For full design details, see [docs/architecture.md](./docs/architecture.md).

---

## Quick Start

### Option 1: Download Pre-built Release (Recommended for Windows)

Download the latest portable zip (`DevTunnelManager-v0.1.0-windows-x64.zip`) from [**GitHub Releases**](https://github.com/lm041520/dev-tunnel-manager/releases), extract it anywhere, and double-click `DevTunnelManager.exe` (it automatically launches `dtm-daemon.exe` silently in the system tray).

### Option 2: Build from Source

#### Prerequisites
- **Rust** 1.85+ (`rustup`)
- **Node.js** 20+ & `npm`
- Platform WebView (WebView2 on Windows, WebKitGTK on Linux, WKWebView on macOS)

### Build from Source

```bash
# 1. Clone the repository
git clone https://github.com/lm041520/dev-tunnel-manager.git
cd dev-tunnel-manager

# 2. Build the Rust daemon & CLI
cargo build --release -p dtm-daemon -p dtm-cli

# 3. Build the React frontend & Tauri desktop GUI
cd apps/desktop
npm install
npm run build
cd src-tauri
CARGO_TARGET_DIR=../../../target cargo build --release
```

### Run

```bash
# Start the headless background daemon (lives in the system tray)
./target/release/dtm-daemon

# Open the desktop GUI (or click the tray icon)
./target/release/dtm-gui

# Or use the CLI directly
./target/release/dtm status
./target/release/dtm up <profile_id> <tunnel_id>
./target/release/dtm down
```

### Configuration & Data Directory
- If a `data/` folder exists beside the project root (or executable), DevTunnelManager uses it in portable mode (`data/config.toml`, `data/state.db`, `data/memory/`, `data/snapshots/`, `data/logs/`).
- Otherwise, it falls back to the standard OS application data directory (`%APPDATA%\dtm\DevTunnelManager` on Windows, `~/Library/Application Support/io.dtm.DevTunnelManager` on macOS, `~/.config/devtunnelmanager` on Linux).
- See [config.example.toml](./config.example.toml) for a complete configuration reference.

---

## Security Design
- **Zero plaintext secrets in config**: database passwords, SSH passphrases, and LLM API keys are stored exclusively in the native OS keyring (`Windows Credential Manager` / `macOS Keychain` / `Secret Service`).
- **Local IPC authentication**: `dtm-daemon` generates a random 32-byte `ipc.token` on startup; clients must authenticate on the `Hello` handshake.
- **No public database exposure**: encourages binding all cloud containers strictly to `127.0.0.1` and accessing them solely through authenticated SSH tunnels.
- **Strict allowlisted Ops Agent**: no arbitrary shell execution; L3 operations require explicit user confirmation and are recorded in `logs/audit.jsonl`.

---

## Testing

```bash
# Run Rust unit tests
cargo test --workspace

# Type-check and build frontend
cd apps/desktop && npm run build
```

---

## Contributing

Contributions are welcome! Please read [CONTRIBUTING.md](./CONTRIBUTING.md) before opening a pull request.

## License

Licensed under the [MIT License](./LICENSE).
