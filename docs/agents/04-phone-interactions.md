# 手机控制 · 待应答交互与下行投影（§5.9 之二）

> 本册是 [`docs/AGENTS.md`](../AGENTS.md) 的分册：**原 §号保持不变**（源码注释与文档里的 §-引用照旧有效）。总入口 / 铁律 / 安全红线见 [`../AGENTS.md`](../AGENTS.md)。

- **待应答交互是「电脑侧的事实」，注册表必须跨链路存活**（2026-10 真机缺陷：AI 调 `user_choice` 时手机端看不到卡片；点一下提示「该请求已在电脑上处理」，而电脑上没人答过；重连也没用）。
  注册表原先在 `startPhoneBridge` 内自建 —— **一条链路一份**，而电脑侧换链路是常态（`closed` 自愈 3s / `open` 后 8s 未握手 / 移除手机 / 改 ICE 四条 `dropLink` 路径），一换就把排队中的交互连表一起丢掉：手机侧卡片成点不动的僵尸（`host.interaction.list` 已空 → 点一下得 `not-found`），电脑侧弹窗与引擎仍在等 → **谁都没答过，问题却被「消费」了**。
  现在：表归**调用方**（设置页 `phoneControlStore.ensureInteractions()`，与配对表 / 审计同一套：懒建、跨实例复用）—— 服务启停与「改 ICE 换实例」改的只是「谁在用这张表」。`PhoneControlService` 只负责**接线**与建链路时注入（`PhoneBridgeOptions.interactions`）；表不在它手里，换掉它 ≠ 丢掉表。**接线生命周期 = 启用**（`enable()` 挂、`disable()` 解，`attachInteractions` / `detachInteractions`）—— 停用期间不再登记、也不再有 `phone.interaction.*` 埋点（远端没人能应答），但表**不清空**（远端下线 ≠ 交互结束；重新启用后手机连上即可应答）。已知且接受的边界：停用**期间**在桌面答掉的交互不会再被收敛 → 重新启用后手机可能看到一张点一下就提示「已在电脑上处理」的卡片；刻意如此 —— 清空只能走 `settle()`，而那条会**同步回声**到本机、把桌面正在等的弹窗收掉（引擎随之卡在等回执上）。接线**同时只能有一份**：`wireInteractionSources` 用模块级 `WeakSet` 守卫，对同一张表再接一次**直接抛错**（解绑后可重接 —— 改 ICE 走这条路）；违反它的后果是**静默**的（交互登记两遍、`interactionSettled` 收两遍 → 终态与 `by` 归属错乱），故用运行时约束。推送出口是「转发到**当前**服务实例」的 `(t, p) => service?.emitToLink(t, p)` —— 表推事件时手上的实例可能已换，故出口必须是这条间接引用（保留出站闸门与埋点）。
  链路 / 服务实例重建后条目仍在，手机连上后靠 `host.interaction.list` 快照补齐。终端的 `toolCallId → interactionId` 查询归**注册表**（`findTerminalByToolCall`）而非接线层（接线重挂会清空接线级映射，而表跨实例存活）；该调用是**热路径**，故先按 `size` 短路。
  手机侧配套（`virlen-mobile/src/store/chat.ts`）：`resyncAfterReauth()` 是「链路代际更替」的重同步入口 —— `onEndpointReady`（新 Endpoint）与 `connection.ts::reverify`（同链路重新授权成功）都走它；合并快照用**本机到达时刻**（`interactionArrivedAt`）判新旧，**不拿电脑侧 `createdAt` 与本机 `Date.now()` 比大小**（两端时钟不同源，会把刚推到的卡片当过期删掉）。
  回归用例：`src/tests/bridge/phone-interaction-relink.test.ts`（含「换**服务实例**（改 ICE）后仍在位」「停用期间不登记 / 重新启用恢复」，注入态推送出口看 `emitToLink`）、`src/tests/bridge/interaction-settle.test.ts`（含「接线重挂后终端确认仍能收敛」「同时接两份线直接抛错」）、`virlen-mobile/src/tests/interactions.test.ts`；store 层两道网（`src/tests/ui/`）：`phone-control-interactions.test.ts`（假服务：表实例是否复用、出口指向当前实例）与 `phone-control-relink.test.ts`（真服务 + memory transport 端到端：启用 → 握手 → 提问 → 改 ICE → grant 重连 → 卡片仍在且能应答），后者靠 store 上**仅测试用**的 `createTransport` 注入口。
