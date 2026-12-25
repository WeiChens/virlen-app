# 自动继续（auto-continue）实现方案

> 状态：**已实施**（2026-12；落地清单与与方案的偏差见 §16）。
> 作用域：`virlen-core` 引擎外循环 + 新裁决器 + 压缩联动 + 事件契约；TS 设置 / 事件镜像；CLI 设置 / 呈现。
> 相关：[`adjudicator-plan.md`](adjudicator-plan.md)（裁决器抽象 + AI 自动回应）、[`prune-digest-plan.md`](prune-digest-plan.md)（`prune` 摘要行）、
> [`agents/08-pitfalls-quality.md`](agents/08-pitfalls-quality.md) §11.85 / §11.89（自动压缩阈值与正常结束判据）。

## 0. 一句话

在一次 `send_message` 之内，当 agent 在**停止点**（本轮回答完了 / 工具轮次耗尽）停下来时，由**自动继续裁决器**判断任务是否还需要继续；需要时**先按裁决结果压缩上下文（上下文达到触发线时）、再自动注入一条 `继续` 用户消息**，把 agent 循环接着跑下去。**压缩时机（2026-12-23 用户定）**：agent 执行循环（工具轮次之间）**不按触发线压缩** —— 只在「agent 结束循环的停止点」或「上下文超过硬阈值（本会被终止本轮对话）的轮次边界」才压。配置是**会话级、按会话隔离**的 `Session.autoContinue`（开关 / 最多继续次数默认 30 / 结束条件提示词）；配合 **AI 自动回应**（**开关联动**：`auto_respond_active` = `autoRespondEnabled || 该会话 Session.autoContinue.enabled`，开自动继续即整包启用，含授权自动批准），让 agent 能一次性完成用户指派的大任务。**默认关闭**。

---

## 1. 背景与目标

### 1.1 要解决的问题

大任务（改多个文件、长调研、批量重构）天然跨多轮对话，而会话上下文有上限：

1. 模型把一轮回复写完就停（或工具轮次到顶），需要用户手动敲「继续」；
2. 上下文到阈值后，需要用户手动压缩（或等回合结束后的自动压缩）再继续；
3. 压缩方式只能全局默认一种（`contextCompressMode`），不能按「当前任务进度」选：阶段完成该用摘要压缩，中途停在思考链里该用工具剪枝；
4. 一旦之前压过（上下文里已有 `summary`），正文压缩 / 工具剪枝的压缩率会明显下降 —— 需要一条确定性规则把它强制拉回摘要压缩。

### 1.2 与已遗弃 goal（`iteration.rs`）的差异

| 维度 | goal（已遗弃） | 自动继续（本方案） |
|---|---|---|
| 触发时机 | 每轮工具执行后都调 verifier | **停止点**（模型给出最终文本 / 工具轮次耗尽；到触发线时先压缩）+ **超硬阈值**（本会终止本轮时在轮次边界压缩再继续） |
| 推进方式 | 未达标 → 注入 `feedback` 消息重试 | 裁决 `continue` → 注入一条 **`role="user"` 的「继续」消息** |
| 完成判定 | verifier 判「目标是否达成」（每轮一次模型调用） | 裁决器判 `continue / done / need_user`（只在停止点 / 压缩时调用） |
| 上下文管理 | 无（不压缩） | 到触发线自动压缩；裁决器选压缩方式 + **60% 强制摘要规则** |
| 失败/不确定 | 注入反馈继续重试 | **fail-closed**：裁决失败 / 非法输出 / 超时一律停止，交还用户 |
| 与自动回应 | 无 | 同一 run 内共存（自动回应 runtime 全程注册） |

### 1.3 非目标

- **不删除 goal 代码**（`iteration.rs` / `verifier.rs` / `iteration_*` 事件原样保留）；`options.iteration_goal` 与自动继续**互斥**（有 goal 的 run 不启用自动继续）。
- 不改变关闭自动继续时的任何行为（手动压缩、TS 自动压缩、硬阈值报错全部照旧）。
- 不自动替用户回答 / 批准交互（那是 AI 自动回应的职责，开关**联动**：`auto_respond_active` = `autoRespondEnabled || 该会话 Session.autoContinue.enabled`，见 §9；交互 = 弹窗 + 倒计时自动结算）。
- 不新增「自动改系统提示词 / 自动改工具权限」之类能力。

---

## 2. 口径与术语（唯一源）

| 术语 | 定义 | 唯一实现 |
|---|---|---|
| 上下文占用 `used` | 当前模型上下文占用的 token 数（最近一条 `uiData.contextTokens` 优先，否则 `usage.totalTokens`） | `compress::context_tokens(messages)` |
| 上下文窗口 `window` | `app_settings.contextWindowTokens`，缺省 200000 | `compress::window_tokens_from_settings` |
| 硬阈值 `hard` | `contextThresholdPercent`（默认 250%）× `window`；`used > hard` 即终止下一轮 | `agent/context_limit.rs::ContextLimit` |
| 自动压缩阈值 | `contextAutoCompressThreshold`（默认 100%，区间 1–100，百分比 = 窗口） | TS `normalizeAutoCompressThreshold` + Rust 镜像（新增） |
| **压缩触发线** `trigger_tokens` | `min(round(window × autoCompressThreshold / 100), hard)`；`used >= trigger_tokens` → 需要压缩（**只用于停止点**；执行循环的轮次边界不按它压） | 本方案 `agent/auto_continue.rs` |
| 停点（stop point） | `execute_tool_loop` 正常退出（非取消 / 非暂停）的两种原因：`final_answer`（某轮无 tool_calls）、`tool_rounds_exhausted`（工具轮次预算耗尽） | `engine.rs::ToolLoopEnd`（新增枚举） |
| 「继续」消息 | `role="user"`、`content="继续"`、`uiData={autoContinue:true, round:N}` 的用户消息 | `agent/auto_continue.rs::continue_message` |
| 任务文本 `task` | 上下文中最后一条**非**自动继续注入的 `user` 消息正文（截断 2000 字符） | `agent/auto_continue.rs` |

### 2.1 三种压缩方式（沿用 core `CompressMode`，不新增取值）

| 用户叫法 | core / TS 取值 | 做什么 | 失真 | 额外模型调用 | 典型时机（裁决器指导） |
|---|---|---|---|---|---|
| 摘要压缩 | `ai` | 一次非流式 LLM 摘要 | 最高 | 1 次 | 完成一个阶段（`stage_complete`） |
| 正文压缩 | `raw` | 本地渲染：丢思考、工具压一行、正文逐字保留 | 与摘要相近 | 0 | 阶段完成且正文需逐字保留 |
| 工具压缩 | `prune` | 本地渲染：工具压一行、**保留**思考与正文 | 最低 | 0 | 任务中途（`mid_task`，核心思考链未结束） |

> 三者实现都在 `virlen-core/src/agent/compress/`（`ai` / `raw` / `prune`），本方案**不重写渲染**，只复用。

---

## 3. 总体流程

### 3.1 主流程（`send_message_inner` 外循环）

```
send_message（run slot / cancel token / auto-respond runtime 注册）
 └─ send_message_inner
     ├─ AutoContinueConfig::from_prefs（会话行 Session.auto_continue + 全局压缩判据：enabled / maxRounds / trigger_tokens / window / hard）
     ├─ execute_tool_loop ────────────────────────────────┐
     │    while rounds > 0:                                │
     │      轮次边界：inject_round_boundary_messages        │
     │      ★ 执行循环不按触发线压缩；仅自动继续开启 && used > hard（本会报错终止）：     │
     │         裁决器（stopReason=round_boundary）→ 强制压缩     │
     │         → persist + 重载 current_messages → 继续本轮  │
     │      execute_llm_round（含硬阈值兜底判定）            │
     │      有 tool_calls → 执行工具、并入消息 → 下一轮      │
     │      无 tool_calls → 落库最终回复 → 返回 FinalAnswer  │
     │      rounds 用完仍有 tool_calls → 返回 RoundsExhausted│
     └────────────────────────────────────────────────────┘
     ├─ 外循环（仅 enabled 且无 iteration_goal）：
     │    loop {
     │      取消 / Interrupted → 停
     │      continue_rounds >= maxRounds → 停（status=max_reached）
     │      重载模型上下文 → 算占用
     │      裁决器（stopReason=final_answer | tool_rounds_exhausted）
     │        Err / 超时 / 非法 → 停（fail-closed）
     │        done / need_user → 停
     │        continue:
     │          used >= trigger_tokens → 压缩（停止点；裁决器 compressMode → 60% 规则）→ persist + 重载
     │          追加「继续」user 消息（落库 + 事件）
     │          连续无工具调用保护（>=2 次 → 停）
     │          continue_rounds += 1；工具轮次预算重置为 options.max_tool_rounds
     │          → 再跑 execute_tool_loop
     │    }
     └─ emit stream_end（整条链只发一次）
```

### 3.2 与现有模块的关系

