# Virlen CLI TUI 第三轮方案 —— 事件闭环与终端集成

> **一句话**：引擎已经发出、而 CLI 还没消费的两类事件（`retrying` / `tool_progress`）补齐；
> 再把三件「终端能做得更好」的补上（逐帧同步输出 / 原生剪贴板 / 工具耗时）；
> 最后收四个交互细节（会话面板搜索 / kill ring / 上下文分级 / footer 字形）。
>
> **与既有方案的关系**：`cli-tui-product-plan.md`（Wave 0–W5）与 `cli-tui-tech-plan.md`（T0–T9）**不重排编号**；
> 本文件是第三轮，项目用字母 **A–H** 标识，另有一个前置项目 **0**。
> 落地后按既有约定并入 `docs/agents/07-pitfalls-cli.md`（§11.127），并在 `docs/AGENTS.md` 路由表登记。

- **适用范围**：`src-tauri/virlen-cli/src/tui/**`（主）+ `src-tauri/virlen-core/src/agent/event_types.rs`（项目 0 新增）+ `src-tauri/virlen-cli/src/tui/sink/map.rs`。
- **基线（本轮开工前实测，2026-12）**：
  `cargo test -p virlen-cli --lib` **549 passed / 0 failed / 2 ignored**；`--ignored`（perf）2 passed；golden 1 passed；
  `cargo clippy -p virlen-cli --all-targets -- -D warnings` 零告警；`cargo test -p virlen-core --lib` **1343 passed / 4 ignored**。

---

## 0. 为什么是这几件

### 0.1 对照 pi-main 的事实（实读其源码，非文档转述）

| 维度 | pi-main | 我们（本轮开工前） |
|---|---|---|
| 规模 | `packages/tui` src 18.2k + test 19.1k 行；`coding-agent/modes/interactive` 20.8k 行 | `tui/` 含测试约 12.4k 行（src 约 8k） |
| 逐帧同步输出 | **每帧**包 `?2026h … ?2026l`（`tui-main-screen.ts:285/307`、`tui-alt-screen.ts:1758/1807`） | 无：`term.rs:238::draw` 直接 `terminal.draw` |
| 整屏重绘 | 增量 diff | 内容区逐格 `AlwaysUpdate`（`view/mod.rs:474::mark_full_repaint`） |
| 剪贴板 | 原生（win32/darwin）+ Linux 命令行工具 + OSC52 兜底；**只有真复制成功才报 Copied**（`tui-alt-screen.ts:1496-1499`） | 只有 OSC52，且**无条件**报「已复制 N 字符」 |
| 重试提示 | `RetryStatusIndicator`：`Retrying (2/5) in 3s… (interrupt to cancel)` + 倒计时（`status-indicator.ts:56-78`） | 无（引擎发了，CLI 当未知事件丢掉） |
| 工具参数进度 | （无直接对应，靠 spinner + 计时） | 无（引擎发了，表里登记成别的事件——理由写错） |
| 工具耗时 | 运行中 `Elapsed 4.2s`、结束 `Took 4.2s`（`render-utils.ts::toolTimerText`） | 无 |
| 输入编辑 | undo + kill ring + yank/yank-pop + 原子粘贴块 | undo + 按词编辑；**kill 掉的内容粘不回来** |
| 会话选择 | selector + search + preview（936 + 221 行） | 面板有过滤能力，但**只对模型面板开启** |
| markdown | `marked`（完整 GFM，含表格）+ LaTeX + OSC 8 | 手写 lite（标题/列表/引用/代码/粗斜体/链接），**无表格** |
| 代码高亮 | 代码块 + `read` 结果（按扩展名，`theme.ts:936::highlightCode`） | 代码块有（注释/字符串/数字/关键字），**工具正文没有** |

### 0.2 两个「为什么会漏」的根因（本方案的真正起点）

1. **守门只做了一半。**
   `tui/tests.rs::every_sink_branch_is_classified` 只校验「`sink.rs` 有分支 → 表里登记」，
   **不校验「引擎会发 → 表里登记」**。于是 `retrying` 落进 `Class::Unknown` →
   `map::note_unknown` 写一行日志 → `return`（`sink.rs:52-56`）——界面上什么都不会发生。
   那条日志在 `%TEMP%\virlen-cli-tui.log`，没人会去看。

