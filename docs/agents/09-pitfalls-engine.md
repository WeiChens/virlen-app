# 常见坑 · 引擎统一 / 提示词缓存 / 账本 / 请求重试 / 流式 IPC 合批（§11.37–§11.41 + §11.50–§11.52 + §11.86–§11.87）

> 本册是 [`docs/AGENTS.md`](../AGENTS.md) 的分册：**原 §号保持不变**（源码注释与文档里的 §-引用照旧有效）。总入口 / 铁律 / 安全红线见 [`../AGENTS.md`](../AGENTS.md)。

**11.37 移除 TS 引擎：引擎统一为 Rust** —— 背景：CLI 把大量原在前端的逻辑搬进 `virlen-core` 后，「双引擎」（`src/domain/engine/*` ↔ `virlen-core/src/agent/*`）变成纯负担。
- **改动**：① core 新增 `agent/title.rs`（AI 标题生成，逐字对齐原 TS `generate-title.ts`）；② `ChatRequest` 增加 `thinking: Option<bool>`（openai / anthropic / bridged 三处落请求体）；③ 删 `src/domain/engine/**`（14 文件）与 9 个只测 TS 引擎内部的 vitest；④ 共享契约类型迁到 `src/domain/ports/engine.ts`；⑤ `getEngine()` / `getCompressEngine()` 恒返回 `services/rust-engine.ts`；⑥ 删 `useRustEngine` 设置项 / UI 开关 / 埋点分支。
- **仍然保留的 TS 部分**（Rust 会回调，必须与 Rust 同语义）：工具执行器（`agent:tool-request`）、Gemini provider（`agent:provider-request`）、系统提示词组装、`AgentEventType` 契约、各类水合适配器。
- **不要踩**：① 非 Tauri（浏览器 `pnpm dev` / vitest）**没有可用的聊天引擎**（引擎行为以 Rust 侧测试为准）；② 删 TS 引擎时**必须同时删引用它的测试**（`tsc` 覆盖 `src/tests`）；③ 原 TS 版「标题禁用思考」**不能丢**（否则推理模型上 40 token 被 reasoning 吃掉、标题只能回退首行）—— 这正是 `thinking` 字段存在的原因。
- 回归：Rust `agent::title`（8 例）、`agent::provider::tests::{openai,anthropic}_thinking_*`。

**11.38 输入框右键菜单：受控控件的值必须走「原生 setter + input 事件」** —— 自绘窗口全局禁用了原生右键菜单（`WindowLayout`），而输入框原生菜单里全是常用操作 → 自补：菜单项工厂 `ui/components/shared/ContextMenu/editable.ts::editableMenuItems`，目前接线在聊天输入框 `input/index.tsx`。
- **值怎么改**：项目输入框全是 React 受控，直接 `el.value = next` 会被下次渲染写回旧值。正确姿势 = 用**原型上的**原生 setter 改值（React 在节点实例上包了一层 value 存取器做变更追踪，原型 setter 恰好绕过）+ 派发 `input` 事件让 `onChange` 收到 → state 与 DOM 一起前进。⚠️ **不要**用 `document.execCommand('insertText')`（jsdom 里不存在，新老 WebView2 行为也不一）。光标要在派发事件**之前**摆好。
- **焦点与选区**：菜单项是 `<button>`，mousedown 就把焦点抢走 → 每个动作先按「打开菜单那一刻的选区」复原（`focusWithSelection`；顺序必须先 `focus()` 再 `setSelectionRange()`，反了会被浏览器自己的选区记忆覆盖）。
- **边界**：右键「粘贴」只处理文本（读剪贴板走 `read_clipboard_text`，与 §11.9 同一套原生链路）；剪贴板是图片 / 文件时**静默不动**（仍走 Ctrl+V 的 `input/use-input-handlers.ts::handlePaste`）。**不做「撤销」**（`replaceValue` 会截断原生撤销栈，做了也是假的）。
- 回归：`src/tests/ui/input-context-menu.test.tsx`、`src/tests/utils/clipboard.test.ts` 的 `readClipboardText`。

