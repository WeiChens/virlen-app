# Virlen CLI TUI 产品优化方案（v1 设计稿）

> 目标：把 `virlen-cli chat` 从「能聊的终端」推到「看清 Agent 到底做了什么、并能高效纠偏的编码控制台」。
>
> 配套文档：[`cli-tui-tech-plan.md`](cli-tui-tech-plan.md)（技术优化）。**两份文档按同一套 Wave 编号执行，可并行**——本文只负责「看得见、摸得到」的产品面（呈现 / 交互 / 文案 / 验收），技术面（管道 / 结构 / 测试基建）在技术文档里，边界见 §9。
>
> 参考实现：`C:\code\github\opencode-dev\packages\cli-rs\crates\{tui,ui}`（下称 **oc**）。借用它的信息架构与交互范式（工具块可展开、thinking 折叠、in-session find、queued dock、命令面板），**不借用**它的服务端架构与插件宿主（我们是同进程直连 Rust 引擎，见技术文档 §2）。

---

## 0. 结论（TL;DR）

| Wave | 产品步骤 | 用户可感知的变化 | 依赖 |
|---|---|---|---|
| **W0** | ——（只产出本文 §4 键位表 / §6 文案表 / §7 验收清单） | 无 | 无 |
| **W1** | **PA** 工具块展开 · **PB** 输入编辑增强 · **PC** Esc 双击确认 | 「刚才那条命令输出了什么」不再只有一个 80 字预览；长输入能撤销、能按词跳；Esc 不再一击毙命 | 技术 T4a 管道（W0） |
| **W2** | **PD** diff 视图 · **PE** thinking 折叠区 · **PF** 会话内搜索 | edit_file 的改动**看得见 diff**；模型的思考过程可展开；长会话能搜 | T4a、T1（W1） |
| **W3** | **PG** 排队项面板 · **PH** 消息级操作 | 排队的那几句能取消；能「重发上一条」「改一句再发」 | 技术 T3（W1） |
| **W4** | **PI** 主题与帮助浮层 | 主题可选/可换、`F1` 一处看全键位 | 技术 T8 文件格式（W4，先冻结 schema） |
| **W5** | **PJ** 注意力提示 · **PK** 会话管理命令 | 跑完/要授权时有提示；会话能改名、导出、删除 | 无 |

**一句话**：W1 修「看得见」（工具结果），W2 修「看得懂」（diff / 思考 / 搜索），W3 修「能纠偏」（队列 / 重发），W4–W5 修「顺手」（主题 / 提示 / 会话管理）。

### 0.1 实施状态（2026-12-05 落地 · 2026-12-06 复核）

> 配套记录：`docs/agents/07-pitfalls-cli.md` §11.104（W0/W1）、§11.105（W2）、§11.107（W4：主题 + 帮助浮层）。

| 步骤 | 状态 | 备注 |
|---|---|---|
| PA 工具块展开 | ✅ 已落地 | `Ctrl+O` + 点击摘要行；摘要末尾 `… (Ctrl+O 展开)`；展开最多 20 行 + 尾部计数 |
| PB 输入编辑增强 | ✅ 已落地 | 撤销 / 重做 / 按词 / 删到行首尾 / 文档首尾全部可用；`--no-tui` 无输入框，不涉 |
| PC Esc 双击确认 | ✅ 已落地 | 5s 窗口 + footer `⏸ 再按一次 Esc 取消回合` |
| PD diff 视图 | ✅ 已落地 | 调用行 `3 处 · +18/-6`；展开是 unified diff（超 200 行截断）；历史同口径；`--no-tui` 也打 `-`/`+` |
| PE thinking 折叠区 | ✅ 已落地 | `▸ 思考（N 字）` 在正文上方；点那一行展单块；`Ctrl+T` / `/think on|off` 全局开关 |
| PF 会话内搜索 | ✅ 已落地 | `Ctrl+F` / `/find <kw>`；搜索行 `⌕ kw (i/n)`；↑↓/Enter 跳转；命中只涂底色；`--no-tui` 打提示 |
| PG 排队项面板 | ✅ 已落地 | `/queue` + footer 的「队列 N（点此取消）」都可点；确认 = 取消该条并把文本**放回输入框**；顺手修掉「忙时敲的命令被排队当提问发出去」 |
| PH 消息级操作 | ✅ 已落地 | `/retry`（与手敲回车同一条 `start_turn`）+ `Ctrl+E` / `/edit`（取回输入框，旧消息标「已编辑」不删） |
| PI 主题与帮助浮层 | ✅ 已落地（偏差见下） | `/theme`（面板 + `/theme light` 直切）；`VIRLEN_CLI_THEME` / `NO_COLOR` 仍生效；外置 palette（`<数据根>/cli-theme.json`、`cli-themes/*.json`）自动进列表；`F1` 只读帮助浮层（四组 27 行，授权面板优先，窗口太矮则截断） |
| PJ 注意力提示 | ✅ 已落地 | 标题（OSC 0）+ BEL；`/bell on|off`；完成 / 失败 / 等待授权 / 思考中 四种标题；退出写回 `virlen-cli`（Windows 拿不回原标题） |
| PK 会话管理 | ✅ 已落地 | `/rename`（先读再改）/ `/export [md|json] [路径]`（读全量消息）/ `/delete` 两段式（5s + `confirm`）；`/export` 不走忙闸 |

> 与设计稿的偏差（均已在 §11.104 / §11.105 / §11.106 / §11.107 记录）：① PA 的 `--no-tui` 侧保持现状；② PD 的解析与排版落在 **`virlen-cli/src/diff.rs`**（而不是 `tui/state/diff.rs`）—— `run`（`--no-tui`）与 TUI 必须共用**同一份** parser，而 `run` 不能反向依赖 `tui`；③ PE 的思考正文不跑 markdown（按行原样、暗色）；④ `/think on|off` 与 `/effort` 的别名 `think` 共用命令名（`on|off` 才是显示开关，其余仍是强度）；⑤ PH 的 `/retry` 跳过「看着像命令」的旧行（`/status` 的回显也是 `User` 行）；⑥ PG 的排队项**取消即回填**输入框（而不是直接丢掉）；⑦ PI 的 `/help` **没有**改成浮层（它归 `Report`，文本是两种模式的唯一一份；浮层入口只给 `F1`）；⑧ PI 的键位覆盖表（`cli-keybinds.json`）当时未做，已由技术侧 T8 步骤 5 补齐（2026-12-06，`tui/keybinds.rs`，见 `docs/agents/07-pitfalls-cli.md` §11.113；`F1` 浮层会跟着改写，`/help` 文本仍是默认）；⑨ `/theme <名称>` 归 `Act` → 回合进行中会被忙闸拒绕（「稍后再试」）。

**复核订正（2026-12-06，对照代码）**：
* PA–PI 八个步骤均可在代码里找到对应实现；**PJ / PK 已于 2026-12-06 第二批落地**（细节见 `docs/agents/07-pitfalls-cli.md` §11.109）。
* **顺序被反过来一次**：产品 PF（会话内搜索）**早于**技术侧 T6（选区 / 裁剪模型）合入 —— 技术文档原本要求「T6 改完滚动再合 PF」。结论：PF 只**读**滚动模型（`scroll` 语义未改），不构成阻塞；T6 已在第二批补上「裁剪后重算命中」。
* §0.1 表里 PD 的落点是 `src/diff.rs`（不是 `tui/state/diff.rs`），§5 正文与 §11.105 已按此口径写；读旧稿时以这条为准。

### 0.2 建议顺序（复核）