2. **登记了但理由写错。**
   `tool_progress` 在 `sink/map.rs` 的 `IGNORED` 里，理由写的是「工具实时输出走 raw `agent:tool-output`」——
   把两件事混成一件。`tool_progress` 是**模型正在累积工具参数**（`{index,name,chars}`，`llm_round.rs:776`），
   桌面端用它显示「正在写入 · 1.2k 字符」（`event-handler.ts:149`）。

→ 所以第一个要做的不是功能，是把这道门补成**双向**（项目 0）。否则这一轮的修复也只是"这次记得了"。

---

## 1. 通则（所有项目共同遵守）

1. **状态机不碰 IO**：终端写（同步输出 / 剪贴板 / 标题 / 铃声）只在 TUI 线程；状态机只置「待办」，
   结果经 `UiEvent` **回灌**（与 `SessionChoices` / `Settings` 同一条形状）。
2. **事件语义只解释一次**（`state/event.rs`）；`view` 只画。
3. **新增 `UiEvent` 变体必须有默认行为**，且**旧用例一行不改仍全绿**（技tech-plan §0 的既有契约）。
4. **行缓存失效口径不变**（§11.125）：凡 `rows::build` 读到的状态，要么进缓存键、要么由写入点推进 `rev`。
   本轮**刻意不新增**「每帧都变」的行内文本（见项目 C 的取舍）。
5. **宽度纪律**：撑满宽度的行（header / 输入块元信息 / footer）不许出现歧义宽度字符（`·` `…` `⚠` `⏸` `—`）。
   新文案一律用 ASCII 分隔符或**全角**标点（全角是确定宽度 2 列，ratatui 与终端一致）；字形只放在不撑满的块里。
6. **每个项目的交付定义**：代码 + 纯逻辑单测 + 帧级断言（`view/tests.rs`，`rows_builds` / `testkit::assert_fits`）
   + 需真终端的项目附一条手验步骤 + 坑文档一行。

---

## 2. 项目 0：事件清单双向对账（先做，A/B 依赖它）

### 2.1 现状

- core **没有**导出事件类型清单常量（`sink/map.rs` 文件头已注明：`AgentEventType` 只在 TS 侧有类型）。
- `map.rs::HANDLED / IGNORED / FALLBACK` 是跨 crate 契约的**手抄本**，靠人记。
- 现有护栏只做单向（`sink.rs` 分支 → 表）。

### 2.2 设计

**core**：新增 `src-tauri/virlen-core/src/agent/event_types.rs`

```rust
//! 引擎会 emit 的全部事件类型名 —— `AgentEvent::new("…")` 的字面量全集。
//!
//! ⚠️ 与 TS 侧 `AgentEventType` 是同一条契约的两份镜像：改名 / 新增必须两处同步（铁律 1 / 2）。
pub const AGENT_EVENT_TYPES: &[&str] = &[ /* … */ ];
```

自检（源码扫描，与仓库既有的 `app_layers_do_not_leak`、`native_tools` 名单对账同一手法）：
扫 `src/agent/**/*.rs` 里 `AgentEvent::new(` 之后的第一个字符串字面量，断言集合 == 常量。
漏补常量 → **core 自己红**，而不是等 CLI 发现。

**CLI**：`tui/tests.rs` 把断言补成两个方向

```rust
// 方向 1（已有）：sink.rs 有分支 → 表里登记
// 方向 2（新增）：AGENT_EVENT_TYPES 的每一项都在 HANDLED ∪ IGNORED ∪ FALLBACK 里
```

**`IGNORED` 的门槛提高**（写进注释与用例）：理由必须回答「**这个事件里的字段为什么与界面无关**」，
不能只说「走别的通道」（`tool_progress` 就是这么写错的）。用例里加一条长度/关键词检查的弱约束即可，
真正的把关是评审。

### 2.3 边界

- 桥协议名（`agent:tool-output` / `agent:user-interaction-request` / `agent:round-boundary` / `agent:provider-request`）
  不是 `AgentEvent.type_`，**不进**这张表（现状已如此，别混）。
- 老形态 `tool_result` 继续留在 `FALLBACK`。

### 2.4 用例 / 验收

| 用例 | 位置 |
|---|---|
| `event_types_match_emit_sites`（源码扫描对账） | core `event_types.rs` |
| `every_engine_event_is_classified`（方向 2） | `tui/tests.rs` |

验收：`cargo test -p virlen-core --lib event_types`、`cargo test -p virlen-cli --lib classified`。

---

## 3. 项目 A：`retrying` —— 重试可见

