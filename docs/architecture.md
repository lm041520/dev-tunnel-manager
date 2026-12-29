# DevTunnelManager 架构与需求规格说明书

> **文档定位**：通用型轻量级本地开发运维助手（纯 Rust）的完整架构蓝图、功能规格与分阶段开发规范。

---

## 1. 背景与定位

在“**云端轻量底座（Docker 中间件）+ 本地全量开发**”的工作流中，开发者希望本地仅运行 IDE、业务代码与单测，将 PostgreSQL、Redis、Neo4j 等中间件托管在远端轻量服务器上，通过 SSH 端口转发（`127.0.0.1`）实现本地与云端底座的无缝切换。

**DevTunnelManager** 是一款纯 Rust 编写的通用桌面常驻工具，整合：
1. **SSH 隧道管家与环境切换**（支持 `-L / -R / -D`、跳板机、`~/.ssh/config` 导入）
2. **远端服务器资源与 Docker 容器看护**（适配任意规格，尤其友好于低配轻量服务器）
3. **轻量级数据查看 + 重型专业工具一键联动**（80/20 原则）
4. **Git 式手动 Push / Pull 数据同步与自动快照回滚**
5. **受白名单与权限分级约束的轻量内置运维 Agent**
6. **极简 CLI 控制入口**（与 GUI 共用同一套后台 IPC，便于脚本与 IDE 联动）

---

## 2. 核心架构设计

### 2.1 双进程分离与线程模型

```text
┌─────────────────────────── dtm-daemon (常驻 ~8-15 MB) ───────────────────────────┐
│  [主线程: OS 事件循环]                                                            │
│    ├── 单实例锁 (Named Mutex / Flock)                                             │
│    ├── 系统托盘 (tray-icon + muda): 右键直控单条隧道启停 / 一键全断 / 开机自启     │
│    └── 响应托盘点击 -> 按需拉起 dtm-gui                                            │
│               ▲                                                                  │
│  [后台线程: Tokio Runtime (worker_threads = 2)]                                   │
│    ├── IpcServer (Windows Named Pipe: \\.\pipe\dev-tunnel-manager / Unix Socket) │
│    ├── CoreFacade (IPC、CLI 与 Agent 共用的统一业务门面)                           │
│    │     ├── SshSessionPool   (同 Host 复用单条 russh 连接 + ProxyJump + 自愈)    │
│    │     ├── TunnelManager    (-L/-R/-D 转发 + 端口冲突检测 + 流量/RTT + 诊断日志) │
│    │     ├── MonitorScheduler (远端 CPU/内存/Swap/磁盘采集 + Docker + 双层探针)    │
│    │     ├── DbQueryService   (PG / Redis / Neo4j 轻量查询 + 只读锁)               │
│    │     ├── SyncPipeline     (Push/Pull 状态机 + 自动快照 + 失败善后)             │
│    │     └── AgentEngine      (Tool Calling 循环 + L1/L2/L3 权限拦截器)           │
│    └── SecretStore (keyring) & AuditLogger (audit.jsonl)                         │
└───────────────────────────────────────▲──────────────────────────────────────────┘
                                        │ Length-Prefixed JSON (双向流)
                    ┌───────────────────┴───────────────────┐
                    ▼                                       ▼
┌──────── dtm-gui (按需拉起，关窗即退出) ────────┐   ┌──── dtm CLI (可选子命令) ────┐
│  [主线程: eframe + glow 渲染循环]              │   │  dtm up / down / status     │
│    ├── 仅持有只读状态投影 AppViewState         │   │  复用同一 IPC 管道直连 daemon│
│    ├── 动态加载系统 CJK 字体、亮暗主题、i18n   │   └─────────────────────────────┘
│  [后台线程: 轻量 Tokio IPC Client]             │
│    └── 首次连接拉取 FullSnapshot + 订阅 Event  │
└───────────────────────────────────────────────┘
```

### 2.2 Crate 单向依赖约束

```text
  dtm-daemon ──▶ dtm-core ──▶ dtm-common
                                  ▲
  dtm-gui / dtm-cli ──────────────┘
```

- `dtm-common`：纯数据结构（配置、IPC 协议、状态模型、诊断日志、路径规范），不引入 `tokio`/`russh`/`egui`。
- `dtm-core`：全部业务逻辑实现，对外暴露统一的 `CoreFacade`，不引入 UI 依赖。
- `dtm-daemon`：运行时组装、托盘、IPC 服务端、开机自启、系统通知与优雅退出。
- `dtm-gui`：纯 `egui` 视图层，**禁止依赖 `dtm-core`**。

---

## 3. 核心子系统规范

### 3.1 SSH 连接复用、三模式转发与自愈（Phase 1）
- **三模式转发**：统一支持 **本地转发（`-L`）**、**远程转发（`-R`）** 与 **动态 SOCKS5 代理（`-D`）**。
- **跳板机（ProxyJump / `-J`）**：Profile 支持关联前置 `jump_host_profile_id`，通过跳板机通道透明建立目标会话。
- **单 Host 复用单 Session**：同一服务器的端口转发（`direct-tcpip`）与远端监控/Docker 命令（`exec`）共用一条 `russh::client::Handle`。
- **认证与配置迁移**：
  - 优先支持系统 `ssh-agent`（Windows Named Pipe `\\.\pipe\openssh-ssh-agent` / Pageant / Unix `SSH_AUTH_SOCK`）与私钥文件；首次连接校验并保存 `known_hosts` 指纹。
  - 支持一键解析/导入本机 `~/.ssh/config`。
  - 支持脱敏配置导入/导出（TOML/JSON，自动不包含凭据）。
