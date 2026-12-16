# AGENTS.md — Virlen 项目总览（路由 · 动手前必读）

> 本文件是本仓库的**事实来源（source of truth）**，面向 AI 编码代理与人类协作者。
> 2026-10 起本文件**只保留「路由 + 必读约束」**：原先那份 974 行的单文件已按主题拆进 `docs/agents/`，
> 每一节的**原 §号保持不变**（源码注释与文档里大量「见 §11.47」式引用仍然有效）——先按下面两张表定位，再读对应分册。
> 与 `README.md` 冲突时以本文件 + 代码现状为准（README 存在若干过期描述，见 §11.3）。
>
> **维护约定**：新增内容一律写进对应分册（找不到合适的就新建一册，并在两张表里登记）；
> 本文件只维护「地图 + 铁律 + 安全红线」，不要再往这里堆细节。
>
> **动手前必读**：下面「铁律」与「安全红线」两节（全文照旧留在本文件）。

**一句话**：**Virlen（未霖）**是基于 **Tauri v2** 的跨平台 **AI Agent 桌面客户端** —— 不是聊天壳，而是「**可扩展的 Agent 运行平台**」：多模型接入、可插拔工具（39 个，**已全部 Rust 原生**）、本地视觉 / RAG / Skill、多层安全，以及一套 **Rust 实现的 Agent 引擎**（`virlen-core`，GUI 与 headless CLI 共用）。
抓住四条主线即可：**内核是「Agent 循环」**（§4）· **能力靠「工具」扩展**（§5.2）· **安全贯穿全文**（§5.4 / §8）· **引擎只有一份（Rust）**（§5.1 / §11.37）。

## 分册地图（按主题找）

