# DevTunnelManager 架构与设计规格

## 1. 项目定位

**DevTunnelManager** 是一款纯 Rust 编写的跨平台轻量化本地开发运维桌面工具，面向“**远端轻量 Docker 中间件底座 + 本地全量开发**”工作流，将以下能力整合为一个低占用工具套件：

1. **SSH 隧道管家与环境切换**：支持 `-L / -R / -D` 三模式转发、跳板机（ProxyJump）、`~/.ssh/config` 导入、合盖唤醒秒级重连、`.env` 云端/本地模式一键切换。
2. **远端服务器与 Docker 看护**：低开销资源采集、内存环形缓冲趋势迷你图（Sparkline）、按需容器级 CPU/内存拆解、隧道联动按需唤醒容器、安全镜像清理与一键开工自检（Preflight Doctor）。
3. **轻量级数据查看与外联联动**：遵循 80/20 原则，内置默认只读的 PostgreSQL / Redis / Neo4j 高频轻量查询与收藏夹，同时支持一键唤起本地专业客户端（自动检查并拉起对应隧道）。
4. **Git 式手动数据同步**：明确方向的手动 Push / Pull、容器内流式传输、覆盖前自动快照与空间统计、失败/取消强制善后清理。
5. **安全受控的内置运维 Agent**：基于统一业务门面注册白名单 Tool，禁裸 Shell，采用 L1 / L2 / L3 分级权限与可插拔审批闸门。
6. **极简 CLI 控制入口**：通过同一套本地 IPC 管道直连后台守护进程，便于脚本与 IDE 终端集成。

---

## 2. 核心架构设计

### 2.1 多进程分离与线程模型

为了将常驻后台内存压低至极简水平（待机目标 < 15 MB），并保证关闭或重启图形界面绝不影响后台隧道与同步任务，采用 **无头守护进程 + 按需 GUI + 极简 CLI** 分离架构：

```text
┌─────────────────────────── dtm-daemon (常驻 ~8-15 MB) ───────────────────────────┐
│  [主线程: OS 事件循环]                                                            │
│    ├── 单实例锁 (Named Mutex / Flock)                                             │
│    ├── 系统托盘 (tray-icon + muda): 悬浮实时摘要 Tooltip / 右键直控隧道 / 开机自启 │
│    ├── 系统电源与网络事件监听 (如 WM_POWERBROADCAST): 休眠唤醒秒级触发快速重连     │
│    └── 响应托盘点击 -> 按需拉起 dtm-gui                                            │
│               ▲                                                                  │
│  [后台线程: Tokio Runtime (worker_threads = 2)]                                   │
│    ├── IpcServer (Windows Named Pipe: \\.\pipe\dev-tunnel-manager / Unix Socket) │
│    │     └── 协议版本握手 (Hello) + 广播 Lagged 自动快照恢复                       │
│    ├── CoreFacade (IPC、CLI 与 Agent 共用的统一业务门面)                           │
│    │     ├── ssh/     (同 Host 复用主 russh 会话 + ProxyJump + known_hosts)       │
│    │     ├── tunnel/  (-L/-R/-D + 端口冲突 + 实时速率/稳定性统计 + 容器联动)      │
│    │     ├── monitor/ (环形趋势缓冲 + 按需容器 stats + 双层探针 + Preflight 自检) │
│    │     ├── env/     (.env 校验、反向导入、云端/本地模式切换与 .env.bak 备份)    │
│    │     ├── db/      (PG / Redis / Neo4j 轻量只读查询与 Snippets)                │
│    │     ├── sync/    (独立 SSH 会话数据同步流水线 + 自动快照 + 失败善后)         │
│    │     └── agent/   (OpenAI 兼容 Tool Calling + ApprovalGate 审批抽象)          │
│    └── SecretStore (keyring) & AuditLogger (audit.jsonl)                         │
└───────────────────────────────────────▲──────────────────────────────────────────┘
                                        │ 共享 dtm-common 帧编解码 (Length-Prefixed JSON)
                    ┌───────────────────┴───────────────────┐
                    ▼                                       ▼
┌──────── dtm-gui (按需拉起，关窗即退出) ────────┐   ┌──────── dtm CLI (极简二进制) ────────┐
│  [主线程: eframe + glow 渲染循环]              │   │  dtm status / up / down / preflight │
│    ├── 仅持有只读状态投影 AppViewState         │   │  短连接模式（不订阅事件广播）        │
│    ├── egui::Painter 极简趋势迷你折线图        │   └─────────────────────────────────────┘
│    ├── 动态加载系统 CJK 字体、亮暗主题、i18n   │
│  [后台线程: 轻量 Tokio IPC Client]             │
│    └── Hello 握手 -> FullSnapshot -> 增量 Event│
└───────────────────────────────────────────────┘
```

