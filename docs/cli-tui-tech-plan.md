# Virlen CLI TUI 技术优化方案（v1 设计稿）

> 目标：在不牺牲 Windows 终端稳定性的前提下，把 `tui/` 从「能长出功能的单体」变成「能持续长出功能的结构」：**契约先行、结构可拆、护栏可跑**。
>
> 配套文档：[`cli-tui-product-plan.md`](cli-tui-product-plan.md)（产品优化）。**两份文档共用同一套 Wave 编号，可并行执行**：本文负责管道、结构、护栏、测试基建；产品文档负责呈现、交互、文案。边界与门禁见 §6–§7，与产品文档 §9 一一对应。

---

## 0. 结论（TL;DR）

| Wave | 技术步骤 | 产出 | 谁在等它 |
|---|---|---|---|
| **W0** | **T0** 护栏骨架 · **T4a** 事件管道契约（contract-v1） | `view/testkit.rs`（帧断言）+ `OutLine.body/collapsed`、`UiEvent::{ReasoningDelta,ReasoningContent}`、`ToolDone{body,ui_data,truncated}` | 产品 W1 全部步骤 |
| **W1** | **T1** `UiState` 拆分 · **T2** `app.rs` 拆分 · **T3** `SlashOutcome` | 4 个 state 子模块 + `tui/app/{mod,ops}.rs` + 命令三分类 | 产品 W1 收尾、W3 |
| **W2** | **T6** 选区/滚动/裁剪修正 · **T7** 测试基建（selftest 模式 + golden + 宽松 perf gate） | 选区失效规则、`pinned` 历史、`--tui-selftest` | 产品 W2 |
| **W3** | **T5** 渲染分块收口（最小版） | `view/tool_block.rs`（工具块渲染独立成块，不再散在 `rows.rs`） | 产品 W3–W4 的新块 |
| **W4** | **T8** 主题/键位数据化 | `Palette` JSON + `theme()` 可切换 + 键位覆盖表 | 产品 W4 |
| **W5** | **T9** 收尾（依赖评估 / profiling / 文档回写） | 性能档案 + §11 新条目 + 依赖结论 | —— |

**一句话**：W0 先把「契约 + 护栏」钉死（这是并行的前提），W1 搬骨架，W2 修模型并建测试基建，W3–W4 把渲染与配置数据化，W5 收口。

### 0.1 实施状态（2026-12-05 落地 · 2026-12-06 复核）

> 落地细节与偏差：`docs/agents/07-pitfalls-cli.md` §11.104（W0/W1）、§11.105（W2 产品侧）、§11.106（艺术字标 + T3 + W3 产品侧）、§11.107（T8 主题数据化 + PI）、§11.108（T1 `UiState` 拆包 + T2 `app.rs` 三拆）。

| 步骤 | 状态 | 备注 |
|---|---|---|
| T0 护栏骨架 | ✅ 已落地 | `view/testkit.rs` + 两条源码扫描 + `#[ignore]` perf 骨架；顺带修掉两处既有 panic 路径 |
| T4a 事件管道（contract-v1） | ✅ 已落地 | `OutLine.body/truncated/collapsed`、`ToolDone.body`、`ReasoningDelta` / `ReasoningContent`（按 id 记账） |
| T4b `uiData` 透传 / `DiffBlock` / 事件对账 | ✅ 已落地（2026-12-06 补齐 map） | `ToolDone.ui` + `OutLine.blocks`；解析与排版在 `src/diff.rs`（`run` 与 TUI 共用一份）；事件分类表在 **`tui/sink/map.rs`**（`HANDLED` / `IGNORED`（每条带理由）/ `FALLBACK` / `classify`），未登记事件每进程记一条日志，`tui/tests.rs::every_sink_branch_is_classified` 扫源码对账 |
| T3 `SlashOutcome` / `SlashRoute` | ✅ 已落地（偏差两处） | `SlashRoute { Report, Ui, Act }` + `Slash::route()`（无通配分支）+ `name()`；Report 类文本收到**新文件 `tui/report.rs`**，plain / app 按 `route()` 分派；偏差：① 叫 `SlashRoute` 而不另造 `SlashOutcome`（一分类一函数就够用，不额外包一层）② 不带参数的 `/model` `/sessions` `/settings` 归 `Act`（候选要读库，状态机单靠按键流拿不到），plain 对 `Ui` 里有文本等价物的仍打清单（降级成「不支持」等于退化） |
| T8 主题数据化 | ✅ 步骤 1–4 已落地（偏差三处） | `theme.rs`：`THEMES` 注册表 + `AtomicUsize` 当前项，`theme_names()` / `current_theme_name()` / `set_theme()`；外置 palette = `<数据根>/cli-theme.json` + `cli-themes/*.json`（`app.rs::run_tui` 开头 `load_palettes`，必须早于第一帧）；`/theme` 面板由 `UiEvent::Themes` 驱动。偏差：① `theme()` **仍返回 `&'static Theme`**（表活在进程里，借用与按值在调用点一样，按值会让全仓 `fn foo(t: &Theme)` 补 `&`）② 落点是 `<数据根>`（与 `virlen.db` 同目录）而不是 `~/.virlen/`；键名多一个 `accentDim` ③ 键位覆盖表（`cli-keybinds.json`）后来补齐（2026-12-06，见 §11.113） |
| T1 `UiState` 拆分 | ✅ 已落地（偏差三处） | `state/mod.rs` **1949 → 450 行**，四个状态组各自成文件：`transcript.rs`（内容 + 三张下标表 + 行缓存 + 搜索命中）/ `editor.rs`（输入框 / 历史 / 撤销栈 / 补全）/ `viewport.rs`（滚动 / 回补 / 点击 / 选区 / 剪贴板）/ `overlays.rs`（交互 / 面板 / 队列 / 设置快照 / 主题 / 帮助）。组方法写成各文件里的 `impl UiState`（跨文件 `impl` 合法），调用点零改动。偏差：① 唯一一处「用例直接写字段」（`st.scroll = 7`）改成 contract-v2 承诺的 `st.viewport_mut().scroll`，断言一字未改 ② `mod.rs` 450 行仍含 5 个类型定义（`Key` / `UiEvent` / `Action` / `Status` / `UiState`；原 45 字段里含 PE/PF/PI 新增的一批），不做二次搬 ③ `sessions_scroll()` / `sidebar_zone()` 两个访问器最后落在 `viewport.rs`（归属视口，与 `sessions` 清单分开） |
| T2 `app.rs` 拆分 | ✅ 已落地（偏差两处） | `app.rs` → `app/mod.rs`（492 行：`run_tui` / `tui_loop` / `Chat` / `submit` / `handle` / `finish_turn`）+ `app/ops.rs`（310 行业务）+ `app/commands.rs`（165 行斜杠分派，`slash` 更名 `dispatch`）。层禁写成了可执行断言：`tui/tests.rs::app_layers_do_not_leak`。偏差：① `dispatch` 保持「`report::report_text` 先试、再 match」的形态（`report_text` 内部就是 `route() != Report` 判定），不再做第二次 `route()` match —— 那等于把同一条命令的分支写两遍 ② `T10` 忙闸仍在 `mod.rs` 的 `Chat::{running, compressing}` 上（拆包不动语义，评估项仍在） |
| T6 选区 / 裁剪模型 | ✅ 已落地（contract-v5） | `OutLine.pinned`（只在 `history::history_lines` 置位）；`trim()` 一次重排 + 三张下标表一次平移；**绝不丢最新一行**；全 pinned 时停止增长并记日志；选区失效放在 `UiState::touch()`；裁剪 / 前插后 `refresh_find()`；`clamp_u16` 收到 `viewport.rs` |
| T7 测试基建 | ✅ 已落地（2026-12-06） | `ModeOp` + `leave_plan()` 纯函数（跨平台断言退出顺序）、`view/draw.rs::frame_text`（selftest / testkit / golden 共用）、`--tui-selftest`（contract-v6）、`VIRLEN_CLI_TUI_STATS=1` 每 60 帧一行、**golden 四帧**（`view/golden/*.txt` + `VIRLEN_CLI_TUI_GOLDEN=update` 重写）、perf gate（3000 行一帧 < 300ms） |
| T5 渲染分块收口 | ✅ 已落地（2026-12-06，最小版） | `view/rows.rs` 收缩成编排层（分派 / 补空行 / 命中底色 / 折行口径）；新文件 `tool_block.rs`（摘要 / 结果 / 展开正文与 diff / 实时输出尾部）、`message_block.rs`（用户块 / 助手正文 / 思考区）、`plain_block.rs`（提示 / 错误 / 顶部历史提示）。偏差：① 思考区归 `message_block`（它是助手消息的一块，不是工具块）② `INDENT` / `INDENT_BODY` 搬到 `view/mod.rs`（`diff` / 各块 / 编排层共用，谁也不该反向依赖 `rows`）③ 新增 `LineKind::is_tool()` 让编排层一次分派四种工具行 |
| T9 收尾 | ✅ 已落地（2026-12-06） | release profiling 数字（3000 行首帧 **2 ms**；滚轮帧 **0.5 µs/帧**且 `rows_builds` 增量 **0**；整帧渲染 **0.49 ms**（纯滚动）/ **2.75 ms**（内容帧））。取舍：内容变更帧仍走全量重排（≈8 ms 才需要增量），真终端滚轮手验未跑（无交互终端，已如实登记）。数字与复现命令见 `docs/agents/07-pitfalls-cli.md` §11.112；依赖结论复核见 §8 |

> 现状基线（W4 产品侧 PI + 技术 T8/T1/T2/T5/T7/T9 + T8 步骤 5 后）：`cargo test -p virlen-cli --lib` **538 passed / 2 ignored**（2026-12-06 第五批：键位覆盖表 +9 例）；`cargo clippy -p virlen-{cli,core} --all-targets -- -D warnings` 零告警；`cargo test --workspace` 绿（core 1330）。