**11.39 CLI 补齐会话管理 / 用量账本 / `chat` 选项对齐（2026-09-30）** —— 起因：体检发现 CLI 的**能力缺口** —— core 已有、CLI 一个入口没接：`session_db` 的 `delete_session` / `purge_orphan_messages` / `search_messages`，账本的 `usage_stats` / `usage_records`；另 `chat` 比 `run` 少 `--model` / `--provider` / `--no-tools`，TUI 换模型只能退出重来。
- **新增 `session <show|search|rm|purge>`**（`virlen-cli/src/session.rs` + `tests.rs`）：`show <id> [--messages N] [--json]` 出元信息（**从未拿到用量数据时上下文列显示 `-（从未拿到用量数据）`，不是 0%**）/ `search <关键词> [--session <id>] [--limit N] [--json]` 检索**消息正文**（默认只 user / assistant，与桌面端一致）/ `rm <id> [--yes]` / `purge [--yes]`。
- ⚠️ **「筛列表」与「检索正文」是两条路**：`list-session -s|--search` 只筛**会话元数据**（标题 / 工作目录 / Agent / id），正文检索走 `session search` —— 两处帮助文本都写死这条分工。
- **fail-closed 红线**：`rm` / `purge` 在 **stdin 不是终端**且没给 `--yes` 时直接 `EXIT_USAGE`（2），**不读 stdin 干等**；判定抽成纯函数 `needs_yes_gate(yes, interactive)`。
- **`purge` 的诚实口径**：`open_session_db` 本身就会 spawn 一次后台回收，故「确有孤儿可回收」在真端到端里**造不出确定性场景** → 测试只断言「正常情况下恒为 0 条」，非 0 分支靠纯函数 `purge_line(n)`；`purge` 命令显式 **await** 那次回收。
- **新增 `usage`**（`virlen-cli/src/usage.rs` + `tests.rs`）：`--session/--model/--kind/--since/--until/--group-by/--records/--limit/--json`；`--since/--until` 收 `YYYY-MM-DD`（本地时区，`--until` 取当日 `23:59:59.999`）或毫秒时间戳；`--group-by` / `--kind` 走**白名单** —— core 的 `usage_group_expr` 对认不出的维度**静默退回 day**。
- ⚠️ **只报 token，不报钱**（既定价目表在前端 TS，见 §5.3）：CLI **不抄**第二份价格表，stderr 指路「费用请在桌面端看」，JSON 带 `"costIncluded": false`。
- **`chat` 对齐 `run` + TUI `/model`**：`ChatOptions` 增 `--provider <id>` / `--model <id>` / `--no-tools`（复用 `RunOptions` 装配链）；斜杠命令 `/model [<id>]` —— 不带参数列「当前（打 `*`）+ 可选」，带参数走 `session_rt::switch_model`（**校验 → 改内存 → `upsert_session` 落库**；模型不在列表里就**报错并给出可选清单，绝不静默换**；重复设同一模型幂等）。TUI 与顺序输出两条路径都接（⚠️ 避免在 match scrutinee 里 await —— 会延长临时变量生命周期）。
- **顺带去重**：`tui/sink.rs` 的 `text_of` 改为 `session_rt::message_text` 的再导出别名（`pub(crate) use`）。
- 门禁：`cargo test -p virlen-cli` **200 → 232 passed**、clippy 0；真二进制冒烟（临时 `VIRLEN_DATA_DIR`）逐项过 —— `/model` 清单与切换、`session show/search/rm/purge`、`usage` 空态 / 日期过滤 / `--group-by minute` 被白名单挡成 exit=2。

**11.40 提示词缓存（2026-10-04）：压缩请求的 `tool_choice` + Anthropic 显式断点** —— 起因：体检发现「AI 压缩不吃缓存」（同一会话：chat 命中 98.7%、`compress` 仅 3.0%）。
- **根因 ①（OpenAI 兼容协议）**：`ai` 压缩请求用 `tool_choice: "none"` 表达「禁止调工具」，而服务端对 `none` **不渲染 tools 段落** → prompt 从**系统提示词之后立刻**与聊天请求分歧，前缀缓存永远接不上。改法：与聊天请求**同构**（`tool_choice: "auto"` + 照常下发 `tools`），代价用 `ai::ContractViolation` 兜（工具调用 / 空正文 → **回退 `raw`**，但那一次调用**照常记账**，`llm` 非空而 `mode` 报 `raw`）。实测 54.2% → **98%+**。详见 §11.30。
- **根因 ②（Anthropic）**：其前缀缓存**不自动生效** —— 不显式打断点 `cache_read_input_tokens` **恒为 0**（`provider/anthropic.rs` 过去只读不写；全仓库 + 全 git 历史 `cache_control` 出现 **0** 次）。改法：`build_request` 打 3 个显式断点（官方上限 4）—— ① 最后一个工具定义 ② `system` 改成**带断点的文本块数组** ③ 最后一条消息的最后一个**可缓存块**。
- ⚠️ **块类型白名单**（`CACHEABLE_BLOCK_TYPES` = `text` / `image` / `tool_use` / `tool_result` / `document`）：类型不对会被服务端**直接 400 掉整个请求**；`thinking` 不在白名单，**空 / 全空白文本块也不挂**。找不到可缓存块就**少打一个断点**，不是错误。
- ⚠️ **未达标不报错**：前缀不足最小长度（多数 1024 token）服务端**静默跳过**，所以可以无脑打；写入按段**增量**计费（1.25x），命中 0.1x，5 分钟 TTL。
- **只改 Rust、不同步 TS**：`src/infrastructure/provider/anthropic.ts` 的 `buildRequest` 已**不在对话路径上**（anthropic 恒为原生 Provider），两边都实现等于把断点位置策略变成两份状态（与 §11.37 同一口径）。
- **测试**：`provider/tests.rs` 的 `anthropic_marks_three_cache_breakpoints`、`anthropic_breakpoints_degrade_when_parts_are_missing`、`mark_tail_block_only_touches_whitelisted_non_empty_blocks`。
- ⚠️ **记账口径的缺口（缓存写入 1.25x 被当 0.1x 计价）已修** —— 见 §11.41。

