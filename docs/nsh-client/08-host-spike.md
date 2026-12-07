# S0 — 宿主可行性 spike（把 `virlen-core` 链进 nshm）

> **一句话结论**：**技术上成立**。`virlen-core` 未改一行，就在 nsh 进程内跑完了「一轮引擎 → 原生工具执行 → SQLite 落库 → 事件回投 TSX」整条链（145/145 测试通过）。
> **但它证明的是「引擎能进来」，不是「替换已经可行」**：真正的成本在宿主功能面（204 个 `#[tauri::command]` + 68.9k 行 UI + 四块自研缺口），本 spike 没有触及。

## 1. 为什么做这一步

两条路线在成本上不是量级差而是**性质差**：

| 路线 | 定位 | 状态 |
|---|---|---|
| 客端（M0–M7） | 连到**正在运行的**桌面端，走 `virlen-remote` 协议 | 已落地 144 测试；`/nsh` 的全部代码 |
| 宿主（替换 Tauri） | NSH 进程内跑 `virlen-core`，自己拥有会话 / 工具 / 配置 | 未开工；评估 800–1400 人日 |

「替换」路线上最容易翻车、且**翻车就没得救**的一件事，是引擎能不能作为库活在一个**非 Tauri、非 CLI 的宿主进程**里。其余（UI 重写、命令重接）是量的工作，不是可能性的问题。所以先花 3–5 人日钉死这一块。

## 2. 四道判据与实测结果

| # | 判据 | 结果 | 证据 |
|---|---|---|---|
| S1 | `virlen-core` 能作为 path 依赖链进 nshm crate 并构建 | ✅ | `nsh check` exit 0；`cargo check --all-targets` 0 错 0 警告 |
| S2 | rusqlite（bundled SQLite）能在该进程内建库 / 迁移 / 写读 | ✅ | `C:\Users\wei\AppData\Local\Temp\virlen-nsh-spike\virlen.db` 被创建，4 条消息读回 |
| S3 | 原生工具调度能在无 JS 宿主的环境跑 | ✅ | `get_current_time` 返回 `Sunday, 12/06/2026, 02:18:34 PM` |
| S4 | 引擎事件能经 `EventSink` → 线程 → `Callback` 回到 TSX | ✅ | 17 条 `AgentEvent` + 2 条 raw 事件被 TSX 侧收到 |

`nsh test` 输出（一串真实数字，不是示意）：

```
✓ src\dev\core-spike.test.tsx › 引擎在 NSH 进程内跑完一轮：工具执行 + 落库 + 事件回投 (10.0s)
[core-spike] {
  "ok": true,
  "dbPath": "C:\\Users\\wei\\AppData\\Local\\Temp\\virlen-nsh-spike\\virlen.db",
  "messageCount": 4,
  "roles": ["user", "assistant", "tool", "assistant"],
  "toolCalls": 1,
  "toolResultHead": "Sunday, 12/06/2026, 02:18:34 PM",
  "lastAssistantText": "已经拿到时间了。",
  "events": {
    "assistant_message_created": 2, "assistant_message_updated": 8, "stream_end": 1,
    "stream_event": 2, "tool_call": 3, "tool_result_created": 1
  },
  "rawEvents": 2,
  "elapsedMs": 10039
}
✓ 145 tests: 145 passed, 0 failed (30.1s)
```

那 4 条消息就是引擎的真实产物：`user` → `assistant`（带 1 个 toolCall）→ `tool`（工具结果）→ `assistant`（定稿）——**先落库再 emit** 这条纪律在 NSH 进程里同样成立。

### 2.1 唯一被替换的一层

`ScriptedProvider`（`core_spike.rs`，40 行）实现 `Provider` trait：第一轮吐 `ToolUse(get_current_time)`，第二轮吐正文。除此之外——轮次循环、工具分发、SQLite、事件出口——**全部是真路径**。没有 key、没有网络，也就没有把「能不能跑」和「能不能连」混在一起。

### 2.2 宿主侧的接口总量：5 个方法

| trait | 方法 | spike 里的实现 |
|---|---|---|
| `HostEnv` | `resource_candidates()` / `data_dir()` | 20 行 |
| `EventSink` | `emit_agent_event()` / `emit_raw()` | 25 行 |
| `TelemetrySink`（可选） | `emit()` | 未接 |

这印证了评估里那句「`virlen-core` 零 `tauri::`，已用 `HostEnv` / `EventSink` / `TelemetrySink` 抽象宿主」——是**真抽象**，不是口号。

## 3. 量化（决策用）

| 项 | 实测 | 对照 |
|---|---|---|
| 依赖图 | **413 packages**（`cargo check` 首次锁） | nshm 原本约 60 |
| `nsh check`（Rust 构建，增量） | **1m 23s**（首次）→ **0.6s**（缓存命中） | spike 前 0.3s |
| `nsh test`（headless runner 构建） | **2m 07s**（首次） | spike 前 0.4s |
| `nsh test` 全量 | **30.1s**（其中 spike 用例 10.0s） | 之前 4.6s |
| debug 产物 | headless runner **133.2 MB** | — |
| release 产物 | `Virlen.exe` **93.1 MB** / `Virlen.zip` **36.4 MB** | spike 前（M7）59 MB / 24 MB |
| release 构建 | **16m 55s**（413 包的 LTO 链接） | 5m 34s |
| 运行时附带 | `DirectML.dll` **17.7 MB** 进了构建目录、**不进包**（见 §3.1） | 桌面端 release 也有这份 |
| 对照体积 | — | `virlen-app.exe` 92 MB / `virlen-cli.exe` 56 MB |

`elapsedMs = 10039` 需要单独说明：这不是引擎慢，而是**首次冷启动**的合计（自建 tokio runtime + `open_session_db` 的 4 个后台任务：历史迁移 / 孤儿回收 / 附件外置 / 启动修复）。真实宿主应当常驻一个 runtime 并把这几件事放到启动期，而不是每轮建一次。

### 3.1 打包实测（release）：包里没有 `DirectML.dll`

`nsh package --target windows` 跑通（exit 0）。产物里只有 `Virlen.exe` + `nsh/bundle.nshc` + `assets/`，**一个 DLL 都没有**；安装包当时仍未生成（本机没装 Inno Setup 6，只写了 `.iss`）—— 已于 2026-10 补齐并装机手验，见 §8.26。

而 `dumpbin /dependents` 显示 exe 的**静态导入表**里有 `DirectML.dll`（同段还有 `MSVCP140.dll`、`d3d12.dll`；输出只有一段 `Image has the following dependencies`，没有 delay-load 段，所以不是「调用时才找」）：

| 位置 | 文件 | 版本 / 体积 |
|---|---|---|
| 构建目录 `.nsh/rust/target/runner/` | ort 拷来的 `DirectML.dll` | **1.15.4 · 17.67 MB** |
| `.nsh/out/Virlen/`（打包产物） | — | **不存在** |
| `C:\Windows\System32` | 系统自带 `DirectML.dll` | **1.0.200713 · 1.2 MB** |

冒烟：打包后的 exe 能启动（实测 5s 存活、写了 `%APPDATA%\cn.virlen.remote\logs\app.log`），靠的是**系统那份 1.0**把导入填上 —— 也就是说视觉 / OCR 那条 DirectML EP 跑在 1.0 上，而不是 ort 配套的 1.15.4，能不能成**未验**。系统没有这个 DLL 的机器（Win10 1903 之前）会**直接启动失败**；`MSVCP140.dll` 同理依赖 VC++ 运行时，nsh 也不带。

结论：**core 把「原生运行时文件分发」变成了宿主自己的待办**，且随包带 17.7 MB。`nsh build/package --help` 没有「附带额外文件」的开关（`build` 只说 “gather the files **they ship**”，crate 级声明方式待查）。两条对策：

1. 找到 / 用上 nsh 的随包文件机制，把 `DirectML.dll` 一起发；
2. 在 nsh 这条构建上关掉 `directml` 走 CPU EP —— 去掉这条硬依赖与 17.7 MB，代价是视觉 / OCR 变慢（`quasivision` 现在把 `ort` 的 `directml` 写死了，得它先支持）。

## 4. 六个坑（都已复现 + 定位）

### 4.1 跨 workspace 的 path 依赖是允许的，但要看它的 `[lints]`

`nsh/ext/virlen-nsh-native` 自带空 `[workspace]`，而 `virlen-core` 属于 `src-tauri` 的 workspace。cargo **允许**按路径引用别的 workspace 成员，并按它自己的 workspace 根解析 `[lints] workspace = true`。
写法就是一行：`virlen-core = { path = "../../../src-tauri/virlen-core" }`。

### 4.2 ⚠️ nsh 会生成 shim workspace，并**重新解析整张图**（最坑的一条）

`nsh` 不是直接 `cargo build` 我们的 crate，而是生成 `.nsh/rust`（成员：`windows-app` / `android` / `test` / `describe` …），再由其中的 shim 包 path 依赖我们的 crate。**我们的 `Cargo.lock` 在这里完全不生效**——shim 有自己的 `Cargo.lock`，且会挑最新版本。

后果（实测两次）：
1. shim 旧锁把 `allocator-api2` 钉在 `0.2.22`，而 `oxc_allocator 0.116` 要求 `=0.2.21` → 解析阶段直接失败，报错只指向 shim，看不出是我们的 crate 引起的；
2. 清掉锁重新解析后，`ort` 解到 **rc.15**，`oar-ocr-core 0.6.3` 的 `Session::builder()` 少一个参数 → core 编译失败。

修法（写在**我们自己的** `Cargo.toml` 里，`.nsh/` 是生成物不能改）：把关键传递依赖钉成精确版本，**作为本 crate 的直接依赖**（可选依赖 + 挂在 `core-spike` feature 下）。现在钉了 4 个：`ort = "=2.0.0-rc.12"`、`office_oxide = "=0.1.13"`、`allocator-api2 = "=0.2.21"`、`quasivision = "=0.2.1"`。

⚠️ 这条是**长期成本**：core 的 51 个直接依赖里，有 **21 个**在本次第二步解析时拿到的版本与 `src-tauri/Cargo.lock` 不同。0.x 的 patch 版本会改 API（`office_oxide` 0.1.13→0.1.17 就把 `pic.data` 从 `Vec<u8>` 改成了 `Arc<[u8]>`）。也就是说：**core 目前只在它自己的锁文件下可复现**；第二个构建图要么钉一串版本，要么把这些依赖也纳入统一发版管理。

### 4.3 `nsh_core::Runtime` 不是 tokio

`peer::rt()` 返回的是 nsh 自己的 `Runtime` 抽象，`block_on` 只接受 `Pin<Box<dyn Future<Output = ()>>>`（无返回值）。跑引擎要自己建 `tokio::runtime::Builder::new_multi_thread()`——这也正是真实宿主该做的事（引擎在自己的线程上，别占 NSH 引擎线程）。

### 4.4 `Callback` 不能跨线程：channel + **哨兵**，别指望 sender 掉光

事件出口必须走「worker 线程 → `mpsc` → NSH 引擎线程 → `Callback::post`」（与 probe.rs 同形）。退出条件不要用「所有 sender 掉光」——引擎可能在后台任务里留着 `Arc<dyn EventSink>`，那样会静默挂住；用一条哨兵行显式收尾。

### 4.5 `#[args(..)]` 只能标 `Callback` 参数

`pub fn new(#[args(dataDir)] data_dir: String)` 直接编译失败（`NamedArgs` 不为 `String` 实现）。普通参数不用标，TS 侧自动 camelCase（`data_dir` → `dataDir`）。

### 4.6 无头 runner 只授予 `process.dataDir`

`nsh test` 里 `process.dataDir` 是 `null`，此时 TS 侧写任何路径都被 `capabilities.fs.write` 拒（`filesystem write of './spike-data' is not granted`）。spike 的绕法：**目录与库都由 Rust 侧建**（`std::env::temp_dir()`），TS 只传空串。
顺带一条（已查代码，未在打包环境验）：M2 的 `state/persist.ts` 走 `fs/promises` 写 `process.dataDir`，`writeJson` **不吞异常**——写不进去会抛，不会静默退化成内存 Map。但写入只发生在首次连接（`loadIdentity` / `saveDevices`），所以要判定只需真机配对一次：连上后看打包数据根（`%APPDATA%\cn.virlen.remote`）里是否出现 `nsh-identity.json`。`nsh test` 里 `dataDir` 恒为 `null`、走内存分支，属预期。

## 5. 宿主还缺什么（这才是替换路线的成本所在）

| 缺口 | 说明 | 量级 |
|---|---|---|
| **204 个 `#[tauri::command]`** | 每个都要有 nsh 侧的对应物（直调 API 或命令）。引擎相关的那部分（agent / session / interaction）本 spike 已证明可直调，非引擎的（窗口 / 托盘 / 终端 / 文件 / git / MCP 管理 …）要逐个重写 | 大 |
| **68.9k 行 UI / 2,334 个 class** | 逐屏重写；`/nsh` 现有的 6 屏只能覆盖「对话 + 审批」 | 大 |
| 资源与模型分发 | core 的 `compile_time_resource_root()` 指向 `src-tauri/resources`（开发期有效）。打包后要指向 nsh 的 resource 目录，并随包带 `resources/quasivision_models`、`deepseek_tokenizer`、`DirectML.dll` | 小但必须做 |
| 三块自研缺口（终端 / 3D / PDF / TS 语言服务） | 与 M1–M7 无关，替换路线独有 | 165–330 人日（评估 §3.2） |
| 交互回执 | `AgentBridgeState::pending_interactions` 现在等的是 JS 桥；宿主形态下要直接接本机卡片 UI（M6 那套可以复用） | 小 |
| 配置 / Provider / MCP / hooks | core 已有实现，宿主负责读写与 UI | 中 |

## 6. 结论与建议

**可行性结论**：引擎这一层**不是**风险项了。`virlen-core` 一行未改就能跑在 nsh 进程里，宿主适配面只有 5 个方法。

**但新暴露了一个分发口径**：release 包 59 MB → **93 MB**、链接 5m34s → **16m55s**，且 `DirectML.dll` 这种原生运行时文件**不在包里**（§3.1）。这不该拖到最后——它决定「关掉 directml 走 CPU」还是「补一套随包文件机制」，第 1 步就要定。

**建议的推进顺序**（若决定走替换）：

1. **先把「引擎 + 会话」做成宿主形态的最小闭环**（本轮 spike 已把地基打完）：常驻 runtime、启动期建库、把 M4/M6 的界面接回本机 `EventSink` / `pending_interactions`。可验收：本机发一条消息，真实模型回复能落库并上屏。
2. **再啃命令面**：204 个 command 按「引擎 / 会话 / 文件 / 终端 / 窗口 / 管理」分组，先做前两组。
3. **最后才是 UI 与三块自研缺口**——它们的成本是可估的，不构成方向性风险。

**不建议**：现在就宣布「改做替换」。第 2、3 步的体量仍是数百人日，且会与一期客端的维护抢同一批人；`/nsh` 现有的 6 屏与 `domain/state/ui` 那 7k 行在替换路线里可以复用（`MessageGrid`/行拼装/delta/审批卡），但 `shared/transport` + `ext` 的链路层（≈1.5k 行）会整段作废。

## 7. 本次实验的落地物（都在 `core-spike` feature 下）

| 文件 | 内容 |
|---|---|
| `nsh/ext/virlen-nsh-native/src/core_spike.rs` | `SpikeHost` / `ChanSink` / `ScriptedProvider` / `CoreSpike` 类（一次完整轮次） |
| `nsh/ext/virlen-nsh-native/Cargo.toml` | `core-spike` feature + `virlen-core` path 依赖 + 4 个版本钉 |
| `nsh/src/dev/core-spike.test.tsx` | 验收用例（断言角色顺序、工具结果、事件条数） |

## 8. 第 1 步落地：本机模式（2026-10）

§6 建议的第 1 步（「引擎 + 会话的最小闭环」）已落地。`/nsh` 现在有两条路，互不影响：

| 路线 | 入口 | 数据源 |
|---|---|---|
| **本机模式** | **首页**（一开就是对话）；配对页的「本机模式」也能回 | 本机 Rust 引擎直落的 `<dataDir>/virlen.db` |
| 客端（M0–M7） | 本机模式侧栏底部「连接电脑」 | 远端电脑，走 `virlen-remote` |

### 8.1 落地物

| 文件 | 内容 |
|---|---|
| `nsh/ext/virlen-nsh-native/src/host.rs`（~900 行） | 常驻宿主：一个 `tokio` runtime（2 worker）+ `open_session_db` 一次 + `AgentEngine` 一次；对外类 `HostEngine` |
| `nsh/src/state/host.ts` | `HostStore`：会话 / 消息 / 审批卡 / `working`；事件按 `sessionId` 过滤，`run-end` 后以库为权威重拉 |
| `nsh/src/domain/host-messages.ts` | 引擎 `Message` → 客端 `MessageDTO`（**复用 M4 的行模型**，判据不抄第二份） |
| `nsh/src/screens/host/` | 本机模式四屏：`index.tsx`（骨架 + 审批条 + 提示条）/ `sidebar.tsx`（会话）/ `messages.tsx`（气泡与工具卡）/ `composer.tsx`（输入区）/ `model-panel.tsx`（§8.7） |
| `nsh/src/state/host.test.ts` | 2 例：闭环（发一条 → 工具 → 正文 → 重开仍在）/ 两个新会话各自独立 |

`HostEngine` 的对外面（TS 声明由 nsh 生成）：

```ts
open(): Promise<string>          // { ok, dbPath, demo, workspace, providerName, model }
sessions(): Promise<string>      // { ok, sessions: [...] }
openSession(id?: string | null): Promise<string>   // { ok, session, messages, working, demo }
send(id: string, text: string): Promise<string>
cancel(id: string): string
answer(requestId: string, value: string): Promise<string>
importSettings(sourceDir?: string | null): Promise<string>   // 从桌面端数据根导入配置（见 §8.6）
models(): Promise<string>        // Provider / 模型清单（不含密钥，见 §8.7）
useModel(providerId: string, modelId: string): Promise<string>   // 换**端级默认**模型（§8.7）
setSessionModel(sessionId: string, providerId: string, modelId: string): Promise<string>  // 换会话模型（§8.10）
setSessionEffort(sessionId: string, effort: string): Promise<string>  // 会话级推理强度（"" = 默认，§8.10）
providerCatalog(): string        // 新建 Provider 的目录：协议白名单 + 模板（§8.9）
providers(): Promise<string>     // 编辑用的清单（密钥只给 keyHint 掩码，§8.9）
saveProvider(provider: string): Promise<string>     // 加 / 改一家（apiKey 传 null = 不修改，§8.9）
deleteProvider(providerId: string): Promise<string> // 删一家（§8.9）
fetchModels(config: string): Promise<string>        // 拉这家的模型列表（真出网，§8.9）
verifyProvider(config: string): Promise<string>     // 验一次连接（极小真实请求，§8.9）
onEvent(listener: (line: string) => void): number
removeListener(id: number): void
get ready(): boolean
```

事件行三种 `kind`：`event`（引擎的 `AgentEvent` 原样）、`raw`（含 `agent:user-interaction-request`）、`run-end`（本轮结束，带 `error`）。

### 8.2 设置与 Provider（照 CLI 口径）

| 设置键 | 用途 |
|---|---|
| `providers` / `defaultSelectModel` | 选中的连接与模型；模型名**原样**用 `defaultSelectModel.modelId`，只有它为空才退到该家第一个模型（理由见 §8.6） |
| `defaultWorkspace` | 工作目录；未设 → 用户主目录 → 数据根（CLI 用 cwd，图形应用没有这个上下文） |
| `permissions` / `sandboxMode` / `allowEnvPrompt` / `maxToolRounds` / `maxIterations` / `maxTokens` | 原样下发给 `NativeToolSecurity` 与 `SendMessageOptions` |

- 有可用配置 → `create_native_provider`（openai / anthropic / responses）；
- **没有** → 演示 Provider（一轮 `get_current_time` + 一轮正文，**不出网**），界面顶部必须显示「演示模式」；
- 配了但协议要 JS 桥（gemini） → `FailingProvider` **明确报错**，不静默退化成演示；
- 系统提示词用 core 的 `compose_system_prompt`（基础规范 + 环境 + `AGENTS.md`，超 64KB 不注入）。

### 8.3 与计划的偏差

1. **演示 Provider 进了产品代码**（不是测试替身）：没 key 时也要能看到「引擎→工具→落库→上屏」；带界面提示，且只在 `open` 报 `demo:true` 时启用。
2. **不做分页回补 / 两阶段加载**：本机读库是同步的，窄带那套问题在这里不存在；需要时再按 M4 加。
3. **不消费 delta**：`assistant_message_updated` 带的是**全文**，按 `messageId` 整条替换；`run-end` 后再整窗重拉一次（流式期间的 patch 只当「尽快上屏」）。
4. **审批卡只有允许 / 拒绝**：没有高风险二次确认、暂存、提问多选（那些是客端 M6 的协议面，本机引擎暂只有 `confirm_command_native` 这一种交互）。回执口径照 `parse_approval`：`{"value":"允许"}` 放行，其它一律拒绝。
5. **工具卡的工具名靠反查**：引擎的 `tool` 消息不带工具名，从发起它的 assistant 的 `toolCalls[]` 按 `toolCallId` 反查；查不到就留空（不猜）。
6. **单条工具消息也要画成工具卡**：`buildRows` 只把「连续 ≥ 2 条」合成组，单条会作为**普通行**返回 —— 页面必须按 `role === 'tool'` 再分一次流，否则输出会直接摆在折叠态里（UI 用例第一次就是因此红的，见 §8.5）。

### 8.4 验证

```
node scripts/assert-isolation.mjs   ✓ 通过
nsh check                           exit 0（唯一一条告警是 nsh 自己 describe 二进制的链接器 stdout，非本工程代码）
nsh build                           exit 0（232.6 KB js / 569.2 KB bytecode / 7 assets）
nsh test                            165 tests: 165 passed（14.6s）
  ✓ state/host.test.ts › 发一条 → 引擎跑完（工具 + 正文）→ 落库并上屏（10.1s）
  ✓ state/host.test.ts › 两个新会话各自独立（5ms）
  ✓ state/host.test.ts › 没有选中会话时直接发送 → 先建会话再发（0ms）
  ✓ state/host.test.ts › 发送被拒 → 回 false 并撤掉乐观气泡（0ms）
  ✓ state/host.test.ts › 导入桌面端配置 → 演示模式解除，模型行换成真配置（0ms）
  ✓ state/host.test.ts › 导入失败如实报错，不悄悄抹掉演示模式（0ms）
  ✓ state/host.test.ts › 模型清单只报「有没有密钥」，当前值取引擎的那一对（0ms）
  ✓ state/host.test.ts › 换模型 → 标题行 / 高亮 / 提示都跟着变（0ms）
  ✓ dev/host-harness.test.tsx › 新建会话 → 输入 → 发送 → 工具卡与正文出现
  ✓ dev/host-models-harness.test.tsx › 模型面板 → 点另一个模型 → 标题行与提示条都换掉（207ms）
  ✓ dev/host-shell-harness.test.tsx › 桌面骨架：侧栏两条会话 → 点一下标题与消息都换
  ✓ （cargo test --lib）host::tests 8 例：白名单 / 坏行降级 / 缺文件缺表 / 空表才写 / 空源拒绝 /
    模型名原样 / 清单不带密钥且当前值取实效值 / 换模型的校验
```

UI 用例抓到的真问题：第一版把单条工具调用当成普通消息卡渲染（`buildRows` 单条不成组），
于是`get_current_time` 的输出直接展开在折叠态里 —— 不报错、不告警，只是静默违反
「折叠态不放正文」。修法是页面在普通行里再按 `role === 'tool'` 分流。

