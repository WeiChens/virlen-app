# 裁决器抽象 & AI 自动回应（adjudicator / auto-respond）

> 状态：已实施（Rust 核心 + 契约镜像；**设置 UI / CLI 开关未接线**，见文末「未做 / 后续」）。
> 适用代码：`src-tauri/virlen-core/src/agent/adjudicator/`、`agent/bridge.rs`、`agent/engine.rs`、
> `hooks/host.rs`、`agent/prompts/auto-respond.md`。

## 1. 要解决什么

Agent 运行中会频繁停下来等用户交互：

| 交互类型 `type` | 来源工具 / 模块 | 载荷关键字段 | 用户回执语义 |
|---|---|---|---|
| `user_choice` | `native_tools/system/user_choice.rs` | `question` / `options[]` / `multi` | 选项文本（+ 可选自定义回复） |
| `confirm_command_native` | `execute_command.rs` / `execute_script.rs` / `service/start.rs` | `title` / `desc` / `risk` / `presentation?` | `"approved"` 或拒绝文本 |
| `confirm_mcp_call` | `mcp/bridge.rs` | `title` / `desc` / `risk` | `"approved"` 或拒绝文本 |

需求：做一个 **AI 自动回应** 功能（**默认关闭**），开启后由同一个会话模型充当「用户代理人」，基于
对话上下文对提问 / 授权给出**具体答案**，与人工弹窗**并行**（倒计时到点仍无人应答就自动结算，见 §3.1）。实现要抽出一个
**裁决器抽象**（类似「摘要压缩」这种一次性模型调用 → 结论的模式：摘要压缩返回摘要文本，自动回应返回
具体答案），供后续其他裁决功能复用。

## 2. 裁决器抽象（`agent/adjudicator/mod.rs`）

### 2.1 定义

| 项 | 说明 |
|---|---|
| `AdjudicatorKind` | 裁决器种类的**稳定短名**：`as_str()` 同时是 `usage_ledger.kind` 与埋点字段。当前有 `AutoRespond => "auto_respond"`、`AutoContinue => "auto_continue"`（自动继续，见 `docs/auto-continue-plan.md`）。新增裁决器必须在此加变体（落库口径永久稳定，不改名）。 |
| `AdjudicationInput<'a>` | 一次裁决的只读输入：`session`（模型 / 采样参数）/ `messages`（对话上下文）/ `facts`（任务载荷，形状由裁决器决定）/ `round`（透传钩子）。 |
| `AdjudicationPrompt` | 模型调用前的可变量：`system_prompt` / `messages` / `temperature` / `max_tokens` / `tools` / `tool_choice` / `thinking`。`Default` = 非流式、无工具、`tool_choice: "none"`、`temperature: 0.1`、`max_tokens: 512`、`thinking: Some(false)`。`AdjudicationPrompt::single_user(text)` 构造单条 `user` 消息的默认形态（单模板裁决用）。 |
| `Adjudicator` trait | 任务契约：`type Verdict`、`fn kind() -> AdjudicatorKind`、`fn build(&AdjudicationInput) -> Result<AdjudicationPrompt, String>`、`fn parse(raw, &AdjudicationInput) -> Result<Verdict, String>`。`build` 只拼提示词（不碰网络 / 存储），`parse` 只把正文变成结论（`Err` = 输出不合契约）。 |
| `AdjudicationEnv<'a>` | 执行依赖：`provider` / `cancel` / `session_id` / `provider_type` / `provider_config_id` / `hook_provider`（不含 apiKey）/ `repo`。 |
| `AdjudicationOutcome<V>` | 一次裁决结果：`raw`（模型原始正文，排障用不落库）/ `verdict: Result<V, String>` / `usage` / `estimated` / `duration_ms`。 |
| `adjudicate(&A, &input, &env)` | 唯一执行器（见 2.2）。 |

### 2.2 `adjudicate` 执行流程

