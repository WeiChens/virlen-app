# AGENTS.md — Virlen 项目总览（路由 · 动手前必读）

> 本文件是本仓库的**事实来源（source of truth）**，面向 AI 编码代理与人类协作者。
> 2026-10 起本文件**只保留「路由 + 铁律 + 安全红线」**：原先那份 974 行的单文件已按主题拆进 `docs/agents/`，
> 每一节的**原 §号保持不变**（源码注释与文档里大量「见 §11.47」式引用仍然有效）——先按下面的表定位，再读对应分册。
> 与 `README.md` 冲突时以本文件 + 代码现状为准（README 存在若干过期描述，见 §11.3）。
>
> **维护约定**：新增内容一律写进对应分册（找不到合适的就新建一册，并在下面的表里登记）；本文件只维护「地图 + 铁律 + 安全红线」。
> **动手前必读**：下面「铁律」与「安全红线」两节。

**一句话**：**Virlen（未霖）**是基于 **Tauri v2** 的跨平台 **AI Agent 桌面客户端** —— 不是聊天壳，而是「**可扩展的 Agent 运行平台**」：多模型接入、39 个工具（**已全部 Rust 原生**）、本地视觉 / RAG / Skill、多层安全，以及一套 **Rust 实现的 Agent 引擎**（`virlen-core`，GUI 与 headless CLI 共用）。
抓住四条主线：**内核是「Agent 循环」**（§4）· **能力靠「工具」扩展**（§5.2）· **安全贯穿全文**（§5.4 / §8）· **引擎只有一份（Rust）**（§5.1 / §11.37）。

## 分册地图（按主题找；§11.x 各条标题在分册内以 `**11.x` 起头，直接搜编号即可）