| 顺序 | 步骤 | 一句话理由 |
|---|---|---|
| 1 | **PJ** 注意力提示 | ✅ 已落地（2026-12-06）
| 2 | **PK** 会话管理 | ✅ 已落地（2026-12-06）
| 3 | 技术侧 **T6 → T4b → T5 → T7 → T9 → T8⑤** | T6 / T4b / **T5** / T7（selftest + stats + golden 四帧 + perf gate）/ **T9**（release profiling）/ **T8 步骤 5**（`cli-keybinds.json` 键位覆盖，§11.113）✅；仅剩两项真终端手验未跑 |

> PJ 与 PK 之间无依赖，可交换；但两者都宜在技术侧 T5/T7 **之前**完成 —— 它们新增的文案与状态位越早进入，golden 帧只需冻结一次。

**不做（本方案范围外，见 §8）**：多会话并行（tabs/后台会话）、附件与图片预览、插件化、i18n。

---

## 1. 现状基线

### 1.1 已具备（改动时**不要回退**）

| 能力 | 落点 |
|---|---|
| 首页 / 会话页两态、备用屏全屏 | `tui/view/{home,mod}.rs`、`tui/term.rs` |
| 输入块（品牌竖条 + 元信息行 + 模型名/强度可点） | `tui/view/prompt.rs` |
| 回合中排队输入（footer「队列 N」） | `tui/state/key.rs::submit_input` |
| 授权 fail-closed（显式二选一、默认拒绝、不接受字符与点击） | `tui/state/{key,overlays}.rs` |
| 滚动 + 上滑回补历史 + 铺不满自动回补 | `tui/state/viewport.rs::{clamp_scroll,need_history}`、`tui/app/ops.rs::load_older_history` |
| 拖选即复制（OSC52 + tmux 包装） | `tui/state/viewport.rs::selected_text`、`tui/term.rs` |
| 「跳转到底部」按钮（面板外那一行右侧） | `tui/view/prompt.rs` |
| 侧边栏会话清单（滚轮分流 + `起点-终点/总数`） | `tui/view/sidebar.rs` |
| `/` 命令 + `@` 文件双补全 | `tui/{commands,files}.rs`、`tui/view/completion.rs` |
| `/settings` 与桌面端共享 `app_settings` | `tui/app/ops.rs::push_settings`、`session_rt/settings.rs` |
| 降级到顺序输出模式（不崩） | `tui/app/mod.rs::run_tui`、`tui/plain.rs` |

> 表里的路径已在 2026-12-06 按拆分后的结构订正（`state/` 已拆 `transcript|editor|viewport|overlays|thinking|find|tool_block`，`app/` 已拆 `mod|ops|commands`）。W1–W2 新增的能力（工具块展开 / diff / thinking / 搜索 / 队列面板 / 主题 / 帮助浮层）见 §0.1，其中 diff 的解析在 `virlen-cli/src/diff.rs`。

### 1.2 与 oc 的差距（只列与本方案相关的）

| 维度 | oc | 我们 | 归属 |
|---|---|---|---|
| 工具结果 | 每种工具一个渲染器（edit→diff、read/write→文件预览、todo→清单、shell→可折叠输出） | 一行 `name + 参数预览` + 一行 `⎿ 前 80 字 · ok · N 字符` | **PA/PD** |
| 思考过程 | `reasoning.rs` 独立块，可折叠、可全局隐藏 | 引擎已发 `reasoningDelta`，TUI **丢弃** | **PE** |
| 会话内搜索 | `find.rs` + `find_view.rs`（高亮匹配、上下跳） | 无 | **PF** |
| 排队输入 | queued dock（取消 / 改投递方式） | 只有计数 + 一句预览，不可取消 | **PG** |
| 消息级动作 | 重发、编辑重发、revert、拷贝单条 | 只有 `/copy last/all` | **PH** |
| 主题 / 键位 | 34 套内置主题 + `cli.json` keybinds | 3 套硬编码 palette、键位写死 | **PI** |
| 注意力 | 通知 / 声音 / 终端标题 / 进度 | 无 | **PJ** |

### 1.3 数据已经就位（本方案不需要改引擎）

| 需要的数据 | 现状 | 证据 |
|---|---|---|
| 工具结果全文 | `tool_result_created` 事件的 `message.content` 就是全文 | `virlen-core/src/agent/tool_executor.rs::handle_tool_result` |
| 结构化 UI 数据（含 diff） | 同一事件的 `message.uiData`；`edit_file` 的 `uiData.edits[] = { oldStartLine, oldEndLine, newEndLine, oldString, newString, replacedCount }` | `tool_executor.rs`、`native_tools/file/edit_file.rs::EditBlock::to_ui` |
| 思考过程 | `assistant_message_updated.patch.reasoningContent` / `reasoningDelta` | `virlen-core/src/agent/llm_round.rs`（`pending.reasoning` 段） |
| 历史消息（含 `uiData`） | `history_lines(&rt.messages)` 已把 DB 消息映射成 `OutLine` | `tui/history.rs`、`session_rt::message_text` |

> ⚠️ **口径**：`ui_data` 是**长期落库**的界面数据（`messages.ui_data`），TUI 从事件读与从历史读必须走**同一个**投影函数，否则「刚跑完」与「重开会话」两种状态下同一个工具块长得不一样。

---

## 2. 产品北极星与验收口径

四个可衡量的目标，每个 Wave 结束时检查：

1. **可见性**：一次 `edit_file` 之后，用户在 TUI 里**不需要任何额外操作以外的步骤**就能看到改动（默认折叠、一次展开）；脱离 TUI（`--no-tui`）时也能看到同一份 diff 的纯文本形态。
2. **可纠偏**：回合进行中误触 Esc 不会被立刻中断（需双击）；排队中的句子可以从界面取消。
3. **可回溯**：任意长会话里，用户能用一次按键找到上一处关键内容（搜索 → 直接定位，不需要手滚）。
4. **不退化**：所有既有能力（拖选复制、翻页、回补历史、授权 fail-closed、`--no-tui` 模式）保持原语义；`cargo test -p virlen-cli --lib` 全绿。

---

## 3. 设计约束（动代码前必读）

| 约束 | 出处 | 对本方案的要求 |
|---|---|---|
| **任何一行都不许写进屏幕最后 2 列** | `tui/view/mod.rs` 文件头约定 #1 | 新块（diff / thinking / 搜索行）必须自己守 `RIGHT_MARGIN` |
| **整帧逐格重画**（`AlwaysUpdate`） | 同上 #2 | 新块无需特殊处理，但**不得**自行 `set_diff_option` 反向覆盖 |
| **满宽行最多 1 个歧义宽度字符** | 同上 #3 | diff 的 `+`/`-`/`│` 前缀只能用 ASCII；`⎿`/`▌` 这类每行最多一个 |
| **工具行图标列固定 2 显示列** | `tui/state/line.rs::tool_icon` | 展开后的块仍按 2 列图标位对齐 |
| **事件语义只解释一次**（在 `state`） | `tui/state/mod.rs` 文件头 | `view` 不解析 `uiData`；解析在 `state::event`，`view` 只消费 |
| **授权是安全闸门**：只认键盘、默认拒绝、不接受点击 | `tui/state/key.rs::key_for_interaction` | 本方案**不新增**任何「点击授权」能力 |
| **TUI / 顺序输出双模式同语义** | 铁律 1 + `tui/plain.rs` | 新增的 slash 命令（`/queue` `/retry` `/rename` …）必须在 `plain` 侧也有明确行为（哪怕只是打印一句「本模式不支持」） |
| **文案是中文硬编码**（CLI 现状） | `tui/commands.rs` | 新文案统一放 §6 表，避免散落 |