| 分册 | 覆盖 | 什么时候读 |
|---|---|---|
| [`agents/01-overview.md`](agents/01-overview.md) | §0 导读 · §1 项目是什么 · §2 技术栈全景 · §3 六边形分层 · §4 一次对话的运行时全景与事件契约 | 第一次接触本项目；要建立全局观 |
| [`agents/02-subsystems.md`](agents/02-subsystems.md) | §5.1 引擎 · §5.2 工具系统 · §5.3 持久化与配置 · §5.4 安全四道闸 · §5.5 Provider / 搜索源 · §5.6 视觉 / RAG / Skill · §5.7 前端 UI 与状态 · §5.8 埋点 | 改某个子系统前的第一站 |
| [`agents/03-phone-core.md`](agents/03-phone-core.md) | §5.9 之一：装配入口 / 生产接线 / 传输 / 落盘 / 文件表 / 依赖方向 / 服务状态机 / 链路自愈对账 / 重连令牌 / 推送时机 | 改手机控制的链路与配对 |
| [`agents/04-phone-interactions.md`](agents/04-phone-interactions.md) | §5.9 之二：待应答交互注册表 / 终态通知 / 运行结束收敛 / JS 桥接 / 运行时状态 / Agent 选择 / 工具消息下行四字段 / runningTools / 默认打开哪个会话 | 改手机端的交互、审批、消息投影 |
| [`agents/05-phone-files.md`](agents/05-phone-files.md) | §5.9 之三：工作目录文件（浏览 / 下载 / 上传 / 编辑 / 引用）/ 压缩方式 / 界面字号 / 依赖形态 | 改手机端文件域与展示口径 |
| [`agents/06-pitfalls-toolchain.md`](agents/06-pitfalls-toolchain.md) | §11.1–§11.13：中文编码 / 本机沙盒限制 / 版本号 / README / 前端工程 / ConPTY / 拖拽 / 粘贴 / 输入框高度 / comctl32 清单 / 单实例 / 切会话入口 · §11.54 右侧面板容器（标签页）与摘要详情抽屉 · §11.55 开始页与工作区文件标签 · §11.56 用户终端（默认脱壳）· §11.57 浏览器标签 · §11.58–§11.75 终端 shell 探测 / 渲染白烧 / 滚动复位 / 气泡夹取 / GLB 与 FBX 亮度 / 3D 环境共用档 / git 浮层溢出 / 分组折叠过渡 / 3D 网格列表与选中模式 · 工具栏收纳 / 日志入口按需 / 加载期空舞台 / 3D 移动模式（WASD·Q/E 走位）· 3D 网格树（可折叠 / 整组显隐）· Agent 工具白名单的幽灵名（「已选」计数口径 / 旧名迁移）· MCP 说明书注入与工具下发同口径 · MCP 工具名改为服务器自己的工具名（归属随定义下发 / 同名冲突 fail-closed）· MCP 工具公开名可自定义（只校验不纠正 / 改名迁白名单）· 默认 Agent 只建不补（不再自动补工具）· 编辑服务器不再重取工具清单、审批默认直接执行（allTools / 获取工具列表 / 导入仍 ask）· MCP 工具 schema 的 `pattern` 让整次请求 400（正则类关键字一律剥）· error-banner 单行省略 + 详情弹窗、错误出口统一上报埋点 · §11.82 消息列表「切窗回来上翻抽搐着回到原处」（虚拟库的待追目标）· §11.88 系统代理把 `127.0.0.1` 的请求也接走（本地 MCP / 插件 fetch 回 502）· §11.114 会话列表「有新回复」红点不亮（读取写在非 observer 的 `renderSession` 里）· §11.117 终端 / 后台服务把 webview 内存吃满（前端累积串无界 / `agent:tool-output` 无界 / 每帧全量 flatten / 白焼副本；客户端 + 后端双限与 `reset` 帧）· §11.118 用久了 renderer 内存单调涨（消息窗口无回收 / 发送前全量加载 / UTF-16 与 MobX 放大 / 手机快照存全文）· §11.119 启动链上的两处白烧（`get_env_info` 串行 spawn 13 个进程 1.6s → 并发 + 超时 + 24h 落盘缓存 + 首帧后预热 / 轨迹视图流式每帧重建 → 200ms 节拍；另附 SQLite 读放大三项 PRAGMA）· §11.120 流式每帧的五趟全量派生（`use-virtual-list` 五项 `useMemo([messages])` 每帧重跑 0.25ms → 结构指纹快路径 0.007ms，且引用稳定不再击穿下游 memo） · §11.121 流式 Markdown 每帧整篇重解析（`react-markdown` 每帧 `parse→run→toJsxRuntime` 全文 → 按块缓存元素 + 等价性校验，26 KB 文档 65×；旧的「前缀冻结」已删）· §11.122 诊断存了但看不见（懒建面板没被切过去：两条编译失败出口收场不一致）· §11.123 虚拟列表用例一条都不渲染（`virtual-core` 3.19 把容器尺寸从 `offset*` 改成 `client*`，只桩 offset 的用例容器量到 0）· §11.124 CI `pnpm tauri build` 死在「version mismatched Tauri packages」（npm 侧被解到新 minor / Cargo.lock 停旧 minor；范围写法改精确版本对齐）· §11.130 桌面端工作目录右键菜单（`切换工作目录` = core `switch_session_workspace` + 提示词整份重组装；`编辑器打开` = 只用模板里的可执行文件）· §11.131 聊天输入框切窗回来丢焦点（两条病因：① OS 键盘焦点 ~770ms 空窗 —— `WindowEvent::Focused(true)` 到得比空窗还晚，靠常驻 20ms `watch_loop` 盯 + `SetFocus`，别碰 `webview.set_focus()`，否则 WebView2 的 `MoveFocus` 会把 DOM 焦点挪到第一个可聚焦元素②还焦点后 ~9ms 被宿主挪到侧栏「用量统计」按钮 → 1.2s 抢回窗口；`armed` 成功还过一次不能清）· §11.132 会话运行中切轨迹再切回对话不在最下方（`userTookOverScroll` 把自己写下去的读回当用户接管：拿「此刻目标」比上一次写下去的位置，指数目标还取了行首 `start` → 贴底收敛途中把命令作废；`settleToBottom` 流式分支只发一枪 → 没人再拉；修：先排 `lastTargetOffset` 读回 + 目标改用 `getOffsetForIndex(align)`）· §11.133 切窗回来焦点仍跳「用量统计」（别的输入框：宿主的 `MoveFocus(PROGRAMMATIC)` 其实是 wry 在顶层窗口 `WM_SETFOCUS` 里调的，删不掉；还焦点从聊天 textarea 全局化为任意控件 `ui/hooks/useWindowFocusRestore.ts`，挂 App）· §11.134 运行中排队输入（Enter 入队；纯文本队首在轮次边界注入，其余本轮正常结束后派发；Anthropic `push_user_blocks` 合并连续 user）· §11.135 后台服务改成与对话 / 轨迹同层级的视图 tab（左终端 + 右列表，切过去消息与输入框让位；`ServiceEntry` 与右侧面板 `service` 标签移除）· §11.136 MCP 冲突改名不误伤内置工具（内置名/冲突旧名不迁白名单；新增 MCP 默认不启用工具） | 环境和桌面端集成踩坑 |
| [`agents/07-pitfalls-cli.md`](agents/07-pitfalls-cli.md) | §11.14–§11.27：workspace 拆包四条硬约束 / CLI 三条边界 / 配置下沉进度 / TUI 坑 / 大文件拆分口径 / TUI 渲染三坑 / 续连 / 评审四项 / 提示词解耦 / 配置向导 · §11.90–§11.92：TUI 重做（备用屏全屏）/ 无会话首页 + `/` 命令补全 / `/sessions` 会话切换 + 输入块顶部内边距 · §11.93 TUI 第二轮完善（队列输入 / `@` 文件补全 / `/model` 面板 / `/usage` / `/copy` / 跨进程历史）· §11.94 `/settings`（与桌面端共享的配置在 TUI 里改 / 两级面板 / 写库后的内存同步）· §11.95 鼠标滚轮翻消息区（`EnableMouseCapture` 两平台差异 / 四处进出一一对应 / 溢出收敛）· §11.96 鼠标点击（可点区域渲染期登记、点击时反查 / 点模型名开 `/model` / 点面板行即确认 / 授权面板不接点击）· §11.97 侧边栏 + 跨供应商模型面板（分组 / 折叠 / 搜索）+ 推理强度（`/effort` / 点元信息行）+ 列表面板抽成小框架（`state/panel.rs` + `view/panel.rs`）· §11.98 侧边栏滚轮（`Key::Wheel*` 带坐标按指针分流 / 一格 2 条 / 标题行 `起点-终点/总数`）+ 侧边栏 26→27 列 + `/new` 清空消息区并回首页字标 · §11.99 历史预览 → 真消息 + 尾部窗口分页（`get_message_page_filled` / `history_cursor|more|messages_total` / 上滑动态回补 / 删 `LineKind::History`）· §11.100 切会话 / 滚动卡顿（全表统计 → 单会话计数 / transcript 行缓存 + 可见切片渲染）· §11.101 「跳转到底部」可点按钮（替掉 Esc 回底）+ 去掉两条「众所周知」的键位提示 · §11.102 按钮搬到输入块面板**外**那行外边距（`MARGIN_TOP`，与 opencode 的 `Jump to latest` 同位置）· §11.103 鼠标拖选消息正文 + 松手即复制（OSC52；终端原生拖选被鼠标捕获吃掉）· §11.104 TUI 产品/技术方案第一批落地（T0 帧断言护栏 + 源码扫描 / contract-v1 思考双事件 + 工具结果全文 / PA 工具块展开 / PB 输入编辑 / PC Esc 两次确认）· §11.105 W2 三步（PD diff 视图：`src/diff.rs` 一份解析两端渲染 / PE 思考折叠区：按 messageId 插在正文之前 + `Ctrl+T` 与 `/think on|off` / PF 会话内搜索：`state/find.rs` + `Ctrl+F` / `/find` + 视觉行跳转 + 只改底色的命中高亮）· §11.106 首页字标改块状艺术字（歧义宽度豁免 / 「撑满行」口径收窄）+ T3 `SlashRoute`（Report 文本单一源自 `tui/report.rs`）+ PG 排队项面板（`/queue` / footer 徽标可点 / 取回输入框；顺手修「忙时命令被排队当提问发出去」）+ PH `/retry` `/edit` / `Ctrl+E`（`LineKind::UserEdited`）· §11.107 W4 半步：主题数据化（T8：`theme.rs` 注册表 + `<数据根>/cli-theme.json`、`cli-themes/*.json` 外置 palette / `theme()` 仍返回 `&'static Theme` 与键位覆盖表未做两处偏差）+ PI（`/theme` 面板与直接切换 / `F1` 只读帮助浮层：四组 27 行键位、授权优先、按窗口截断）· §11.108 技术侧 T1（`UiState` 拆包：`state/mod.rs` 1949→450，四个状态组各自成文件 / 组方法写成各文件里的 `impl UiState` 所以调用点零改动 / 跨行链式访问是正则的唯一漏网形态）+ T2（`app.rs` 三拆：线程编排 / 业务 `ops.rs` / 分派 `commands.rs` + 层禁扫描 `app_layers_do_not_leak`）· §11.109 W5 + 技术侧第二批（PJ 标题 OSC 0 + BEL + `/bell`，退出写回固定串 / PK `/rename` 先读再改、`/export` 读全量、`/delete` 两段式 5s / T6 `OutLine.pinned` + `trim` 一次重排 + 绝不丢最新一行 + `touch()` 清选区 + `clamp_u16` / T4b `tui/sink/map.rs` 三张表 + 源码对账 / T7 `ModeOp` 纯函数退出序列 + `frame_text` + `--tui-selftest` + `VIRLEN_CLI_TUI_STATS`）+ §11.110 技术侧 T5（`rows.rs` 收成编排层 + `tool_block` / `message_block` / `plain_block` / `INDENT` 上提 `view/mod.rs` / `gap_between` 唯一留白规则与 `User→User` 双空行→单空行 / `LineKind::is_tool` / selftest 补工具三帧）· §11.111 T7 收尾（golden 四帧 `view/golden/*.txt` + `VIRLEN_CLI_TUI_GOLDEN=update`，用例必须放 `view/tests.rs`（纪律扫描按文件名跳过）/ 帧稳定四条 / 3000 行一帧的 perf gate）· §11.112 T9 收尾（release profiling：3000 行首帧 2ms / 滚轮帧 0.5µs 且 `rows_builds` 增量 0 / 整帧渲染 0.49ms 滚动帧 · 2.75ms 内容帧 / 「内容帧全量重排」的取舍与何时才做增量 / 真终端手验未跑）· §11.113 T8 步骤 5 键位覆盖表（`<数据根>/cli-keybinds.json`：`Key→Key` 替换 / 旧键失效 / 禁用 / 抢占警告进消息区 / 输入命脉键与坏配置整份拒绝 / `F1` 浮层改写 / 键名解析上提 `keybinds` 单一源）· §11.125 行缓存只认 `rev`、而写入点不推 `rev`（提交的消息 / `/copy` 回显 / `/find` 高亮不上屏；纯计数事件误清选区；两个动作绑同一个新键静默失效）· §11.126 TUI 第二批 review（路径类提问被当未知命令吞掉 / spinner 派生缓存替掉每帧 O(n) 扫描 / 压缩中「停止」可取消（跨线程令牌）/ `tool_tail` 裁剪改 `drain` + OSC52 载荷上限）· §11.127 引擎发了界面没动静（事件消费闭环：清单双向对账 / `retrying` `tool_progress` 可见 / 工具耗时读引擎 `elapsedMs`）+ 终端集成三件（CSI 2026 逐帧同步 / 原生剪贴板 / kill ring）· §11.128 模型面板分组头可键盘到达（光标 `Sel` 可停在候选或分组头 / 回车与 ←→ 都能折叠展开 / 渲染跟 `cursor()`）· §11.129 会话清单不再截断（面板 10 / 侧边栏 60 / 搜索只搜已下发候选）+ 面板 PgUp·PgDn·Home·End · `/agent` 切 Agent（工具白名单三态 / 角色与技能段 / 不再忽略 `agentId`）· `/cd` 切工作目录（core 新增 `agent::workspace`：规范化 / 提示词工作目录行 / 落库回滚）| 动 `src-tauri/virlen-cli`、core 目录结构或 TUI |
| [`agents/08-pitfalls-quality.md`](agents/08-pitfalls-quality.md) | §11.28–§11.36：clippy 与 CI 门禁 / CLI 打包 · 三类 CI 失败 / 启动即崩 / 暂停恢复慢 / 残留快照 400 / 只加载到最后 summary / GUI 压缩切 Rust · §11.83 压缩中途失败「直接停了」没任何通知（旁路能力的错误条落点）· §11.84 压缩可取消（旁路能力自己一份闸与令牌 / 取消不是失败）· §11.85 自动压缩阈值 + 「压了白压」就别压（估算只在 Rust / 跳过不是失败）· §11.89 报错收场 / 用户点停止不触发自动压缩（取消在事件流里看不出来）· §11.115 压缩点取消几秒后就不生效（非流式读体没人轮询令牌） | 改 CI、打包、启动链、压缩与恢复 |
| [`agents/09-pitfalls-engine.md`](agents/09-pitfalls-engine.md) | §11.37–§11.41：移除 TS 引擎 / 输入框右键菜单 / CLI 会话与用量 / 提示词缓存断点 / 账本缓存写入列 · §11.50–§11.52：请求组装前的工具协议清洗 / 等待用户交互的 await、长耗时工具与同步推理都必须可取消 / 左右对比 diff 的选区与右键菜单 · §11.86 模型请求失败的重试与「余额不足」人话（两层重试 / 不是失败的重试提示） · §11.87 流式 IPC 合批（`agent:events` 批量信封 / reasoning 增量 / `stream_event` 只给 CLI / 删 `pendingContent`） · §11.116 回复流读到一半断线带着已产出的正文续传（prefill 续写 / 尾部去重 / 已发工具不续传） | 改引擎、Provider 请求体、账本与费用、消息协议与取消 |
| [`agents/10-pitfalls-phone.md`](agents/10-pitfalls-phone.md) | §11.42–§11.47：手机端文件面板两坑 / 编辑文件的三个坑 / 共享包契约四坑 / 默认会话 / 并发恢复 400 | 改手机端 UI 或共享包 `virlen-remote` |
| [`agents/11-background-service.md`](agents/11-background-service.md) | §11.48 后台服务（工具 / 视图 tab：左终端 + 右列表 / 全局视图 / 结束通知）· §11.49 埋点采样用例 · 托盘与后台工作 | 改 `service` 分类、后台服务视图或托盘 |
| [`agents/12-commands.md`](agents/12-commands.md) | §7 常用命令与验证基线 · §9 手册速查（新增工具 / Provider / 搜索源 / Skill）· §10 前端约定 · §13 提交与协作（含提交前自查清单） | 每次动手前查命令、口径与提交要求 |
| [`agents/13-locate-table.md`](agents/13-locate-table.md) | §12 快速定位表（「我要做的事 → 去哪里」，按功能域列出落点） | 知道要改什么、不知道文件在哪 |
| [`agents/14-git-management.md`](agents/14-git-management.md) | §5.10 源代码管理（图形化 Git）分层落点表 · §11.53 实施期的十个坑 | 改 Git 入口 / 变更列表 / 差异视图 |
| [`mcp-plan.md`](mcp-plan.md) | MCP 客户端：协议层 / 引擎接入 / 审批闸门 / 工具卡片 / 白名单可见性的方案与逐阶段实施状态（含落地偏差） | 接 MCP 服务器、改 `mcp/` 或 MCP 审批 / 卡片 |
| [`hooks-plan.md`](hooks-plan.md) | Hook 插件（进程内脚本，rquickjs）：**脚本是 TypeScript**（编辑器 Monaco TS 真类型检查 + 保存时 oxc 剥类型编译）/ `hooks[]` 多挂载点契约 / 白名单原生接口（console / hash / base64 / uuid / now / readText / fetch）/ 沙盒边界 / 请求头保留头红线 / 引擎接线点 / GUI 命令 / 脚本编辑器的补全（suggest contrib + 补全表）/ 逐阶段实施状态与坑 | 改 `hooks/`、插件脚本契约或原生接口、设置页的插件编辑器 / 脚本补全 / 类型声明、请求头注入或 rquickjs |
| [`cli-tui-product-plan.md`](cli-tui-product-plan.md) | CLI TUI 产品优化：工具块可展开 / edit diff / thinking 折叠 / 会话内搜索 / 输入撤销与按词编辑 / Esc 双击确认 / 排队面板 / 消息级重发 / 主题与帮助浮层 / 注意力提示 / 会话管理；含**键位总表（唯一源）**、新增文案清单、逐 Wave 验收清单、与 oc（`opencode-dev`）的差距分级 | 改 `virlen-cli` 的**呈现与交互**（`tui/view/*`、`tui/state/{key,event,line}.rs`、`tui/input.rs`）或决定「TUI 下一个功能做什么」 |
| [`cli-tui-runtime-plan.md`](cli-tui-runtime-plan.md) | CLI TUI **第三轮**方案：事件清单**双向对账**（core 导出 `AGENT_EVENT_TYPES` + 源码扫描自检，堵住「引擎发了、界面静默丢」）· `retrying` / `tool_progress` 两条漏消费事件闭环 · 工具行耗时（读引擎已量的 `elapsedMs`，不新增契约）· 逐帧同步输出 CSI 2026（含逃生阀与成对性约束）· 剪贴板原生优先 + **诚实回显**（IO 回灌）· `/sessions` 面板可搜索 · kill ring + `Ctrl+Y` · 上下文百分比分级；含新增 `UiEvent` 契约一览、实施顺序与文件所有权、门禁与回滚 | 改 CLI 的**引擎事件消费**（`tui/sink.rs` / `tui/sink/map.rs` / `tui/state/event.rs`）或**终端集成**（`tui/term.rs`、剪贴板、同步输出），或决定「TUI 下一轮做什么」 |
| [`cli-tui-tech-plan.md`](cli-tui-tech-plan.md) | CLI TUI 技术优化：`contract-v1..v4`（`OutLine.body/blocks`、reasoning 双事件、`SlashRoute`、palette/keybinds JSON）/ T0 帧断言护栏 / T1 `UiState` 拆五分 / T2 `app` 拆三分 / T3 命令单实现 / T6 选区与裁剪修正 / T7 selftest+golden+perf 基建 / T8 主题键位数据化 / T9 依赖与 profiling；含**并行执行矩阵与文件所有权** | 改 `tui/` 的**结构与管道**（`tui/state/mod.rs`、`tui/app*`、`tui/sink.rs`、`tui/term.rs`、`tui/theme.rs`）或要加 TUI 自动化测试 |