### 3.1 契约

引擎在「请求失败、即将重试」时发（`llm_round.rs:625::emit_retrying`），载荷：

```jsonc
{ "attempt": 2, "max": 5, "delayMs": 4000, "error": "原文（含换行，不能直接拼进界面文案）" }
```

语义（`llm_round.rs` 注释原文）：**它不是失败**——不写 `sessionRuntime.error`、不点亮错误条，界面只显「在重试」。
桌面端口径（`event-handler.ts:55-58`）：只有 `retrying` 点亮它，**任何其它事件**都说明这次重试已经过去了 → 清空。

### 3.2 状态机

```rust
UiEvent::Retrying { attempt: u32, max: u32, delay_ms: u64, error: String }

pub(crate) struct RetryState {
    attempt: u32,
    max: u32,
    /// 这一轮等待的绝对截止时刻（`now_ms() + delay_ms`）—— 用绝对时间，重绘节拍抖动不会累积误差
    deadline_ms: i64,
    error: String,
}
// UiState 增加字段：retrying: Option<RetryState>
```

- **清空口径**：`apply()` 入口 `if !matches!(ev, UiEvent::Retrying { .. }) { self.retrying = None }`
  （与桌面端逐字对齐；`RunFinished` / `SessionOpened` / `Shutdown` 自然被覆盖）。
- **连续重试**：后一帧覆盖前一帧（deadline 重算）。
- `error` 原文**进状态但不进 footer**（含换行；也不适合当系统标题）。只在 `/status` 的扩展里给（见 3.6 延后）。

### 3.3 渲染（footer 左区）

- 位置：`view/mod.rs:384::render_footer` 的 `left`，**替换**「思考中 Ns」这一段。
  理由：重试期间「本回合已用时」不再是用户关心的信息；用时在回合结束那行照旧给（`✓ 完成 · 用时 4.2s`）。
- 文案（优先级：`compressing` > `retrying` > 思考中）：

  | 情形 | 文案 |
  |---|---|
  | `remaining > 0` | `正在重试 2/5（3s 后）` |
  | `remaining <= 0` | `正在重试 2/5`（引擎应马上发后续事件） |

  颜色 `t.warning`；分隔符全角括号（确定 2 列），**不用** `⚠` / `·`。
- **宽度降级**（纯函数，便于单测）：

  ```rust
  fn retry_text(st: &UiState, now_ms: i64, budget: u16) -> Option<String>
  ```
  预算够 → 全形；不够 → `重试 2/5`；仍不够 → `None`（不画）。
  预算 = `area.width - 右侧键位提示宽度 - 已用左区宽度`（与现有「队列 N」的可点判定同一套算法）。
- **不写窗口标题**：标题是「注意力提示」通道（PJ）；重试是过程，重试 3 次会闪 3 次系统标题，且恢复要靠别的路径。
  明确记入非目标。

### 3.4 与取消的关系

- Esc 两次取消沿用现状（`interrupt_armed` + `Action::Cancel`）；引擎 `wait_retry` 的睡眠**可取消**。
- 取消后仍是 `RunFinished`（`ok=false`）→ 重试横幅被入口规则清掉。

### 3.5 用例

| 用例 | 断什么 |
|---|---|
| `retrying_shows_attempt_and_countdown` | footer 含 `2/5` 与 `（3s 后）`；`rows` 里没有「思考中」 |
| `any_other_event_clears_retrying` | 任意 `Usage` / `Notice` 之后横幅消失 |
| `retrying_does_not_survive_the_turn` | `RunFinished` 后横幅消失 |
| `retry_text_degrades_to_the_short_form` | 纯函数三级降级 |
| 帧级 `footer_line_has_no_ambiguous_width` | `testkit` 口径（顺带覆盖项目 H 的 footer 清理） |

### 3.6 验收

`cargo test -p virlen-cli --lib retry`；肉眼：拔网线发一句 → footer 出现倒计时，插回网线 → 横幅消失、正文继续。

---

## 4. 项目 B：`tool_progress` —— 参数累积可见

### 4.1 契约

模型**正在生成工具参数**期间（`llm_round.rs:776`），已按 `TOOL_PROGRESS_INTERVAL_MS` 节流：

```jsonc
{ "index": 0, "name": "edit_file", "chars": 1200 }   // 不带参数内容
```

### 4.2 状态机