| 模块 | 关系 |
|---|---|
| 自动回应 `agent/adjudicator/auto_response.rs` | `AutoRespondRuntime` 在 `send_message_inner` 开局注册、函数末尾摘除 —— 自动继续的**每一轮都在同一 run 内**，自动回应全程有效。**开关联动**：该会话 `Session.autoContinue.enabled === true` 时 `auto_respond_active` 同样判为生效（会话级，每次交互现读会话行；整包：提问代答 + 授权自动批准；界面于 2026-12-25 用户要求精简后不再展示披露文案，见 §11.149）。 |
| 硬阈值 `agent/context_limit.rs` | 判定点（`execute_llm_round` 入口）**不变**。自动继续开启时，超硬阈值（`used > hard`）在轮次边界先强制压缩保证 `used < hard`（执行循环中不按触发线压）；压缩后仍超 `hard` → 停止并报错（不发下一轮、不写「继续」）。 |
| 压缩 `agent/compress/` | 复用 `compress::compress` + `compress::persist::persist_result`；新增一个**干跑估算**公开函数（见 §6.2）。 |
| 裁决器抽象 `agent/adjudicator/mod.rs` | 新增 `AdjudicatorKind::AutoContinue => "auto_continue"`；新裁决器走同一个 `adjudicate()`（非流式、`HookKind::Adjudicate`、用量记账、契约护栏）。 |
| TS 自动压缩 `services/chat/auto-compress.ts` | 关闭自动继续时完全不变；开启时回合结束后仍按既有判据跑一次（`no_gain` 闸会拦住紧接着的重复压缩，见 §9）。 |
| 排队消息 / 清单草稿 | 轮次边界注入（`inject_round_boundary_messages`）在超硬阈值压缩判断**之前**执行；注入消息计入占用、进入压缩切片。 |
| goal（`iteration.rs`） | 互斥：`options.iteration_goal.is_some()` → 不启用自动继续。 |
| `contextCompressMode` | 自动继续**不读**这个设置（压缩方式由裁决器 + 60% 规则决定，与手动压缩的默认方式解耦）。 |

---

## 4. 设置（会话级 `Session.autoContinue` + 全局压缩判据）

### 4.1 配置存放

**会话级**（2026-12-23 用户定：按会话隔离；存 `sessions.auto_continue TEXT` JSON 列，Rust `agent/types.rs::AutoContinuePrefs` / TS `types::AutoContinueSettings`）：

| 字段 | 类型 | 默认 | 区间 | 说明 |
|---|---|---|---|---|
| `enabled` | boolean | `false` | — | 总开关；缺省 / 旧数据 / 读库失败一律按关（fail-closed）；开启同时联动 AI 自动回应 |
| `maxRounds` | integer | `30` | 1–100 | 单次 `send_message` 内最多自动注入多少次「继续」；到顶停止（不算错误） |
| `stopPrompt` | string | `""` | — | 结束条件提示词（空串 / 空白 → 默认正文 `AUTO_CONTINUE_STOP`） |

Rust 唯一源（`agent/types.rs::AutoContinuePrefs` + `agent/auto_continue.rs`）：

```rust
pub const DEFAULT_AUTO_CONTINUE_MAX_ROUNDS: i64 = 30;
pub const AUTO_CONTINUE_MAX_ROUNDS_MIN: i64 = 1;
pub const AUTO_CONTINUE_MAX_ROUNDS_MAX: i64 = 100;
/// 预计压缩后占用 ≥ 窗口的该百分比 → 强制摘要压缩（用户拍板 60%，`>=` 判定）
pub const FORCE_SUMMARY_POST_PERCENT: i64 = 60;
/// 连续多少个「继续」轮次没有任何工具调用就停止（防模型空转刷「继续」）
pub const MAX_NO_TOOL_CONTINUE_STREAK: i64 = 2;
```

- `AutoContinuePrefs`：`#[serde(rename_all = "camelCase", default)]`，`Default` 给 `enabled=false` / `max_rounds=30` / `stop_prompt=""`（缺字段 / 老会话 JSON 缺 `autoContinue` → 全默认）。
- `normalize_max_rounds(i64) -> i64`：clamp 到 `[1, 100]`；`stop_criteria_from_text(&str) -> String`（空串 / 空白 → `AUTO_CONTINUE_STOP`）。
- TS 镜像：`domain/chat/auto-continue.ts`（`DEFAULT_AUTO_CONTINUE_MAX_ROUNDS = 30` / `normalizeAutoContinueMaxRounds` / `normalizeAutoContinue` / `autoContinueOf(session)`）；新会话 `flow.ts::createSession` 写默认；`sessionStore.updateSession` 允许 `autoContinue`；`sessionRepo.persistedSignature` 含 `autoContinue`。
- 老库里全局 `app_settings.autoContinueEnabled` / `autoContinueMaxRounds` / `autoContinueStopPrompt` **已停用**（不再读、`SettingsStore` / CLI `SETTINGS` 不再收；旧行忽略）。

**全局**（仍读 `app_settings`，每个停止点现读）：

  - `contextAutoCompressThreshold`（默认 100，1–100）→ 压缩触发线（Rust 读取用 `json_i64` + clamp，缺省 / 脏值回 100；**不读** `contextAutoCompress` 开关）。
  - `contextCompressMode` → 超硬阈值压缩回退的默认方式（缺省 / 脏值 → `ai`）。
  - `contextWindowTokens` / `contextThresholdPercent` → `ContextLimit`（已有）。
  - `maxToolRounds` → 由前端 / CLI 经 `options.max_tool_rounds` 传入（已有）。

### 4.2 配置快照

`AutoContinueConfig::from_prefs(prefs, map, context_limit)` → `{ enabled, max_rounds, window_tokens, trigger_tokens, hard_threshold_tokens, stop_criteria, default_compress_mode }`。`AgentEngine::auto_continue_config(session_id, session_fallback, limit)` 在**每个停止点 / 每个轮次边界**现读：全局设置 `settings.get_all()` + **会话行** `repo.get_session(session_id).auto_continue`（`Ok(None)` 退回 run 开局内存快照；读设置 / 读会话行失败 → `disabled(limit)` 按关，fail-closed）。

`trigger_tokens = min(round(window × contextAutoCompressThreshold / 100), hard_threshold_tokens)`。

---

## 5. 自动继续裁决器

### 5.1 位置与种类

| 项 | 值 |
|---|---|
| `AdjudicatorKind` 新变体 | `AutoContinue` → `as_str() = "auto_continue"`（`usage_ledger.kind` 与埋点共用） |
| 裁决器模块 | `virlen-core/src/agent/adjudicator/auto_continue.rs`（`AutoContinueAdjudicator` + verdict + 解析） |
| 提示词 | `virlen-core/src/agent/prompts/auto-continue.md`（唯一物理源；注册进 `PromptTexts.auto_continue`，同步 TS 契约镜像） |
| 执行器 | 复用 `adjudicator::adjudicate()`（非流式、`tool_choice="none"`、`thinking=Some(false)`、`temperature=0.1`、`max_tokens=512`、`HookKind::Adjudicate`、用量 kind `auto_continue`、契约护栏） |
| 上下文转录 | 把 `auto_response.rs` 的 `render_context` / `clip_chars` 抽到共享模块 `agent/adjudicator/transcript.rs`，两处共用同一份渲染与预算（24K 总 / 单条 4K） |

### 5.2 输入 facts

```json
{
  "task": "<最后一条非自动继续 user 消息，截断 2000 字符>",
  "stopReason": "final_answer" | "tool_rounds_exhausted" | "round_boundary",
  "occupancy": { "usedTokens": 123456, "windowTokens": 200000, "percent": 62 },
  "stopCriteria": "<用户配置或默认结束条件提示词>"
}
```

- `stopReason = round_boundary`：轮次边界压缩时调用 —— 只消费 `compressMode`（`action` / `progress` 忽略）。
- `stopCriteria`：该会话 `Session.autoContinue.stopPrompt`（空串 → 默认正文 `AUTO_CONTINUE_STOP`）。
- 轮次 / 最大轮次 / 是否需要压缩**不进 facts**（提示词没有对应占位符、裁决器 `build` 不读 → 写了也是死字段）；轮次只用于事件 / 埋点的 `round`（1 基）。

### 5.3 输出契约（JSON）

```json
{
  "action": "continue" | "done" | "need_user",
  "progress": "mid_task" | "stage_complete" | "task_complete",
  "compressMode": "ai" | "raw" | "prune",
  "reason": "<short reason>"
}
```