### 8.5 仍未验证

1. **真模型**：✅ 已验证（导入桌面端配置后真出网跑完整链，见 §8.6）。
2. **真窗口**：✅ 已跑过 —— `nsh run` 在 125% DPI 下开过一次，标题栏 / 侧栏 / 气泡 / 工具卡 /
   输入区逐块截图核对（见 §8.8）；仍未验的是 macOS / Linux 与深浅色两套截图。
3. **取消与审批**：`cancel()` 走引擎的 `CancellationToken`，审批回执走 `handle_user_interaction_response` —— 两者都只有代码路径，没有 UI 用例（无头环境造不出「跑一半点停止」的稳定时序）。
4. **打包体积**：本机模式让 bundle 从 169 KB 长到 209.7 KB（js），exe 体积不变（Rust 侧同一份 core）。

### 8.6 配置来源：从桌面端导入（2026-10）

**为什么非做不可**：本机库（`<dataDir>/virlen.db`）的 `app_settings` 在整条链上**没有任何写入方** ——
`host.rs` 只读。于是本机模式**永远**停在演示模式：§8.5 第 1 条不是「缺 key」，而是缺**配置入口**。

入口：演示条右侧的「导入桌面端配置」（`testID="host-demo"` 里的 action）。

| 口径 | 做法 |
|---|---|
| 源 | `<平台数据根>/<identifier>/virlen.db`（桌面端那一份）；路径由 core 的 `CliHost::from_env().data_dir()` 给出，identifier 常量不另写一份 |
| 打开方式 | `open_with_flags(SQLITE_OPEN_READ_ONLY)` + `busy_timeout(1.5s)`；**不跑** `open_session_db`（它会建表 / 迁移，那是写） |
| 搬什么 | 20 个白名单键，四组：模型与请求 / 工作目录与安全 / 工具依赖（搜索源、视觉）/ 记忆 —— 每条都在 `IMPORTED_SETTINGS` 的注释里写明消费方 |
| 写哪里 | 本机库同表，`import_if_empty`：**只在空表时写**，不覆盖用户之后在本机的改动 |
| 坏数据 | 单行 JSON 坏了退化成原文（与 `session_db::settings::read_all` 同一口径），不影响其余键 |
| 失败 | 缺文件 / 缺表 / 源里没有可导入项 / 本机已有配置 —— 各一句人话，绝不静默 |
| 生效 | 写入后 `reload_state`：库 / runtime / bridge / 事件通道全部复用，只重算「设置 → Provider → 安全 → 系统提示词」并换新引擎；**有会话在跑时拒绝** |

顺带修掉两处口径错误（都是「真模型一跑就炸」那一类）：

1. **模型名原样下发**。`resolve_provider` 原先要求 `defaultSelectModel.modelId` 在该 Provider 的 `models` 里，
   否则退回第一个模型 —— 而桌面库实测就是反例：列表里只有 `deepseek-flash` / `deepseek-v4-pro`，
   默认选中的却是 `deepseek-v4-flash`。桌面端本来就是把它直接下发的，绕过去只会静默换成另一个模型。
2. **旧会话对齐 Provider**。请求里的模型名取自 `session.model_id`（core `llm_loop.rs`），而演示期建的会话
   `model_id = "demo"`、`provider_config_id` 为空 —— 导入后不对齐就直接拿 `"demo"` 去发请求。`run_turn`
   现在只在对不上（Provider 被删 / 停用 / 演示期建的会话写着 `"demo"`）时回写会话，会话自己记的优先
   —— 会话级选模型在 §8.10 补上。

**真模型实测**（这台机器，桌面端已配 DeepSeek）：

```
[probe] import  {"ok":true,"demo":false,"providerName":"DeepSeek","model":"deepseek-v4-flash",
                 "imported":[16 个键],"source":"C:\\Users\\wei\\AppData\\Roaming\\JianWeichen.virlen\\virlen.db"}
[probe] elapsedMs 11767
[probe] events  {"tool_call":3,"tool_result_created":1,"stream_event":7,
                 "assistant_message_created":2,"assistant_message_updated":15,"tool_progress":1,
                 "stream_end":1,"raw:agent:round-boundary":2}
[probe] roles   ["user","assistant","tool","assistant"]
[probe] models  [null,"deepseek-v4-flash",null,"deepseek-v4-flash"]
[probe] texts   […, "I'll check the current time in Asia/Shanghai.",
                 "Sunday, 12/06/2026, 03:14:42 PM",
                 "现在是 2026 年 6 月 12 日（周日）下午 3 点 14 分 42 秒，时区为 Asia/Shanghai（北京时间）。"]
```

即「真请求 → 流式 → 原生工具真执行 → 逐条落库 → 事件回投 TSX」整链打通，`model` 列也落了真实模型名
（导入 16 个键，白名单 20 个：桌面端没设的那几个键就不会被搬）。

探针是一次性的（会真出网、真读密钥），跑完即删。复现：临时建一个 `*.test.ts` → `new HostEngine(<专用临时目录>)`
→ `open()` → `importSettings(<桌面端数据根>)` → `openSession(null)` → `send(...)` → 等 `kind === 'run-end'`。
注意临时目录要**专用**：`''` 会落到 `host.test.ts` 共用的临时目录，把「演示模式」那条用例弄红。

**仍未做**：二次导入（要清空本机 `app_settings`）· 桌面的 `skipDirs` / 黑名单 / 白名单
（存在 localStorage，读不到）· MCP / hooks / agent 预设 / 搜索源的本机管理界面（配置已搬过来，但没有 UI）。
（会话级选模型与推理强度在 §8.10 落地。）

### 8.7 模型面板：导入之后还能换（2026-10）

§8.6 把配置搬进来之后留了个硬限制：**模型只能在导入那一刻定下来**（导入只写空表一次，再点会明确报
「已有配置」）。而桌面库里通常有好几家、单家几十个模型 —— 于是本机模式只能碰其中一个，换模型就得清表重导。
这一步补上「看得到 + 换得动」。

| 项 | 做法 |
|---|---|
| 清单 | `HostEngine.models()`：`providers[]` 只报 `{id,name,type,enabled,hasKey,models}` —— **不回传密钥**（界面不需要知道它是什么） |
| 当前值 | 回包的 `current` 是**引擎真会拿去发请求**的那一对（`resolve_provider` 的结果），不是设置里 `defaultSelectModel` 的原值：选中的 Provider 被停用时两者不同，界面标错就会让人以为自己在用另一个模型 |
| 切换 | `HostEngine.use_model(providerId, modelId)`：写 `app_settings.defaultSelectModel` → `reload_state`；有会话在跑时拒绝。**只影响新会话**（会话级切换见 §8.10） |
| 校验 | Provider 必须存在且启用、模型名非空（拼错的名字会在下一次请求时变成一条服务端 400，界面上看不出原因） |
| UI | 顶栏「模型」→ 面板覆盖消息区（没有弹出层控件，就在同一屏内切）：按家分组、模型横排换行、当前那个用主按钮高亮、停用 / 没密钥的那家逐个标警告 |

**顺带修掉一个真缺陷**（被新用例直接染红）：`resolve_provider` 的「退回第一家启用的 Provider」
分支原来会把 **`defaultSelectModel` 里的模型名**一起带过去 —— 那是**别家**的模型名，发出去只会 400。
现在的规则是：

- 选中的 Provider 仍启用 → 模型名**原样**用它（桌面端就是这么下发的，允许跨供应商的模型名）；
- 选中的 Provider 不存在 / 被停用 → 退到第一家启用的，模型名取**那一家**的第一个；
- `run_turn` 每轮重新解析连接，但**会话自己记的那一对优先**（§8.10）：回写到会话只是「对不上时的对齐」，
  不再是无条件覆盖 —— 否则换一次端级默认就把所有旧会话悄悄换了模型。

验证：`cargo test --lib` 14 条（新增 `catalog_hides_keys_and_reports_the_effective_current` /
`validate_choice_rejects_unknown_provider_and_empty_model`）；`nsh test` 162 条，含 `state/host.test.ts`
4 条（清单 / 切换 / 切换失败 / 导入 2 条）与 `dev/host-models-harness.test.tsx`（面板画得出来、停用的那家
标明、点一下标题行与提示条都换）。

**仍未做**：二次导入 · Provider 级 `reasoningEffort` 的编辑入口（导入的会生效）·
模型顺序拖拽。
（「改 key / 加 Provider」在 §8.9；会话级选模型 + 推理强度在 §8.10。）

### 8.8 桌面骨架：与 Tauri 客户端同形（2026-10）

用户手验后的第一条意见是「功能上没太大问题，主要是 UI —— 把 nsh 做成和 Tauri 一样的桌面端，
整体保持大部分一致」。这一步**只动界面层**（引擎 / 状态机一行未改），把本机模式从「手机味的单屏 + 返回」
改成桌面端的三段式：

| 位置 | 内容 | 与桌面端的对应 |
|---|---|---|
| 标题栏 | 品牌底 30pt：logo + Virlen + 右侧最小化 / 最大化（最大化时画「还原」）/ 关闭 | `WindowLayout` 的 `.window-top-bar` |
| 左栏 260 | 「新会话」+ 会话行（标题 / 时间 / 工作目录 / 工作中圆点）+ 底部状态与出口 | `ChatSidebar`（简化：无搜索 / 分组 / 右键菜单） |
| 主区工具栏 | 会话标题 + 「模型」 | `.chat-toolbar`（简化：只留模型） |
| 消息流 | 用户右对齐品牌气泡 / 助手左侧灰气泡 / 系统摘要窄卡 / 工具卡（浅黄、折叠可展开） | `message-bubble` 的形状与配色 |
| 输入区 | 带边框圆角容器 + 无底色输入 + 发送/停止 + 一行键位提示 | `.chat-input` |

几条实现口径值得记下来：

1. **窗口标题栏必须自绘**。`Window` 的 `titleBar: { style:'hidden', height: 30 }` 之后系统标题栏不再画，
   右侧三颗按钮就得出 app 提供（`ui/title-bar.tsx`）。不调任何窗口命令：`desktop={{ windowControl }}`
   让一个普通 View **就是**系统按钮（含 Win11 悬停贴靠布局），拖动走 `desktop={{ windowDrag: true }}`
   （双击最大化、拖到屏幕边缘贴靠都由平台处理）。悬停底色走 `hoverStyle`（原生状态样式，不过 JS），
   theme.json 为此加了 `bar-hover` / `bar-close-hover` 两个 token。
   （**2026-12 追记**：B2 对齐桌面端后，最小/最大悬停改用 `primary-hover`，`bar-hover` 已从 `theme.json` 删除；
   悬停旋转也只用 `hoverStyle` 的 `transform` 做到了 —— 见 `docs/nsh-client/ui-parity/07-window-shell.md`。）
2. **默认落点改成首页**。Tauri 一开就是对话，nsh 原来先落在配对页。现在 `page` 初值是 `host`，
   连接电脑 / 诊断收进侧栏底部（诊断页的返回落点跟着入口走）；配对页的「本机模式」按钮反向保留。
3. **欢迎态直接发**。桌面端「没选会话时输入 = 开新对话」。`HostStore.send` 因此在没有当前会话时
   先 `openSession(null)`，并改成回 `Promise<boolean>` —— 失败时输入区把草稿放回输入框（只在用户
   没接着敲新字时，否则会覆盖他刚敲的）。
4. **行模型不抄第二份**。`buildRows` / `toolView` / `systemLabel` 原样复用，只换控件。`List` 的分支
   一律写成反应式条件（`{cond() ? <A/> : null}`）而不在组件体里 `if` 早返回 —— 组件体只跑一次，
   早返回会把单元格的类型冻在第一次拿到的数据上。
5. **窗口尺寸对齐桌面端**：`nsh.json` 1200×800 / 最小 1000×600（原 1100×760 / 380×560）。

刻意留到后面的偏差：

| 偏差 | 原因 |
|---|---|
| 无侧栏拖宽 / 收起 | 要新的状态与命中区，先把形态立起来 |
| 会话列表没有搜索 / 时间分组 / 右键菜单 | 与客端 M3 的列表合并之前不做第二套 |
| 工具栏只有「模型」+「设置」 | 搜索 / 任务 / 服务 / Git / 右侧面板都还没有对应功能；「设置」目前只管 Provider（§8.9） |
| 关闭 = 退出 | Tauri 关了是收进托盘；nsh 没有托盘（P2-10 已补齐，见 §8.25） |
| 消息不折长、无引用条 / 文件条 | 与 §8.3 同一条：一期不做 |

真窗口核对（`nsh run`，125% DPI，1200×800 点）：标题栏品牌底与三颗按钮、侧栏选中态、
用户 / 助手气泡、工具卡折叠与展开、输入区与提示行全部在位。用 `nsh test --target windows` +
`app.screenshot('<png>')` 可把用例里那一屏存成图片（比肉眼手点稳），这次的形状就是靠它核对的。

**一处坐标坑（记下来，别再踩）**：PowerShell 抓窗口截图要先 `SetProcessDpiAwarenessContext(-4)`。
不声明 DPI 感知时 `GetWindowRect` 返回的是**逻辑**坐标（1214×807），拿它去 `PrintWindow` 只能截到真实
窗口（1518×1009 @125%）的左上角一块 —— 看上去就像「输入区与侧栏底部没画出来」，其实是截歪了。

已知告警：启动时 nsh 自己打一条 `windows: Tokens(... is not supported on this platform and is ignored`
（来自 `nsh_core::platform`，自绘标题栏不再需要系统标题栏的那份属性），不影响绘制。

### 8.9 改 key / 加 Provider：脱离桌面端（2026-10）

§8.6 的导入解决了「桌面端已配好」的机器，但没装桌面端的那台**永远停在演示模式** —— 本机库的
`app_settings` 在那之前只有一个写入方（导入）。这一步把写入方补齐：界面里能加一家、改密钥、删一家。

| 动作 | 引擎方法 | 口径 |
|---|---|---|
| 看目录 | `provider_catalog()` | 协议白名单 + 模板**直接读** core 的 `provider_catalog.json`（不另写第二个权威源）；gemini 那类要前端 JS 桥的模板已剔除（headless 没有桥） |
| 看清单 | `providers()` | 字段与桌面端 `ProviderConfig` 同名同层，但**没有 `apiKey`**：只有 `hasKey` + `keyHint`（`…3456`，≤8 位的密钥只给 `…`） |
| 加 / 改 | `save_provider(json)` | `id` 空 = 新增；`apiKey` 传 `null` = **保持原密钥**（界面从来没有原文可回传）；回写的是整份 provider 对象（`createdAt` 不变、`reasoningEffortList` / `reasoningEffort` 原样带过） |
| 删 | `delete_provider(id)` | 默认模型指向它时清空（`resolve_provider` 退回第一家启用的） |
| 拉模型 | `fetch_models(json)` | `list_models()`（core 已有，与桌面端 `listModels()` 同一逻辑）；留空的字段按 `providerId` 从库里取 |
| 验连接 | `verify_provider(json)` | `verify_connection()`：**一次极小的真实请求（计费）**，文案里说明了这一点 |

校验（都在 Rust 侧，fail-closed）：协议必须在白名单；Base URL 必须是非空 http(s)；模型名去空白去重；
**启用中的 Provider 至少要有一个模型**（否则下一次发消息会变成一句看不懂的 400）；`id` 对不上就像「不存在」报错，
不悄悄当成新增。没密钥**不拦**（本地推理服务就是空 key），界面上标「没有密钥」——但 `resolve_provider`
还是会选它，所以下次请求会是 401，而不是静默退回演示模式。

写完之后 `reload_state`（库 / runtime / bridge / 事件通道全部复用），回包用 `summary_full`：
summary + `providers` + `current`，界面刷一次就到位。**首次保存一家会把 `defaultSelectModel` 指过去**
（原来根本没有），这就是「离开演示模式」那一刻；已有的用户手选不受影响。

UI：顶栏「设置」→ Provider 面板（模型面板里也有「配置 Provider」交叉入口；演示条的 action 也改成它，
里面仍有「导入桌面端配置」）。
> **已改，见 §8.31**：不再占主区，Provider 变成设置抽屉的「模型服务」一组；两个交叉入口都直接开抽屉停在那一组。
表单自己成一屏：模板 → 协议 → 名称 / Base URL / 密钥 / 模型（每行一个）→
获取模型列表 / 验证连接 / 保存；删除是两段式（第一次点只把文案换成「再点一次删除」）。

**踩到一个 nsh 的渲染坑（已写进 `provider-panel.tsx` 文件头）**：`{cond() ? <子树/> : null}` 这种绑定
在重算时是**整块重插**、不是 diff 复用。所以把输入框写进一个「函数返回的子树」（`{editor()}`）时，
每敲一个字都会重插一次 → 原生 Input 被换掉 → **只有第一个字符落上**（实测：`自定义` + `abc` = `自定义a`）。
规则：**表单必须是真组件**（`ProviderForm`），且父组件的绑定不能依赖输入自身的 signal
（开关用 `open`，它只在打开 / 保存 / 取消时变）。

验证：

```
node scripts/assert-isolation.mjs   ✓ 零引用
nsh check                           exit 0
nsh build                           exit 0（254.9 KB js / 653.3 KB bytecode / 7 assets；±21 KB 来自本面板）
nsh test                            176 tests: 176 passed（15.0s；原 165，+11）
cargo test --lib（nsh/ext/virlen-nsh-native）  20 passed（+6：key_hint 掩码 / merge 新增与保密钥 /
  输入校验 / drop 清默认 / probe 回退 / 目录剔 gemini）
```

新增 TS 用例：`state/host.test.ts` 4 条（保存成功 / 保存被拒 / 删除 / 拉模型与验证）与
`dev/host-providers-harness.test.tsx`（模板 → 填字段 → 拉模型 → 验证 → 保存 → 演示条消失 →
两段式删除）；`dev/host-harness.test.tsx` 补了「演示条 → Provider 面板 → 真目录里有 DeepSeek 模板」。

真引擎读写另外用一个一次性探针在**专用临时目录**上跑过（已删）：

```
save    { demo:false, providerName:"Local", model:"m1", providers[0]:{ hasKey:true, keyHint:"…3456" } }
reopen  { demo:false, model:"m1" }          // 换一个 HostEngine 实例重开同一数据根 → 配置真落盘
edit    apiKey:null 之后 hasKey 仍为 true、keyHint 不变（改名不丢密钥）
reject  Base URL 不能为空
delete  → providers:[]、demo:true
```

真窗口截图核对（`nsh test --target windows` + `app.screenshot()`）：面板标题 / 提示行 / 模板与协议 chips /
四个字段 / 动作行排版都对，多字符输入在真窗口里也逐字落上；保存后清单行是
`名称 + 当前使用徽章 / openai · 地址 · 2 个模型 · …7890 / 编辑 · 删除`，侧栏底部模型行同步换成
`DeepSeek · m9`，演示条消失。

**截图前必须先 `setViewport(1200, 800)`**：`nsh test --target windows` 开的开发窗口很小（实测 488×1055 点），
在那个宽度下侧栏 260 把主区挤成一窄条，面板文字逐字换行 —— 看上去像布局坏了，其实是窗口太小
（真窗口从 `nsh.json` 来，最小 1000×600）。

**仍未做**：跨供应商模型表的「一键选模型」（现在要自己填或点「获取模型列表」）· 模型顺序拖拽 /
推理强度档位编辑（会话级选强度已做，见 §8.10）· 图片 / 搜索源 / 记忆等其余设置项（那些搬进来了但没有 UI）。

### 8.10 会话级选模型 + 推理强度（2026-10）

§8.7 / §8.9 做的都是**端级**：换一次默认，所有会话都跟着换 —— 而桌面端的模型与强度都是**会话级**的
（`session.providerConfigId/modelId` + `session.params.reasoningEffort`），端级默认只决定新会话。
这一步把口径对齐，顺带修掉「换一次默认就悄悄改写了全部旧会话」这个行为。

| 项 | 做法（与桌面端的对应关系） |
|---|---|
| 连接解析 | `resolve_for_session(settings, providerId, modelId)`：会话记的那对只要那家仍启用且存在就用它；对不上才回退端级默认**并回写会话**（`run_turn`）。桌面端：`session.providerConfigId` 为权威 |
| 切换 | `HostEngine.set_session_model(sessionId, providerId, modelId)` / `set_session_effort(sessionId, effort)`：校验后写**会话那一行**，不影响端级默认与别的会话；该会话在跑时拒绝 |
| 强度候选集 | `effort_options`：设置页勾的 `reasoningEffortList` 为准；没勾过时只有 openai 兼容 / responses 用目录的 `defaultReasoningEffortList` 兜底，其余协议（anthropic 一类）**不显示这个控件** —— 与 `reasoning-effort-slider.tsx` 同一句 |
| 顺序 | 按目录 `reasoningEffortUnion` 排序（顺序即语义：展示与拖动都要单调），不是按勾选顺序 |
| 下发值 | `effective_effort`：会话级 > Provider 默认（`ProviderConfig.reasoningEffort`）；空 = 不传，交给服务端默认 |
| 换家时 | 旧强度不在新家候选集里 → **清掉会话级值**（否则下一次请求带着一个服务端不认识的档位 = 400，界面上看不出原因） |
| UI | 模型面板新增一段「推理强度」：第 0 档「默认」，其余是候选档；「默认」下面把**实际会下发的值**写出来（否则用户以为没生效）。模型按钮的字改成**当前会话**的模型；没会话时面板提示「选中的模型会成为新会话的默认」 |

**一处有意与桌面端不同**：桌面端的滑块把「不在候选集里的历史值」显示成「默认」，但 `resolveReasoningEffort`
仍会把那个原值下发（显示与实际不一致）。本端多一道过滤：会话级值不在候选集里就按「未设置」处理，
回退到 Provider 默认再下发 —— 带一个服务端不认识的档位只能换来 400。

验证：

```
cargo test --lib（nsh/ext/virlen-nsh-native）  23 passed（+3：resolve_for_session / effort_options / effective_effort）
nsh test                            183 tests: 183 passed（原 176，+7）
nsh check / nsh build / isolation   全绿（260.5 KB js / 673.9 KB bytecode）
```

新增 TS 用例：`state/host.test.ts` 3 条（会话级换模型与强度不改端级默认 / 无会话时退化成换默认 /
被拒时报错且不动当前值）与 `dev/host-models-harness.test.tsx` 新增一条（有会话时换模型与强度只改这个会话，
侧栏底部那行端级模型不动）。

真库探针（一次性，跑完即删）：建会话 → 存两家 Provider → `setSessionModel(p2, x1)` → `setSessionEffort(high)`
→ **重开同一会话**仍是 `Local2 · x1 · high`，而 `models().current` 还是第一家的 `m1`；`setSessionEffort("xhigh")`
被拒并列出可选档位 `low / medium / high`。

**仍未做**：强度档位在设置页里勾选（现在只能用 Provider 配置里已有的集合）· 模型顺序拖拽 ·
「新会话默认强度」的单独入口（目前新会话的强度就是 Provider 默认）。

### 8.11 侧栏补齐：搜索 / 时间分组 / 重命名 / 删除（2026-10）

§8.8 的侧栏只做了「新建 + 列表 + 底部出口」，会话一多就不好找，而且**删不掉也改不了名**。这一步把
它补到能用（仍与桌面端保持同形，差异只有右键菜单那一项）。