---

## 4. 键位总表（唯一源，含冲突检查）

> 现状：`tui/input.rs::map_key` 只映射 `Ctrl+C` / `Ctrl+D`，其余 `Ctrl+*` 一律丢弃；`Alt+*` 一律丢弃（除 `Alt+Enter`）；`F*` 全部丢弃。因此下表**所有新增键位都不与既有键位冲突**。
>
> ⚠️ **刻意避开** `Ctrl+S` / `Ctrl+Q`（XON/XOFF 流控，老终端会「假死」）、`Ctrl+M`（= Enter）、`Ctrl+I`（= Tab）、`Ctrl+J`（= LF）。

| 键 | 作用 | 生效域 | 状态 |
|---|---|---|---|
| `Enter` | 提交（回合中 = 排队） | 输入 | 既有 |
| `Shift+Enter` / `Alt+Enter` | 换行 | 输入 | 既有 |
| `Tab` | 采纳补全 | 补全浮层 | 既有 |
| `Esc` | 关浮层 → 关面板 → 取消搜索 → 取消选区 | 全局 | 既有（语义扩展） |
| **`Esc` 连按两次（5s 内）** | **取消当前回合** | 运行中 | **新（PC）** |
| `Ctrl+C` | 有选区 = 复制；有草稿 = 清空；空闲 = 退出 | 全局 | 既有 |
| `Ctrl+D` | 退出 | 全局 | 既有 |
| `↑↓` `PgUp/PgDn` 滚轮 | 光标行 / 历史 / 翻页（面板里 `PgUp/PgDn` = 10 行） | 全局 | 既有 |
| **`Home` / `End`** | **面板跳到首 / 末行（会话 / Agent 清单不截断，可能上千条）** | 面板 | **新（本轮）** |
| **`Ctrl+Z` / `Ctrl+Y`** | **撤销 / 重做（输入）** | 输入 | **新（PB）** |
| **`Ctrl+←` / `Ctrl+→`** | **按词移动光标** | 输入 | **新（PB）** |
| **`Ctrl+Backspace` / `Ctrl+Delete`** | **按词删除** | 输入 | **新（PB）** |
| **`Ctrl+K` / `Ctrl+U`** | **删到行尾 / 行首** | 输入 | **新（PB）** |
| **`Ctrl+Home` / `Ctrl+End`** | **文档首 / 文档尾** | 输入 | **新（PB）** |
| **`Ctrl+O`** | **展开/折叠最近一个工具块** | transcript | **新（PA）** |
| **`Ctrl+T`** | **全局展开/折叠 thinking** | transcript | **新（PE）** |
| **`Ctrl+F`** | **会话内搜索（`/find <kw>` 同义）** | 全局 | **新（PF）** |
| **`F1`** | **帮助浮层** | 全局 | **新（PI）** |
| **`Ctrl+E`** | **编辑上一条用户消息并重发** | 空闲 | **新（PH）** |
| 点击 footer「队列 N」 | 打开排队面板 | 运行中 | **新（PG）** |
| 点击工具行 | 展开/折叠该块 | transcript | **新（PA）** |

> 兼容底线：**所有新增功能都必须有键盘路径**（鼠标只是加速器）。反过来鼠标类新入口（点击工具行、点击队列 N）不改变任何键盘语义。

---

## 5. 分步方案

每一步的固定结构：**目标 → 用户可见变化 → 执行步骤 → 验收 → 落点 → 依赖/并行**。
「执行步骤」是给实现者（人或 AI）的动作清单，不含具体代码。

### W1-PA：工具块可展开（先做「结果正文」，diff 在 PD）

**目标**：把「工具结果只有 80 字首行」变成「按需展开看全文」，并把展开态持久在内存里（切走再回来仍保持）。

**用户可见变化**：
- 工具结果行末尾追加 `… (Ctrl+O 展开)` 提示（仅当正文超过预览长度时出现）。
- `Ctrl+O` 或点击该行 → 下方展开正文（默认最多 20 行，超出提示「共 N 行，已显示前 20 行」）。
- `--no-tui`（`plain` 模式）同一份内容直接按原样打印（不折叠）。

**执行步骤**：
1. 在 `state/line.rs` 给 `OutLine` 增字段：`body: String`（全量正文）、`collapsed: bool`（默认 `true`）；构造器 `OutLine::with_body(...)`。字段增补后先跑一遍现有测试，确认无编译/断言回归（技术侧 W0 已把管道接好，此处只消费）。
2. 在 `state/event.rs::ToolDone` 分支把 `body` 落到刚 push 的 `ToolOutput` 行上（而不是像现在只放 `preview`）。
3. 新增 `tui/state/tool_block.rs`（**新文件**，避开技术侧 T1 正在搬迁的 `state/mod.rs`）：实现 `impl UiState { fn toggle_tool_block(&mut self, idx: usize) -> bool; fn last_tool_block(&self) -> Option<usize>; }`，只改 `collapsed`，不改 `rev` 以外的状态；切换时 `touch()`（行缓存失效）。
4. `state/key.rs`：`Key::ToggleToolBlock`（contract-v1 附已冻结的变体，`input.rs` 负责把 `Ctrl+O` 映射到它）→ 调 `toggle_tool_block(last_tool_block())`；`ClickTarget::ToolBlock(idx)` 分支同样调用（点击目标见第 5 步）。
5. `view/rows.rs`：`LineKind::ToolOutput` 渲染改为「摘要行 + （未折叠时）按 `\n` 拆开的正文行」，正文行缩进与 `⎿` 对齐（`INDENT + 2`），单行超宽交给 `Paragraph` 折行（不要再手算）。
6. `view/rows.rs` 为每个工具块的**摘要行**登记可点区域 `ClickTarget::ToolBlock(idx)`（`rect` 用该行矩形）。
7. `tui/plain.rs`：`ToolOutput` 打印保持原样（不折叠），必要时补一条「--no-tui 模式不折叠」的说明到 `chat --help`。
8. 补测试：`state/tests.rs` 加「展开切换只影响目标块」「切会话后展开态清空」；`view/tests.rs` 加「展开后正文行数与缩进」「超宽行不越界」。

**验收**：
- 跑一次 `execute_command`（输出 > 200 字）→ 结果行可见「Ctrl+O 展开」→ 展开后能看到完整输出尾部与全文头部。
- 折叠态与展开态来回切换 10 次，消息区高度随之变化且底部输入块不跳位。
- 窄终端（80 列）展开长行不出现越界/串行。
- `cargo test -p virlen-cli --lib` 全绿。

**落点**：`tui/state/{line,event}.rs`（字段与映射）、`tui/state/tool_block.rs`（新）、`tui/state/key.rs`、`tui/view/rows.rs`、`tui/plain.rs`。

**依赖/并行**：依赖技术侧 W0 的 T4a（`OutLine.body` / `UiEvent::ToolDone.body` 已定义）。与技术侧 T1/T2（结构与 `app` 拆分）并行——本步只碰自己的新文件 + `rows.rs`。

---

### W1-PB：输入编辑增强（撤销 / 按词 / 删至行尾）

**目标**：让输入框具备「写长 prompt 的基本体面」：撤销、按词移动、按词删除、删到行尾/行首、文档首尾。

**用户可见变化**：`Ctrl+Z` 撤销、`Ctrl+Y` 重做、`Ctrl+←/→` 按词跳、`Ctrl+Backspace/Delete` 按词删、`Ctrl+K/U` 删到行尾/行首、`Ctrl+Home/End` 到文档首/尾。