1. **会话校验**：`session.model_id` 或 `session.provider_config_id` 为空 → `Err("会话没有配置模型或 Provider")`（不发请求）。
2. `adjudicator.build(input)` → `AdjudicationPrompt`。
3. 组 `ChatRequest`：`model = session.model_id`，`temperature / max_tokens / tools / tool_choice / thinking` 取自 prompt，`top_p = session.params.top_p`，`stream: false`，`reasoning_effort: None`，`extra_headers: []`。
4. **钩子**：`hooks::host().before_request(&mut request, meta)`，`HookKind::Adjudicate`（`kind = "adjudicate"`），`meta.provider` 来自 `env.hook_provider`。
   - ⚠️ 与压缩 / 标题**忽略拦截**相反：这里的 `blocked` **照实生效** → `Err("裁决请求被插件拦下：…")`。插件拦的就是「别发这次请求」，调用方把它当「没有结论」回退。
5. **非流式调用**：`env.provider.chat(&request, env.cancel)`，记录墙钟 `duration_ms`，`take_request_metrics()` 取传输侧事实。
6. **用量口径**：`response.usage` 优先（`estimated = false`）；缺失时按 `compress::estimate_request_tokens(&request)` + `compress::estimate_tokens(raw)` 本地估算（`estimated = true`，`total = prompt + completion`）。
7. **记账**：`usage::record_usage(..., kind = adjudicator.kind().as_str(), round = None, message_id = None, usage, estimated, duration_ms, metrics)`。**只要 `provider.chat` 返回了就记**（不论后面解析成败，钱已经花了）。
8. **契约护栏**（与摘要同一套）：`response.tool_calls` 非空 → `verdict = Err("模型返回了工具调用（违反裁决契约）")`；`raw.trim()` 为空 → `verdict = Err("模型返回空正文")`；否则 `adjudicator.parse(&raw, input)`。
9. 返回 `Ok(AdjudicationOutcome { raw, verdict, usage, estimated, duration_ms })`。

**错误语义（调用方必须分清）**

- 外层 `Err(String)`：**请求没完成**（缺模型 / 钩子拦截 / provider 报错 / 取消）。没有 usage 可记（与压缩同口径）。
- 内层 `verdict: Err(String)`：**请求已发生并已记账**，但模型违约 / 输出不可解析 —— 是「没有结论」，不是可用答案。

### 2.3 三条纪律（新增裁决器同样适用）

1. **解析失败 / 模型违约 = 没有结论**：调用方必须回退（交互场景回退人工弹窗）；坏输出绝不能被当结论用。
2. **调用发生过就记账**：`kind` 稳定短名，避免白烧 token 漏账。
3. **钩子与普通请求同一条通道**：`request.before` + `HookKind::Adjudicate`，网关 / 鉴权插件所需自定义头自动生效；`blocked` 照实生效。

### 2.4 未来接入新的裁决器

1. 在 `AdjudicatorKind` 加变体与稳定短名。
2. 新建 `agent/adjudicator/<name>.rs` 实现 `Adjudicator`（`build` 只拼提示词；`parse` 严格校验输出）。
3. 需要独立提示词 → 写 `agent/prompts/<name>.md`，在 `prompts/mod.rs` 的 `PromptTexts` + 常量登记，并同步
   前端契约镜像（`domain/agent/prompt-texts.ts`、`infrastructure/prompts/prompt-source.ts`、
   `tests/contracts/agent-prompts-contract.test.ts`）。
4. 调用方用 `adjudicate(&MyAdjudicator, &input, &env)`。

> 已按此接入：`AutoContinue => "auto_continue"`（`adjudicator/auto_continue.rs` + `prompts/auto-continue.md`，调用方 `agent/auto_continue.rs::adjudicate_auto_continue`，方案 / 落地记录见 `docs/auto-continue-plan.md`）；共享转录渲染抽到 `adjudicator/transcript.rs`（自动回应与自动继续共用一份）。

> 现有「摘要压缩 / 标题 / 校验 / 记忆再蒸馏」**没有**迁移到本抽象（各自已有独立口径与落点）；
> 本抽象是给后续裁决功能准备的公共骨架，也适合在需要时逐步收敛这些一次性调用。

## 3. AI 自动回应（`agent/adjudicator/auto_response.rs`）

### 3.1 开关