| 项 | 做法 |
|---|---|
| 搜索 | `domain/session-group.ts::filterSessions`：标题 + 工作目录、大小写不敏感、空查询不过滤。搜不到时说「没有匹配的会话」，不跟「还没有会话」用同一句（两个不同的事实） |
| 时间分组 | `bucketOf` 按**本地日历日**分「今天 / 昨天 / 最近 7 天 / 更早」。不用固定 24h 窗口：那会把「今天凌晨」划进昨天，与桌面端 `toDateString()` 口径不一致 |
| 行模型 | 组标题也是 `List` 的一行（同一个 List 才有统一的回收与滚动）；空组不出现 |
| 重命名 | 主区工具栏下面一条**改名条**（`RenameBar`）+ `HostEngine.rename_session`（`normalize_title`：trim、拒空、字符数 ≤ 200） |
| 删除 | `HostEngine.delete_session`（正在回复的会话拒：引擎那一轮还在往里写，删到一半就是孤儿消息） |
| 删的是当前会话 | `HostStore.deleteSession` 直接把界面清回欢迎态，**不调 `openSession(null)`** —— 那是「新建一条」，用户要的是空页 |

两个刻意的取舍：

1. **改名条放主区顶部，不放行内**。行内输入框同时撞上两个坑：`List` 会回收单元格（输入中行被回收 =
   焦点跑到另一条会话上），而 `{cond() ? <子树/> : null}` 重算是整块重插（每敲一个字就换掉原生 `Input`）。
   改成独立组件 + 父绑定只读 `renaming()`（不读输入自己的 signal），两个问题一起消失。
2. **删除 / 重命名入口在侧栏底部，不是右键菜单**。桌面端是右键菜单，而 nsh 一期没有通用弹出层。
   收在侧栏底部（只在有当前会话时出现）可发现性反而比「隐藏的右键」好；删除仍是**两段确认**。
   （**已改**：`nsh/base` 的 `ContextMenu` 可用之后，四条动作搬到会话行的右键菜单，
   底部只留一颗「会话操作」入口、删除改成确认框 —— 见 §8.30。）

**顺手修了一个真缺陷**：`open_session(id)` 在 `id` 查不到时**静默新建了一条新会话** —— 删除之后
任何残留引用点一下，看上去就是「删除没生效」。现在传了 id 但库里没有 → 报「会话不存在（可能已被删除）」。

验证：

```
cargo test --lib（nsh/ext/virlen-nsh-native）  24 passed（+1：normalize_title 的 trim / 空 / 字数）
nsh test                            191 tests: 191 passed（原 183，+8）
nsh check / nsh build / isolation   全绿（269.1 KB js / 697.7 KB bytecode）
```

新增用例：`domain/session-group.test.ts` 3 条（分档边界 / 组序与空组 / 搜索）、
`state/host.test.ts` 2 条（改名不动 `updatedAt`、删当前会话回欢迎态 + 引擎拒绝时保持原样）、
`dev/host-shell-harness.test.tsx` 2 条（搜索与组标题、改名与两段式删除）。

真库探针（一次性）：改名后 `title` 变了而 `updatedAt` **原封不动**、列表里也是新标题；空标题被拒；
删除后列表少一条；再打开被删的 id → `会话不存在（可能已被删除）`。真窗口截图核对了搜索框、
「今天 / 更早」两个组标题、底部「重命名 · 删除」与模型行。

**仍未做**：会话置顶与归档（库里有 `pinned` / `archived`，界面没入口）·
批量选择与清理。

### 8.12 置顶 / 归档（2026-10）

库里的 `sessions.pinned` / `archived` 一直有列但本端没入口：§8.11 的列表只能按时间排，重要会话会被
新对话冲下去。这一步补上两个标记（两者互相独立）。

| 项 | 做法 |
|---|---|
| 接口 | `HostEngine.update_session_flags(id, pinned?, archived?)`：`null` = 不改动那一项（与 `save_provider` 的 `apiKey: null` 同一约定） |
| 排序 | 置顶的会话在**界面侧**单独成一组排最上（`groupSessions` 遇到 `pinned` 不进时间档）。**不改 `list_sessions` 的 SQL**：那份是 CLI / 桌面端 / NSH 共用，改排序是另一个决定 |
| 归档 | 默认**不显示**（`filterSessions` 先据 `archived` 过滤），侧栏底部出现「显示已归档（N）」开关找回；行上挂一个「已归档」徽章 |
| 不动 `updated_at` | 与 §8.11 的重命名同理：置顶 / 归档都不是对话活动，跟时间无关的标记去改时间分组只会制造意外 |
| 归档当前会话 | 界面回欢迎态：侧栏里已经看不到它，主区如果还接着聊，用户会以为会话丢了 |

验证：

```
nsh test              196 tests: 196 passed（原 191，+5）
nsh check / nsh build / isolation   全绿（272.7 KB js / 709.6 KB bytecode）
cargo test --lib       24 passed（未新增：标记位逻辑太薄，靠真库探针盯）
```

新增用例：`domain/session-group.test.ts` 2 条（置顶单独成组且不按时间、归档默认不出现且可被开关找回）、
`state/host.test.ts` 2 条（置顶不动 `updatedAt` + 归档当前会话回欢迎态 / 被拒时报错且标记不变）、
`dev/host-shell-harness.test.tsx` 1 条（置顶进「置顶」组 → 归档行消失并出现开关 → 开关找回）。

真库探针（一次性）：`pinned` 写入后 `updatedAt` 不变、`sessions()` 回包带 `pinned` / `archived`、
只传 `archived` 时 `pinned` 不被清掉；真窗口截图核对了「置顶」组、置顶小圆点、
底部两行操作（取消置顶 · 归档 / 重命名 · 删除）。（后两行操作已搬进行右键菜单，见 §8.30。）

**仍未做**：批量选择与清理 · 归档会话的自动分类（现在只能手动查找）。

### 8.13 侧栏拖宽 / 收起（2026-10）

§8.8 的骨架把侧栏宽度写死成 `SIDEBAR_WIDTH = 260`：长标题一律省略、正文也换不来全宽。
这一步换成可拖宽 + 可收起，宽度与收起态跨启动保留。

| 项 | 做法 |
|---|---|
| 拖宽 | `nsh/base` 的 `ResizablePanelGroup` + `ResizablePanel`：**拖动由核心逐帧处理**（不回 JS），松手才 `onResize` 一次；范围 180–500、默认 260（与桌面端 `getStoredWidth()` 同一组数，见 `domain/layout.ts`） |
| 收起 | 面板 `visible={false}`，**不是**把宽度拖到 0：收起的格子真不占位置，也不会在边上留一条还能拖的带 |
| 开关 | 主区工具栏最左一颗 `IconButton`（新图标 `ui/icons/panel.svg`）。收起后它仍在——这是唯一能把它叫回来的入口 |
| 落盘 | `state/ui-prefs.ts`：nsh 的 `Storage`（设备级键值，跨启动）里一个键 `host.sidebar`（JSON：`sidebarWidth` / `sidebarCollapsed`）。**不写进 core 的 settings**：那份是 CLI / 桌面端 / NSH 共用的模型与 Provider 配置，把某一端的外观塞进去，别的端下次读到的就是不认识的键 |
| 宽度与收起分开 | 收起不把宽度写成 0：再展开要回到上一次的宽度 |
| 读回时机 | 先按默认值渲染，`loadPrefs()` 到了再换（读存储不该挡住首帧）；越界值由 `clampHostSidebarWidth` 收回 180–500，坏值（`NaN`）回默认 |

侧栏自己不再定宽（`HostSidebar` 的 `width` 参数删掉），那一格由面板给。

验证：

```
nsh test              200 tests: 200 passed（原 196，+4）
nsh check / nsh build / isolation   全绿（277.2 KB js / 739.5 KB bytecode / 8 assets）
cargo test --lib      24 passed（未新增）
```

新增用例：`domain/layout.test.ts` 1 条（夹取：下限 / 上限 / 取整 / `NaN` 回默认）、
`state/ui-prefs.test.ts` 2 条（坏 JSON 与非对象回默认；越界宽度、非数字、`collapsed` 只认 `true`）、
`dev/host-shell-harness.test.tsx` 1 条（预置 `host.sidebar` = 320 + 展开 → 启动就按 320 排 →
点开关后侧栏不再占位置、主区还在、`app.storage()` 里 `sidebarCollapsed: true` → 再点回到 320）。

踩到的两个坑（都写在用例注释里）：

1. **无头引擎默认视口是手机尺寸 390×844**。本机模式是桌面端本身：390 宽下侧栏 260 一占，
   主区只剩 130，工具栏标题被挤成 0 宽、直接从树上消失 —— 三条老用例因此变红。
   修法是在 `open()` 时就给 `width / height` 1200×800（不用 `setViewport`：那会先按手机宽排一次再重排）。
2. **判「侧栏可见」不能用 `shows` / `texts`**：面板 `visible={false}` 时子视图仍在树上（`shows` 恒 `true`），
   `texts()` 还会滞后一帧左右（随机假阳）。可靠判据是 `app.layout('id:host-sidebar') === null`（那一格没排上）。

真窗口（`--target windows`）截图核对了两种形态：按存下来的 320 宽排（侧栏 + 分隔线 + 工具栏那颗开关）
与收起后主区占满、开关还在原位。**拖动过程没有自动化**：`app.drag` 的起点只能是元素中点，
够不到那条 1pt 的带；拖宽这件事本身是 nsh 核心的能力，本端代码只负责 `size` / `onResize` 与落盘。

**仍未做**：收起 / 展开没有键盘快捷键（已在 §8.16 补上）。手柄本身原来只有 1pt 细线，握柄见 §8.17。

### 8.14 输入草稿按会话保存（2026-10）

问题：`HostComposer` 把草稿放在自己的 signal 里，而输入区在整个 `HostScreen` 期间**不卸载** —— 所以在
会话 A 里写了一半、点开会话 B，B 的输入框里躺的是 A 的字；这一下按发送，这段话就发给了 B。
桌面端不是这个行为（`ChatInput` 按 `getSessionInput(sessionId)` 取草稿）。

| 项 | 做法 |
|---|---|
| 存哪 | `HostStore.drafts`（`Record<key, string>` signal）+ `draftFor` / `setDraft`。键 = 会话 id；欢迎页（还没建会话）用 `WELCOME_DRAFT_KEY = ''` —— 会话 id 不会为空串，两者永不撞 |
| 不落盘 | 与桌面端一致：那边也只放内存（重启即丢）。草稿不是需要跨启动的事实，而落盘还要替「删会话 / 新建会话」做清理 |
| 空串即删键 | `setDraft(key, '')` 删掉那一格，不留一堆空键 |
| 删除会话 | `deleteSession` 成功后顺手丢掉它的草稿（列表里已经看不到它，再也不会被填回去） |
| 发送 | 先清**那一格**再发；失败时还原到**当前**那一格（发送可能顺手建了新会话，键已经变了），且用户在此之后又敲了字就不覆盖 |
| 内容高度 | 仍留在组件里（由内容算出来，切会话时按新内容重算） |

验证：

```
nsh test              202 tests: 202 passed（原 200，+2）
nsh check / nsh build / isolation   全绿（278.4 KB js / 741.8 KB bytecode / 8 assets）
cargo test --lib      24 passed（未新增）
```

新增用例：`state/host.test.ts` 1 条（三格互不串 + 空串删键 + 删会话时清草稿）、
`dev/host-shell-harness.test.tsx` 1 条（在会话一敲字 → 切到会话二为空 → 切回一里字还在）。

这条用例顺带钉住了一个前提：**`Input` 是受控的** —— 外部把 `value` 换成另一格草稿时，原生输入框
会跟着换（若它只认第一次的值，切会话就会看到上一个会话的旧字）。

**仍未做**：草稿不带光标位置（桌面端连 `cursorPos` 一起存）· 切走时没有「这边还有草稿」的提示。

### 8.15 消息检索（会话内 / 跨会话，2026-10）

桌面端有 Ctrl+P 的消息检索弹窗（走 `cmd_search_messages` → `SessionRepo::search_messages`）。
本端一直只能靠侧栏搜**会话标题**——「上次在哪个会话里说过这件事」却无从下手。

| 项 | 做法 |
|---|---|
| 后端 | `HostEngine.search_messages(query, sessionId?, role?)`：直接调 core 的 `SessionRepo::search_messages`，**不在这边另写一份 LIKE / FTS 查询**（命中片段怎么截、哪些消息算可见，那是 core 的口径） |
| 一页 40 条 | `SEARCH_LIMIT = 40`（桌面端默认值），不支持翻页：`hasMore` 只做一句提示。边打边查的用法下，翻页交互留到真有需求时 |
| 空关键词 | 不查库，回空表也不算失败（它不是「没命中」，是没检索） |
| 界面 | 工具栏「搜索」→ **主区面板**（不是弹层：nsh 一期没有通用弹出层控件，而结果是一列可点的行） |
| 范围 | 「全部会话 / 当前会话」两颗开关；没有当前会话时后者不出现（搜不了不存在的东西） |
| 触发 | 回车检索。`HostStore.searchMessages` 用**序号**丢弃过期回包，以后改成边打边查也不用改这里 |
| 命中行 | 角色短标 + 「会话标题 · 时间」+ 引擎给的命中片段（两行斶断） |
| 跳转 | 点一行 → 回对话区 + 打开那个会话 + `scrollToIndex({ index, viewPosition: 0.5 })` 居中，并把那一行底色换成 `bg-accent`（高亮留到下次开会话，否则用户不知道落到了哪） |

验证：

```
nsh test              205 tests: 205 passed（原 202，+3）
nsh check / nsh build / isolation   全绿（287.4 KB js / 767.7 KB bytecode / 8 assets）
cargo test --lib      24 passed（未新增：检索逻辑在 core，本端只是转发）
```

新增用例：`state/host.test.ts` 2 条（**真引擎**：发一条再搜自己的正文 → 命中属于那个会话；换个会话搜同一词 → 0 条；空关键词 → 空表且不报错；
以及 `jumpToHit` 打开会话并设目标、换会话时目标被清）、
`dev/host-shell-harness.test.tsx` 1 条（搜到 → 行上有会话标题 → 点一条 → 面板关闭且消息流落在那个会话上）。

真窗口（`--target windows`）截图核对了三态：未输入时空态说「输入关键词后按回车」、命中列表（两种会话各一条）、
以及点击后的跳转（会话二打开，命中那行带高亮底色）。

踩到的三个坑：

1. **工具栏在 390 宽下会把后面的按钮挤出树**。加了「搜索」之后，`host-providers-harness` 的老用例红在
   `id:host-settings showing never happened`——无头默认视口仍是手机尺寸，挤不下的按钮直接从树上消失
   （§8.13 已经是同一类问题的第一次）。现在三个 host harness 的 `open()` 都显式给 `1200×800`。
2. **`copy.ts` 键冲突**：`hostSearchPlaceholder` / `hostSearchEmpty` 已被侧栏的「搜索会话」（§8.11）占用，
   TS 的重复键报错兜住了。改名 `hostSearchInputPlaceholder` / `hostSearchNoHits`（搜会话 ≠ 搜消息）。
3. **检索面板必须单独一个绑定**（与 Provider 面板同理）：它里面有输入框，挤在 `panel()` 那串绑定里的话，
   任何使 `store.current()` 变动的事都会把输入框连同已输入的关键词重插（§8.9）。

**仍未做**：翻页（一页 40，滚动到底不会继续取）· 角色过滤（引擎已支持 `role`，界面只给了范围）·
命中关键词在片段里的高亮（现在整段命中片段一样黑）· 快捷键（桌面端是 Ctrl+P，本端只能点工具栏）。

这四项与后续全部待做的排期、落点、验收与 DoD 已整理成 [S1 后续实现计划](09-next-phases.md)（不要在各处另写一份待办）。

### 8.16 快捷键（`mod+n/p/b/k` + Escape 逐级退，2026-10）

本轮把主区面板从 1 个做到 4 个（对话 / 检索 / 模型 / Provider），但进面板全靠点工具栏 ——
而工具栏在窄窗口会把后面的按钮挤出树（§8.15 坑 1）。快捷键不只为了效率：它是那颗被挤掉的按钮的唯一兑底入口。

键位表在 [`nsh/DESIGN.md`](../../nsh/DESIGN.md) §8（**唯一源**，这里不复制）。落点与判据只说这一轮定的：

| 项 | 做法 |
|---|---|
| 绑在哪 | `HostScreen` 的组件体里一次绑完：它比侧栏与各面板活得久，不会随面板切换反复解绑重绑；绑定随组件卸载自动移除 |
| `when` | 四颗都 `always`（输入框里也生效）。理由见 DESIGN §8：四颗都是非打字键，而 `notEditing` 有个真陷阱 —— 侧栏收起后焦点仍在**已隐藏的搜索框**里（macOS 上按按钮不移焦点），快捷键会一直失效 |
| `mod+k` | 需要把焦点送进侧栏搜索框：`TextField` 新增了 `inputRef` 透传（`Input` 的 `ref` 有 `focus()` / `setSelection()`），搜索框的 ref 由 `HostSidebar` 的 `searchInputRef` 往上传；**收起时先展开再聚焦**（实测同一轮就能聚焦，不必等下一帧） |
| `escape` | **面板开着才绑**（`effect` 按 `panel()` 重绑）：对话区不绑，否则输入法组合期的 Esc（取消选字）会被吃掉。检索面板自己绑一条做逐级退（先清关键词、再关），改名条绑一条做取消 |
| 提示 | ~~输入区下面那行提示多带两颗键~~：它是照桌面端 `.input-hint` 那段**死样式**抄出来的（`src/` 里那条规则零 JSX 引用），B15 已删 |

验证：

```
nsh test              208 tests: 208 passed（原 205，+3）
nsh check / nsh build / isolation   全绿（290.5 KB js / 773.4 KB bytecode / 8 assets）
```

新增用例（`dev/host-shell-harness.test.tsx` 3 条）：输入框里 `mod+b` 也生效且草稿不丢；
`mod+k` 把焦点送进搜索框（用「接着按的键落在哪儿」验，而不是猜焦点）、收起态先展开再聚焦、
`mod+p` 开关面板、`mod+n` 回对话区；`escape` 在检索面板里先清词再关、改名条 Esc 取消且标题不变。

**取到的两条 API 修正**（计划文档里写错的两处，已在 [09 §4](09-next-phases.md) 就地改掉）：
`KeyBindingOptions.when` 只有 `"always" | "notEditing"`（没有 `"editing"`）；测试里的键盘是
`app.keyboard.press("mod+p")`，`app.press(...)` 是**按视图**（选择器），两者不是一回事。

**仍未做**：`escape` 在检索面板里不判输入法组合期（组合中按 Esc 会直接清词）·
没有键位自定义 / 帮助浮层 · 模型 / Provider 面板的 Escape 只做到「关」，没有逐级退（它们没有可清的输入）。

### 8.17 侧栏手柄的握柄（2026-10）

§8.13 落地时只画了 1pt 的 `bg-border` 细线 —— 用户没有理由知道那里能拖。这不是功能缺口，
而是「功能是否被发现」的区别。

| 项 | 做法 |
|---|---|
| 握柄 | `handleThumbClass="bg-muted-foreground rounded-full w-1 h-8 opacity-0 group-hover:opacity-40"`：静止完全透明（常态就是那条线），指针进到分隔带上才显形 |
| hover 判据 | `group` 放在 `handleClass`（指示线）上 → 只有指针真落在那个带上才亮；放到整组上会变成「鼠标在侧栏任意位置都亮」 |
| 为何不用 `renderHandle` | 它的插槽是**内容尺寸**（实测 0.8×24，贴在顶边）：`flex: 1` 撑不开，`position: absolute` 会脱离指示线去对根容器定位（y 变成 18.4，跑到标题栏上面）。框架自带的拇指才是「居中在指示线上」的那个 |
| 量到的事实 | 手柄带 `x=256 / width=8.8 / height=769.6`（热区比 1pt 的线宽得多，不用瞄） |

验证：真窗口（`--target windows`）两张截图 —— 悬停前只有分隔线，悬停后**竖直中点**出现一枚圆头短握柄。

```
nsh test              208 tests: 208 passed（未新增）
nsh check / nsh build / isolation   全绿（290.6 KB js / 773.7 KB bytecode / 8 assets）
```

⚠️ **这一项没有自动化用例，不要写成「用例覆盖」**：握柄是 `handleThumbClass`（class 而非元素），
没有 testID，`app.viewStyle` / `app.layout` 都够不到它；能断言的只有 `label:调整侧栏宽度` 存在，
而那已经由 `handleAccessibilityLabel` 覆盖。

### 8.18 草稿光标（切回会话时光标在原来那里，2026-10）

§8.14 让草稿按会话存了，但只存文字：在 A 的正文中间改了一半、切去 B 再回来，光标落在末尾，
接着打字就打到错的地方。桌面端其实也只存了 `cursorPos` 却从不写回（`session-input-store.ts`），
所以这一项比桌面端多做一步。

| 项 | 做法 |
|---|---|
| 存哪 | `HostStore.drafts` 的值从 `string` 长成 `HostDraft { text, cursor }` —— **两者同一格**，分开存迟早出现「A 的字 + B 的光标」，而那种错只表现为「光标在别处」，很难查。`setDraftCursor` 夹到 `[0, text.length]`；空串即连光标一起删（否则这一格下次有字时会把光标搬到旧位置） |
| 怎么拿到光标 | `TextField` 新增 `onSelectionChange` 透传（`Input` 原生就有）。有选区时只记起点：切回来给一个光标，不还原选区 |
| 怎么放回去 | `InputRef.setSelection(cursor)` **只在切到另一格草稿的那一轮调一次**，然后归原生 |
| 焦点 | 一并送回输入区（`InputRef.focus()`），否则这一项等于没做 —— 见下面第 4 条 |
| 发送失败还原 | `before` 里连 `cursor` 一起记，还原时文字与光标一起放回 |

四条实测出来的事（都花了探针才弄清，别再踩）：

1. ⚠️ **受控选区（`selectedRange`）不能一直喂**。写一个 `value` + `selectedRange` 都从 signal 来的输入框，
   真窗口里连打 `abcdefghij` 得到的是 `acjihgfedb` —— 每帧把（已经落后的）选区回灌给输入框，
   原生刚挪好的光标又被推回去，字就插错位置。命令式只下一次没有这个回路。
2. **`onSelectionChange` 在打字与程序设定时会报，方向键挪光标不报**（真窗口测：打完 8 个字报 `8-8`，
   按三次左箭头仍报 `8-8`，但接着打的字确实插在位置 5）。所以记住的只能是「最后一次上报的位置」；
   纯方向键挪完就切走的话，切回来落在旧位置（已写进 DESIGN §7 偏差）。
3. **无头 runner 的输入框没有光标模型**：方向键 / `home` / `end` 都不动光标，`selectedRange` 不生效，
   `onSelectionChange` 永远报末尾。计划文档里那条「在 A 的第 3 个字处切走、切回后字落在第 3 个字后」
   的 UI 用例**在无头环境写不出来**，别硬凑一个看起来绿的。
4. **点一下普通 View（侧栏的会话行）在真窗口会把焦点从输入框拿走，无头 runner 不会**。
   两条影响：① 不把焦点送回去的话「切回来接着改」不成立（用户还得再点一下输入框，
   而一点就把光标放到了点击处）；② 想把焦点这件事钉进无头用例，必须先显式把焦点送到别处（侧栏搜索框），
   否则用例会在「本来就没丢焦」的情况下也绿。

验证（真窗口 `--target windows`，临时探针跑完即删）：会话一里打 `abcd` → 左移两次 → 打 `z`
（得到 `abzcd`，光标 3）→ 点会话二（直接敲 `q` 得 `q`：**焦点确实回来了**）→ 点回会话一，
不点输入框直接敲 `y` → 得 **`abzycd`**：光标回到了原来那里（没有这一项时是 `abzcdy`）。

```
nsh test              210 tests: 210 passed（原 208，+2：store 光标 1 + UI 焦点 1）
nsh check / nsh build / isolation   全绿（293.1 KB js / 779.6 KB bytecode / 8 assets）
```