**11.41 账本把「缓存写入」独立成列（2026-10-04，承接 §11.40 ②）** —— 起因：Anthropic 的 cache **读** 0.1x、**写** 1.25x，而账本只有一个 `cached_tokens` 列 → 写入被按命中价计，**该桶低估约 12.5 倍**。
- **Rust**：`types::TokenUsage` 增 `cache_write_tokens: Option<i64>`（`anthropic.rs` 的 `parse_response` 与流式 `message_delta` 把 `cache_read` / `cache_creation` **分别**入列，不再相加）；`agent/usage.rs::ledger_tokens` 增 `LedgerTokens.cache_write_tokens` —— 不变式改为 `prompt + cached + cache_write + completion === total`，且「缓存含在 prompt 里」的 provider（OpenAI 兼容 / Gemini）把读 + 写**一起**从 prompt 扣掉；`session_db/usage.rs` 的 `UsageEntry` / `UsageBucket` / `UsageRecord` + 写入与两处聚合 SQL + 明细 SELECT 全部加该列。
- **迁移**：新库由 DDL 建出；老库走 `schema.rs::ensure_usage_cache_write_column`（与 `duration_ms` 同策略：**元数据级 ALTER**、带默认值、不重写表，放在 `init_schema` 快速路径，**不占 `SCHEMA_VERSION`**）。⚠️ 旧流水补出来恒为 0（历史数据已分不开读 / 写，只能不计写入费 —— 略偏低但不会算错）。
- **TS**：`TokenUsage` / `domain/usage`（`ledgerTokensOf` 镜像）/ `statsRepo` / `token-stats-service`（明细 + 聚合 + CSV）加 `cacheWriteTokens`；`domain/pricing` 的 `ModelPrice` 加 `cacheWrite`（**缺省回退输入价**：宁可高估 20%，也不能按命中价低估 92%）、`BillableTokens` / `TokenCost` / `computeCost` 同步；7 条 Anthropic 内置价按官方规则填 `cacheWrite = 1.25 × input`。
- **UI**：token-stats 的堆叠柱 / 折线加第 4 个系列（不画的话堆叠高度会小于「合计」）、tooltip、饼图、卡片、明细列（`CacheW`）与汇总条；中英双语文案「缓存写入 / Cache write」。
- **CLI**：`usage` 聚合表加 `cacheW` 列（四段之和才等于 `total`）。
- ⚠️ **仍未覆盖**：OpenAI 系（GPT-5.6+）官方对缓存写入也收 1.25x，但**用量接口不回报写入 token 数** → 没量可乘（写入那段少算 25%）；Anthropic 的 1 小时 TTL 写入价是 2x，本项目只打 5 分钟断点、也只填 1.25x。详见 `docs/token-usage-stats.md` §10。
- **测试**：`agent::usage` 3 条、`session_db::tests::usage` 1 条、`pricing.test.ts` 4 条、`usage-ledger.test.ts` 2 条。

