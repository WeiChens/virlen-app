# 常见坑 · CLI / TUI / 提示词 / 配置向导（§11.14–§11.27 · §11.90–§11.93）

> 本册是 [`docs/AGENTS.md`](../AGENTS.md) 的分册：**原 §号保持不变**（源码注释与文档里的 §-引用照旧有效）。总入口 / 铁律 / 安全红线见 [`../AGENTS.md`](../AGENTS.md)。

**11.14 workspace 拆包（`virlen-app` / `virlen-core` / `virlen-cli`）后的四条硬约束**
1. **`cargo test` 必须 `--workspace`** —— 裸跑只跑当前 package，core / cli 的用例**静默不跑**（同一坑也适用于 `cargo check` / `build`，但那里是「想要的」：Tauri CLI 就靠默认目标）。
2. **`virlen-core` 不得出现 `tauri::`** —— `#[tauri::command]` 一律放 `virlen-app/src/commands/`；宿主差异走 `HostEnv` / `EventSink` / `TelemetrySink` 注入；测试 fixture 与资源根用 `CARGO_MANIFEST_DIR` + 多一级 `..`。
3. **CLI 的 bin 目标不能加 `windows_subsystem = "windows"`**（它要 stdout / stderr）；**CLI 逻辑一律放 lib** —— bin 目标不被单测引用，写在 bin 里就测不到。
4. **命令入口不得回到 core** —— core 为 CLI 新开的 `pub` 出口只有 `security::{parse_rules, SandboxIgnoreRule, load_sandbox_ignore_rules}`（其余仍 `pub(crate)`）；搬 `pub(crate)` 项目出 crate 会立刻编译不过，这是有意的护栏。
自检：`cargo tree -p virlen-cli` 不含 tauri / wry / tao（实测 CLI 少 94 个依赖 crate，但二进制只小约 5% —— linker 本来就会死代码消除）；`[package] default-run = "virlen-app"` 是防御性声明（缺它曾报 `failed to find main binary`）。

**11.15 headless CLI `run` 的四条边界（都是有意设计，不是缺陷）**
1. **无前端 = 无 JS 桥** —— 39 个工具全部原生，但 `security` **必须**下发 `Some(..)`（`tool_executor` 靠它决定原生 or 走桥，缺了会去等一个不存在的 JS 宿主而**永久挂起**）；`BridgedProvider`（Gemini 等）在**装配阶段**直接报错。
2. **交互一律 fail-closed** —— `run.rs::ask_user` 只在 stdin 是 TTY 时提示并读一行（`y`/`yes` 放行），否则回 `{__kind:"cancelled"}`（一行命令都不跑）。⚠️ **只重定向 stdout/stderr 时 stdin 仍是终端** → 会按交互模式等输入（看着像卡住）——要么连 stdin 一起重定向，要么把权限改成 allow/deny。
3. **桌面端存 localStorage 的白/黑名单、跳过目录 CLI 读不到**（按空处理）—— 路径安全只由「工作目录 + 沙盒 + 权限三态」兜底；反过来 `permissions` / `sandboxMode` / `sandboxIgnoreRules` 都在 `app_settings`，CLI 与桌面端天然一致。
4. **会话的工作目录创建后不可变更** —— 续跑只认会话记录，`--workspace` 与之不同直接报错；记录为空才按 `--workspace` → `defaultWorkspace` → cwd 回退，且**不写回会话**（`resources.rs::resolve_workspace`，纯函数有单测）。⚠️ 它同时决定工具 cwd / 沙箱可写根 / 提示词里的工作目录 / `AGENTS.md` 注入点 —— 曾经取 cwd 并写回会话 = 模型在另一个项目里读写（真实 bug；「同一目录的两种写法」判定见 §11.31）。

**11.16 配置下沉进度：localStorage 里还剩哪些「业务数据」** —— CLI / headless 的能力天花板就在这张名单上。
已在 `app_settings`（GUI 与 CLI 共用）：`settings` 全量、`sandboxIgnoreRules`、`searchProviders` / `defaultSearchProviderId`、`agents`。
仍在 localStorage：`virlen-security` 的 `whitelist` / `blacklist` / `skipEachDirs`（路径安全少一半，见 §11.15 第 3 条）；`virlen-skills` 的**启用状态**（技能目录固定为 `<data_dir>/skills`、CLI 自行推导 → `list_skills` 可用，但不知道桌面端勾了哪些）；UI 偏好 / 埋点缓冲 / 更新偏好（无需下沉）。
判断标准一句：**headless 侧的功能要不要它** —— 要就照 `securityRepo` / `agentRepo` 的模板下沉（表为权威 + 内存快照 + 首启迁移 + debounce 落库 + 退出前 flush）。