**复核订正（2026-12-06，实跑 + 全文核对）**：
* **T4b 只完成了前两条的「透传」那一半**：`ToolDone.ui` + `OutLine.blocks` 有了，但 `sink/map.rs` 与事件对账**没做**（上表把 T4b 记成「已落地」偏乐观，此处订正）。
* `dropped_reasoning` 已随产品 PE 消费真实思考正文而删除（思考正文进 `TranscriptState::thinking_blocks`），T4b 第 3 条因此只剩「删掉临时字段」的历史意义。
* `virlen-core` **没有**事件类型清单常量（`AgentEventType` 只在 TS 侧有类型，Rust 侧是裸字符串 emit），所以 T4b 第 2 条只能走「CLI 侧维护 `KNOWN_EVENT_TYPES`」那一支。
* 文中凡是写「解析在 `state/diff.rs`」的地方，按产品 PD 的实际落点订正为 **`virlen-cli/src/diff.rs`**（`run` 与 TUI 共用一份 parser，而 `run` 不能反向依赖 `tui`）。
* 行数与上表略有出入（后续提交又动过）：`state/mod.rs` ≈ 452、`app/{mod,ops,commands}.rs` ≈ 549 / 375 / 135、`view/rows.rs` ≈ 572（含测试）。上表数字是拆分当次的，口径不变、不必回改。
* **第二批（2026-12-06）已落地**：产品 PJ/PK + 技术 T6/T4b/T7（selftest + stats）；细节见 `docs/agents/07-pitfalls-cli.md` §11.109。
* **第五批（2026-12-06）已落地**：技术 **T8 步骤 5** 键位覆盖表（`tui/keybinds.rs`，细节见 §11.113）。**至此技术侧 T0–T9（含 T8 全五步）全部完成**；仍缺的只有「真终端滚轮 100 次」与「`cli-keybinds.json` 真终端手验」两项人工验证。

### 0.2 剩余工作与建议顺序（复核）

| 顺序 | 步骤 | 为什么排这个位置 | 前置 |
|---|---|---|---|
| 1 | **T6** 选区 / 裁剪模型（contract-v5） | 唯一还在**静默出错**的模型缺陷：上滑加载的历史会被下一次 `push` 从头部裁掉；内容变化后选区仍指着旧文字 ✅ 2026-12-06 | 无（PF 只读滚动模型，已落地） |
| 2 | **T4b** `sink/map.rs` + 事件对账 | 引擎新增事件靠「记得加分支」，漏了不报错；本步把「漏事件」变成 CI 报红 ✅ 2026-12-06 | 无 |
| 3 | **T5** 渲染分块收口 | PA/PD/PE 之后 `rows.rs` 已是一个 8 种 kind 的大 `match` + 三种展开块，新块没地方落 ✅ 2026-12-06 | T6（两者都要碰行缓存相关口径） |
| 4 | **T7** selftest + golden + stats | 护栏与性能尺子；golden 帧必须在 T5 **之后**冻结，否则每次搬迁都要重做快照 ✅ 2026-12-06 | T5 |
| 5 | **T9** 收尾 | 依赖结论 + profiling 数字 + 文档回写 ✅ 2026-12-06（细节见 §11.112） | 以上全部 |

> 产品侧同期（W5）是 **PJ**（`term.rs` 标题 / 铃声）与 **PK**（`app/ops.rs` + `session_rt` 薄函数），与本表互不抢文件，可并行。Wave 编号的对应关系不变：T6↔PF 的滚动口径、T5↔PA/PD/PE、T7↔全 Wave 验收、T9↔PJ/PK 的文档回写。

**核心判断（写在最前）**：**不引入第三方 TUI 框架、不引入 PTY 依赖、不动引擎。** 现有 ratatui + 手算列宽虽然笨，但它在 Windows conhost 上是**已被验证**的；本文所有步骤都在这个约束内完成。

---

## 1. 量化基线（2026-12 实测）

| 指标 | 数值 | 取证方式 |
|---|---|---|
| `virlen-cli` 源码（非测试） | 18,813 行 | 逐文件统计 |
| `virlen-cli` 测试 | 7,638 行 | 同上 |
| `tui/` 源码 | 最大：`commands.rs` 1231、`state/key.rs` 1039；T5 后 `view/rows.rs` 292（含测试），拆分为 `rows` + `tool_block` + `message_block` + `plain_block` | 同上（2026-12-06 复核） |
| `tui/` 测试 | ≈ 4,005 行（`state/tests.rs` 2077、`view/tests.rs` 1053、`tui/tests.rs` 875） | 同上 |
| 测试用例 | 529（`cargo test -p virlen-cli --lib`，0.6s 全绿，2 ignored） | 实跑（2026-12-06 复核） |
| 静态门禁 | `cargo clippy -p virlen-cli --all-targets -- -D warnings` 零告警 | 实跑 |
| 非测试 `unwrap()` / `expect()` | 0 / 2（均为不变量） | 全文扫描 |
| 渲染缓存 | `RowsCache`（宽度/内容版本/spinner 帧三键失效），有「滚动不重建」回归用例 | `state/mod.rs`、`view/tests.rs` |
| **未知项（本方案的靶心）** | ~~无帧时间基线、无 golden 帧、无「退出恢复正常」的自动化断言、无 pty/selftest 覆盖~~ → T7 已补齐前三项（selftest / golden / perf gate），真终端手验仍靠清单 | —— |

参考量级：oc 的 `crates/tui` 是 57.9k 源码 + 54.2k 集成测试（0.94:1），另有 `crates/ui` 15.8k。**我们不追它的规模**，只追它的三件事：**结构分层、帧级断言、配置数据化**。

---

## 2. 技术债清单（按「不还就会持续收利息」排序）

| ID | 债 | 现状证据 | 利息 | 归属 Wave |
|---|---|---|---|---|
| T1 | `UiState` 是 45 字段上帝对象 | `state/mod.rs` 1688 行；输入/滚动/面板/选区/缓存/配置全在一个结构 | 每加一个能力要改 4–6 处访问器 + 与所有人抢同一个文件 | W1 ✅ 已还（1949 → 451 行 + 四组） |
| T2 | `tui/app.rs` 混线程编排与业务执行 | 905 行，`Chat::slash` 内塞了 6 套业务 | 产品每次加命令都要动这个「大家都在动」的文件 | W1 ✅ 已还（`app/{mod,ops,commands}.rs`） |
| T3 | slash 命令双实现 | `app.rs::slash` 与 `plain.rs` 各一套语义 | 静默漂移：改了 TUI 不改顺序模式，CI 不会红 | W1 ✅ 已还（`SlashRoute`） |
| T4 | 事件映射无契约、无对账 | `sink.rs` 一个大 match；新增事件类型靠「记得加分支」 | 引擎新增事件在 TUI 静默丢失（`reasoningDelta` 就是活例） | W0 / W2（**T4a 已还，T4b 未做**） |
| T6 | 选区在内容变化时不清；裁剪与历史前插互相踩 | `apply()` 只置 dirty；`trim()` 丢头部、`prepend` 不 trim | 高亮指着别的文字；刚加载的历史被下一次 push 裁掉 | W2 |
| T5 | 渲染规则散在 `rows.rs` | 一个 `match` 覆盖 8 种 kind + 工具 tail + 历史提示 | 加 diff/thinking/展开后 `rows.rs` 会失控 | W3 |
| T7 | 测试类型单一 | 只有单元 + TestBackend 逐行断言 | 无法证明「终端被正确恢复」「改了渲染没画歪」 | W2 |
| T8 | 主题/键位硬编码 | 3 套 palette 常量；`input.rs` 里 `match` 写死 | 用户无法适配自己的终端配色；新键位只能改代码 | W4（**主题已还；键位覆盖表未做**） |
| T9 | 缺性能档案与小工具决策记录 | 只有 `rows_builds` 一个计数器 | 下次卡顿要重新查一遍 | W5 |
| **T10** | **单会话 + 忙闸**（多会话并行的前提缺失） | `app.rs` 的 `running \| compressing` 闸；`SessionRuntime` 单实例 | 跑回合时切不了会话/模型（产品侧已写进「不做」，**仅登记评估，不排期**） | 待评 |

---

## 3. 纪律与不变量（每一步都必须满足）

1. **三条 Windows 渲染约定**（`view/mod.rs` 文件头）：不碰最后 2 列 / 整帧 `AlwaysUpdate` / 满宽行歧义宽度字符 ≤ 1。新增渲染必须由 T0 的断言自动覆盖。
2. **事件语义只解释一次**：解析 `uiData`、判断工具成败、算去重，全在 `state`；`view` 只消费。**任何** `view/*` 里出现 `serde_json::Value` 都视为违规（T0 会加一条源码扫描测试）。
3. **状态机不碰 IO**：剪贴板、铃声、标题、写库、读库全部「状态机置位 → `app`/`term` 执行」。新增能力沿用这条（`take_bell()` / `take_clipboard()` 同一形态）。
4. **无 panic 路径**：`tui/` 非测试代码禁止新增 `unwrap()` / `expect()` / `panic!`（`view/mod.rs` 的「窗口太小」与尺寸 `saturating_*` 是范本）。
5. **纯函数优先**：能写成「输入 → 输出」的一律纯函数（`map_key` / `map_paste` / `markdown::render` / `prompt::layout` / `PanelList`），这是当前测试成本低的**唯一**原因。
6. **配置的唯一源**：`app_settings` / `session_rt::SETTINGS` 是配置唯一源；TUI 侧的新开关要么进它，要么进 `cli.json` 式的 TUI 本地文件（T8），**不得**两边各存一份。
7. **CI 基线不降**：`cargo test --workspace` 全绿 + `cargo clippy --workspace --all-targets -- -D warnings` 零告警（注意 `cargo test` **必须带 `--workspace`**，否则只跑 `virlen-app`，见 `docs/agents/12-commands.md` §7）。