| 分册 | § | 覆盖 | 什么时候读 |
|---|---|---|---|
| 本文件 | §6 · §8 | 铁律 · 安全红线 | 每次动手前 |
| [`agents/01-overview.md`](agents/01-overview.md) | §0–§4 | 导读 · 项目是什么 · 技术栈全景 · 六边形分层 · 一次对话的运行时全景与事件契约 | 第一次接触本项目；建立全局观 |
| [`agents/02-subsystems.md`](agents/02-subsystems.md) | §5.1–§5.8 | 引擎 · 工具系统 · 持久化与配置 · 安全四道闸 · Provider / 搜索源 · 视觉 / RAG / Skill · 前端 UI 与状态 · 埋点 | 改某个子系统前的第一站 |
| [`agents/03-phone-core.md`](agents/03-phone-core.md) | §5.9 之一 | 装配入口 / 生产接线 / 传输 / 落盘 / 文件表 / 依赖方向 / 服务状态机 / 链路自愈对账 / 重连令牌 / 推送时机 | 改手机控制的链路与配对 |
| [`agents/04-phone-interactions.md`](agents/04-phone-interactions.md) | §5.9 之二 | 待应答交互注册表 / 终态通知 / 运行结束收敛 / JS 桥接 / 运行时状态 / Agent 选择 / 工具消息下行四字段 / runningTools / 默认打开哪个会话 | 改手机端交互、审批、消息投影 |
| [`agents/05-phone-files.md`](agents/05-phone-files.md) | §5.9 之三 | 工作目录文件（浏览 / 下载 / 上传 / 编辑 / 引用）/ 压缩方式 / 界面字号 / 依赖形态 | 改手机端文件域与展示口径 |
| [`agents/06-pitfalls-toolchain.md`](agents/06-pitfalls-toolchain.md) | §11.1–§11.13 · §11.54–§11.82 · §11.88 · §11.114 · §11.117–§11.124 · §11.130–§11.136 · §11.144–§11.145 | 环境 / 工具链 / 桌面端集成：中文编码与沙盒限制 · 前端工程 · ConPTY / 终端 · 右侧面板与标签页 · 3D 预览 · git 浮层 · MCP 工具与白名单 · 内存与流式性能（renderer 内存、启动白烧、流式派生、Markdown 重解析）· CI 构建 · 焦点与会话窗口 · Provider 编辑弹窗模型 id 去重（React key）· 焦点调试日志清理 | 环境和桌面端集成踩坑 |
| [`agents/07-pitfalls-cli.md`](agents/07-pitfalls-cli.md) | §11.14–§11.27 · §11.90–§11.113 · §11.125–§11.129 | CLI / TUI：workspace 拆包与配置下沉 · TUI 重做（备用屏 / 面板 / 鼠标 / 拖选 / diff / 搜索）· 主题与键位数据化 · `UiState` / `app` 拆分 · 行缓存与 rev · 事件消费闭环 · 会话清单与 `/agent` `/cd` | 动 `src-tauri/virlen-cli`、core 目录结构或 TUI |
| [`agents/08-pitfalls-quality.md`](agents/08-pitfalls-quality.md) | §11.28–§11.36 · §11.83–§11.85 · §11.89 · §11.115 · §11.137–§11.143 · §11.146–§11.150 | clippy 与 CI 门禁 / CLI 打包 · 三类 CI 失败 · 启动链 · 压缩（旁路能力错误条 / 可取消 / 自动阈值 / 点停止不触发 / 链式压缩遮罩只留最新一代摘要）· 自动继续 / 自动回应（联动 + 弹窗倒计时 + 设置改动后重判 + 超阈值压缩续跑 + 会话级配置 / 默认 30 / 直接开关 / 压缩时机校准 / 新对话页可设 / 输入框入口改「方框描边」一体化按钮 + 配置弹窗）· MCP 设置页卡片网格改版（点卡片开弹窗，诊断 / 改名 / 重连 / 删除收进弹窗）· 侧边栏文件面板读写监听去掉黑白名单 / 工作目录限制 | 改 CI、打包、启动链、压缩与恢复、自动继续、MCP 设置页 |
| [`agents/09-pitfalls-engine.md`](agents/09-pitfalls-engine.md) | §11.37–§11.41 · §11.50–§11.52 · §11.86–§11.87 · §11.116 | 引擎与提示词 · 请求组装前的工具协议清洗 · 交互 / 长耗时工具的可取消性 · 左右对比 diff 选区与右键菜单 · 重试与「余额不足」人话 · 流式 IPC 合批 · 断线续传 | 改引擎、Provider 请求体、账本与费用、消息协议与取消 |
| [`agents/10-pitfalls-phone.md`](agents/10-pitfalls-phone.md) | §11.42–§11.47 | 手机端文件面板两坑 · 编辑文件三坑 · 共享包契约四坑 · 默认会话 · 并发恢复 400 | 改手机端 UI 或共享包 `virlen-remote` |
| [`agents/11-background-service.md`](agents/11-background-service.md) | §11.48–§11.49 | 后台服务（工具 / 视图 tab：左终端 + 右列表 / 全局视图 / 结束通知）· 埋点采样用例 · 托盘与后台工作 | 改 `service` 分类、后台服务视图或托盘 |
| [`agents/12-commands.md`](agents/12-commands.md) | §7 · §9 · §10 · §13 | 常用命令与验证基线 · 手册速查（新增工具 / Provider / 搜索源 / Skill）· 前端约定 · 提交与协作（含提交前自查清单） | 每次动手前查命令、口径与提交要求 |
| [`agents/13-locate-table.md`](agents/13-locate-table.md) | §12 | 快速定位表（「我要做的事 → 去哪里」，按功能域列出落点） | 知道要改什么、不知道文件在哪 |
| [`mcp-plan.md`](mcp-plan.md) | — | MCP 客户端：协议层 / 引擎接入 / 审批闸门 / 工具卡片 / 白名单可见性方案与落地偏差 | 接 MCP 服务器、改 `mcp/` 或 MCP 审批 / 卡片 |
| [`hooks-plan.md`](hooks-plan.md) | — | Hook 插件（进程内脚本，rquickjs）：TypeScript 脚本契约 / `hooks[]` 挂载点 / 白名单原生接口 / 沙盒边界 / 请求头保留红线 / 引擎接线点 / 脚本编辑器与类型声明 | 改 `hooks/`、插件脚本契约或原生接口、设置页插件编辑器、请求头注入或 rquickjs |
| [`cli-tui-product-plan.md`](cli-tui-product-plan.md) | — | CLI TUI 产品优化：工具块 / diff / thinking 折叠 / 会话内搜索 / 撤销 / 排队 / 主题与帮助浮层 / 会话管理；含**键位总表（唯一源）**、文案清单、逐 Wave 验收清单 | 改 `virlen-cli` 的**呈现与交互**（`tui/view/*`、`tui/state/*`、`tui/input.rs`）或决定下一个 TUI 功能 |
| [`cli-tui-runtime-plan.md`](cli-tui-runtime-plan.md) | — | CLI TUI 第三轮：事件清单**双向对账** / `retrying` `tool_progress` 闭环 / 工具行耗时 / CSI 2026 逐帧同步 / 剪贴板与 kill ring / `/sessions` 搜索 / 上下文百分比分级 | 改 CLI 的**引擎事件消费**（`tui/sink*.rs`、`tui/state/event.rs`）或**终端集成**（`tui/term.rs`、剪贴板、同步输出） |
| [`cli-tui-tech-plan.md`](cli-tui-tech-plan.md) | — | CLI TUI 技术优化：`contract-v1..v4` / T0 帧断言护栏 / `UiState` 与 `app` 拆分 / selftest+golden+perf 基建 / 主题键位数据化 / profiling；含**并行执行矩阵与文件所有权** | 改 `tui/` 的**结构与管道**（`tui/state/mod.rs`、`tui/app*`、`tui/sink.rs`、`tui/term.rs`、`tui/theme.rs`）或加 TUI 自动化测试 |
| [`prune-digest-plan.md`](prune-digest-plan.md) | — | 工具剪枝（`prune`）：每工具一行调用摘要 `name(ok\|error), detail` / `ToolDigest` 抽象与分派 / 39 个工具的 detail 规格 / 边界与测试清单 | 改 `compress/prune.rs` 或 `native_tools` 的调用摘要 |
| [`adjudicator-plan.md`](adjudicator-plan.md) | — | 裁决器抽象（一次性非流式模型调用 → 结构化结论：`Adjudicator` / `adjudicate` / 用量与钩子口径）+ AI 自动回应（默认关；开关 `autoRespondEnabled`，**开自动继续即联动生效** `auto_respond_active`；**弹窗 + 倒计时** `autoRespondTimeoutSeconds` 到点自动结算 / 兜底；取消 / 安全边界；测试清单） | 改 `agent/adjudicator/`、自动回应开关 / 倒计时、裁决提示词或新增裁决器 |
| [`auto-continue-plan.md`](auto-continue-plan.md) | — | 自动继续（**已实施**，落地与偏差见 §16）：停止点（到触发线）或超硬阈值时（轮次边界）压缩 + 自动注入「继续」消息；`AutoContinueAdjudicator` 选压缩方式 + **60% 强制摘要规则**；**会话级配置** `Session.autoContinue`（`enabled` / `maxRounds` 默认 30 / `stopPrompt`，按会话隔离）；与自动回应 / 硬阈值 / TS 自动压缩的关系；新事件契约与测试清单 | 实现自动继续、改自动压缩触发 / 压缩方式裁决，或新增「继续」类事件 |