**11.17 CLI 交互式 TUI（`virlen-cli chat`）** —— 形态：**备用屏（alt-screen）全屏**（2026-12 重构，观感对齐 opencode：header / 可滚动消息区 / 底部输入块 / 居中浮层）；Windows「改窗口尺寸 → `os error 233`」硬坑、必须内建的四条措施、线程模型、与 `run` 共用 `session_rt` 都没变。此处只留必读口径：
- 分工：`tui/view/`（`mod` 布局与首页分支 + `home` 无会话首页 + `completion` 命令补全浮层 + `markdown` 正文 + `rows` 消息行 + `prompt` 输入块 + `dialog` 浮层 + `draw`/`text` 绘制原语）· `theme.rs`（**唯一颜色来源**）· `commands.rs`（斜杠命令解析 + 补全候选表）· `state/`（纯状态机：内容 / 按键 / 事件）· `term.rs`（终端接管与降级）· `app.rs`（线程编排）。
- 降级三条触发（stdout / stdin 非终端、连续失败 5 s、`--no-tui`）→ 复用 `run::CliEventSink` 的文本渲染，**不写第二份**。
- ⚠️ 形态代价（如实标注）：备用屏退出后终端里**不留正文**（内容全在 `UiState::transcript`，滚动是 `state.scroll`「距底行数」，由 `view` 自己算）；要留记录请用 `--no-tui` 或 `run`。**内联视口时代的「固化 / 分块 / 视口高度写死」整套机制已删除**（`term::commit` / `insert_before` / `strip_wide_continuations`）。
- 配色：`VIRLEN_CLI_THEME=dark|light|mono`（默认 dark，真彩 RGB 取自桌面端品牌色 `#4f46e5` 的暗色档 `#6f67ea`）；`NO_COLOR` 等同 `mono`。
- ⚠️ 未实测：降级第②条（需人为造终端故障）、macOS / Linux 冒烟、「在桌面端自带终端里跑 `chat`」的双层 PTY；**真机观感（真彩 / 中文 / Shift+Enter）待人工复验**。
- 验证时**不要用 `… 2>&1 | Out-String` 之类的管道包装**（stdout 变管道 → 直接走顺序输出模式，界面「看不见」，曾被误判为环境不支持）。

**11.18 大文件怎么拆（CLI / core 瘦身口径）** —— 口径 = **目录模块 + 测试外移 + 纯搬运**：`foo.rs` → `foo/{mod.rs,<职责>.rs,tests.rs}`，`mod.rs` 只放本模块公共词汇（类型 / 入口 / 命令解析），必要时 `pub(crate) use self::<sub>::*;` 再导出 → **搬了文件，没搬调用点**（`crate::foo::X` 一行都不用改）。`tests.rs` 用 `#[cfg(test)] mod tests;`，测试段整体回退 4 空格，**绝不逐条改测试**；一次只动一个文件，搬完立刻跑门禁（`cargo test --workspace` + `cargo check -p <pkg> --all-targets`）。
- ⚠️ 三个搬运陷阱：① `impl Foo { … }` 是整块，切到多文件要各自补 `impl Foo {` 与 `}`（跨文件 `impl` 合法，**子模块能访问父模块私有字段**，不必放宽字段）；② 多行 `use x::{ … }` 必须整块搬；③ 文件以 `}}` 收尾时外移测试要**少留一个 `}`**。
- **代价（如实标注）**：跨文件使用的东西必须放宽可见性（本次 `pub(crate)` 放宽了 `session_rt::Resources` / `list::AgentLite` 字段、`rag::vector_store::IndexState`、`tui::state::UiState` 的私有方法等）—— 不是设计变差，是把「文件内私有」换成显式 `pub(crate)`。
- 本轮范围与行数对照、代价清单见 `docs/cli-tui-plan.md` §7.3；**还没拆的**：`agent/llm_round.rs` 705、`execute/common/runner/tests.rs` 688、`rag/embedding.rs` 649、`agent/tool_executor.rs` 551、`agent/bridge.rs` 531、`rag/rag_service.rs` 502、`execute_command/tests.rs` 794。