新增的两条用例：`state/host.test.ts` 一条（文字与光标同格、越界夹取、清字即清光标、两格互不影响）；
`dev/host-shell-harness.test.tsx` 一条（先把焦点送进侧栏搜索框再点一行换会话，接着敲的键必须落在
**输入区**而不是搜索框里，且切回来接着打的字还落在原来那格草稿上）。去掉 `focus()` 这行，
第二条会红（变异验过）；**光标位置本身无头环境测不了**，只有上面那段真窗口验法。

### 8.19 工具卡的 diff（改了什么，2026-10）

改文件的工具（`edit_file` / `write_file`）展开后原来只摊一份**入参 JSON** —— 里面 `old_string` /
`new_string` 是被转义的 `\n` 长串，「改了哪几行」要用户自己在脑袋里还原。桌面端有真 diff
（Monaco 左右对比），本端这一步只做**能看懂的最小版本**：单栏 unified + 行底两档色。

| 项 | 做法 |
|---|---|
| 算法 | `src/domain/tool-diff.ts` 纯函数：**首尾公共行折叠 + 中间逐行配对**（同一位置相同 → `keep`，不同 → 一删一增）。不做 LCS |
| 为何不做 LCS | 成本（算法 + 结果难解释）不值。代价写在明处：中间插一行又碰上另一处改动时，后面未变的行会被拆成删/增对（见下一条「不做」） |
| 上下文 | 首/尾公共行**照常显示**为 `keep` —— 它们才是看懂改动的上下文（不显示「…省略 N 行」） |
| `write_file` | 整份覆盖，旧内容不在入参里 → 全部按 `add` 画（**不伪造旧内容**） |
| 多段改动 | `edits[]` 每段各一块，各带自己的上下文（拼成一份会伪造中间那些没显示的行） |
| 行号 | 片段内行号（1 起），取「改完之后」那侧（删除行用旧侧）；入参里没有起始行，**不编绝对行号**（块下面有一行说明） |
| 何时不画 | 拿不到 `content` / `edits` 就是 `null` → 回退到入参 JSON（不猜） |
| 展示 | 展开时才画；有 diff 时**不再画入参 JSON**（同一份 old/new 摆两遍只会互相挤，路径与规模已在折叠行）；每块上限 200 行，多的如实说「还有 N 行未显示」 |
| 颜色 | 行底 `bg-diff-add` / `bg-diff-del`（值取桌面 `--diff-new-line-bg` / `--diff-old-line-bg`），文字 `text-success` / `text-destructive`，等宽字体 `ui/tokens.ts::MONO_FONT` |

**数据路径上的两个坑**（都不改共享包）：

1. `MessageDTO.toolArgsFull` **不能反解析**：它是 `JSON.stringify(input, null, 2)`，但超 5000 字符会
   中间省略（`…（中间省略 N 字符）…`）、路径也被缩短过 —— 正好是 `write_file` 大文件那种情形。
2. `MessageDTO` 是 vendored 快照（勿手改）。于是本端在自己那层加了个字段：
   `HostMessageDTO extends MessageDTO { toolInput?: unknown }`（`domain/host-messages.ts`），
   消费方一律走 `toolInputOf(message)` —— 转换只在那一个函数里，行模型与客端照旧只看 `MessageDTO`。

验证：

```
nsh test              221 tests: 221 passed（原 210，+10 纯函数 + 1 UI）
nsh check / nsh build / isolation   全绿（303.7 KB js / 800.1 KB bytecode / 8 assets）
```

- `domain/tool-diff.test.ts` 10 条：纯增 / 纯删 / 中间改 / 无公共前后缀 / 中间插入 / 末尾换行与 CRLF /
  多段 `edits[]` / `write_file` / 不该画的情形一律 `null` / 入参是 JSON 字符串（含坏 JSON 不抛）。
- `dev/host-shell-harness.test.tsx` 1 条：替身引擎的 `edit_file` 卡片展开后，`texts()` 里出现
  `-    let total = 0;` / `+    let mut total = 0;` / `+    retry();`，且**不再出现** `expected_hash`
  （变异验过：把 `diff()` 临时改成 `null`，用例红）。
- 真窗口（`--target windows`）截图核对：行底两档色、等宽对齐、行号列都在，输出块照旧接在下面。

**不做**：不做完整 LCS（中间插行 + 另一处改动会成对显示成删/增，这是有意的取舍）·
不做词级（行内）高亮 · 不折叠中间大段未改动行（只限制每块 200 行）· 不做左右对比 / 点行跳文件
（桌面端那套靠 Monaco，本端一期不引）。

### 8.20 检索三项补齐（翻页 / 角色 / 片段高亮，2026-10）

检索面板原来只有「一页 40 条 + 一句『还有更多』」。P1-4 把三件事补齐：翻页与角色是**数据没打通**
（core 早就支持），高亮是纯前端。按计划**分两个提交**：`eee3d41` 只动 Rust，界面另一次。

| 项 | 做法 |
|---|---|
| 翻页 | `search_messages` 加 `cursor: Option<String>`（上一页回包的 `nextCursor`）与回包 `nextCursor`；本端 `loadMoreSearch()` **追加**而不是替换 |
| 游标为什么要 JSON 字符串 | TS 侧只能给标量（`Option<String>` → `cursor?: string \| null`）。坏游标**报错**、不静默当首页 —— 那只会给出重复结果 |
| 续页用哪份条件 | store 存一份「这批结果的条件」快照（`query` / `sessionId` / `role`）。面板此刻的输入可能已经改了词 |
| 换条件 | 换关键词 / 范围 / 角色都从首页重查：store 直接把游标置空，面板只管调 `searchMessages` |
| 角色 | 四段（全部 / 我 / AI / 工具）。`all` 交给引擎是「不指定」，而 core 的 `role None` **只含 `user` / `assistant`** —— 要工具行必须显式选「工具」 |
| 续页失败 | 只停掉翻页（按钮收起 + 错误条），**不抹掉**已经看到的那些：续页失败不等于这次检索失败 |
| 高亮 | `src/domain/search-highlight.ts` 纯函数切段，命中段是 `<Text>` 的嵌套 span（同一段话），底色 `color('search-hit')` + `fontWeight: 600` |
| 高亮用哪个词 | `store.searchQuery()`（这批结果的生效关键词），不是输入框里的字 —— 边打边查时那一格可能已经换了词，用新词去标旧片段会一处都标不出来 |
| 翻页按钮的文案 | 只说「还有更多命中未显示」：引擎只报「还有 / 没了」，没有总数，**不编数字** |

**框架上的两条实测**（都只表现为「没上色 / 看不见」，不报错）：

1. **span 上的自定义 token 类名不生效**：`<Text class="bg-search-hit">` 在真窗口里不上色，
   同一个类名放在 `<View>` 上是好的；必须写 `style={{ backgroundColor: color('search-hit') }}`
   （`bg-primary` 这类基础色名在 span 上是正常的 —— 所以这不是「span 不支持底色」）。
2. **淡色在 span 上等同看不见**：桌面端 mark 是 `primary` 24% 混合（`#d5d3f9`），13pt 的字上几乎无法辨认。
   `search-hit` 取 40%（亮 `#b8b5f4` / 暗 `#3e3b79`），见 DESIGN §7 偏差 8。
   核对时要把截图**裁出来放大 4 倍**看：整屏缩略 + webp 压缩会把这块吃掉。

验证：

```
cargo test --lib       25 passed（+1：游标解析的空 / 坏 / 正常）
nsh test              233 tests: 233 passed（原 221，+12：高亮纯函数 8 / 状态 2 / UI 1 / Rust 1）
nsh check / build / isolation   全绿
```

- `domain/search-highlight.test.ts` 8 条：中间命中 / 多次命中 / 大小写不敏感 / 首尾不留空段 /
  不重叠（`aaa` 搜 `aa`）/ 关键词 trim / 没命中与空词 / emoji 不劈半。
- `state/host.test.ts` 2 条：翻页（首页不带游标、续页带 JSON 游标且沿用同一条件、没有下一页后连点为空操作、
  换词不带游标）、角色过滤（真引擎：`user` 命中、`assistant` / `tool` 各 0 条）。
- `dev/host-shell-harness.test.tsx` 1 条：第一页两条 + 「加载更多」在位 → 点一下变三条（前两条还在）→ 按钮收起 →
  切「工具」只剩工具那条。

**不做**：不在本端重截片段（`search_snippet_text` 才是口径）· 不做「还有约 N 条」（引擎不给总数）·
不做检索历史和最近关键词。

### 8.21 图片附件（发图 + 历史图显示，2026-10）

计划里标为「唯一要动消息结构的一项」。侦察后发现**真正要改的比预想的少**：图片的「外置」与
「还原」core 已经做好了，本端只补两个缺口（写口、显示通道）。

| 环节 | 谁做 | 位置 |
|---|---|---|
| 选图 | `Picker.pickImages({ multiple, maxDimension: 1600, quality: 0.85 })` → `{ file: File; size }` | `screens/host/composer.tsx` |
| 落盘 | `attach_image(mime, bytes)` → `AttachmentStore::write`（内容寻址）→ `attachment://<sha256>.<ext>` | `host.rs` / core `attachment.rs` |
| 发送 | `send(session, text, attachments)` 把引用拼进 content 的 `image_url` 块 | `host.rs` |
| 落库 | `append_messages` 写前 `externalize_messages(...)`：引用不动，内联 base64 变引用 | core `session_db/sqlite.rs` |
| 交给模型 | 组装请求前 `resolve_messages(...)`：引用还原成 `data:` URL | core `agent/engine.rs` |
| 历史图显示 | `read_attachment(url)` → `data:` URL，前端按附件名缓存 | `host.rs` + `store.attachmentUrls` |

**块形状逐字对齐桌面端**（`src/utils/messageContent.ts::buildUserContent`）：
`[{type:'text',text}, {type:'image_url',image_url:{url,detail:'auto'}}]`；**没图时 content 仍是字符串**，
不是单元素数组 —— 库里那一条的形状桌面端会直接读，形状不一致就是一份读不出来的消息。

**两个坑**

1. **`AttachmentStore` 的写口原本是私有的**（`write_bytes` / `ext_for_mime`）。与其在 nsh 里重写一份
   内容寻址，不如给 core 加一个 pub `write(mime, bytes)`：落盘与 data URL 外置共用同一个
   `write_bytes`，两条路对同一份字节交同一个名字（有单测钉住）。顺手补的 `read_data_url`
   让「界面看到的图」与「引擎看到的图」是同一份编码。
2. **nsh 没有桌面端的 `attachment://` 自定义协议**：库里只存引用，气泡要显示就得由 Rust 读回
   `data:` URL。实测 `data:` 与 `blob:nsh://app/…` 都能直接喂 `<Image>`，capability 不拦这两类 URL
   （只有 `network` 那一类要授权）。

**上限**：界面侧单张 8MB（`MAX_IMAGE_BYTES`），core 外置上限 32MB；超限**报错**而不是静默截掉。

**验证**

```
cargo test --lib（nshm）  26 passed（+1：用户消息的块形状）
cargo test --lib（core） 1334 passed（+2：写读往返与去重 / 拒绝项）
nsh test                 236 tests: 236 passed（原 233，+2 TS + 1 Rust）
```

- `state/host.test.ts` 1 条：真引擎跑完整链路 —— `attachImage`（真字节）→ 待发一条 → `send` 带引用 →
  重开会话后消息里仍是同一个 `attachment://` 引用 → `ensureAttachmentUrl` 读回 `data:image/png;base64,…`。
- `dev/host-shell-harness.test.tsx` 1 条：带图的历史消息在气泡里出真图（占位 → `<Image>`）。
- 真窗口两张截图：`data:` 的历史图（红块 168pt + 正文在下方）、`blob:` 的本地预览。

**不做**：粘贴发图（`Input.onPaste` 能拿到 `File`，但“粘贴即附件”与“粘贴文本”的边界要单独设计）·
普通文件 / 目录上传 · 点击放大与比例还原 · **真 Provider 收图未验**（要真 key + 计费，留给有配置时手验）。

### 8.22 手动压缩（P1-7，2026-10）

计划写的是「`HostEngine.compress(sessionId)` → 二次确认 → 结果提示（压掉几条 / 省多少 tokens）」。
侦察后被改了三处，先把结论放前面：**压完不删消息**、**闸不只是界面的事**、**显示侧有一个原计划漏掉的缺口**。

**一、`compress` 的签名决定界面形状**

`virlen_core::agent::compress::compress(input, cancel)` 只算那条 summary 消息：**不落库、不记账、不切片**。
调用方要按下面这条链补齐（桌面 `cmd_compress_context` 与 CLI `compress_session` 是同一套顺序）：

| # | 步骤 | 本端落点 |
|---|---|---|
| 1 | 读**全量**历史 → `context_tokens` + `window_tokens_from_settings` → 过阈值闸 | `host.rs::compress` |
| 2 | `ai` 模式建 provider（重试次数同聊天；gemini 一类桥接协议得到一条可读的失败） | `HostFactory` + `retry_count_from_map` |
| 3 | **只对这份副本** `resolve_messages`（库里只有 `attachment://` 引用） | `AttachmentStore::resolve_messages` |
| 4 | `engine.begin_compress` 占位拿 `CancellationToken`（同一会话只跑一次） | 引擎已有 |
| 5 | `compress(...)` | core |
| 6 | `append_messages(&[summary])` → `record_compaction(first, last, summary.id)` | `SessionRepo` |
| 7 | `record_usage(kind="compress")` | core `agent::usage` |

**二、计划的三处修正**

| 计划原话 | 事实 |
|---|---|
| 「压掉几条」 | 压缩**不删消息**：只往末尾追加一条 `role:"summary"`，旧消息仍在库里（请求组装时 `slice_messages` 才丢掉它之前的，检索仍查得到）。能报的是 **占用 before→after / 省略字符 / 用时 / 会话消息总数**（CLI 的 `report_line` 就是这套） |
| 「后端不拦，界面自己判」 | 桌面 token 环（`ratio < COMPRESS_MIN_RATIO`）**和** CLI（`should_compress`）都拦 <40%，「还没有用量数据」也拦。所以闸放在 Rust，句子照抄 CLI（同一个用户问同一件事，两处措辞分叉会被读成两个问题） |
| 「加个按钮 + 二次确认」 | 还有**显示侧缺口**：nsh 把 `summary` 当普通系统卡**整段正文铺在列表里**，而正文压缩的产物可达数万字符 —— 不先改成折叠卡，压缩一次就把消息流撑爆 |

另外一条判据修正：`systemLabel()` 靠正文前缀 `[上下文摘要]` 认摘要，而 core 的产物**没有**这个前缀
（`raw` 以 `# Conversation history` 开头，`ai` 是模型自由文本）—— 摘要卡必须按 `role === 'summary'` 认。

**三、本端做法**

| 方法 / 组件 | 职责 |
|---|---|
| `context(sessionId)` | 占用快照：`tokens` / `windowTokens` / `percent` / `canCompress` / `reason` / 默认方式。**数字全由 Rust 算**，面板只展示 |
| `compress(sessionId, mode?)` | `mode` 缺省取设置里的 `contextCompressMode`（与桌面 / CLI 同一个键），设置里也没有时按桌面端 `ai`；显式传了不认识的值**报错**，不静默落回默认 |
| `cancelCompress(sessionId)` | 只置位；**收尾交给 `compress()` 的回包**（两处都报会自相矛盾） |
| 三条闸 | 正在回复时拒（那一轮还在写历史）· 占用 <40% 拒 · 同一会话并发压缩拒（`begin_compress` 是权威兜底） |
| `outcome` 三态 | `done` / `skipped` / `cancelled`。后两者**不是失败**：界面只给一条 notice，不弹错误条 |
| `screens/host/compress-panel.tsx` | 主区第五屏：占用 + 两种方式（标「默认」）+ 不可逆说明 + 压缩中可停止 + 结果行 |
| 摘要卡 | `role:'summary'` → 「上下文已压缩」+ 方式 · 压缩后约 X + **一行预览**；点开才渲染全文（复用工具卡那套展开态） |
| `transferSummary(sessionId, messageId)` | 摘要卡右键「转移到新对话」（B8）：以源会话为模板新建一个，把那条摘要按值拷成首条消息（新 id），**不动源会话**。真引擎在 `host.rs::transfer_summary`：换 id / 换时间 / 置顶与归档不搬，Provider·模型·目录·提示词全沿（见下表） |

结果行长这样（真窗口截图核对）：
`已压缩（AI 摘要）：90k（45%）→ 12.5k（6%），用时 1.2s，摘要调用 3k tok`。
「摘要调用」与「压缩后占用」是**两个口径**（这次花掉的 / 之后每轮的大小），分开写才不会被读成「花了 90k 只省下 8k」。

**四、「转移到新对话」为什么要加一个原生方法**

桌面端这条走的是 `createSession()` + `cmd_replace_session_messages`（前端能建会话、能整表回写）。
nsh 端没有那两个能力，`HostEngine` 里也**没有任何写消息的方法** —— 能碰到消息的只有 `send`（真跑一轮）
与 `compress`（产出摘要）。所以它在 `host.rs` 里是一个新方法，而不是界面层的组合：

| 步骤 | 做法 |
|---|---|
| 取模板 | `repo.get_session(source)` —— 标题 / Provider / 模型 / 系统提示词 / 工作目录 / Agent / 白名单全部照搬 |
| 取摘要 | `repo.get_messages(source)` 里按 id 找 **`role:'summary'`** 那条（找不到就报错，不退化成「随便搬一条」） |
| 换身份 | `transferred_session()`（纯函数，可单测）：新 id / `created_at=updated_at=now` / 消息清空 / 置顶与归档不搬 |
| 落库 | `upsert_session` + `append_messages([拷贝])`；拷贝换新消息 id（跨会话复用 id 会让「按 id 定位」在两条会话里都命中） |

界面侧只有两层：摘要卡的外框包在 `ContextMenu` 里（右键 → 「复制 / 转移到新对话」，左键仍是展开）、
`store.transferSummary()` 拿到新会话后 `openSession()` 切过去并给一条 `已转移到新对话` 的 Toast。

**验证**

```
nsh test              245 tests: 245 passed（原 236，+9：Rust 2 / 摘要投影 3 / 状态 3 / UI 1）
cargo test --lib（core） 1334 passed（本项未改 core）
nsh check / build     全绿（334.4 KB js / 890.9 KB bytecode，原 319.2 / 843.1）
```

- `host.rs` 2 条：压缩方式优先级（显式 > 设置 > `ai`、坏显式值报错、设置里是垃圾值时缺省不炸）·
  闸的三种结论（无用量 / 20% 拦且句子带百分比与两个数 / 40% 放行）。
- `domain/host-messages.test.ts` 3 条：按 `role` 认 summary（不靠前缀）+ `uiData` → 方式与占用（12500 → 12.5k）+ 缺 `uiData` 不编副标题 + 普通 system 消息不带压缩字段。
- `state/host.test.ts` 3 条：占用快照原样搬运（含「不能压」的原句）/ `done` 追加摘要消息且出结果行、`skipped` 只给 notice、真失败才进错误条 / 停止只打到引擎（不自己报「已取消」）。
- `dev/host-shell-harness.test.tsx` 1 条：面板显示「当前占用 45%（90k / 200k）」与两种方式 → 压完结果行 → 回对话区摘要卡**折叠**（第二行不在树上）→ 点开出全文。
- 真窗口四张截图：面板 / 结果行 / 折叠摘要卡 / 展开后全文。

**诚实标注**：`ai` 摘要的**真实模型调用未跑**（要真 key 与计费）；`raw` 与 `ai` 的压缩算法本身是 core 的
（桌面 / CLI 已覆盖），本端只做编排，本轮钉的是「闸 / 三态 / 落库 / 展示」。

顺带一条环境记录：core lib 三次全量跑里有一次 `user_shell::tests::windows_git_bash_executes_commands_if_installed`
失败（单跑通过）、一次进程被 taskkill 结局异常，第三次 **1334 全绿** —— 与上轮同类的并发 flaky，与本项改动无关。

**不做**：自动压缩（阈值触发属于引擎轮次，本端没有 token 环）· 把用户选的压缩方式写回设置（本端没有设置页；只读默认）·
压缩的撤销（桌面也没有）· summary 消息的右键删除 / 消息级菜单（本端没有消息级菜单）。

### 8.23 会话工作目录（P1-8，2026-10）

计划写的是「`sessions.workspace` 列已存在、侧栏行已在显示、`run_turn` 用它做沙盒根；缺的只是「选一个目录」」。
侦察后发现前三条里**最后一条不成立**：`run_turn` 交给引擎的是**端级** `state.security`（沙盒根 = 设置
`defaultWorkspace` → 用户主目录 → 数据根），会话记的 `workspace` 只用来显示与检索。也就是说，
只给用户一个输入框的话，工具仍然在旧目录里跑 —— 这一项是两半：**让目录真的生效**（引擎侧）+
**让用户能填**（界面侧）。

**目录决定三件事**（也正是它不能随时改的原因）：工具的沙盒根（读写 / 搜索 / 相对路径都按它解析）、
系统提示词里那条 `Current working directory`、项目规则 `AGENTS.md` 从哪个目录注入。

**语义：只在会话开始前可改（0 条消息）**，与桌面端 / CLI 同一条口径：

| 来源 | 口径 |
|---|---|
| 桌面端 | 工具栏 `WorkspaceDisplay` 有会话时只**显示** `session.workspace`；能改的是 `chatState.selectedWorkspace`，它只决定**新会话** |
| CLI | `resolve_workspace`：会话记录非空就是唯一答案，与 `--workspace` 不同**直接报错**（「目录在创建时定下、之后不再改变」） |
| 本端 | `workspace_change_block(message_count)`：0 条消息 = 等价于「建会话时选目录」；有消息就拒（面板给一句解释 + 「新建对话」） |

**落点**

| 方法 / 组件 | 职责 |
|---|---|
| `set_workspace(sessionId, workspace)` | `normalize_workspace`（展开 `~` / `%USERPROFILE%` → 必须绝对 → 必须存在且是目录 → canonical 化）→ 0 条消息闸 → 落库 → `session_reply`。**不动 `updated_at`**（与改名同：换目录不是对话活动） |
| `run_turn` | 会话记了目录 → 现建 `security_of(settings, 会话目录, skills_dir, ignore_rules)` 交给引擎；没记才用端级那份。`HostState` 因此多存两份原料（`skills_dir` / `sandbox_ignore_rules`），`security` 仍留作端级兜底 |
| 系统提示词 | 空提示词按**会话目录**生成；换目录时只在「当前提示词仍是旧目录的自动产物」时才重写（`rewritten_system_prompt`）—— 定制过（Agent 带来的）一律不动 |
| `session_view` | 多一个 `workspaceExists`（Rust 现查 `is_dir`）：目录在别处被删时，面板能说一句实话 |
| `screens/host/workspace-panel.tsx` | 主区第六屏：当前目录 / 手填 + 保存 / 「最近用过」/ 已开始则解释 + 「新建对话」 |
| `domain/session-workspace.ts` | 「最近用过」纯函数：取 `sessions()` 的 distinct 目录，按会话顺序去重（分隔符 + 大小写归一），排除当前会话，端级默认单独一项标「默认」，上限 6 |

**为什么是手填**（计划里的口径，复核后不变）：nsh 的文件选择 API（`PickFilesOptions`）只有
`multiple` / `limit` / `filters` / `maxSize`，**没有目录模式**；`nsh/desktop` 也没有目录对话框。
为省一次敲路径引一个原生对话框 crate 不划算。校验全在 Rust，界面只负责填。

**两条取舍**