```rust
UiEvent::ToolProgress { name: String, chars: u64 }
// UiState 字段：tool_progress: Option<(String, u64)>
```

清空点：`ToolStart`（真正开始执行）/ `ToolDone` / `RunFinished` / `Compressing(true)`。

### 4.3 渲染

- footer 左区，**追加**在「思考中 Ns」之后：`正在写入 edit_file（1.2k 字符）`。
- 优先级低于 `retrying`（重试期间模型还没开始写参数）；与「队列 N」并存时按宽度预算依次降级。
- 字数格式复用 `state/event.rs::count`（`<1000` 原样，否则 `1.2k`），把它提到 `state/mod.rs` 作为共享格式化
  （两处格式化必须同一口径，否则同一个数在两行显示不一样）。

### 4.4 用例 / 验收

`tool_progress_shows_in_the_footer`、`tool_start_clears_progress`；
验收：`cargo test -p virlen-cli --lib progress`；肉眼：让它改写一个 200 行的文件，观察 footer。

---

## 5. 项目 C：工具行耗时

### 5.1 数据来源（只在 TUI 侧，不碰引擎契约）

`sink.rs` 增加：

```rust
started: Mutex<HashMap<String, Instant>>,   // toolCallId → 开始时刻
```

- `tool_call`（无 `result` 的那一帧，已有分支）→ `insert(id, Instant::now())`
- `tool_result_created` → 从 `msg.toolCallId` 取 id → `remove` → `ms: Option<u64>`
- 兜底：无 id / 无 start（断点恢复、历史重放、事件乱序）→ `None`，**不显示**（不显示 `0.0s`）

### 5.2 事件与渲染

- `UiEvent::ToolDone { …, ms: Option<u64> }`
- `state/event.rs` 里结果行的 detail 拼装加一段：`ok · 1.2k 字符 · 4.2s`
- 格式函数 `elapsed_text(ms: u64) -> String`：`<1000` → `0.4s`（1 位小数）；`<60s` → `12s`；否则 `1m02s`；上限 6 列。

### 5.3 为什么不做「运行中实时秒数」（与 pi 的差异，写清取舍）

每个 100ms 改一次工具行的 `detail` → 写入点 `touch()` → **整段行缓存每帧重建**，
正好把 T9 的结论（3000 行内容帧 2.75ms、纯滚动帧 0.49ms、`rows_builds` 增量 0）打回去。
运行中已有 spinner + 实时输出尾部（`tool_tail`），信息足够。**只记结束那一次**。

### 5.4 用例 / 验收

`tool_detail_carries_the_elapsed`、`no_start_means_no_elapsed`、`elapsed_text_is_compact`；
验收：`cargo test -p virlen-cli --lib elapsed`；肉眼：一次多工具回合后，最慢的那一步能一眼看出来。

---

## 6. 项目 D：逐帧同步输出（CSI 2026）

### 6.1 现状与风险

- `term.rs:238::draw` → `autoresize()` + `terminal.draw(...)`，一次 flush。
- `view/mod.rs:474::mark_full_repaint` 把内容宽度内**每个格子**标 `AlwaysUpdate`（conhost 宽字符残影的代价），
  即**每帧重写整屏**（100×30 格 ≈ 数十 KB），流式时 10 fps。

没有同步输出，终端可能在两批写入之间取帧 → **撕裂 / 闪烁**（Windows Terminal 上最明显）。

### 6.2 设计

```rust
// term.rs —— 纯函数，字节形态可单测
const SYNC_BEGIN: &str = "\x1b[?2026h";
const SYNC_END: &str = "\x1b[?2026l";

impl Tui {
    /// 成对：闭包成功与否都写 end（提前 return / Err 都不能把终端留在「暂缓渲染」）
    fn with_sync<T>(&mut self, f: impl FnOnce(&mut Self) -> T) -> T {
        if sync_disabled() { return f(self); }          // 逃生阀
        self.write_seq(SYNC_BEGIN);                      // 失败只记日志
        let out = f(self);
        self.write_seq(SYNC_END);
        out
    }
}
```

`draw` 改为：

```rust
let r = self.with_sync(|t| t.terminal.autoresize()
    .and_then(|()| t.terminal.draw(|f| view::render(f, st)).map(|_| ())));
```

两条硬约束：

1. **`begin/end` 的 IO 错误不进 `fails` 计数**：否则「不认 2026 的终端」会被判连续失败 → 误降级到顺序输出模式。
   真正决定降级的仍然只有 `draw` 本身。