解析规则（复用 `parse_json_object`：整体 parse → 最外层 `{…}` 再 parse，容忍 ```json 围栏）：

| 字段 | 规则 | 违规处理 |
|---|---|---|
| `action` | 必填；trim + 小写后严格 `continue` / `done` / `need_user` | `Err` |
| `progress` | 必填；严格 `mid_task` / `stage_complete` / `task_complete` | `Err` |
| `compressMode` | `action == continue` 时**必填**，`CompressMode::parse`（`ai` / `raw` / `prune`，大小写不敏感）；`done` / `need_user` 可缺省（缺省按 `ai`，不参与后续动作） | `Err` |
| 矛盾组合 | `action == continue && progress == task_complete` → `Err` | `Err` |
| `reason` | 可选；trim，截到 300 字符（只用于事件 / 日志，**不进埋点**） | — |

- 任何 `Err` / 调用失败 / 超时（`AUTO_CONTINUE_TIMEOUT_MS = 60_000`）/ 钩子拦截 → **停止自动继续**（不猜、不继续），埋点 `status=invalid|error|timeout`。
- 没有 `abstain` 字段：拿不准用 `action = "need_user"`。

### 5.4 提示词规则（progress → compressMode 的指导）

| `progress` | 含义 | 提示词指导 |
|---|---|---|
| `mid_task` | 任务进行中，停在核心思考链中间 | `compressMode` 优先 `prune`（保留思考与正文，失真最低，压缩率较低） |
| `stage_complete` | 完成了一个阶段 / 里程碑，后面还有工作 | `compressMode` 优先 `ai`（把已完成阶段压成摘要，失真最高但最省）；正文必须逐字保留且不需要额外模型调用 → `raw` |
| `task_complete` | 整个任务完成 | `action` 应为 `done`（不需要 `compressMode`） |

提示词还要写明：

- 只依据会话上下文与任务文本判断；不确定时：下一步显而易见 → `continue`，需要用户信息 / 决策 → `need_user`；
- 若 agent 在重复同一件事、没有新进展 → 倾向 `need_user`（配合引擎的连续无工具调用保护）；
- 只输出一个 JSON 对象，无 markdown 围栏、无额外文字。

---

## 6. 压缩决策与执行

### 6.1 何时压缩（确定性规则，**不由裁决器决定**）

- `used = compress::context_tokens(messages)`；`None` → 不压缩。
- 两个判定点（都在自动继续开启时）：

| 判定点 | 位置 | 行为 |
|---|---|---|
| **停止点**（agent 结束循环） | `execute_tool_loop` 返回 `FinalAnswer` / `RoundsExhausted`，且裁决器 `action == continue` | `used >= trigger_tokens` → 用该次裁决的 `compressMode` 压缩 → 重载 → 追加「继续」→ 下一轮 |
| **轮次边界**（**仅超硬阈值**） | `execute_tool_loop` 每轮 `inject_round_boundary_messages` 之后、`execute_llm_round` 之前 | **执行循环中不按触发线压缩**；只有 `used > hard`（本会被 `execute_llm_round` 入口报错终止本轮）→ 调裁决器（`stopReason=round_boundary`，只用 `compressMode`）→ 压缩 → 重载 `current_messages` → 继续本轮 |

> 压缩时机（2026-12-23 用户定）：**不能在 agent 执行循环的时候按触发线压缩** —— 触发线压缩只在 agent 结束循环的停止点做；执行循环里只有上下文**超过硬阈值**（本会被终止本轮对话）时才压。轮次边界裁决失败（非取消）/ 没给 `compressMode` 因已超硬阈值 → 回退设置里的默认压缩方式 `contextCompressMode`（缺省 / 脏值 → `ai`）；压后仍超硬阈值 / 压缩失败 → `Err`。

### 6.2 裁决器方式 + **60% 强制摘要规则**

1. 取裁决器给出的 `compressMode`（`ai` / `raw` / `prune`）。
2. 若为 `raw` 或 `prune`：
   - **干跑估算**（本地、无模型调用、无落库）：
     `post = compress::estimate_post_compress_tokens(mode, session, messages, tool_defs)`
     - 新增公开函数（`agent/compress/mod.rs`）；复用 `raw::build_raw_summary` / `prune::build_prune_summary` + `todo_recap` + `post_compress_tokens` —— **与真实压缩同一份渲染与估算**（铁律 3），不另算一套。
     - `session` = 本次 run 的会话（`system_prompt` 含 `session.before` 钩子追加段）；`tool_defs` = 本次请求下发的过滤后工具定义。
   - **强制规则**：若 `post * 100 >= window * 60`（**预计压缩后占用 ≥ 上下文窗口的 60%**，整数乘法避免浮点；「不小于」= `>=`）→ **强制改成 `ai`（摘要压缩）**。
   - 理由：`raw` / `prune` 会把上一条 `summary` 原文原样保留（`condense.rs` 的 `## Earlier summary` 分支）且正文 / 思考逐字保留 —— **有过压缩历史后再次 raw/prune，压缩率显著下降**；预计压缩后仍 ≥ 60% 窗口时只有摘要压缩能真正腾出空间。
   - 边界例子：window = 200k；raw 干跑 `post = 120k` → `120000×100 = 12,000,000 ≥ 200000×60 = 12,000,000` → 强制 `ai`；`post = 119,999` → 保留 `raw`。
3. 裁决器直接给 `ai` → 不改。
4. 干跑估算失败（切片 ≤ 1 条 / `kept_blocks == 0` / 无内容可压）→ 视为压缩不可行 → **停止自动继续并返回错误**（同 §6.3 第 11 步的停止路径）。
5. 常量 `FORCE_SUMMARY_POST_PERCENT = 60` 唯一源；v1 不做设置项（如需可调再加快照键）。

### 6.3 压缩执行（core 内部，复用唯一实现）

`auto_continue::compress_context(...)` 步骤：

1. `let full = repo.get_messages(session_id)` —— **全量历史**（`persist_result` 的整批替换需要它；`compress::compress` 内部再按 `compress_slice` 从最后一条 `summary` 起切）。
2. AI 请求副本：`mode == Ai` 时 `AttachmentStore::new(&host.data_dir()).resolve_messages(&mut copy)`；落库仍用原引用（`attachment://`）—— 与 `cmd_compress_context` / CLI 同一条约束（不能把 base64 写进库）。
3. `provider` = 本次 run 的 `Arc<dyn Provider>`；`hook_provider` = 本次 run 的 `ProviderFacts`；`tool_defs` = 本次请求的过滤后工具定义。
4. 并发闸：`engine.begin_compress(session_id)`（与手动压缩互斥，占用中手动压缩得到 `MSG_COMPRESS_BUSY`；Drop 释放）。
5. 取消联动：run 的 `cancel` 与压缩 slot 令牌任一置位都中止压缩（`compress::compress` 接收令牌；`cancel_compress` 手动取消同样生效）。
6. `compress::compress(CompressInput { mode, session, messages, tool_defs, provider, hook_provider }, &token).await`
   - `Ai` 契约违约（模型发工具调用 / 空正文）→ `compress` 内部回退 `raw`（返回 `mode = Raw`、`llm = Some`），照常记账；
   - `Ai` provider 报错 / 取消 → `Err` → 停止自动继续（取消则直接结束 run）。
7. 记账：`out.llm` 非空 → `usage::record_usage(..., kind = "compress", usage, estimated, duration_ms, request_metrics)`（与 `cmd_compress_context` 同口径；`request_metrics` 从 provider 取）。
8. 落库：`compress::persist::persist_result(repo, session_id, &full, &out.message)`（整批替换为「原历史 + summary」+ 写 `compactions` 遮罩）。
9. 重载上下文：抽出 `load_model_context` helper（`get_context_messages` → 附件还原 → `list_compactions` → `apply_compaction_masks`），与 `send_message_inner` 启动时**同一份实现**；用它替换 `current_messages`。
10. 事件：emit `context_compressed { message: out.message, mode: out.mode.as_str(), contextTokens: out.context_tokens, beforeTokens: used, omittedChars: out.omitted_chars, llm }`。
11. 后置安全闸：`out.context_tokens > contextLimit.threshold_tokens`（硬阈值）→ **不能继续** → 返回 `Err("压缩后上下文占用仍超过阈值 …，已停止自动继续")`（不发下一轮、不写「继续」）。
    - 若 `out.context_tokens` 仍 `>= trigger_tokens` 但 `< hard`：允许继续本轮；但下一次停止点压缩前要过**「压了也白压」闸**（`should_auto_compress` = 触发线 + `compress_gain_allows`）：上次压缩后占用仍 ≥ 触发线时，只有 `used >= 2 × 上次压缩后占用`（`last_compressed_tokens` 读最后一条带 `uiData.contextTokens` 的消息 —— 兼容遮罩后 summary 降级成 `user`）才值得再压；不过闸记埋点 `engine.auto_continue.compress_no_gain` 并**跳过压缩**（与 TS `auto-compress.ts` 的 `no_gain` 同口径，铁律 1）—— 否则低阈值下每个停止点都会各烧一次裁决 + 摘要。

> 注意：压缩后 `summary` 的 `uiData.contextTokens` 会被 `compress::context_tokens` 优先读取，token 环与后续触发线判定自动对齐，无需额外同步。

---

## 7. 引擎接线（`engine.rs`）

### 7.1 `execute_tool_loop` 返回值改为 `ToolLoopEnd`

现在返回 `Result<bool, String>`（`true` = 跑完，`false` = 暂停 / 取消），无法区分「模型给出最终文本」与「工具轮次耗尽」。改为：

```rust
/// 一次工具循环的结束方式（只有 `engine.rs` 内部与测试消费）
pub enum ToolLoopEnd {
    /// 某轮 LLM 无 tool_calls → 模型自然给出最终回复
    FinalAnswer,
    /// 工具轮次预算耗尽（最后一轮仍有 tool_calls）
    RoundsExhausted,
    /// 用户暂停 / 取消
    Interrupted,
}
```

- 返回 `Result<ToolLoopEnd, String>`；错误（provider 报错 / 硬阈值超线等）仍 `Err(String)`。
- `send_message_inner` 只在 `FinalAnswer | RoundsExhausted` 时进入自动继续判定；`Interrupted` 直接结束。

### 7.2 `send_message_inner` 外循环（伪代码）

