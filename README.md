# DevTunnelManager

A lightweight, pure-Rust desktop developer operations assistant combining **SSH tunnel management**, **remote server & Docker monitoring**, **lightweight read-only database inspection with external client integration**, **Git-style manual data synchronization**, and a **safety-gated built-in Ops Agent**.

## Architecture Highlights

DevTunnelManager uses a **split daemon + on-demand GUI** architecture to keep idle background memory minimal (< 15 MB target):

- **`dtm-daemon`** (resident background service): Headless process managing multiplexed `russh` sessions, auto-reconnect on sleep/wake, remote resource/Docker probes, OOM desktop alerts, system tray, and local IPC.
- **`dtm-gui`** (ephemeral desktop UI): Pure Rust `egui` (`eframe` + `glow`, no `wgpu`) launched on demand from the tray. Closing the window exits the UI process completely without interrupting tunnels or background sync jobs.
- **`dtm`** (lightweight CLI): Fast command-line client (`dtm status`, `dtm up`, `dtm down`) communicating with `dtm-daemon` over the same local IPC channel.

See [docs/architecture.md](docs/architecture.md) for the full architecture specification and [config.example.toml](config.example.toml) for a commented configuration template.

## Workspace Layout

```text
dev-tunnel-manager/
├── Cargo.toml
├── config.example.toml   # Commented configuration example
├── docs/
│   └── architecture.md   # Architecture specification
└── crates/
    ├── common/           # Shared config, domain models, IPC protocol & optional codec
    ├── core/             # Pure Rust business logic (SSH, tunnels, monitor, env, DB, sync, agent)
    ├── daemon/           # Resident background process (single-instance lock, tray, IPC server)
    ├── gui/              # On-demand egui frontend (glow only, dynamic system CJK fonts)
    └── cli/              # Lightweight CLI client sharing the daemon IPC channel
```

## Quick Start

```bash
cargo check --workspace
```

## License

MIT