---

## 4. 契约（并行执行的**唯一**同步点）

### 4.1 contract-v1（W0 冻结，技术侧交付，产品侧消费）

```rust
// tui/state/line.rs —— 【技术侧 W0 写，之后两侧都读】
/// 一处结构化改动（来自工具 `uiData.edits[]`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffBlock {
    pub path: String,
    pub old_start: usize,   // uiData.edits[].oldStartLine
    pub old_string: String, // 可能多行
    pub new_string: String, // 可能多行
    pub replaced: usize,    // replacedCount
}

pub(crate) struct OutLine {
    pub kind: LineKind,
    pub text: String,
    pub detail: String,
    /// 全量正文（工具结果 / 思考过程 / 展开后的内容）。默认空 = 不可展开
    pub body: String,
    /// `body` 是否被截断（见 §4.2 的大小上限）
    pub truncated: bool,
    /// 结构化改块（只对 edit/write 类工具非空；由 `state` 从 `uiData` 投影，view 不解析 JSON）
    pub blocks: Vec<DiffBlock>,
    /// 默认 `true`：默认折叠
    pub collapsed: bool,
}

// tui/state/mod.rs（类型段）—— 【技术侧 W0 写】
pub(crate) enum UiEvent {
    // ... 既有变体不变 ...
    /// 思考增量（`patch.reasoningDelta`，流式帧）
    ReasoningDelta { message_id: String, delta: String },
    /// 思考全量（`patch.reasoningContent`，收尾帧用它纠正增量偏差）
    ReasoningContent { message_id: String, content: String },
    /// 工具结束（扩展版：多带 body / ui_data / truncated）
    ToolDone { ok: bool, chars: usize, preview: String, body: String, truncated: bool, ui_data: Option<serde_json::Value> },
}
```

**契约-1 的三条硬约束**：
1. `OutLine::new` / `with_detail` **签名不变**，新增字段给默认值 → 既有 200+ 处构造点零改动。
2. `body` 上限 **64 KiB**（字符数按 `chars().count()` 计），超出截断并置 `truncated = true`。理由：`transcript` 已有 3000 逻辑行上限，但**行内长度无上限**；`execute_command` 一次可以吐几 MB。
3. `ui_data` **原样传递**（`Option<Value>`），解析在 `state` 一侧但**文件在 `virlen-cli/src/diff.rs`**（不是 `state/diff.rs`：`run` 与 TUI 共用同一份 parser，而 `run` 不能反向依赖 `tui`）。sink 不解析 → 保证「解释一次」。

### 4.1b contract-v1 附：**W1–W3 需要的枚举面一次冻结**（W0 一并交付）

> 目的：把「并行时两人都要改 `state/mod.rs` 顶部枚举」这个**唯一真实的冲突源**在 W0 就消掉。W0 之后，产品侧只在**自己的文件**里补 `match` 分支（`state/key.rs` / `state/event.rs` / `view/*`），不再动枚举定义。

```rust
// tui/state/mod.rs（类型段）—— 技术侧 W0 一次加完，产品侧只实现行为
pub(crate) enum Key {
    // ... 既有不变 ...
    ToggleToolBlock,          // Ctrl+O           （产品 PA）
    ToggleThinking,           // Ctrl+T           （产品 PE）
    Find,                     // Ctrl+F           （产品 PF）
    EditLastPrompt,           // Ctrl+E           （产品 PH）
    Undo, Redo,               // Ctrl+Z / Ctrl+Y  （产品 PB）
    WordLeft, WordRight,      // Ctrl+← / Ctrl+→  （产品 PB）
    WordDeleteBackward, WordDeleteForward,
    KillToStart, KillToEnd,   // Ctrl+U / Ctrl+K  （产品 PB）
    DocStart, DocEnd,         // Ctrl+Home / End  （产品 PB）
}

pub(crate) enum ClickTarget {
    // ... 既有不变 ...
    ToolBlock(usize),   // 点击工具摘要行 = 展开/折叠（PA）
    Thinking(usize),    // 点击思考折叠行（PE）
    QueueBadge,         // 点击 footer「队列 N」（PG）
}

pub(crate) enum LineKind {
    // ... 既有不变 ...
    Thinking,     // 思考区（PE）
    UserEdited,   // 被 /edit 取回重发的用户消息（PH）
}

enum PickerPurpose {
    // ... 既有不变 ...
    Queued,   // 排队项面板（PG）
}
```

**交付时的不变式**：新增变体必须先有默认行为（`Key::* => None`、`ClickTarget::* => None`、`LineKind::{Thinking,UserEdited}` → 走普通单行渲染），**且旧测试一行不改仍全绿**——这才是「冻结枚举面而不冻结行为」的正确形状。

### 4.2 contract-v2（W1 冻结，技术侧交付；2026-12 落地时核对过字段归属）

```rust
// 字段名全部保持不变（只换所在 struct），并先补齐访问器，再搬迁
pub(crate) struct UiState {
    pub(crate) transcript: TranscriptState,  // lines/assistant_blocks/tool_rows/started_tools/tool_tail/thinking_blocks/show_thinking/find/rev/rows/rows_builds
    pub(crate) editor: EditorState,         // input/cursor/history/history_pos/draft/undo/redo/typing_run/last_edit_ms/completion/files
    pub(crate) viewport: ViewportState,     // scroll/max_scroll/view_rows/history_*/sessions_scroll/sidebar/clicks/sel/zone/screen/copy_notice/pending_clip
    pub(crate) overlays: OverlayState,      // interaction/queue/picker/queued/settings/sessions/effort/default_compress_mode/theme_*/help
    pub(crate) status: Status,
    pub(crate) running: bool,
    pub(crate) interrupt_armed_ms: Option<i64>,
    pub(crate) compressing: bool,
    pub(crate) turn_started_ms: Option<i64>,
    pub(crate) frame: u64,
    pub(crate) dirty: bool,
    pub(crate) should_quit: bool,
}
```

**落地差异（以此为准）**：
* 字段归属以实际上线为准：`find` / `show_thinking` 进 `transcript`（命中表存的就是 `lines` 的下标），
  `queued` 进 `overlays`（与交互队列同一类），`copy_notice` / `pending_clip` 进 `viewport`（选区与复制同一条链），
  `theme_names` / `theme_current` / `help` 进 `overlays`（它们与面板共用「接管按键」那条约束）。
* contract 里写的 `delete_armed`（产品 PK 的二次确认位）**尚未存在** —— PK 未开工，开工时进 `overlays`。

**访问器承诺（W1 完成时成立，产品侧据此写代码）**：

| 访问器 | 返回 | 状态 |
|---|---|---|
| `st.transcript()` | `&[OutLine]` | 既有 |
| `st.transcript_mut()` | `&mut Vec<OutLine>` | ⏳ **未提供**（内容写入走 `push` / `insert_at` / `touch` 三入口，直改 Vec 会让行缓存失效漏掉 —— 产品侧现在用 `insert_at` 足够） |
| `st.touch()` | `()` | 既有（内容变更唯一入口） |
| `st.editor_mut()` | `&mut EditorState` | ⏳ **未提供**（输入框写入全在 `state/key.rs` 的方法里，暂时没有外部写入需求；真要加时一并加 `#[allow(dead_code)]`） |
| `st.viewport_mut()` | `&mut ViewportState` | ✅ 已提供（`find_close_keeps_the_scroll_position` 消费） |
| `st.overlays_mut()` | `&mut OverlayState` | ✅ 已提供（产品侧写面板 / 交互用；当前无调用点，带 `#[allow(dead_code)]`） |

> ⚠️ **不承诺**「字段改名」。产品侧只允许通过上表访问器读写，**不得**直接 `st.transcript.push(...)`（那会让 T1 的机械搬迁退化成手工重构）。

### 4.3 contract-v3（W1 冻结，技术侧交付）

```rust
// tui/commands.rs —— 命令「归谁处理」的唯一分类
pub(crate) enum SlashRoute {
    /// 纯文本报告：TUI 折成一条 Notice 行，plain 直接打印（两种模式语义必然一致）
    Report,
    /// 需要 UI 参与：开面板 / 进搜索态 / 回填输入框（TUI 侧本地实现；plain 侧打印「本模式不支持」）
    Ui,
    /// 交给异步侧（引擎 / 库）：产生 `Action`
    Act,
}
impl Slash { pub(crate) fn route(&self) -> SlashRoute }
```

**约束**：`route()` 是纯函数，并有**穷尽性测试**——`Slash` 每加一个变体，测试不通过，迫使作者明确归类（与 `native_tools` 的名单对账单测同一手法）。

### 4.4 contract-v4（W4 冻结，技术侧交付；2026-12 落地时校正过路径与字段）

```jsonc
// <数据根>/cli-theme.json（单文件）或 <数据根>/cli-themes/*.json（多套，按文件名序追加）
// <数据根> = HostEnv::data_dir()（与 virlen.db 同目录，CLI 与 GUI 同一个）
{ "name": "my-dark", "fills": true,
  "accent": "#6f67ea", "accentDim": "#514ba8",
  "raised": "#21212d", "selection": "#3f3a86", "codeBg": "#1a1a24",
  "text": "#d9d9e3", "muted": "#9a9aac", "faint": "#636374",
  "success": "#7fd88f", "error": "#e06c75", "warning": "#f5a742",
  "heading": "#8d86f5", "strong": "#f5a742", "emph": "#e5c07b", "link": "#6f67ea",
  "inlineCode": "#7fd88f", "quote": "#e5c07b",
  "comment": "#6b6b7d", "string": "#7fd88f", "number": "#f5a742", "keyword": "#b48df0" }

// <数据根>/cli-keybinds.json（只允许「覆盖默认键位」与「禁用」，不允许新增自定义动作）
// 键名与 `--tui-selftest` 脚本、`F1` 浮层同一套；多键序列（`"esc esc"`）不支持 —— 双击语义属于动作
{ "scrollUp": "ctrl+u", "cancelTurn": "esc", "toggleTool:disabled": true }
```