**11.19 conhost 屏底行：光标压在状态行上、输入覆盖状态行（已修）** —— 写到某行**最后一格**会让 conhost 留下「待换行」，在屏底兑现即**整屏上滚一行**（ratatui / crossterm 不知道）→ 正文比模型偏上一行、**光标仍按模型落位**。结论：**任何一行都不能碰到屏的最后一格**。改成备用屏后这条**仍然成立**（屏底是 footer 行），做法：整帧右留 `RIGHT_MARGIN = 2` 列一个格子都不画（`view/tests.rs::nothing_is_drawn_in_the_right_margin` 逐格断言）。
- 歧义宽度字符（`·` / `—` / `▀` / `…`）在 CJK 字体下由终端按 2 列推进、ratatui 按 1 列 ⇒ **撑满宽度的行最多只能有 1 个**（就是左侧品牌竖条 `▌`），多出的 1 列正好落在保留区里；**分隔符一律 ASCII `|`**，省略号用 ASCII `...`（`view/text.rs::truncate`）。用例 `padded_rows_allow_at_most_one_ambiguous_width_char`。
- ⚠️ **剩余风险**：正文（用户 / 助手自由文本）含歧义宽度字符仍可能轻微错位 —— 只有 `RIGHT_MARGIN` 那 2 列在兜；**未做人眼观感确认**。

**11.20 固化正文中文「每字一个空格」（已随形态变更消失）** —— 那是内联视口固化（`insert_before` → `draw_lines` 逐 cell 输出、不跳宽字符 continuation cell）专属的上游 bug，修法曾是 `tui/term.rs::strip_wide_continuations`（`set_symbol("")`，`reset()` 会退回 `" "`）。备用屏全屏后走的是 ratatui 常规 diff，**该函数与整条固化链已删除**。

**11.21 中文「残影」（一行变短后多出的汉字不消失，已修）** —— `ratatui-core` 的 diff 在「宽字符被窄字符替换」时**不重发第 2 列**（注释假设终端自己处理 —— conhost 不成立）。修法：整帧标 `CellDiffOption::AlwaysUpdate`（每帧完整重画；⚠️ **只标 `[0, 宽 - RIGHT_MARGIN)` 列**，右侧保留列画了就触发 §11.19 的上滚）。显式选择面板的分隔符也从 `·` 改成 ASCII `|`。同为**绕过**上游 bug。

**11.22 工具调用处的「正文重复 / 时序错乱」（已修）** —— 引擎事件顺序：正文增量 → `tool_call` → **收尾帧**（`finalize_assistant_message`，在**工具执行之前**）→ 交互 → `tool_result_created` → 下一轮（**新** `messageId`）。UI 侧根因：旧状态机只记「当前块」而 `ToolStart` 把它置 `None` → 收尾帧被当成新消息又插一块（正文重复）、下一轮增量续写同一块（时序错乱）—— **一个 bug，两个症状**。修法：正文块**按 `messageId` 认**（`assistant_blocks` / `assistant_idx`），增量来源改用 `assistant_message_updated.patch.contentDelta`（**与 `stream_event` 同取会双份正文**）。见 §3.8。

**11.23 续连体验（已落地）** —— 退出打印**完整** session id 与 `virlen-cli chat --session <id>`（header 只显示模型 / 工作目录 / 上下文占用，**不放 id** —— 截断的 id 不足以续连）；重连先预览**最近 5 条**（`tui/history.rs`，TUI 与顺序输出共用同一份纯函数，TUI 侧标成 `LineKind::History` 渲染为暗色回看）。