**11.50 请求组装前必须清洗工具协议（2026-10-12）** —— 起因：会话一发消息就 400 `Messages with role 'tool' must be a response to a preceding message with 'tool_calls'`；库内实证：同一 `tool_call_id` 有两条 tool 消息 —— 「程序中断」占位（10:54:32）与真实结果「Command cancelled by the user」（10:55:33）。
- **根因（跨层写冲突，不是单纯 id 重复）**：① 引擎按铁律「先落库再执行工具」写入 `assistant(tool_calls)`；② 命令取消后运行标记已非 working，前端 `message-repair` 判为「悬空 tool_calls」→ 补占位并**回写 SQLite**（`cmd_replace_session_messages_from`）；③ 引擎随后才把真实结果落库 → 追加成第二条同 id 的 tool 消息。⚠️ 当时前端内存与库行为相反：`messages.ts::addSessionMessage` 遇同 `toolCallId` 会**替换**，库只会**追加**（现由改法①统一为覆盖）。
- **改法①：写入侧根治** —— `session_db/sqlite.rs::write_message` 写 `role='tool'` 且 `tool_call_id` 非空的消息时，先按 `(session_id, role='tool', tool_call_id)` 覆盖已有行（后写胜出，真实结果盖掉占位），命中则不新增第二行。⚠️ **必须是写入侧**（两条记录 id 不同，`ON CONFLICT(id)` 拦不住）。覆盖时**保留原行的 id / rowid**（前端 `addSessionMessage` 按 toolCallId 覆盖也保留既有 id，两边口径一致），消息也不会被挪到列表末尾（同 `reappend_keeps_message_order`）；`text_plain` 在覆盖列内，`messages_fts_au` 触发器同步 FTS。三条写入路径共用它。
- **改法②：请求组装前的兜底** —— 新增 `agent/message_protocol.rs::repair_tool_protocol`（纯函数，**只修请求副本、不回写库**），在 `llm_round.rs::do_llm_round` 组装 `ChatRequest` **之前**调用（GUI / CLI / 桥接 Provider 同一条路），四条规则：**去重**（真实结果 > 占位，同类留最新）、**丢孤儿**、**归位**（错位返回搬回 assistant 之后）、**补占位**。命中埋点 `engine.protocol.repair`（4 个计数）。职责分层：写入侧保证「以后不再产生」，请求侧保证「已有脏数据不再上屏」。
- **前端同步清库**：`services/message-repair.ts` 增同类规则（`removedDuplicates` / `removedOrphans`，**全量线性扫描**）；`chat/repair.ts` 埋点加两个计数。
- ⚠️ **占位文案是跨实现镜像**：TS `INTERRUPTED_TOOL_RESULT` 与 Rust `message_protocol::INTERRUPTED_TOOL_RESULT` 必须逐字一致（铁律 1）。
- ⚠️ **不要在 provider 里另写一份清洗**：`openai.rs` / `anthropic.rs` 的 `build_request` 拿到的已是干净的 `request.messages`；再洗一遍，桥接协议那份就漏了。
- ⚠️ **清洗不能自己制造违规**：同一 assistant 重复声明同一 id 时只应答一次；`tool_call_id` 找不到声明者就**只能丢**。
- **存量**：库里还有另一类 400 隐患 —— 无 `tool_call_id` 的 tool 消息（全库扫描 247 条 / 6 个老会话），请求前清洗会丢掉；这 6 个会话只要被打开或发送过，前端修复就会把残留一并清掉。
- **回归**：Rust `agent::message_protocol` 11 例（`replays_real_production_payload` `repaired_output_is_protocol_legal`）+ `session_db::tests::sessions` 3 例；TS `src/tests/services/message-repair.test.ts` +7 例。