- `app_settings` 键：`autoRespondEnabled`（常量 `AUTO_RESPOND_ENABLED_KEY`），TS `SettingsStore.autoRespondEnabled: boolean`，默认 `false`。
- **只认 JSON 布尔 `true`**（`auto_respond_enabled`）：缺省 / 字符串 `"true"` / 数字 / 读取失败一律按关（**fail-closed**，因为自动回应会替代用户作答含授权）。
- **联动「自动继续」**（`auto_respond_active(map, session_auto_continue)` = `autoRespondEnabled || 该会话的 Session.autoContinue.enabled`；自动继续是**会话级配置、按会话隔离**，联动判据每次交互**现读会话行**，会话行不存在时退回运行上下文快照，读库失败按关）：开了该会话的自动继续就等于开了**整包**自动回应 —— 提问代答 **与** 命令 / MCP / 脚本 / 后台服务的授权确认一并由 AI 裁决（会自动批准命令执行）；界面披露文案已于 2026-12-25 用户要求精简时删除（见 `docs/auto-continue-plan.md` §16.2 末条 / 08-pitfalls §11.149）。
- **每次交互现读** `settings.get_all()` + 会话行（会话中途改开关 / 配置从下一次交互生效）。
- **倒计时（弹窗 + 并行裁决）**：`app_settings.autoRespondTimeoutSeconds`（常量 `AUTO_RESPOND_TIMEOUT_SECONDS_KEY`，TS `SettingsStore.autoRespondTimeoutSeconds: number`，默认 10，区间 1–120，`auto_respond_timeout_secs` 夹紧；脏值 / 非数字 → 默认）。

  开启后**不再静默抢答**：人工弹窗照常弹（用户随时可以自己答），裁决**并行**跑；倒计时到点仍无人工回执 →
  引擎自己结算（并发 `agent:user-interaction-auto-answered` 让前端收口弹窗）：
  1. 裁决返回 `Answer` → 用它的答案；
  2. 裁决没答案（弃权 / 违约 / 失败 / 超时）→ **兜底** `fallback_answer`：
     - `user_choice` 单选 → 取第一个选项；多选 → 自定义「由你决定」（`customReply` 同值）；
     - 授权类（`confirm_command_native` / `confirm_mcp_call`）→ **拒绝**（`Auto-response denied this request: auto-respond timed out without a verdict`）。
  3. 人工先答（倒计时前回执）→ 用人工的；倒计时到点时槽位摘掉，前端迟到回执作废。

### 3.2 接入点：只改交互收口一处

`AgentBridgeState::request_user_interaction(sink, session_id, type_, data, cancel)` 是所有交互的唯一收口
（`user_choice` 走 `tool_executor::handle_user_interaction`；命令 / 脚本 / 后台服务 / MCP 授权各自直调）。
进入函数后的顺序：

1. `cancel.is_cancelled()` → 直接 `{ "__kind": "cancelled" }`（不弹窗、不裁决）；
2. `auto_response::prepare_auto_respond(self, session_id, type_, &data, cancel)`：
   - `Some(pending)`：开关生效 + 可接管 → **起后台裁决任务**（`tokio::spawn`，与弹窗并行）；
   - `None`：不接管（不调模型；弹窗不带倒计时）。
3. 发 `agent:user-interaction-request`（`autoRespondInMs = pending.timeout_ms()`，`None` 时不序列化）；
4. `tokio::select!`：JS 回执 `rx` / `cancel` / **倒计时**（`sleep(timeout)`，仅 `Some` 时存在）。
   倒计时分支：摘掉槽位 → `pending.settle().await`（裁决答案或兜底）→ 发
   `agent:user-interaction-auto-answered { requestId, sessionId, outcome: "allow"|"reject", uiData? }`
   → 以 `{ "__kind": "value", value, uiData? }` 返回（与 JS 回执同形）。

**新事件（Rust → JS）**：`agent:user-interaction-auto-answered`（见 `bridge.rs` 模块头）—— 只用于让
前端收口还开着的弹窗：`rust-engine.ts` 监听 → `toolInteractEvent.autoAnswered(requestId, outcome)` →
各 handles 按 `requestId`（`InteractionContext.requestId`）找到槽位：emit `interactionSettled` +
`reject(new InteractionAutoAnswered())`；桥接层对该错误**不再**回 `agent_user_interaction_response`
（Rust 侧槽位已摘）。手机端通过 `interactionSettled`（`OUTCOME_MAP`）看到终态。