> ⚠️ 已知缺口：`agents/14-git-management.md`（§5.10 源代码管理 · §11.53 实施坑）与 `docs/git-management-plan.md` 被本表、`13-locate-table.md` 与大量源码注释引用，但仓库里**没有这两个文件**（git 历史中也从未提交过）—— 需要时按 `13-locate-table.md` 的 git 行 + 源码注释补写。

## 铁律（§6）—— 改代码前必读，违反将导致行为分叉 / 静默失效

1. **引擎语义只在 Rust，但被回调的 TS 须同语义**：聊天循环 / 工具执行 / 压缩 / 标题全在 `src-tauri/virlen-core/src/agent/*`（TS 引擎已移除）。
   改「LLM 轮次 / 工具执行 / 暂停恢复 / 迭代验证 / 撤销语义」只需改 Rust；但**被 Rust 回调的 TS 部分**（工具执行器 / Gemini provider / 提示词组装 / `AgentEventType` 契约）仍须与 Rust 逐字对齐。
2. **事件契约不可擅自改名**：`AgentEventType` 是四方共享契约（TS 类型 → TS emit → Rust emit → chat-service 处理），新增必须四处一致。
3. **引擎不碰前端 store**：Rust 引擎由 `SessionRepo` 内部直落 SQLite（先落库再 emit），前端只消费 `onEvent` / `agent:events`（批量信封，`events: [{ sessionId, event }]`，见 §11.87）。
4. **新增 Tauri 命令必须注册**：`src-tauri/src/lib.rs` 的 `tauri::generate_handler![...]`，否则前端 `invoke` 静默 404；涉及权限还要看 `src-tauri/capabilities/default.json`。
5. **工具是「定义 + 原生实现」两层，且两边各只有一份**：定义在 Rust 侧权威源 `src-tauri/virlen-core/src/agent/tool_defs/definitions.json`；**执行全部在 Rust 原生实现**（`agent/native_tools/*`，39 个工具一个不少）。前端只注册 **UI 文案**（`toolRegistry.registerLabel`，集中定义在 `src/infrastructure/tools/labels.ts`，读取走异步 `listDefinitions()`）。**不要在任何一侧另写定义体，也不要再写回 TS 执行器**（那两份手写投影与 `agent:tool-request` 桥已于 2026-10 删除）。守卫：`src/tests/contracts/tool-defs-contract.test.ts` + `native_tools/mod.rs` 的名单对账单测。
6. **写操作必须先过安全校验**：JS 侧 `securityService.resolveSafePath/isPathAllowed`，Rust 侧 `native_tools::resolve_safe_path / is_path_allowed`，两侧规则必须等价。禁止绕过。
   路径展开（`~` / `%USERPROFILE%`）与 canonicalize 规则**必须共用同一实现**：`src-tauri/virlen-core/src/sandbox/paths.rs::expand_user_path`（前端经 `canonicalize_path` 命令走同一函数）。禁止在任一侧另写一份，否则黑名单条目会在默认引擎下静默失效。
   **例外（2026-12-25 用户定，§11.150）**：用户本人在侧边栏打开的文件的读 / 写 / 监听（`workspace-file-service.ts`）及 markdown 本地链接不走这套 —— 黑白名单 + 工作目录限制是给 AI 工具的；AI 工具、手机端 bridge、文件树写操作（`file-transfer-service.ts`）仍照旧。