- **交互终态必须通知两端**（2026-10）：`InteractionRegistry.settle()` 过去只 `emit('host.event.interaction.resolved')` —— 那条只到**手机**，于是「谁先应答」决定另一端的下场，留下两种点不动的僵尸弹窗（手机批完桌面还在弹；手机端取消 / 删除会话后桌面还在弹）。现在双向：手机 ← `host.event.interaction.resolved`；桌面 ← `notifyLocalSettled` → `toolInteractEvent.interactionSettled`（`interaction-source.ts` 把共享包的 `expired` 映射成 `reject` —— 本机监听方只看 id，不看 outcome）。
  ⚠️ 同处还有个**回流次序**陷阱：`InteractionSink` 的落点是本机既有交互事件，而本机 handles 应答成功后又会**同步**广播 `interactionSettled` —— 抢在 `answerInner` 之前把条目收掉，终态被记成「电脑侧处理」（AI 提问：`by` 错成 `host`；终端内确认更糟：`outcome` 错成 `expired`）。故**凡「本机观察到的终态」一律走 `registry.settleByLocal`**（`answer()` 期间用 `answering` 标记让位），不要直调 `settle`。另有一条同源次序：终端内确认里 `pendingConfirm` 消失与 handles 终态广播是**同一件事的两个信号**，而前者只能推导出 `expired` → handles 必须**先广播、再清**（`command_confirm.ts` 的 `offTermSubmit` / `offTermCancel`），否则被放行的那条永远显示成 `expired`。
- **「运行结束」必须收敛还没被回答的交互**（2026-10，F4）：`cleanup()` 是**唯一**的运行结束钩子（`services/chat/flow.ts` 的 finally），一跑各 handles 监听器就拆了 —— 但「运行结束 ≠ 用户答过了」：桌面点停止 / 手机取消或删除会话 / 引擎放弃这次交互请求，四条路上交互都没被回答。所以 `user_choice` / `command_confirm`（弹窗 + 原生终端）的 `cleanup()` 里都有 `endPending()`：**先广播 `interactionSettled(interactionId, 'expired')`**（桌面弹窗与手机侧注册表靠它收 UI），**再 `reject(new InteractionEnded())`**（否则 Promise 永不 settle：`handleUserInteractionRequest` 的 await 永远挂着、闭包一直被引用，手机侧卡片也永不消失）。`expired` 由此成为**本机终态契约的一员**（与共享包 1:1 透传，以前被近似成 `reject`）；桥接层对 `InteractionEnded` 回 `__kind:'error'`（不伪装成 `[User cancelled]`）。回归用例：`interaction-settle.test.ts`、`src/tests/infrastructure/command-approval.test.ts`、`src/tests/services/rust-engine-interaction.test.ts`。
- **JS 桥接层不许「静默消费」用户交互**（`services/rust-engine.ts`）：会话没注册处理器时过去**静静**回 `{__kind:'cancelled'}` —— Rust 侧据此把工具结果写成 `[User cancelled]`，AI 顺势跳过这一步、界面不留痕迹（真相是「没人能应答」却伪装成「用户取消」）。现在：`console.warn` + 埋点 `error.bridge`（`kind:'user-interaction-orphan'`，用现成事件名，不新造 trace 字典项）+ 回 `__kind:'error'`（作工具失败结果，消息流里看得见）。
  同处的 `registerSessionToolHandler` 现在返回**归属令牌**，`unregisterSessionToolHandler(sessionId, token)` 校验通过才注销 —— 否则交错的 run（同会话重发 / 手机与桌面几乎同时发 / 暂停恢复）会互相删表。用例 `src/tests/services/rust-engine-interaction.test.ts`。