**运行上下文注册**：`AgentEngine::send_message_inner` 在取得 provider 后把
`AutoRespondRuntime { provider: Arc<dyn Provider>, session, repo, settings, hook_provider, provider_type, provider_config_id }`
注册到 `bridge.auto_respond_runtimes`（`Mutex<HashMap<session_id, Arc<AutoRespondRuntime>>>`），用局部变量
`let _auto_respond_slot = bridge.register_auto_responder(...)` 绑定到函数末尾 —— `AutoRespondSlot` 的 `Drop`
在正常返回 / `?` 早退 / panic 时都会摘除（同 `RunSlot` 纪律）。
`engine.rs` 的 `provider` 从 `Box<dyn Provider>` 改为 `Arc<dyn Provider>`（`Arc::from(provider_factory.create(conn))`），
同一个实例同时服务主对话与自动回应裁决。

为什么挂桥上而不是给 `NativeToolCtx` 加字段：交互来源有 5 处、测试里 `NativeToolCtx` 字面量 30+ 处；
挂桥收口只改 `bridge.rs` + `engine.rs`，各工具调用点零改动。

### 3.3 可接管范围

`is_supported_interaction(type_, data)`：

| 交互类型 | 是否接管 | 说明 |
|---|---|---|
| `user_choice` | ✅ | 提问 / 选择题 |
| `confirm_command_native` | ✅（`presentation != "terminal"`） | 普通弹窗授权；**`presentation == "terminal"` 不接管**（终端内确认允许用户改命令后回车，AI 不能代改） |
| `confirm_mcp_call` | ✅ | MCP 调用授权 |
| 其他 / 未知类型 | ❌ | 回退人工，行为不变 |

### 3.4 上下文与提示词

- 上下文：`runtime.repo.get_context_messages(session_id)` 读模型当前上下文窗口（读失败 → 空上下文继续，不把本轮对话变硬错误）。
- 渲染：`render_context` 把 `Message` 转成纯文本转录（`[User]` / `[Assistant]` / `[Assistant]` 下的 `[Tool Call] name(args)` / `[Tool Result (failed)?]` / `[Conversation Summary]` / `[System Feedback]`；`vision_image` 跳过）。
  - 总预算 `CONTEXT_BUDGET_CHARS = 24_000` 字符：**从最新消息往前**累加到预算，超出时在最前加 `[Earlier conversation omitted]`；
  - 单条上限 `MESSAGE_MAX_CHARS = 4_000`（防一条超大工具输出吃光预算），工具参数单条再截到 800 字符；
  - 裁剪函数 `clip_chars` 统一附 `…[truncated N chars]`。
- 交互载荷：`facts = { "type": interaction_type, "data": data }`；`data` 以 pretty JSON 填入模板，截到
  `INTERACTION_DATA_MAX_CHARS = 12_000` 字符。
- 提示词模板：`agent/prompts/auto-respond.md`（经 `prompts::AUTO_RESPOND`，三个占位符
  `{{interaction_type}}` / `{{interaction_data}}` / `{{context}}`，由 `AutoRespondAdjudicator::build` 替换）。
  模板内容：角色与两种交互的 JSON 输出契约、上下文与待决交互。原则分档（2026-12-23 收紧）：**`user_choice` 必答、不得弃权**（只有索要密码 / API key / 凭据 / 身份、银行等真实用户私有信息才允许 `abstain`；没有选项合适就写 `custom`）；**授权类保持保守**（不确定可弃权 → 兜底拒绝）。
- 请求参数（`AdjudicationPrompt::single_user` 默认）：单条 `user` 消息、`system_prompt: None`、`temperature: 0.1`、
  `max_tokens: 512`、`tools: []`、`tool_choice: "none"`、`thinking: Some(false)`、`stream: false`、`top_p: session.params.top_p`。
- 构造前校验载荷：`parse_interaction_payload` 要求 `user_choice` 有非空 `question` 与非空全字符串 `options`；不合法 → `build` 返回 `Err`（调用方回退人工）。

### 3.5 输出协议与解析容忍度