## 章节 → 分册

| § 号 | 分册 | § 号 | 分册 |
|---|---|---|---|
| §0–§4 | [`agents/01-overview.md`](agents/01-overview.md) | §6 铁律 | 本文件 |
| §5.1–§5.8 | [`agents/02-subsystems.md`](agents/02-subsystems.md) | §7 常用命令 | [`agents/12-commands.md`](agents/12-commands.md) |
| §5.9 链路 / 配对 / 推送 | [`agents/03-phone-core.md`](agents/03-phone-core.md) | §8 安全红线 | 本文件 |
| §5.9 交互 / 审批 / 下行投影 | [`agents/04-phone-interactions.md`](agents/04-phone-interactions.md) | §9 手册速查 · §10 前端约定 | [`agents/12-commands.md`](agents/12-commands.md) |
| §5.9 文件域 / 引用 / 压缩 / 字号 | [`agents/05-phone-files.md`](agents/05-phone-files.md) | §12 快速定位表 | [`agents/13-locate-table.md`](agents/13-locate-table.md) |
| §5.10 源代码管理（git）· §11.53 实施坑 | [`agents/14-git-management.md`](agents/14-git-management.md) | | |

| §11.x（常见坑） | 分册 |
|---|---|
| §11.1–§11.13 · §11.54–§11.82 · §11.88 · §11.114 · §11.117–§11.124 · §11.130–§11.135 | [`agents/06-pitfalls-toolchain.md`](agents/06-pitfalls-toolchain.md) |
| §11.14–§11.27 · §11.90–§11.108 | [`agents/07-pitfalls-cli.md`](agents/07-pitfalls-cli.md) |
| §11.28–§11.36 · §11.83–§11.85 · §11.115 | [`agents/08-pitfalls-quality.md`](agents/08-pitfalls-quality.md) |
| §11.37–§11.41 · §11.50–§11.52 · §11.86 · §11.116 | [`agents/09-pitfalls-engine.md`](agents/09-pitfalls-engine.md) |
| §11.42–§11.47 | [`agents/10-pitfalls-phone.md`](agents/10-pitfalls-phone.md) |
| §11.48–§11.49（含托盘说明） | [`agents/11-background-service.md`](agents/11-background-service.md) |
| §11.53（图形化 Git） | [`agents/14-git-management.md`](agents/14-git-management.md) |