```rust
let auto_cfg = self.auto_continue_config(&session_id, &session, context_limit).await;
let mut continue_rounds: i64 = 0;
let mut no_tool_streak: i64 = 0;
let mut interrupted = false;

loop {
    let end = self.execute_tool_loop(/* …, &auto_cfg, continue_rounds */).await?;
    if end == ToolLoopEnd::Interrupted || cancel.is_cancelled() {
        interrupted = true;
        break;
    }
    if !auto_cfg.enabled || options.iteration_goal.is_some() {
        break;
    }
    if continue_rounds >= auto_cfg.max_rounds {
        emit_auto_continue_status("max_reached");
        break;
    }

    // 重载模型上下文（含刚落库的最终 assistant 消息），算占用
    let messages = self.load_model_context(&session_id).await;
    let occupancy = occupancy_snapshot(&messages, &auto_cfg);

    // 裁决：continue / done / need_user
    let verdict = match auto_continue::adjudicate_continue(/* deps + facts */).await {
        Ok(v) => v,
        Err(status) => { emit_auto_continue_status(status); break; } // fail-closed
    };
    emit_auto_continue(&verdict, continue_rounds);
    if verdict.action != AutoContinueAction::Continue {
        break;
    }

    // 需要压缩则压（含 60% 强制规则、persist、重载、事件）
    if occupancy.used >= auto_cfg.trigger_tokens {
        auto_continue::compress_for_continue(/* … */).await?; // 失败 / 仍超硬阈值 → Err 结束 run
        current_messages = self.load_model_context(&session_id).await;
    }

    // 追加「继续」用户消息（落库 + 事件 + 内存）
    let msg = auto_continue::continue_message(continue_rounds + 1);
    let alive = self.repo.append_messages_if_alive(&session_id, &[msg.clone()]).await;
    if !matches!(alive, Ok(true)) { break; } // 会话已删 → 停
    self.sink.emit_agent_event(&session_id, &AgentEvent::new("user_message_created", json!({ "message": msg })));
    current_messages.push(msg);

    continue_rounds += 1;
    if end == ToolLoopEnd::FinalAnswer {
        no_tool_streak += 1;
        if no_tool_streak >= MAX_NO_TOOL_CONTINUE_STREAK {
            emit_auto_continue_status("no_progress");
            break;
        }
    } else {
        no_tool_streak = 0;
    }
    remaining_rounds = options.max_tool_rounds; // 每个「继续」轮次重置工具轮次预算
}

if !interrupted {
    self.sink.emit_agent_event(&session_id, &AgentEvent::new("stream_end", json!({})));
}
```

要点：

- `stream_end` 只在整条链结束时发一次（前端 `finishWorking` / 自动压缩 / 排队派发只跑一次）。
- 取消在裁决、压缩、写消息任一 await 点都生效：立即结束，不写「继续」。
- 暂停（`Interrupted`）→ 不自动继续；恢复由用户触发（恢复后仍进入同一外循环）。
- provider 报错 → `?` 向上传播，不自动继续。
- `resume_from_snapshot` 路径：`resume_run` 完成后进入同一个外循环（对恢复后的 run 同样生效）。
- `iteration_goal.is_some()` → 自动继续关闭（互斥）。

### 7.3 轮次边界压缩接入点（`execute_tool_loop` 内，仅超硬阈值）

`while rounds > 0` 循环顶部、`inject_round_boundary_messages` 之后：

```rust
match self
    .auto_continue_round_boundary(&auto_run, current_messages, continue_rounds)
    .await
{
    Ok(true) => current_messages = self.reload_model_context(session_id).await?,
    Ok(false) => {}
    Err(e) => return Err(e), // 取消 → Interrupted
}
```

- 内部：`used = context_tokens(current_messages)`；**只有 `used > context_limit.threshold_tokens`（本会被 `execute_llm_round` 入口报错终止本轮）且该会话自动继续开启** → 调裁决器（`stopReason=round_boundary`）→ 压缩（含 60% 规则）→ 重载 `current_messages`；**未超硬阈值一律不压**（到 `contextAutoCompressThreshold` 触发线也不压）。
- 裁决失败 / 没给 `compressMode`（非取消）→ 回退 `contextCompressMode`（缺省 / 脏值 → `ai`）；取消 → `Interrupted`。
- 压缩失败 / 后置仍超硬阈值 → `Err` → 结束 run（与手动压缩失败同一类可见错误）。
- `context_tokens` 为 `None` → 不压。
- 顺序：先注入轮次边界消息（排队消息 / todo 草稿），再判断占用 —— 注入的消息也计入占用并进入压缩切片。
- 轮次边界压缩**不**注入「继续」消息、不增加 `continue_rounds`。
- 埋点 `engine.auto_continue.hard_limit_compress`（`mode` / `fallback` / `used_tokens` / `hard_threshold_tokens`）。

### 7.4 与硬阈值 `context_limit` 的关系

- 硬阈值判定点不变：`execute_llm_round` 入口 `used > threshold_tokens` → `Err(exceeded_message)`（**自动继续关闭 / 迭代模式**下的最终行为，不变）。
- 自动继续开启时，轮次边界见到 `used > hard` **不再报错终止**：`auto_continue_round_boundary` 强制自动压缩（裁决器 `stopReason=round_boundary` 选方式 + 60% 强制摘要；裁决失败 / 没给 `compressMode`（非取消）→ 回退设置里的默认压缩方式 `contextCompressMode`（缺省 / 脏值 → `ai`）），压完继续本轮请求；**未超硬阈值时执行循环中不压**。
- 压缩后仍超硬阈值 / 压缩失败 → `Err` 终止（fail-closed，沿用 `compress_for_auto_continue` 的后置安全闸）。

---

## 8. 事件契约（新增 3 个事件 —— 四方同步，铁律 2）

| 事件 | 时机 | `data` |
|---|---|---|
| `auto_continue` | 每次裁决完成 / 停止原因 | `{ "round": 1, "status": "continue"\|"done"\|"need_user"\|"invalid"\|"error"\|"timeout"\|"max_reached"\|"no_progress", "action"?: "...", "progress"?: "...", "compressMode"?: "...", "reason"?: "..." }` |
| `context_compressed` | 自动继续（停止点，或超硬阈值的轮次边界）压缩成功后 | `{ "message": <summary Message>, "mode": "ai"\|"raw"\|"prune", "contextTokens": 45000, "beforeTokens": 205000, "omittedChars": 0, "llm"?: { usage, estimated, durationMs } }` |
| `user_message_created` | 引擎注入用户消息（「继续」）后 | `{ "message": <Message> }` |

- `auto_continue` 的 `round` 一律 **1 基**：裁决事件 = 第几次自动继续判定（首次 = 1）；`max_reached` / `no_progress` 记已注入的「继续」轮次数（与 1 基计数一致）。「继续」消息的 `uiData.round` 同口径（第 N 次继续）。

必须同步的位置：

1. **Rust** `virlen-core/src/agent/event_types.rs` 的 `AGENT_EVENT_TYPES`（源码扫描自检 `event_types_match_emit_sites` 会要求登记）。
2. **Rust emit 点**：`engine.rs`（`user_message_created` / `auto_continue`）与 `auto_continue.rs`（`context_compressed`）。
3. **TS** `src/types/index.ts` 的 `AgentEventType` 联合类型。
4. **TS** `src/services/chat/event-handler.ts` 分支：
   - `user_message_created` → `addSessionMessage(sessionId, event.data.message)` + `events?.onMessagesUpdate?.(sessionId)`；
   - `context_compressed` → `addSessionMessage(sessionId, event.data.message)` + `onMessagesUpdate` + 埋点 `chat.context.compress`（`status: 'auto_continue'` 之类，口径实现时定）；
   - `auto_continue` → 埋点 `chat.auto_continue`（`status` / `action` / `progress` / `compress_mode` / `round`）；可更新 runtime 状态 / 轻提示（可选）。
5. **CLI** `virlen-cli/src/tui/sink/map.rs` 三张表 + `tui/sink.rs` 分支 + `tui/tests.rs::every_engine_event_is_classified`：
   - `user_message_created` → HANDLED（渲染 `› 继续` 之类的用户行）；
   - `context_compressed` → HANDLED（渲染压缩提示行：方式 / 压缩后占用）；
   - `auto_continue` → HANDLED（状态行）或 IGNORED（必须写清理由）。
6. **CLI headless** `virlen-cli/src/run/render.rs`：为三个事件补渲染分支（或忽略并写明理由）。
7. **手机投影**：经 `event-handler` 落到 `sessionStore`，由 `bridge/store-bridge.ts` / `dto.ts` 投影；需验证 `summary` 消息与自动继续的 user 消息在手机侧可见（如 DTO 过滤了 `summary` 需补）。

---

## 9. 与自动回应 / 自动压缩 / 排队消息 / goal 的关系