**11.51 等待用户交互（及 JS 回执）的 await 必须可取消（2026-10-12，追加「长耗时工具 / 同步推理 / 文档解析」同类项）** —— 起因：真机报障「执行脚本太慢想终止，点『终止』『停止』都没反应」。
- **根因**：`agent/bridge.rs::request_user_interaction` 是裸 `rx.await` —— **既不监听取消令牌、也没有超时**（同文件 `request_round_boundary` 早写着「必须带超时」）。后果：① `agent_kill_command` 在命令尚未 spawn 时查不到 id → 返回 `false` → 前端 `.catch(()=>{})` **静默吞掉** =「点击无响应」；② `agent_cancel` 置了 token 却没人 await =「停止」也无效。
- **改法**：`request_user_interaction` 增 `cancel: &CancellationToken` + `tokio::select!`；取消时**摘掉 pending 槽位**并按 `{__kind:"cancelled"}` 回报（与 JS 回执同形，调用方无需分叉），埋点 `rust.bridge.response` 增 `status: "cancelled"`；5 个调用点（`execute_command` / `execute_script` / `service/start` / `tool_executor` ×2）传 `ctx.cancel`。
- **前端兜底**：`services/rust-engine.ts::registerToolKill` —— `agent_kill_command` 返回 `false` 时**退化为会话级 `agent_cancel`**；`TerminalBlock.handleKill` 按返回值复位 `killing` 状态并提示「这条命令不在运行中，已改为停止本次运行」。
- ⚠️ **窗口期一定存在**：`notify_step_start` 会在工具执行**之前** emit `tool_call`，前端据此先渲染「终止」按钮，而命令可能还没 spawn —— 任何「杀不到就静默失败」的写法在这里都会变成假死。
- **验证口径**：`cargo test -p virlen-core --lib` 会稳定失败 9 例 `sandbox::windows::tests::e2e_*` / `readonly_mode_denies_write_in_cwd`（`CreateRestrictedToken failed: 87` / `SetNamedSecurityInfoW failed: WRITE_DAC`），是**沙盒环境受限**、与业务无关。
- **同类第二处 · 长耗时原生工具的推理**：`vision_analyze` 的推理在 `spawn_blocking` 里同步跑、**全程零取消检查** → 点「停止」要等整张图分析完。改法两层：① `vision::analyze_at_cancellable` 在推理**阶段边界**查 `AtomicBool`（ONNX 单次推理不可中断）；② `vision_analyze_tool` 外层 `tokio::select!` 让工具**立刻**返回 `vision_analyze was cancelled: <path>`（与 `web_fetch` 同口径）。⚠️ **新增任何「可能跑十几秒」的原生工具都必须照此两层做**。
- **同类第三处 · 文档解析与命令壳**：① `parse_document` 走第三方同步库（`pdf-extract` / `office_oxide`），**内部没有检查点** → 只能兜在工具层（预检 + `tokio::select!`，文案 `parse_document was cancelled: <path>`）；能协作退出的内层**只有** OCR 的逐图循环（`ocr_options` 已收 `ctx.cancel`）。② `src-tauri/src/vision_service.rs` 的两个命令原先在 `async fn` 里**同步**跑推理，占住 tokio worker（连 `agent_cancel` 都排在后面）→ 已统一走 `spawn_blocking`。
- **同类第四处 · 上下文压缩**（2026-12-01，见 §11.84）：`cmd_compress_context` 曾把 `&CancellationToken::new()`（**孤儿令牌**）交给 `compress::compress` → 压缩自己一张令牌表（`begin_compress` / `cancel_compress`，⚠️ 不能复用 `active_cancels`），取消按 `MSG_COMPRESS_CANCELLED` 归类。
- **同类第五处 · 后台服务 start 的 spawn 阶段**（2026-12，见 11-background-service §11.48）：spawn（沙盒 prepare + ConPTY 创建 + CreateProcess）曾是 `async fn` 里的同步重活 → 挪进 `spawn_blocking` + 外层 `select!`（`runner::spawn_service_cancellable` / `SpawnOutcome`）。等待窗口本来就可取消（`runner::wait_window` 的 `select!` 含 `ctx.cancel.cancelled()`）。
- **收敛为公共执行器**：三处各写过一遍 `spawn_blocking + select`，现统一到 `native_tools/heavy.rs::run_heavy`（并发闸 / 线程优先级 / 两层取消一次做完）。⚠️ **新增长耗时工具一律用它**。
- ⚠️ **实测边界：线程降优先级管不到 ONNX（Windows）**：`run_heavy` 把阻塞线程降到 `BELOW_NORMAL`，但 quasivision 在**模型加载时**自建 ORT 线程池并自设优先级（`object_detector.rs` 的 `min(核数,4)`、`text_detection.rs` 的 `intra=4/inter=2`）—— 探针实测本线程 `-1`，而 16 个常驻推理线程**全程 `NORMAL`**。**结论**：该手段只覆盖纯 Rust 段；要整段推理不抢 CPU 只有**进程隔离**一条路（未做）。真正生效的是**并发闸**。
- **回归**：`agent::bridge` 的 `interaction_wait_is_released_by_cancel` / `interaction_wait_still_returns_js_reply`；`tests/ui/tool-call-terminal.test.tsx` 2 例；`vision::tests::cancellable_entry_honours_pre_set_cancel_flag`、`agent::native_tools::vision::vision_analyze::tests::cancelled_before_start_returns_cancel_text`（实测 50ms 后置位 → 727ms 返回 `Cancelled by the user`）；`parse_document::tests::cancelled_before_start_returns_cancel_text`（`SampleDoc.docx` 完整 8.98ms → 取消 **98.5µs** 返回）；`agent::native_tools::heavy` 4 例。