**执行步骤**：
1. `state/mod.rs`（或技术侧拆分后的 `state/editor.rs`）增加撤销栈字段：`undo: Vec<(String, usize)>`、`redo: Vec<(String, usize)>`，上限 50 步（每步存**整串 + 光标**，输入框最多几千字符，代价可忽略；这比 diff 补丁简单且不会错）。
2. 定义**提交点**（把当前快照压进 `undo` 并清空 `redo`）：`insert_char` / `backspace` / `delete` / `kill_*` / 粘贴 / 换行；**连续同类键入合并**：与上一步间隔 < 800ms 且同为插字符时不压栈（否则一次撤销只退一个字，体验等于没有）。
3. `input.rs::map_key` 映射新增：`Ctrl+Z`→`Undo`、`Ctrl+Y`→`Redo`、`Ctrl+←/→`→`WordLeft/WordRight`、`Ctrl+Backspace/Delete`→`WordDeleteBackward/WordDeleteForward`、`Ctrl+K`→`KillToEnd`、`Ctrl+U`→`KillToStart`、`Ctrl+Home/End`→`DocStart/DocEnd`。
4. `state/key.rs`：`Key` 枚举加对应变体并实现（按词边界：空白 / `-_./(),;:'"` 均算分隔符；中文按「每个非 ASCII 字 = 一个词」处理，避免按词跳在中文里原地不动）。
5. `clear_input()` / 提交 / 切会话时清空 `undo`/`redo`（否则撤销会把上一条会话的文本带回来）。
6. 补测试：撤销/重做往返、连续键入合并、按词移动在 CJK 与英文混排下的位置、`Ctrl+K` 在行中/行尾的行为、重做栈在新输入后被清空。

**验收**：
- 输入 200 字的 prompt 后连按 `Ctrl+Z` 能逐段退回，`Ctrl+Y` 能逐段恢复。
- 中文 + 英文 + 路径混排下 `Ctrl+←/→` 每次都能跳到肉眼可见的边界。
- 提交后按 `Ctrl+Z` 不会把已提交内容拽回输入框。

**落点**：`tui/input.rs`、`tui/state/key.rs`、`tui/state/mod.rs`（或拆分后的 `state/editor.rs`）。

**依赖/并行**：无契约依赖；与技术侧 T1 并行时，撤销栈字段由技术侧在搬迁时**预留**（技术文档 §5 contract-v2 已列），产品侧只写 `impl` 与方法。

---

### W1-PC：Esc 双击确认（防误触取消）

**目标**：长任务里一次误触 Esc 不再直接中断回合。

**用户可见变化**：
- 运行中按第一次 Esc：footer 变成 `⏸ 再按一次 Esc 取消回合`（提示持续 5s）。
- 5s 内再按一次：取消回合（原行为）。
- 空闲时 Esc 语义不变（关浮层 / 关面板 / 取消选区 / 什么也不做）。

**执行步骤**：
1. `state/mod.rs` 增加 `interrupt_armed: Option<Instant>`（或 `u64` 时间戳，便于无时钟单测），以及 `ARM_WINDOW: Duration = 5s`。
2. `state/key.rs::Esc` 分支改为：先看浮层/面板/搜索/选区→ 逐级退出（现状），都不适用且 `running` 时：
   - `interrupt_armed` 为空或已过期 → 置位 + `dirty = true`（**不**产生 `Action::Cancel`）；
   - 未过期 → 清位 + `Some(Action::Cancel)`。
3. `tick()` 里在过期后清位（`busy()` 之外也要判，避免「提示还挂着但窗口已过」）；`RunFinished` 时无条件清位。
4. `state/mod.rs` 增加访问器 `fn interrupt_armed(&self) -> bool`；`view/mod.rs::render_footer` 在 armed 时替换右侧提示为 `⏸ 再按一次 Esc 取消回合`（`t.warning` 色）。
5. `--no-tui`（`plain` 模式）：保持「`/exit` 与 EOF 退出、无 Esc 概念」，在 `chat --help` 里说明差异。
6. 补测试：单按不取消、5s 内两次取消、两次间隔超窗后再按仍是第一次、回合结束时清位。

**验收**：
- 跑一个 20s+ 的回合，中途按一次 Esc → 回合继续、footer 提示出现；再按一次 → 立即停止并回显「已请求取消」。
- 空闲时连按 Esc 不产生任何动作（除选区/浮层外）。

**落点**：`tui/state/{mod,key}.rs`、`tui/view/mod.rs`。

**依赖/并行**：无。与 PA/PB 互不重叠。

---

### W2-PD：diff 视图（`edit_file` / `write_file`）

**目标**：`edit_file` 的改动在 TUI 里看得见；`write_file` 至少给出「新增/覆盖 + 行数」。

**用户可见变化**：
- `edit_file` 工具块默认显示：`✓ edit_file  src/foo.rs  3 处 · +18/-6`，展开后是 unified diff（`-` 红、`+` 绿，行号列宽固定，超 200 行截断）。
- 历史会话里同样呈现（走同一份 `uiData` 投影）。

**执行步骤**：
1. `state/event.rs`：`ToolDone` 时从事件的 `message.uiData` 解析 `edits[]`，生成 `Vec<DiffBlock>` 存到该 `OutLine`；解析器写成**纯函数**（`virlen-cli/src/diff.rs::parse_edit_ui_data(ui) -> Vec<DiffBlock>`），输入 `Value`、输出结构体，单测直接喂 JSON。
2. 定义 `DiffBlock { path: String, old_start: usize, old_string: String, new_string: String, replaced: usize }`（字段名与 `uiData.edits[]` 对齐，便于回归）。
3. `view/diff.rs`（新）：`DiffBlock` → `Vec<Line>` 的 unified 渲染：
   - 头部 `── path:Lstart ──`（ASCII `-`，不用 `─` 之外的花哨字符）；
   - 旧行 `- ` + 内容（`t.error` 色），新行 `+ ` + 内容（`t.success` 色）；
   - 行号列宽 4，右对齐；内容超宽交给 `Paragraph` 折行（不手算宽度）；
   - `old_string` / `new_string` 都是多行文本，按 `\n` 拆。
4. `view/rows.rs`：展开态且 `blocks` 非空时优先画 diff（否则画 `body` 全文）；未展开时摘要行显示 `±N` 统计。
5. `tui/plain.rs`：同样内容按纯文本输出（`-`/`+` 前缀保留，无颜色）；确保 `run`/`chat --no-tui` 在 CI 日志里也可读。
6. `tui/history.rs`：历史消息映射时也调用同一个 `parse_edit_ui_data`（这是 §1.3 那条口径的落地）。
7. 补测试：解析器（正常 / 缺字段 / `uiData` 为 `null`）、渲染（红绿前缀、行号、越界）、截断（> 200 行时给出「还有 N 行」）。

**验收**：
- 让 Agent 改一个文件 → 工具行显示 `±` 统计 → 展开后每处改动的上下文都可读。
- 切走再切回该会话（`/sessions`）→ 同一工具块仍显示 diff。
- `virlen-cli chat --no-tui` 跑同一操作 → 日志里有 `-`/`+` 行。

**落点**：`src/diff.rs`（新，**不是** `tui/state/diff.rs`：`run`/`--no-tui` 与 TUI 必须共用同一份 parser，而 `run` 不能反向依赖 `tui`）、`tui/state/{line,event}.rs`、`tui/view/diff.rs`（新）、`tui/view/rows.rs`、`tui/history.rs`、`run/render.rs`。