## 铁律（§6）—— 改代码前必读，违反将导致行为分叉 / 静默失效

1. **引擎语义只在 Rust，但被回调的 TS 须同语义**：聊天循环 / 工具执行 / 压缩 / 标题全在 `src-tauri/virlen-core/src/agent/*`（TS 引擎已移除）。
   改「LLM 轮次 / 工具执行 / 暂停恢复 / 迭代验证 / 撤销语义」只需改 Rust；但**被 Rust 回调的 TS 部分**（工具执行器 / Gemini provider / 提示词组装 / `AgentEventType` 契约）仍须与 Rust 逐字对齐。
2. **事件契约不可擅自改名**：`AgentEventType` 是四方共享契约（TS 类型 → TS emit → Rust emit → chat-service 处理），新增必须四处一致。
3. **引擎不碰前端 store**：Rust 引擎由 `SessionRepo` 内部直落 SQLite（先落库再 emit），前端只消费 `onEvent` / `agent:events`（批量信封，`events: [{ sessionId, event }]`，见 §11.87）。
4. **新增 Tauri 命令必须注册**：`src-tauri/src/lib.rs` 的 `tauri::generate_handler![...]`，否则前端 `invoke` 静默 404；涉及权限还要看 `src-tauri/capabilities/default.json`。
5. **工具是「定义 + 原生实现」两层，且两边各只有一份**：定义在 Rust 侧权威源 `src-tauri/virlen-core/src/agent/tool_defs/definitions.json`；**执行全部在 Rust 原生实现**（`agent/native_tools/*`，39 个工具一个不少）。前端只注册 **UI 文案**（`toolRegistry.registerLabel`，集中定义在 `src/infrastructure/tools/labels.ts`，读取走异步 `listDefinitions()`）。**不要在任何一侧另写定义体，也不要再写回 TS 执行器**：那两份手写的「英文正文 + uiData」投影已于 2026-10 删除（`agent:tool-request` 桥随之移除）。守卫：`src/tests/contracts/tool-defs-contract.test.ts` + `native_tools/mod.rs` 的名单对账单测。
6. **写操作必须先过安全校验**：JS 侧 `securityService.resolveSafePath/isPathAllowed`，Rust 侧 `native_tools::resolve_safe_path / is_path_allowed`，两侧规则必须等价。禁止绕过。
   路径展开（`~` / `%USERPROFILE%`）与 canonicalize 规则**必须共用同一实现**：`src-tauri/virlen-core/src/sandbox/paths.rs::expand_user_path`（前端经 `canonicalize_path` 命令走同一函数）。禁止在任一侧另写一份展开/规范化逻辑，否则黑名单条目会在默认引擎下静默失效。