模型输出一个 JSON 对象（`parse_json_object`：先整体 parse；失败则取最外层 `{ … }` 再 parse，容忍 ```json 围栏 / 前后废话）。

**`user_choice`** → `parse_choice_verdict(obj, options, multi)`：

```json
{ "abstain": false, "selected": ["<选项原文>"], "custom": "<可选补充回复>" }
```

- `abstain: true` → `AutoResponseVerdict::Abstain { reason }`（**不采信模型输出** → 由兜底接管，见 §3.6）。
- `selected`：缺省 / `null` → `[]`；字符串（单值容错）→ `[s]`；数组 → 逐项要求字符串。空串忽略。
- 选项匹配 `match_option`：先精确；不命中再「**唯一**忽略 ASCII 大小写」匹配；不命中或多命中 → `Err`（整份不可解析）。
- 去重保序；`multi == false` 且选中 > 1 项 → `Err`。
- `custom`：可选，trim 后非空才生效，截到 `CUSTOM_REPLY_MAX_CHARS = 1_000` 字符（只认 `custom` 字段）。
- 两者皆空 → `Err("既没有选中选项也没有自定义回复")`。
- 成功 → `AutoResponseVerdict::Answer { content, ui_data }`：
  - `content`：`selected.join(", ")`；有 `custom` 时两者用 `；` 连接（与桌面端 zh-CN 同形）；
  - `ui_data = { "selected": [...], "customReply": "<没有则空串>", "autoResponse": true }`（最后一项是给后续 UI 的「AI 代答」标记）。

**`confirm_command_native` / `confirm_mcp_call`** → `parse_approval_verdict(obj)`：

```json
{ "abstain": false, "decision": "approve" | "deny", "reason": "<短理由>" }
```

- `abstain: true` 或 `decision: "abstain"` → `Abstain { reason }`（不采信模型输出 → 兜底拒绝，见 §3.6）。
- `decision` 归一化（trim + 小写后）：
  - 放行：`approve` / `approved` / `allow` / `allowed`；拒绝：`deny` / `denied` / `reject` / `rejected` / `block` / `blocked`；
  - 缺省 / 空串 → 回退看布尔 `approved: true|false`；仍没有 → `Err("缺少 decision")`；
  - 其它值 → `Err("decision 取值非法")`。
- `reason`：trim 后截到 `REASON_MAX_CHARS = 300` 字符。
- 结果：
  - 放行 → `content = APPROVED_TEXT = "approved"`（⚠️ 与各交互调用点的 `"approved"` 白眼白名单逐字一致），`ui_data = None`；
  - 拒绝 → `content = "Auto-response denied this request"` 或 `"Auto-response denied this request: <reason>"`（进 `ToolFailure("denied", content)` / MCP error 文本，模型侧可读）。

### 3.6 `prepare_auto_respond` 判定顺序与结算矩阵

| 情形 | 结果 | 是否调模型 | 埋点 `status` |
|---|---|---|---|
| 该会话没有已注册的 runtime（不在 run 内 / run 已结束） | `prepare = None`（人工弹窗，无倒计时） | 否 | 无 |
| 交互类型不支持（未知 / `presentation == "terminal"`） | `None` | 否 | 无 |
| 载荷缺字段（`user_choice` 无 `question` / 空 `options`） | `None` | 否 | 无 |
| 开关未开 / 读配置失败 / 值为非布尔 true | `None` | 否 | 无 |
| `cancel` 已置位 | bridge 直接回 `{ "__kind": "cancelled" }`（不弹窗、不裁决） | 否 | 无 |
| 读上下文失败 | 用空上下文继续 | 是 | — |
| 倒计时到点前人工回执到达 | 用人工回执；后台裁决**立即 abort**（`AutoRespondPending::drop`，否则那次调用会跑完并记账） | 已发（被中止） | `human_answered` |
| 倒计时到点，裁决 `Ok(Answer)` | 用裁决答案（`user_choice` 的 `approved` 恒 `true`；授权 `content == "approved"` 才 `true`） | 是 | `answered` |
| 倒计时到点，裁决 `Ok(Abstain)` | **兜底** `fallback_answer` | 是 | `abstain` |
| 倒计时到点，裁决 `Err`（违约 / 不可解析） | **兜底** | 是 | `invalid` |
| 倒计时到点，`adjudicate` 外层 `Err`（provider 失败 / 钩子拦截 / 缺模型） | **兜底** | 是（可能没发出） | `error` |
| 裁决自身超时 `AUTO_RESPOND_TIMEOUT_MS = 60_000` ms | `None` → **兜底** | 是（请求被丢弃） | `timeout` |
| 裁决期间 `cancel` 被置位 | 裁决返回 `None`；若 `cancel` 与倒计时同刻发生，倒计时分支也先判 `cancel` → cancelled | 是 | `cancelled` |

埋点事件：`adjudicator.auto_respond`，props `{ kind: "auto_respond", interaction, status, duration_ms }`
（**不带**交互载荷与模型原文）。用量账本 `kind = "auto_respond"`（每次实际完成的裁决调用一条；
provider 回报优先，无 usage 时本地估算并标 `estimated`）。

### 3.7 安全边界（改动前必须守住）

1. **默认关闭 + fail-closed**：仅 `autoRespondEnabled === true`（JSON 布尔）或该会话的自动继续开关 `Session.autoContinue.enabled === true`（**会话级**联动，见 §3.1）才启用；任何读失败 / 脏值按关。联动是**整包**：开该会话的自动继续 = AI 可自动批准命令执行 / MCP / 脚本 / 后台服务授权（`auto-continue-menu.tsx` 的披露文案已于 2026-12-25 用户要求精简时删除，见 08-pitfalls §11.149；改联动范围需同步文档）。
2. **只替换「问用户」这一步**：路径黑白名单 / 只读 / 沙箱脱壳 / `deny` 等权限闸门全部在交互请求之前判定，
   自动回应碰不到；批准后的命令仍走原执行路径（`resolve_decision` → 沙箱 / 路径校验）。
   开启后 AI 可以替用户批准「脱壳 / 高风险」请求，这是功能本身的语义，开启前请知悉。
3. **裁决异常落兜底，不猜不放行**：弃权 / 违约 / 调用失败 / 超时 / 钩子拦截 → 不采信模型输出；
   授权类一律**拒绝**（fail-closed），提问类按 `fallback_answer` 兜底（单选取第一项 / 多选「由你决定」）。
   ⚠️ `user_choice` 的**弃权门槛**（`auto-respond.md`）：只允许在索要密码 / API key / 凭据 / 身份或银行等真实用户私有信息时弃权，其余必须给答案（无合适选项用 `custom`）—— 否则退化成「每次都靠兜底选第一项」；授权类维持保守。
   兜底只在**倒计时到点**生效（人工先答优先）。
4. **取消优先**：裁决前 / 期间 / 之后都检查 `cancel`；已停止的 run 不被弹成人工交互，也不会把结论喂回。
5. **`presentation == "terminal"` 不接管**（终端确认可改命令，AI 不能代改）。
6. **不自动改命令 / 参数**：只对原载荷给出 approve/deny 或选项答案。
7. **审计面**：用量账本 `auto_respond` 流水 + `adjudicator.auto_respond` 埋点（只记类型 / 状态 / 耗时）。
   `user_choice` 回执的 `uiData.autoResponse = true` 落进工具结果消息的 `uiData`，供后续 UI 标注。
8. **上下文只读**：`get_context_messages` 只读不改；渲染时不含 system prompt（不把会话系统提示词塞进裁决请求）。

## 4. 钩子契约变更（`HookKind::Adjudicate`）

- Rust `hooks/host.rs`：`HookKind` 新变体 `Adjudicate => "adjudicate"`；`HookMeta::round` 在裁决场景传 `input.round`（自动回应传 0，不是真实对话轮次）。
- 插件可通过 `req.kind === 'adjudicate'` 识别裁决器调用；`blocked` 照实生效（见 2.2 第 4 步）。
- 契约镜像同步：`src/domain/hooks/types.ts`、`src/domain/hooks/script-types.ts`、
  `src/ui/pages/Settings/hook-completions.ts`、`en-US.json`、`docs/hooks-plan.md`。
- 提示词契约镜像同步：`src/domain/agent/prompt-texts.ts`、`src/infrastructure/prompts/prompt-source.ts`、
  `src/tests/contracts/agent-prompts-contract.test.ts`。

## 5. 设置与用量契约镜像（TS）

| 位置 | 变更 |
|---|---|
| `src/ui/store/settingStore.ts` | `SettingsStore.autoRespondEnabled: boolean`，默认 `false`（仍无独立开关控件）；`autoRespondTimeoutSeconds: number`，默认 10（区间 1–120，`chat-settings.tsx` 有输入控件；`domain/chat/auto-respond.ts` 与 Rust 同口径）。 |
| `src/ui/pages/chat/components/modals/auto-respond-countdown.tsx` | 倒计时条（弹窗 + 内联卡片共用）：读 `autoRespondAt`，只显示不结算（结算在 Rust）。 |
| `src/domain/usage/index.ts` | `UsageKind` 加 `'auto_respond'`。 |
| `src/services/token-stats-service.ts` / `ui/pages/chat/components/trajectory/trajectory-inspector.tsx` | `kindLabel` / `requestKindLabel` 加 `auto_respond → t('自动回应')`。 |
| `src/ui/i18n/lang/en-US.json` | `"自动回应": "Auto response"` + 钩子补全文案更新。 |

## 6. 文件清单

| 文件 | 职责 |
|---|---|
| `virlen-core/src/agent/adjudicator/mod.rs` | 裁决器抽象：`AdjudicatorKind` / `AdjudicationInput` / `AdjudicationPrompt` / `Adjudicator` / `AdjudicationEnv` / `AdjudicationOutcome` / `adjudicate` + 单测 |
| `virlen-core/src/agent/adjudicator/auto_response.rs` | 自动回应裁决器：开关 / 倒计时秒数（`auto_respond_timeout_secs`）、`AutoRespondRuntime` / `AutoRespondSlot`、上下文渲染、两种解析器、`prepare_auto_respond` / `AutoRespondPending::settle` / `fallback_answer` + 单测 |
| `virlen-core/src/agent/prompts/auto-respond.md` + `prompts/mod.rs` | 裁决提示词模板（唯一物理源）+ 注册表 / 占位符单测 |
| `virlen-core/src/agent/bridge.rs` | `AgentBridgeState.auto_respond_runtimes` + `register_auto_responder` / `auto_respond_runtime`；`request_user_interaction`：`prepare_auto_respond` + 倒计时分支 + `agent:user-interaction-auto-answered` |
| `virlen-core/src/agent/engine.rs` | `send_message_inner`：provider 改 `Arc<dyn Provider>`，注册 `AutoRespondRuntime` + 守卫绑定到函数末尾 |
| `virlen-core/src/agent/compress/{mod,ai}.rs` | 复用口径：`estimate_request_tokens` 提到 `compress/mod.rs`（`compress/ai.rs` 调用它，自动回应的无 usage 兜底也用它） |
| `virlen-core/src/hooks/{host,input,mod}.rs` | `HookKind::Adjudicate`（`"adjudicate"`） |
| `virlen-core/src/agent/usage.rs` | 文档口径补 `auto_respond` |
| `virlen-core/src/agent/engine/tests.rs` | 端到端：真 SQLite + 脚本 Provider，开启（弹窗带倒计时 / 倒计时到点自动结算并广播 auto-answered / uiData / usage）/ 默认关（人工弹窗 / 无裁决调用） |
| TS 契约镜像（见 §4 / §5） | 提示词、HookKind、设置键、用量 kind、i18n |
| `docs/AGENTS.md` / `docs/agents/13-locate-table.md` | 文档地图与快速定位条目 |

## 7. 测试清单与验证

**Rust 单测（`cargo test -p virlen-core --lib`）**

- `adjudicator::tests`：非流式请求形态（`tool_choice=none` / `stream=false` / `thinking=Some(false)` / `temperature=0.1` / `max_tokens=512` / `tools` 空 / `system_prompt=None`）、缺 usage 本地估算、工具调用 / 空正文违约、缺模型硬错误不发请求、`kind` 短名钉死。
- `auto_response::tests`：开关只认布尔 `true`、支持类型（terminal / 未知跳过）、`user_choice` 解析（精确选项 / 多选 + 自定义 / 非法选项 / 单选多答案拒绝 / 弃权 + 围栏 JSON / 单字符串 + 大小写唯一匹配）、授权解析（approve / deny / 无理由 deny / abstain / `approved` 布尔 / 非法 decision / 非 JSON）、`build` 模板填充与载荷校验、上下文预算（最新消息保留、旧的省略、失败工具标记、空上下文）、`prepare_auto_respond` / `settle`（关闭 / 跳过 / 弃权兜底 / provider 失败兜底 / 取消）、倒计时秒数校正（默认 10 / 夹 1–120 / 字符串不算）、`fallback_answer`（单选第一项 / 多选「由你决定」/ 授权拒绝）、bridge 级（倒计时到点自动结算 + `auto-answered` 事件 + `autoRespondInMs` 下发 + 槽位摘除；人工先答优先）、slot 摘除。
- `prompts::tests`：注册表一致、非空、模板三占位符。
- `engine::tests`：
  - `auto_respond_answers_user_choice_after_countdown_and_records_usage`：开启 + `autoRespondTimeoutSeconds: 1`、没人回执 → 1 次 `agent:user-interaction-request`（带 `autoRespondInMs=1000`）、1 次 `auto-answered`、3 次模型请求（第 2 次是裁决：`tool_choice="none"`、`stream=false`、`thinking=Some(false)`、`max_tokens=512`、systemPrompt 为 None、单条 user 消息含交互与上下文）、工具结果 content=`main` 且 `uiData.selected=["main"]` / `autoResponse=true`、`usage_ledger` 出现 1 条 `kind="auto_respond"` `total_tokens=110` 非估算。
  - `auto_respond_default_off_shows_interaction_and_skips_adjudication`：默认关 → 1 次 `agent:user-interaction-request`（无 `autoRespondInMs`）、仅 2 次模型请求、工具结果 content 为人工回执 `"dev"`、无 `auto_respond` 用量。
  - `auto_continue_switch_enables_auto_respond`：仅开自动继续（+ 1 秒倒计时）→ 同样带上弹窗与倒计时、倒计时到点自动结算（整包联动），4 次请求（2 主对话 + 自动回应裁决 + 自动继续裁决）。
  - 注：`AutoRespondSink::new` 的第二个参数原来未生效（硬编码 `"ok"`），本次一并修正为使用传入回执；`interaction_response = null` 表示「模拟没人点弹窗」。

**TS 契约测试（`npx vitest run`）**：`agent-prompts-contract.test.ts`（7 个提示词 / autoRespond 占位符 /
embeddedPromptTexts 与 md 一致）、i18n 键契约测试（hook-completions 新增文案 / `自动回应`）。

已验证命令：

- `cargo test -p virlen-core --lib`（跨平台沙盒环境下少数进程/沙盒用例需 `sandbox: off`）
- `cargo test -p virlen-cli --lib` / `cargo test -p virlen-app`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `npx tsc --noEmit`、`npx vitest run`

## 8. 未做 / 后续

- **设置 UI 开关**：`SettingsStore.autoRespondEnabled` 字段已就位（默认 `false`），但 `chat-settings.tsx` 没有独立开关控件；
  已有命中倒计时秒数 `autoRespondTimeoutSeconds` 的输入控件。
  日常开启走**联动**：打开「自动继续」（输入框浮层）即整包启用自动回应（见 §3.1）；也可手写 `app_settings.autoRespondEnabled = true`。
- **CLI**：TUI `sink.rs` 已处理 `agent:user-interaction-auto-answered`（收掉待答面板 + Notice）；`virlen-cli run`
  在 `autoRespondInMs` 存在时不拦 stdin（直接让引擎自动结算）。
- **CLI `/settings`**：`virlen-cli/src/session_rt/settings.rs` 的 `SETTINGS` 表未加入 `autoRespondEnabled`；CLI 运行的是同一份
  `virlen-core` 引擎，开关生效（共享 `virlen.db`），但当前 CLI 没有改它的入口。
- **CLI `usage --kind`**：`virlen-cli/src/usage.rs` 的 `KINDS` 白名单未加 `auto_respond`（历史也缺 `memory`）。
- **细粒度开关**：目前一个开关覆盖提问 + 授权；将来如需「只自动回答问题、不自动批准授权」，
  可在 `auto_respond_enabled` 旁加独立键并在 `try_auto_respond` 按 `interaction_type` 分支（不建议在解析器里做）。
- **裁决器刷新**：`AUTO_RESPOND_TIMEOUT_MS = 60_000` 是拍脑袋的保守值；若线上常见慢模型长尾可调大或做成设置键。
- **审计可见性**：目前 approvals 的 `ui_data` 被 `execute_command` 的 `Value` 分支丢弃，自动批准只体现在
  usage 流水 + 埋点；若需要界面上标「AI 已代批」，需改交互回执通道与 UI。
- **其他既有一次性调用未迁入裁决器抽象**（压缩 / 标题 / 校验 / 记忆再蒸馏），见 §2.4 说明。