1. **目录后来被删掉不拦发消息**：与 CLI `resolve_workspace`（「记录值原样使用，不拦住续跑，工具会给出
   可读错误」）同一条。拦在发消息之前，用户会觉得「聊天坏了」；面板上一句「这个目录已经不在了」更准。
2. **换目录不动 `updated_at`**：否则会话在侧栏跳位、时间分组也算错（与 §8.11 改名同一条理由）。

**验证**

```
nsh test                 254 tests: 254 passed（原 245，+9：Rust 3 / 最近目录 3 / 状态 2 / UI 1）
cargo test --lib（nshm） 31 passed（原 28，+3）
nsh check / build        全绿（346.5 KB js / 928.8 KB bytecode，原 334.4 / 890.9）；isolation 通过
cargo test --lib（core） 1334 passed（本项未改 core）
```

- `host.rs` 3 条：归一与校验（空白 / 相对路径 / 不存在 / 是文件 → 各自报错；正常路径 canonical 化）·
  闸（0 条放行；3 条拒且句子带条数与出口）· 提示词重写（自动产物跟着换、空提示词按新目录生成、定制过的不动）。
- `domain/session-workspace.test.ts` 3 条：顺序去重（分隔符 / 大小写归一、当前会话不列）· 默认目录只出现一次并标 `isDefault` · 截断。
- `state/host.test.ts` 2 条：**真引擎** —— 新会话换到端级目录后 `workspaceExists` 为真、相对路径被拒、
  跑完一轮之后再改被拒（「已经开始了」）；替身 —— 回包更新会话视图 + 通知，引擎拒绝时不改会话、只弹错误条。
- `dev/host-shell-harness.test.tsx` 1 条：空会话可改（当前目录 / 最近用过 → 输入 → 保存 → 面板与通知都变）→
  切到有消息的会话只给解释 + 「新建对话」，输入框不在树上。
- 真窗口两张截图：可改态（当前 `E:\code\virlen`，最近用过 `/w`（默认）与 `E:\notes`）、已开始态
  （「6 条消息…之后不能再改」+ 新建对话）。

**未验（明确）**：**真模型下一轮工具调用是不是真的落在新目录**（演示 Provider 只调 `get_current_time`，
不碰文件）。本轮钉住的是「哪一份 security 交给引擎」这条代码路径（`run_turn` 现建 + 单测钉住它的三块输入），
不是沙盒实现本身（core 已覆盖）。有真 key 时手验一次 `write_file` 到新目录即可闭环。

**不做**：目录浏览 / 新建目录（要文件系统读口，本端没有）· 「设为新会话默认」（写 `defaultWorkspace` 属设置写入）·
已有消息的会话换目录（语义上不允许，见上）· 远端工作目录（那是客端能力）。

### 8.24 系统通知（P2-9，2026-10）

计划里写的是「`Notifications` 模块 + `nsh.json` 的 capabilities 里对应项（字段名待核实）」。
侦察后：**API 齐、但 capabilities 这一半不该做**，且「通知真弹」在本机无法证明。

**三条修正**