2. **逃生阀**：`VIRLEN_CLI_NO_SYNC_UPDATE=1` 时整段跳过（只给排障用，`/help` 不必提，写在坑文档里）。

### 6.3 兼容性

| 终端 | 行为 |
|---|---|
| Windows Terminal / iTerm2 / kitty / WezTerm / xterm | 原生支持，帧原子化 |
| conhost（Windows 10 默认） | VT 解析器把未知私有模式丢弃 → 退化为无同步，**不报错、不卡住** |
| tmux 3.2+ | 原生支持；更老的版本丢弃序列 |
| 关键点 | 2026 只是「暂缓渲染」的提示；不支持的终端**根本不暂存**，因此不存在「卡在 begin 里不刷新」 |

> crossterm 0.29 的 `BeginSynchronizedUpdate` 在 Windows 上 `is_ansi_code_supported() = true`（已读源码确认），
> 即会真写序列，而不是走 WinAPI 空实现。

### 6.4 用例 / 验收

| 用例 | 断什么 |
|---|---|
| `sync_sequences_are_exactly_the_spec_bytes` | `"?2026h" / "?2026l"` 前后缀 |
| `with_sync_writes_end_even_when_the_closure_fails` | 注入 Err，断言 `end` 仍被写 |
| 既有 `draw` 失败计数用例 | 一行不改，仍绿（证明没把 sync 错误算进去） |

验收：`cargo test -p virlen-cli --lib sync`；**手验**（必须做）：WT / conhost / tmux 各跑一次长回答流式，
记录「是否有整屏闪烁」，写进坑文档。

---

## 7. 项目 E：剪贴板（原生优先 + 诚实回显）

### 7.1 现状

`viewport.rs:461::copy_to_clipboard` 只排队文本 → `app/mod.rs` 排空（`take_clipboard`）→ `term::osc52_copy` →
回显「→ 已复制 N 字符」（**状态机在排队时就已经写好了这句**，与实际成败无关）。

两个问题：
1. **conhost 不实现 OSC 52**（Windows Terminal 才实现）——本项目的 Windows 10 主战场恰好是 conhost，
   拖选复制会**静默无效**；
2. 回显**谎报**成功（pi 的注释明确要求「只在真复制成功时报 Copied」）。

### 7.2 设计

**新文件 `tui/clipboard.rs`**

```rust
pub(crate) enum Copied {
    /// 系统剪贴板（Windows 原生 CF_UNICODETEXT）
    Native,
    /// OSC 52（终端自己处理；不支持时静默无效）
    Osc52,
    /// 两条都失败
    Failed(String),
}

pub(crate) fn copy(text: &str) -> Copied;
```

- `#[cfg(windows)]`：`OpenClipboard(nullptr)` → `EmptyClipboard()` → `GlobalAlloc(GMEM_MOVEABLE, …)` +
  `GlobalLock` 写 **UTF-16LE（含结尾 NUL）** → `SetClipboardData(CF_UNICODETEXT, h)` → `CloseClipboard()`。
  剪贴板被别的进程占用时 `OpenClipboard` 失败 → **重试 3 × 20ms**。任一步失败 → 关闭句柄 → 返回 `Err`。
  线程要求：Win32 剪贴板要求同一线程 open/close —— 调用点就在 TUI 线程，满足。
- 其它平台：`Osc52`（保持现状；tmux 包装不变）。
- Windows 原生失败 → 再试 OSC52 → `Osc52`；两条都失败 → `Failed(原因)`。

**回显改为 IO 完成方回灌**（这是本轮唯一新增的「回流事件」）：

```rust
UiEvent::CopyResult { chars: usize, outcome: CopyOutcome }   // Native / Osc52 { capped: bool } / Failed(String)
```

状态机只存「最近一次复制提示」（替换 `copy_notice` 的生成点），三档文案：

| outcome | 文案 |
|---|---|
| Native | `→ 已复制 18 字符` |
| Native + 超限截断 | `→ 已复制 18 字符（原文 120000 字符，超出上限已截断）` |
| Osc52 | `→ 已发送 OSC52（18 字符，终端不支持时不生效）` |
| Failed | `→ 复制失败：<原因，截断 30 字符>` |

**为什么必须回灌**：状态机在排队时不知道成败，而「猜一个结果」正是现在这句谎报的来源。

### 7.3 依赖