### 2.2 Workspace 结构与单向依赖约束

```text
  dtm-daemon ──▶ dtm-core ──▶ dtm-common
                                  ▲
  dtm-gui / dtm-cli ──────────────┘
```

- **`dtm-common`**：共享配置、状态与统计模型、IPC 协议，以及可选 `tokio-codec` 异步帧编解码（供 `daemon` / `gui` / `cli` 三端复用，避免重复实现）。
- **`dtm-core`**：按领域分目录组织全部核心业务逻辑（`ssh/`、`tunnel/`、`monitor/`、`env/`、`db/`、`sync/`、`agent/`），对外通过 `CoreFacade` 与 `ApprovalGate` 抽象解耦 UI 与网络传输。
- **`dtm-daemon`**：组装运行时、单实例锁、系统托盘、电源恢复事件监听、IPC 服务端、桌面通知与优雅退出。
- **`dtm-gui`**：纯 `egui` 视图层，**禁止依赖 `dtm-core`**，禁止直连 SSH/DB 或访问凭据库。
- **`dtm-cli`**：极简命令行客户端，仅依赖 `dtm-common` 与本地 IPC，实现毫秒级启停与状态查询。

---

## 3. 核心子系统设计

### 3.1 SSH 会话复用、三模式转发与秒级自愈
- **流量与故障域隔离**：
  - 同一主机的常规端口转发（`direct-tcpip` / `tcpip-forward`）与低频监控命令（`exec`）复用一条主 `russh::client::Handle`。
  - 重型数据同步（大体积 `pg_dump` / Neo4j dump 流式传输）单独按需建立独立 SSH 会话，用完即关闭，避免大流量打满主会话导致心跳误判或隧道中断。
- **三模式转发与跳板机**：统一支持本地转发（`-L`）、远程转发（`-R`）、动态 SOCKS5（`-D`）以及跳板机（`jump_host_profile_id` / ProxyJump）。
- **认证与配置迁移**：优先支持系统 `ssh-agent`（Windows Named Pipe `\\.\pipe\openssh-ssh-agent` / Pageant / Unix `SSH_AUTH_SOCK`）与私钥文件；首次连接校验并保存 `known_hosts` 指纹；支持一键导入 `~/.ssh/config` 与脱敏配置导入导出。
- **合盖唤醒秒级自愈**：常规 SSH Keepalive + 应用层探针双保险；同时监听操作系统休眠唤醒与网络切换事件，唤醒瞬间立即触发 2s 快速探测与指数退避重连，恢复耗时压缩至 1~2 秒，且重连期间保留本地监听端口。
- **端口冲突与稳定性统计**：启动前通过 `listeners` 检测本地端口冲突并提示占用进程名与 PID；实时统计上下行速率（KB/s）、活跃连接数、本次在线时长（Uptime）、自动重连次数、RTT 均值与抖动。
- **隧道与远端容器省内存联动**：隧道规则可绑定远端容器名；启动隧道或拉起外部工具时若目标容器未运行，可自动（或确认后）执行 `docker start` 并等待探针就绪；高耗内存服务隧道持续空闲达设定时长时轻提示是否停容器释放内存。

### 3.2 IPC 协议健壮性与安全设计
- **本地鉴权与版本握手**：`dtm-daemon` 启动时生成随机 32 字节令牌写入配置目录 `ipc.token`（仅当前用户可读）；客户端首帧必须发送 `Hello { protocol_version, client_kind, auth_token }`，校验通过后方允许后续请求；`ClientKind::Cli` 短连接不订阅事件广播流。
- **全双工读写分离（取消安全）**：每条 IPC 连接拆分为独立读循环、独立写队列协程与并发请求派发任务，避免 `select!` 取消截断帧流及慢请求引起的队头阻塞。
- **背压与状态防漂移**：当 GUI 客户端消费过慢触发广播 `Lagged` 时，服务端下发 `ResyncRequired` 触发全量快照重拉。
- **无状态交互闭环（`pending_prompts`）**：`FullSnapshot` 持久化维护待确认队列（含未知 `known_hosts` 主机指纹确认与 L3 高危审批）；当 GUI 未打开时后台绝不静默放行，而是入队并触发桌面通知，用户打开 GUI 后立即呈现待确认弹窗。
- **配置可靠性与跳板机校验**：`config.toml` 采用写临时文件再 `rename` 的原子替换机制防止断电损坏；跳板机链路在加载与导入时强制执行环路与最大跳数（≤ 4 跳）校验。