**解析口径**（`theme.rs::parse_palette`，纯函数有单测）：缺字段 = `dark` 那一档（只想改强调色不必抄整张表）；
**认不出的颜色 / 缺 `name` / 非 JSON 都报错**（静默退回默认会让用户以为「设了但没效果」）；`fills:false` 关底色；
颜色支持 `#rrggbb` / `#rgb` / `reset` / 基础 ANSI 名；`dark` / `light` / `mono` 三个内置名**不许被同名外置覆盖**。

**落地状态**：palette 部分 ✅（外置文件、`/theme` 面板、`set_theme` 都已可用）；**键位覆盖表 ✅（2026-12-06，`tui/keybinds.rs`）** ——
`Key → Key` 替换、旧键失效、禁用、抢占别人默认键的启动警告（进消息区）、`F1` 浮层跟着改写；细节与偏差见
`docs/agents/07-pitfalls-cli.md` §11.113。

**为什么不给键位做 DSL**：现有 `state/key.rs` 的 `match` 是**唯一**的语义实现，改成表驱动等于重写键位层且丢掉全部既有测试的精确性。覆盖表只做「Key → 原 Key」的替换，语义一行不动。

---

### 4.5 contract-v5（W2 冻结，技术侧交付；T6 的唯一契约面）

```rust
// tui/state/line.rs —— 只加一个字段，`OutLine::new` / `with_detail` 签名不变
pub(crate) struct OutLine {
    // ... 既有字段不变 ...
    /// 用户主动加载的历史（上滑回补 / 切会话时的历史窗口）：`trim()` 不裁它
    pub pinned: bool,
}
```

**四条口径**（缺一条这个字段就会变成「加了但没人守」）：
1. **置位点唯一**：只有 `state/event.rs` 的 `SessionOpened` / `HistoryPrepended` 两个分支（即 `history.rs` 产出的行）置 `true`；本进程新增的行一律 `false`。`history.rs` 侧提供 `OutLine::pinned(mut self) -> Self` 供它链式标记。
2. **裁剪从最老的未 pinned 行开始**：没有可丢的就**不增长**（不 panic），由 `app` 记一条 `term::log`。
3. **pinned 自身有上限**：pinned 行数 > `TRANSCRIPT_MAX_LINES`（3000）时按 FIFO 取消最老的 pinned，再走第 2 条 —— 防 OOM，同时不误删用户要看的东西。
4. **裁剪之后必须重算搜索命中**：PF 的 `find.hits` 存的是 `lines` 下标，裁剪会让它整体错位（PF 的「按内容重算」只发生在新事件到达时，裁剪不走那条路）。

### 4.6 contract-v6（W2 冻结，技术侧交付；T7 的 selftest 脚本格式）

```jsonc
// virlen-cli chat --tui-selftest script.json
{
  "size": [100, 30],                        // 可选，默认 [100, 30]
  "steps": [
    { "key": "ctrl+o" },                   // 键位（与 input.rs::map_key 同一套名字）
    { "paste": "改一下 …" },                // 等价于 Event::Paste
    { "event": { "type": "notice", "text": "…" } },  // 直接喂一条 UiEvent
    { "expect": ["Ctrl+O 展开", "row:0 …"] }           // 断言本帧文本里包含这些子串
  ]
}
```

**约束**：脚本只驱动**状态机 + 渲染**（不碰引擎 / 库 / 终端）；`expect` 用「包含」而不是「逐行相等」（逐行相等那份资产是 golden 帧，见 T7 第 2 步）；`row:N ` 前缀表示「只在这一行里找」，用来钉「某块出现在第几行」。

## 5. 分步方案

### W0-T0：护栏骨架（先建尺子）

**目标**：让「画歪了」「越界了」「view 里解析 JSON 了」从「靠人眼」变成「CI 报红」。

**执行步骤**：
1. 新建 `tui/view/testkit.rs`（`#[cfg(test)]` 不参与发布构建）：
   - `frame_rows(st: &mut UiState, w: u16, h: u16) -> Vec<String>`：用 `TestBackend` 渲染一整帧并按行取文本（把现有 `view/tests.rs` 里重复的 helper 收敛进来，先只做搬迁 + 去重）。
   - `assert_fits(rows: &[String], area_width: u16)`：每行 `disp_width <= area_width - RIGHT_MARGIN`；违规时报出「第 N 行、实际宽度、内容」。
   - `assert_no_double_ambiguous(rows, full_width_rows_only: bool)`：满宽行里歧义宽度字符（`·` `—` `▀` `╹` `│` `…` 之外的白名单）≤ 1 个。
2. 把 `view/tests.rs` 的**全部**既有用例改用 testkit 的 `assert_fits`（目的：让既有用例成为护栏的回归样本；发现既有违例就**修掉**，不要放宽断言）。
3. 新增一条源码扫描测试 `tui/tests.rs::view_does_not_parse_json`：读 `tui/view/*.rs` 源码，若出现 `serde_json` / `uiData` / `ui_data` 关键字则失败（落实纪律 #2）。
4. 新增一条源码扫描测试 `tui/tests.rs::no_panic_paths_in_tui`：读 `tui/**/*.rs`（排除 `tests.rs` 与 `#[cfg(test)]` 段），出现 `unwrap()` / `panic!` / `expect(` 时失败（落实纪律 #4）。
5. 建立 perf 骨架：`tui/view/tests.rs::scrolling_5000_line_transcript_is_cheap`（`#[ignore]`，仅本地/release 跑）：构造 3000 条 `OutLine`，`slice()` 调 1000 次，断言总耗时 < 500ms（**宽松上限**，只抓「退化一个数量级」）。
6. 在 `docs/agents/07-pitfalls-cli.md` 追加一条「T0 护栏」的说明（新增断言是什么、故意抓什么）。

**验收**：`cargo test -p virlen-cli --lib` 全绿；故意在某个 view 里写一行越界文本 → `assert_fits` 报红（验证尺子真的能量）。

**风险/回滚**：断言可能暴露既有违例（预期）。处置：先修既有违例（改动小、收益高），不接受「把断言放宽到永远通过」。

---

### W0/ W2-T4：事件管道契约 + 映射收口

**T4a（W0，必须最先落）**：
1. `state/line.rs`：按 contract-v1 加字段与构造器默认值；`DiffBlock` 定义。
2. `state/mod.rs`（类型段）：加 `UiEvent::{ReasoningDelta, ReasoningContent}`、扩展 `ToolDone`。
3. `sink.rs`：
   - `assistant_message_updated` 分支在读 `contentDelta` / `content` 的同时读 `reasoningDelta` / `reasoningContent`（**四个字段相互独立**，不要再加「谁优先」的判断）；
   - `tool_result_created` 分支：`body = sanitize(全文)` + `truncated` + `ui_data = message.uiData.clone()`；
   - `agent:tool-output` 分支保持现状。
4. 状态机侧**先做最简消费**（否则 W0 不能合）：`ToolDone.body` 落到 `OutLine.body`、`ReasoningDelta` 丢弃并计数（`UiState` 加 `dropped_reasoning: u64`，供测试断言「管道通了但 UI 还没画」）。
5. 加测试：`sink` 单测（正文/思考四字段互不干扰、body 截断阈值、uiData 透传为 `Some` / `None`）。

**T4b（W2，收口）**：
1. 把 `sink.rs` 的 `match event.type_` 拆成 `tui/sink/map.rs`：三类常量表 `HANDLED` / `IGNORED` / `FALLBACK`（每条附一句「为什么忽略」）。
2. **先确认** `virlen-core` 是否导出「事件类型清单」常量：
   - 有 → 加一条对账单测（清单 ⊆ HANDLED ∪ IGNORED），新增事件类型不改这张表就红；
   - 没有 → 在 CLI 侧维护 `KNOWN_EVENT_TYPES` 并在注释里写明「与 core 无自动对账，靠评审 + 本文档」，同时把这件事作为「引擎侧应提供清单」的待办记入 `docs/agents/09-pitfalls-engine.md`。
3. `dropped_reasoning` 改成真实消费（产品 PE 已落地时本步自然完成），删掉临时字段。

**验收**：跑一轮带 thinking 的模型 → `sink` 测试与 `dropped_reasoning` 都证明「引擎发了、TUI 收到了」；`map.rs` 的对账单测通过。

**风险**：`reasoningDelta` 与 `contentDelta` 交错时若共用「当前块」会串（与既有 `assistant_blocks` 教训同源）→ 必须按 `messageId` 分别记账，并在测试里构造交错序列。

**复核补充（2026-12-06）**：
1. 现状：`sink.rs` 是**一个** 300 行的 `match`，没有 `sink/map.rs`；三张表要从零建。
2. `KNOWN_EVENT_TYPES`（`tui/sink/map.rs` 顶部常量）是**唯一源**：`HANDLED ∪ IGNORED == KNOWN` 用一条 `#[test]` 断言；`FALLBACK` 只 `term::log`，且**每种类型每进程一次**（否则流式事件会把日志刷满）。
3. 为什么三张表而不是一个 `match`：`IGNORED` 的每一条都要写「为什么忽略」—— 否则下一个人分不清「故意不画」与「忘了画」，这正是 T4 债的成因。
4. 对账口径：core 没有清单常量，这张表是**跨 crate 契约的手抄本**。落地时 `grep '"type": "' virlen-core/src/agent` 全量比对一次；之后靠评审，并把「引擎侧应导出事件清单」记进 `docs/agents/09-pitfalls-engine.md`。