```toml
[target.'cfg(windows)'.dependencies]
windows-sys = { version = "0.61", features = [
  "Win32_Foundation", "Win32_System_DataExchange", "Win32_System_Memory", "Win32_System_Clipboard",
] }
```

`windows-sys 0.61.2` **已在 lockfile 里**（GUI 侧 `src-tauri/src/clipboard_files/windows.rs` 用同一套 API 读剪贴板），
不新增 crate 版本；依赖只加在 `virlen-cli`（GUI 二进制的体积不受影响）。

不做「读剪贴板」：粘贴走终端的 bracketed paste（`EnableBracketedPaste` 已开），不需要 API。

### 7.4 用例 / 验收

| 用例 | 位置 |
|---|---|
| `copy_notice_text_has_three_forms` | `state/viewport.rs` 纯函数 |
| `copy_all_is_capped_and_says_so`（**改写**：断言回灌后的文案） | `state/tests.rs` |
| `#[cfg(windows)] #[ignore] native_copy_roundtrip` | `clipboard.rs`（本地手跑，不进 CI） |

验收：`cargo test -p virlen-cli --lib copy`；**手验**：conhost + Windows Terminal 各复制一次，粘贴到记事本核对。

---

## 8. 项目 F：`/sessions` 面板可搜索

- `overlays.rs:301::PickerPurpose::filterable()`：`matches!(self, Self::Model)` → `matches!(self, Self::Model | Self::Sessions)`。
- 输入块与渲染**自动生效**：`key.rs::key_for_picker` 已按 `list.is_filterable()` 路由字符；
  `dialog.rs:254` 已按同一条件画搜索行与光标。
- 命中口径：`PanelList::matches` 看 `item.label`（会话行 label 已含「日期 · 标题 · 模型」），无分组 → 不涉及分组名命中。
- 用例：`session_picker_is_filterable`（开面板 → 输入 → 候选收敛 → 回车切到正确会话）、
  `model_picker_filter_is_unchanged`（回归）。
- 延后：**预览窗格**（选中即显示最后几条消息）——要读库、要新布局，单独一轮。

---

## 9. 项目 G：kill ring / `Ctrl+Y`

- `EditorState` 增加 `kill_ring: Vec<String>`：上限 10，**相邻相同不重复**。
- 压入点（删之前先取被删文本）：`kill_to_start`（`Ctrl+U`）、`kill_to_end`（`Ctrl+K`）、
  `delete_word_backward`（`Ctrl+Backspace`）、`delete_word_forward`（`Ctrl+Delete`）。
- **累积口径**（readline）：同一段连续操作里相邻的 kill 合并成一条（向前删 prepend、向后删 append），
  由「上一次动作是 kill 且无其它编辑」判定（与撤销栈的 `typing_run` 同一手法，不用时钟）。
- `Key::Yank`（`Ctrl+Y`）：插入 ring 最近一条到光标处；`snapshot(false)` → **可被 `Ctrl+Z` 撤销**。
- **不做 `Alt+Y`（yank-pop）**：多数终端把 `Alt+Y` 送成 `ESC y`，与「Esc 上膛取消回合」冲突；留作延后。
- `commands::KEY_HINTS` 补一行 `Ctrl+Y 粘回刚删掉的内容`（`F1` 浮层与 `/help` 自动带上）。
- 用例：`yank_pastes_the_last_kill`、`consecutive_kills_accumulate_as_one`、`yank_is_undoable`。

---

## 10. 项目 H：上下文百分比分级 + footer 字形清理

- `view/mod.rs::render_header`：`ctx N%` 按阈值上色 —— `>=90` → `t.error` + `BOLD`；`>=70` → `t.warning`；否则 `t.faint`。
  **阈值只影响颜色**，不参与任何闸门判断（压缩闸门是 core 的 `COMPRESS_MIN_RATIO = 0.4`，两者别混）。
- 顺带清理：footer 的 `⏸ 再按一次 Esc 取消回合` 里 `⏸` 是歧义宽度字符（U+23F8），是全宽行 → 换成 ASCII（`||`）或去掉图标。
- 用例：三档颜色（帧级断言 `Style.fg`）+ `footer_has_no_ambiguous_width_chars`（`testkit`）。

---

## 11. 新增契约一览（评审用）