**依赖/并行**：依赖 PA（展开态）与 W0 的 `uiData` 透传。与技术侧 T6（选区/滚动修正）并行；**不要**在本步改滚动模型。

---

### W2-PE：thinking 折叠区

**目标**：模型的思考过程可见但不打扰。

**用户可见变化**：
- 助手正文块上方出现一行 `▸ 思考（1.2k 字）`（默认折叠，1 行）。
- `Ctrl+T` 或点击该行 → 展开思考正文（`t.faint` 色、缩进 3 列）。
- `/settings` 之外给一个开关：`/think on|off`（off = 完全不显示这一行），默认 `on`（折叠态）。

**执行步骤**：
1. `state/mod.rs` 的 `UiState` 增字段：`thinking_all: bool`（默认 `true`）、`show_thinking: bool`（默认 `true`）；`OutLine` 复用 `body`/`collapsed` 承载思考正文（`LineKind::Thinking` 新变体）。
2. `state/event.rs` 新增 `UiEvent::ReasoningDelta` 分支：按 `message_id` 归到「该消息的 thinking 块」（与 `assistant_blocks` 同一套按 id 记账的思路，单独一张 `thinking_blocks` 表，`trim()` 时同步左移——与既有 `assistant_blocks` 完全同规则）。
3. `view/rows.rs`：`LineKind::Thinking` 折叠态渲染为一行 `▸ 思考（N 字）`，展开态按 `markdown::render` 的**纯文本档**渲染（思考里常有 markdown，但不要高亮，避免误导成正式回复）。
4. `state/key.rs`：`Ctrl+T` 切换全局 `show_thinking`；点击 `ClickTarget::Thinking(idx)` 切换单块 `collapsed`。
5. `/think on|off` 命令：`commands.rs` 加 `Slash::Think(ThinkArg)`，`state` 侧直接处理（不落库；若希望跨进程保留，则交给技术侧在 T8 的配置里加 `tui.showThinking`，见技术文档 §5 contract-v4）。
6. 兜底：`reasoningDelta` 与 `contentDelta` 可能交错到达 → 必须**不互相干扰**（thinking 块与正文块分别按 id 定位）；加一条「收尾帧带 `reasoningContent` 时用全量纠正」的处理，与 `AssistantContent` 同构。
7. 补测试：增量累积 + 全量纠正、折叠态字数统计、`/think off` 后行不出现、切会话清空 thinking 表。

**验收**：
- 用一个会输出 thinking 的模型跑一轮 → 出现「▸ 思考（N 字）」→ 展开可读、折叠后不影响正文高度计算。
- `/think off` 后整屏不再出现思考行；`/think on` 恢复。
- 拖选复制时思考正文不会被当成正文一起复制（除非用户主动拖过它）。

**落点**：`tui/state/{mod,event,key}.rs`、`tui/state/line.rs`（新 `LineKind`）、`tui/view/rows.rs`、`tui/commands.rs`（`/think`）、`tui/plain.rs`（`--no-tui` 下打印 `[thinking] …`）。

**依赖/并行**：依赖 W0 的 `UiEvent::ReasoningDelta`（技术侧提供）。与 PD 并行（都在 `rows.rs`，需约定**同一时刻只一人改 `rows.rs`**；建议 PD 与 PE 串行、由同一 owner 连做，见 §9）。

---

### W2-PF：会话内搜索

**目标**：长会话里按关键字定位，一次按键直达。

**用户可见变化**：
- `Ctrl+F` / `/find <kw>`：输入框上方出现搜索行 `⌕ kw  (3/17)`，消息区高亮所有命中，当前命中用更强的高亮色。
- `↓`/`Enter` 下一个、`↑`/`Shift+Enter` 上一个、`Esc` 退出搜索（保留滚动位置）。
- 无命中时显示 `⌕ kw  (0/0)`，不弹错误。

**执行步骤**：
1. `state/mod.rs` 增加 `find: FindState { query: String, hits: Vec<usize>, index: usize, active: bool }`（放在技术侧拆分后的 `state/viewport.rs` 或独立 `state/find.rs`——**新文件**，避开搬迁冲突）。
2. 命中计算：对 `transcript` 每条 `OutLine` 的 `text + body` 做**大小写不敏感**子串匹配（不做正则：正则的错误信息在 TUI 里没有地方显示，且用户 90% 的需求是找字符串）；结果按「逻辑行下标 + 出现次数」记录。
3. 定位：`hits[i]` → 该行在 `RowsCache` 里的**视觉行号**（用 `rows::measure` 的前缀和做二分，与现有滚动同一套口径）→ 设 `scroll = total - visual_line`（保持「距底部行数」语义不变，避免改动滚动模型）。
4. `view/mod.rs`：搜索行画在消息区顶部（占 1 行，从 transcript 高度里扣），渲染 `⌕ query  (i/n)`；退出时高度还原。
5. `view/mod.rs::render_transcript`：命中行整行加底色（`t.selection`），当前命中用 `t.accent` 底；**只改背景不改字符**（与拖选高亮同一手法，复制走同一份屏幕快照）。
6. `state/key.rs`：搜索态是最高的按键优先层（低于面板/交互、高于输入框）：字符进 query（实时更新 hits）、Backspace 删、↑↓/Enter 跳转、Esc 退出。搜索态下输入框内容**不动**（退出后原样还在）。
7. `commands.rs` 加 `Slash::Find(String)`；`/find` 不带参数 = 打开搜索行（空 query）。
8. `plain.rs`：`/find` 打印「本模式请用 grep / `session show`」。
9. 补测试：命中数与顺序、大小写不敏感、跨 `body` 命中、`i/n` 循环、退出后 `scroll` 不变、搜索期间新内容到达不崩（hits 重算）。

**验收**：
- 一个 200 行的会话里 `/find ExecuteCommand` → 立刻定位到第一处并高亮，`Enter` 逐条跳。
- 搜索期间 Agent 继续输出 → 不崩、不乱跳（命中位置按内容重算，不按屏幕坐标）。
- Esc 退出后回到原滚动位置。

**落点**：`tui/state/find.rs`（新）、`tui/state/key.rs`、`tui/view/mod.rs`、`tui/commands.rs`、`tui/plain.rs`。

**依赖/并行**：依赖 `RowsCache` 的前缀和（已有）。与 T6（滚动修正）有交集——**约定 PF 只读不动滚动模型**，T6 改完后再合并。

---

### W3-PG：排队项面板

**目标**：回合中排队的那几句能看见、能取消。

**用户可见变化**：
- footer 的「队列 N」变成**可点**，点开（或 `/queue`）弹出面板：每行一句（截断 60 字）+ 序号；`Enter` 删除该项（二次确认不需要）、`Esc` 关闭。
- 删除后该句**回到输入框**（避免用户还要重打）。

**执行步骤**：
1. 复用 `state/panel.rs::PanelList`（已有分组/过滤/高亮框架）+ `PickerPurpose::Queued` 新用途；候选来自 `queued: Vec<String>`。
2. `state/key.rs`：`ClickTarget::QueueBadge` + `/queue` 两条入口都开面板；面板内 `Enter` → `remove(idx)` + 把文本写回 `input`（光标置尾）；`Esc` 关闭。
3. `view/mod.rs::render_footer`：给「队列 N」登记可点区域；`view/dialog.rs` 复用现有面板渲染。
4. `take_next_queued()` 保持不变（出队仍由 TUI 线程按原语义驱动）；面板删除走同一份 `queued`，不需要额外锁。
5. `plain.rs`：`/queue` 打印当前排队（本模式不排队，说明一句即可）。
6. 补测试：面板列出顺序、删除回填输入框、删空后 footer 不再显示计数、出队与删除不打架。