**11.24 评审后的四项修复（`6beb531..f6c0681`）**
- **① 授权面板 fail-open（安全红线）** —— 旧实现把**空白输入**当「允许」，且交互期间按键全落到交互上 → 误触 Enter 即**批准危险命令**。改成**显式二选一** `ConfirmChoice { Deny, Allow }`（默认 `Deny`，`Interaction::new()` 唯一构造入口）：←/↑ 拒绝、→/↓ 允许、Enter 确认高亮项、Esc/Ctrl+C 拒绝，**普通字符（含 `y`/`n`/Backspace）一律不参与**；面板不调 `set_cursor_position`。**交互一律 fail-closed**；见 §3.10。
- **② core 的 `println!` 污染 CLI stdout** —— `vision/mod.rs` 的 7 处 `println!` 会插进 `run --json` 的 JSON Lines → 全改 `eprintln!`，模块头写明「进度日志一律走 stderr」。
- **③ 两条渲染路径的事件配对是隐式契约** —— `run/render.rs` 取 `stream_event.delta`、`tui/sink.rs` 取 `assistant_message_updated.patch.contentDelta`（故意忽略前者以免正文双份），两者都由 `llm_round.rs::flush_stream_state` 成对发出却**没有东西钉住** → 只发一个会让那一侧**静默丢正文**。修法：该函数文档写明 + 回归 `delta_patch_and_stream_event_are_emitted_in_pairs`。
- **④ GUI 壳残留 23 项死依赖** —— `virlen-app/Cargo.toml` 声明了 `rusqlite` / `quickjs_runtime` / `reqwest` 等零使用依赖：**同一 crate 被两个成员声明时特性相加**，任一处改动会**静默**改变另一处构建。已整批删除。
- **仍未闭环**：§11.23 的 TUI 续连预览需真终端复验；`list/group.rs` 与桌面端侧边栏的分组口径差异（Workspace 组名 GUI 取 basename / CLI 用全路径；排序 `localeCompare('zh-CN')` vs 码点序）**本次未动**。

**11.90 TUI 重做：内联视口 → 备用屏全屏（观感对齐 opencode）** —— 动因：「界面太丑」。参考实现是 `@opencode/cli`（TUI 在 `packages/tui/src`，SolidJS + opentui），抄的是**视觉语言**而不是代码：用户消息 = 左侧品牌竖条 + 略亮面板（无 `>` 前缀）· 输入块 = 同款竖条 + 元信息行（`virlen | 模型` / 右侧用量）· 助手正文 = 缩进 3 列的 markdown-lite（标题 / 列表 / 引用 / 代码块带语言标签 + 底色）· 工具行 = 缩进 3 列 + 2 列图标位（`⠋` 运行中 / `✓` / `✗`）+ 暗色入参 · 结果 `⎿ 预览 · ok · 1.2k 字符` · 浮层居中圆角。
- **结构**：`view.rs` → `view/{mod,rows,markdown,prompt,dialog,draw,text,tests}.rs`；新增 `theme.rs`（颜色唯一来源，`VIRLEN_CLI_THEME` 三档）；`state` 里 `inflight` → `transcript`（**累积**，不再固化）+ `scroll`（距底行数）+ 多行输入（`Key::Newline`，Shift/Alt+Enter）+ `tool_rows`（工具结束**原地**翻状态）。
- **删除**：`term::commit` / `insert_before` / `chunk` / `out_lines_height` / `strip_wide_continuations`、`UiState::take_commit` / `commit_pending` —— 备用屏没有终端原生滚动区。（`history_preview` 仍与 `plain` 共用。）
- **新增的坑（已内建对策）**：`Paragraph` **不切** span 里的 `\n` → 每条 `OutLine` 必须自己按行拆（否则 `/help` 整段挤成一行）；代码块 / 面板要**逐视觉行涂满底色**，交给 `Paragraph` 自动换行就只有第一行有底色 ⇒ 自己按显示宽度硬换行（`view/text.rs`）；提交 / 换行要先分清 `Enter` 与 `Shift+Enter`（老 conhost 可能只送 `\r` —— 粘贴里的换行仍能被拆成多行）。
- **代价**：退出后终端不留正文（见 §11.17）；`state` 内存占用有了上限（`TRANSCRIPT_MAX_LINES = 3000`，裁头时**同步左移** `assistant_blocks` / `tool_rows` 的绝对下标，否则正文会长到别的消息里）。

