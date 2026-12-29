# DevTunnelManager

一款极致轻量化、纯 Rust 编写的跨平台本地开发运维桌面助手，集 **SSH 隧道管家 + 远端服务器资源/容器看护 + 轻量级数据查看与外联联动 + Git 式数据一键同步 + 轻量内置运维 Agent** 于一体。

## 核心架构

采用 **前后台双进程分离** 架构，将常驻后台内存压至最低（目标 < 15 MB）：

- **`dtm-daemon`**（常驻守护进程）：无图形上下文，负责 `russh` 隧道复用与自愈、远端资源与 Docker 看护、OOM 桌面告警、系统托盘与本地 IPC 服务。
- **`dtm-gui`**（按需图形界面）：基于 `egui` (`eframe` + `glow`，禁用 `wgpu`)，点击托盘按需启动，关闭窗口即彻底退出释放内存，不中断任何后台隧道或长任务。

详细需求与架构设计见 [docs/architecture.md](docs/architecture.md)。

## Workspace 结构

```text
dev-tunnel-manager/
├── Cargo.toml
├── crates/
│   ├── common/   # 共享配置、IPC 协议、状态与审计模型（零重依赖）
│   ├── core/     # 纯 Rust 核心业务逻辑（隧道、监控、DB、同步、Agent、凭据）
│   ├── daemon/   # 常驻后台进程入口（单实例锁、托盘、IPC Server）
│   └── gui/      # egui 界面进程入口（eframe + glow、IPC Client、动态 CJK 字体）
└── docs/
    └── architecture.md
```

## 快速构建

```bash
cargo check --workspace
```