1. **不写 `capabilities`**。nsh 的语义是「**不写 = 什么都能做；写了就变白名单**」
   （[sandbox-and-capabilities](https://nsh.dev/docs/sandbox-and-capabilities.md)：「An app with
   `capabilities` may do only what it lists」）。本端现在没写，为了一条通知去加一段，就要把
   `network`（客端的 WebSocket / 信令走 TS 侧）等一并列全 —— 写漏一项就是断连。收益为零，风险很高。
2. **无头与开发宿主里通知恒不可用**。实测四个值：

   | 环境 | `permission()` | `show()` |
   |---|---|---|
   | `nsh test`（无头） | `unavailable` | `false` |
   | `nsh test --target windows`（真开发宿主） | `unavailable` | `false` |

   开发宿主不注册 AUMID（与桌面端 `tray/notify.rs` 踩过的是同一条 Windows 规则），所以「通知真的弹了」
   只能在 `nsh package` 之后验证（P2-11）。本轮钉的是「什么条件下发哪一条、内容是什么」。
3. **前台判据只能用 `focusedWindow()`**。`windowState()` 在组件外读不到（真宿主里实测 `null`，
   它要的是 `currentWindow().state()` 那个渲染期句柄）；`focusedWindow()` 文档写明
   「有窗口拿到键盘焦点，否则 `null`」，正好是「本应用在不在前台」。

**语义（与用户确认：B）**：一轮结束（含出错）**与**审批卡到达都提醒。桌面端只有前者
（`tray/notify.rs::decide_remind`），但本端审批卡真的会让一轮卡住等 —— 用户不在时更需要它。

**判据**（`domain/host-notify.ts::shouldNotify`）：**窗口不在前台才弹**。

| 参数 | 桌面端 | 本端 |
|---|---|---|
| `enabled`（设置开关） | `notifyOnComplete`（默认 true） | 无（本端没有设置页）—— 恒开 |
| `viewing`（正看着这条） | 前端判（`currentSessionId === id && document.hasFocus()`） | 不单独判：窗口在前台就已经不打扰 |
| `visible && focused` | 不推 | `focusedWindow() !== null` → 不推 |
| `force_active` | 「强制激活窗口」开着时窗口还在就不推 | 无（没有这个设置项） |

**落点**

| 文件 | 职责 |
|---|---|
| `domain/host-notify.ts` | 纯函数：`shouldNotify` · `runNotificationId` / `approvalNotificationId` / `parseNotificationId` · `previewText`（换行折空格、120 字截断） |
| `screens/host/notifier.ts` | `NotificationSink`（`ensure` / `show` / `close` / `onPress`）+ 系统实现（**吞掉一切失败**）+ `HostNotifier`（id 造法、权限只问一次、审批 id → 会话 id 的对照表） |
| `state/host.ts` | `runEnded` signal + `takeRunEnded()`（**读完即清**：页面重挂不该把旧的一轮再弹一遍）+ `lastAssistantPreview`；`finishRun` 在 `refreshSessions` **之前**取预览（重拉 / 切走就取不到了），且**不管是不是当前会话都记** |
| `screens/host/index.tsx` | 一条 effect 维护 `foreground`（普通变量，**不在通知 effect 里读 `focusedWindow()`**：那是响应式的，窗口一失焦就会把上一轮再弹一遍）· run-end effect · 审批**对账** effect（新增的弹、消失的 `close`）· `notifier.onPress(openSessionById)` |

**口径**

- id：`run:<sessionId>`（同一会话替换同一条，不堆一屏）· `ask:<requestId>`（一条审批一条）。
- 标题 = 会话标题，空则品牌名 `Virlen`；正文 = 最后一条**有正文**的 assistant 前 120 字，空则
  「AI 回复完成 / AI 回复出错」（与桌面端 `lastAssistantPreview` 同口径）。
- 审批正文 = 「等待你确认：<type>」；卡片被回答 / 撤销 → `close` 那一条。
- 点通知 → 打开那个会话（切回对话区）。审批的 id → 会话对照表在通知器里：点下去时那张卡可能已经
  被处理掉，反查 `interactions` 只会得到「认不出来」。

**验证**

```
nsh test                 261 tests: 261 passed（原 254，+7：判据 3 / 通知器 2 / UI 2）
state 用例                  原 32 条里加断言（真引擎一轮结束后 takeRunEnded 给标题/预览/失败，读完即 null）
nsh check / build        全绿（355.1 KB js / 942.1 KB bytecode，原 346.5 / 928.8）；isolation 通过
cargo test --lib（nshm） 31 passed（本项未改 Rust）
```

- `domain/host-notify.test.ts` 3 条：判据（前台不打扰）· id 造与解（坏 id 一律 `null`）· 预览（多行折一行 / 恰好 120 字不截 / 121 字截）。
- `screens/host/notifier.test.ts` 2 条：完成提醒（标题空用品牌名、正文空用文案、权限只问一次、同会话同 id）· 审批提醒（一条一 id、点击找回会话、收掉之后不认、认不出的 id 什么都不做）。
- `dev/host-shell-harness.test.tsx` 2 条：窗口不在前台（无头里 `focusedWindow()` 恒 `null`）时一轮跑完 → `{id:'run:s2', title:'会话二', body:'这一行我改一下。'}`；审批卡到达 → `ask:ask-1`，答「允许」后出现 `close`。替身通知出口写进 app storage，用例用 `app.storage()` 读回。
- 真窗口：`--target windows` 跑完一轮 —— 界面无错误条（`host-error` 不在树上），截图确认对话正常。

**真弹已验（P2-11 装机之后）**：开发宿主恒 `unavailable`，但装好的本端真的投递了 —— Windows 通知历史库
（`wpndatabase.db`）里有 `cn.virlen.remote` 的实体：标题 = 会话标题、正文 = 最后一条 assistant 前 120 字、
`launch = run:<sessionId>`。取证写法与另外两处（AUMID 是运行时注册的、通知设置键）见 §8.26。

**已知边界**

1. **审批只提醒当前会话的那一张**：`applyRaw` 早就不收别的会话的审批（本页只展示当前会话的卡），
   本项不改它。要覆盖「别的会话卡住」得先让审批卡跨会话可见，那是另一件事。
2. **切走到别的会话后跑完，预览是空的**（消息表已经是那一个会话的）→ 正文用文案兜底，不拿别人的正文冒充。
3. **点通知的接线没有 e2e**：harness 没有「真的点一下系统通知」的入口（`Notifications.on` 在无头里也不可用），
   由 `HostNotifier` 单测钉 id → 会话的解析，页面那边只有 `notifier.onPress(openSessionById)` 一行。

**不做**：图标角标（`setBadge`，本端没有跨会话未读概念）· 通知里的动作按钮（nsh 只给 `press`）·
按设置开关（本端没有设置页；桌面端的 `notifyOnComplete` 默认就是 true）· 用户点「停止」时区别对待
（桌面端也不分：取消算一次正常结束）。

### 8.25 托盘与「再次启动」（P2-10，2026-10）

计划里写的是「单实例已有，托盘未核实是否提供，先侦察再定」。侦察后：**托盘有，且真正要定的是关闭语义**。

**API 事实（`.nsh/types/nsh/desktop.d.ts`，nsh 0.8.1）**

| API | 事实 |
|---|---|
| `Tray.set(options \| null)` | `icon?` / `tooltip?` / `title?` / `menu?` / `onClick?`；`null` 移除，一个应用只有一个。**返回 `void`** |
| `Application.on('reopen')` | 后续启动 / Dock 点开：「请应用自己把窗口叫回来」；文档写明 `secondInstance` **之前**必先报 `reopen` |
| `Application.on('secondInstance')` | 带 `{ args, cwd }`，只对「这次启动要干什么」有用 |
| `Application.quit()` | 真退出（有 `quitRequest` 监听也照样退） |
| `<Window closeOnPress={false} onClosePress>` | 关闭键先问应用；`reason` 是 `closeButton` / `shortcut` / `menu` / `taskbar` / `system` |
| `<Window ref>` | 拿到 `WindowRef`（`show` / `focus` / `hide`）；**`currentWindow()` 在渲染期外调用会抛**（实测） |

**语义（与用户确认：B —— 对齐桌面端）**：关闭 = 藏到托盘，进程 / 引擎 / 正在跑的一轮都继续；
托盘菜单「显示主窗口 / 退出」，左键点图标同「显示」；再次启动把窗口叫回来。

| 项 | 桌面端 | 本端 |
|---|---|---|
| 关闭窗口 | 托盘可用 + `closeToTray`（默认 true）→ 隐藏，否则退出 | 托盘设置成功（`isAvailable` 且 `Tray.set` 未抛）→ 隐藏，否则退出 |
| 托盘左键 | 显示主窗口 | 同（`show` + `focus`） |
| 托盘菜单 | 显示 / 状态（禁用）/ 退出 | 显示 / 分隔 / 退出（没有「状态」：本端没有跨会话未读） |
| 再次启动 | 单实例 → 聚焦窗口 | `Application.on('reopen')` → `show` + `focus`（不另接 `secondInstance`） |
| 退出确认 | 有会话在跑时二次确认 | 不做（见下方已知边界） |

**兜底判据**：`closeRequested()` = `trayUp ? hide() : quit()`。`trayUp` = 平台 `isAvailable` 且 `Tray.set` 没抛错。
**为什么不无条件隐藏**：`Tray.set` 没有返回值，「图标真的出现了吗」运行时问不到；托盘失败还隐藏，
用户就只剩任务管理器。残余风险（API 成功但图标没显示）的兜底是再次启动 —— 所以 `reopen` 与关闭语义
必须在同一轮落地。

**落点**

| 文件 | 职责 |
|---|---|
| `desktop/shell.ts`（新） | 三个可注入出口（`TraySink` / `DesktopEvents` / `MainWindowActions`）· 主窗口句柄（`attachMainWindow` / `showMainWindow` / `hideMainWindow`）· `trayOptions()` · `DesktopShell`（起托盘、关闭语义、`reopen`、收尾）· `systemDesktopShell()` |
| `App.tsx` | 模块级 `shell` · `effect(() => shell.start())` · `<Window closeOnPress={false} onClosePress={() => shell.closeRequested()} ref={...}>` |
| `screens/host/index.tsx` | 点通知 → 先 `showMainWindow()` 再开会话（窗口可能正藏在托盘里，否则点了像没反应） |
| `domain/copy.ts` | `trayShow`（显示主窗口）/ `trayQuit`（退出 Virlen） |
| `ui/title-bar.tsx` | 关闭键的注释改成新语义（点击行为仍由平台 `windowControl` 执行，不挂 `onPress`） |

**验证**

```
nsh test                 266 tests: 266 passed（原 261，+5）
nsh check / build        exit 0（358.7 KB js / 947.9 KB bytecode，原 355.1 / 942.1）；isolation 通过
cargo test --lib（nshm） 未跑（本项未改 Rust）
```

- `desktop/shell.test.ts` 4 条：托盘菜单 / 左键图标 / 退出项 · 关闭（托盘在 → 藏；托盘抛错 → 退出）·
  `reopen` 把窗口叫回 · 平台无托盘能力时不设托盘且关闭 = 退出。
- `App.test.tsx` +1（无头 + `platform:'windows'`）：关窗 → `app.quit() === false`、窗口还在；
  `app.reopen()` → `visible === true` 且 `focused === true`。
- 真窗口（`--target windows`）：App.tsx 起来后 `pressClose()` → `state().visible === false`、进程仍在
  （测试继续跑、还能读窗口），截图确认界面无错误条。

**装机后已验（P2-11）**：这两条在安装包里都成立 —— 关闭后主窗口句柄归零而**进程仍在**（同一 pid），
再次启动后**同一 pid / 同一 hwnd 变可见**（`singleInstance` + `reopen` 的真链路）；**托盘图标由用户目视确认存在**。
程序化枚举在本机做不到：窗口截图拍不到通知区，UI Automation 枚举不到 `Shell_TrayWnd` 与溢出区里的按钮，
`Tray.set` 也没有返回值。取证方式见 §8.26。

**已知边界**

1. **托盘没起来（API 抛错）时关闭就是退出** —— 藏起来的窗口无处召回，这是刻意的 fail-closed。
2. **`quitRequest` 不拦**：系统的退出键（Ctrl+Q / Command+Q）直接退出，正在跑的一轮会中断；
   桌面端会先二次确认，本端没有那套弹窗体系，留到有设置页时再说。
3. **`closeOnPress: false` 只拦「用户按关闭」**：`WindowRef.close()`（本端没有调用点）会直接关窗，
   不经过 `closeRequested()`。

**不做**：托盘状态文案 / 未读角标（没有跨会话未读）· 启动时自动隐藏 · 系统菜单与 macOS Dock 菜单 ·
退出前确认（理由见上）。

### 8.26 安装包与装机手验（P2-11，2026-10）

计划只有一行「装 Inno Setup 6 出 `.exe`」。真做下来要定三件事 —— **工具装在哪**、**退出码为什么不等于结果**、
**装完怎么证明通知 / 托盘 / 再次启动真的成立**。

**工具链（全部实测）**

| 事实 | 实测 |
|---|---|
| 本机原本没有 Inno Setup | 注册表与常见路径都没有；winget / choco / scoop 也都没有 |
| `nsh` 怎么找编译器 | `nsh.exe` 里的查找串是 `ISCC.exe`：`PATH` → `ProgramFiles(x86)` / `ProgramFiles` / `LOCALAPPDATA` —— **必须装默认位置** |
| 版本 | 官方页当前 7.1.1，而 `nsh` 写的是 Inno Setup 6 → 取 6.7.4（`innosetup-6.7.4.exe`，10,604,576 B） |
| 可信 | 安装器 Authenticode **Valid**，签名者 `CN=Pyrsys B.V.` |
| 安装 | `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-` → exit 0，落在 `C:\Program Files (x86)\Inno Setup 6\ISCC.exe` |

**`.iss` 的关键字段**（`nsh package` 生成，不手改）：`AppId=cn.virlen.remote` · `AppVersion=0.1.0` ·
`DefaultDirName={autopf}\Virlen` · `PrivilegesRequired=lowest`（per-user，不需要提权）· `MinVersion=10.0.17763` ·
两个快捷方式都带 `AppUserModelID: "cn.virlen.remote"` · 卸载时清 `HKCU\Software\Classes\AppUserModelId\cn.virlen.remote`
与 Run 键。

**产物**（release 构建 9m 7s + 打包 21s）：`Virlen/Virlen.exe` 94.6 MB · `Virlen.zip` 38.8 MB ·
`Virlen-setup.exe` 27.7 MB（**未签名**）。

**装机实测**（per-user，`%LOCALAPPDATA%\Programs\Virlen`）

| 验收项 | 结果 | 取证方式 |
|---|---|---|
| 静默安装 | ✅ exit 0 | 装完列目录 + 开始菜单快捷方式带 AUMID |
| 启动 | ✅ 窗口起来，会话列表 / 欢迎态正常 | 截图 |
| 关闭 = 藏到托盘 | ✅ `WM_CLOSE` 后主窗口句柄归零、**进程仍在**（同一 pid） | `CloseMainWindow()` + 进程表 |
| 再次启动 = 召回 | ✅ **同一 pid、同一 hwnd 变可见** | 快捷方式再启一次 + `IsWindowVisible` |
| 托盘图标真的在 | ✅ **用户目视确认** | 人工（程序化枚举在本机做不到，见 §8.25） |
| 系统通知真的投递 | ✅ Windows 通知历史库有实体 | 见下 |

**通知的硬证据**：把 `%LOCALAPPDATA%\Microsoft\Windows\Notifications\wpndatabase.db`（连同 `-wal` / `-shm`）
复制成只读副本，用 SQLite 联 `Notification` × `NotificationHandler`：

```
NotificationHandler: (277, 'cn.virlen.remote')
Notification: ArrivalTime=134410389313552419
  text: ping
  text: pong 🏓 I'm here and ready. What would you like to do?
  <toast launch="run:sess-e3cf6c4d-e6d3-4cdb-80b9-22213c64f5110">
```

三件事同时对上：标题 = 会话标题 · 正文 = 最后一条 assistant 前 120 字（`previewText`）·
`launch` = `runNotificationId(sessionId)`（点通知切回那个会话就靠它）。另：
`HKCU\Software\Classes\AppUserModelId\cn.virlen.remote` 是**运行时**建出来的（装完前 `Test-Path` 为 False，
之后有 `DisplayName=Virlen` + `CustomActivator={9D69FB4C-…}`）—— 桌面端踩过的「没注册 AUMID 就不弹」
在装好的本端已不成立。§8.24 的「真弹未验」到此关闭。

**坑：PowerShell 的退出码不等于命令结果**

后台服务用 `powershell -Command "… nsh package … *> log"` 跑打包，报 exit 1，而日志里四个 ✓ 全在。
复现结论：**`-Command` 模式下原生命令往 stderr 写 + `*>` 重定向 → shell 退出码 1**（`nsh` 自己的
`$LASTEXITCODE` 是 0；`-File` 模式不复现）。判 nsh / cargo 是否成功，看 ✓ 与产物，别只看退出码。

**未验**：代码签名（无证书，SmartScreen 会拦一次）· 卸载（`unins000.exe` 在，没跑过）·
客端「安装 → 启动即连」（要真信令 + 真设备）。

**不做**：MSIX / 商店包 · 自动更新 · 安装包多语言 · 桌面快捷方式默认勾选（`.iss` 里是 `unchecked`）。

### 8.27 Batch 1（"不出错"那批，2026-10）

上一轮评估把「已实现但是错的 / 每天都会撞到的」列成了一批（审批只认允许拒绝、流式不跟随、思考不显示、
消息动作 / 忙时语义 / 图片查看器缺失）。这一节记它们的落地口径与偏差。

**审批卡：载荷适配，不重写卡片**

- 引擎下发三类：`confirm_command_native`（命令 / 脚本 / 终端内确认共用）、`confirm_mcp_call`、`user_choice`。
  适配（`HostInteraction` → `InteractionDTO`）与回执
  （`InteractionDTO` + 动作 → 引擎 `{__kind,…}`）都收在 `nsh/src/domain/host-interaction.ts`（纯函数，11 例）。
- 卡片本身**没有第二份**：`screens/interactions/*` 被改成依赖结构类型（`InteractionAnswerer` /
  `InteractionCardEntry`），客端与本机模式各自提供数据。高风险折叠 + 勾选 + 二次确认、终端内确认不给暂存、
  空回执不能提交 —— 这些规则仍只有一处实现。
- 分级是**跨实现镜像**（nsh 不引用 `/src`）：`classifyHostApproval` 照 `src/bridge/approval-policy.ts` 的
  判据逐条落地（已知权限表 / 恒高危表 / 未知权限从严）。两边改一边必须同步另一边。
- 回执口径照桌面端那条桥：允许 = `approved`；**拒绝 = `cancelled`**（不是一句「用户拒绝了」的正文 —— 那会被
  当成普通工具输出交给模型）；暂存 = `shelved`；终端内确认 = `{"approved":true,"command":<原文>}`
  （不回正文，引擎就会跑载荷里的旧命令）。
- 系统通知的正文从「引擎类型名」换成卡片的人话标题（`interactionHeadline`）：`等待你确认：执行命令`。

**滚动跟随：交给 `List` 的核心**

原实现有两个错：`tailSignature` 取的是最后一行 key，而消息行 key 就是 message id（流式期间不变）→ **不跟随**；
新消息永无条件 `scrollToEnd` → 上翻看历史会被拽回底部。现在：
`maintainVisibleContentPosition={{ autoscrollToBottomThreshold: 80 }}` 负责「贴底跟、上翻不拽」，
JS 侧只用 `onScroll` 维护一个「是否贴底」判据，决定「回到最新」出不出现。
那颗按钮占一条**恒定高度**（32pt）的空槽：出现 / 消失不改列表视口，否则刚往上滚一点，正在读的那行会被顶走。

**思考过程（`reasoningContent`）**

- 投影在 `HostMessageDTO.reasoning`（取值只走 `reasoningOf`）；`rendersNothing` 也把它算成内容 ——
  否则「只有思考、还没正文」的那几十秒在界面上就是「发了没反应」。
- 气泡里是折叠块：标题行「思考过程 / 正在思考…」+ 行数，折叠态给**最后一行**（流式里它在动）。
- **不做时长**：引擎的 patch 里没有任何时间戳，编一个「思考 12s」就是假数据。

**代码复制 / 消息动作**

- 代码复制 = `TextView` 的内置 `copy` 动作（`codeBlockActions`，复制后自己显示一会儿对勾）；气泡正文、
  工具入参 / 输出、摘要、思考都接了。
- 消息动作走 `TextView` 的右键菜单（`contextMenu` + `onContextMenuSelect`）：内置「复制选中」留着，
  补「复制这条消息」「编辑后重发」。**不在外层套 `Menu.popup`**：那会抢掉 TextView 自己的右键入口
  （选中半句只复制半句是常用动作）。
- 「编辑后重发」只把正文放回输入框，**原消息保留**（文案里说明了）：引擎没有「删掉某条及其之后的回合」
  的能力，界面不能假装它被取代。
- 也没做悬停动作条：`List` 单元格里的悬停条要么占一行高度（悬停时整段跳动），要么靠 `position: absolute`
  —— 后者在本框架里对根容器定位（§3 的握柄坑），不敢用。

**忙时语义 = 排队**

引擎对同一会话的第二个 `send` **恒**回「这个会话正在回复中」。现在 `HostStore` 按会话排队
（`queues`）：忙时发送返回「已排队」，输入区显示「已排队 N 条」与逐条撤销，`run-end` 之后自动放行下一条；
**发失败的那条放回队首**（用户的字不能因为一次失败就没了）。删除 / 归档会话时队列一并清空
（否则会在后台开一轮看不见的对话）。按钮也从「发送 / 停止二选一」改成**两颗都在**（忙时发送那颗叫「排队发送」）。

**图片查看器**

`Dialog` + `objectFit: 'contain'` 的固定画布（840×520）：168pt 缩略只能看个大概，报错堆栈 / 截图要点开看。
本端拿不到原图的像素尺寸，所以不猜比例、等比装进画布。

**未验（真窗口）**：滚动跟随的手感（框架能力，无头只能钉判据）· 右键菜单的实际弹出与文案宽度 ·
`Dialog` 的背板点击 / Esc 在这台机器上的表现 · 排队在「切会话 + 后台跑完」交叠时的观感。

**基线**：`nsh test` 284 例全绿（新增 11 例交互适配 + 3 例排队（store）+ 1 例思考投影 + 3 例 UI：提问卡 / 思考块 / 排队）。

### 8.28 Batch 2（其一）：数据同源（共库路径，默认关）+ 设置面（2026-10）

Batch 2 的第一刀先砍两件「每天都撞到」的事：换过来看不到任何历史（数据不同源），以及安全 /
请求参数只能靠导入、之后改不了。

**数据同源：共库路径已就绪，当前默认独立（2026-10 用户定：先分开，后面再合）**

`App.tsx` 里一个模块常量 `SHARED_DATA_ROOT = false`：现在用的是本机模式自己的数据根
（`process.dataDir`），与桌面端互不相干；改成 `true` 就是零迁移共库。下面这些东西都已实现、
也都有开关与用例，**合的时候只动那一行**：

- 接口变成 `HostEngine::new(dataDir, shared)`：`shared` 时数据根 = `<平台数据根>/JianWeichen.virlen`
  （`CliHost::from_env().data_dir()`，identifier 只存在 core 那一份）；`dataDir` 退化成「导入源」。
- 代价是**两个进程不能同时跑**：引擎启动期会跑历史迁移 / 孤儿回收 / 附件外置 / 启动修复（都删行），
  同库同开就是互相删数据。所以 `open()` 前先探桌面端的单实例互斥体
  `JianWeichen.virlen-sim`（名字来自 `tauri-plugin-single-instance` 2.4.5 的 Windows 实现；它没开
  `semver` feature，不带版本后缀）—— 在跑就拒开并说清原因；`VIRLEN_NSH_IGNORE_DESKTOP_RUNNING=1`
  是逃逸开关（探针误报时不必改代码）。非 Windows 恒放行：只有一套实现，不猜。
- 反方向拦不住：桌面端只有它自己的单实例逻辑，而**占住那个互斥体并不能**把它挡住 —— 它的
  `CreateMutexW` 撞名字后会去找自己的隐藏窗口，找不到就照常启动。所以 NSH 开着时启动桌面端仍有风险，
  只能靠设置面板那条红条（`desktopRunning`）提醒。
- 导入源按模式选：共库 → 本机旧数据根（桌面端那份就是当前库，从它导等于自己导自己）；独立数据根
  → 桌面端（原行为）。按钮文案也跟着换（「导入本机旧数据」）。

⚠️ **实测踩到的坑**：`App.tsx` 一开始写死 `shared: true`，结果 `nsh test` 里 App 一挂载就开了用户
真实的 `%APPDATA%\JianWeichen.virlen\virlen.db`（1 GB，`virlen.db-wal` 被写了一次）—— 用例照样全绿，
不修不会有人发现。修法：开关是**模块常量**，不按运行时条件推 —— 任何「宿主有 dataDir 就共库」的
写法（当时真写过 `process.dataDir !== null`）在无头用例里都会打开用户的真实库。验证办法：跑一遍
`nsh test` 对比 `virlen.db-wal` 的修改时间（现在跑完不变）。

**设置面：有效值快照 + 只写改动的键**

- 两个命令：`settings()` 回一份**有效值快照**（缺键时给的就是引擎真会用的那个数），
  `save_settings(patch)` 只写传入的键 → 随即重建引擎。有会话在回复时拒（这一轮用的是旧设置，
  写一半只会让人以为「改了没生效」）。
- 校验全在 Rust（`host_settings.rs`，纯函数 6 例）：白名单（未知键整次拒）、枚举、数值夹取、
  权限表只认注册表里的 name 与 allow / ask / deny；`defaultWorkspace` 走与 `set_workspace` 同一份
  `normalize_workspace`（空串 = 不设置，引擎退回用户主目录）。
- 界面**不重写默认值与区间**，也不夹数：`domain/host-settings.ts` 只算「哪些键真的改了」
  （草稿里的数字是字符串，非法就报名字、整次不提交）。理由很实际：两处区间一差就会出现
  「界面允许 500 轮、写进去变成 200」。
- 覆盖的键（都是本宿主真会读的）：`sandboxMode` / `allowEnvPrompt` / `permissions` / `maxTokens` /
  `maxIterations` / `maxToolRounds` / `contextWindowTokens` / `modelRequestRetryCount` /
  `defaultWorkspace` / `imageMaxDimension` / `imageConvertFormat` / `imageVisionAnalyzeOptimize` /
  `memoryEnabled` / `memoryNormalTopK` / `memoryRedistillEnabled`。
- 两块**只读**：沙盒脱壳规则（只报生效条数）与搜索源（只报「能不能用 / 叫什么 / 几个启用项」）。
  > **已改，见 §8.32**：两边都成了可编辑（列表 + 单条表单），另新增外观 / 聊天 / 快捷输入 / 存储 / 关于五组。
  编辑器（regex / 文本 / JS 匹配体；key + baseUrl）另做；共库时「可先去桌面端改」是真话，
  改完这里立刻生效（同一张 `app_settings`）。
- 面板是主区第七屏（工具栏「设置」），里面再进「模型服务」（Provider 那一屏原封不动）。
  > **已改，见 §8.31**：设置改成右侧抽屉（左列分组），Provider 变成其中「模型服务」一组，主区不再有这两屏。

**偏差**

- 桌面端 16 个分栏里只搬了引擎在这条宿主上真会读的键：主题 / 编辑器 / MCP / hooks / 技能 / 用量这些
  在 NSH 上没有消费方，搬过来只会让「这份配置到底谁说了算」变模糊。
- 权限名的**标签**是本端一份（`domain/host-settings.ts`），**名字**是跨端契约：
  `src/domain/permission/index.ts` + core `native_tools/execute/common/classify.rs` + 本目录
  `host_settings.rs` 三处一致，改一处必须同步另外两处）。
- NSH 侧第一次有了「读设置」的能力（以前只能导入），所以 `IMPORTED_SETTINGS` 的白名单与这里的
  可写键是同一个集合的子集 —— 二者重叠但不等：导入还包含 `providers` / `defaultSelectModel` /
  `searchProviders` / `defaultSearchProviderId` / `sandboxIgnoreRules` 这些结构型配置。

**未验（真窗口）**：真窗口打开（独立数据根这一档这轮没跑）· 共库打开（会直接落到真实库上，
且两个进程不能同时跑）· 桌面端在跑时的拒开文案 · 7 条权限行 + 底部保存键的滚动观感 ·
保存后重建表单时的焦点表现。

**基线**：`nsh test` **299 例全绿**（新增 Rust 6：快照 / 夹取 / 白名单 / 工作目录 / 重试 / 只读状态；
domain 6：只提交改动 / 非法数字 / 不夹取 / 权限标签；store 2：快照落库 / 保存与拒绝；UI 1：设置面板），
`nsh check` 与 `node scripts/assert-isolation.mjs` 通过。

### 8.29 Batch 2（其二）：消息分页（2026-10）

上一节之后，本机模式开会话仍然是「一次把整个会话搬过 IPC」：用户真实库 1 GB、单个会话几千条时，
点开就是一个可感知的停顿。这一节把它改成桌面端同口径的两段式：**尾部窗口 + 向上回补**。

**Rust：只给原子页**

- `open_session` 从 `get_messages` 换成 `get_message_page(chunk=60, cursor=None)`：只回最近 60 条原始消息，
  并带 `hasMore` / `oldestRowid`（keyset 游标）。
- 新增 `older_messages(session_id, before_rowid, limit)`：按游标往上取一页，回包同样三个字段。
- 两个命令共用 `message_page_json()`：字段名是 TS 契约（少一个 `hasMore`，界面就永远不出现
  「加载更早」——store 当成到底了），所以不各写一遍；Rust 单测钉这三个名字。

**为什么不在 Rust 做「补足到一屏」**

桌面端有 `get_message_page_filled`：按「可见行数」反复取到够一屏，因为一页里大半是「折叠成一行」的
工具调用时，用户滚上去几乎看不到新内容。但那套判据的行模型（连续工具合组 / 空正文不占行）在本端
**只有 `domain/message-rows.ts` 一份**（宿主的气泡与工具卡都吃它）。在 Rust 再写一份就是第四份镜像，
两处一差就会出现「看着还有历史，滚上去却没东西」。所以补足搬到 store：拿到原子页后用 `buildRows` 算。

**store：补足 + 对齐 + 去重**

- 补到「≥ 20 行」且**页边界落在 `user`** 上，最多连取 5 页。对齐是必需的：两页交界落在工具调用中间时，
  前插会让工具组从更早那一页的首条重新成组 → 组 key 变 → 列表的锚定 key 消失，视口整块跳到刚取回的那页。
- 去重按 id（重叠页 / 重试都不能让同一条出现两次：列表 key 会撞）。
- 写回用「那一刻的」消息表合并，而不是循环开始时的快照：期间可能有流式消息进来，整表覆盖会抹掉它们。
- 回包到达时 `currentId` 已变（用户切走了）→ 整页丢弃，不塞进新会话。
- **一轮结束的重拉不能丢历史**：`finishRun` 会 `openSession` 重拉（定稿内容才是权威），但它回的只是尾部窗口。
  以新窗口的首条为界，比它更早的原样保留；游标与 `hasMore` 沿用上一次的（回包的只描述尾部这一页）。
- 检索跳转到很早的一条：`ensureMessageLoaded` 一页页往上翻（最多 10 次），翻不到就停 —— 不为一个不存在的 id
  把整段历史扫一遍。

**UI**

- `List` 的 `onLoadMoreAtStart` 贴顶自动补（滚动位置由 `maintainVisibleContentPosition` 保住，不会拽人）。
- 顶部另有一枚 `host-load-older`（只在 `hasOlder` 时出现）：是「上面还有」的可见提示，也是自动没触发时的兜底。
  真机上通常轮不到点 —— 贴顶就先自动补了。

**偏差**

- 没有「跳到指定消息 / 按日期跳」的入口；只有「往上补」与检索跳转（后者会自己翻页去找）。
- 一次性最多翻 10×5 页（≈3000 条）；更早的检索命中就找不到了（没有提示，停在当前窗口）。
- 修了一个**与本次无关的假红**：`host-shell-harness` 的会话夹具用 `Date.now() - 1h`，凌晨跑用例时
  会落进「昨天」，分组标题的断言按墙上时钟失败。夹具改成「当天零点过一分」。

**未验（真窗口）**：几千条会话里反复上下翻的观感 · 前插时视口是否真的不跳（只钉了 key 稳定与跟随参数）·
贴顶自动补的触发阈值在本机滚轮下是否合适。

**基线**：`nsh test` **306 例全绿**（新增 Rust 1：分页字段契约；store 5：尾部窗口 / 页边界对齐 / 切会话丢弃 /
检索翻页 / 重拉不丢历史；UI 1：贴顶自动补 + 到底收口），`nsh check` 与 `node scripts/assert-isolation.mjs` 通过。

### 8.30 首页观感对齐：控件居中 + 会话行右键菜单（2026-10）

对照 Tauri 首页截图逐项核对后修的三类问题。前两条是用 `nsh test --target windows` 真窗口截图量出来的，
不是看代码推断的。

**1. 按钮内容恒定居中（真缺陷，影响全局）**

`nsh/base` 的 `Button` 是空壳（默认 column + 起始对齐），我们只写了「按下缩放 + 底色 + 内距」。
于是每个按钮的内容都贴在**左上角**：`新会话` 那颗整行按钮的文字靠左、`发送` 里图标与文字错位。
修法是在 `ui/button.tsx` 的 style 里恒写 `alignItems: 'center'` + `justifyContent: 'center'`
（`stretch` 只剩 `alignSelf`），内层 row 也补 `justifyContent: 'center'`、文字 `numberOfLines: 1`。

**2. 会话动作从侧栏底部搬回行右键菜单**

§8.11 的取舍（nsh 一期没有通用弹出层）不再成立：`nsh/base` 有 `ContextMenu`。

| 项 | 做法 |
|---|---|
| 菜单本身 | 新控件 `ui/menu.tsx`（`ContextMenu` + `MenuAction` 数据）：弹出定位 / Esc / 点外面关 / 键盘焦点与 menu 语义全交给底座，这里只管底色、描边、行内距与危险项红字 |
| 入口 | 会话行右键（指针处弹出）；底部留一颗「会话操作」—— 右键只能靠鼠标发现，需要一颗看得见、能上键盘的同一个菜单入口 |
| 删除 | 菜单里只叫出确认框（`Dialog` + 取消 / 删除），不再是「再点一次」的两段式 —— 菜单项选完就关，第二段没有落脚点 |
| 分组标题 | 右侧补组内条数（与桌面端列表同口径） |
| 欢迎态 | 补品牌标（新增 `ui/logo.tsx`，与标题栏共用同一份资源） |

**坑：`ContextMenu` 的受控开合**

- 左键按 trigger **不会**开菜单 —— 只有右键 / 长按 / Shift+F10。按钮入口得自己改 `open`（`ui/menu.tsx` 的注释里钉着）。
- 受控时关闭**不会**通过 `onOpenChange` 回到 app（选了一项、点外面、Esc 三路都不报），只报 `onClose`。
  只在 `onOpenChange` 里放信号会出现「选完一次后按钮要点两下」——第一下把残留的 `true` 写成 `false`。
  现在的写法：`onClose` 放信号 + 选项被选时自己也放（双保险）。

**坑：`Dialog` 默认从左上角排**

`Dialog` 自己不带外观，children 直接落在窗口左上角（`backdropClass` 那块倒是全窗）。
居中要显式给：`style={{ height: '100%', alignItems: 'center', justifyContent: 'center' }}`
—— 只写 `alignItems`/`justifyContent` 时**只有水平方向生效**（弹层高度是内容高）。
截图验证前那一版确认框就悬在标题栏上。

**验证**

```
nsh test                             307 例全绿（改写 3 条：改名 / 删除 / 置顶归档改走菜单；新增 1：行右键）
nsh check / node scripts/assert-isolation.mjs   通过
nsh test src/dev/host-shot.test.tsx --target windows   逐帧核对了首页、会话页、菜单、确认框（临时用例，已删）
```

真窗口里核对的项：`新会话` 文字居中 · `发送` 图标与文字同一行且垂直居中 · 菜单四项（删除红字）·
确认框居中 · 分组标题的条数 · 欢迎态品牌标。

**右键本身有无头用例**：`app.rightClick('text:会话一')` + 按菜单项的文字点。坑：无头引擎默认报
**iOS**（`platform` 默认 `"ios"`），右键会直接报"a phone has no mouse"——这类用例必须在 `open` 时
传 `platform: 'windows'`（顺带把 `keymap.label` 变成 `Ctrl+P`，所以只给需要鼠标的那条用）。



### 8.31 设置改成右侧抽屉 + 左列分组（与桌面端同形，2026-10）

**根因**：§8.28 落地设置面时的取舍写的是「没有弹出层控件，就在同一屏内切」（主区第七屏）。
这条前提已不成立 —— `nsh/base` 本版本就有 `Sheet`（`side: right`、backdrop、`popupClass/popupStyle`、
Esc / 点遮罩关、焦点困在面板内且关后还回原处）与 `Tabs` / `Tab`（竖向 tablist + 原生弹簧指示器），
所以按 Tauri 的 `settings-view` 改成右侧抽屉：**桌面端怎么分组，本端就怎么分组**。

| 项 | 落点 |
|---|---|
| 抽屉 | 新控件 `ui/drawer.tsx`（包 `Sheet`）：宽 680、遮罩 `bg-black/30`、头部标题 + 关闭键、`topInset = TITLE_BAR_HEIGHT`（30）让标题栏与窗口按钮露出来 |
| 分组导航 | 新控件 `ui/nav-tabs.tsx`（包 `Tabs`/`Tab`）：竖向、`flex-col`、选中块用 `indicatorStyle`（底座的弹簧指示器） |
| 设置面 | `screens/host/settings-sheet.tsx`（`settings-panel.tsx` 已删）：七组 —— 数据与配置 / 安全与权限 / 请求与上下文 / 图片 / 记忆 / 搜索源 / 模型服务；底部保存条常驻（不用再滚到底找「保存」） |
| Provider | 变成抽屉里的一组成员：`provider-panel.tsx` 只导出 `HostProviderBody`（去掉自己的 `Scroll` 与标题，`Scroll` / 标题归抽屉）；主区不再有 `providers` / `settings` 两种形态，工具栏「设置」改成开合抽屉 |
| 入口 | 演示条「配置 Provider」与模型面板的「配置 Provider」都改为 `openSettings('providers')`（直接开抽屉并停在那一组） |

**坑：`Sheet` 的 `testID` 查不到**

`<Sheet testID="host-settings-drawer">` 在无头用例里 `waitFor` 十秒都等不到（界面明明已经画出来了，
错误信息里的 on-screen 文本能看到抽屉全部内容）。`Sheet` 那一层不是可查询视图 —— testID 要挂在
**自己包的那层** `View` 上，`app.count()` 才能在关闭后回到 0。

**坑：`Tabs` 不管排版**

只写 `orientation="vertical"` 会排成一行：方向键与 aria 用它，布局要自己 `class="flex-col"`。
指示器只给「跨轴」的边距（`left: 4, right: 4`），轴向的位置与长度由核心按选中项算 —— 两边都写反而会打架。

**坑：引擎那条 `providerCatalog` 是同步回包**

`HostStore.loadProviderCatalog()` **不 await**（`parse(this.engine.providerCatalog())`）。替身写成
`async () => JSON.stringify(...)` 会拿一个 Promise 去 parse，表现为主区冒一条红条「读取供应商目录失败」，
而代码看起来完全正常。`providers()` 相反是 await 的（写成 Promise 也对）。

**分组切换不丢草稿**

`open` / `group` 都以**取值函数**传给 `HostSettingsSheet`：父组件在渲染期读它们的话，开关或切分组会把
整张表单（连同草稿与原生 `Input`）重插（同 §8.9 那条）。切到别的组再回来，改过的数字与权限选择还在。

**验证**

```
nsh check / nsh build                   通过（419 KB js）
nsh test                                308 例全绿（改写 3 条：设置走分组 / Provider 改入口 / host-harness 先关抽屉；新增 1：Esc 关抽屉）
node scripts/assert-isolation.mjs       通过
nsh test src/dev/host-shot.test.tsx --target windows   逐帧核对浅色四组 + 深色一帧（临时用例，已删）
```

真窗口核对的项：抽屉贴右边、宽 680、从标题栏下方开始（`新会话` 那颗按钮仍在左侧可见）· 遮罩把左侧压暗
（取样 `#FAFAFA → #969696`，即 40% 黑；后改成 30% 与桌面端一致）· 左列选中块滑到当前分组 · 七组切换不
丢草稿 · 保存条常驻 · 模型服务组里「添加 / 导入」在右上、说明占整行。

**仍缺**：分组导航没有图标（`ui/icon.tsx` 只有 7 个字形，补齐要同族新 SVG）；模型服务的表单还是桌面端子集
（无 gemini 一类走 JS 桥的协议）；窄窗口没有另做一套布局（窗口最小 1000，680 的抽屉永远放得下）。



### 8.32 设置分组「补齐一轮」：从 7 组到 12 组（2026-10）

**根因不是样式，是后端边界。** NSH 端不是 Tauri 的另一个皮肤：桌面端每个设置分组背后是
`src-tauri/src/commands/*.rs` 的一批命令，而本端 TSX 只能调 `ext/virlen-nsh-native` 里声明成
`HostEngine` 方法的那些（会话 / 消息 / Provider / 设置 / 压缩 / 附件）。§8.31 时快照只有 **15 个键**
（`host_settings.rs` 白名单），所以界面只能画 7 组。

这一轮把**有消费方**的项补上（同时把白名单扩到 24 个键）：

| 新分组 / 新能力 | 数据落点 | 消费方（真的会读它的代码） |
|---|---|---|
| 外观：主题三态 | `theme` | `nsh` 的 `setColorScheme()`（启动与改完都生效） |
| 聊天：隐藏思考 | `hideToolCallThink` | 消息区展开态（`index.tsx::isExpanded`，思考块默认值取反） |
| 聊天：自动压缩 + 阈值 | `contextAutoCompress` / `...Threshold` | `HostStore.maybeAutoCompress`：一轮结束后按 `context.percent` 判一次 |
| 聊天：完成通知 | `notifyOnComplete` | 通知 effect（关掉就不弹；审批卡是另一条路） |
| 快捷输入 | `quickInputTemplates` | 输入区上方芯片（点了填进草稿，不清空已输入的字） |
| 搜索源编辑 + 默认源 | `searchProviders` / `defaultSearchProviderId` | core `web_search`（原本就只能读、不能改） |
| 脱壳规则编辑 | `sandboxIgnoreRules` | core `sandbox` 的脱壳判定（原本只报条数） |
| 存储：占用 / 维护 | 不进设置表 | core `DbMaintenance`（`db_stats` / `db_checkpoint` / `db_maintain` / `attachments_gc` 四个新命令） |
| 关于 | — | `nsh::appInfo()`（版本 / build / 开发版） |

**刻意不搬的（摆了也是空壳）**：「代码显示」「浏览器」在 NSH 没有对应物；「Agent 管理」「技能」「MCP」
「Hook 插件」「知识库」需要先桥一整个能力域 —— 尤其 Agent 与技能还要先把 `sessions.agent_id` /
`sessions.skills` 写进会话（本端恒 `None`，core 根本不会用）。字体大小 / 界面缩放同理（NSH 没有 CSS
缩放）。逐条对账与理由见 `DESIGN.md` §7 偏差 21。

**坑：`Button` 在 column 里会撑满整行**

规则 / 搜索源表单是「标签在上、控件在下」的竖排。把 `Button` 直接放进去，它会撑到整张卡片宽
（底座默认拉伸），截图里就是一条横贯的「开」。修法是套一层 `flexDirection:'row'` 的 `View` ——
或者显式 `alignSelf:'flex-start'`；不要把 `stretch` 当默认值去改全局控件。

**坑：设置不启动读，外观 / 通知 / 快捷输入全是默认值**

原先只在点开设置（`openSettings`）时 `loadSettings()`。于是主题、完成通知、快捷输入芯片在第一
次打开设置之前一律走默认值 —— 表现为「配了快捷输入但输入区不显示」。现在 `HostScreen` 里一条
effect：引擎 `ready` 且快照为空时读一次。注意守卫要写成「没有快照才读」，否则会成环。

**坑：密钥「没带 = 不改」必须由 Rust 合并**

快照里**永不回传**搜索源密钥（只给 `hasKey` + 尾号），而 `searchProviders` 是整份覆盖式写入。
如果直接写回，一次保存就把所有密钥洗成空串，`web_search` 从此静默失灵。现在`apply_patch` 只校验
与去敏感（`apiKey` 不在就不写这个字段），合并由 `host_settings::merge_search_providers` 做：
按 `id` 接旧密钥与 `createdAt`、刷 `updatedAt`。界面侧的语义就一句：**留空 = 不改**。

**验证**

```
nsh check / nsh build                     通过（424.8 KB js）
nsh test                                  313 例全绿（新增 Rust 4 例 + UI 1 例；改 2 例）
node scripts/assert-isolation.mjs         通过
nsh test src/dev/host-shot.test.tsx --target windows   六帧逐组核对 + 一帧深色（临时用例，已删）
```

真窗口核对的项：12 组左列可达且切换不丢草稿 · 快捷输入芯片在欢迎页可见、点了真落进输入框 ·
规则编辑（列表 + 单条表单，文本 / 正则 / JS 与大小写开关） · 搜索源里密钥格显示「已设置（尾号 3456）」·
存储四项数字与三颗按钮、底部保存条正确地不出现 · 关于显示 `0.1.0 · build 1 · 开发版` · 深色下卡片 / 描边 /
输入框全部跟随主题。



### 8.33 流式上屏：思考与正文按帧长出（2026-10）

**现象**：本机模式发一条，气泡整轮都是空的；正文只在 `run-end` 之后随重拉一下子出现。
上一轮工具卡是活的，唯独「正在写」的那一段看不见 —— 看起来像卡死。

**根因不是 UI，是宿主少了一半拼装。** 引擎流式期间**只回增量**：

| 帧 | 何时 | `patch` 里有什么 |
|---|---|---|
| `assistant_message_created` | 开一轮 | 空正文 + `streaming:true` |
| `flush_stream_state`（~33ms 一帧） | 正文 / 思考在长 | `contentDelta` / `reasoningDelta`（**没有**全文） |
| `sync_assistant`（思考结束、工具调用后） | 阶段边界 | 全文 `content` + `reasoningContent` + `reasoningElapsedMs` |
| `finalize_assistant_message` | 这一轮定稿 | 全文 + `streaming:false` |

而 `HostStore.patch()` 当时只认 `patch.content`（全文），每帧都把增量丢掉 —— 正文一直是空串，
直到 `finishRun` 按库重拉。桌面端一直是对的（`services/chat/event-handler.ts` 的
`resolveAssistantPatch` 早就同时认两种）。

**修法：拼接口径只留一处。**

1. `domain/host-messages.ts` 新增 `applyAssistantPatch(message, patch)`（纯函数，输入不改）：
   `contentDelta` / `reasoningDelta` 往后接，`content` / `reasoningContent` 整条覆盖，
   同一帧两者都有时**以全文为准**（桌面端写的是「增量优先」——那会把已含在全文里的那段再拼一遍，
   正文翻倍；引擎现实里不会发这种帧，这里只选一个不会错的方向，不镜像那个写法）。
2. `HostStore.patch()` 只调它，不再自己摸字段。
3. 消息行：正文与思考都用 `<If when={…}>` 包住「有没有东西」这一层，**只在这一格真翻的时候**换分支；
   `TextView` 换成 `options={{ streaming }}`，它按块做增量重排（只重读正在长的那一块）。

**为什么不能用 `{cond() ? <TextView/> : null}`**：那是每帧整块重插 —— Markdown 从头解析一遍，
选中与滚动位置一起丢，几十 KB 的正文在 30fps 下就是肉眼可见的撕裂。`<If>` 与普通三元在
**取值变化时**的行为不同，流式这种「每 33ms 变一次」的开关必须用前者。

**思考块的形状照桌面端**（`message-bubble.scss` 的 `.reasoning-block`）：无底色（不是一张卡片）、
`padding 8/10`、圆角 8；标题行主色 12/500 + 14px 思考图标 + 用时 11/400 + 展开箭头；
正文是次要色 12/18 加左侧 2px 竖线。四处偏离桌面端、都是刻意的：

- 图标用 `ui/icons/think.svg`（桌面端 `ThinkSvg.tsx` 的 `d` 原样搬，1024 画布）——重画一个
  「差不多的脑子」只会两边都不像；
- 竖线的动效走 `motion.pulse`（1500ms，透明度 1 → 0.3 → 1），只在 `thinking` 时跑，且
  `reduceMotion()` 时不起动画（静态竖线仍可见）；
- 标题在思考中改说「正在思考…」，此时不给折叠（那时它就该在屏幕上）；
- **正文一到就收起**（不分设置）：思考是「答案之前的那一段」，答案来了就该让位；`hideToolCallThink`
  仍然管「收起之后默认摊不摊开」那一路。

**验证**

```
nsh check                       通过
nsh test                        320 例全绿（本轮新增：domain 5 例 + 宿主 1 例 + UI 2 例）
nsh test src/dev/host-shot.test.tsx --target windows    六帧逐组核对（临时用例，已删）
```

无头用例钉的四件事（`host-shell-harness.test.tsx`「流式：…」）：第一拍只有思考时标题是
「正在思考…」且正文没有空气泡；第二拍正文到了思考收成标题并显示引擎给的 `1.2s`；
第三拍增量**接在同一段正文后面**（`结论：是超时重试把连接占满了。`，不是新气泡）；
以及已答完的那条永远不会把几万字思考铺在折叠态里。

**仍缺**：正文 / 思考的入场没有动画（每帧都在变，动画只会抖）；光标没有做（`TextView` 的
`streamingCaret` 可用，但桌面端也没有，先不加）。

### 8.34 拖拽 / 粘贴本地图片：读文件为什么放 Rust（B7 收尾，2026-12）

**两条实测事实（都推翻了动手前的假设）**

| 问题 | 实测 | 结论 |
|---|---|---|
| 原生平台拖文件进来，`onFileDrop.files` 有内容吗 | 没有。文档原句：*"On the Web `uris` is empty and `files` holds the dropped regular files … **elsewhere `files` is empty**"* | 字节一定得按路径读；`mimeTypes` 是按**文件名**猜的 |
| JS 的 `fs/promises.readFile` 能读拖进来的文件吗 | **不能**：无头与 `--target windows` 都回 `ERR_ACCESS_DENIED`（`filesystem read of … is not granted by capabilities.fs.read`） | 不能用它 —— 而且它把「一条拖拽」变成「全盘可读」 |

第二个结论要注意边界：官方文档说「**没写 `capabilities` 段的 app 什么都能做**」，nsh.json 现在确实
没写，所以**打包产物**大概率能读；但 `nsh test` 的宿主（含 `--target windows`）另有自己的白名单，
只能授予 `process.dataDir` 一类。**测试宿主的拒绝不能拿来判断打包产物**，也不能拿来判断产品限制。
真要给 app 开读根还有一条硬约束（§8.24 已记过一次）：写了 `capabilities` 就**变成白名单**，
写漏一项就是断功能。

**落地：读文件放原生模块**

| 层 | 改动 |
|---|---|
| Rust | `HostEngine::attach_image_path(path)`：`std::fs` 在 `spawn_blocking` 里读 → 先 `metadata` 查大小（8MB 上限）与「是不是文件」→ `AttachmentStore::write` 落成 `attachment://…`。扩展名白名单走 core 的 `mime_for_ext`（本轮从 `fn` 改成 `pub fn`，避免宿主层另写一张表） |
| TS | `HostStore.attachImagePath(path)`（失败把 Rust 的文案落 `error`）；`domain/attach.ts` 负责 `file:` URL → 路径（盘符 / Unix 绝对 / UNC / 百分号编码）与图片判定 |
| UI | 输入容器 `onFileDragEnter` / `onFileDragLeave` / `onFileDrop` + 拖入时 2px 虚线遮罩；`TextField` 透传 `onPaste`，`files`（截图，带字节）与 `uris`（文件管理器，只有路径）两种都收 |

这样做的两个好处：① 不必给 app 开 `fs.read` 根（只读用户显式拖 / 粘的那一个路径）；
② 这条链在 `nsh test` 里**能真跑**（读文件的是 Rust，不经过 JS 的 fs 能力），所以有断言而不是只能手验。

**验证**

```
probe（临时，已删）       nsh test / --target windows 两次都拿到 ERR_ACCESS_DENIED（fs.read）
nsh check / build        全绿（561.2 KB js / 1.5 MB bytecode）
nsh test                 346 例全绿（+5：domain 3 / store 1 / UI 1）
```

UI 用例（`src/dev/host-attach.test.tsx`）故意用**不存在的路径**做拖拽：`nsh test` 的 app VM 里
拿不到工程绝对路径（`process.cwd` 不是函数），而「读不到这个文件」这一条正好把 `onFileDrop` 接线 /
原生读取 / 错误回传三段都验到；成功读取由 `state/host.test.ts` 用真文件钉住。

### 8.35 真机门禁收口：前台判据要能注入，像素断言要带容差（2026-12）

**起点**：B7 建好真机通道后，`host-shell-harness` 33 条在 `--target windows` 下**一直红 3 条**（30 过）。
三条的根因都不是 flake，而是一上线就红 —— 那这道门禁实际等于没有。

| 用例 | 根因 | 修法 |
|---|---|---|
| 通知：一轮跑完发一条 | 产品代码 `screens/host/index.tsx` 读 `focusedWindow() !== null`；真机跑用例时窗口有焦点 → `foreground = true` → 按设计不弹。nsh **没有窗口级 `blur()`**，用例无法把窗口切到后台 | 前台判据做成可注入的 prop（`HostScreenProps.foreground`，默认 `() => focusedWindow() !== null`），harness 传 `() => false` |
| 通知：审批卡到达发一条 | 同上 | 同上 |
| 设置：骨架对齐（吸顶块 45） | `--target windows` 的布局是「设备像素 ÷ DPR」的浮点数：`45` 量成 `44.66666793823242` | 新增 `expectPt(actual, expected, tolerance = 1)`（±1pt），这条用例里的四处像素断言全换掉 |

**为什么选注入，而不是在测试里造「失焦」**：`focusedWindow()` 是 nsh 给的**平台事实**，用例要控制的是
「这件事的值」，不是它怎么来的。注入点与相邻的 `notifications?: NotificationSink` 完全同形（那处早就在用）——
同一个文件里出现两种注入风格才是问题。

⚠️ 注入的是**普通函数、不是 signal**：effect 里调它，注入固定值时什么信号都不追踪，effect 只跑一次，
这正是用例要的；生产路径读的仍是 `focusedWindow()`，那条 effect 依然跟着焦点变。

**为什么容差是 ±1pt**：DPR 150% 下每个值最多偏 1/3pt（45 → 44.667）。而样式真错时差的是间距档
（4 / 8 / 12），1pt 留了足够余量。**关系式**（三段之和 vs 轨道宽 − 6、轨道高 vs 段高 + 6）给 2pt ——
两边各自除 DPR，累积误差不止 1/3。

**结果**

```
nsh test src/dev/host-shell-harness.test.tsx                    33 / 33（38.1s）
nsh test src/dev/host-shell-harness.test.tsx --target windows   33 / 33（1m 47s）
```

**一条方法论**：真机上**只有像素断言**会因 DPR 红，行为断言（`texts()` / `waitUntil` / `press`）
与无头完全一致。以后写真机用例，`expect(layout().x).toBe(n)` 一律改成 `expectPt`，其余照旧。

**全量真机基线（同日实测）：真机只盖得动一半**

```
nsh test --target windows    253 条：246 过 / 7 红（3m 29s）
```

七条红是**同一个错误**，分在五个文件（`App.test.tsx` / `core-spike.test.tsx` / `state/connection.test.ts` /
`state/host.test.ts` / `tests/rtc-transport.test.ts`）：

```
could not load module 'virlen-nsh-native'
(only registered native modules and bundle chunks can be imported at run time)
```

**根因是模式边界，不是坏用例**：原生模块只在 **app 的 bundle** 里注册（`nsh.json` 的 `dependencies` → Rust crate）；
测试文件本身是另一个 bundle，它（或它 import 的模块）只要在运行期 import 一次原生模块就 load 失败。

写真机用例时照这张表办：

| 形态 | 真机 | 例 |
|---|---|---|
| 测试文件 `open('./xxx-harness.tsx')`，harness 用 `import type` 拿原生类型 | ✅ | `host-shell-harness` / `shots` / `host-attach` |
| 测试文件直接 import store / 引擎（`state/host.ts` 有 `new HostEngine(…)`，必须值 import） | ❌ | `host.test.ts` / `App.test.tsx` |

所以分工是硬的：**引擎与 store 的行为只归无头管**（headless runner 链接了 crate），真机只回答「看起来对不对」。
这也解释了为什么 `state/host.ts` 的 `HostEngine` **不能** 改成 `import type` —— `new HostEngine(…)` 要的是构造函数值。

**门禁脚本：`nsh/scripts/test-windows.mjs`**

全量 3m29s，而其中 4 个文件注定红 —— 跑完再豁免是纯浪费。所以脚本**不给默认值**：

```
cd nsh
node scripts/test-windows.mjs src/dev/shots.test.tsx               # 截图批 8 条，~25s（改任何界面前）
node scripts/test-windows.mjs src/dev/motion-shots.test.tsx        # 动效校验 3 条，~15s（改 motion.ts 后）
node scripts/test-windows.mjs src/dev/host-shell-harness.test.tsx  # 界面总门禁 36 条，~1m50s
node scripts/test-windows.mjs App.test.tsx                         # 4 条：2 过 + 2 条豁免，~15s
node scripts/test-windows.mjs --all                                # 全量，发布前一次，~3m40s
```

**动效怎么在真窗口上验（B8）**：`app.screenshot()` 回 PNG 字节，所以「隔几十毫秒拍两帧、逐字节比」
就能回答「它到底动没动」。两条纪律：

- **必须配静止对照**（先证「不动时两帧完全相同」）：否则光标闪烁、重绘噪声都能让断言通过；
- **先把焦点从输入框挤开**（`Tab`）：光标 0.53s 一轮，不摘掉它，对照永远红。

⚠️ **一次性入场动效拍不到**（Toast / logo / 展开淡入）：`waitFor` / `press` 都要等 app 静下来才返回，
到手时动画已经落定（实测「两帧不同」= false）。这类只能靠真窗口肉眼或录屏。

两张表都在脚本里，**每条必须写理由**（没理由不许进表）：

| 表 | 判据 | 现有条目 |
|---|---|---|
| `NATIVE_ONLY`（整文件） | 错误串是「原生模块加载不了」**且**文件在表里 | `core-spike` / `host.test`（客端移除后只剩这两份） |
| `CASE_SKIP`（单条） | `<文件> › <用例名>` 完全匹配 | 1 条，见下 |

单条豁免的**真实性质**（不是缺陷，是真机这个环境里前提不成立）：

1. **`App.test.tsx › 关闭 → 藏到托盘不退出`** —— 真机测试宿主里托盘起不来（`Tray.set` 抛错）→
   `shell.ts::closeRequested` 按设计走 `quit()`（托盘没起来就不能只隐藏窗口，否则没有召回路径）。产品行为正确，是前提不成立。

> 原文还有两条：`App.test.tsx › 重复点按不会起两条线程`（测已删的 `Probe`）与
> `sessions-harness.test.tsx › 中文输入法…`（客端删除后整份用例已不存在），随 §8.36 一起移除。

⚠️ **判据要写成「测试文件 import 了谁」，不是「这个文件测什么」**：`App.test.tsx` 只 import `App.tsx` 的依赖树，
那棵树里没有 `state/host.ts`，所以它在真机能跑（2 条都跑）。第一版把它放进 `NATIVE_ONLY`，
连那点真机覆盖一起丢了 —— 这个修正来自「直接跑 `App.test.tsx`，看得到逐条结果」。

**四条路径都实测过**（客端还在时的数；本表只证明脚本行为，不是当前条数）：

| 形态 | 结果 |
|---|---|
| 不给参数 | 立刻 exit 2（绝不默认全量） |
| 传 `NATIVE_ONLY` 里的文件 | 立刻 exit 2 + 指向无头（不白等 3 分钟） |
| 传一个界面文件（命中豁免） | 通过并打印理由 |
| `--all` | 旧记：253 条 246 过 / 7 红 → 11 条豁免 → 通过（222.8s）；客端移除后条数已变，未重跑全量 |

### 8.36 移除客端：nsh 只留「本机模式」（2026-10）

**为什么**：本机模式从 S0 第 1 步做到 Batch 2（§8.8–§8.29）之后，两套东西并存成了负债 ——
客端那条链（配对 → 信令 → WebRTC → 远端会话 / 消息 / 审批）占着**两套界面骨架**、两套 store、
一份 vendored 协议层，而产品方向是「本机（桌面）模式做到底，与 Tauri 桌面端 1:1，再考虑平替」。
留着它，每改一处行模型 / 卡片 / 文案都要问一遍「客端会不会被带坏」，而客端没有任何使用面。

**删了什么**（TS 共 ~40 个文件）

| 域 | 文件 |
|---|---|
| 页面 | `screens/connect`、`screens/sessions/`、`screens/chat/`（4 个）、`screens/shell`、`screens/probe` |
| 状态 | `state/{connection,sessions,chat,interactions}`（+ 4 份用例 / `chat-send`）、`state/{identity,devices,persist}` |
| 纯函数 | `domain/{composer,message-window,stream-apply,session-entry,session-view,connection-copy}`（+ 用例） |
| 协议层 | 整个 `src/shared/`（vendored `remote/` + `endpoint.ts` + `transport/rtc.ts`）、`tests/`（2 份） |
| 控件 / 用例 | `ui/app-bar`、`ui/screen`（只有客端页在用）、`dev/sessions-harness*` |
| 脚本 | `scripts/sync-remote.mjs`、`scripts/remote-index.template.txt`（没有镜像要同步了） |

**删了什么（Rust）**：`probe.rs`（RTC 形状的回归探针）、`ice.rs`、`signaling.rs`、`peer.rs`、`transport.rs`、
`e2e/`（假信令 + 真 `PeerConnection`，3 文件）、`tests/peer_loopback.rs`；`Cargo.toml` 去掉
`webrtc` / `reqwest` / `futures-util` / `bytes`（`async-trait` / `tokio` / `serde*` / `uuid` 保留 —— 宿主在用）。

**「客端删了，本机模式要的类型怎么办」**：本机模式一直在借用协议层的 DTO（`MessageDTO` /
`SessionSummaryDTO` / `RuntimeDTO` / `InteractionDTO` …）与两个格式化函数。处理方式与 `copied/` 同一条规矩 ——
**拷贝并标来源，承认分叉**：

- `domain/host-dto.ts`：本端真正用到的 11 个类型（含 `MessageQuote` / `MessageFileRef` 两个被 `MessageDTO` 引用的）；
- `domain/answer.ts`：`normalizeChoiceAnswer` / `answerActionError`（两端的应答语义，一行未改）；
- `domain/tool-args.ts`：`summarizeToolArgs` / `formatToolArgs` / `elideMiddle`（注释按本端口径压过，逻辑未改）。

⚠️ 这三份是**拷贝即分叉**：上游（`virlen-remote`）改了字段 / 判据，本端要手工对一次。
判据不变的部分（栏位名、`content` 的拼接口径、动作合法性）仍然是**跨实现镜像**，改前先核桌面端。

**保留**：`screens/interactions/`（卡片外观与安全规则本来就是唯一一份，本机模式在用）、
`domain/answer-value.ts`（`choose` 载荷的 UI 壳）、`domain/session-group.ts`（侧栏分组，纯函数）、
`ui/` 其余控件、`desktop/shell.ts`（托盘与关闭语义）。`assert-isolation.mjs` 去掉了 vendored 版本戳那条
校验（不再有 vendored 层），其余规则一字未改。

**顺手带走的两处死代码**：`domain/layout.ts` 的 `layoutFor` / `sidebarWidthFor`（单列 / 双栏判据，只有客端用）
与 `ui/tokens.ts` 的 `CONTENT_MAX_WIDTH`（只有 `ui/screen.tsx` 用）；`copy.ts` 清掉 55 个已无人引用的键
（整个「登录页 / 配对 / 诊断 / 远端消息流」段与几条只被客端调用的失败文案）。

**验证**

```
nsh check / build     全绿（465.4 KB js / 1.3 MB bytecode / 47 assets）
nsh test              269 tests: 269 passed（原 306）
assert-isolation.mjs  ✓ 通过
```

306 → 269 的差：客端与探针的用例（connection 7 / sessions 6 / chat 8 + chat-send 8 / interactions 13 /
endpoint 3 / rtc-transport 2 / e2e 3 / probe 3 / composer 6 / message-window 6 / stream-apply 11 /
session-entry 8 …）加 3 条双栏判据 —— **本项没有新增用例**：抽出的三份拷贝由既有用例覆盖
（行拼装 / 工具卡 / 交互卡片 / 压缩摘要都还在跑）。

**诚实标注**：

- **真机未重跑**（`test-windows.mjs` 里的 `--all` 数字是客端还在时的），安装包也未重打 —— 影响面是
  「少了四颗 Rust 依赖与 40 个 TS 文件」，`nsh build` 已证打包链路完好；真要发布时跑一次 `--all` + `package`。
- 抽屉 / 设置 / 面板这些页面的**观感回归靠截图批**（`src/dev/shots.test.tsx`，`--target windows`），本轮未跑。
- `docs/nsh-client/01`–`07` 与 `10`（手机端坑位）保留为**历史记录**，描述的是已删除的代码；
  新增内容一律写这一篇（08）。

### 8.37 消息气泡收尾：「已中断」与动作条的显隐分层（2026-10）

**为什么这一轮做它**：客端移除后，产品方向定成「与 Tauri 桌面端 1:1」；用户点名从
[`ui-parity/11-message-bubble.md`](ui-parity/11-message-bubble.md) 开始。那一篇的 §2.1 里只剩两件
「有数据、只是没画」的（小差异表把它记成「协议里没有这个字段」），本轮把它们做了。

| # | 改了什么 | 落点 |
|---|---|---|
| 1 | **「已中断」琥珀小标常显在最左** | `messages.tsx` 的动作条外层；文案 `copy.hostInterrupted` / `hostInterruptedHint` |
| 2 | **流式期间整条动作条不渲染**（桌面端 `showActions = !streamingUi`） | 同上（`<If when={!streaming()}>`） |
| 3 | **图片加载完成淡入 300ms**（桌面端 `md-image-appear`） | `MessageImage` 的 `fadeDuration` |

**关键事实：数据早就在库里，只是没读**。core 的 assistant 消息在轮次开始时先落一条
`ui_data.pending` 占位（`agent/llm_round.rs`），进程崩在途中就把它留在库里；下次发送前的
`repair_tail` 再把有正文的那行改成 `ui_data.interrupted`。桌面端就是拿这两个键画那只小标的。

**判据收口在两行纯函数**（`domain/host-messages.ts`）：

- `isInterrupted(message)`：`pending === true` **或** `interrupted === true`（两个标记同义）；
- `isStreamingUi(message)`：`streaming === true && !isInterrupted(message)`。

⚠️ 第二条不是可选的：未定稿占位那一行同时带着 `streaming: true`，不摘掉就是
「重开一条崩掉的会话，光标一直闪、动作条永远不出来」。桌面端同一条判据（`streamingUi`）。
`pending` 只在库里出现 —— 引擎发的 `assistant_message_created` 带的是**另一个**（未标 pending 的）
拷贝，所以活着的流式消息不会被误判成中断。

**动作条为什么要分两层**：桌面端的 `.message-actions` 把「时间 / 按钮」那一组设成 `opacity: 0`，
而「已中断」常显 —— 因为父级 `opacity` 会把整棵子树（含小标）一起藏掉，而小标是本轮的结果信息。
所以本端也分两层：外层不透明（小标 `marginRight: 'auto'` 顶到最左），内层挂
`opacity-0 group-hover:opacity-100`。

**本轮踩到的坑（半小时）**：给动作条包 `<If>` 时 JSX 注释容器 `{/* … */}` 少写了一个 `}`。
`nsh check` 报 `TS1005 '}' expected`，`nsh build` 报 `Adjacent JSX elements must be wrapped in an
enclosing tag`，两边的位置都指向**很远的地方**（973:7，实际错在 907）。下次看到这两条报错而附近
确实配平，先在改动块里找未闭的 `{/*`。

**门禁**：`nsh test` **271 全过**（原 269，新增两条：`domain/host-messages.test.ts` 的判据 +
`host-shell-harness.test.tsx` 的「小标常显且在最左 / 悬停层仍 `opacity 0` / 不出流式光标」），
`nsh check` / `nsh build` / `assert-isolation` 均通过。

**仍然没做的**（写进 11 篇 §7 小差异）：动作条的「本轮耗时」与「删除单条」——前者引擎没有这个
字段（桌面端是前端算完写进 `ui_data.agentElapsedMs`，而本端没有「写单条消息」的 repo 接口），
后者没有引擎能力；引用 / 文件 / 技能 chip 仍是 C 类。真机截图未重跑。

### 8.38 思考块复在：**桌面端的类名会把人读反**（2026-10）

**为什么这一轮做它**：用户点名继续 [`ui-parity/12-reasoning-and-stream.md`](ui-parity/12-reasoning-and-stream.md)。
那一篇的状态写着「B4 已落地」，所以本轮不是重做，而是**拿桌面端源码逐行对一遍**，
再把这轮新增的真机截图当成证据。一共找到三处，其中一处是**方向错了**。

**① 箭头显隐反了（真 bug）**

桌面端的规则藏在两个文件的交叉处：

```scss
.collapsed-icon { opacity: 0; transform: rotate(-90deg);
  &.collapsed { opacity: 1; transform: rotate(0deg); } }
```
```tsx
<CollapsedSvg className={`collapsed-icon ${showReasoning ? 'collapsed' : ''}`} />
```

`.collapsed` 这个类是**文本展开**（`showReasoning`）时加上的 —— 所以真实规则是
**展开态常显 ▾、文本收起时 `opacity: 0`（悬停标题行才出现 ▸）**，与类名字面意思相反。
B4 时按类名反推成「收起态常显」，真机图对照桌面端才发现。顺手把 `transition` 收窄成只有 `transform`：
桌面端的 `opacity` 本来就是瞬时的（`transition: transform .2s`）。

**教训**：遇到「状态类名 + 嵌套规则」时，**反查是哪个表达式在加这个类**，别从名字推语义。

**② 气泡列多了一个 `gap: 6`**

桌面 `.message-body` 是纯 `flex-direction: column`，间距全由孩子自己给：`.reasoning-block { margin: 0 0 4px }` /
`.message-content-more { margin: 2px 2px 0 auto }` / `.message-actions { margin-top: 4px }`。
本端那一列写了 `gap: 6`，于是三处变成 6 / 8 / 10。去掉 `gap` 就回到 4 / 4 / 2 ——
两条 `expectPt` 钉住了「思考块底→气泡顶 4」与「气泡底→动作条顶 4」，加回 `gap` 立刻变红。

**③ 用时少 2pt**：`.reasoning-elapsed { margin-left: 2px }`（`gap: 4` 之外再加）。

**真机图（第一次用「看图」把思考块看完）**：`nsh test src/dev/shots.test.tsx --target windows`
新增三条 —— `reasoning-collapsed`（收起态：只有一行「思考过程」，**没有箭头**）、
`reasoning-expanded`（▾ 常显 + 正文 40% 不透明仍读得出 + 左侧竖线）、
`reasoning-streaming`（「正在思考…」+ 竖线 + **7×20 光标贴在最后一行末尾**）。
这一张顺带把 12 篇 DoD 里三个「未看」的项给出了答案：亮色档 40% 可读、光标位置对、
展开 / 收起两种形态的样子；深色档那一轮未看 —— **已在下两轮补上，且发现「没有切深色的通道」这句是错的**（见 §8.40）。

**真机图才看得见的一条新差异**：单句里的 `\n` 在桌面端因 `white-space: pre-wrap` **保留成换行**，
本端 Markdown 把它当软换行合并成一个空格 —— 「先看一下时间。\n再决定要不要改文件。」在一张图里就是一行。
→ 已在下一轮做掉，见 §8.39。

**另一条已知差异（不改）**：桌面端在「没有正文」时**整行标题都不渲染**（`{showContent && …}`），
它那句「思考中...」实际走不到；本端保留一行「正在思考…」—— 那是「模型在动」的唯一文字说明，
且占的是标题行本来就有的高度（正文到达时不跳）。记 12 篇 §8 第 3 条。

**门禁**：`nsh test` **273 全过**（原 271：+`shots.test.tsx` 两条真机图，无头下只跑导航；
`host-shell-harness` 的思考块用例新增箭头三态与两条间距断言，用例数不变）、
`nsh check` / `nsh build` / `assert-isolation` 均通过；真机 `shots.test.tsx` **13/13**。

### 8.39 正文软换行：框架会把单个换行并成空格（2026-10）

13 篇 §9 第 12 条一直挂着「未做」，理由写的是「影响全部消息正文，值得单独一轮」。这一轮就干它。

**① 先探针后写码**。`TextView` 的 `MarkdownOptions` 没有 soft-break 开关，能用的只有硬换行，
但「哪种写法才算硬换行」只能问框架：在 `ui-probe` 里挂三份同宽（300）的 `TextView`，量高度就完了 ——

| 源 | 高度 | 结论 |
|---|---|---|
| `第一行\n第二行\n第三行` | 22（一行） | 单换行被并成空格 |
| 行尾两个空格 | 66（三行） | ✅ 硬换行生效 |
| 行尾反斜杠 | 66（三行） | ✅ 也生效（选了前者：失败模式是「变回空格」而不是「露出一个 `\`」） |

顺手记一条框架事实：**硬换行的无障碍文本里是 `\n`**（`app.texts()` 直接回报），
而软换行是一个空格 —— 这给了一条无头的判据（`host-shell-harness` 的「正文：单个换行」用例）。

**② 写的是判据，不是正则替换**。`domain/soft-break.ts` 只给「相邻两行都是纯段落续行」加行尾两空格，
六类一律不动（都有单测）：围栏代码（含**未闭合**：流式到一半时后面全是代码）/ 列表 / 表格 / 标题 /
引用 / 分隔线与 setext 下划线；再加一条「行首带空格或 tab 的不碰」—— 列表项的续行、缩进代码、
围栏缩进都在这条上被批量排除。`\r\n` 原样还回去（不餐掉一个字节），且函数是幂等的。

**③ 三处调用点**：消息正文、思考正文、摘要卡（都走 `TextView` 的 `markdown`）。
`fenced()` 的产物不套（整块是代码，没有段落）；

**④ 验证分三层**（这类排版差错在类型检查 / 构建 / 原有用例里全是绿的）：

- 框架层：`ui-probe` 的「软换行」用例（三份样本量高度）；
- 逻辑层：`domain/soft-break.test.ts` 七条（段落 / 空行边界 / 两种围栏 / 未闭合 / 块开头 / 幂等 / CRLF）；
- 渲染层：`host-shell-harness` 新一条「正文：单个换行」（无障碍文本里带 `\n`）+ 思考块用例新增
  「展开后块高 - 收起时块高 = 42pt = 4（列 gap）+ 36（两行）+ 2（段落下距）」—— 只画一行时是 24pt，量得出来；
- 真机：`messages` 图里「完事。/ 顺手把 clippy 也跑一遍。」是两行，`reasoning-expanded` / `reasoning-streaming`
  两张图里的思考正文也都是两行（后者光标仍贴在**最后一行**末尾）。

**⑤ 不覆盖的两处**：引用块内的段落、松散列表项里的段落。它们的行首带 `>` 或缩进，与围栏里的代码
长得一样 —— 靠行首分不开，硬支持就会在引用里的代码块中间插换行（比不换行难看得多）。记 13 篇 §9 第 12 条。

**门禁**：`nsh test` **282 全过**（原 273：+`soft-break.test.ts` 7 条 / `ui-probe` 1 条 / `host-shell-harness` 1 条）、
`nsh check` / `nsh build` / `assert-isolation` 均通过；真机 `shots.test.tsx` **13/13**（图未变多，只是内容对了）。

### 8.40 深色档：「没有通道」是假阻塞，且它藏了一处真差（2026-10）

十多篇 DoD 都挂着同一句「深色档未看 —— 本端没有用例层切深色的通道」，`00 §4.2` 还把它写成了
「走 app 自己的路径：设置 → 外观 → 深色 → 保存」。**这句是错的。**

`nsh/test` 的 `OpenOptions` 第一个块里就有 `colorScheme`；运行期还有 `app.setColorScheme('dark')`
（文档原话：“Switches the system's appearance to `scheme`, as the user does”）。它换的是**系统外观**，
而本端主题默认 `system`（`index.tsx` 启动时 `setColorScheme(theme)`），所以一条参数就到深色。
当时记错的原因大概是：拿 app 侧的 `nsh.setColorScheme()` 在用例里调，那当然到不了被测量的一侧。

**探针**（一次性）：先只量一个值 —— 助手气泡的 `backgroundColor`。亮 `#f1f1f3e5` / 暗 `#31324495`，
两个值都取到就说明换肤真的落到渲染上了。然后固化成两条：

- `host-shell-harness` 的「深色档：系统外观变深时 token 真的重算」——两次 `open`（只差 `colorScheme`）
  比气泡底色；只断「变了」，不写死色值（色值是 `theme.json` 的事）；
- `shots.test.tsx` 六张深色图：`dark-messages`（气泡 / 思考 / 工具行）、`dark-diff`（增删两档底色）、
  `dark-markdown`（代码块 / 引用 / 表格 / 列表）、`dark-composer`（容器层次 / 描边 / 发送键）、
  `dark-settings`（选中块 / 开关 / 吸顶）、`dark-choice-card`（待应答卡卡底）。

**看完的结论**：七处都没毛病 —— 思考正文 40% 仍读得出、竖线在；diff 的增 / 删底色不发光也不糊；
图标全跟随主题；空输入发送键 0.5 透明（取到 `#504c97`，就是 `primary` 半透明的混合）；
待应答卡卡底 `secondary` 取到 `#181825`，确实比页面底 `#1e1e2e` 暗 —— 卡是「沉下去」而不是浮起来的。
两处差点被当 bug 的：

1. **助手气泡与代码块几乎同色**（`#31324495` 混出来 ≈ `#2a2b3c`，代码底 `#282c34`）—— 桌面端自己就这两个值，
   代码底**不分明暗**（`--code-body-bg` 两档同值），靠 1px 描边分层；
2. **工具输出块比卡片亮** —— 同上，是「代码底永远深色」在暗色页上的必然结果。

**修掉的真差：「回到最新」圆钮的碟面**。B3 当时用的是**不透明 `background`**（理由写在 10 篇：
深色下保证图标可读、不让正文透出来）。亮色看不出问题（白上的白），深色下一量就露馅：
碟面与页面同色，只剩一个描边飘着。桌面端用的是 `--primary-fg-opacity`（亮 `#ffffff80` / **暗 `#00000080`**）
+ `backdrop-filter: blur(4px)` —— 深色那档是**黑**，所以碟面比页面更暗、看得见。
修法：`theme.json` 新增 `primary-fg-opacity`，调用点改 `bg-primary-fg-opacity` + `backdropFilter: 'blur(4px)'`。

**门禁**：`nsh test` **288 全过**（+1 条深色档断言、+5 条深色截图用例）、`nsh check` / `nsh build` / `assert-isolation` 均通过；
真机 `shots.test.tsx` **18/18**（19 张图）。

### 8.41 输入区占用环：15 篇里最后一条「建议不做」（2026-10）

15 篇 §3.5 挂着「**建议不做**」，理由是「收益只是看见占用、成本是一个自己画的环 + tooltip，
而且会让输入区更拥挤」。真做下来只花一天，且那条成本评估错在两点：

1. **画环不难** —— `nsh` 有 `Canvas`（记录式 2D context），一条 `arc` + `lineCap` 就能表达桌面端
   SVG 的 `strokeDashoffset`（含圆头端帽、满环切 `butt`、`createLinearGradient` 的斜向光泽）；
2. **数据早就在** —— 压缩面板用的 `context` 命令已经回了 `percent` / `tokensText` / `windowText` / `mode`，
   本端不需要拿比例再算一遍（铁律：闸与口径都在 Rust）。

**先探针后写码**（同 B12 / B13）。`Canvas` 四条假设一次钉死，因为前三条错了都不报错、只表现为「环不动」或「点不到」：

| 假设 | 结果 |
|---|---|
| 无头里有 layout（能不能用 `app.layout` 断言尺寸） | ✓ 30×30（真机是 DPR 下的 30.4，要取整比） |
| 外层按钮能接住点击（`press` 打得到） | ✓ |
| **`draw` 里读的 signal 变了会不会重画** | ✓ 62% 橙 → 95% 红（这条最要紧） |
| `transform` 会不会作用到画布（压缩中旋转 / 悬停缩放靠它） | ✓ 50% 半环 + `rotate(180deg)` 后缺口从 6 点转到 12 点 |

**四条实现约束**（都已写进代码注释）：

1. **`ratio` 必须传函数**（`ratioOf`）：`draw` 只在自己读过的 signal 变化时重跑 —— 传数字进去时父组件
   重渲染不会重画，环会停在旧占用上；
2. **端帽补偿与桌面端同一口径**：可见弧长先减一个线宽（`dashOffset = rawGap + STROKE` 的等价物），
   占用 < 5% 时补偿吃光、什么都不画；
3. **`context` 是全局一个 signal**：切会话时它到 `openSession` 结尾才清，环必须校验 `sessionId`，
   否则旧值会画到新会话上；数据由 `openSession` 结尾顺手拉一次（不 await），
   这样「切会话」与「一轮结束重拉会话」两条路就都有值；
4. **`loadContext` 不再往外抛**：它现在是常驻的（不再只由面板手动触发），一次读失败不能把异常抛进
   切会话 / 一轮结束的收尾链（那会打断排队放行）。

**三档颜色与真机图**：替身引擎按会话给三档占用（s2 45% / s3 62% / s1 85%），拍了两张 ——
`token-ring`（蓝，45%）与 `token-ring-critical`（红，85%）；中间那档由 `domain/token-ring.test.ts` 钉分界
（`>60%` / `>80%`，严格大于，与 `ringColor` 同一套比较符）。
深色档看 `dark-composer`：环随主题重算（`color()` 在 `draw` 里读，是 reactive 的），但轨道 `border`
（`#2c2c30`）在容器底（`#313244`）上几乎看不见 —— 桌面端同样如此（同吃 `--border-color`），不是偏差。

tooltip 也验了（它是环唯一能读到**具体数字**的地方，环本身不带字）：`hover` + 600ms 后
「90k / 200k tokens（45%）」与「点击压缩」两行真的出现在屏幕上。

**门禁**：`nsh test` 全过（+3 条纯函数单测、+1 条界面用例）、`nsh check` / `nsh build` / `assert-isolation` 均通过；
真机 `shots.test.tsx` **20/20**。

**两条验证缺口（诚实标注）**：

1. **「压缩中再点 = 取消」没有单测** —— 替身引擎的 `compress` 恒立即返回，造不出「压缩中」那一帧；
   代码路径只有 `if (compressing()) cancelCompress()` 三行，风险低但不等于验过；
2. **压缩中的旋转只看了代码，没看真窗口** —— 真机截图是静止帧，旋转 / 呼吸（`RING_SPIN_*`）没有像
   `motion-shots.test.tsx` 那样「拍两帧比字节」（那里同样因为替身引擎没有可复现的压缩中状态而做不了）。

### 8.42 模型气泡：Popover 能用，但 Escape 抢不过框架（2026-10）

15 篇 §1 小差异第 3 条挂着「点模型按钮开主区面板」，理由是 `model-panel.tsx` 头注释里那句
「一期没有通用弹出层（`Overlay` 要自己管锚点与关闭时机）」。**这个前提是错的**：`nsh/base` 有
`Popover` —— 锚点、点外关闭、Escape、另一侧没空间就翻转、跟随触发器滚动、进出场 class、`onPosition`
回报落位，全在。

**探针（临时文件，用完删）钉死四条**：

| 假设 | 结果 |
|---|---|
| 无头里 Popover 能开、内容进无障碍树、点得到里面的项 | ✓ |
| 检索框聚焦时 `keymap.bind('up'/'down'/'enter', { when: 'always', overFocused: true })` 能收到 | ✓（Enter 还把输入框自己的 submit 抢走了，不会顺手提交） |
| Escape 能不能到 keymap（做桌面端的「第一下清词」） | ✗ **框架的 Popover 先消费**；`closeOnEscape={false}` 只让它不关，键仍到不了业务层 |
| 点外面关闭 | **真机 ✓ / 无头 ✗** —— 界面用例不能拿它当判据（会永远红） |

**落地**：`ui/popover.tsx`（只管外观：宽 300 / 圆角 10 / 1px 描边 / `popover` 底 / `0 -4px 30px`）；
`screens/host/model-picker.tsx`（检索、分组、↑↓ 与 Enter、当前项勾、没密钥禁用、底部入口）；
`domain/model-options.ts`（过滤与拍平，**镜像**桌面端 `modals/model-options.ts`，6 条单测钉住
「供应商名命中整组保留 / 只留模型名命中的 / 空组只在过滤时去掉 / 顺序不重排 / `start` 对齐」）。

顺手修的一个真问题：**模型清单以前只在打开主区面板时才拉**。气泡从输入区直接开，所以改在
`store.open()` 的 `status='ready'` 之后拉一次（`void`，失败不拦启动）。

**取舍**：Escape 直接关（差异 17）、清词用 ×；光标滚动用 `scrollToIndex({ viewPosition: 0.5 })`
（行高固定 30，居中不跳），桌面端是「只滚到看得见」；推理强度与 Provider 管理仍在主区面板。

**门禁**：`nsh test` **302 全过**（+6 条纯函数单测、+1 条界面用例、+1 张真机图）、真机 `shots` **21/21**。

### 8.43 通用设置四项：三条通道 + 一条「没有通道」（2026-10）

桌面端「通用设置」那一页里 NSH 能对的只有四项：**语言 / 主题色 / 字体大小 / 界面缩放**
（运行日志是卖点，这轮不做）。前三条先探针验过再写码，第四条探完发现**没有通道**，于是不摆控件。

#### 探针（scratch 两个文件，验完已删）

| 问 | 答 |
|---|---|
| `setTheme()` 能不能在运行期换主题 | ✓ 能，但它是**整份替换**：只传 `{ light: { primary: '#c2410c' } }` 后 `bg-primary` 变橙，而 **`bg-card` 从 `#fafafa` 掉回 `#ffffff`**（shadcn 默认） |
| 字号能不能用 signal 驱动 | ✓ `fontSize: 13 * scale()` 随 signal 从 20 → 28（重排，不是重建） |
| `t()` + `addTranslations` + `setLocale` | ✓ 运行期即时生效（`en-US.probe.hello` → `Hello`） |
| 有没有全局缩放 | ✗ `nsh` 8.1 只有 `setColorScheme` / `setTheme` / `setLocale` / `setSnapToWindowMargin` |

#### 落地

- **主题色**：`scripts/gen-theme.mjs` 把 `theme.json` 生成成 `src/theme/base-theme.ts`
  （门禁跑 `node scripts/gen-theme.mjs --check`）；`src/theme/accent.ts` 拿全量再叠 8 个派生 token。
  **默认色算出来必须等于 theme.json 里现有的 16 个值**（亮/暗 × 8）—— 那条单测就是镜像精度的唯一保证。
  设置页：9 个色点 + hex 输入 + 恢复默认（没有原生取色器：nsh 无 `input[type=color]`）。
- **字体大小**：`ui/tokens.ts` 的 `FONT_LEVELS` 三档逐项照 `theme.scss` 的 `[data-font-size]` 三组；
  `font(tier)` 读全局 signal。51 处写死 `fontSize: N` 归到档位；`button.tsx` 的 `SIZE` 与
  `markdown.ts` 的 `CODE_SIZE` 从模块顶层搬进函数（否则取到加载时那一档）。
- **语言**：`copy` 改成 Proxy（读取时按 `locale()` 取表），`copy-en.ts` 与中文表**逐键对齐**
  （`CopyTable = typeof copyZh`，漏一条编译就红）。`setHostLocale()` 同时调 `setLocale()`（让 `Intl` 跟上）。
- **界面缩放**：不做。真做只能把尺寸乘系数（几百处，漏一处就是“一半大一半小”），
  或等框架给全局 scale / density。

#### 两个坑（都只在特定操作下才暴露）

1. **effect 会把即时预览刷回库里的值**：外观四项在 `index.tsx` 一条 effect 里套，而设置页是
   “预览 + 保存才落库”。点 English 后日志里是 `setHostLocale en-US` 紧跟两次 `zh-CN` ——
   界面看着就是“点了没反应”。修法：effect 里记“上次应用过的快照引用”，同一个引用不再重复套。
2. **模块级常量表读 `copy` 会被钉死在加载语言**：`settings-sheet.tsx` 的 `GROUPS`、
   `search-panel.tsx` 的 `ROLES`、`settings-rules.tsx` 的 `KINDS`、`messages.tsx` 的 `CODE_ACTIONS`
   全改成函数 / `computed`。

#### 验证

- 单测：`theme/accent.test.ts` 5 条（默认色对拍 / 只换 8 个 token / 空串与非法色 → null /
  `normalizeHex` / 前景按对比度选）、`domain/hex-color.test.ts` 3 条、`domain/copy.test.ts` 2 条、
  Rust `appearance_keys_round_trip` 1 条。
- 界面用例 1 条：语言即时切（**含左列分组**）+ 主题色即时预览与恢复默认 + 字号三档重排 +
  非法 hex 红字提示且不提交。
- 真机三张：`settings-general` / `settings-general-en` / `settings-general-dark`。看图发现两处并当场修：
  ① 选中色点只有“变大”没有环（外层环与内层块同色，连成一团）→ 内层同步缩 4，空出 2pt 背景缝；
  ② 英文左列截断（`Security &…` / `Requests &…`）→ 英文分组名收短（`Security` / `Requests` / `Data` / `Search` / `Models`）。

#### 两条验证缺口（诚实标注）

1. **没有真机验过“重启后仍生效”**：`hostSettings` 是替身引擎的内存表，真机图只证明“当场生效”；
   落库路径由 Rust 单测 + `commitOf` 单测盖住。
2. **测试侧读不到界面侧的语言**：`hostLocale()` 在 test bundle 与 app bundle 各一份（同进程也不行）——
   界面用例只能断言屏幕文本，不能断言模块状态。

**门禁**：`nsh test` **317 全过**、`gen-theme --check` / `assert-isolation` 通过、`nsh build` 出包 536.5 KB js、
真机 `shots` **24/24**（新增三张通用图）。