**11.91 无会话首页 + `/` 命令补全（观感继续对齐 opencode）** —— 动因：一打开 `chat` 只有 header + 空消息区，跟 opencode 的首页差得远。参考 `packages/tui/src/routes/home.tsx`（垂直居中：字标 → 空行 → 输入块，底部一行「工作目录 + 快捷键」+ 右下角版本号）、`component/logo.tsx` + `logo.ts`（字形表与 `_ ^ ~` 的阴影手法）、`component/prompt/autocomplete.tsx`（锚在输入块上沿的候选弹层）+ `prompt/display.ts::slashTriggerIndex`（触发语义）。
- **首页判定只认内容**：`UiState::landing()` = `transcript.is_empty()`；首句 / 首条提示一发出去就切回常规布局。⚠️ 为此**删掉启动时那两条提示**（`app.rs`：「已就绪 · 会话 … · 模型 … · 工作目录 …」与「Ctrl+C = 退出」）—— 它们会把首页顶掉，而且信息在 header / 输入块元信息行 / 首页提示行里都有。
- **字标是纯 ASCII**，不是 opencode 那种 `█ ▀ ▄` 方块字：`█`/`▀`/`▄` 全属**歧义宽度**字符（§11.19/§11.21），一屏几百个，CJK 字体下会被推成两倍宽并越界。用例 `wordmark_is_ascii_aligned_and_split_on_a_space` 钉住「纯 ASCII / 每行等宽 / 分界处正好是空格」；窄（< 47 列）或矮（< 16 行）终端**不画字标**，先保住输入块与提示行。
- **补全三条口径**：① 触发照抄 `slashTriggerIndex` —— `/` 必须在行首或空白之后，且到光标之间没有空白（`E:/code/a` 不弹、`/compress ai` 不弹）；② Enter **只在「命令没敲全」时**用于采纳（`commands::is_exact_command`），否则完整命令永远发不出去；③ Esc 只关浮层（`dismissed`，输入一变就复位），不动输入、不退出。
- ⚠️ 浮层**不画边框**：`─ │ ╭ ╮` 也全是歧义宽度字符，一行几十个会把整行推过右边界 —— 改用「面板底色 + 高亮行（`accent_dim` 底 / `mono` 下反显）」；候选行只留左侧那一个 `▌`（与输入块同一条约定）。
- 候选表是**唯一来源**（`commands::COMPLETIONS`：名字 + 别名 + 一句说明，说明里禁止歧义宽度字符，有用例），排序「前缀 > 别名前缀 > 子串 > 子序列」；`/help` 与 `chat --help` 的键位同步更新。
- 用例：`state/tests.rs`（触发 / 过滤 / Tab / 回车两义性 / Esc / 面板压制 / `landing` 判定）、`view/tests.rs`（首页布局与居中、窄终端去字标、首句离开首页、浮层位置与过滤，以及 §11.19/§11.21 三条 conhost 约定在**常规 / 首页 / 浮层**三种屏上各跑一遍）。
- ⚠️ 未实测：真机观感（字标在 CJK 字体下的对齐、`accent_dim` 高亮行的对比度）、macOS / Linux 冒烟。