**11.52 左右对比 diff：选区跨栏 + 菜单项 mousedown 丢 window 选区（2026-10-13）** —— 起因：报障「拖选左边的代码，右边也会被选中」（生产环境原生右键被禁，diff 里没法复制）。
- **根因（选区是文档顺序上的连续区间）**：两栏原先是**成对交错渲染**（old1,new1,old2,new2…）→ 拖选左栏第 1→5 行时选区必须跨过中间那几段右半，Ctrl+C 拿到的也是两栏交错内容。
- **改法**：DOM 改按「左栏全部 → 右栏全部」两段渲染。⚠️ **别为了省一个容器改回交错渲染**（`src/tests/ui/side-by-side-diff.test.tsx` 守这条）。> 两栏后来各自成为一个滚动容器（§11.53 ㉕）：划分直接落在 DOM（`.diff-pane--old` 整栏在前、`.diff-pane--new` 整栏在后），不再靠内联 `grid-column` / `grid-row`；但「一栏一段、不交错」不变，两栏的行仍按 `diffRows` 下标一一对应（行高逐行相等由 `.diff-line` 行盒保证）。
- **右键菜单**（自绘窗口全局 `preventDefault` 了 `contextmenu`，同 §11.38）：`useContextMenu` 挂组件根（文件头 / 两栏列头 / 代码区都能右键），`openAt` 顺手 `stopPropagation`；菜单项只两项 ——「复制」（**选区优先**，无选区时提示「请先选择要复制的内容」）+「全选原文件 / 全选新文件」（`keepOpen`，**只选右键那一侧**：`diffSideOf(落点) → 选区起点 → 原文件` 三级定侧）。
- ⚠️ **选区必须在「开菜单那一刻」快照**（`menuTextRef`）：菜单项是 `<button>`，mousedown 就把 window 选区弄丢（§11.38 同坑）；`openMenu` 先存选区，「全选」再把同一 ref 换成该栏文本。
- ⚠️ **「全选」的文本由行数据生成（`diffSideText(rows, side)`），不要序列化 DOM 选区**：`Range.toString()` 只拼文本节点、不认 `user-select: none`，行号会一起进剪贴板。
- ⚠️ **换行标记 `↵` 必须自成一段（2026-10-13）**：`pushPart` 原先不分类型地合并相邻片段，`'abc'` 与随后的 `'↵'` 并成 `'abc↵'` —— 而渲染语气（`diff-part--nl`）、折回文本（`foldSide` → Monaco 全文）、复制（`diffSideText`）三处都按 `value === NL_MARK` 判定 → **整行新增 / 删除的每行末尾都带一个真字符 `↵`**。改法：`pushPart` 遇标记不合并 + `normalizeDiffRows` 把早期落库的合并片段拆开（`splitNlMarks`），两处缺一不可（历史行数据已落库）。
- **回归**：`src/tests/ui/side-by-side-diff.test.tsx` —— DOM 按栏连续、右键不冒泡且标签随落点变侧、选区快照、无选区只提示、全选只取一侧（且不含行号）、全屏实例的「全选」作用在被点的那棵子树。

**11.86 模型请求失败：余额不足要给人话，其余一律先重试（2026-12 用户要求）** —— 现象：401/429 欠费时错误条只有一段英文报文；而网络抖 / 5xx 这种一次性失败会直接把整轮打红。
- **余额判定只有一个实现**：`agent/provider/retry.rs::is_insufficient_balance` —— **401 / 429 且报文含 `balance`（不区分大小写）或「余额」**。文案 `format_http_error` 也是唯一出口：首行 `MSG_INSUFFICIENT_BALANCE`（人话）+ 第二行原文 `API Error (<status>): <body>`。⚠️ 两行是**界面契约**：错误条只显单行（`.error-banner-text` nowrap + 省略），原文活在「查看详情」弹窗（`pre-wrap`）。
- **文案为什么在 Rust 生成**：状态码与报文只有 provider 有；判定若在 TS 再写一遍必然出现「引擎不重试、界面却说在重试」。与 `MSG_SESSION_BUSY` / 压缩哨兵同一既有做法（跨 IPC 只有字符串）。
- **重试分两层**：① **头重试** `retry::send_with_retry` 只包住「发请求 + 判状态码」—— 除余额不足外**任何**失败都重试，最多 `modelRequestRetryCount`（默认 3）次、间隔 `RETRY_DELAY_MS`（4 秒）；等待可被 `CancellationToken` 打断。⚠️ **它不能包住整个 run**（增量已发给界面，从头重发会重复输出）。② **续传重试**（响应头已到、读流中断线，见 §11.116）：把**已产出的正文**当 assistant 前缀重发，模型接着写。
- **次数来自设置**：`app_settings.modelRequestRetryCount`（与 `SettingsStore.modelRequestRetryCount` 同名），由 `retry::apply_retry_count` 在**创建 provider 之后**下发（引擎 / `cmd_compress_context` / `cmd_generate_title` 三处；`Provider::set_retry_count` 默认空实现 → 桥接与测试替身不重试）—— 这样不必改 `ProviderFactory::create` 的签名（七处调用点）。读库失败回默认值而**不是** 0。
- **UI**：`StreamEvent::Retrying` → `AgentEvent::new("retrying", …)`（⚠️ 铁律 2 四方契约）→ `event-handler.ts` 写 `sessionRuntime.retrying` → 消息列表顶部 `RetryingBanner`（`.retrying-banner`，蓝调，与错误条刻意见色差）。⚠️ 它**不是失败**：不 `markErrored`、不写 `sessionRuntime.error`，任何后续事件立刻清空；两种重试共用 `llm_round::emit_retrying`，只有「直接调 `chat()` 的一次性请求」（压缩 / 标题）没有事件出口 → 不提示。
- **指标口径**：`HttpOutcome` 带回「成功那一次」的发出时刻与等响应头耗时 —— 前面几次失败的 4 秒等待不能算进首字节延迟。
- **回归**：`cargo test -p virlen-core --lib provider::retry`（7 例）；`src/tests/services/retry-event.test.ts`。