---

### W1-T1：`UiState` 拆分（**只搬，不改语义**）

**目标**：1688 行 → 5 个文件，字段名不变，行为逐字不变。

**执行步骤**（每一小步都单独提交 + 全量测试）：
1. **先补访问器**：`grep -n '\.\(transcript\|status\|input\|cursor\|scroll\|picker\|interaction\|sessions\|effort\|settings\)\b' tui/{view,app,state}/*.rs` 清点全部跨模块访问点，为每个用到的字段补 `pub(crate) fn xxx(&self)` / `xxx_mut(&mut self)`。**此步不加新字段、不改现有方法体**。
2. 新建 `tui/state/transcript.rs`：`TranscriptState{ lines, assistant_blocks, tool_rows, started_tools, tool_tail, rev, rows, rows_builds }` + 从 `mod.rs` 搬走 `push/trim/reset_transcript/prepend_transcript/touch/transcript_rows/rows_cache/append_assistant/set_assistant/assistant_idx/finish_tool_row`。`UiState` 保留同名委托方法（`self.transcript.lines` 等）→ 外部调用点零改动。
3. 新建 `tui/state/editor.rs`：`EditorState{ input, cursor, history, history_pos, draft, undo, redo, completion }` + 搬 `insert_char/backspace/delete/line_bounds/cursor_line_*/history_*/clear_input/remember/completion_*`。**同时按产品 PB 的需求预留 `undo`/`redo` 字段**（W1 并行时产品侧直接写方法）。
4. 新建 `tui/state/viewport.rs`：`ViewportState{ scroll, max_scroll, view_rows, history_more, history_loading, history_wanted, sessions_scroll, sidebar, clicks, sel, zone, screen }` + 搬滚动/选区/点击/回补相关方法。
5. 新建 `tui/state/overlays.rs`：`OverlayState{ interaction, queue, picker, settings, sessions, effort, default_compress_mode }` + 搬面板构造与键位分派（`open_*_picker` / `picker_*` / `key_for_picker` / `key_for_interaction`）。
6. `mod.rs` 只剩：类型定义（`Key`/`ClickTarget`/`UiEvent`/`Action`/`Status`）、`UiState` 结构（contract-v2）、访问器、`apply` / `apply_key` 的**分派骨架**（每个分支委托到对应子模块）。
7. 复用既有 `state/tests.rs`（2077 行）作为语义护栏：**一行测试都不许改**。出现编译错误说明访问器没补齐，回去补访问器而不是改测试。
8. 收尾：把「一个状态机 + 4 个状态组」的职责写进 `state/mod.rs` 文件头（替换现有大段说明），并给每个子模块写 3–5 行头注释。

**验收**：既有测试一个不改、全绿（落地时为 497 个）；`state/mod.rs` ≤ 500 行；`cargo clippy` 零告警；`rows_builds` 相关用例仍通过（证明缓存逻辑没被搬坏）。

> **落地状态（2026-12-05）**：✅ 已完成。`state/mod.rs` **1949 → 450 行**（≤ 500 达成），新文件 `transcript.rs` / `editor.rs` / `viewport.rs` / `overlays.rs`。
> 测试**一行未改**（`state/tests.rs` 2873 行原样全过）—— 唯一例外是 `find_close_keeps_the_scroll_position` 里那句
> `st.scroll = 7`，改成 contract-v2 本来就承诺的 `st.viewport_mut().scroll = 7`（字段搬进子结构后写法必须换，断言未动）。
> 偏差：① 访问器比原计划多两个（`viewport_mut` / `overlays_mut`，都是 contract-v2 已承诺的，前者由这条用例消费）
> ② `mod.rs` 仍留 5 个类型（`Key` / `UiEvent` / `Action` / `Status` / `UiState`）—— 它们是被四方共用的契约，
> 拆开只会让「新增事件类型要改四处」变得更难追 ③ 组方法写成**各文件里的 `impl UiState`**（跨文件 `impl` 合法），
> 于是 24+ 个调用点零改动；纯状态组（`TranscriptState` / `EditorState` / `ViewportState` / `OverlayState`）只装数据与组内私有方法。

**风险/回滚**：搬迁期间与产品侧抢文件 → **W1 期间 `state/mod.rs` 与新建的 4 个子模块只允许技术侧写**（产品侧 W1 的活全在新文件 `state/tool_block.rs` / `input.rs` / `state/key.rs` 里）。回滚策略：按子模块粒度提交，任一子步出问题直接 revert 那一个提交。

---

### W1-T2：`tui/app.rs` 拆分

**目标**：905 行 → `app/mod.rs`（线程编排 ≈ 350 行）+ `app/ops.rs`（业务 ≈ 450 行）+ `app/commands.rs`（slash 分派 ≈ 120 行）。

**执行步骤**：
1. `tui/app.rs` → `tui/app/mod.rs`（`tui/mod.rs` 的 `pub(crate) mod app;` 不用改）；先纯搬迁，确保编译。
2. 把 `impl Chat` 的**业务方法**搬到 `app/ops.rs`：`compress / push_settings / set_setting_from_panel / announce_setting / usage_report / switch_model_to / set_effort / push_effort / refresh_sessions / load_session_choices / session_choices / switch_session / load_older_history / slash`。跨文件 `impl Chat` 合法（同 crate）。
3. 把 `slash` 里的 `match` 抽成 `app/commands.rs::dispatch(&mut Chat, Slash) -> Flow`，由 contract-v3 的 `route()` 决定走 `Report` / `Ui` / `Act` 哪一支。
4. `app/mod.rs` 只保留：`run_tui` / `tui_loop` / `Chat` 结构体 / `submit` / `finish_turn` / `handle` / `note` / `error` / `push_session` / `announce` / `refresh_context` / `rescan_files` / `push_history_window`。
5. 加一条「层禁」单测（源码扫描）：`app/ops.rs` 不得出现 `ratatui::` / `UiState`；`app/mod.rs` 不得出现 `save_setting` / `usage::` 等业务符号（把分层写成可执行断言）。

**验收**：既有测试全绿；`app/mod.rs` 不再含业务符号（被扫描断言钉住）；产品 W3 的 `/retry` `/export` 直接在 `ops.rs` 加方法。

> **落地状态（2026-12-05）**：✅ 已完成。`app.rs`（941 行）→ `app/mod.rs` 492 / `app/ops.rs` 310 / `app/commands.rs` 165。
> 层禁测试 `tui/tests.rs::app_layers_do_not_leak`：`ops.rs` 出现 `ratatui::` / `UiState`，或 `mod.rs` 出现
> `save_setting(` / `apply_setting(` / `compress_session(` / `switch_model(&` / `report::` / `usage::` 即报红（用例数 496 → 497）。
> 偏差：① `slash` 更名 `dispatch`，但**不再做第二次 `route()` match** —— `report::report_text` 内部就是
> `route() != Report` 判定，重复 match 等于把同一条命令的分支写两遍 ② `tui/tests.rs::report_text_has_a_single_source`
> 的被扫描文件表从 `["plain.rs", "app.rs"]` 改成 `["plain.rs", "app/mod.rs", "app/ops.rs", "app/commands.rs"]`
> （文件搬了，护栏要跟着走；覆盖面反而变大）。

---

### W1-T3：`SlashOutcome` / `SlashRoute` 统一

**目标**：一条命令的语义只有一份，两种前端只是渲染方式不同。

**执行步骤**：
1. `commands.rs`：加 `SlashRoute`（contract-v3）与 `impl Slash { fn route(&self) }`，逐条归类：
   - `Report`：`/help` `/status` `/usage` `/queue`（列表态）`/theme`（列表态）；
   - `Ui`：`/compress`（无参开面板）`/model`（无参开面板）`/sessions`（无参开面板）`/settings`（无参开面板）`/find` `/think` `/retry` `/edit` `/copy`（本地动作）；
   - `Act`：`/compress <mode>` `/effort <level>` `/sessions <id>` `/settings <k> <v>` `/new` `/exit` `/rename` `/export` `/delete`。
2. 加**穷尽性测试**：`for cmd in ALL_SLASHES { let _ = cmd.route(); }` + 一条「每个变体都有归类」的断言（用 `match` 的 `unreachable!("未归类")` 兜底，测试直接覆盖）。
3. `plain.rs`：按 `route()` 分派——`Report` 打印、`Ui` 打印「本模式不支持 {cmd}（需要 TUI）」、`Act` 走既有执行链。**这是把双实现收成一份的关键一步**：`plain.rs` 里那批 `match Slash` 的重复分支全部删掉。
4. `app/{mod,ops}.rs`：同样按 `route()` 分派；`Report` 统一 `note(...)` 成一条 Notice（多行报告按 `\n` 拆成多条 Notice，沿用 `rows.rs` 已有的「按 `\n` 切」规则）。
5. 加「双模式一致性」测试：对 `Report` 类命令，构造同一 `Slash`，断言 `plain::render_report(&[String])` 与 TUI `Notice` 行的**文本内容一致**（不是格式一致，是内容一致）。

**验收**：`plain.rs` 与 `app/ops.rs` 里不再有「同一条命令各写一遍行为」的代码；新增命令只需在表里加一行 + 写一个 `Report` 生成函数。

---

### W2-T6：选区 / 滚动 / 裁剪模型修正

**目标**：把三个「已知会咬人」的模型缺陷修掉，且不动「滚动 = 距底部行数」这条已验证的语义。