### 3.3 远端资源看护、轻量可视化与开工自检
- **低开销采集与趋势迷你图**：单次合并轻量 SSH `exec` 采集 CPU、内存、Swap、磁盘使用率；`daemon` 内存环形缓冲保留最近 10~15 分钟采样点（不落盘 TSDB），GUI 使用 `egui::Painter` 绘制极简 Sparkline。
- **按需容器级资源拆解**：仅当 GUI 处于监控页激活状态（`SetMonitorViewActive(true)`）时低频附带采集 `docker stats --no-stream`，展示各容器 CPU% 与 `MEM Used / Limit` 进度条；关闭监控页或退出 GUI 后立即停止该采集。
- **Docker 管控、限制速览与安全清理**：支持单容器 `start / stop / restart`、查看最后 100 行日志、速览容器 Memory Limit/重启策略/挂载与端口；手动按需查询 `docker system df`，并提供 L3 二次确认的安全清理（仅清理悬空镜像与构建缓存，严禁 `--volumes`）。
- **一键开工自检（Preflight Doctor）**：自动串行执行 `SSH 连通 → 本地端口无冲突 → 远端关联容器 Running → 应用层探针正常 → 本地 .env 匹配`，异常项直接给出修复入口。
- **双层健康探针与 OOM 告警**：区分“隧道通”与“远端服务活”；内存超阈值或容器 `OOMKilled` 时触发带冷却期的系统桌面通知；系统托盘悬浮 Tooltip 实时显示在线隧道数、远端内存占比与 RTT。

### 3.4 轻量查库、外联联动与 `.env` 模式切换
- 默认开启只读安全锁（Read-Only Mode），支持 PostgreSQL / Redis / Neo4j 高频只读查询、结果导出 CSV 与查询收藏夹（Snippets）。
- 一键唤起本地专业客户端（Navicat、Redis 客户端、浏览器打开 Neo4j Browser），唤起前自动检查并拉起对应隧道及关联容器。
- 支持 `.env` 双向校验、反向导入、一键复制连接串，以及云端底座 / 本地 Docker 模式 `.env` 键值一键切换（每次修改前自动备份 `.env.bak`）。

### 3.5 Git 式手动数据同步
- 仅支持明确方向的手动 Pull（云端→本地）与 Push（本地→云端），不做易误覆盖的双向自动同步。
- **容器内执行 + 独立会话流式传输**：PostgreSQL 优先在容器内 `docker exec pg_dump/pg_restore` 流式传输；Neo4j 自动停止目标容器 → dump/load → 自动重启；Redis 默认跳过、按需勾选。
- **安全网**：覆盖前自动在本地 `snapshots/` 保存时间戳备份（滚动保留最近 5 份），支持一键回滚并展示本地快照份数与占用空间；中途失败或取消强制执行善后清理（删除远端临时文件并恢复被停容器）；支持可选定时只读归档备份。

### 3.6 内置轻量运维 Agent 与审批解耦
- 直接基于 `CoreFacade` 注册结构化白名单 Tool，**严禁暴露通用 Shell 执行工具**。
- **可插拔审批闸门（`ApprovalGate`）**：L1（只读）与 L2（调度）直接执行；L3（容器启停、安全清理、写 SQL、清队列、数据同步）通过 `ApprovalGate` 抽象请求人工确认（GUI 走 IPC 弹窗、CLI 走终端确认、测试可 Mock），通过后执行并写入 `logs/audit.jsonl`。
- 发往 LLM 的上下文自动剥离凭据并按行数/字节截断。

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

## 5. 工程约束与设计红线

1. **严禁启用 `wgpu`**：`eframe` 必须显式 `default-features = false` 并仅启用 `glow` 后端。
2. **动态加载系统 CJK 字体**：禁止通过 `include_bytes!` 将大型中文字体打入二进制。
3. **严守前后台解耦**：网络、隧道、监控、同步与 Agent 运行在 `dtm-daemon`，关闭 `dtm-gui` 不得中断后台任务。
4. **凭据零明文**：密码、SSH 私钥口令、LLM API Key 必须通过 `keyring` 托管于系统密钥链。
5. **非目标红线**：不复刻重型 DB IDE、不托管本地业务进程、不内置 PTY 终端模拟器、不做多端云同步、不做落盘时序监控大盘。
