# DevTunnelManager Architecture & Design

## 1. Overview

**DevTunnelManager** is a split-process, cross-platform developer operations desktop assistant built with **Rust** (headless daemon + CLI) and **Tauri 2 + React 19** (on-demand GUI). It is designed for workflows where resource-heavy middleware containers (PostgreSQL, Neo4j, Redis, Elasticsearch) run on a remote cloud host bound strictly to `127.0.0.1`, while application code runs locally.

### Process Separation Model

To keep background memory usage minimal while ensuring that closing or restarting the UI never interrupts active SSH tunnels, local dev processes, or data sync jobs, the system is split into three binaries sharing a single local IPC protocol:

```text
┌─────────────────────────── dtm-daemon (Resident Headless) ───────────────────────────┐
│  [Main Thread: OS Event Loop]                                                        │
│    ├── Single-instance lock (Named Mutex / Flock)                                    │
│    ├── System Tray (tray-icon + muda): live summary tooltip, quick stop, launch GUI  │
│    └── Single-window focus guard when launching/activating dtm-gui                   │
│               ▲                                                                      │
│  [Background Thread: Tokio Runtime (worker_threads = 2)]                             │
│    ├── IpcServer (Windows Named Pipe \\.\pipe\dev-tunnel-manager / Unix Socket)      │
│    │     └── Hello version + ipc.token handshake, lag-safe ResyncRequired recovery   │
│    ├── CoreFacade (Unified business facade for GUI, CLI, and Ops Agent)              │
│    │     ├── ssh.rs        (Multiplexed russh 0.50 sessions, ProxyJump, known_hosts) │
│    │     ├── tunnel.rs     (-L/-R/-D forwarding, port conflict check, auto-wake)     │
│    │     ├── terminal.rs   (Multiplexed interactive SSH PTY channels)                │
│    │     ├── runner.rs     (Local process tree manager, TCP probes, ANSI stripping)  │
│    │     ├── monitor.rs    (CPU/RAM/Swap/Disk sparklines, on-demand docker stats)    │
│    │     ├── db/           (Read-only PG / Redis / Neo4j query engine)               │
│    │     ├── env.rs        (.env inspection, reverse import, cloud/local switching)  │
│    │     ├── sync.rs       (Isolated SSH session Pull/Push/Backup + 5 local snaps)   │
│    │     ├── checkpoint.rs (Remote server-side PG + Neo4j checkpoints & rollback)    │
│    │     ├── agent.rs      (Allowlisted OpenAI-compatible Ops Agent + retry)         │
│    │     ├── memory.rs     (Local Markdown long-term memory + LLM consolidation)     │
│    │     └── storage.rs    (Embedded SQLite WAL for chat/query history & grouping)   │
│    └── secrets.rs (OS native keyring) & audit.jsonl                                  │
└───────────────────────────────────────▲──────────────────────────────────────────────┘
                                        │ Length-Prefixed JSON Frames (dtm-common)
                    ┌───────────────────┴───────────────────┐
                    ▼                                       ▼
┌───── dtm-gui (Tauri 2 + React 19) ─────┐      ┌───── dtm (Lightweight CLI) ─────┐
│  Ephemeral window (closes cleanly)     │      │  dtm status / up / down         │
│  Zero direct SSH / DB / keyring access │      │  Short-lived request/response   │
│  Liquid Glass UI + xterm.js + dnd-kit  │      └─────────────────────────────────┘
└────────────────────────────────────────┘
```

---

## 2. Crate & Directory Layout

```text
dev-tunnel-manager/
├── crates/
│   ├── common/          # Shared config structs, runtime models, IPC protocol & frame codec
│   ├── core/            # All business logic, SSH/tunnels, runner, DB, sync, checkpoints, agent
│   ├── daemon/          # Headless daemon binary, system tray, IPC server, power/wake hooks
│   └── cli/             # Lightweight CLI binary speaking the same local IPC protocol
├── apps/
│   └── desktop/         # Standalone Tauri 2 + React 19 + TypeScript + Tailwind CSS 4 GUI
│       ├── src/         # Views (Overview, LocalServices, Docker, DataQuery, Sync, Agent, Logs)
│       └── src-tauri/   # Thin IPC bridge forwarding requests & streaming daemon events
├── docs/                # Public architecture documentation
└── config.example.toml  # Sanitized reference configuration
```

### Dependency Direction
- `dtm-daemon` → `dtm-core` → `dtm-common`
- `dtm-gui` (Tauri bridge) → `dtm-common` (strictly no dependency on `dtm-core`)
- `dtm-cli` → `dtm-common`

---

## 3. Key Subsystem Designs

### 3.1 SSH Multiplexing, Scene Presets & Tunnel Lifecycle
- **Session Isolation**: Standard port forwards (`direct-tcpip` / `tcpip-forward`), interactive PTY shells, and lightweight monitoring share one multiplexed `russh::client::Handle` per host. Heavy data sync jobs open a dedicated short-lived SSH session so bulk transfers never stall active tunnels or heartbeats.
- **Scene Presets & Shutdown**: Named presets launch selected tunnels in sequence while waking any stopped `linked_container`. Shutdown supports both tunnel-only stop and full teardown (`StopAllWithContainers`) to gracefully `docker stop` linked remote containers.
- **Accurate Exit Status**: `exec_command` waits until `ChannelMsg::Close` rather than breaking on `ChannelMsg::Eof`, guaranteeing reliable capture of `ChannelMsg::ExitStatus`.

### 3.2 Local Process Runner (`runner.rs`)
- Executes configured shell commands inside `dtm-daemon` with `PYTHONUTF8=1`, `NO_COLOR=1`, and `CREATE_NO_WINDOW` (Windows).
- Captures `stdout` and `stderr` concurrently into a bounded 600-line ring buffer per service, stripping ANSI escape sequences before broadcasting `LocalServiceLogLine` events.
- Terminates the complete process tree on stop (`taskkill /PID <pid> /T /F` on Windows) so child servers spawned by wrappers (`uv run`, `npm run`) never leak as orphan processes.

### 3.3 Cloud Checkpoints & Git-Style Sync (`checkpoint.rs`, `sync.rs`)
- **Cloud Checkpoints**: Stores snapshots directly on the remote host under `$HOME/dtm-checkpoints/<profile_id>/<checkpoint_id>/`. PostgreSQL uses `pg_dump -Fc` / `pg_restore --clean --if-exists`; Neo4j dynamically inspects the container's image and `/data` volume, performs a clean stop, runs `neo4j-admin database dump/load`, and restarts the container.
- **Git-Style Sync**: Explicit directional Pull, Push, and Read-Only Backup over a dedicated SSH session with rolling retention (max 5 local snapshots) and guaranteed cleanup on error or cancellation.

### 3.4 Storage, Memory & Security
- **Credentials**: All secrets live in the OS credential vault via `keyring` (`windows-native`, `apple-native`, `sync-secret-service`). `config.toml` is written atomically via temp-file rename and contains only logical `*_secret_ref` keys.
- **SQLite WAL (`state.db`)**: Stores Ops Agent sessions/messages, DB query history, custom Docker container groups, and manual container-to-group assignments.
- **Markdown Memory (`memory/`)**: Human-editable `MEMORY.md` (global) and `servers/<profile_id>.md` (per-server) files with automatic secret redaction and bounded prompt injection.
- **Portable vs. Standard Data Directory**: Resolves `data/` beside the project root or executable if present; otherwise falls back to OS-standard application data directories.