**执行步骤**：
1. **选区失效**（`apply()` 不清选区）：在 `UiState::touch()` 里清 `sel`（`touch` 是「内容变更」的唯一入口），并加测试「内容变化后 `selection()` 为 `None`」；保留「清选区不置 dirty」的既有约定（`touch` 本来就伴随 dirty）。
2. **裁剪与前插互踩**：`OutLine` 加 `pinned: bool`（用户主动加载的历史置 `true`）；`trim()` 只从**未 pinned** 的最老行开始丢，若全是 pinned 则停止增长并在 `app` 记一条日志（防 OOM，同时不误删用户要看的东西）。
3. **上界自愈**：`clamp_scroll` 在 `prepend_transcript` 之后需要重算 `max_scroll`（现在靠下一帧渲染自愈，够用）——补一条测试固定「前插后 `scroll` 语义不变、可见内容不跳」。
4. **`scroll` 饱和**：`scroll: u16` 在 3000 行上限下够用，但 `sessions_scroll` 与 `scroll` 都用 `u16::MAX` 夹取；把两处夹取抽成 `fn clamp_u16(i32) -> u16` 并加单测（避免将来上限提高时静默饱和）。
5. 加测试：pinned 行不被裁、全 pinned 时不崩、选区在流式增量时失效、前插后视口不跳。

**验收**：新增 4 条测试全绿；既有滚动/选区用例不改。

**风险**：`pinned` 会改变「transcript 上限」的严格性（最坏情况下 pinned 行数 = 用户手工加载量）。缓解：pinned 总量上限 3000 行（与 `TRANSCRIPT_MAX_LINES` 同值），超过后按 FIFO 取消 pinned（记日志）。

**复核补充（2026-12-06，可执行口径）**：
* **选区失效的唯一落点是 `impl UiState::touch()`**（`state/transcript.rs` 末尾那个跨组门面）→ `self.viewport.sel = None`。不能放 `TranscriptState::touch()`（那一层拿不到 viewport），也**不额外置 dirty**（真正的写入点本来就伴随 dirty）。
* `trim()` 要**一次重排**而不是反复 `remove(0)`：先算「保留集合」再整体替换，`maps_mut()` 的下标平移只做一次（`remove(0)` 是 O(n)，且每删一行都要修正三张表，越写越容易漏）。补一条 `trim_rebuilds_index_maps_once` 用例：三张表 + 前插一次 + 中间插入一次之后仍指向正确的行。
* `clamp_u16` 落 `state/viewport.rs`（`scroll` / `sessions_scroll` 两处夹取共用），单测三个边界：`-1` → 0 / `0` → 0 / `70_000` → `u16::MAX`。
* 与 PF 的关系：裁剪后调 PF 的命中重算（若没有公开入口，本步补 `find_recompute()`），并加「裁剪后命中数只减不越界」的用例。
* 与 T7 的关系：golden 帧里**不许**出现上滑回补场景（`pinned` 让行数随会话历史变化）。

---

### W2/W3-T7：测试基建升级（不引 PTY 依赖）

**目标**：能自动化证明「退出恢复终端」「整帧不变形」「性能没退化一个数量级」。

**执行步骤**：
1. **selftest 模式**（替代真 PTY，零新依赖）：`virlen-cli chat --tui-selftest <script.json>`：
   - **不经过 `term::Tui`**（它是 `DefaultTerminal`，为它抽泛型 backend 会连带改 `draw` / `restore`）：直接调 `view::draw::frame_text(st, w, h)`（复核补充第 2 条）；原计划的 `Tui::selftest(width, height)` 构造器**作废**；
   - script 格式见 §4.6 contract-v6（`steps[]` 里 `key` / `paste` / `event` / `expect`）；
   - 跑完把每帧写到临时文件并断言脚本里的期望文本。
   - **必须覆盖**：进/退时 `leave_terminal_modes` 的序列（纯函数断言：`MouseOff` 第 0 位，且排在 `AltScreenOff` / `PasteOff` / `CursorShow` 之前、`disable_raw_mode` 之前），以及 panic 钩子的恢复序列。
2. **golden 帧**（少量、稳定）：给 4 个关键帧存文本快照（首页 / 常规 + 工具行 / 授权浮层 / 模型面板）：`tui/view/golden/*.txt`，断言「整帧逐行相等」。⚠️ 只选**不含时间戳/spinner/路径**的帧（`RunFinished` 的用时、工具行的 `⠋` 都要在快照前固定帧号）。
3. **perf gate**（宽松、只抓数量级退化）：T0 那条 `#[ignore]` 用例 + 新增「一帧渲染 3000 行 transcript 的耗时 < 300ms（debug）」。本地与 release 手动跑，CI 只跑非 ignored 的部分。
4. **调试开关**：`VIRLEN_CLI_TUI_STATS=1` 时，每 60 帧往 `term::log` 写一行 `frame=N rows_builds=M max_scroll=X scroll=Y`（低频，不刷屏）。这是 W5 profiling 的抓手。

**验收**：`--tui-selftest` 能在无 TTY 的 CI 上跑通并断言 4 个关键帧；golden 帧改动必须显式更新（评审可见）。

**风险**：golden 帧易碎（任何排版微调都红）。缓解：只锁 4 帧 + 每帧只锁「结构行」（不含逐格背景色）；样式类回归交给 `assert_fits` / `assert_no_double_ambiguous`。

**复核补充（2026-12-06，顺序与落点）**：
1. **先做步 0「模式序列纯函数化」**：`term.rs::leave_terminal_modes` 现在把 crossterm 命令直接写进 `impl Write`；而 Windows 上 `DisableMouseCapture` / `EnableMouseCapture` 走 `execute_winapi`、**不写任何字节**（见 `term.rs` 文件头），所以「捕获字节断言顺序」在 Windows 上只能看到半条序列。改成 `enum ModeOp { MouseOff, AltScreenOff, PasteOff, CursorShow }` + `fn leave_plan() -> [ModeOp; 4]`（纯函数）+ 执行器，才能**跨平台**断言「`MouseOff` 是第 0 位、且排在其它三条之前」。
2. **渲染入口要可复用**：`view/testkit.rs::frame_rows` 是 `#![cfg(test)]`，runtime selftest 用不了 → 把「`Terminal<TestBackend>` → `Vec<String>`」抽成 `view/draw.rs::frame_text(st, w, h)`（非测试、`#[allow(dead_code)]`，由 selftest 消费），`testkit::frame_rows` 改为转调它（一份实现，两处使用）。
3. **帧稳定化**：`st.frame` 固定 0；`RunFinished.elapsed_ms` 用脚本字面值；路径用 `src/foo.rs` 这类相对路径；不锁 spinner 帧。
4. **golden 更新入口**：`VIRLEN_CLI_TUI_GOLDEN=update` + `#[ignore]` 用例重写快照，否则每次调排版都要手改 4 个文件。
5. **stats**：`VIRLEN_CLI_TUI_STATS=1` 的分支放 `app::tui_loop`（每 60 帧一行 `term::log`），`view` 里**不加任何条件分支**。

**落地（2026-12-06）**：
* **golden 四帧**：首页 / 常规对话 + 工具行 / 授权浮层 / 模型面板，快照在 `src/tui/view/golden/{home,chat,permission,models}.txt`（100×26，LF 写入；另机 `core.autocrlf=true` 时只在比对前归一）。
* **用例放 `view/tests.rs`**（不是单独一个 `view/golden.rs`）：`tui/tests.rs::{view_does_not_parse_json, no_panic_paths_in_tui}` 按「目录下所有 `.rs`」扫源码，新建的文件必须自己满足「不解析 JSON / 无 `unwrap`」；而 golden 必须造 `json!` 事件载荷。放进 `tests.rs`（扫描按文件名跳过）比给扫描器开白名单安全 —— 白名单一旦开，以后搬代码进去也没人发现。
* **重写入口**：`VIRLEN_CLI_TUI_GOLDEN=update cargo test -p virlen-cli --lib golden`（同一个用例两种模式，不另设 `#[ignore]`），失败时只报「第一处不同的行」，并在断言里喊出重写命令。
* **帧稳定化**：workspace 用字面值 `src/virlen-cli`（否则快照里是开发机的真 cwd）；`RunFinished.elapsed_ms = 4200`（快照里就是 `用时 4.2s`）；`st.frame` 恒为 0（`⠋` 取第 0 帧）；只有 `home.txt` 带版本号，**版本号一变就要重写**（这是已知噪声，换版本时顺手跑一次 update）。
* **perf gate（第 3 步）**：新增 `one_frame_of_3000_lines_is_under_300ms`（`#[ignore]`，与 T0 那条同一口径：只抓「退化一个数量级」）。实跑：两条 ignored 用例合计 0.03s。

---

### W3-T5：渲染分块收口（**最小版**，不做 trait 体系）

**目标**：`rows.rs` 从「8 种 kind 的大 match + tail + 提示」变成「若干块的组合」，**使产品 W3–W4 新增的 diff / thinking 块有地方落**。

**执行步骤**（**前置：产品 PA/PD/PE 已合入**）：
1. 抽出 `view/tool_block.rs`：把「工具摘要行 + 展开正文 + diff 块」整套搬进来（`fn render(line: &OutLine, width: u16, frame: u64) -> Vec<Line>`），`rows.rs` 只做 `LineKind::Tool* | ToolOutput` → `tool_block::render`。
2. 抽出 `view/plain_block.rs`（`Notice` / `Error` / `HistoryHint` 三种单行块）与 `view/message_block.rs`（`User` / `Assistant`）。
3. `rows.rs` 收缩为「遍历 transcript → 分派到块 → 块之间补空行」的编排层（≤ 150 行），空行规则集中在一处（现在散在三个分支里，是最容易出现「多一个空行」的地方）。
4. 加测试：**空行规则**独立用例（用户块前后、助手块前后、连续工具行之间、块与提示之间），以及「编排层不产生任何 span」（只产生空行）的断言。
5. 明确**不做**：不引入 `Block` trait / 不动 `RowsCache` / 不改 `Paragraph` 折行口径。理由：`RowsCache` 与 `rows::measure` 的一致性是最贵的资产（有专门用例钉住），任何「块自己算高度」的改动都会破坏它。