**验收**：
- 回合中连打 3 句 → footer 显示「队列 3」→ 点开面板删中间一条 → 文本回到输入框、剩余 2 条仍在队列。
- 回合结束后自动发出剩余 2 条（顺序正确）。

**落点**：`tui/state/{mod,key}.rs`、`tui/view/{mod,dialog}.rs`、`tui/commands.rs`、`tui/plain.rs`。

**依赖/并行**：依赖技术侧 T3（`SlashOutcome`，让 `/queue` 在两种模式下各有明确行为）。

---

### W3-PH：消息级操作（重发 / 编辑重发）

**目标**：说错一句不用从头再来。

**用户可见变化**：
- `/retry`：把上一条用户消息**原样**再发一次（不清空已有对话）。
- `Ctrl+E` 或 `/edit`：把上一条用户消息取回输入框（原消息留在 transcript 里标记为「已编辑」），改完 `Enter` 重发。
- `/copy last|id|all` 保持现状（已有）。

**执行步骤**：
1. `state/mod.rs`：`last_user_prompt() -> Option<usize>`（transcript 里最后一个 `LineKind::User` 的下标）。
2. `/retry`：取出文本 → 走与手敲回车**同一条** `start_turn`（这样「回显 + running + 队列语义」不分叉）；`busy()` 时按排队语义处理（不另写一套）。
3. `Ctrl+E` / `/edit`：取出文本写回 `input` + 光标置尾，并把该行 kind 改为 `LineKind::UserEdited`（`line.rs` 新变体，渲染时尾部加 `(已编辑)`）；**不删除**历史行（诚实：用户要看得见自己改过什么）。
4. `busy()` 时两条命令都拒绝并提示（与 `/new` `/model` 同一道忙闸）。
5. `plain.rs`：`/retry` 同样支持（顺序模式也有「重发上一条」的需求）；`/edit` 打印「本模式请直接重新输入」。
6. 补测试：`/retry` 复用 `start_turn`（不新增 running 状态分支）、`busy` 时拒绝、`/edit` 回填内容与光标、`(已编辑)` 标记只影响渲染。

**验收**：
- 连问两轮后 `/retry` → 第三轮用同一句 prompt 再跑一次。
- `Ctrl+E` 改一个字后回车 → 新消息发出，旧消息仍在且标 `(已编辑)`。

**落点**：`tui/state/{mod,key}.rs`、`tui/state/line.rs`、`tui/view/rows.rs`、`tui/commands.rs`、`tui/plain.rs`。

**依赖/并行**：依赖 T3。与 PG 并行（都在 `commands.rs`，需串行或同 owner）。

---

### W4-PI：主题可选 + 帮助浮层

> **落地状态（2026-12）**：✅ 已交（偏差见 §0.1 的 ⑦⑧⑨、细节见 `docs/agents/07-pitfalls-cli.md` §11.107）：
> `/theme` 面板与直切、外置 palette 进列表、`F1` 只读浮层都可用；`/help` 仍打文本（不改为浮层），
> 键位覆盖表（`cli-keybinds.json`）已在技术侧 T8 步骤 5 补齐（`tui/keybinds.rs`）：`F1` 浮层按实际键位显示，`/help` 文本仍写默认值。

**目标**：好看一点，且「键位不用背」。

**用户可见变化**：
- `/theme` 列出现有主题；`/theme dark|light|mono` 直接切；`/theme list` 打开面板（复用 `PanelList`）。
- `VIRLEN_CLI_THEME` 仍生效（优先级：命令行参数 > 环境变量 > 配置 > 默认 dark）。
- `F1` 打开帮助浮层：分「对话 / 输入 / 面板 / 鼠标」四组，列出键位与一句话说明；`/help` 也打开浮层，`/help text` 仍打印纯文本清单（给 `--no-tui` 与截图用）。
- 外部 palette 文件（技术侧 T8 定义的格式）：`~/.virlen/cli-theme.json` 存在时自动出现在 `/theme` 列表末尾。

**执行步骤**：
1. 等 W4 技术侧先冻结 palette JSON schema（技术文档 §5 contract-v4），再按它实现 `state` 侧的主题列表下发（`UiEvent::Themes(Vec<ThemeChoice>)`，由 `app` 读文件——状态机不碰 IO）。
2. `commands.rs` 加 `Slash::Theme(ThemeArg)`；`state` 侧解析 `dark|light|mono|list`。
3. 主题切换 = 改 `theme::theme()` 的 `OnceLock` 之外的一层「当前主题」原子（技术侧 T8 会把 `theme()` 改成可切换；本步只消费）。切换后 `touch()` 强制整帧重绘。
4. `/theme` 面板：候选 = 内置 3 套 + 外置 palette 文件名；`Enter` 应用并回显「→ 主题: xxx」。
5. `view/help.rs`（新）：静态四组键位表（数据来自 `commands.rs` 的一张常量表，**与 §4 键位总表同源**）；浮层复用 `dialog.rs` 的居中样式；`Esc` 关闭。
6. 补测试：`/theme` 参数解析、外置 palette 出现在列表、帮助浮层的分组渲染行数、`--no-tui` 下 `/theme` 打印当前主题名。

**验收**：
- `/theme light` 后整屏配色切换且面板/输入块/消息块都跟着变（不是只变正文）。
- `F1` 一次看到所有键位（含新增的 `Ctrl+O/T/F/E`）。
- 放一个自定义 palette 文件 → `/theme` 列表里出现并可应用。

**落点**：`tui/commands.rs`、`tui/view/help.rs`（新）、`tui/view/dialog.rs`、`tui/state/mod.rs`、`tui/theme.rs`（仅消费技术侧改动）。

**依赖/并行**：依赖 T8（可切换主题 + palette 格式）。与技术侧 W4 并行需要**格式先冻结**（见技术文档 §6 的 W4 门禁）。

---

### W5-PJ：注意力提示（回合结束 / 需要授权）

**目标**：切到别的窗口时，也知道这里等你。

**用户可见变化**：
- 回合结束（成功/失败）：终端标题变成 `✔ virlen · 完成 (12.3s)`，并响一声 BEL（可 `/bell off` 关闭）。
- 出现授权面板：标题变成 `⚠ virlen · 等待授权`，BEL 两短声。
- 用户在 TUI 前台时（`terminal focus` 可用时）只改标题不响铃——`focus` 事件在部分终端缺失，**取不到就当不在前台**（宁可多响一声，不要漏掉等待）。

**执行步骤**：
1. `state/mod.rs`：`notice_bell: bool`（默认 true）、`pending_bell: Option<(u8, Instant)>`；`RunFinished` / `Interaction` 出现时置位。
2. `state/key.rs` 与 `tick`：把「要响铃」翻译成 `UiState::take_bell() -> Option<u8>`，TUI 线程取走后写 `\x07`（与 OSC52 同一条「状态机不碰 IO」的约定：状态机只置位，`term.rs` 写）。
3. `term.rs`：新增 `set_title(&str)`（`\x1b]0;…\x07`）与 `bell(n)`；都在 TUI 线程调用，退出时恢复原标题（`restore()` 里写回进入前的标题——**必须**，否则用户终端标题永久被改）。
4. `view/mod.rs`：footer 右侧已有状态，不重复显示；标题只在外层窗口看不到时才有价值，因此**不进帧**。
5. `/bell on|off` 命令（`commands.rs`）；`/settings` 不新增键（避免与桌面端配置表膨胀）。
6. 补测试：状态机置位/取走、`/bell off` 后不置位、退出恢复标题（纯函数：`restore_title_sequence()` 断言字符串）。