| 组合 | 行为 |
|---|---|
| 自动继续 + **自动回应** | `AutoRespondRuntime` 在 `send_message_inner` 全程注册，自动继续的每一轮都有效：交互由裁决器代答、停止点由自动继续裁决 → agent 一次性跑完大任务。**该会话的自动继续开启即联动开启自动回应**（`auto_respond_active` = `autoRespondEnabled` 或该会话 `Session.autoContinue.enabled`，会话级现读会话行，整包含授权自动批准）；交互**弹窗照常弹 + 倒计时**（`autoRespondTimeoutSeconds` 默认 10 秒），到点无人应答 → 裁决 / 兜底自动恢复（见 `docs/adjudicator-plan.md` §3.1）。 |
| 自动继续 + 前端自动压缩（`contextAutoCompress`） | 开启自动继续时，压缩在停止点（到触发线）或轮次边界（仅超硬阈值）由引擎做；run 结束后 TS `maybeAutoCompress` 仍按既有判据检查（`lastCompressedTokens` / `no_gain` 闸会拦住紧接着的重复压缩）。关闭自动继续时行为完全不变。 |
| 自动继续 + 排队消息 / 清单草稿 | 轮次边界注入仍先执行（`collectRoundBoundaryMessages`），注入消息计入占用、进入压缩切片。用户排队消息不会被自动继续吞掉。 |
| 自动继续 + goal（`iteration_goal`） | **互斥**：有 goal 的 run 不启用自动继续（`options.iteration_goal.is_some()` → 跳过外循环）。不删 goal 代码、不改 `verifier.rs`。 |
| 自动继续 + 手动压缩 | 自动继续压缩期间占用 `begin_compress` 槽：手动压缩得到 `MSG_COMPRESS_BUSY`；反之亦然。`cancel_compress` 可取消自动继续中的压缩。 |
| 自动继续 + 硬阈值报错 | 自动继续开启时，超硬阈值在轮次边界先强制压缩，硬阈值错误只作为兜底（执行循环中不按触发线压）；压缩后仍超硬阈值 → 停止并报错（不继续）。 |

---

## 10. 安全与边界（fail-closed）

1. **默认关**：`Session.autoContinue.enabled` 默认 `false`（缺省 / 旧数据 / 读会话行或设置失败按关）。
2. **裁决器失败不猜**：调用失败 / 超时（60s）/ 非法输出 / 矛盾组合（`continue` + `task_complete`）→ 停止（不注入「继续」）。
3. **上限**：`Session.autoContinue.maxRounds`（默认 30，1–100）+ 连续无工具调用保护（`MAX_NO_TOOL_CONTINUE_STREAK = 2`）→ 不会无限续。
4. **取消优先**：取消令牌贯穿裁决 / 压缩 / 写「继续」；用户点停止立即结束整条链（并中止在途裁决与压缩）。
5. **不越过硬阈值**：压缩后仍 `> contextLimit.threshold_tokens` → 停止并报错，不发下一轮请求。
6. **不改安全闸**：自动继续只做「注入继续消息 + 压缩历史」，不改变权限 / 沙箱 / 路径闸门；授权仍由交互层决定 —— 但**开该会话的自动继续会联动启用 AI 自动回应**（`autoRespondEnabled || 该会话 Session.autoContinue.enabled`）：AI 可代答提问并**自动批准 / 拒绝**命令 / MCP / 脚本 / 服务授权（界面于 2026-12-25 用户要求精简后不再展示披露文案，见 §11.149 末条）。
7. **不白烧**：`used < trigger_tokens` 不压缩（停止点）；执行循环中未超硬阈值不压缩；干跑估算与真实压缩同口径；压缩失败不重试（交还用户）。
8. **审计**：用量账本 `auto_continue`（裁决调用）+ `compress`（AI 摘要）+ `chat_round`（对话轮）；埋点 `chat.auto_continue` / `adjudicator.auto_continue`（只记枚举 / 数值 / 耗时，不带任务正文与模型原文）。
9. **会话存活**：写「继续」用 `append_messages_if_alive`；会话已删 / 写入失败 → 停止。
10. **暂停不触发**：`Interrupted`（暂停 / 取消）不进入自动继续判定。

---

## 11. 前端 / CLI 契约镜像清单

### 11.1 TS

| 文件 | 变更 |
|---|---|
| `src/ui/store/settingStore.ts` | 不再承载自动继续项（已下沉会话级 `Session.autoContinue`；全局只留 `contextCompressMode` / `contextAutoCompressThreshold` 等判据） |
| `src/types/index.ts` / `sessionRepo` / `sessionStore` | `Session.autoContinue?: AutoContinueSettings`；`updateSession` 允许 `autoContinue`；`persistedSignature` 带 `autoContinue`；`flushPending()` 立即写待落库会话 |
| `src/domain/usage/context-occupancy.ts`（可选） | `AUTO_CONTINUE_MAX_ROUNDS_MIN/MAX` + `normalizeAutoContinueMaxRounds` 镜像（设置页输入校正用） |
| `src/ui/pages/Settings/chat-settings.tsx` | 「自动继续」开关 + 最大继续次数输入（草稿 + blur/回车提交，同「自动压缩阈值」做法）；说明文案（开启后自动压缩并发送「继续」） |
| `src/ui/i18n/lang/en-US.json` | 新文案（设置项、提示文案、`自动继续` / `Auto continue`） |
| `src/types/index.ts` | `AgentEventType` 加 `'auto_continue' \| 'context_compressed' \| 'user_message_created'` |
| `src/services/chat/event-handler.ts` | 三个新事件分支（见 §8） |
| `src/domain/usage/index.ts` | `UsageKind` 加 `'auto_continue'` |
| `src/services/token-stats-service.ts` / `ui/pages/chat/components/trajectory/trajectory-inspector.tsx` | `kindLabel` / `requestKindLabel` 加 `auto_continue → t('自动继续')` |
| `src/domain/agent/prompt-texts.ts` | `PromptKey` 加 `'autoContinue'` |
| `src/infrastructure/prompts/prompt-source.ts` | 引入 `auto-continue.md` 并加入 `embeddedPromptTexts` |
| `src/tests/contracts/agent-prompts-contract.test.ts` | 提示词数量 7 → 8；`autoContinue` 占位符断言（`{{task}}` / `{{stop_reason}}` / `{{occupancy}}` / `{{context}}`） |
| `src/bridge/dto.ts` / `store-bridge.ts` | 验证 `summary` 消息与自动继续 user 消息的投影（必要时补） |

### 11.2 CLI

| 文件 | 变更 |
|---|---|
| `virlen-cli/src/session_rt/settings.rs` | 不再收 `autoContinueEnabled` / `autoContinueMaxRounds`（会话级配置，由桌面端会话编辑；共用库的会话 CLI 照常生效）；帮助文案同步去掉两键 |
| `virlen-cli/src/tui/commands.rs` / `tui/mod.rs` | 帮助文本「可改项」补两个键 |
| `virlen-cli/src/tui/sink/map.rs` + `tui/sink.rs` | 三个新事件分类与渲染 + `tui/tests.rs` 对账 |
| `virlen-cli/src/run/render.rs` | headless 顺序输出渲染分支 |
| `virlen-cli/src/usage.rs` | `KINDS` 白名单加 `auto_continue`（顺手可补 `auto_respond`） |

### 11.3 文档

- `docs/AGENTS.md` 分册地图加 `auto-continue-plan.md` 一行。
- `docs/agents/13-locate-table.md` 加「改自动继续」定位行。
- `docs/adjudicator-plan.md` §2.4 补「新裁决器 kind `auto_continue`」。
- 实施后：`docs/agents/08-pitfalls-quality.md`（或对应分册）补实施坑与口径。

---

## 12. 文件清单（新增 / 修改）

| 文件 | 职责 |
|---|---|
| **新增** `virlen-core/src/agent/adjudicator/auto_continue.rs` | `AutoContinueAdjudicator`（`Adjudicator` 实现）、`AutoContinueVerdict`（action / progress / compressMode / reason）、解析与校验、facts / 提示词填充、单测 |
| **新增** `virlen-core/src/agent/adjudicator/transcript.rs` | 共享的上下文转录渲染（`render_context` / `clip_chars` / 预算常量），从 `auto_response.rs` 抽出，自动回应与自动继续共用 |
| **新增** `virlen-core/src/agent/auto_continue.rs` | 配置（`AutoContinueConfig` / 常量 / 严格布尔 / clamp）、触发线、**60% 强制规则**、`estimate_post_compress_tokens` 调用、压缩执行（`begin_compress` + `compress` + 记账 + `persist_result` + 事件）、「继续」消息构造、外循环辅助、`load_model_context` helper、单测 |
| **新增** `virlen-core/src/agent/prompts/auto-continue.md` | 自动继续裁决提示词（唯一物理源，4 个占位符） |
| 改 `virlen-core/src/agent/adjudicator/mod.rs` | `AdjudicatorKind::AutoContinue => "auto_continue"` |
| 改 `virlen-core/src/agent/adjudicator/auto_response.rs` | 改用共享 `transcript` 模块（删除本地重复渲染） |
| 改 `virlen-core/src/agent/prompts/mod.rs` | `AUTO_CONTINUE` 常量、`PromptTexts.auto_continue`、注册表 / 非空 / 占位符单测 |
| 改 `virlen-core/src/agent/compress/mod.rs` | 新增 `pub fn estimate_post_compress_tokens(mode, session, messages, tool_defs) -> Result<i64, String>`；把 raw/prune 的「渲染 + todo_recap」抽成共用函数（与 `compress()` 同口径） |
| 改 `virlen-core/src/agent/engine.rs` | `ToolLoopEnd` 枚举 + `execute_tool_loop` 返回值；轮次边界压缩钩子；`send_message_inner` 外循环；`load_model_context` helper（启动路径共用） |
| 改 `virlen-core/src/agent/event_types.rs` | 登记 3 个新事件 |
| 改 `virlen-core/src/agent/usage.rs` | 文档口径补 `auto_continue` |
| 改 `virlen-core/src/agent/engine/tests.rs` | 端到端用例（见 §13） |
| TS / CLI / 文档 | 见 §11 |