**11.92 `/sessions` 会话切换 + 输入块顶部内边距** —— 动因：`chat` 只能 `/new`，想回到「上次那个会话」必须退出后 `chat --session <id>`（用户得先记住 36 位 id）；开面板时输入文字紧贴面板上沿，与 opencode 的 `paddingTop={1}` 差一行。落地：
- **切会话只有一个入口** `SessionRuntime::activate`（工作目录 / 权限三态 / 沙盒规则 / 工具定义 / 系统提示词 / Provider·模型全跟着重算）—— `/sessions <id>`、面板选中、`/new` 走的是同一条链。自己拼一条「换个 id」的捷径，得到的就是「跳过去了但工作目录还是上一个的」这类**静默**错误（§11.15 第 4 条）。
- **transcript 整块换掉**：`UiEvent::SessionOpened { history }` → `UiState::reset_transcript`（同时清 `assistant_blocks` / `tool_rows` / `started_tools` / `tool_tail` / `scroll` —— 前三个是指向旧 transcript 的**绝对下标**，§11.28 裁头时踩过同一个洞）。切到没有消息的会话 = 回到首页（`landing()`），与 `/new` 一致。
- **清单由 `app.rs` 读库后下发**（`UiEvent::SessionChoices`）：纯状态机不碰库，才能无终端单测；面板初始高亮**当前会话**；清单为空时**不弹空面板**，直接给一条提示（否则用户只能对着一个必须 Esc 的空白框发呆）。
- **面板复用既有的 `Picker`**（与 `/compress` 同一套键位：↑↓ / Enter / Esc，字母不参与），只多一种 `PickerPurpose` + `PickerAction::SwitchSession(id)`。取消文案随用途走（`PickerPurpose::cancel_line`），否则取消「切会话」会回显「已取消压缩」。
- **顺序输出模式没有面板**：`/sessions` 打印最近 10 条（完整 id + 标题 + 相对时间 + 模型，`*` = 当前），`/sessions <id>` 直接切；选项文本与 TUI 共用 `history::session_summary`（分隔符 ASCII `|`，§11.19），相对时间 `刚从 / N 分钟前 / N 小时前 / N 天前 / 日期`（时钟回拨按「刚刚」，不输出负号）。
- **输入块顶部 1 行内边距**（`prompt::PAD_TOP`，对齐 opencode `component/prompt/index.tsx` 的 `paddingTop={1}`）：那一行带面板底色与左侧竖条，补全浮层仍贴面板上沿长 —— 于是弹层与输入文字之间自然多一段呼吸。块高 = `PAD_TOP + 可见行 + 呼吸 + 元信息 + 底部留白`，`prompt::height` 仍是唯一口径（首页 / 常规布局都从它取，改一处两边同时生效）。
- 用例：`state/tests.rs`（打开面板的时序 / 初始高亮 / 移动与 Esc 文案 / 空清单 / 带 id 直切 / transcript 整块替换 / 切到空会话回首页）、`view/tests.rs`（面板内容与「当前」标记、输入块顶部内边距那一行的底色与竖条）、`tui/tests.rs`（顺序模式的清单与切换、错 id 报错**不退出**）、`history::tests`（相对时间分档、选项文本无歧义宽度字符）、`commands::tests`（`/sessions` 解析、补全表含 `sessions`、`/s` 前缀命中排序）。
- ⚠️ 未实测 / 未做：真机上长标题在面板里的截断观感；**MCP 服务器不会因切会话而重启**（`activate` 只重建资源，不重跑 `start_from_settings` —— 只有进程启动时那一次）；面板只列最近 10 条，更早的要用 `/sessions <id>` 或 `list-session` 找。