**验收**：
- 把终端最小化跑一轮 → 标题与提示音出现，复位窗口后标题仍是会话标题。
- 授权面板出现时标题变 `⚠`；回答后恢复。
- `/bell off` 后不再响铃（标题仍变）。

**落点**：`tui/state/{mod,key}.rs`、`tui/term.rs`、`tui/commands.rs`。

**依赖/并行**：无。与 PK 并行。

**落地口径（复核，2026-12-06）**：
* **`term.rs` 三个新 API**：`set_title(&str)`（写 `\x1b]0;…\x07`，`TMUX` 下用已有的 `wrap_tmux` 包一层，与 OSC52 同一套判断）；`bell(n: u8)`；纯函数 `title_sequence(text) -> String` / `restore_title_sequence() -> String`（只断言字符串，不碰终端）。
* **进入前标题必须存**：`Tui::enter()` 把「进入前标题」放进一个进程级 `OnceLock<String>` —— `install_panic_hook` 拿不到 `self`，却同样要恢复。Windows 无法查询当前标题 → 退化为写回 `virlen-cli`；这条退化要写进 `/help` 与文档，否则用户会以为「标题永久变成 virlen 了」。
* 状态机只加两个位：`overlays.notice_bell: bool`（`/bell` 改它，**不落库**，跨进程默认开）与 `pending_bell: u8`；`UiState::take_bell()` 取走 → `term::bell(n)`。与 `take_clipboard()` 同一形态（状态机不碰 IO）。
* 「是否在前台」：crossterm 的 focus 事件在 conhost / 部分终端**根本不来**，取不到就当不在前台（宁可多响一声，不要漏掉「等你授权」）。
* `plain` 模式：没有标题与铃声 → `/bell` 走 `SlashRoute::Ui`，打印 `本模式不支持 /bell（需要 TUI）`。
* **验收降级说明**：OSC 标题与 BEL 都有终端不理它（VS Code 集成终端忽略标题、旧版 conhost 静音 BEL），所以验收只钉「序列发对了 + 退出恢复」（纯函数单测 + 真机手验各一次），**不**把「听到声音 / 看到标题」写成硬指标。

---

### W5-PK：会话管理命令

**目标**：不用切到桌面端也能收拾会话。

**用户可见变化**：
- `/rename <标题>`：改当前会话标题（写库，桌面端同步可见）。
- `/export [md|json] [<路径>]`：导出当前会话到文件（默认 `./virlen-<id>-<date>.md`）。
- `/delete`：删除当前会话（**必须二次确认**：再输一次 `/delete confirm`；删除后回到首页）；会话行数上限与安全口径见下。

**执行步骤**：
1. `commands.rs`：三个新命令（参数解析 + 补全表条目 + `/help` 文案）。
2. `session_rt`：如果 `rename` / `delete` / `export` 已有实现就复用（`list-session` 侧可能已有 rename/delete），否则新增三个薄函数（**业务在 `session_rt`，不在 `app`**，与既有分层一致）。
3. `state`：`/delete` 的二次确认做成状态机标志 `delete_armed: bool`（不弹面板：一条命令两段式最省事，且 `--no-tui` 同语义），回车后第一次只提示「再输入 `/delete confirm`」。
4. `app.rs`：`Slash::Rename/Export/Delete` 三个分支；成功后 `push_session()` 刷新 header，`/delete` 成功后走与新会话同一条 `activate(None)` 并清空 transcript。
5. `plain.rs`：三条都在顺序模式可用（都是纯文本输出）。
6. 补测试：`/delete` 未确认不删、确认后回首页、`/rename` 后 header 立即更新、`/export` 写出的文件内容含用户与助手正文（工具行可省略）、非法路径报错不崩。

**验收**：
- `/rename 重构 TUI 布局` → header 与侧边栏同时更新。
- `/export md` 在仓库根生成 md 文件，内容可读（`## 你` / `## AI` 分段）。
- `/delete` → 提示 → `/delete confirm` → 回到首页，库里该会话消失。

**落点**：`tui/commands.rs`、`tui/app/ops.rs`（T2 已落地：业务在 `ops.rs`、分派在 `app/commands.rs`、线程编排在 `app/mod.rs`）、`session_rt/*`（薄函数）、`tui/plain.rs`。

**依赖/并行**：依赖技术侧 T2（`app` 拆分：业务落 `app/ops.rs`，减少冲突）。

**落地口径（复核，2026-12-06）**：
* **能力核对（先查后写）**：`SessionRepo::delete_session` **已有**（`virlen-core/src/session_db/repo.rs`）；**没有** rename / export。`rename` = `get_session` → 改 `title` → `upsert_session`（`upsert` 是整行覆盖，**必须先读再改**，否则会用空 Session 把标题之外的东西写没）；`export` 在 CLI 侧（`get_messages` → 渲染），**不进 core**。
* `/export` 的正文口径复用 `transcript.text()`（`/copy all` 那一份：用户 / 助手正文原样、工具压一行摘要）；`json` 档导出 `messages` 原样（含 `uiData`），便于二次处理。
* `/delete` 二次确认：`overlays.delete_armed: Option<i64>`（时间戳，5s 过期，与 Esc 双击同一个手感），确认串固定 `/delete confirm`；删除成功后走与新会话同一条 `activate(None)` + 清空 transcript，状态行的会话名跟着回「新会话」。
* **忙闸（拍板）**：`/rename` `/delete` 在 `busy()` 时拒绝；**`/export` 放行**（只读，不改会话状态，也不必等回合结束）。
* `/rename` 后三处刷新：header（重发 `SessionChanged`）、侧边栏（重拉 `SessionList`）；桌面端不用通知（同一个库，切过去自然读到）。
* 默认文件名 `virlen-<id 前 8>-<yyyyMMdd-HHmm>.md`；父目录不存在就报错（不替用户建树，与 `memory export` 同口径）。
* `plain` 模式：三条都可用（纯文本输出），`/delete` 同样两段式。

---

## 6. 新增文案清单（中文硬编码，实现时照抄）

| 位置 | 文案 |
|---|---|
| 工具结果行（可展开时） | `… (Ctrl+O 展开)` |
| 工具块展开尾部 | `… 共 N 行，已显示前 M 行（Ctrl+O 收起）` |
| diff 头 | `── {path}:{line} ──` |
| diff 截断 | `… 还有 N 行未显示（Ctrl+O 收起）` |
| thinking 折叠行 | `▸ 思考（{n} 字）` / `▾ 思考（{n} 字）` |
| `/think` 回显 | `→ 思考过程: 显示 / 隐藏` |
| 搜索行 | `⌕ {query}  ({i}/{n})`；空命中 `⌕ {query}  (0/0)` |
| Esc 待确认 | `⏸ 再按一次 Esc 取消回合` |
| 队列面板标题 | `排队中的提问（Enter 取回输入框）` |
| 队列面板回显 | `→ 已取回第 {i} 条排队提问` |
| `/queue` 空 | `队列是空的` |
| `/retry` 忙 | `忙时不能重发（等当前回合结束）` |
| `/edit` 回显 | `→ 已取回上一条提问，改完回车发送` |
| 已编辑标记 | `(已编辑)` |
| `/theme` 回显 | `→ 主题: {name}` / `未知主题: {name}（可用: dark / light / mono）` |
| 帮助浮层标题 | `键位（F1 关闭）` |
| `/bell` 回显 | `→ 提示音: 开 / 关` |
| `/rename` 回显 | `→ 会话已重命名: {title}` |
| `/export` 回显 | `→ 已导出到 {path}` |
| `/delete` 两段式 | `⚠ 这会删除当前会话及其全部消息。再输入 /delete confirm 确认` / `→ 会话已删除` |
| `--no-tui` 不支持项 | `本模式不支持 {cmd}（需要 TUI）` |