---

## 13. 测试清单

### 13.1 Rust 单测（`cargo test -p virlen-core --lib`）

**配置**
- `AutoContinuePrefs::default()` = 关 / 30 / 空串；部分字段 JSON 缺 maxRounds → 30；
- `normalize_max_rounds` clamp 到 1..100；
- `trigger_tokens = min(round(window × threshold% / 100), hard)`（含阈值缺省 / 脏值回 100）；
- `AgentEngine::auto_continue_config` 现读会话行；读设置 / 读会话行失败 → `disabled`（按关）；会话行不存在 → 退回内存快照。

**裁决器解析 / 构建**
- `action` / `progress` / `compressMode` 枚举大小写归一化；
- ```json 围栏 / 前后废话容错（同 `parse_json_object`）；
- `continue` 缺 `compressMode` → `Err`；`done` / `need_user` 缺 `compressMode` 允许；
- `continue` + `task_complete` → `Err`；
- `reason` 截断 300 字符；
- `build`：四个占位符全部替换；`task` 取最后一条非 autoContinue 的 user 消息；`round_boundary` 的 facts 正确。

**60% 强制规则 + 干跑估算**
- `raw` / `prune` 预计 `post = 60% × window`（整）→ 强制 `ai`；`post = 60%×window − 1` → 保留原方式；
- 裁决器给 `ai` → 不改；
- `estimate_post_compress_tokens` 与真实 `compress(raw/prune).context_tokens` 同值（含 `todo_recap`）；
- 估算失败（切片 ≤ 1 / `kept_blocks == 0`）→ 返回 `Err`；
- 干跑不落库、不调 provider（mock 断言 0 次调用）。

**压缩执行**
- `persist_result` 写遮罩 + 重载 `load_model_context` 应用遮罩；
- AI 模式只对 provider 副本还原附件（落库仍是 `attachment://`）；
- 记账 `kind="compress"`（仅 `out.llm` 非空时）；
- `out.context_tokens > hard` → 返回停止错误。

**引擎端到端（真 SQLite + 脚本 Provider，仿 `engine/tests.rs` 的 auto_respond e2e）**
- 开启 + 裁决 `continue`（`mid_task` → `prune`）且占用 ≥ 触发线 → 压缩 + 落库「继续」user 消息（`uiData.autoContinue=true`）+ 第二轮最终回复 + 裁决 `done` → `stream_end` 只发一次；事件含 `auto_continue` / `context_compressed` / `user_message_created`；`usage_ledger` 有 `auto_continue`；
- 默认关：无裁决调用、无「继续」、行为与现状一致；
- 60% 覆盖：裁决 `raw`、干跑 ≥ 60% → 实际压缩 `mode == "ai"`（provider 收到摘要请求）；
- 裁决器非法输出 / provider 报错 → 停止、无「继续」；
- `maxRounds` 到顶 → 停止（`status=max_reached`），无错误；
- 连续无工具调用保护（2 次）→ 停止（`status=no_progress`）；
- 取消 → 立即停止、无「继续」；
- 执行循环不按触发线压缩：占用过触发线但未超硬阈值 → 边界不裁决、不压缩（`auto_continue_round_boundary_skips_compression_below_hard_threshold`）；仅超硬阈值时轮次边界强制压缩再继续（`auto_continue_round_boundary_compresses` / `auto_continue_compresses_when_over_hard_threshold_and_continues`）；
- 压缩后仍超硬阈值 → `Err`、不发下一轮、无「继续」；
- `iteration_goal.is_some()` → 自动继续不启用；
- 可选：自动回应 + 自动继续组合（交互代答 + 继续跑完）。

**事件契约**
- `event_types_match_emit_sites` 自动覆盖 3 个新事件；
- CLI `every_engine_event_is_classified` 覆盖新事件。

### 13.2 TS（`npx vitest run`）

- `event-handler`：`user_message_created` / `context_compressed` 把消息追加进 store；`auto_continue` 埋点；
- `settingStore` 默认值与水合；设置页提交校正（1..100）；
- `agent-prompts-contract.test.ts`：8 个提示词 + 占位符；
- i18n 键契约测试（新文案）。

### 13.3 CLI

- `session_rt/settings.rs`：两个新键可读可写、预设与校验；
- `tui/sink/map.rs`：新事件分类表；`every_sink_branch_is_classified` / `every_engine_event_is_classified`；
- `run/render.rs`：新事件渲染（如实现）。

---

## 14. 实施顺序（建议）

| Wave | 内容 |
|---|---|
| 1 | core：`AdjudicatorKind::AutoContinue` + 裁决器 + `auto-continue.md` + 提示词注册 + 单测 |
| 2 | core：`compress::estimate_post_compress_tokens`（同口径）+ 60% 规则 + 压缩执行 helper + 单测 |
| 3 | core：`ToolLoopEnd`、轮次边界压缩、`send_message_inner` 外循环、事件、e2e 测试 |
| 4 | TS 契约镜像 + 设置页 UI + `event-handler` + i18n + 测试 |
| 5 | CLI 设置表 / TUI / headless 渲染 / 测试 |
| 6 | 文档索引 + 实施后补 pitfalls |

---

## 15. 已定口径与待确认

### 15.1 已按需求确定

| # | 项 | 结论 |
|---|---|---|
| 1 | 自动继续是否自动发送「继续」 | 是：`role="user"`、`content="继续"`、`uiData={autoContinue:true, round:N}` |
| 2 | 压缩方式谁决定 | **裁决器**（`AdjudicatorKind::AutoContinue`）按进度给 `ai` / `raw` / `prune` |
| 3 | 强制规则 | 裁决为 `raw` / `prune` 且**预计压缩后占用 ≥ 窗口的 60%** → 强制 `ai`（摘要压缩）；`>=` 判定 |
| 4 | 触发线 | `min(window × contextAutoCompressThreshold / 100, ContextLimit.threshold_tokens)`，`used >=` 触发 |
| 5 | 默认状态 | 关闭（会话级 `Session.autoContinue.enabled=false`，fail-closed） |
| 6 | 失败处理 | 裁决失败 / 非法 / 超时 / 压缩失败 / 仍超硬阈值 → 停止（不继续） |

### 15.2 原待拍板项（实施时按「本方案取值」落地，保留备选以便回看）

| # | 问题 | 本方案取值 | 备选 |
|---|---|---|---|
| 1 | 「预计后不小于 60%」的分母 | **窗口**（`post * 100 >= window * 60`，与 token 环 / 阈值同口径） | 当前占用（`post * 100 >= used * 60`，即压缩率 < 40% 就强制摘要） |
| 2 | 触发线是否复用 `contextAutoCompressThreshold`（默认 100%） | 复用（不读 `contextAutoCompress` 开关） | 新开 `autoContinueCompressThreshold` 键 |
| 3 | 是否在轮次边界（工具轮之间）也压缩 | **仅超硬阈值时**（2026-12-23 用户定：执行循环中不按触发线压缩） | 只在停止点压缩 / 按触发线在每个轮次边界压（已废弃） |
| 4 | 裁决器是否同时判 `continue/done/need_user` | 是（一次调用同时给 action + progress + compressMode） | 拆成两个裁决器 |
| 5 | `maxRounds` 默认值 | 30（1–100） | 5 / 20（2026-12-23 用户定改为 30） |
| 6 | 连续无工具调用保护阈值 | 2 次 | 1 次 / 不做（仅靠 maxRounds） |
| 7 | 自动继续是否使用 `contextCompressMode` 设置 | 不使用（方式由裁决器 + 60% 规则决定） | 作为裁决器的兜底 / 初始建议 |

---

## 16. 实施记录（落地清单与偏差）

### 16.1 用户补充的三点（超出原方案）

| 需求 | 落地 |
|---|---|
| 会话过程中可在 UI 开关自动继续 | `AgentEngine::auto_continue_config` 在**每个停止点 / 每个轮次边界**现读**会话行** `Session.autoContinue`（不只在 run 开局快照；按会话隔离）→ 浮层 / 主按钮改完，下一个停止点即生效；`maxRounds` / `stopPrompt` 同理（2026-12-23 会话级化，见 §16.2 末条） |
| 可动态配置「什么时候结束」的提示词（带默认） | 会话级 `Session.autoContinue.stopPrompt`（string，空串 = 用默认）；默认正文的**唯一物理源**是 `agent/prompts/auto-continue-stop.md`（`PromptTexts.autoContinueStop`，TS `promptText('autoContinueStop')`），`auto-continue.md` 里的 `{{stop_criteria}}` 占位符在 `build` 时填入 |
| 输入框作为配置入口 | `src/ui/pages/chat/components/input/auto-continue-menu.tsx`（挂 `input-toolbar.tsx`，传 `sessionId`）：「方框描边」一体化按钮（§11.149）—— 文案按钮 `.auto-continue-label` **直接切换**该会话开关（不弹窗），齿轮 `.auto-continue-config` 开配置弹窗（`Modal` + portal；最多继续次数 / 结束条件提示词 textarea + 恢复默认）；✕ / Esc 关闭（点遮罩不关）且关闭前先提交草稿；**无会话（新对话页）也可设**：先写 `chatState.selectAutoContinue`，发第一条消息建会话时由 `flow.ts::applyNewSessionPendingConfig` 带进 `Session.autoContinue` 并复位成默认（弹窗带 `.auto-continue-pending` 提醒「发送第一条消息后应用到新会话」）；只有会话 id 失效（读不到会话行）才禁用；未在设置页重复一份入口 |