- **运行时状态由电脑侧权威**：错误文案来自 `sessionRuntimeState`（电脑侧写入），手机侧只做投影 —— 「重新发送时清掉上一条错误」必须在电脑侧做（`host-source.ts::send` 与桌面 `chat-view.handleSend` 同构），否则手机会被补推的快照顶得反复弹同一条红条。
- **Agent 选择（协议 0.6.0）**：新建会话时可指定**归属 Agent**（此前手机建的会话永远归默认 Agent）。
  - 电脑侧：`host.agent.list` 给候选集（白名单：`id` / `name` / `defaultModel`，**不含** `systemPrompt` / `allowTools` / `params` / `defaultWorkspace`）；`host.session.create` 的 `CreateSessionParams.agentId` 带归属，未知 id → `E_BAD_REQUEST` 并进审计（`host-source.ts::requireAgent`）；不传 = 默认 Agent（旧行为不变）。
  - 权限位 `session.agent`（常量 `SESSION_AGENT_CAPABILITY`，见 `acl.ts`）：这是**权限**而非功能标记 —— 选 Agent 就是选 systemPrompt / 工具白名单，故 handler 里独立 `assert`，不靠手机端隐藏入口（§7-⑪）。
  - **已有会话的 Agent 不可改**（手机端）：换 Agent 就是换提示词与工具白名单，历史对话会前后错配 → 只有「新建时指定」，没有 `setAgent`。桌面端 / CLI 是用户显式动作，另有入口（`/agent`，见 §11.129）；工作目录同理（桌面右键菜单 / CLI `/cd`，见 §11.129 / §11.130），手机端两者都只限新建时指定。
  - 手机端（`virlen-mobile`）：`store/chat.ts` 的 `draft.agentId` + `loadAgents()`，面板 `ui/components/NewChatPanel.tsx` + `ui/components/ModelPicker.tsx::AgentPicker`。**换 Agent 会清掉草稿里的模型**（与桌面 `chat-view` 那条 effect 同语义）；工作目录**不随 Agent 走**（2026-10 拍板：Agent 只管提示词与工具白名单，`defaultWorkspace` 已从前端 / Rust CLI / 候选集一起删掉，`agent.defaultWorkspace` 在手机端只剩兼容回落）；旧电脑端没有该能力 → 选择器不显示，且创建时**不携带** `agentId`（否则被静默丢掉）。
- **工具消息的四个下行字段（白名单投影，`bridge/dto.ts::toMessageDTO`）**：`toolName` / `toolArgs`（折叠态一行）/ `toolArgsFull`（展开区完整入参）/ `text`。工具结果消息（`role:'tool'`）**自己只有结果文本**，名字与入参都在**发起此次调用的 assistant 消息**的 `toolCalls[]` 上 —— 靠 `buildToolCallIndex`（`toolCallId` → `{name, input}`，匹配规则与桌面 `resolveJumpAnchorId` 一致）接起来。
  `toolArgs` 是**一行摘要**（`src/store/chat.ts` / `npm run build` / `在 src 中搜索 sessionError`），由共享包 `summarizeToolArgs` 生成（真实电脑侧与演示宿主 `testing/mock-host.ts` 共用同一份）；路径按会话工作目录缩短（`toShortPath`，与桌面卡片同口径）。
  ⚠️ **摘要绝不下行正文**（`write_file.content` / `edit_file.edits[].old_string` 可能是整篇文章）；`toolArgs` **不受传输档位影响**（只有一行，且正是工具输出被精简档略掉时用户唯一还看得见的东西）。拿不到就整个字段缺席（旧电脑端 / 跨页工具调用）→ 手机端只显示工具名，**不要用正文反推**。
- **展开区的完整入参（`toolArgsFull`）与 5000 字符中间省略**（2026-10 第二轮真机反馈：「入参显示不完整」）：
  - 折叠态那行是**摘出来的**（只挑主参数 + 160 字符上限）→ `formatToolArgs(input, {shortenPath})` 给**入参本身**（两空格缩进的 JSON，与桌面导出同一形态），路径走**同一个** `shortenPath` 回调。
  - 纪律与摘要**反了一面**：摘要「只给摘要不给原文」，展开区允许出现正文 —— 前提是**用户主动点开才渲染**（手机端 `ui/components/MessageList.tsx` 的 `.tool-card__args-detail`，超出 **7 行**靠 CSS 内部滚）。
  - 长度统一由 `TOOL_DETAIL_MAX`（5000）+ `elideMiddle`（**中间省略**，标记行写进正文）兜住；**工具输出（`text`）用同一条线**，assistant / 用户正文一个字不裁。
  - 用例：`src/tests/bridge/phone-tool-args.test.ts`（投影）、共享包 `tests/tool-args.test.ts`、手机端 `chat-tool-card.test.ts`（折叠态不进 DOM）。