- **测试连接与实时诊断日志**：提供“测试连接”按钮与实时诊断日志面板，明确展示认证失败、指纹变更、端口冲突、超时与重连细节。
- **端口冲突检测与自愈**：绑定本地端口前通过 `listeners` 检测占用进程名与 PID；SSH Keepalive + 应用层探针双保险，断连后保留本地监听器并指数退避重连。
- **快捷外联与桌面集成**：
  - 支持开机自启（Auto-launch at login）。
  - 托盘右键菜单支持直接启停单条隧道、一键全部断开、打开主界面。
  - 服务器卡片提供“打开系统终端 SSH 登录”按钮。
- **极简 CLI 子命令**：支持 `dtm up` / `dtm down` / `dtm status` 通过本地 IPC 管道直接控制 `dtm-daemon`。

### 3.2 远端服务器资源看护与双层探针（Phase 1）
- **低开销资源采集**：通过单次合并 SSH `exec` 采集远端 CPU、内存、Swap、磁盘使用率及 `docker ps` 状态，不给低配服务器增加负担。
- **双层健康检测**：区分“隧道通”与“远端服务活”（PG `SELECT 1`、Redis `PING`、Neo4j 端口/Bolt 探测）。
- **主动告警**：内存超阈值（可配置，如 > 85%）或检测到容器 `OOMKilled` 时，由 `daemon` 触发带冷却期的桌面通知。

### 3.3 轻量查库、外联联动与 `.env` 校验（Phase 2）
- 默认开启只读安全锁（Read-Only Mode），支持 PG / Redis / Neo4j 高频只读查询、导出 CSV 与 Snippets 收藏。
- 一键唤起本地专业客户端（Navicat、Redis 客户端、浏览器打开 Neo4j Browser），唤起前自动检查并拉起对应隧道。
- `.env` 双向校验：支持一键复制连接串、比对本地 `.env` 端口/库名及反向导入配置。

### 3.4 Git 式数据一键同步（Phase 2）
- 手动明确方向（Pull 云端→本地 / Push 本地→云端），不做自动双向同步。
- **容器内执行 + 流式传输**：PG 优先通过 `docker exec pg_dump` 流式传输，避免宿主机版本不一致；Neo4j 自动停目标容器 → dump/load → 自动重启。
- **安全网**：覆盖前自动在本地 `snapshots/` 保存时间戳备份（滚动保留 5 份）；中途失败或取消必须执行善后清理（删除远端临时文件并恢复被停容器）。

### 3.5 内置轻量运维 Agent（Phase 3）
- 直接复用 `CoreFacade` 注册结构化白名单 Tool，**严禁暴露通用 Shell 执行工具**。
- **三层权限分级**：L1（只读直通）、L2（调度直通/轻提示）、L3（高危写/启停/同步：挂起协程，推送 GUI 二次确认弹窗，通过后执行并写 `audit.jsonl`）。
- 上下文发往 LLM 前自动脱敏（剥离密码/密钥）并按行数/字节截断。

### 3.6 界面体验（全局）
- 支持暗色 / 亮色 / 跟随系统主题切换。
- 支持中英双语（`zh-CN` / `en-US`）即时切换。

---

## 4. 本地数据目录布局

遵循操作系统标准应用目录（Windows 为 `%APPDATA%\DevTunnelManager\`）：

```text
DevTunnelManager/
├── config.toml      # Profile、转发规则、UI 偏好、告警阈值、Snippets、外部工具路径（零明文凭据）
├── known_hosts      # SSH 服务器公钥指纹
├── snapshots/       # 同步前自动快照（滚动保留最近 5 份）
└── logs/
    ├── daemon.log   # 脱敏运行日志
    └── audit.jsonl  # L3 高危操作与数据同步审计日志
```

---

## 5. 可参考与复用的开源项目清单

开发各模块时优先参考以下成熟实现，避免重复造轮子：

| 模块 | 参考项目 / Crate | 重点借鉴内容 |
| :--- | :--- | :--- |
| **SSH 核心与认证** | `Eugeny/russh`、`hyqlai/ssh-tunnel` | `direct-tcpip` / `tcpip-forward`、`keyring` 托管、Windows Named Pipe `ssh-agent`、心跳重连 |
| **隧道体验与 `~/.ssh/config`** | `XRSec/TunnelFlow`、`Has-X/Connecty` | `-L/-R/-D` 管理、`~/.ssh/config` 解析、托盘菜单交互、Windows 后台常驻生命周期 |
| **双进程 + `egui` + IPC** | `BioBuch/Rewind`、`amoeba/rust_egui_tarpc_example` | Windows 托盘守护进程 + 关窗退出 `egui` 省内存、异步 IPC 与渲染循环桥接 |
| **`egui` 轻量查库 UI** | `openvclient/openvclient`、`igor-alexandrov/tabletist` | PG/Redis/Docker 多服务面板布局、`egui_extras::TableBuilder` 动态列分页渲染 |
| **底层基础 Crate** | `listeners`、`interprocess`、`tray-icon`、`auto-launch` | 端口占用进程检测、跨平台 Named Pipe/UDS、系统托盘、开机自启 |

---

## 6. 强制开发规范

1. **严禁启用 `wgpu`**：`eframe` 必须显式 `default-features = false` 并仅启用 `glow` 后端。
2. **动态加载系统 CJK 字体**：禁止 `include_bytes!` 嵌入大型中文字体。
3. **严守前后台解耦**：网络、隧道、探测、同步与 Agent 运行在 `dtm-daemon`，关闭 `dtm-gui` 不得中断后台任务。
4. **凭据零明文**：所有密码、私钥口令、API Key 必须通过 `keyring` 托管。
5. **非目标红线**：不复刻重型 DB IDE、不托管本地业务进程、不内置 PTY 终端、不做多端云同步。