### 16.2 与方案正文的偏差

- **轮次边界只压超硬阈值（2026-12-23 用户定，取代本行原「到触发线即裁决、失败跳过」口径）**：agent 执行循环中**不按触发线压缩**；`auto_continue_round_boundary` 只在 `used > hard`（本会被 `execute_llm_round` 入口报错终止本轮）且该会话自动继续开启时才调裁决器 —— 裁决失败 / `error / invalid / timeout` / 没给 `compressMode`（非取消）→ 回退默认压缩方式 `contextCompressMode`（压完仍超硬阈值 / 压缩失败 → `Err` 结束 run）；未超硬阈值时边界不裁决、不压缩，占用的「到触发线就压」只在**停止点**（agent 结束循环后，裁决 `continue` 时）发生。
- **无进展保护**：`no_progress` 检查放在写「继续」之前（方案伪代码先写再判，会留下一条没人回答的「继续」消息）。
- **写「继续」后重载上下文**：`current_messages = reload_model_context()` —— 否则下一轮请求看不到上一轮最终回复 / 刚写入的「继续」。
- **自动继续配置不留在全局设置 / CLI 设置表**：文本型提示词由桌面端浮层编辑（`SettingKind` 只有 Bool / Enum / Int）；2026-12-23 会话级化后两个旧全局键也从 CLI `SETTINGS` 移出（见下条）。
- **无工具调用保护按 `used_tools` 判**：`execute_tool_loop` 返回 `ToolLoopOutcome { end, used_tools }`（本次 loop 内至少执行过一轮工具）；外循环只在 `FinalAnswer && !used_tools` 时累加 / 判 `no_progress`，用过工具的继续轮次清零 —— 只按 `FinalAnswer` 判会把「调工具 → 最终答复」全算成空转（默认上限 10 实际只能续 2 次）。
- **`reload_model_context` 失败不再静默空上下文**：返回 `Result<Vec<Message>, String>`（读库失败 / 读到空 → `Err`）；停止点 / 写「继续」后 / 轮次边界三处 `?` 向上报错，不拿空列表发下一轮请求（只剩 system prompt）。
- **事件 `round` 1 基**：`adjudicate_auto_continue` 用 `continue_rounds + 1`（此前首轮裁决发 `round: 0`，CLI 会打「第 0 轮」）；`AdjudicationInput.round` 同值。
- **`auto_response.rs` 注释归位**：`parse_json_object` 搬到 `transcript.rs` 后残留的 `///` 错挂在 `reason_of` 上，已改成 `reason_of` 自己的描述。
- **新增回归测试 10 例**（core `auto_continue` 相关 22 → 32，其中引擎 e2e 6 → 13）：`no_progress`（连续两次纯文本继续）、`used_tools` 用工具可续 >2 次、no_gain 闸不重复压缩、压缩后仍超硬阈值 → `Err`、轮次边界裁决失败跳过压缩、运行中开开关在下一个停止点生效、裁决途中取消，以及 `last_compressed_tokens` / `compress_gain_allows` / `should_auto_compress` 单测。
- 新增测试：core `auto_continue` 相关 32 例（含 13 个引擎 e2e）、`compress::estimate_post_compress_tokens` 与真实压缩同值；TS 3 个文件 13 例（域规范化 / 三事件消费 / 浮层交互）。
- **开自动继续即联动 AI 自动回应（用户定）**：`auto_respond_active` = `autoRespondEnabled || autoContinueEnabled`（两键任一 JSON 布尔 true，`try_auto_respond` 每次交互现读）；**整包接管**（提问代答 + 授权自动批准），浮层新增 `.auto-continue-warn` 披露文案（中英同步；已于 2026-12-25 用户要求弹窗文案精简时删除，见末条）。测试：`auto_response::tests` 2 例、`engine/tests.rs::auto_continue_switch_enables_auto_respond`、`auto-continue-menu.test.tsx`（现断言无 `.auto-continue-warn`）；`run_auto_respond_scenario` 的 `session_id` 改 uuid（`storm_breaker` 调用史全局按 session_id 存，并行用例撞名会误判风暴）。
- **弹窗 + 倒计时（用户定）**：自动回应从「静默抢答（不弹窗）」改为「弹窗 + 后台并行裁决 + 倒计时（`autoRespondTimeoutSeconds` 默认 10、区间 1–120）」，到点无人应答 → 裁决答案；没答案 → 兜底（`user_choice` 单选取第一项 / 多选自定义「由你决定」/ 授权类拒绝）。相关 e2e 断言从「0 次弹窗」改为「1 次弹窗 + 1 次 `agent:user-interaction-auto-answered`」，见 `docs/adjudicator-plan.md` §3.1 / §3.6、`docs/agents/08-pitfalls-quality.md` §11.139。
- **设置改动后的自动续跑（2026-12-23 用户定）**：引擎只在**停止点**现读设置（§16.1 第一条），会话停下来之后在浮层里改 `autoContinueStopPrompt` / `autoContinueMaxRounds` / `autoContinueEnabled` 没有下一个停止点 → 现象「设了却没继续」（库里 `app_settings.autoContinueStopPrompt.updated_at` 比那次停止点裁决晚 89 秒）。改法：**引擎记「上一轮正常停在停止点」的会话**（`AgentEngine.stop_points`，内存态：取消 / 报错 / 迭代模式 / 进程重启后都不记 —— 宁可不动也不擅自花一次裁决）；浮层提交设置后 `await flushSettingsPersist()`（落库是 400ms debounce，而引擎**现读** `app_settings`，不等它写完就读到旧值）→ `retryAutoContinueAfterSettingsChange`（`services/chat/flow.ts`）→ 新命令 `agent_retry_from_stop_point` → `AgentEngine::retry_from_stop_point`：只有「有停止点标记 + `autoContinueEnabled === true`（现读）+ 不忙」才重判一次。`SendMessageOptions.retry_from_stop_point`（`#[serde(skip)]`，不走 IPC）让 `send_message_inner` 跳过首轮 tool loop / 不写用户消息 / 不重放 `session.before`，直接进停止点门禁 + 裁决（判 continue 就注入「继续」接着跑，`continue_rounds` 从 0 计）。命令回 `bool`：`false`（没重判）时前端**不走 `finishRound`**（否则会发「AI 回复完成」托盘通知 / 排 git 刷新 / 判自动压缩），只把临时点亮的 `working` 收回。守卫：`engine/tests.rs::retry_from_stop_point_rejudges_after_settings_change`（已断言重判的裁决请求带**新**的 `autoContinueStopPrompt`、首次那条带默认正文）/ `retry_from_stop_point_needs_stop_point_marker_and_enabled_switch`、`auto_continue_cancel_during_adjudication_stops_without_continue`（取消后重判 = no-op）、TS `tests/services/auto-continue-retry.test.ts` / `tests/ui/auto-continue-menu.test.tsx`。
  - 两条**行为口径**：每次重判都是一次新的 `send_message` → `continue_rounds` / `no_tool_streak` 归零（「最多继续次数」是**每次 run** 的额度，改一次设置再给一轮）；停止点标记在**开关关闭时也会记**（只看 `finished && !interrupted`），所以「打开开关」这个动作本身就可能让当前会话立刻重判并续跑。
  - 忙竞态：预检与 `acquire_run_slot` 之间有跳线程窗口，busy 文按 `MSG_SESSION_BUSY` 归 `Ok(false)`（不再当错误上报）；`dispose()` 清 `stop_points`；裁定器模板统一走 `transcript::fill_template`（**单遍**替换，用户文本里的 `{{context}}` 不再被展开）。