7. **业务文案走 i18n**：`t('中文')`（中文即 key），变量模板用 `tpl('已删除 $__count__ 个会话', {count})`；新增 UI 文案必须同步 `src/ui/i18n/lang/en-US.json`。
8. **最小改动**：不改动与任务无关的代码；顺手重构要单独说明。
9. **中文注释是本项目风格**：文件头写职责，关键分支写「为什么」而非「做了什么」；同一要点不在同一文件里重复（重复即合并，保留证据：数字 / 文件名 / § 引用）。
   **风险标记 `⚠️` 按分级保留**，三类之外的说明一律不加标记、并压到 1–3 行：
   - **① 安全 / 权限 / fail-closed**：脱壳门禁、只读拒绝、`deny` 优先、密钥红线、fail-closed 兜底；
   - **② 契约与铁律同步义务**：`AgentEventType` 四方契约、铁律 1「改一边必须同步另一边」、逐字一致约束、隐式的成对 / 顺序契约；
   - **③ 跨实现镜像 / 唯一源**：唯一权威源、两份镜像必须同步、禁止再写一份。
   纯实现细节（`#[allow]` 的理由、`cfg` 门禁取舍、估算 / 计数口径、字段可见性、性能取舍）不加标记；已失效的表述（所描述的实现已被移除）直接删掉，不要留着「当时的理由」。
10. **不用 `git push --force`、不重写历史、不动 `dist/`、不删别人的文件**。

**AI 代理自我约束**：

- 不读取 `.env`、`*.key`、`~/.ssh/` 等敏感文件；
- 文件写入限制在工作区；
- 删除文件用**回收站语义**（`trash`）而非硬删；
- 破坏性操作（删库、清空会话、批量重命名）先向用户确认。