**验收**：`rows.rs` 变成纯编排层（不为凑行数删注释）；`padded_rows_avoid_ambiguous_width_chars` 等既有排版用例全绿；帧长相与拆分前逐行一致（除 `User→User` 的双空行 → 单空行）。

**复核补充（2026-12-06，拆分边界）**：
* 现状 `view/rows.rs` 572 行（非测试 ≈ 450），归属已清：编排层 `build` / `build_marked` / `body` / `measure` / `line_height` / `history_hint`；工具块 `tool_row` / `result_row` / `expanded_section` / `expanded_body` / `thinking_block`；消息块 `user_block` / `pane_filler`；单行块 `plain_row` + `Notice` / `Error` 分支。
* **不搬**：`measure` / `line_height` / `paint_hits`。前两个是 `RowsCache` 的折行口径（`view/tests.rs` 与 T7 的 golden 都钉着它），最后一个与 PF 的命中底色是同一份实现。
* 空行规则落成纯函数 `fn gap_between(prev: Option<LineKind>, next: LineKind) -> bool`，矩阵用例覆盖 `User→Assistant / Assistant→Tool / Tool→Tool / Tool→Notice / ·→User`（现在这套规则散在 `body()` 顶部与三个分支里，是「莫名多一行」的唯一来源）。
* 目标行数：`rows.rs` ≤ 150、`tool_block.rs` ≤ 220、`message_block.rs` ≤ 90（超了说明搬错了，不要把编排逻辑带进去）。

**落地（2026-12-06，最小版）**：
* 实际文件与归属：`tool_block.rs`（`render` = 摘要/结果/展开正文与 diff、`tail` = 实时输出尾部）、`message_block.rs`（`user` / `assistant` / `thinking`）、`plain_block.rs`（`plain_row` / `render` / `history_hint`）、`rows.rs`（`build` / `build_marked` / `Built` / `measure` / `line_height` / `gap_between` / `body` / `paint_hits`）。
* 与上文的偏差（均为实现边界所迫，不是省事）：
  - **思维区归 `message_block`**（它是助手消息的一块），不跟工具块混；
  - **`INDENT` / `INDENT_BODY` 搬到 `view/mod.rs`**（`diff` / 三个块 / 编排层都要用，块不能反向依赖编排层）；
  - 新增 **`LineKind::is_tool()`**：四种工具行一次分派，否则那个四选一的 `match` 分支会被 rustfmt 拆成四行、把编排层撑回 160+ 行。
* 行数实测（非测试，`#[cfg(test)]` 之前）：`rows.rs` **157**、`tool_block.rs` **143**、`message_block.rs` **115**、`plain_block.rs` **31**。上文「≤ 150 / ≤ 90」是拆分前的估值；格式化后多出来的是 rustfmt 的换行与块级文档注释，**不再为凑行数拆注释**（编排层已无业务分支，加一块只需在 `body` 里加一个分支）。
* **空行规则的行为变更（唯一一处）**：`User → User`（`/retry`、命令回显）以前是**两行**空行（块后一行 + 块前一行各写一次），现在是**一行**（`gap_between` 一条 bool 收口）。其余组合与拆分前逐行一致（`User→Assistant` 的一行仍然是一行：块尾那行改由 `gap_between` 补）。
* 新用例：留白矩阵 `gap_matrix_is_pinned`（12 种组合）、`consecutive_user_messages_keep_a_single_blank_row`、`the_orchestrator_only_emits_blank_rows`、`the_top_hint_shifts_marks_and_line_start`；块自己的用例跟着搬到各自文件（`expanded_body_is_indented_and_capped` / `thinking_body_stays_raw` / `edited_mark_sits_on_the_last_row_and_fits`）。
* 顺手：`--tui-selftest` 的 `parse_event` 新增 **工具三帧**（`tool_start` / `tool_output` / `tool_done`）—— 否则「工具块长相」只能靠单测验，selftest 里造不出来。

---

### W4-T8：主题与键位数据化

> **落地状态（2026-12）**：步骤 1–4 ✅（schema 冻结 + `THEMES` 注册表可切换 + 外置 palette + `/theme` 面板）；
> **步骤 5（键位覆盖表）仍 ⏳**。与步骤 2 的偏差：`theme()` **保持 `&'static Theme`**（内部用 `OnceLock<Vec<NamedTheme>>`
> + `AtomicUsize` 索引，借用也是 `'static`）—— 避开全仓 `fn foo(t: &Theme)` 调用点的机械改动；
> 如果以后真需要「主题表热加重载」（不重启追加 palette），再改成按值返回。细节见 §11.107。

**执行步骤**：
1. **先冻结 contract-v4 的 JSON schema**（写进本文件 §4.4 + 一段示例），再动代码。
2. `theme.rs`：把 `Theme` 保持不变（`Copy`），但把「当前主题」从 `OnceLock<Theme>` 改为 `RwLock<Theme>` 或 `AtomicUsize` 索引（`THEMES: [Theme; N]` 常量表 + 外置 palette 追加）；`theme()` 返回值由 `&'static Theme` 改为 **`Theme`（Copy）**。
   - ⚠️ 调用点影响面：全部 `let t = theme();` 无需改；`fn foo(t: &Theme)` 的形参调用处需改 `&theme()` 或 `theme()`。**用编译器驱动**（改签名 → `cargo check` 报点 → 逐个改）。
3. 外置 palette：`~/.virlen/cli-themes/*.json`（或单文件 `cli-theme.json`）在启动时读取 → 追加到 `THEMES` 列表；解析失败**只记日志**，不影响启动（与 `app_settings` 读失败同口径）。
4. `view/prompt_footer` 与面板里的主题列表由 `app` 下发（`UiEvent::Themes(Vec<ThemeName>)`），状态机只做选择。
5. 键位覆盖：`<数据根>/cli-keybinds.json` → 动作名表 + `Key → Key` 替换表（实现在 **`tui/keybinds.rs`**）；
   `input.rs` 原来的 `map_key` 改名为私有 `normalize`，对外 `map_key = keybinds::apply(normalize(k))`
   （**语义 match 不动**）。禁用 = 该 Key 映射为 `None`；新键不许是输入命脉键（Enter/Tab/字符 …）。
6. 加测试：palette JSON 解析（缺字段用默认 / 坏色值报错 / 大小写不敏感）、主题切换后 `theme().accent` 变化、键位覆盖（含禁用）、非法 keybind 名字不 panic。

**验收**：`/theme light` 后整屏换色（产品 PI）；`cli-keybinds.json` 把「翻页」改成 `ctrl+u` 后生效且 `Ctrl+U` 原本的「删到行首」被显式提示冲突（启动时打印一条警告）。

**风险**：`theme()` 从引用改值 = 全仓编译错误集中爆发。缓解：单独一个提交、只做签名变更；与产品 W4 的 UI 改动**分开合**（先合签名变更，再合 `/theme` 命令）。

---

### W5-T9：收尾（依赖决策 / profiling / 文档回写）

**执行步骤**：
1. **依赖决策记录**（写进本文件 §8 的表格，结论 + 理由）：
   - `base64`（现有手写 30 行）：保持手写（已单测覆盖标准表，引入 crate 只省 30 行）；
   - `markdown` 解析/高亮（tree-sitter）：不引入（体积与构建期成本 vs 收益，TUI 侧 markdown-lite 已够）；
   - `fuzzy` 匹配（oc 有 `fuzzy.rs`）：暂不引入，`@` 补全先用子串；若 W2 后搜索体验仍差再评估；
   - PTY（`portable-pty`）：不引入，用 T7 的 selftest 替代。
2. **profiling**：`cargo build --release -p virlen-cli`；用 3000 行 transcript + 连续滚轮 100 次，`VIRLEN_CLI_TUI_STATS=1` 记录 `rows_builds` / 每帧耗时；结论写进 `docs/agents/07-pitfalls-cli.md` 新条目（含数字）。
3. **文档回写**：两个方案的**落地偏差**（做了什么、改了什么口径、没做什么）写成 `docs/agents/07-pitfalls-cli.md` 的 §11.104 一条，并在 `docs/AGENTS.md` 的分册地图里指向新条目。
4. 复核 `docs/agents/12-commands.md` §7 的命令基线是否需要更新（`--tui-selftest`、`VIRLEN_CLI_TUI_STATS`、`cli-theme.json` 路径）。

**验收**：`docs` 里能查到「为什么不用 PTY / 不用 tree-sitter / 不用 base64 crate」；能用一条命令复现性能结论。

**执行记录（2026-12-06，已完成）**：
1. 依赖:§8 六行结论逐条对照代码无变化。
2. profiling：release 实测 —— 3000 行首帧 **2 ms**；2000 次滚轮帧 **<1 ms（0.5 µs/帧）且 `rows_builds` 增量 0**（已从「印象」变断言）；selftest 差值法整帧渲染 **0.49 ms/滚动帧 · 2.75 ms/内容帧**（100×30）。复现：`cargo test --manifest-path src-tauri/Cargo.toml --release -p virlen-cli --lib -- --ignored --nocapture`。
   - ⚠️ 协议里的「真终端连续滚轮 100 次 + `VIRLEN_CLI_TUI_STATS=1`」**未跑**（本环境无交互终端）；它验的同一件事已被上面两处卡死，剩下的「conhost 写字节耗时」属终端侧问题，见 §11.75 / §11.82。