**11.87 流式期间 WebView2 进程 CPU 偏高：大头是 IPC 投递，不是渲染（2026-12 用户报的）** —— 实测口径：`happy-dom` 下整条链路每帧 JS 只 ~0.3ms（Markdown 已有前缀冻结，7.4KB 回复每帧 0.26ms；整篇一次性渲染同内容要 31ms），但真机 Task Manager 里 WebView2 跟着回复往上爬。
- **投递形态才是固定成本**：Tauri 的 `emit` 落到每个 webview 是**一次 `webview.eval(脚本)`**（`tauri::event::emit_js_script` 把 payload 拼成 JS 对象字面量交给 V8 **编译**，不是 `JSON.parse`），且每次都遍历一遍 webview。于是「每帧事件数 × 并发会话数」全变成脚本编译（三路并发 ≈ 375 次 eval/s）。
- **改法**：`src-tauri/src/commands/agent_events.rs` —— `TauriEventSink` 只做 O(1) 入队，一个常驻线程攒满 16ms 窗口后发**一条** `agent:events { events: [{ sessionId, event }] }`；前端 `services/agent-event-bus.ts` 单个 `listen` 按 `sessionId` 分发（以前 N 个并发 run 各注册一个监听器，每个事件被过滤 N 次）。批内保序，且**只**合并「同一会话、同一消息、纯增量帧」（`contentDelta` / `reasoningDelta` 首尾相接）；带全量字段的同步 / 收尾帧永不参与合并。
- **帧率是总开关（2026-12 定为 30fps）**：`llm_round::STREAM_THROTTLE_MS` 16ms → **33ms** —— 下游一切成本（`webview.eval` 次数、markdown 解析、DOM 变更、布局绘制、MobX 通知）都与之成正比。⚠️ 编译期断言同步改成 `<= 34`（两帧）：上限理由是「正文尾部可见延迟」，不是「跟显示器同步」。合批窗口 `BATCH_WINDOW` 保持 16ms（只需 ≤ 引擎出帧间隔）。
- ⚠️ **结尾那帧必须同步发出去**：`agent_send_message` 返回前调 `flush_now()` —— 前端在 `finally` 里就退订了，晚一帧到的 `stream_end` 会被当「没人要」丢掉。
- ⚠️ **`stream_event` 在 GUI 出口直接丢（`TauriEventSink`）**：正文增量已随 `assistant_message_updated.contentDelta` 到达。⚠️ **不能删引擎侧那次 emit** —— CLI 顺序输出模式（`virlen-cli/src/run/render.rs`）读的就是它，TUI 读 `contentDelta`，所以铁律 1 的「成对发出」不变，只在宿主层分流。首 token 埋点改由「首个 `contentDelta`」触发。
- **思考改增量**：`patch.reasoningDelta`。provider 仍给累积快照，换算在 `llm_round::handle_streaming` 用 `strip_prefix` 做前缀差；⚠️ 前缀对不上（快照被整体改写）时本帧改发全量 `reasoningContent`，前端按**覆盖**处理 —— 宁可多发一次也不能拼成重复文本。此前每帧重发整段思考，12000 字 / 240 chunk ≈ 1.4MB 累计外发（O(n²)）。
- **`sessionRuntime.pendingContent` 已删**：全仓唯一读者是自己写自己，一条 28KB 回复 × 60 帧/秒 ≈ 1.7MB/s 的无用拷贝；现在处理器内只数 `producedChars`，`onPendingContent` 回调一并移除 —— 加字段前先确认有消费方。
- **前端唯一剩下的 O(全文)/帧：`splitStablePrefix`**（`ui/pages/chat/components/message/streamMarkdown.ts`）：前缀冻结本身没问题，问题在**切分动作**每帧都要 `content.split('\n')` 再 `slice().join()` 拼两段（30KB ≈ 1500 行，每帧数千个字符串对象 × 60fps）。改为 `createPrefixSplitter` 增量扫描：只扫新增的完整行、前缀 / 尾部用 `slice`、同一内容重复调用直接回上次结果。⚠️ 分界点必须分**已确认 / 暂定**两级：尾行没写完时定下的分界点下一帧可能长成 `- item` 而变非法，撤销后要**回退到上一个已确认分界**（这条是「逐字符喂 == 一次性切分」的等价用例抓出来的）。
- **回归**：`commands::agent_events` 7 例；`tests/services/agent-event-bus.test.ts` 6 例；`tests/services/stream-delta-patch.test.ts`；`tests/ui/stream-markdown.test.ts`（12 例切分 + 6 例增量）。