---

## 7. 验收清单（每个 Wave 结束跑一遍）

> 前置：`cd src-tauri; cargo test -p virlen-cli --lib` 全绿；`cargo clippy --workspace --all-targets -- -D warnings` 零告警。

| # | 场景 | 期望 | Wave |
|---|---|---|---|
| 1 | 跑一个长输出命令（`cargo test`） | 结果可展开看全文；折叠态高度不回跳 | W1 |
| 2 | 输入 200 字后撤销 10 次 | 逐段退回，不丢草稿；提交后撤销不影响已提交内容 | W1 |
| 3 | 20s+ 回合中按一次 Esc | 回合继续 + footer 提示；两次则停止 | W1 |
| 4 | Agent 改一个文件 | 工具行有 `±N`，展开是红绿 diff；重开会话仍是 diff | W2 |
| 5 | 会 thinking 的模型跑一轮 | 折叠行 + 展开可读 + `/think off` 生效 | W2 |
| 6 | 200 行会话中 `/find` | 高亮 + Enter 逐条跳；Esc 回原位 | W2 |
| 7 | 回合中排队 3 句 | footer 计数可点，删一条回填输入框 | W3 |
| 8 | `/retry` / `Ctrl+E` | 重发、编辑重发；旧消息标 `(已编辑)` | W3 |
| 9 | `/theme light` + `F1` | 整屏换色；帮助浮层列出全部键位 | W4 |
| 10 | 最小化终端跑一轮 | 标题变化 + 提示音；恢复后标题复原 | W5 |
| 11 | `/rename` `/export` `/delete` | 三项都成功；`/delete` 需二次确认 | W5 |
| 12 | **回归**：`--no-tui` 全流程 | 所有新命令有明确行为（可用或明确不支持） | 全程 |
| 13 | **回归**：80 列窄终端 | 所有新块不越界、不串行（`view/tests.rs` 的宽度断言必须覆盖新块） | 全程 |
| 14 | **回归**：拖选复制 | 新增块（diff / thinking / 搜索高亮）不破坏选区与复制 | 全程 |

---

## 8. 本方案不做（后续另立文档）

| 不做 | 原因 | 后续入口 |
|---|---|---|
| **多会话并行（tabs / 后台会话）** | 需要 `session_rt` 支持多 runtime 与引擎生命周期隔离（现在有「忙闸」正是因为没有隔离），属架构级改动 | 技术文档 §2 的 T10（**仅登记评估，不排期**） |
| **附件与图片预览** | 需要协议层先支持图片 part 的 TUI 呈现；oc 走 `image_preview` + attach，我们的引擎已能存图片但 TUI 无渲染路径 | 需先做「协议 → TUI」的图片 part 设计 |
| **插件化 / 命令面板** | 我们无 JS 运行时（CLI 明确拒绝 JS 桥），插件体系在 CLI 侧没有落地基础 | 若将来做，只有 Rust 原生扩展一种形态 |
| **i18n（英文 UI）** | CLI 目前全中文；引入 i18n 会牵动全部既有文案与测试断言 | 独立任务，不建议夹在功能里 |
| **鼠标悬停 tooltip / 动画** | ratatui 即时模式下成本高、收益低；先用「一行提示」过渡 | —— |

---

## 9. 与《技术优化》的边界与合并顺序

### 9.1 文件所有权（并行执行时**唯一**的冲突来源）

| 归属 | 可写文件 |
|---|---|
| **产品侧（本文档）** | `tui/view/{rows,diff,thinking,find,help,prompt,dialog,completion,draw,text,markdown,home,sidebar,mod}.rs`、`tui/state/{event,key,line,find,tool_block}.rs`、`tui/input.rs`、`tui/commands.rs`* |
| **技术侧（技术文档）** | `tui/state/{mod,panel}.rs` + 拆分出的 `state/{transcript,editor,viewport,overlays}.rs`、`tui/app/{mod,ops,commands}.rs`（原 `tui/app.rs`）、`tui/sink.rs`、`tui/sink/map.rs`（新）、`tui/plain.rs`、`tui/term.rs`、`tui/theme.rs`、`tui/view/testkit.rs`（新）、`tui/tests.rs` |
| **共享只读（谁都不改）** | `session_rt/*`、`run/*`、`virlen-core/*` |

\* `tui/commands.rs` 两侧都要加命令 → **约定：产品侧只在「命令表 + 解析」两处追加**（`Slash` 变体 + `Completion` 条目 + `parse_slash` 分支），技术侧只改「输出模型」（`SlashRoute`）。同一个 Wave 内不交叉。

> 现状（2026-12-06）：上表里「拆分出的文件」已经落地（`state/{transcript,editor,viewport,overlays}.rs`、`app/{mod,ops,commands}.rs`），产品侧新增模块 `state/{thinking,find,tool_block}.rs`、`view/{diff,help}.rs`、`src/diff.rs` 也已存在。剩下的一律按职责列判断归属，不再按旧文件名。

**枚举面例外（重要）**：`Key` / `ClickTarget` / `LineKind` / `PickerPurpose` 在 `state/mod.rs` 顶部，属于技术侧文件；本方案需要的全部新变体由**技术侧在 W0 一次冻完**（清单见技术文档 §4.1b contract-v1 附）。W0 之后产品侧**只在自己的文件里补 `match` 分支**，不再动枚举定义——这是两队能真正并行而不天天解冲突的关键。

**写权转移**：`tui/state/mod.rs` 在 W1 合入后转为「谁加功能谁改，但先在本表登记」；W0–W1 期间它只归技术侧。

### 9.2 Wave 门禁（两边一起看）

| Wave | 门禁（两人都通过才进下一波） |
|---|---|
| W0 | 技术侧交付 `contract-v1`（`OutLine.body/collapsed`、`UiEvent::ReasoningDelta`、`ToolDone.body/diff`）并合入主干；本文档 §4/§6 定稿 |
| W1 | 步骤内验收全过；`state/mod.rs`（或拆分后文件）**只有技术侧**在改；产品侧新增逻辑全在新文件里 |
| W2 | `rows.rs` 同一时刻只有一人改（建议 PD→PE 串行）；**T6 与 PF 的顺序本轮被反过来**（PF 先合）—— T6 合入时补「裁剪后重算命中」即可，不需要回退 PF |
| W3 | T3（`SlashOutcome`）已合；产品侧新命令必须两侧都有行为 |
| W4 | palette / keymap 格式先冻结（技术侧 T8 第一步产出 schema 文档段落），产品侧再动 UI |
| W5 | 无共享文件；完全并行 |

### 9.3 冲突处置

- 出现**同一文件双改**：以「先合者为准」，后合者 rebase 并重跑该 Wave 验收清单（不允许静默覆盖对方新增的测试）。
- 出现**语义冲突**（例如 PE 的 thinking 块与 T6 的滚动锚定对「行高」口径不一致）：以 `RowsCache` 的视觉行口径为**唯一裁判**，两边都不得自行加第二套行数计算。