- **超硬阈值改为自动压缩再继续（2026-12-23 用户定）**：此前超过「上下文阈值」（`contextThresholdPercent`，默认 250% × 窗口）在 `execute_llm_round` 入口报错终止本轮对话；现在**该会话自动继续开启时**（`autoContinueEnabled` → 会话级 `Session.autoContinue.enabled === true`，关闭时行为不变）`auto_continue_round_boundary` 见到 `used > hard` 强制压缩再继续本轮：不看触发线 / no_gain 闸；裁决器（`stopReason=round_boundary`）+ 60% 强制摘要；裁决失败 / 超时 / 没给 `compressMode`（非取消）→ 回退 `contextCompressMode`（缺省 / 脏值 → `ai`）；压后仍超硬阈值 / 压缩失败 → `Err`（fail-closed）。埋点 `engine.auto_continue.hard_limit_compress`（`mode` / `fallback` / `used_tokens` / `hard_threshold_tokens`）。守卫：`engine/tests.rs::auto_continue_compresses_when_over_hard_threshold_and_continues` / `auto_continue_hard_threshold_falls_back_to_default_compress_mode` / `context_over_threshold_still_errors_when_auto_continue_off`、`auto_continue::tests::default_compress_mode_falls_back_to_ai`。
- **会话隔离 + 默认 30 + 输入框直接开关（2026-12-23 用户定，取代上文「全局 `app_settings` 键 / 浮层内开关」的表述）**：
  - 配置模型：`Session.auto_continue: AutoContinuePrefs { enabled: false, max_rounds: 30, stop_prompt: "" }`（`agent/types.rs`；`serde(default)` 缺字段走 Default）；持久化 `sessions.auto_continue TEXT` JSON 列（DDL 表尾 + `ensure_sessions_auto_continue_column` 老库 ALTER，不占 `SCHEMA_VERSION`；`row.rs` NULL → 默认；`sqlite.rs` upsert `ON CONFLICT` 更新该列）。全局 `app_settings.autoContinueEnabled` / `autoContinueMaxRounds` / `autoContinueStopPrompt` 删除（`SettingsStore` 与 CLI `SETTINGS` 不再收，旧库行忽略）；全局只留 `contextAutoCompressThreshold` / `contextCompressMode`。
  - 引擎：`AutoContinueConfig::from_prefs` / `disabled`；`AgentEngine::auto_continue_config(session_id, session_fallback, limit)` 每个停止点 / 轮次边界现读 `repo.get_session`（`Ok(None)` 退内存快照；读失败 fail-closed 关闭）；`retry_from_stop_point` 现读会话行 `auto_continue.enabled`；`auto_response::auto_respond_active(map, session_auto_continue)` + `prepare_auto_respond` 现读会话行（`Ok(None)` 退 `runtime.session`）。
  - 前端：`domain/chat/auto-continue.ts` 新增 `normalizeAutoContinue` / `autoContinueOf(session)`（默认关 / 30 / 空串）；`flow.createSession` 写默认 `autoContinue`；`sessionRepo.persistedSignature` 带 `autoContinue` + 新增 `flushPending()`；`flow.ts::retryAutoContinueAfterSettingsChange` 读 `autoContinueOf(session)`、先 `await sessionRepo.flushPending()`（引擎现读会话行）再调 `agent_retry_from_stop_point`，await 后重读最新会话；`auto-continue-menu.tsx` 改为 split 按钮：主 `.auto-continue-btn` 点击直接切换开关（`aria-pressed` + `is-on` + 三态 title），`.auto-continue-caret` 开浮层（去掉了开关 checkbox；标题带 `.auto-continue-state` 已开启/已关闭；保留 `.auto-continue-warn` 披露与草稿提交）；`input-toolbar.tsx` 传 `sessionId`；新文案同步 `en-US.json`；无会话（新对话页）也能开关 / 改次数 / 改结束条件 —— 先暂存 `chatState.selectAutoContinue`，`flow.ts::applyNewSessionPendingConfig` 建会话时写进 `Session.autoContinue` 并复位默认。
  - CLI：`session_rt/settings.rs` 去掉两个全局键与帮助文案（共用库时桌面端给会话开过的自动继续 CLI 照常生效）。
  - 守卫：`engine/tests.rs::auto_continue_is_isolated_per_session` / `auto_continue_switch_flipped_mid_run_takes_effect_at_next_stop_point`（改会话行）/ `retry_from_stop_point_rejudges_after_settings_change`（改会话行 `stopPrompt`）/ `retry_from_stop_point_needs_stop_point_marker_and_enabled_switch`、`auto_continue::tests::prefs_default_is_off_30_and_default_stop_prompt`、`session_db/tests/{sessions::auto_continue_prefs_roundtrip_and_lists,migration::legacy_sessions_table_gets_auto_continue_column}`、TS `tests/domain/auto-continue.test.ts` / `tests/services/auto-continue-retry.test.ts` / `tests/ui/auto-continue-menu.test.tsx`。
  - ⚠️ 契约同步点：`AutoContinuePrefs` ↔ TS `AutoContinueSettings` ↔ `autoContinueOf` 默认值（关 / 30 / 空串）；`auto_respond_active` 判据同步 `docs/adjudicator-plan.md` §3.1 / §3.7（TS 披露文案已于 2026-12-25 删除，见末条）。
- **新对话页也能设（2026-12-24 用户报「新会话无法设置自动回应的配置」）**：自动回应的日常开关入口是输入框的自动继续按钮，而欢迎页（还没有会话行）两个按钮原本是禁用的 —— 得先发一条消息才设得上。现在：无会话时读写 `chatState.selectAutoContinue`（`domain/chat/auto-continue.ts::defaultAutoContinue`：关 / 30 / 空串），控件不再 `disabled`（只有会话 id 失效、读不到会话行时才禁用），标题走「自动继续（新会话）：已开启 / 已关闭」、浮层加 `.auto-continue-pending` 提示；发第一条消息建会话时 `flow.ts::applyNewSessionPendingConfig` 把暂存配置与推理强度一并写进新会话，**并立刻复位暂存成默认**（开着自动继续 = AI 可自动回应并自动批准授权，不能让下一次「新对话」在用户没重新看的情况下沿用）；暂存不落库、不跨重启（与模型 / 推理强度 / Agent 同一路）。守卫：`tests/ui/auto-continue-menu.test.tsx`（无会话可开关 + 浮层改次数 / 结束条件 + 不触发重判 + 失效 id 禁用）、`tests/services/new-session-auto-continue.test.ts`（暂存落到新会话 + 用后复位）。
- **压缩时机校准（2026-12-23 用户定）**：压缩不在 agent 执行循环（工具轮次之间）按触发线做 —— 只在 **(a) agent 结束循环的停止点**（自动继续开启 + 裁决 `continue` + `used >= trigger_tokens`）或 **(b) 上下文超过硬阈值、本会被终止本轮对话时**（`auto_continue_round_boundary`，仅 `used > hard` + 自动继续开启；执行循环唯一的压缩入口）才执行。`should_auto_compress` 只服务停止点（`scope = "stop_point"`）；`auto_continue_round_boundary` 去掉按触发线的裁决 → 压缩分支（未超硬阈值直接 `Ok(false)`，不调裁决器）。守卫：`engine/tests.rs::auto_continue_round_boundary_skips_compression_below_hard_threshold`（150k 过 100k 触发线、未超 250k 硬阈值 → 无边界裁决、无 `context_compressed`）、`auto_continue_continues_compresses_and_stops_on_done` / `auto_continue_forces_ai_when_estimate_is_at_least_60_percent` / `auto_continue_skips_compression_when_last_compressed_still_over_trigger`（改为停止点压缩路径）、`auto_continue_round_boundary_compresses`（硬阈值 20k）、`auto_continue_compresses_when_over_hard_threshold_and_continues` / `auto_continue_hard_threshold_falls_back_to_default_compress_mode`、`context_over_threshold_still_errors_when_auto_continue_off`。
- **链式压缩遮罩只留最新一代 + 无效压缩循环闸（2026-12-25 真机「回应功能bug」：连压 4 次、prompt 涨到 722.7k）**：`apply_compaction_masks` 旧实现对每条遮罩区间都输出自己的 summary，而 `compress_slice` 从上一个 summary 起算 → 链式压缩的每一代旧摘要都留在 prompt 里（真机：3 万 token → 67 万）。现在被后一条区间覆盖的 summary 不再输出（`agent/context.rs`）；另加**无效压缩循环闸**：轮次边界上一次刚压过、这一轮实测占用 ≥ 压前（没降）→ 直接 `Err` 停下，不再压第二次（`auto_continue_round_boundary` 多一个 `last_boundary_compress_used: Option<i64>` 入参，`execute_tool_loop` 记；埋点 `engine.auto_continue.boundary_compress_no_gain`）。守卫：`agent/context.rs::chained_compactions_keep_only_the_newest_summary` / `long_chain_keeps_only_the_last_summary`、`session_db/tests/compactions.rs::chained_compactions_over_full_history_keep_only_the_newest_summary`、`engine/tests.rs::auto_continue_round_boundary_stops_when_compression_does_not_reduce_occupancy`；详见 §11.147（`docs/agents/08-pitfalls-quality.md`）。
- **输入框自动继续入口改「方框描边」一体化按钮 + 配置弹窗（2026-12-25 用户定，参照「方案 3 · 方框描边」）**：`.auto-continue-box`（开启 `is-on`）+ 文案按钮 `.auto-continue-label`（直接开关）+ 齿轮 `.auto-continue-config`（开配置弹窗）；弹窗用共享 `Modal`（`width={560}`（原 420，同日用户要求改大）、`className="auto-continue-dialog"`）+ `createPortal(..., document.body)`，✕ / Esc 关闭、**点遮罩不关**，关闭前提交草稿；**文案精简（同日用户定）**：只留控件与标签，删掉介绍 `.auto-continue-desc` / 披露 `.auto-continue-warn` / 「留空…」`.auto-continue-hint`（默认结束条件改用 textarea 占位符，textarea `rows={10}`）；弹窗内容样式在 `input/style.scss` 顶层 `.auto-continue-dialog`；`en-US.json`「自动继续选项」→「自动继续配置」并删三条旧文案。守卫：`tests/ui/auto-continue-menu.test.tsx`；详见 §11.149。
