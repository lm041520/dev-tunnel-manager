<div align="center">

# DevTunnelManager

**面向「云端轻量底座 + 本地全量开发」工作流的跨平台轻量化桌面与 CLI 开发运维助手。**

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.85%2B-orange.svg)](https://www.rust-lang.org/)
[![Tauri 2](https://img.shields.io/badge/Tauri-2.x-24C8D8.svg)](https://v2.tauri.app/)
[![React 19](https://img.shields.io/badge/React-19-61DAFB.svg)](https://react.dev/)

[English](./README.md) | 简体中文

<br/>

<img src="./docs/screenshots/overview.png" alt="DevTunnelManager 总览与 SSH 隧道" width="900" />

</div>

---

## 界面预览

| 本地多服务进程托管 | 远端 Docker 分组与拖拽排序 |
| :---: | :---: |
| ![本地服务托管](./docs/screenshots/local-services.png) | ![容器与磁盘](./docs/screenshots/docker.png) |

| 轻量查库台（SQL / Cypher / Redis 高亮） | 数据同步与云端实验快照 |
| :---: | :---: |
| ![轻量查库](./docs/screenshots/data-query.png) | ![数据同步](./docs/screenshots/sync.png) |

| 内置运维 Agent（折叠工具组 · 增强表格 · 项目经验记忆 · Token 缓存命中） |
| :---: |
| ![运维 Agent](./docs/screenshots/agent.png) |

---

## 为什么做 DevTunnelManager？

在本地笔记本同时跑 PostgreSQL、Neo4j、Redis、Elasticsearch 等 Docker 中间件，往往轻松吃掉 6～10 GB 内存、风扇狂转。把这些中间件放到一台 4C4G 云服务器上且全部仅绑定 `127.0.0.1`（公网零暴露），本地通过 SSH 隧道直连，既省本地内存又安全——但每天手动敲 SSH 命令、启停远端容器、开四五个微服务终端、同步 `.env`、做数据库实验回滚非常繁琐。

**DevTunnelManager** 将上述日常开发闭环整合为一个极轻量的桌面 + CLI 控制台：

- **无头常驻 Rust 守护进程（`dtm-daemon`）**：驻留系统托盘（私密内存约 3 MB），关闭界面窗口后隧道、本地托管服务与监控照常运行。
- **按需拉起 Tauri 2 + React 19 桌面端（`dtm-gui`）**：Liquid Glass 质感界面，随用随开、关窗即释放 WebView 内存。
- **极简命令行（`dtm`）**：复用同一套本地 IPC 管道，方便脚本或终端快速启停。

---

## 核心功能

### 1. SSH 隧道管家、场景快启与一键收工
- 完整支持本地转发（`-L`）、远程转发（`-R`）、动态 SOCKS5（`-D`）及多跳跳板机（`ProxyJump`）。
- 同主机复用单条 `russh` 连接，支持系统休眠唤醒快速重连、端口冲突检测（精确提示占用进程名与 PID）、实时上下行速率与双层健康探针。
- **场景快启（Scene Presets）**：自定义隧道组合（如「轻量开发（不含 ES）」/「全量联调」），一键批量开启隧道并自动唤醒关联云端容器。
- **一键收工**：支持「仅断开全部隧道」或「断开隧道并暂停关联云端容器」，1 秒释放云服务器内存。
- 支持一键导入 `~/.ssh/config`（自动过滤 Git 托管主机）与内置交互式 SSH 终端（`xterm.js` + PTY）。

### 2. 本地多服务进程托管（Local Services）
- 将多个本地微服务、Celery Worker、前端 Dev Server 统一托管到 `dtm-daemon` 后台运行，告别满屏黑框终端。
- Windows 下静默启动（不弹黑框），停止时清理完整进程树（`taskkill /T /F`，不留孤儿进程）；支持 2 秒 TCP 端口探活、自动剥离 ANSI 颜色码的实时日志抽屉（支持关键词过滤），以及小组间/卡片间/跨组拖拽排序并持久化。

### 3. 远端服务器与 Docker 容器看护
- 低开销采集 CPU、内存、Swap 与磁盘水位，内存环形缓冲渲染趋势迷你图（Sparkline），超阈值触发桌面通知。
- 容器级 `docker stats` 仅在打开「容器与磁盘」页时按需采集；支持按 Compose 项目自动分组、自定义分组、拖拽排序、单容器/整组启停、日志抽屉、`docker system df` 磁盘体检与安全清理（仅清悬空镜像与构建缓存，绝不触碰 Volumes）。
- 5 步**一键开工自检（Preflight Doctor）**：`SSH 连通 → 本地端口无冲突 → 远端容器运行 → 应用探针 → .env 匹配`。

### 4. 轻量查库、参数模板与实验前后 Δ 对比
- 默认开启只读安全锁，内置 **PostgreSQL / Redis / Neo4j** 轻量查询台，支持 SQL / Cypher / Redis 语法高亮、结果导出 CSV 与 SQLite 持久化历史记录。
- **参数化收藏模板（`{{param}}`）与基线对比（钉住基线）**：语句中的 `{{参数名}}` 自动生成输入框；实验前点「钉住基线」，实验后再查询即可在表格中自动高亮数值 `Δ` 增减徽章。
- 防呆外联工具启动器（Navicat、DBeaver、Redis Insight、Neo4j Browser）：唤起前自动确保隧道与关联容器就绪。
- 支持 `.env` 校验、反向导入、云端/本地模式一键切换（自动备份 `.env.bak`）。

### 5. 云端实验快照与 Git 式数据同步
- **云端实验快照（Cloud Checkpoints）**：直接在云服务器本机磁盘对 PostgreSQL（`pg_dump -Fc`）和 Neo4j（`neo4j-admin database dump`）打命名检查点，数据不走公网，算法/迁移实验失败后约 15 秒一键回滚原貌。
- **Git 式手动 Push / Pull / 只读备份**：独立 SSH 专用会话流式传输、覆盖前自动保留最近 5 份本地可回滚快照、失败或取消强制执行远端清理与容器恢复。

### 6. 内置轻量运维 Agent 与本地 Markdown 长期记忆
- 兼容 OpenAI 协议（支持 DeepSeek、OpenAI 及各类兼容端点），内置 25+ 结构化白名单 Tool（覆盖隧道、Docker、本地服务、只读查库、云端快照、数据同步与 `.env` 切换），**严禁暴露裸 Shell**。
- L1（只读）/ L2（可逆调度）/ L3（高危审批）分级权限闸门，高危操作写入 `audit.jsonl`。
- 支持 `@` 级联提及容器/服务/隧道、`Ctrl+V` 粘贴截图分析、划词悬浮引用（`Ctrl+L`）、查库结果迷你表格展示以及**中英双语界面切换**。
- SQLite 多会话历史记录 + 透明可读的本地 Markdown 长期记忆本（`memory/MEMORY.md` 与 `memory/servers/<id>.md`），支持按需调用 LLM 智能整理去重。

---

## 系统架构

```text
dtm-daemon (Rust · Tokio 2-worker · 系统托盘 · Named Pipe / Unix Socket IPC)
  ├── ssh / tunnel / terminal (russh 0.50 会话复用 + 交互式 PTY)
  ├── monitor                 (CPU/内存/磁盘趋势、Docker 分组管控)
  ├── runner                  (本地进程树托管 + 环形日志缓冲)
  ├── db / env                (PG/Redis/Neo4j 只读查库 + .env 联动)
  ├── sync / checkpoint       (Git 式同步 + 云端本机实验快照)
  ├── agent / memory / store  (白名单运维 Agent、SQLite WAL、Markdown 记忆)
  └── secrets                 (原生系统密钥链 keyring)
        ▲
        │ 长度前缀 JSON 帧通信（随机 32 字节 ipc.token 本地鉴权）
        ├──────────────────────────────┐
        ▼                              ▼
dtm-gui (Tauri 2 + React 19)       dtm (轻量命令行 CLI)
```

详细架构与协议设计请参阅 [docs/architecture.md](./docs/architecture.md)。

---

## 快速开始

### 方式一：直接下载预编译版（推荐，免装环境）

前往 [**GitHub Releases**](https://github.com/lm041520/dev-tunnel-manager/releases) 下载 `DevTunnelManager-v0.1.0-windows-x64.zip`，解压后直接双击 `DevTunnelManager.exe` 即可打开使用（会自动静默拉起同目录的 `dtm-daemon.exe` 后台守护进程）。

### 方式二：从源码构建

#### 环境要求
- **Rust** 1.85+（`rustup`）
- **Node.js** 20+ 与 `npm`
- 系统内置 WebView（Windows WebView2 / Linux WebKitGTK / macOS WKWebView）

### 从源码构建

```bash
# 1. 克隆仓库
git clone https://github.com/lm041520/dev-tunnel-manager.git
cd dev-tunnel-manager

# 2. 构建 Rust 后台守护进程与 CLI
cargo build --release -p dtm-daemon -p dtm-cli

# 3. 构建 React 前端与 Tauri 桌面端
cd apps/desktop
npm install
npm run build
cd src-tauri
CARGO_TARGET_DIR=../../../target cargo build --release
```

### 运行

```bash
# 启动无头守护进程（自动驻留系统托盘）
./target/release/dtm-daemon

# 启动桌面 GUI（或直接点击系统托盘图标）
./target/release/dtm-gui

# 使用 CLI 快速控制
./target/release/dtm status
./target/release/dtm up <profile_id> <tunnel_id>
./target/release/dtm down
```

### 配置与数据目录
- 当项目根目录（或可执行文件同级目录）存在 `data/` 时，程序自动启用便携目录模式（`data/config.toml`、`data/state.db`、`data/memory/`、`data/snapshots/`、`data/logs/`）。
- 否则默认使用操作系统标准应用目录（Windows `%APPDATA%\dtm\DevTunnelManager`、macOS `~/Library/Application Support/io.dtm.DevTunnelManager`、Linux `~/.config/devtunnelmanager`）。
- 完整配置项参考 [config.example.toml](./config.example.toml)。

---

## 安全设计
- **配置零明文密码**：数据库密码、私钥口令与 LLM API Key 全部存于原生系统凭据库（Windows 凭据管理器 / macOS Keychain / Linux Secret Service），`config.toml` 仅存逻辑引用名。
- **本地 IPC 鉴权**：守护进程启动时生成随机 32 字节 `ipc.token`，客户端握手必须校验通过。
- **数据库零公网暴露**：推荐所有云端容器仅绑定 `127.0.0.1`，全程通过 SSH 加密隧道访问。
- **白名单 Agent**：不提供任意 Shell 执行能力，L3 高危操作必须弹窗审批并记录审计日志。

---

## 测试

```bash
# 运行 Rust 单元测试
cargo test --workspace

# 前端类型检查与构建
cd apps/desktop && npm run build
```

---

## 参与贡献

欢迎提交 Issue 与 Pull Request，请先阅读 [CONTRIBUTING.md](./CONTRIBUTING.md)。

## 开源协议

基于 [MIT License](./LICENSE) 开源。