**11.116 回复流读到一半断线：带着已产出的正文续传（2026-12 用户报）** —— 现象：响应头阶段失败能重试，但**回复中**网络一抽就整轮报错，典型报文 `SSE read failed: error decoding response body`（`provider/sse.rs` 对 `response.chunk()` 的包装）。
- **为什么不能在 provider 里重发**：`send_with_retry` 只盖住响应头；进入读流后增量已上屏，从头重发 = 正文重复。续传落点是 `llm_round::handle_streaming`（`ctx` 里就是已产出的正文），请求形状**协议无关**：把正文作为一条 `assistant` 消息追加到 `ChatRequest.messages` 末尾（OpenAI 兼容吃 `{role:'assistant'}`、Anthropic 末尾 assistant 文本块就是官方 prefill、Responses 是 `input` 末尾的 assistant 项）。三个原生 provider 一行不改（次数由 `Provider::retry_count` 问出来）。
- **三种收尾**（`resume_plan`）：已产出正文 → 续传；一个字都没产出 → **原样重发**；工具调用已发出（`ctx.tool_uses` 非空）→ **不续传**、直接报错（收到 `content_block_stop` / `finish_reason` 说明这一轮其实结束了，重发会再造一遍工具调用）。
- **不重复的两个细节**：① **尾部去重**（`ResumeDeduper`）—— 模型常把上一段尾巴重说一遍。增量逐 token 到，单字既可能是重复开头也可能该放行，所以按**候选重叠长度**判定而非「tail 后缀 == head 前缀」；候选举尽才下结论，最多缓冲 `RESUME_HEAD_MAX`（16）字符。⚠️ 流的最后一刻还有东西压在去重器里 → `release_resume` 必须在 `MessageStop` / `Idle` / 进度事件 / 失败重试之前放出去。② **思考接续**（`reasoning_prefix`）：新一段思考快照从零开始，直接覆盖会顶掉界面已有思考，故拼成「前一段 + 本段」再走前缀差换算。
- **prefill 的硬约束**：不得以空白结尾（Anthropic 直接 400）→ `trim_end`；不带 `reasoning_content`；`Restart` 时请求原样不动。
- **次数与等待**：仍用 `modelRequestRetryCount` / `retry_delay_ms()`（4 秒，`#[cfg(test)]` 可覆盖成 1ms），等待与头重试共用 `retry::wait_before_retry`。⚠️ 两层各有自己的预算。
- **失败仍然失败**：次数耗尽后原始报文原样交出；非流式（`params.stream=false`）按同样次数整条重发，且现在也有 `retrying` 提示。
- **已知风险**：`Responses` 与部分推理模型不接受末尾 assistant 项 → 会重试到次数用尽再报错（不比修复前更差）。
- **回归**：`cargo test -p virlen-core --lib agent::llm_round`（`stream_broken_midway_resumes_with_partial_text` / `stream_broken_before_output_restarts_clean` / `resume_drops_repeated_tail` / `stream_broken_after_tool_use_does_not_resume` / `stream_resume_gives_up_after_retries` / `resume_deduper_strips_overlap_only`）。