| `UiEvent` 变体 | 载荷 | 谁发 | 何时清空 / 生命周期 | 渲染位置 |
|---|---|---|---|---|
| `Retrying` | `attempt, max, delay_ms, error` | `sink`（`retrying`） | 任何**其它**事件到达即清 | footer 左区（替换「思考中」） |
| `ToolProgress` | `name, chars` | `sink`（`tool_progress`） | `ToolStart` / `ToolDone` / `RunFinished` / `Compressing(true)` | footer 左区（追加） |
| `CopyResult` | `chars, outcome` | `app`（IO 完成后回灌） | 只活到下一次按键（沿用现状） | footer 左区 |
| `ToolDone`（**改**） | 增 `ms: Option<u64>` | `sink` | 行内一次性 | 工具结果行 detail |

---

## 12. 实施顺序与文件所有权

| 波次 | 项目 | 主文件 | 并行 |
|---|---|---|---|
| **W0** | 0（双向对账） | `core/agent/event_types.rs`（新）、`tui/sink/map.rs`、`tui/tests.rs` | — |
| **W1** | A + B + C | `tui/sink.rs`、`tui/state/{mod,event}.rs`、`tui/view/mod.rs` | 三者同文件 → **串行** |
| **W2** | D | `tui/term.rs` | 可与 W1 并行（不同文件） |
| **W2** | F | `tui/state/overlays.rs`、`tui/state/tests.rs` | 可与 W1 并行 |
| **W3** | E | `tui/clipboard.rs`（新）、`tui/app/mod.rs`、`tui/state/viewport.rs`、`Cargo.toml` | 与 W1 有 `state` 交集 → 排在 W1 后 |
| **W3** | G | `tui/state/{editor,key}.rs`、`tui/commands.rs` | 与 E 可并行（不同文件） |
| **W4** | H | `tui/view/mod.rs`、`tui/view/tests.rs` | 与 W1 冲突 → 排最后 |

**提交粒度**：每个项目一个提交（E 拆「FFI + 回灌」两个），便于单独回滚。

---

## 13. 门禁与验收清单

```powershell
# 每步都跑（W1 起每次改完都跑前两条）
cd src-tauri
cargo test -p virlen-cli --lib
cargo clippy -p virlen-cli --all-targets -- -D warnings
cargo test -p virlen-cli --lib golden            # 四帧不得变（除非本轮有意改渲染）
cargo test -p virlen-cli --lib -- --ignored      # perf 骨架（2 条）
cargo test -p virlen-core --lib                  # 项目 0 之后每次都要
```

| 指标 | 基线 | 目标 |
|---|---|---|
| `virlen-cli --lib` | 549 passed / 2 ignored | ≥ 563 passed（新增 ≥ 14 条） |
| golden 四帧 | 1 passed | 1 passed（A/B 只动 footer；C 动结果行 → **C 会让 golden 变**，需同步更新快照并说明原因） |
| clippy | 0 | 0 |
| `virlen-core --lib` | 1343 / 4 ignored | ≥ 1345（项目 0 的 1–2 条） |

> ⚠️ 项目 C 会改 `view/golden/*` 里工具结果行的文本（`· 4.2s`）。更新快照时必须在提交信息里写明
> 「golden 变化来自新增耗时字段」，否则后人分不清是渲染回归还是有意的格式变更。

**真终端手验（不能省，逐条记录到坑文档）**

1. D：WT / conhost / tmux 各跑一次长回答流式 → 有无整屏闪烁。
2. E：conhost / WT 各复制一次 → 粘贴到记事本核对；再在 conhost 上验证回显是否变成「已发送 OSC52」。
3. A：拔网线 → footer 出现「正在重试 2/5（Ns 后）」；插回 → 横幅消失、正文续上。
4. G：`Ctrl+K` / `Ctrl+Y` 组合；再 `Ctrl+Z` 撤销。

---

## 14. 风险与回滚

| 风险 | 影响 | 处置 |
|---|---|---|
| CSI 2026 在不支持的终端上写坏 | 低（未知私有模式被丢弃） | 逃生阀 `VIRLEN_CLI_NO_SYNC_UPDATE=1` |
| 同步输出若不成对（某条 early return） | **高**：整屏不刷新 | 成对性收在 `with_sync` 一处 + 一条注入 Err 的用例；手验三终端 |
| Win32 剪贴板被占用 | 复制失败 | 3×20ms 重试 → OSC52 → 明确失败文案 |
| 新 footer 文案过宽 | 挤掉右侧键位提示 | 三级降级纯函数 + 宽度预算用例 |
| 事件表漏登记 | CI 红（可接受） | 项目 0 的双向断言 |
| 项目 C 让 golden 变 | 评审噪声 | 提交信息写明原因；golden diff 单独看 |