7. **业务文案走 i18n**：`t('中文')`（中文即 key），变量模板用 `tpl('已删除 $__count__ 个会话', {count})`；新增 UI 文案必须同步 `src/ui/i18n/lang/en-US.json`。
8. **最小改动**：不改动与任务无关的代码；顺手重构要单独说明。
9. **中文注释是本项目风格**：文件头写职责，关键分支写「为什么」而非「做了什么」；同一要点不在同一文件里重复（重复即合并，保留证据：数字 / 文件名 / § 引用）。
   **风险标记 `⚠️` 按分级保留**，三类之外的说明一律不加标记、并压到 1–3 行：
   - **① 安全 / 权限 / fail-closed**：脱壳门禁、只读拒绝、`deny` 优先、密钥红线、fail-closed 兜底；
   - **② 契约与铁律同步义务**：`AgentEventType` 四方契约、铁律 1「改一边必须同步另一边」、逐字一致约束、隐式的成对 / 顺序契约；
   - **③ 跨实现镜像 / 唯一源**：唯一权威源、两份镜像必须同步、禁止再写一份。
   纯实现细节（`#[allow]` 的理由、`cfg` 门禁取舍、估算 / 计数口径、字段可见性、性能取舍）不加标记；已失效的表述（所描述的实现已被移除）直接删掉，不要留着「当时的理由」。
10. **不用 `git push --force`、不重写历史、不动 `dist/`、不删别人的文件**。

## 安全红线（§8）

- **AI 代理自我约束**：不读取 `.env`、`*.key`、`~/.ssh/` 等敏感文件；文件写入限制在工作区；删除文件用**回收站语义**（`trash`）而非硬删；破坏性操作（删库、清空会话、批量重命名）先向用户确认。
- **安全四道闸**（实现见 §5.4）：路径白/黑名单、只读拒绝、脱壳门禁、fail-closed 兜底 —— 详见 `agents/02-subsystems.md`。