3. 文档回写：`docs/agents/07-pitfalls-cli.md` §11.112（+ `docs/AGENTS.md` 路由行）；本表 §0.1 / §0.2 同步。
4. 命令基线：`docs/agents/12-commands.md` §7 已补四行（selftest / golden 重写 / `TUI_STATS` / perf gate 手跑），并注明 PowerShell 写法。

**复核补充（2026-12-06，结论已落进 §8，本步只做复核与数字）**：依赖决策见 §8 的表格（不再是「待 W5」）；本步剩下的只有两件事——① 按下面的协议跑一次 release profiling 并记数字；② 把结果写进 `docs/agents/07-pitfalls-cli.md`。

> profiling 协议固定为：`cargo build --release -p virlen-cli` → 3000 行 transcript → 连续滚轮 100 次 → 记录 `rows_builds` 增量（应为 **0**：纯滚动不重排）与每帧耗时（写进 §11 条目）。

---

## 6. 并行执行矩阵（与产品文档 §9 同源）

| Wave | 技术侧（本文档） | 产品侧（产品文档） | 共享只读 | 门禁 |
|---|---|---|---|---|
| **W0** | T0 护栏 · T4a 管道 | 仅文档（§4 键位表 / §6 文案 / §7 验收） | —— | `contract-v1` 合入，产品 W1 才能开工 |
| **W1** | T1 → T2 → T3（同一 owner 串行） | PA / PB / PC（全在新文件 + `rows.rs` + `key.rs` + `input.rs`） | `line.rs`（W0 冻结） | 497 测试不改仍全绿 |
| **W2** | T6 → T7 | PD / PE / PF（已全部合入） | —— | `rows.rs` 单写者；**PF 实际早于 T6 合入**（PF 只读滚动模型），T6 只需补「裁剪后重算命中」 |
| **W3** | T5 最小版 | PG / PH | —— | 前置：PA/PD/PE 已合；✅ 2026-12-06 |
| **W4** | T8（先 schema，再签名，再外置文件） | PI | —— | 主题签名变更与 `/theme` UI 分两次合 |
| **W5** | T9 | PJ / PK | —— | 文档回写完成 |

### 6.1 文件所有权

| 归属 | 文件 |
|---|---|
| **技术侧** | `tui/state/{mod,panel}.rs`、`tui/state/{transcript,editor,viewport,overlays}.rs`（W1 新建）、`tui/app/{mod,ops,commands}.rs`、`tui/sink.rs`、`tui/sink/map.rs`（W2 新建）、`tui/{term,theme,plain}.rs`、`tui/view/testkit.rs`、`tui/view/golden/*`、`tui/tests.rs`（扫描类用例） |
| **产品侧** | `tui/view/{mod,rows,diff,thinking,find,help,tool_block,plain_block,message_block,prompt,dialog,completion,draw,text,markdown,home,sidebar}.rs`、`tui/state/{event,key,line,find,tool_block}.rs`、`tui/input.rs`、`tui/commands.rs`（只加变体 / 补全条目 / `parse_slash` 分支） |
| **共享只读** | `session_rt/*`、`run/*`、`virlen-core/*`、`tui/{history,files,prompt_history}.rs` |

> 冲突纪律：同一 Wave 内**只允许一人写一个文件**；跨 Wave 的耦合全部收敛到 §4 的契约（v1–v6），契约之外的接口调整必须先改本文档 §4 再改代码。
>
> 现状（2026-12-06）：W1–W4 的拆分与主题数据化已落地，产品侧新增的 `state/{thinking,find,tool_block}.rs` / `view/{diff,help}.rs` / `src/diff.rs` 实际存在；上表按**职责**列名，新增文件按同一口径归类即可。
>
> **`tui/state/mod.rs` 的写权随时间转移**：W0–W1 只归技术侧（既加契约又搬迁）；**W1 合入后**转为「谁加功能谁改，但先在本表登记」——产品侧从 W3 起可在其中追加**枚举变体以外**的少量访问器，枚举变体一律走 contract-v1 附（§4.1b）在 W0 一次冻完。

### 6.2 合并顺序（同一 Wave 内）

1. 技术侧先合「纯新增」的提交（新文件 / 新字段 / 新断言），再合「搬迁」的提交（不改语义），最后合「改签名」的提交。
2. 产品侧的提交**不阻塞**技术侧的「纯新增」，但必须等「搬迁」合入后才能改被搬迁的文件（否则 rebase 成本高）。
3. 每个 Wave 末跑一次全量基线（§7），并更新本文件的 Wave 状态表。

---

## 7. 验证基线

```bash
cd src-tauri
cargo test --workspace                                   # ⚠️ 必须 --workspace（否则只跑 virlen-app）
cargo clippy --workspace --all-targets -- -D warnings     # 必须零告警
cargo test -p virlen-cli --lib                            # TUI 的快速反馈环（529 例 + golden，<1s）
cargo test -p virlen-cli --lib -- --ignored               # perf 骨架（本地/release）
VIRLEN_CLI_TUI_GOLDEN=update cargo test -p virlen-cli --lib golden   # 改排版后重写四帧快照
pnpm cli chat                                             # 手验（真终端）
pnpm cli chat --tui-selftest tui-script.json              # 无 TTY 的自动化验收（contract-v6）
VIRLEN_CLI_TUI_STATS=1 pnpm cli chat                      # 性能诊断
```

**每一步的完成定义（DoD）**：① 该步验收项全过；② `cargo test -p virlen-cli --lib` 全绿且**没有为通过而修改既有用例**（除 T1 明确允许的访问器补齐）；③ `clippy` 零告警；④ 本文档对应条目的「状态」列更新。

---

## 8. 依赖决策表（2026-12-06 已定结论；W5 只复核）

| 依赖/自建 | 现状 | 候选 | 倾向 | 结论（依据） |
|---|---|---|---|---|
| base64（OSC52） | 手写 30 行 + 单测 | `base64` crate | **保持手写** | ✅ 保持手写：只服务 OSC52，引入 crate 换不来可维护性 |
| markdown 渲染 | `view/markdown.rs` 518 行手写 | `pulldown-cmark` + tree-sitter | **保持手写** | ✅ 保持手写：既有排版断言与 golden 都钉在现在的输出上，换解析器等于重写全部断言，收益是「更多语法」而非「更正确」 |
| fuzzy 匹配 | 子串匹配（`commands::match_files`） | `fuzzy-matcher` | 暂不引入 | ✅ 暂不引入：`@` 补全与 PF 搜索都是子串语义；引入后补全排序断言要重写 |
| PTY 测试 | 无 | `portable-pty` / Windows `CreatePseudoConsole` | **不引入**，用 selftest | ✅ 不引入：会把 CI 变成「平台矩阵 + 真终端」；T7 的 selftest 已覆盖布局与退出序列，真终端只留手验清单 |
| crossterm / ratatui | 当前版本 | 升级 | 维持 | ✅ 维持：升级要重跑 `EnableMouseCapture` 两平台差异那一段（`docs/agents/07-pitfalls-cli.md` §11.95），与收尾无关 |
| 裁剪/选中 | `unicode-width`（已依赖） | —— | 保持 | —— |

---

## 9. 风险与回滚

| 风险 | 触发点 | 缓解 | 回滚 |
|---|---|---|---|
| T1 搬迁破坏隐式语义（如 `trim` 时的下标修正） | W1 | 测试一行不改；按子模块粒度提交 | revert 该子模块提交 |
| `theme()` 改签名引发大面积编译错误 | W4 | 单独提交、编译器驱动、先合签名再合功能 | revert 签名提交 |
| golden 帧过脆 | W2 | 只锁 4 帧、只锁结构行 | 删除对应快照并降级为「包含断言」 |
| selftest 与真实终端行为不一致（假通过） | W2 | selftest 只断言「布局与状态机」，**退出恢复序列**用字符串断言覆盖；真终端仍靠手验清单 | 保留手验清单为主 |
| 并行双写导致语义被覆盖 | 全程 | §6.1 文件所有权 + 契约先行 | 「先合者为准」，后合者 rebase 并重跑该 Wave 验收 |
| 新状态字段无限增长（`UiState` 重新膨胀） | W3+ | 每次新增必须落在 4 个状态组之一；`state/mod.rs` 行数上限 500 作为软门禁（评审检查） | —— |

---

## 10. 与《产品优化》的对应关系

| 产品步骤 | 依赖的技术步骤 | 说明 |
|---|---|---|
| PA 工具块展开 | T4a（W0） | 产品只消费 `OutLine.body/collapsed` |
| PB 输入编辑 | T1（`editor` 组预留 `undo/redo`） | 产品写方法，技术搬字段 |
| PC Esc 双击 | 无 | 纯状态机 |
| PD diff | T4a（`ui_data` 透传） | 解析在 `virlen-cli/src/diff.rs`（`run` 与 TUI 共用一份） |
| PE thinking | T4a（reasoning 双事件） | 产品只画 |
| PF 搜索 | T6（滚动口径稳定后） | 产品不改滚动模型 |
| PG 队列面板 | T3（`SlashRoute`） | `/queue` 在两种模式下各有行为 |
| PH 消息级操作 | T2（`ops.rs`）+ T3 | 业务落在 `ops.rs` |
| PI 主题 / 帮助 | T8（schema + 可切换主题） | 先 schema 后 UI |
| PJ 注意力 | 无（`term.rs` 新增 `set_title` / `bell`，属技术侧但无 Wave 依赖） | 产品置位、技术写出 |
| PK 会话管理 | T2 | 落在 `ops.rs` + `session_rt` 薄函数 |