回滚：项目 0 必须先于 A/B（A/B 要改表）；其余互不依赖，可单独 revert。

---

## 15. 文档落点

| 内容 | 落点 |
|---|---|
| 本方案 | `docs/cli-tui-runtime-plan.md`（本文件） |
| 路由 | `docs/AGENTS.md` 的分册地图加一行（「改 CLI 的事件消费 / 终端集成」→ 本文件） |
| 实施记录 | 落地后追加 `docs/agents/07-pitfalls-cli.md` **§11.127**：症状 → 根因（守门单向 + 理由写错）→ 修法（逐项）→ 验收数字 → 未做项 |
| 键位 | 项目 G 的 `Ctrl+Y` 进 `commands::KEY_HINTS`（`F1` 浮层 / `/help` 单一源） |

---

## 16. 实施偏差（落地后回填，2026-12）

逐条只写与上文**不一致**的地方（一致的不重复）。实施记录见 `docs/agents/07-pitfalls-cli.md` §11.127。

1. **项目 C 换了数据源**：原计划在 `sink.rs` 自建 `Mutex<HashMap<String, Instant>>` 计时；实读代码发现
   引擎已经量好了（`tool_executor.rs` 把 `step.started_at` 的差值写进 `message.elapsedMs`，落库字段与
   历史同一份）。改成直接读 `elapsedMs` —— 少一份状态、历史回放（`history_lines`）与实时路径自动同一个数、
   也不怕事件乱序配对错。没有 `elapsedMs` 仍是不显示（不是 `0.0s`）。
2. **项目 G 撞上既有键位**：`Ctrl+Y` 原本是「重做」（§9 没提到这一点）。按 readline 口径把它让给 yank，
   **重做改到 `Ctrl+Shift+Z`**（Windows 由 `ToUnicodeEx` 的大小写决定，Unix 带 CSI-u 时同样）；
   老终端不区分 `Ctrl+Shift+Z` 与 `Ctrl+Z`（都送 `0x1A`），那里重做会退回撤销 —— 有意的取舍。
   `keybinds` 的动作表 / 键名表 / 显示名三处一起改（`ctrl+y` → `yank`，`ctrl+shift+z` → `redo`）。
3. **项目 F 只改 `filterable()` 不够**：`open_session_picker` 构建 `PanelList` 时**没有**传
   `.filterable(...)`（模型面板传了）。两处都要改，否则面板依然不吃字符。
4. **项目 E 的 `CopyResult` 多带两个字段**：`total`（截断时要说明原文多长）与 `report`
   （拖选 → footer，`/copy` → 消息区；两种入口的观感不同）。另外 `take_clipboard()` 的返回值由 `String`
   改成 `ClipRequest`（`text` + `total` + `report`）—— 这是本轮唯一破坏内部签名的改动。
5. **项目 D 的成对性做成可注入的纯函数**：`run_synced(&mut W, sync, f)`（`Vec<u8>` 就能单测
   「闭包返回 `Err` 也写 end」），`Tui::draw` 只是把 `io::stdout()` 与画帧闭包拼进去。
6. **项目 0 的事件清单里补了 `vision_image_created`**：它此前也不在任何一张表里（`Class::Unknown`），
   方向 2 的断言一上来就会红。归因是对的：`vision_image` 角色的消息在历史与界面一律跳过。
7. **golden 只变了 1 行**（不是原估的「四帧都会变」）：`chat` 帧的工具结果行变成
   `⎿ 1..160 · ok · 18 字符 · 4.2s … (Ctrl+O 展开)`，其余三帧一字未动。
8. **`--tui-selftest` 脚本格式扩了**：`event.type` 新增 `tool_progress` / `retrying`，
   `tool_done` 支持可选 `ms`（不写就不显示耗时，与「引擎没给」同一口径）。
9. **仍未做**：顺序输出模式（`run/render.rs`）不消费 `retrying` / `tool_progress`（那条通道不能重画，
   要另设计「原地改一行」）；它没有分类表，所以也抓不到 —— 已知的第二缺口。
10. **仍未验**：全部真终端手验（本环境无交互终端）。只在 Windows 上用 `--ignored` 跑过
    `clipboard::native_copy_roundtrip`，证明 Win32 那段 API 序列是通的。