- **「工具在执行」也要下行**（2026-10 真机反馈：「工具在电脑上有显示（呼吸点卡片），手机上只看到『正在思考』」）：`RuntimeDTO.runningTools?: RunningToolDTO[]`（协议 0.6.1）。
  根因：这段状态**只活在电脑侧的界面推导里**（桌面 `message-bubble.tsx` + `use-virtual-list.ts::toolResultsFor` 把「assistant 的 `toolCalls[]` 减掉已有结果」渲染成 pending 卡片），而工具消息**只在执行完之后**才下行；隔壁的 `toolProgress` 又只管**参数累积**期 → 中间那段静默期手机端无东西可看。
  - 电脑侧：`bridge/dto.ts::runningToolsOf(sessionId)` 做同一个推导（**判据与桌面逐字一致**），`toRuntimeDTO` 只在 `working === true` 时带上它（否则崩了 / 被取消 / 重启后残留的悬空 `tool_calls` 会变成永远「正在执行」的僵尸）；`args` 走**同一个** `summarizeToolArgs` + `shortenPath`（**绝不含参数正文**）。
  - 推送：`store-bridge.ts` 的 `runtimeFingerprint` 必须把它算进去，否则**静默不同步**（工具开跑 / 跑完各一帧）—— 那里直接拿 `toRuntimeDTO(...).runningTools` 当指纹（「推什么就看什么」）。⚠️ 所以这个 reaction 现在会读 `s.messages`，而 `runningToolsOf` **只读 `role` / `toolCallId` / `toolCalls`，不读正文**（读正文 = 每个流式 token 都把它唤起来，而结果一个字都不会变）。
  - 手机端：`store/chat.ts` 的 `runningTools` 切片 + `MessageList.tsx` 尾部 `StreamingBubble` 渲染成一行一个呼吸点（`正在执行 read_file · src/store/chat.ts`），与流式正文**并存**（正文在上、工具行在下）；**有它时不再显示「正在思考…」占位**；**暂停态不显示**（暂停时那些调用是「等继续」）；最多列 3 行、多出来报「等 N 个工具」。文案口径在 `lib/messages.ts::runningToolLabel` / `runningToolsView`（纯函数，可单测）。
  - 联调：演示宿主新增 `setRunningTools(sessionId, tools | null)`（与 `setToolProgress` 对称），手机端 `/host.html` 上有「参数累积中 / 开始执行 / 执行完毕」三个按钮。
  - 用例：`src/tests/bridge/phone-running-tools.test.ts`（投影 + 推送 + 订阅门）、共享包 `tests/running-tools.test.ts`、手机端 `chat-running-tool.test.ts`（DOM：行文案 / 与正文先后 / 收工消失 / 暂停不显示）与 `session-config-helpers.test.ts`（文案与截断）。
- **手机端「进入后默认打开哪个会话」（用户拍板，2026-10）**：**正在工作的 → 否则最近更新的**，**置顶不参与**（`virlen-mobile/src/lib/session-entry.ts::pickEntrySession`，纯函数）。
  ⚠️ 以前取列表**第一个**，而列表顺序是「置顶优先 → `updatedAt` 倒序」→ **置顶的老会话**把「最近在用的那个」顶掉了。
  口径细节：多个在工作的取其中**最近更新**的；并列（含时间拿不到）保持列表里**靠前**的那个；**已有当前会话时不切**；一条会话都没有 → 停在「新对话」。
  ⚠️ `updatedAt` **只由用户发送消息刷新**（`sessionStore.touchSession`）—— 它真的是「最近用过」，改标题 / 置顶 / 切模型都不刷新它。
  联调：演示宿主 `?entry=pin` / `?entry=work` 造出这两种只有在真机上才出现的形态；用例 `virlen-mobile/src/tests/session-entry.test.ts`。


---