**11.93 TUI 第二轮完善：队列输入 / `@` 文件补全 / `/model` 面板 / `/usage` / `/copy` / 跨进程历史 + 两个真缺陷** —— 动因：对着 opencode 的 TUI 能力面逐项对照（见本次调研）。落地项与口径：
- **① Ctrl+C 先清输入框（真缺陷）** —— 旧实现「空闲 + 有草稿」直接 `Quit`：一段长输入被一次手滑蒸发。现按 opencode 的 `prompt.clear` 分流：运行中 = 取消回合；**有草稿 = 清空输入** + 一条提示「再按一次 Ctrl+C 退出」；输入框空了才退出。对应的 `clear_input()` 同时复位光标 / 历史浏览位置 / 草稿 / 补全浮层（只清 `input` 会让光标停在空气中）。
- **② 启用 bracketed paste（真缺陷）** —— `input.rs` 的 `Event::Paste` 分支一直是**死代码**（`term.rs` 从未 `EnableBracketedPaste`）：按 crossterm 语义，粘贴里的 `\r` 会变成 `Key::Enter` → **多行粘贴在第一行就提交**（§11.90 末尾那条「粘贴里的换行仍能被拆成多行」的结论与实现不符）。现进出备用屏时 `Enable/DisableBracketedPaste`（panic 钩子里也恢复），粘贴归一化成纯函数 `input::map_paste`（`\r` 丢掉 / `\n` → `Key::Newline`）并有单测。
- **③ 队列输入（对齐 opencode 的 queued prompts）** —— 旧实现忙时直接拒绕（「输入内容保留，回合结束后可直接回车」）：用户往往正是看着回答时想到了下一句。现回合进行中按回车 = **入队**（`UiState.queued`）+ 回显「（已排队 N 条…）「预览」」+ 清输入框；回合结束（`RunFinished`）后由 **TUI 线程**调 `take_next_queued()` 取一条、走与手敲回车同一条 `start_turn`（用户消息在**真正发送时**才进 transcript，与真实发送顺序一致）。footer 显示「队列 N」。⚠️ **压缩中不排队**（压缩要重建上下文，扫进去的句子也得等压缩结束）——仍然只提示、保留输入。
- **④ `@` 文件补全** —— 触发规则与 `/` 共用 `commands::trigger`（`@` 额外允许查询词里有 `/`：用户在写路径）；候选来自**启动时扫一次**的工程文件索引（`tui/files.rs`：跳过 `.git`/`node_modules`/`target` 等目录与二进制后缀，上限 2 万个 / 12 层，符号链接 `canonicalize` 去重），扫描在 `spawn_blocking` 里做、结果经 `UiEvent::FileIndex` 下发（状态机不读盘）。匹配档位「文件名前缀 > 文件名子串 > 路径子串 > 文件名子序列」，同档短路径在后；**最多 8 条**（`FILE_MATCH_MAX`）。长路径在浮层里**从左边截**（`view/text.rs::truncate_left`，尾部才是文件名）。切会话后重扫（工作目录变了）。
- **⑤ `/model` 改选择面板** —— 旧实现只打印清单让人再敲一遍 id。现 `/model` = 弹面板（候选来自 `Resources::models`，与 `--model` 校验同一份数据，初始高亮当前项），选中 → `Action::SwitchModel` → 与 `/model <id>` 同一条 `switch_model`（校验 → 改内存 → 落库）。⚠️ **忙时拒绝切模型**：本回合的 `send_options` 已拍下旧模型，此时改会让人以为「这句是用新模型跑的」。顺序输出模式仍打印清单（没有面板）。
- **⑥ `/usage`** —— 复用 `usage` 子命令的渲染：把 `render_report` 改成**返回 `String`**（原来是直写 `&mut dyn Write`），CLI 路径 `write!(out,..)` + 费用提示打到 stderr（保住「stdout 只放数据」约定），TUI 路径 `usage::report_for(&db, &opts)` 拿同一段文本进消息区。默认范围 = **本会话**、按 `kind` 分桶；`/usage all` = 全部会话最近 **14 天**按天（真账本按天铺开是几十行，实测 35+ 行 / 几百条流水，会把消息区刷满；要看全量用 `virlen-cli usage`）。认不出的范围不静默退回默认（两个范围差得远）。
- **⑦ `/copy`（OSC52，零依赖）** —— 状态机只把文本放进 `pending_clip`，**TUI 线程**取走后写 `\x1b]52;c;<base64>\x07`（自带 base64；`TMUX` 环境变量存在时包一层 `ESC Ptmux;`）。三种对象：最后一条回复 / 会话 id / 本次全文。没东西可复制时只提示、不塞空串。⚠️ 顺序输出模式**不写剪贴板**（stdout 可能被重定向，转义序列会污染输出），只把会话 id 打出来。
- **⑧ 跨进程输入历史** —— `tui/prompt_history.rs`：一行一条 JSON 字符串（多行 prompt 的 `\n` 被转义，不会串行）+ 上限 50 条 + 相邻去重 + 坏行跳过；路径 = `HostEnv::data_dir()/cli-prompt-history.jsonl`。读在 TUI 线程启动时一次（`seed_history`），写在主循环 `submit()`（每个 `Action::Submit` 一次，队列出队的也算）。
- **候选表放不下就看不见**：命令从 7 条增到 9 条，而浮层 `MAX_ROWS` 原是 7 → `/status` `/usage` 在菜单里**直接消失**（没有「还能滚」的视觉提示）。`MAX_ROWS` 提到 9 并加用例 `view/tests.rs::command_menu_fits_every_command`（`MAX_ROWS ≥ COMPLETIONS.len()`）—— 再加命令就必须同步调大，否则测试红。
- 用例：`state/tests.rs`（Ctrl+C 三义 / 排队与出队顺序 / 压缩中不排队 / `@` 补全与 Tab / 索引未到时安静 / 邮件 `@` 不触发 / `/copy` 三种对象与空内容 / 模型面板与空清单 / `/usage` 三种参数 / `seed_history` 后 ↑ 可达）、`commands::tests`（新命令解析、补全表、`@` 触发器、文件匹配分档）、`view/tests.rs`（菜单含全部命令、`@` 浮层与命令浮层互斥、菜单行数守卫）、`term::tests`（base64 向量、OSC52 序列形状、tmux 包装）、`input::tests`（粘贴不提交）、`prompt_history::tests`（缺文件 / 多行 / 去重 / 上限 / 坏行 / 截断）、`files::tests`（嵌套扫描 / 跳过噪声目录与二进制 / 空树）。
- ⚠️ **未实测**：真机上 OSC52 在各终端的接受度（Windows Terminal 需较新版本）、多行粘贴的实际行为、`/copy` 在 tmux 里的包装效果；`@` 索引在超大仓库里的冷启耗时（20k 上限兜底，但没有计时数据）；macOS / Linux 未冒烟。

**11.25 `assemble.rs` 注释纠错 + 明确写下「CLI 与 GUI 的提示词差异」** —— 原模块头写着「没有生产调用方」，而 CLI 早就是它的生产调用方（会误导读代码的人）；golden 守的是**组装规则**，**守不住「喂进去的片段」**。定论差异：环境信息 GUI 有**每个工具版本**、CLI 只有 `OS` + 架构；**角色 / 身份 / 性格 / 技能 CLI 不注入**（是「没有数据」而非「另一份实现」）。
- ⚠️ **顺带发现的真缺陷（未修，等拍板）**：`resources.rs::read_project_rules` 返回文件原文、直接当 `PromptParts::project_rules` 传入，而该字段契约是「`build_project_rules_prompt` 的产物」→ CLI 会话的模型**看不到**「项目级要求、与通用说明冲突时以它为准」那段说明。修法是**一行**（改调 `build_project_rules_prompt`），因影响模型行为故**未擅自改**。

**11.26 提示词「跨语言文件耦合」解耦** —— 改前 `virlen-core` 用 `include_str!("../../../../../src/domain/agent/prompts/*.md")`（**Rust 的编译依赖前端目录布局**），且 `verify-prompt.md` 两侧**真分叉**（TS 英文 / Rust 中文）。改后**唯一源** = `src-tauri/virlen-core/src/agent/prompts/*.md`（5 份，`include_str!` 就地引用），前端经 `cmd_agent_prompts` + `prompt-source.ts`（浏览器 / vitest 用 `?raw`）取**同一份**；`verify-prompt.md` 以 TS 英文版合并。⚠️ 未水合时**抛错**而不返回空串（空提示词会静默改变模型行为）。**「文本住哪」与「谁来组装」是两件事** —— 组装逻辑未动。

**11.27 CLI 配置向导 `provider` / `agent` + 供应商目录迁入 core** —— 改前只能 `config set providers '[{…完整 JSON…}]'`：**整键覆盖**（漏一个字段就毁掉现有配置）、写错键名**静默无效**（退出码却 0）。前置：模板表 / 推理档位表搬到 `virlen-core/src/agent/provider/provider_catalog.json`（Rust `include_str!` + 前端 `?raw`，**同一份物理文件**）+ 命令 `cmd_provider_catalog`；core 新增 `agent/provider/models.rs`（**不加进 trait**，否则 `BridgedProvider` 也得陪跑）。CLI 新增 `wizard.rs`（问答原语：默认值 / 可重问 / **密文关回显** / 多选；**EOF 一律报错**）、`settings_edit.rs`（数组键按 id 增删改 + **字段级合并** + 回读校验）、`provider.rs` / `agent.rs`（各 10 步向导 + `list` / `test` / `rm`），写入**只动改到的字段**。
- ⚠️ **刻意不做**：`add` / `edit` 不支持命令行开关（脚本逃生口仍是 `config set`）；**stdin 不是终端 → 直接报用法错误（退出码 2）**，绝不半交互挂住。
- **未闭环**：① **不是乐观锁**（桌面端开着时仍可能整组覆盖，回读校验只能把覆盖变成可见错误）；② `config get` 仍**明文输出 `apiKey`**（新命令 `provider list` 已自行打码，无新增泄漏面）；③ 项目规则文件路径校验仍是 TS / Rust **两份**实现（真准入闸在前端）；④ raw-mode 密文输入只能人眼验。详见 `docs/cli-tui-plan.md` §10。
