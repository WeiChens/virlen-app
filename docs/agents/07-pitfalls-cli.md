# 常见坑 · CLI / TUI / 提示词 / 配置向导（§11.14–§11.27 · §11.90–§11.113）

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

**11.94 `/settings`：与桌面端共享的配置在 TUI 里直接改** —— 动因：CLI 读了 9 个 `app_settings` 键，但改一个都得退出、记键名、再 `virlen-cli config set`（写错键名静默无效，§11.27）。落地口径：
- **设置项表只有一份**（`session_rt/settings.rs::SETTINGS`）：键名 = 前端 `SettingsStore` 同名字段（两侧不建映射表，与 `config` 子命令同一条约定），每项带 label / desc / 取值域 / 默认值 / **生效时机**。只收 **CLI 真的会读**的键：`providers` / `agents` / `mcpServers` 这类结构化配置，以及 `memoryEnabled`（桌面端已固定启用）、`aiGenerateTitle` / `contextAutoCompress*`（**CLI 不读**，写了等于没写）**故意不在表里** —— 放进面板会让用户以为改了有用。
- **两级面板复用既有 `Picker`**：一级 = 清单（每行 `名称 = 当前值（默认）`，底部给高亮项的说明 + **键名** + 生效时机）；二级 = 该项的合法取值（Bool 两档 / 枚举 / **数字的预设档位**），当前生效值带「当前」并初始高亮。Esc 在二级是**退回清单**（不写回显 —— 来回按 Esc 不该把消息区刷满），清单再 Esc 才关。
- **数字为什么给预设而不是行输入**：布尔 / 枚举 / 数字**全走同一条「选一个候选」通路**，就不需要第三套输入态（行编辑 + 光标 + 校验 + 错误回显）。要写任意值（如 `contextWindowTokens=123456`）用 `/settings <键> <值>`，那里按 `min..=max` 校验。
- **写库 = 落库 + 就地应用**（`settings::save_setting`）：`app_settings` upsert 之后**必须**同步两处内存 —— `rt.settings`（`/status` / 压缩闸 / 状态行百分比每回合现读它）与 `rt.resources`（`security.sandbox_mode` / `max_tool_rounds` / `max_iterations` / `max_tokens` 是**装配期快照**，每回合 `send_options` 从它取）。只写库的后果是用户看到「已写入」却毫无变化 —— 最坏的情况是以为沙盒关了、实际还开着。`allowEnvPrompt` 是唯一「新建会话生效」的（系统提示词在会话创建时拍下），回显里写明。
- **读写都用最新事实**：面板打开前 `app.rs` **现读** `get_all()`（桌面端可能刚改过），快照同步回 `rt.settings`；写成功后重开面板并把高亮停在刚改那行（`UiEvent::Settings { values, focus }`）。⚠️ 写的是**桌面端那份配置**，改完桌面端下次读设置也会看到（反之亦然）；两边同时改是按键覆盖，与 §11.27 的「不是乐观锁」同一条取舍。
- **错误不静默**：未知键 → 列出全部可用键；取值不合法 → 列出取值域（`on / readonly / off`）；只给键不给值 → 用法提示（不能当成「列清单」，用户以为自己改了）。
- **顺序输出模式没有面板**：`/settings` 打清单（键 / 当前值 / 默认标注 / 说明 / 生效时机 + 怎么写），`/settings <键> <值>` 走同一条 `apply_setting`（校验 / 落库 / 内存同步一份）。
- **补全表又长一条**：`MAX_ROWS` 9 → 10（§11.93 的老坑：漏调就末尾命令直接看不见）；`/s` 的前缀命中从 2 条变 3 条（`sessions/settings/status`），旧用例跟着改。底部键位提示按面板用途变（设置里 Enter 是「修改」而不是「确认」）。
- 用例：`session_rt::settings::tests`（表自洽：键唯一 / 默认值合法**且在候选里** / 区间下界被拒 / 候选不重复；大小写不敏感查找；脏值退回默认；取值解析认 `开/关`、枚举的 value 与 label、`128k` 与 `200_000`；清单文本）、`state/tests.rs`（面板时序 / 两级往返 / 当前值高亮 / Esc 退回不写回显 / 直写与缺值）、`view/tests.rs`（清单行含当前值与默认标注、底部键名与生效时机、二级面板标「当前」；设置面板也进 §11.19 右侧保留列与极小终端两条用例）、`commands::tests`（解析 + 补全表 + help 含可改项与生效时机）、`tui/tests.rs`（顺序模式：清单 / 直写落库 / 未知键 / 越界值）。
- **顺带记下的环境坑**：PowerShell 把带双引号的字符串传给原生 exe 时会**吃掉引号** → `config set providers '[{"id":…}]'` 会写成字符串（`config get` 一看就不是 JSON）。冒烟脚本里 JSON 的引号必须写成 `\"`。
- ⚠️ **未实测**：真机上面板在 24 行终端里的观感（9 行 + 说明约 17 行）；`allowEnvPrompt` 改完后的新会话提示词（要新会话 + 真模型才看得出差异）；macOS / Linux 未冒烟。

**11.95 鼠标滚轮翻消息区（`EnableMouseCapture`）** —— 动因：对着 opencode 的 TUI 一看就缺的东西（它 `packages/tui/src/routes/session/index.tsx` 的 `<scrollbox onMouseScroll=…>` + `util/scroll.ts` 的 3 行/格），而备用屏全屏后**终端自己的回滚区根本不存在** —— 滚轮在 `chat` 里是彻底无效的。落地口径：
- **只做滚轮，不做点击**：点击（opencode 里 `group-view.tsx` 的 `onMouseUp={toggle}`）要「第 N 行属于哪条消息」的行索引，而整个消息区是一个 `Paragraph` + 滚动偏移、没有任何行到内容的映射 —— 是另一件事，没混进来。
- **`EnableMouseCapture` 在两个平台上是两种东西**（读 crossterm 0.29 源码确认）：Windows 上 `is_ansi_code_supported() = false` → 走 `execute_winapi`，把控制台输入模式改成 `ENABLE_MOUSE_INPUT | ENABLE_WINDOW_INPUT | ENABLE_EXTENDED_FLAGS`（**一个转义序列都不发**）；Unix 上才写 `?1000h ?1002h ?1003h ?1015h ?1006h`。推论两条：① `ENABLE_WINDOW_INPUT` 仍开着 → resize 事件不受影响；② Unix 的 `?1003` 会让鼠标滑动**持续**产生事件（Windows 只在按住键时送移动），它们全在 `input.rs::map_mouse` 被丢掉、不产生绘制。
- **四处必须一一对应**（漏一处 = 退出后终端里选不了字、滚轮也不滚回滚区，只能等下次前台进程重设或重置终端）：`enter()` 里与 `EnterAlternateScreen` 同一条 `execute!`；`enter()` 失败的回滚；`restore()`（正常退出与降级共用）；`install_panic_hook()`（panic 不走 `restore()`）。后三条收敛成 `leave_terminal_modes()` / `rollback_terminal_modes()`，不再各写一份（写三份就等着它们分叉）。
- ⚠️ **顺序有讲究（Windows 专属陷阱）**：`DisableMouseCapture` 恢复的是「enable 那一刻」的**整字** console mode（那时已经是 raw 模式了），所以必须赶在 `disable_raw_mode()` **之前**跑 —— 反过来的话，panic 钩子（原本第一句就是 `disable_raw_mode()`）刚恢复的 cooked 模式会被它改回 raw，终端留在无回显状态。另外它得**单独一条 `execute!`**：没人 enable 过时 `original_console_mode` 未初始化会返回 Err，而 `execute!` 遇错即停，排在前面会连带跳过「离开备用屏」。
- **事件怎么接进来**：`Event::Mouse` → `input::map_mouse`（只认 `ScrollUp/ScrollDown`，其余一律 `None`）→ `Key::WheelUp/WheelDown` → `scroll_by(±3)`。走按键管线而不是在 `app.rs` 里直接调 `scroll_by`：状态机才能无终端单测，而且自动继承「面板开着时按键被面板接管」。
- **3 行/格**（`state/key.rs::WHEEL_STEP`，对齐 opencode 的 `CustomSpeedScroll(3)`）：PgUp/PgDn 才是整页（`view_rows - 1`）。两者相等的话滚轮就失去了存在意义（一格一屏 = 没有平滑滚动）。
- **顺带修掉一个真缺陷**：`scroll` 只是「距底行数」，没人管它是否超过内容高度（`view` 只 `min(max_scroll)` 钳住**显示**）→ 往上冲过头后，要往回滚同样多的格数屏幕才动一下。PgUp 时代最多溢出一页，滚轮一次 spin（十几格连击）能溢几十行，用户会直接认定「滚轮坏了」。修法：`view::render_transcript`（`max_scroll` 的唯一知情人）每帧调 `UiState::clamp_scroll`，且**不置 dirty**（渲染期自愈置 dirty = 每帧申请下一帧，空转 CPU）。
- 用例：`input::tests::maps_the_wheel_and_ignores_other_mouse_events`（上/下映射；按下 / 抬起 / 移动 / 拖动 / 左右滚一律 `None`）、`state/tests.rs`（3 行/格且底部不越界；溢出被 `clamp_scroll` 收敛后往回滚**立刻**有反应；面板开着时滚轮不参与）。footer / `/help` / `chat --help` 的键位提示同步加「滚轮」。
- ⚠️ **未实测**：真机上滚轮是否真被送进来（Windows 走的是 console mode 而非转义序列，ConPTY 理论上认 `ENABLE_MOUSE_INPUT`，但没验）；退出后终端选区 / 回滚区是否恢复；macOS / Linux 未冒烟。**若真机无反应**，下一步是在 `enter()` 里额外显式写 `?1000h?1006h`（crossterm 在 Windows 不会写，见上）。

**11.96 鼠标点击（可点区域登记 + 反查）** —— 动因：滚轮落地后最自然的一步是「点输入块里的模型名 → 弹模型列表 → 点一个就切」（opencode 那边是 `InlineToolRow onMouseUp={toggle}` / `prompt/autocomplete.tsx` 的 `onMouseDown→moveTo · onMouseUp→select`）。落地口径：
- **难点是几何，不是事件**：ratatui 没有 renderable 树、不给 hit-test，坐标是**排版的产物**。所以走「渲染期登记、点击时反查」：`view::render` 开头 `st.clear_clicks()`，各 widget 用 `st.add_click(rect, target)`，`UiState::click_at` **从后往前**找（后登记 = 后画 = 在上面）。另一个写法是「点击时按布局重算坐标」，但那是把同一套排版写两处 —— 对不上时只表现为「点了没反应」，屏幕上毫无异常。
- **`Key::Click(列, 行)`**：与其它按键走同一条管线（`input::map_mouse` → `apply_key`），但要放在 `apply_key` **开头**、那三个「谁接管键盘」的分支之前 —— 否则面板开着时点面板行什么也不会发生。后面那个大 match 里留了一个空分支（只为枚举穷尽）。用「按下」而不是「抬起」：我们没拖拽语义（选区在捕获开启后归程序）。
- **落在哪几处**：① `prompt::render` 元信息行的模型名（`virlen | <model>` 里 `<model>` 那一段，右边界收敛到文字区）→ 与敲 `/model` **完全同一条链**（`Action::Slash(Slash::Model(ModelArg::List))`，候选仍由 `app` 下发）；首页复用同一个 `prompt::render`，所以首页也能点。② `dialog::render` 的**面板行**（`ClickTarget::PickerRow(i)`）→ `picker_select(i)` + `picker_confirm()`，与「↑↓ + Enter」等效；`Spec` 新增 `option_rows`，行号 = 候选序号（选项行是 spec 的前几行、且已截宽不折行）。
- **不做的**：授权 / 选择面板（`Interaction`）**不登记**任何区域 —— 那是安全门，误点一下就放行一条命令，与「不动就回车 = 拒绝」同一条口径；消息区也不做（要「第 N 行属于哪条消息」的行索引，是另一件事）。模态口径：面板开着时点模型名不再另开一个面板（与键盘一致）。
- 用例：`input::tests::maps_the_wheel_and_the_left_click`（左键按下带坐标；抬起 / 右键 / 移动 / 拖动 / 左右滚一律 `None`）、`state/tests.rs`（命中与边界：`x+width-1` 在内、`x+width` 在外、下一行不命中、`clear_clicks` 后失效；点面板行 = 选那一行；设置一级只展开二级；模态面板拦点击）、`view/tests.rs`（**坐标取自真实渲染**：`col_of` 按显示宽度把屏幕文字反解成列，`find_text_last` 从底部找 —— 模型名在 header 与元信息行各有一份，可点的是下面那份）。
- ⚠️ **未实测**：真机上 Windows 的点击坐标是否与 ratatui 的格坐标一致（conhost 的 `MOUSE_EVENT_RECORD.dwMousePosition` 是**屏幕缓冲区**坐标，alt-screen 下与视口原点重合才对得上 —— 滚轮不看坐标，所以 §11.95 验不出这一项）；macOS / Linux 未冒烟。

**11.97 TUI 第三轮：侧边栏 / 跨供应商模型面板 / 推理强度，以及把「列表面板」抽成小框架** —— 动因：滚轮与点击落地后，界面还缺三件日常要用的东西（换会话要敲 `/sessions`、切模型只能切当前 Provider、强度只能去桌面端改）。这一轮顺手把前两轮各自抄一遍的「面板」收成一份数据模型 + 一份渲染，后续加面板只需填数据。
- **小框架（`state/panel.rs` + `view/panel.rs`）**：`PanelList { groups, items, collapsed, query, filterable, sel }`，职责只有五件：分组 / 折叠 / 过滤 / 高亮 / 可见窗口。六个本地面板（压缩 / 会话 / 模型 / 设置清单 / 设置取值 / 强度）**全部**改走它（不分组 = `groups` 为空，行为与旧版逐字一致）。渲染侧 `panel::body()` 成对产出 `(lines, clicks)`：每一行“点了算什么”由排版自己说，`dialog` 不再猜「前 N 行是候选」（分组头与候选交错时那一猜必错，而错了只表现为「点了没反应」）。
  - 光标永远落在**可见行**上（折叠 / 过滤后 `normalize()` 自愈）；`selected()` 在光标停在分组头 / 项不可见时返回 `None` —— 否则整组折叠后回车会选中一条屏幕上看不见的候选。分组头可高亮、键盘走得到的来龙去脉见 §11.128。
  - 过滤**忽略折叠**（「搜到了却看不见」比「折叠被绕过」更糟）；分组名命中算整组命中（搜 `deepseek` 会列出该家全部模型）。
- **侧边栏（`view/sidebar.rs`，宽 26 列）**：整宽 ≥ 88 才出现（80 列终端再切 26 列，主区只剩 52 列，代码块与工具行会折得看不出结构 —— 宁可不画）。清单由 `app` 经 `UiEvent::SessionList` 下发（状态机仍不读库），下标即点击目标（`ClickTarget::SessionRow(i)` / `NewSession`）；刷新时机 = 启动 / `/new` / 切会话 / 回合结束（首次提交后会话才真入库，AI 标题也在这时生成）。分隔线用 ASCII `|`：`│` 是歧义宽度字符，**每一行都出现一次**时会把主区整体推右（§11.19 约定 #3）。
- **跨供应商模型面板**：`Resources` 新增 `model_groups`（全部启用且有模型的 Provider）+ `reasoning_effort` / `reasoning_effort_levels`。面板默认**只展开当前 Provider**、顶部带搜索、分组头可点 / ↑↓ 也能停在头上、←→ 与回车折叠（键盘路径见 §11.128）；`Action::SwitchModel` 从 `String` 改成 `{ provider_id, model }` —— 模型名在各家之间会重名，只给名字无法表达「切到另一家的同名模型」。`switch_model()` 跳家时**重建连接**（apiKey / baseUrl / 协议）、该家的模型清单与档位表，并把不在新档位表里的会话级强度**清掉并告知**（不静默留一个发不出去的值）。
- **推理强度（「模型强度」）**：三层值 —— 会话覆盖（`session.params.reasoningEffort`，落库）× Provider 默认（`providers[].reasoningEffort`）× 该家档位（`reasoningEffortList`）。`send_options` 现算生效值（会话覆盖 > Provider 默认 > 不发该字段），与桌面端 `session.params?.reasoningEffort || providerCfg?.reasoningEffort` 同口径。展示在输入块元信息行（`virlen | <model> | 强度 高 (默认)`），**点它开面板**；键盘等价物是 `/effort`（不带参数 = 面板，`/effort high` 直写，`/effort default` 恢复跟随）。档位为空时这一行**不显示**（占宽度又不解决问题）—— `/effort` 会给一句「去 provider 补 reasoningEffortList」。
- **顺手修掉的真缺陷**：切会话 / 续用（`activate`、`bootstrap --session`）原先按「命令行 > app_settings 默认」装配，而会话记录里的 `provider_config_id` / `model_id` 才是权威 —— 不对齐时引擎拿 A 家的连接发 B 家的模型名（请求直接失败），界面也显示错的模型。现由 `align_resources()` 在切会话时**先对齐再切**（失败就拒绝切，不切过去用错的连接），续用时告警并沿用默认。
- **输入块左右各留 1 列外边距**（`prompt::MARGIN_X`）：`height()` 与 `render()` 必须用**同一个**宽度算折行（两边各算一次迟早错开，症状是输入框比预留高度多一行、底部被顶上去），所以内缩只在 `prompt` 里做一次。副作用：三处按绝对列断言的渲染用例改成「侧边栏宽 + 外边距」起算。
- 用例（+20 → 388）：`state/panel.rs` 四条（扁平 / 折叠 / 过滤忽略折叠 / 全折叠时不可选）；`state/tests.rs`（分组默认只展开当前组、搜索跳到别家组、点分组头折叠、非可过滤面板仍不吃字母键、强度面板与 `/effort` 三条路径、侧边栏点击与模态）；`view/tests.rs`（侧边栏标题 / 当前标记 / 分隔列全高 / 窄终端隐藏 / 点会话行与「新建会话」、模型面板分组头与搜索行、强度显示与点击、无档位时不显示）；`session_rt/tests.rs`（跳 Provider 重建连接 + 清掉过期强度 + 落库字段、`set_effort` 校验与 `send_options` 的生效值）。
- 门禁：`cargo test -p virlen-cli` 388 passed · `clippy --all-targets` 0 告警 · `cargo build` OK · 顺序模式真机冒烟（`$VIRLEN_DATA_DIR` 指临时目录）：`/effort` 清单与直写、`/model` 清单与 `x1` 跨家校验报错、`/status` 显示新模型。
- ⚠️ **未实测**：真机上侧边栏观感（26 列在 88 列终端里是否挤）、分组面板的搜索手感、点击分组头的坐标、TUI 里跨供应商切换后的真实请求（要真模型）；macOS / Linux 未冒烟。⚠️ 命令行只能给模型名（`/model <id>` 按当前 Provider 解释）：跨家在 TUI 里用面板，脚本里请用 `--provider`。

**11.98 侧边栏滚轮 / 侧边栏加宽 1 列 / `/new` 清空消息区** —— 动因：§11.97 落地后用户真机试用的三条反馈：新建会话后旧对话还留在上面、侧边栏「没展示全」且翻不动、侧边栏窄了一点。
- **滚轮带坐标**（`Key::WheelUp/Down(u16, u16)`，`input.rs::map_mouse` 原样带上 `ev.column/row`）：侧边栏加进来后，同一个滚轮必须**按指针位置分流**——落在侧边栏上 = 翻会话清单，否则 = 翻消息区（与 §11.95 的单语义不冲突：那时只有一块能滚，所以坐标是多余信息）。
  - 区域由**渲染期登记**（`UiState::set_sidebar_zone`，`view::render` 每帧先清 `None`、`sidebar::render` 填）：与 `ClickArea` 同一条铁律——坐标是排版的产物，别在按键处理里重算布局。没画侧边栏（窄终端）时是 `None` → 一律滚消息区，行为与加侧边栏之前逐字一致。
  - 步长刻意与消息区**不同**：侧边栏一格 = **2 条**（初版是 1 条，真机嫌碎；消息区仍是一格 3 行，见 `state/key.rs::SIDEBAR_WHEEL_STEP`）。上界由 `clamp_sessions_scroll(len - 可见条数)` 每帧收敛（与 `clamp_scroll` 同口径：不收敛就会「往回滚前几次屏幕不动」）。
  - 清单上限从「面板的 10 条」拆成 `SIDEBAR_LIST_MAX = 60`（`history.rs`）：侧边栏能滚、且只在启动 / 切会话 / 回合结束时读一次库，多列几条没有代价；面板仍是 10 条（它只能 ↑↓ 与搜索）。
- **「... 还有 N 条」是死路，已删**：看见了也翻不到。现在标题行右侧给出 `起点-终点/总数`（如 `3-12/24`），放不下就整块不画（宁可少一项，也不能挤掉标题）。
- **侧边栏宽 26 → 27 列**（`MIN_AREA_WIDTH` 88 → **89**，保住「主区至少 62 列」这条线；80 列终端本来就整块不画）。
- **`/new` 清空消息区 → 直接回首页字标**（真缺陷 ×2）：`switch_session` 一直发 `UiEvent::SessionOpened`（transcript 整块换掉），而 `/new` 那条分支漏了这一步 —— 新建后上一段对话仍在屏幕上，两句不同会话的话读起来完全连得上。现在 `/new` 也发 `SessionOpened { history: vec![] }`（新建会话没有历史）；随后**不再**压「已新建会话 · 会话 `<id>` · 模型 … · 工作目录 …」那一行 —— `landing()` 只认「transcript 全空」，多一行提示就永远回不到首页（与 §11.91 删掉启动那两条提示同一个道理）。身份信息不丢：会话元信息由 `SessionChanged` 进状态行 / 标题，模型与工作目录首页的输入块元信息行、提示行本来就写着。
- 用例（+2 → 390）：`state/tests.rs::wheel_over_the_sidebar_scrolls_the_session_list`（一格 2 条 / 消息区不动 / `clamp_sessions_scroll` 收敛 / 指针离开侧边栏后照旧滚消息区 / 没画侧边栏时坐标不生效）；`view/tests.rs::the_sidebar_scrolls_with_the_wheel_and_rows_keep_their_identity`（30 条会话 + 100×24：首屏从最新开始、`/30` 总数可见、滚一格只走两条、**滚动后点击仍落到清单里的真实下标**）。既有滚轮用例的 `Key::WheelUp` 补上坐标 `(0, 5)`（单测不渲染 → `sidebar_zone` 是 `None`，坐标不影响语义）。
- ⚠️ **未实测**：27 列的排版（当前会话的 `▌` 与标题左缘对齐 / 标题行 `起点-终点/总数` 与分隔列的间距）；macOS / Linux 未冒烟。

**11.99 历史预览 → 真消息 + 分页回补（切会话不再全量读库）/ 侧边栏滚轮改 2 条** —— 动因：用户真机反馈「历史预览会卡顿」 + 「把预览换成真正的消息，但别一次全取；先把屏幕铺满，往上滚再动态加载」。
- **卡顿的真因不是渲染，是读库**：`bootstrap_chat` 与 `activate` 都走 `get_messages`（**全量**），几千条消息的正文全部反序列化 —— 而屏幂只看得到末几十行。现在只读**尾部窗口**，分页实现**直接用桌面端那份** `virlen_core::session_db::get_message_page_filled`（不是 CLI 自己写的第二套）：它会 ① 按「可见行」反复向更早取数直到 ≥ `HISTORY_MIN_ROWS`（工具调用密集的会话不会只回几条看不见的东西）；② 把页边界对齐到 `role='user'`（轮次起点），否则前插的接缝就落在轮次中间。
- **`SessionRuntime` 新增三项分页状态**：`history_cursor`（窗口最旧一条的 rowid）/ `history_more` / `messages_total`。
  - `messages` 从此**只是窗口**：`turn_messages` 发请求前会把它换成全量，**别拿 `.len()` 当总数**（用 `messages_total`；`/status`、侧边栏切换提示、`plain` 的预览表头都已改）。
- **历史行 = 真消息**（`history.rs::history_lines`）：按角色映射成与实时消息**同一种** `LineKind`（`User` / `Assistant` / 工具行 `ToolOk` + `ToolOutput` / 摘要 `Notice`）—— 早先那套 `[你]/[AI]` 单行摘要（`LineKind::History` + `rows.rs::history_row`）已**删除**：既看不完整正文，也看不出工具调用。
- **上滑动态回补**（`Action::LoadOlderHistory`）靠一个「待发请求」旗子串起两处触发点：
  - **滑到顶**：`scroll >= max_scroll`（`clamp_scroll` 现在顺手把上界记进状态机 —— 只有 `view` 知道内容多高）时 `need_history()`；
  - **铺不满一屏**：`render_transcript` 里 `total < area.height` 也 `need_history()`（终端很高 / 消息很短时不至于对着一半空白）；
  - 旗子由 TUI 线程 `take_history_request()` 取走（与 `/copy` 的 `take_clipboard` 同一种模式：渲染期只能置位、不能发动作），主循环读库后回 `UiEvent::HistoryPrepended`；**`history_loading` 防连击**（一次只有一页在路上）。
  - `HistoryPrepended` 插到 transcript **顶部**并把 `assistant_blocks` / `tool_rows` 里记的绝对下标**整体右移** —— 不移位的话流式正文会写进历史、工具图标翻错行。视图**不需要额外锚定**：`scroll` 是「距底部的行数」，前插只让内容变高，可见区域自然停在原处。
  - 空一页（到底了 / 读失败）→ `history_more` 关掉（否则「一直请求、一直空页」死循环）；读失败也回一条空 `HistoryPrepended`，不然状态机永远卡在「加载中」。
  - 顶部一行 `... 上滚加载更早的消息`（加载中换成「正在加载」）既是提示也是「已到顶」的标记（ASCII 省略号，见约定 #3）。
- **侧边栏滚轮改成一格 2 条**（`SIDEBAR_WHEEL_STEP`）：一格 1 条真机上嫌碎，3 条又容易错过。
- **顺带的口径变化**：`UiEvent::History`（整批预览事件）删除 —— 启动续连与切会话走**同一条** `UiEvent::SessionOpened { history, has_more }`，不再有两套入口。
- 用例（+8 → 398）：`session_rt/tests.rs::activate_loads_a_tail_window_then_pages_backwards`（120 条真实库：窗口 < 全部 / `messages_total` 仍是 120 / 一路回补不重不漏且顺序正确 / 到底后再要得空页）；`state/tests.rs`（到顶只要一页 / 加载中不重复要 / `HistoryPrepended` 插顶部且不弄乱流式下标 / 空页关开关）；`view/tests.rs`（顶部提示只在还有更早时出现 / 铺不满一屏会主动要 / 够满就不主动要）；`tui/tests.rs::history_lines_*`（多行正文原样、工具调用与结果、摘要标记、`history_preview` 的总数来自 `messages_total`）。
- ⚠️ **未实测**：真机上的上滑手感（一次回补 40+ 可见行会不会太多）、大会话真实耗时；macOS / Linux 未冒烟。⚠️ `turn_messages` 仍是**每回合全量读**（发请求需要全部上下文）—— 这轮优化的是「切会话/续连」那条路径。

**11.100 真机「切会话卡好久 + 滚消息区卡」——两个真因：全表统计 + 每帧重排整段对话** —— 动因：用户真机反馈「非常卡顿，切会话点击后卡好久，滚动消息列表也卡」。实测环境：`virlen.db` **1.4GB / 11.3 万条消息 / 295 个会话**。
- **卡顿 #1（切会话）= 为了一个数字扫全表**：`load_tail_page` 的 `message_count` 走的是 `session_stats()` —— 它要给**每个**会话出一行统计，其中「上下文占用」那条是 `WHERE rowid IN (SELECT MAX(rowid) … WHERE usage IS NOT NULL OR json_extract(ui_data,'$.contextTokens') > 0 GROUP BY session_id)`，**全表 `json_extract` 扫描**。只读方式实测（同一条库）：`group by` 0.01s、**这条 0.77s**、单会话 `COUNT(*)` **0.000s**（走 `idx_messages_session` 覆盖索引）。更糟的是它**全程占着那把单写连接**（`conn.lock()`），期间切会话要跑的每一条查询、以及引擎的落库全在排队。
  - 修法：`SessionRepo` 新增 `message_count(session_id)`（SQLite 实现 = `SELECT COUNT(*) FROM messages WHERE session_id=?1`，覆盖索引），CLI 的 `message_count` 改用它。默认实现返回 0（无持久化后端本来就没有消息），所以 `Noop` 实现一行没动。
  - ⚠️ **别把「批量统计」用于「单个数字」**：`session_stats` 留给 `list-session` 的两列（它天然需要全量）；切会话 / 续连只要一个数。
- **卡顿 #2（滚动）= 每个纯滚动帧都重排整段 transcript**：旧 `render_transcript` 每帧 `rows::build`（**每条助手消息重新跑一遍 markdown 解析**、每个用户块重新折行）+ `Paragraph::line_count`（全量折行找总高）+ `Paragraph::render`（从顶部再折一遍数到滚动位置）—— 三份开销都是 **O(整段 transcript)**，与「屏幕上看得见几行」无关。transcript 上限 `TRANSCRIPT_MAX_LINES = 3000`，真机上滚轮每格都重绘一次，手感就是卡。
  - 修法：`state::RowsCache`（+ `UiState::transcript_rows(width)`）+ `rows::measure` + `RowsCache::slice`。
    - 缓存键 = **宽度 / 内容版本 `rev` / spinner 帧**：`rev` 只在**事件入口**（`UiState::apply` 里的 `touch()`）推进 —— `tick` / 滚动 / 打输入框都**不能**推进，否则缓存永不命中。spinner 帧只在**存在运行中的工具行**（`LineKind::Tool`）时才参与（工具行图标按 `frame` 转），否则空闲时每 100ms 白重排一次。
    - `measure` 给每行算折行后的视觉行数并做前缀和；`slice(offset, height)` 二分定位「第 N 个视觉行落在哪个逻辑行」，只把「可见那几十行」交给 `Paragraph`（切片内再 `scroll(skip)` 补齐行内偏移）。渲染层从此**不再调 `line_count`**。
    - ⚠️ **高度口径必须与 `Paragraph` 一致**：`measure` 内部就是 `Paragraph::new(单行).line_count(width)`（同一个 `WordWrapper`）。自己数宽度很容易在宽字符 / 超长英文单词处差一行 —— 差一行的后果不是「少画一行」，而是 `max_scroll` 也差一行（滑到顶时第一行被切掉 / 底部永远差一行空白），且只在特定宽度下重现。用例 `rows.rs::measured_heights_match_paragraph_wrapping` 锁住三种宽度。
    - 顶部「还有更早的历史」提示行从 `view/mod.rs` 搬进 `rows::build`（它本来就是 transcript 的第一行）：放进缓存才不会被每帧插一次，且必须**最后 `insert(0, …)`**，否则「用户消息前插空行」那条规则会多出一个空行。
  - 效果（debug 构建、3000 条 transcript、120×40 屏）：首帧重排 260ms → **滚动帧 2.47ms/帧**（release 更快；`rows_builds` 计数确认 100 帧里重排 0 次）。
  - ⚠️ **代价**：内容一变（流式增量、工具输出）就得整段重排一次 —— 缓存粒度是「整段」，没有做「按消息增量」。真机上大 transcript 流式期间的单帧重排仍在，若日后成为瓶颈再按 `OutLine` 做行级 memo。
- 用例（+4 → **402 passed**）：`view/tests.rs::scrolling_and_redrawing_never_rebuilds_the_transcript`（连续上翻 + 重绘**重排次数不变**；消息变了 +1；宽度变了 +1 —— 看计数不看像素）、`the_top_of_a_long_transcript_is_reachable`（一路滚到顶，第一行必须在屏上 = `max_scroll` 与真实折行高度一致）、`rows.rs::measured_heights_match_paragraph_wrapping`；`state/tests.rs::the_row_cache_slices_by_visual_rows`（边界偏移 / 行内偏移 / 切片长度）；core `session_db/tests/stats.rs::message_count_counts_one_session_only`（只数本会话 / 不存在的会话得 0 而非报错）。
- ⚠️ **未实测**：真机上的滚轮手感与切会话延迟（只用合成 transcript 与只读 SQL 计时验证过量级）；`--release` 下的绝对数字；macOS / Linux 未冒烟。

**11.101 「跳转到底部」可点按钮（替掉 Esc 回底）+ 去掉两条「众所周知」的键位提示** —— 动因：用户真机反馈三条：① 输入框上方多出一行字符宽度的留白，右边可以放个可点的「跳转到底部」；② 把 Esc 回到底部**去掉**；③ 「Enter 发送」这种人人皆知的提示不用写。
- **按钮长在哪**：输入块顶部那一行（`view/prompt.rs::PAD_TOP`，本来就是面板的第一行留白）的**右端**，形态对齐 opencode 的 `Jump to latest ↓`（`packages/tui/src/routes/session/index.tsx`：输入框上方固定 1 行、`justifyContent="flex-end"`、只在 `awayFromBottom()` 时出现、`onMouseUp` 回底）。
  - ⚠️ **后来改了位置**：用户明确「要的是面板**外**那行外边距，不是面板里的内边距」→ 见 §11.102（搬到 `MARGIN_TOP` 那一行，不再带面板底色）。
  - 右对齐到**文字区内侧**（`x_text + w_text`，已扣掉竖条 1 列 + 左右内边距）：最右侧还有面板右内边距与屏幕保留列兼做缓冲，所以 `↓` 这个歧义宽度字符不会撞上 `view/mod.rs` 约定 #3。
  - 只在 `!st.following()`（确实不在底部）时画；在底部时这一行仍然只是一行留白（布局高度一点没变）。窄终端（`w_text <= 标签宽`）**不画**——宁可没按钮，也不能盖住输入区。
  - 点击目标 `ClickTarget::JumpToBottom`（`state/mod.rs`）+ 分发 `state/key.rs::click` → `scroll_to_bottom`。面板 / 交互浮层开着时**不接**（与「面板开着时滚轮不参与」同一口径），否则会出现「点了按钮、背后那段动了、面板还在」。
- **Esc 不再回底**：`state/key.rs` 的空闲 Esc 分支从 `scroll_to_bottom()` 改成**什么都不做**（分层不变：运行中 = 取消、面板里 = 关闭 / 退回 / 取消、浮层里 = 关浮层）。一个键在同一时刻只该有一个意思；而「滑上去之后怎么回去」现在**在屏幕上看得见**，就不需要背键位。
- **footer 去掉两条**：非底部时只留 `↑ N 行`（不再有 `| Esc 回到底部`）；空闲时从 `Enter 发送 | / 命令 | PgUp/PgDn/滚轮 翻页 | Ctrl+C 退出` 改成 `/ 命令 | PgUp/PgDn/滚轮 翻页 | Ctrl+C 退出`。
- **首页提示行同步**（`view/home.rs::hint_spans`）：`Enter 发送 | Tab 补全 | / 命令 | Ctrl+C 退出` → `Tab 补全 | / 命令 | Ctrl+C 退出`；宽度分档从三档收成两档（`≥ 44` 全量 / 否则只留 `Ctrl+C 退出`）。
- `/help` 的按键表（`tui/commands.rs`）补一句「翻上去之后 = 回到底部靠鼠标点输入块上方右边的『跳转到底部』（Esc 不管这个）」。
- 用例（+1 → **403 passed**）：`view/tests.rs::paging_shows_older_content_and_reports_it` 改写（上翻后按钮出现且 footer 不再提 Esc / 按 Esc 滚动位置不变 / 用**真实渲染坐标**点按钮回底且按钮消失）；`state/tests.rs::idle_escape_leaves_the_scroll_alone`（空闲 Esc 不动滚动 + `ClickTarget::JumpToBottom` 回底）；`home.rs::hints_shrink_with_the_width` 与 `view/tests.rs::header_shows_brand_title_model_and_workspace` 改成**断言「Enter 发送」不出现**。
- ⚠️ **未实测**：真机上鼠标点按钮的手感（按钮只在非底部时存在，坐标因此每帧重登 —— 与其它可点区域同一条口径）；窄终端下标签被隐藏的观感；macOS / Linux 未冒烟。

**11.102 「跳转到底部」搬到输入块面板「外」那一行外边距（不是面板里的内边距）** —— 动因：用户指正 §11.101 放错了位置：「我是说输入块面板内上方的外边距不是内边距」。
- opencode 的真实形态（`routes/session/index.tsx`）：`<box height={1} flexShrink={0} flexDirection="row" justifyContent="flex-end">` 夹在 `scrollbox` 与 `Composer` **之间** —— 独立一行、**不带**输入块底色；而输入块自己的 `paddingTop={1}` 是另一样东西（在面板里、带底色）。两者别搞混。
- 改法：`view/prompt.rs::MARGIN_TOP = 1`；`height()` = 面板高度 + `MARGIN_TOP`（布局只认这一个数）；`render(area)` 里先吃掉 `MARGIN_TOP` 得到面板矩形（`block_rect` 只作用在面板上），按钮画在外边距行的右端（右端 = `block_rect(x).x + width - PAD_RIGHT`，与面板文字右缘同列）。
  - ⚠️ 两个「上方」：`MARGIN_TOP` 行**不带**面板底色与竖条（它在面板外）；`PAD_TOP` 行**带**。真机上一眼能分：外层那行左边没有 `▌`。
  - ⚠️ 给面板加行却忘了给 `height()` 加 → 症状是「输入框最后一行被吞」/「底部整体被顶上去一屏」（`view/mod.rs` 的 `Constraint::Length(prompt_h)` 与首页居中都用它）。
- 用例（+1 → 411）：`prompt.rs::block_height_includes_the_margin_row_outside_the_panel`、`view/tests.rs::jump_to_bottom_sits_outside_the_prompt_panel`（按钮那行**没有**面板底色 / 下一行才是面板第一行且只有 `▌` / 右对齐不越面板右缘）；`prompt_block_has_one_row_of_top_padding` 依旧绿（它看的 `y-2` 已在外边距行上）。
- ⚠️ **副作用**：补全浮层与面板上沿之间多了一行（浮层只许长在消息区里）。要让它贴死，就得让浮层盖住外边距行 —— 那会压住「跳转到底部」（用户正在打命令时虽然极罕见，但没必要），故保持现状。

**11.103 消息正文可选中复制：自己实现拖选（终端原生拖选被鼠标捕获吃掉）** —— 动因：用户「消息的文本是可以选中复制的，现在不行」。参考 opencode：`@opentui/core` 的 renderer 选区 + `util/selection.ts::copyOnSelectRelease`（松手即写剪贴板 → toast “Copied to clipboard”）。
- **为什么必须自己做**：`term.rs` 进了备用屏就开 `EnableMouseCapture`（滚轮 / 点击都要它），终端自己的拖选从此**不生效**（Windows 上 crossterm 关掉快速编辑后，鼠标事件全归程序）。
- **事件**：`input.rs::map_mouse` 新增 `Down(Left)` → `Key::Click`、`Drag(Left)` → `Key::Drag`、`Up(Left)` → `Key::Release`。`Moved` **必须继续丢**：Windows 关掉快速编辑后会为**每一次**移动送 `MOUSE_MOVED`，crossterm 在无按键时把它映成 `Moved` —— 当成拖动就是「没按鼠标也在选区」，当成抬起就是「鼠标一划就重复复制」。
- **状态**：`UiState` 新增 `sel: Option<Selection>`（**屏幕格坐标**，两端都含）+ `zone: Option<Rect>`（上一帧消息区）+ `screen: Vec<String>`（上一帧消息区的逐行文本）。
  - 按下：落点在 `zone` 里且**没命中任何可点区域** → 选区起点（命中可点区域走旧语义并清掉旧选区）；
  - `Drag`：终点夹到 `zone` 里（拖出屏幕就贴边，不会选到输入框）；
  - `Release`：`finish_selection()` → `pending_clip`（TUI 线程用 OSC52 写出，与 `/copy` 同一条通道）+ footer 一句「已复制 N 字符」；
  - 其它任何按键 / 滚轮 / `scroll_to_bottom` 都 `clear_selection()`（屏幕坐标只对那一帧成立）；有选区时 `Ctrl+C` = 复制（opencode 同口径，不退出也不清输入），`Esc` 先取消选区。
- ⚠⚠️ **复制的是「屏幕快照」，不是 `transcript`**：`view/mod.rs::render_transcript` 每帧用 `draw::row_texts(f.buffer_mut(), area)` 把消息区逐行拓成文本（**跳过宽字符 continuation 格**，否则中文变「你 好」）。从内容模型拼会与眼前不一致（`**粗体**` 在屏幕上是粗体、在模型里带星号），且折行位置只有 `Paragraph` 知道。
- ⚠️ **快照必须每帧都拓**：拖动与抬起可能落在**同一个**事件批次里（`input::drain` 一次读完、中间一帧都没画）—— 「有选区才拓」会让快速拖拽复制到空。
- **高亮**：`view/mod.rs::paint_selection` **只改底色**（`theme::selection`，`mono` 退回 `Modifier::REVERSED`）；字符一个不动，所以「选中什么」与「复制到什么」不可能分叉。
- **裁剪三条口径**：中间行从**行首**读起（只按起始列裁会把每行都切掉开头）；首尾空白行丢掉、行尾空格 `trim_end`、行首 `▌ ` 剥掉（用户消息块每行都带竖条；助手正文的 3 列缩进与代码块缩进是内容，不能动）；列 → 字符按 `UnicodeWidthChar` 走（宽字符不会被劈开）。
- 用例（+7 → **412 passed**）：`state/tests.rs` 四个（拖选复制 / 反着拖与拖出边界 / `CtrlC` 复制且不退出不清输入 + `Esc` 取消选区 + 滚轮失效 / 没画消息区与全空白不写剪贴板）；`view/tests.rs::dragging_over_the_transcript_highlights_and_copies`（真渲染坐标拖选 → 格子底色 = `theme::selection`、选区外不涂、松手复制到「已就绪」）；`input.rs::maps_the_wheel_the_click_and_the_drag`；`draw.rs::row_texts_*` 两个。
- ⚠️ **未实测**：真机上 conhost / Windows Terminal 的拖动事件密度与手感；**Shift+拖**能否绕过捕获走终端原生选区（Windows Terminal / conhost 都支持，我们不拦 Shift，理论可行 —— 未逐终端验证）；跨软折行复制的行尾用 `\n` 而不是空格；OSC52 不支持的终端上只能看到 footer 的「已复制」，剪贴板里不会有东西（与 `/copy` 同一条已知限制）；macOS / Linux 未冒烟。

**11.25 `assemble.rs` 注释纠错 + 明确写下「CLI 与 GUI 的提示词差异」** —— 原模块头写着「没有生产调用方」，而 CLI 早就是它的生产调用方（会误导读代码的人）；golden 守的是**组装规则**，**守不住「喂进去的片段」**。定论差异：环境信息 GUI 有**每个工具版本**、CLI 只有 `OS` + 架构；**角色 / 身份 / 性格 / 技能 CLI 不注入**（是「没有数据」而非「另一份实现」）。
- ⚠️ **顺带发现的真缺陷（未修，等拍板）**：`resources.rs::read_project_rules` 返回文件原文、直接当 `PromptParts::project_rules` 传入，而该字段契约是「`build_project_rules_prompt` 的产物」→ CLI 会话的模型**看不到**「项目级要求、与通用说明冲突时以它为准」那段说明。修法是**一行**（改调 `build_project_rules_prompt`），因影响模型行为故**未擅自改**。

**11.26 提示词「跨语言文件耦合」解耦** —— 改前 `virlen-core` 用 `include_str!("../../../../../src/domain/agent/prompts/*.md")`（**Rust 的编译依赖前端目录布局**），且 `verify-prompt.md` 两侧**真分叉**（TS 英文 / Rust 中文）。改后**唯一源** = `src-tauri/virlen-core/src/agent/prompts/*.md`（5 份，`include_str!` 就地引用），前端经 `cmd_agent_prompts` + `prompt-source.ts`（浏览器 / vitest 用 `?raw`）取**同一份**；`verify-prompt.md` 以 TS 英文版合并。⚠️ 未水合时**抛错**而不返回空串（空提示词会静默改变模型行为）。**「文本住哪」与「谁来组装」是两件事** —— 组装逻辑未动。

**11.27 CLI 配置向导 `provider` / `agent` + 供应商目录迁入 core** —— 改前只能 `config set providers '[{…完整 JSON…}]'`：**整键覆盖**（漏一个字段就毁掉现有配置）、写错键名**静默无效**（退出码却 0）。前置：模板表 / 推理档位表搬到 `virlen-core/src/agent/provider/provider_catalog.json`（Rust `include_str!` + 前端 `?raw`，**同一份物理文件**）+ 命令 `cmd_provider_catalog`；core 新增 `agent/provider/models.rs`（**不加进 trait**，否则 `BridgedProvider` 也得陪跑）。CLI 新增 `wizard.rs`（问答原语：默认值 / 可重问 / **密文关回显** / 多选；**EOF 一律报错**）、`settings_edit.rs`（数组键按 id 增删改 + **字段级合并** + 回读校验）、`provider.rs` / `agent.rs`（各 10 步向导 + `list` / `test` / `rm`），写入**只动改到的字段**。
- ⚠️ **刻意不做**：`add` / `edit` 不支持命令行开关（脚本逃生口仍是 `config set`）；**stdin 不是终端 → 直接报用法错误（退出码 2）**，绝不半交互挂住。
- **未闭环**：① **不是乐观锁**（桌面端开着时仍可能整组覆盖，回读校验只能把覆盖变成可见错误）；② `config get` 仍**明文输出 `apiKey`**（新命令 `provider list` 已自行打码，无新增泄漏面）；③ 项目规则文件路径校验仍是 TS / Rust **两份**实现（真准入闸在前端）；④ raw-mode 密文输入只能人眼验。详见 `docs/cli-tui-plan.md` §10。

**11.104 TUI 产品/技术方案第一批落地：T0 护栏 + contract-v1 事件管道 + PA/PB/PC** —— 文档：`docs/cli-tui-product-plan.md`（产品 11 步）/ `docs/cli-tui-tech-plan.md`（技术 10 步）。本批交付 **W0 全部 + W1 的产品三步**，验收按技术方案 §7：`cargo test -p virlen-cli --lib` **437 passed / 1 ignored**、`cargo clippy --workspace --all-targets -- -D warnings` 零告警。
- **T0 护栏（新尺子）**：`tui/view/testkit.rs`（`frame_rows` / `assert_fits` / `assert_no_double_ambiguous`）+ 两条**源码扫描**（`tui/tests.rs::view_does_not_parse_json`、`::no_panic_paths_in_tui`）+ `#[ignore]` perf 骨架（`scrolling_a_long_transcript_is_cheap`）。三个坑：
  - `assert_fits` 必须**先 `trim_end`** 再量宽度：缓冲区里没写过的格子是空格，不 trim 就是「永远红」（反过来，真越界写的是非空白字符，trim 完依旧超限）。
  - 源码扫描用「切到第一个 `#[cfg(test)]` / `#![cfg(test)]`」当边界（本仓的测试都长在文件尾）；`view/testkit.rs` 整个文件就是 `#![cfg(test)]`，不切就会被当成产品代码。
  - 顺带修掉两处既有的 panic 路径：`state/mod.rs::transcript_rows` 的 `expect("上面刚填好")` 改成 `get_or_insert_with`；`app.rs` 的 `.expect("起 TUI 线程失败")` 改成**退回顺序输出模式**（与「终端接管失败」同一条退路）。
- **contract-v1（事件管道）**：`OutLine` 新增 `body` / `truncated` / `collapsed`（`OutLine::new` / `with_detail` 签名不变，既有构造点零改动）；`UiEvent::ToolDone` 多带 `body`（全文）；新增 `UiEvent::{ReasoningDelta,ReasoningContent}`。
  - ⚠️ **思考两个字段都不看 `streaming`**：引擎在「快照被整体改写」时会在**流式帧**里改发全量 `reasoningContent`（`llm_round::flush_stream_state`），照正文那套 `if streaming { delta } else { content }` 二选一会**整段把思考丢掉**。
  - 思考先按 `messageId` 记账（`thinking_blocks`，与 `assistant_blocks` 同一口径）但**不画**：PE 落地时只补渲染、不再改管道；切会话（`reset_transcript`）连表一起清。
  - 截断只在 `OutLine::with_body` **一处**做（上限 64 KiB）：两个地方各记一次「截断过没有」迟早不一致。
- **PA 工具块展开**：摘要行末尾 `… (Ctrl+O 展开)`；展开正文缩进 `INDENT + 2`（与 `⎿` 同列）、最多 20 行、尾部 `… 共 N 行，已显示前 M 行（Ctrl+O 收起）`。
  - 点击靠 `rows::build_marked` 报「哪条逻辑行可点」+ `RowsCache::mark_clicks` 换算视觉行号 → `view::render_transcript` 登记 `ClickTarget::ToolBlock(idx)`。
  - ⚠️ **展开 / 收起必须 `touch()`**（推进 `rev`）：否则行缓存命中，「展开了但屏幕不动」——最像「功能没反应」的那种 bug（用例 `toggling_a_block_invalidates_the_row_cache` 钉住）。
  - 展开态只活在内存里：切会话后新 transcript 每行都是默认折叠。
  - **历史也要带全文**（`history.rs`）：不然「切走再切回来」展开按钮就没了，与产品方案 §1.3 的「同一个投影」口径相背；顺手把历史工具结果的 `detail` 对齐实时行的 `ok · N 字符`。
  - `--no-tui` 侧保持现状（顺序输出仍打 80 字预览，对应 PA 第 7 步「不折叠不涉」）。
- **PB 输入编辑**：`Ctrl+Z/Y`（撤销 / 重做）、`Ctrl+←/→`（按词）、`Ctrl+Backspace/Delete`（按词删）、`Ctrl+K/U`（删到行尾 / 行首）、`Ctrl+Home/End`（文档首尾）。
  - 撤销栈存「整串 + 光标」（每步 clone 一次字符串；输入框最多几千字符，比 diff 补丁简单也不会错），上限 50 步；**提交 / `clear_input` 时清空**（否则 `Ctrl+Z` 会把已发出的内容抽回输入框）。
  - 合并口径：一次连续键入并成一步，**分界点是确定的**（空白 / 非词字符，或间隔 > 800ms）——只靠时钟的话单测只能真的睡 800ms。
  - 中文按词：**每个非 ASCII 字单独一词**（否则按词跳在中文里原地不动）；`.` `-` `_` `/` 都是分隔符，所以 `src/tui/view.rs` 是「按段」跳。
- **PC Esc 两次确认**：`state/interrupt_armed_ms: Option<i64>` + 5s 窗口；第一次只上膛并让 footer 显示 `⏸ 再按一次 Esc 取消回合`，第二次才发 `Action::Cancel`；`RunFinished` 与 `tick` 都会清位。⚠️ **既有用例 `ctrl_c_cancels_when_running_and_quits_when_idle` 的 Esc 断言随语义一起改**（这是 PC 的**目的**，不是回归）。
- **本批未做（用户选的推进顺序：W0 → W1 产品三步）**：技术侧 T1（`UiState` 拆分）/ T2（`app.rs` 拆分）/ T3（`SlashRoute`），以及 W2–W5 全部（PD diff / PE thinking 渲染 / PF 搜索 / PG 队列面板 / PH 重发 / PI 主题 / PJ 提醒 / PK 会话管理；T6 滚动选区修正 / T7 测试基建 / T5 渲染分块 / T8 主题数据化 / T9 收尾）。
  - ⚠️ contract-v1 的 `uiData` 透传与 `DiffBlock` **故意留在 W2-PD**：W1 至今没有消费方，先加就是两个「写了没人读」的死字段（`clippy -D warnings` 会直接红）。

**11.105 TUI 方案第二批：W2 三步（PD diff / PE 思考区 / PF 会话内搜索）** —— 验收：`cargo test -p virlen-cli --lib` **470 passed / 1 ignored**、`cargo clippy -p virlen-cli --all-targets -- -D warnings` 零告警、`cargo build -p virlen-cli` 通过。
- **PD 差异视图**：解析与排版搬到了 **`virlen-cli/src/diff.rs`**（不是方案里的 `tui/state/diff.rs`）。原因：`run/render.rs`（`--no-tui` 日志）要的是**同一份** `-`/`+` 排版，而 `run` 不能反向依赖 `tui`（现状：`tui/plain.rs` → `run`）；两处各写一份 parser 就一定会「界面显示 +18/-6、日志显示 +0/-0」。现在一份 `parse_edit_ui_data` + `unified_lines`，TUI 只上色加缩进（`view/diff.rs`）。
  - `OutLine.blocks: Vec<DiffBlock>`；`has_body()` = 有正文**或**有块（否则展开按钮不出现）。展开态**优先画 diff**，没有块才退回结果全文。
  - 统计写回**调用行**的 `detail`（`✓ edit_file  src/foo.rs  3 处 · +18/-6`）：结果行已经够长（预览 + 状态 + 字数），再挂一串数字就挤成两行。历史（`history.rs`）走**同一个**位置同一个解析器 —— 切走再切回来长得一样。
  - ⚠️ 字段名与引擎的 `uiData` 逐字对齐（`oldStartLine` / `oldString` / `replacedCount` / `fullPath` / `lineCount` / `existed`）：引擎改名而这里没跟上，症状是「展开后空白一片」，界面上看不出是解析失败。守卫在 `diff::tests`。
  - `write_file` 没有 `edits`：靠 `lineCount` + `existed` 给「新增 N 行 / 覆盖 N 行」。
- **PE 思考折叠区**：`LineKind::Thinking`（`text` 为空、正文在 `body`）+ `thinking_blocks` 从「字符串表」改成「**行下标表**」，一条消息一块、增量都写进同一行。
  - ⚠️ **位置是插出来的**：正文可能先到（思考与正文的增量交错），所以新行要 `insert_at(正文块下标)` 而不是 `push`，并且把 `assistant_blocks` / `tool_rows` / `thinking_blocks` 三张绝对下标表一起右移 —— 否则新一行之后正文增量会写到思考行里。
  - `Ctrl+T` / `/think on|off` 是**全局显示开关**（内容不删，只不画）；点 `▸ 思考（N 字）` 那一行才展单块（`ClickTarget::Thinking(idx)`）。
  - ⚠️ **`/think` 与 `/effort` 的别名撞了**：以前 `/think high` 就是设推理强度。现在的规则是「`on|off|true|false|1|0|show|hide` → 显示开关，其余 → 推理强度」，两个意思都是「思考」，不为它再占一个命令名（`commands::parse_think_arg`）。
  - 思考正文**不跑 markdown**：思考里常带草稿用的标记，渲染成正式排版会让人以为那是回答（与产品方案「纯文本档」同义）。
- **PF 会话内搜索**：`state/find.rs`（`FindState`）+ `Ctrl+F` / `/find <kw>`；查询词进搜索行（输入框内容**一点不动**），命中按内容重算。
  - 按键优先级：面板 > 交互 > **搜索** > 补全 > 输入框。搜索只吃「字符 / 退格 / ↑↓ / Enter / Esc」，其余键（`Ctrl+O` 等）照旧落下去 —— 搜索不该把界面冻住。
  - 跳转靠**视觉行**换算：`scroll = total - visual`（`scroll` 是「距底部行数」的语义没动），所以 `RowsCache` 多了一张 `line_start[t]`（transcript 下标 → 首个逻辑行）——⚠️ **transcript 下标 ≠ 逻辑行下标**（一条消息可能出好几行，思考还可能整块不画），拿错表跳转就会跳到别处。
  - 高亮**只改底色不改字符**（`t.fills` 为假时退回反显）：复制走的仍是同一份屏幕文本。
  - 首页（transcript 全空）按 `Ctrl+F` **不开**搜索行（那里没有消息区），只给一句提示。
  - `--no-tui`：`/find` 打一句「本模式请用 grep / 终端自己找」，不假装支持。
- **顺手同步的既有用例**：`commands::COMPLETIONS` 多了 `find` / `think` 两条 → `view/completion.rs::MAX_ROWS` 11→13（菜单里少一条命令，用户就以为那条命令没了）；`completion_selection_moves_and_accepts` 的死循环次数从写死的 10 改成「候选数」。
- **本批未做**：技术侧 T1/T2/T3 仍未开始（W2 技术面）；PG–PK 与 PI/PJ 未动。

**11.106 首页字标改块状艺术字 + 技术侧 T3（`SlashRoute`）+ W3 两步（PG 排队面板 / PH 消息级操作）** —— 验收：`cargo test -p virlen-cli --lib` **481 passed / 1 ignored**、`cargo clippy -p virlen-cli --all-targets -- -D warnings` 零告警、`cargo build -p virlen-cli` 通过。
- **首页字标**：换成块状 `VIRLEN`（6 行 × 46 列，`█ ╔ ═ ╝`）。
  - ⚠️ 这些字符全属**歧义宽度**：CJK 字体下终端按 2 列推进、ratatui 按 1 列（`view/mod.rs` 约定 #3）。字标是这一屏**唯一豁免**「撑满行最多 1 个」的地方 —— 它不撑满宽度、也不碰右侧保留列；代价是终端真按 2 列渲染时整幅会向右错开一倍宽（已与用户确认接受）。真需要分圆就上「启动时探针」（`CSI 6n` 量一个歧义宽度字符占几列），现在不做。
  - 顺带给「约定 #2」的口径**收窄到「撑满宽度的行」**：`view/tests.rs::padded_rows_avoid_ambiguous_width_chars` 先判 `reaches_right_edge`（内容顶到右侧保留区）再数歧义宽度字符。原来那条对首页也生效，块状字标一加就会撞红 —— 而它本来管的是「撑满行尾巴被推进保留列」。
  - 整幅**同一个样式**（accent + BOLD）：块状字本身成型，再切「左暗右亮」会横穿字形（旧 ASCII 字标的 `LOGO_SPLIT` 与 `split_mark` 随之删除）。
- **T3 `SlashRoute`（contract-v3）**：`commands.rs` 新增 `SlashRoute { Report, Ui, Act }` + `Slash::route()`，`match` **没有通配分支** —— 加一个变体不归类就编译不过；另有源码扫描钉住 `route()` 里不许出现 `_ =>`（否则「归类」退化成默认值）。
  - `Report` = `/help` `/status` `/usage` / 未知命令：文本改由**新文件 `tui/report.rs`** 生成**一份**，TUI 折成消息行（多行提示按 `\n` 拆）、`--no-tui` 直接打印。守卫：`tui/tests.rs::report_text_has_a_single_source`（`plain.rs` / `app.rs` 不许再直接调 `commands::help_text(` / `status_text(&` / `usage::report_for(`）。
  - `Ui` = `/compress`（无参）`/effort`（无参）`/think` `/find` `/copy` `/queue` `/retry` `/edit`：状态机本地处理；`Act` = 其余（含 `/model` `/sessions` `/settings` 不带参数 —— 候选要读库，状态机单靠按键流拿不到）。
  - **偏差**：`Ui` 类在 `--no-tui` 里**不全是**「本模式不支持」—— `/model` `/sessions` `/settings` 不带参数本来就有文本等价物（清单），`/compress` 无参用设置里的默认方式。面板只是呈现方式，清单是同一份数据的文本形态，把这些降级成「不支持」等于**退化**（北星 #4）。
- **PG 排队项面板**：`PickerPurpose::Queued` + `PickerAction::CancelQueued(i)`；入口三条（`/queue`、footer 的「队列 N（点此取消）」、`/queue` 别名 `queued`），确认 = 从 `queued` 里删掉并把文本**放回输入框**（`Ctrl+Z` 可撤销这次回填）。
  - ⚠️ 顺手修掉一个老 bug：忙时任何输入都被排进 `queued`，而 `take_next_queued` 是**直接把文本当提问发出去**的 —— 于是回合中敲的 `/new` `/status` 会在回合结束后变成发给模型的一句话。现在 `submit_input` **先解析命令**再判忙：`Ui` 类命令立即生效（`/queue` 正是为这一刻存在的），`Act` 类拒绝并说明「稍后再试」，只有真提问才排队。
- **PH 消息级操作**：`/retry`（重发上一条提问）+ `Ctrl+E` `/edit`（取回上一条提问改完再发）。
  - `/retry` 走与手敲回车**同一条** `start_turn`（回显 / `running` / 队列语义因此不可能分叉）；忙时按既有忙闸拒绝。
  - `/edit` **不删**旧消息：把那一行改成 `LineKind::UserEdited`，渲染时块尾标「（已编辑）」—— 用户要看得见自己改过哪一条（与 opencode 的 revert 语义相反，这里不抹历史）。
  - 取「上一条提问」时**跳过看着像命令的行**（`/status` 的回显也是 `User` 行）：把 `/status` 当问题重发没有任何意义（`key.rs::find_user_prompt`）。
  - 输入框里有草稿时 `Ctrl+E` **不默默盖掉**（提示先清空）—— 手滑一次不该让别人敲了一半的话蒸发。
  - `--no-tui`：`/retry` 在匹配命令**之前**就把文本换成「上一条提问」再走同一条回合链（重发的不是命令）；`/edit` 说「本模式没有输入框」。
- **顺手同步的既有用例**：`COMPLETIONS` 从 13 条涨到 16 条（`edit` / `queue` / `retry`）→ `view/completion.rs::MAX_ROWS` 13→16（少一条用户就以为命令没了），`complete("")` / `complete("q")` 的期望表跟着改（`/q` 现在先命中 `queue` 再是 `exit` 的别名）。

**11.107 W4 半步：主题数据化（T8）+ 产品 PI（`/theme` 与 `F1` 帮助浮层）** —— 验收：`cargo test -p virlen-cli --lib` **496 passed / 1 ignored**（481 → 496）、`cargo clippy -p virlen-cli --all-targets -- -D warnings` 零告警。
- **主题从常量变成数据**（`tui/theme.rs`）：`THEMES: OnceLock<Vec<NamedTheme>>`（内置 `dark` / `light` / `mono` 在前，外置 palette 按文件名序追加）+ `CURRENT: AtomicUsize`；`theme_names()` / `current_theme_name()` / `set_theme(name)`。
  - ⚠️ **偏差①**：`theme()` 仍返回 `&'static Theme`（方案 §4.4 写的是按值 `Theme`）。理由：表本身活在整个进程里，`&'static` 借用与按值返回在**调用点完全一样**（`let t = theme();` 一处不改），而 `Theme` 有 22 个字段、按值会让全仓 `fn foo(t: &Theme)` 的每个调用点补 `&` —— 收益为零。
  - ⚠️ **偏差②**：外置 palette 的落点是 **`<数据根>`**（`HostEnv::data_dir()`，与 `virlen.db` 同目录），不是方案里的 `~/.virlen/`。两种写法都认：单文件 `cli-theme.json` + 目录 `cli-themes/*.json`；目录遍历顺序不确定 → **按文件名排序**（否则 `/theme` 列表每次启动都可能变）；**内置名不许被同名外置覆盖**，同名外置只留第一个。
  - ⚠️ **偏差③**：键位覆盖表（`cli-keybinds.json`）**本次未做**：`state/key.rs` 的 `match` 是键位的唯一语义实现，覆盖表需要另做「原键位冲突」检测；PI 不依赖它，单独一步再上。
  - palette 解析口径（`parse_palette`，纯函数）：缺字段 = `dark` 那一档（只想改强调色时不必抄整张表）；**认不出的颜色 / 缺 `name` / 非 JSON 都报错**（静默退回默认会让用户以为「设了但没效果」）；颜色支持 `#rrggbb` / `#rgb` / `reset` / 基础 ANSI 名；`fills:false` 可关底色；键名与 `contract-v4` 对齐（camelCase：`codeBg` / `inlineCode` / `accentDim`）。
  - ⚠️ `load_palettes` **必须早于第一帧**（`theme()` 首次调用就把表 `OnceLock` 固定）；调用点在 `app.rs::run_tui` 开头。读不到 / 解析失败只记日志（`term::log`），不影响启动。
  - ⚠️ `set_theme` 是**全进程**开关：唯一的切换用例切完立刻切回（并行的渲染用例会读 `theme()` 比对颜色，不能在这几微秒里看到中间态）。
- **`/theme`**：`ThemeArg { List, Set }`；`List → Ui`（TUI 弹面板 / `--no-tui` 打清单）、`Set → Act`（真正换主题在 `app`，主题是进程级全局，状态机不碰）。面板：`PickerPurpose::Theme` + `PickerAction::SetTheme(name)` + `UiEvent::Themes { names, current }`（`app` 下发，状态机只存名字）；切完 `app` 重推一次主题表把面板关掉（候选里的「（当前）」已过期）。
  - ⚠️ **代价**（已知并接受）：`Set` 归 `Act` → 回合进行中 `/theme dark` 会被忙闸拒绝（「稍后再试」）。换成 `Ui` 就得让状态机改全局主题表，破坏「状态机不碰 IO / 全局」。
- **`F1` 帮助浮层**：`Key::Help`（`input.rs` 映射 `KeyCode::F(1)`）+ `view/help.rs`（居中圆角浮层，数据来自 `commands::KEY_HINTS` 四组 27 行：对话 / 输入 / 面板 / 鼠标）。
  - 它是**只读模态**：Esc / F1 / Enter 关，其余键一律吐掉（盖在消息区上却让字符漏进输入框，用户会以为输入坏了）；`Ctrl+C` / `Ctrl+D` 仍能退出（否则「帮助盖着时退不出去」）。
  - ⚠️ 它排在面板 / 授权**之后**：授权是安全闸门，`F1` 不许把它盖住（`state/tests.rs::help_never_covers_the_authorization_panel`）。
  - ⚠️ 24 行终端装不下 30+ 行键位表 → **截断 + 一句「窗口太小，其余键位见 /help」**（硬塞会把边框挤没）。键位列定宽 18，**一个歧义宽度字符都不放**（`↑↓←→` 全换成 `Up / Down`）；`commands` 的单测钉住四组顺序、分组连续、行宽 ≤ 62。
  - ⚠️ **`/help` 没有改成浮层**（方案 §5 PI 写的是「`/help` 也开浮层」）：`/help` 是 `SlashRoute::Report`，它的文本是 TUI 与 `--no-tui` 的**唯一一份**（T3），改成浮层会让两种模式的语义分叉。浮层入口只给 `F1`。
- **顺手同步的既有用例**：`COMPLETIONS` 16→17（`theme`）→ `view/completion.rs::MAX_ROWS` 16→17；`complete("he")` 现在多命中 `theme`（子串档，`help` 仍在前）；`input::tests::ignores_alt_and_function_keys` 里 `F1` 不再是 `None`。
- **本批未做**：PJ（标题 + BEL）、PK（会话管理）；技术侧 T1/T2（结构拆分）仍未开始。

**11.108 技术侧 T1（`UiState` 拆包）+ T2（`app.rs` 三拆）** —— 验收：`cargo test -p virlen-cli --lib` **497 passed / 1 ignored**（496 → 497，新增的是层禁扫描）、`cargo clippy -p virlen-cli --all-targets -- -D warnings` 零告警。
- **规模**：`state/mod.rs` 1949 → **450 行**（方案要求 ≤ 500）；`app.rs` 941 → `app/mod.rs` 492 + `app/ops.rs` 310 + `app/commands.rs` 165。新文件：`state/{transcript,editor,viewport,overlays}.rs`。
- **搬法（可复用）**：① 先按**行首标记**成块删（脚本，不手抄一千行）② 再按字段名正则改访问点（`self.scroll` → `self.viewport.scroll`）③ 剩下交给编译器（`no field` 就是漏改点）。
  - ⚠️ 正则唯一漏网形态是**跨行链式访问**：`self\n    .picker\n    .as_ref()`。`self\.picker` 匹配不到它，编译器报「method, not a field」才看得见。所以搬迁后**必须先 `cargo build` 再看错误**，不要凭「正则跑完就是完了」。
  - ⚠️ 成块删区域时，`impl` 块的收尾 `}` 很可能正好落在被删区间里（本次 `state/mod.rs` / `app/mod.rs` 各一次）—— 症状是「unclosed delimiter 指向文件末尾」。收尾时确认最后一个 `}` 还在。
- **组方法写在各文件里的 `impl UiState`**（跨文件 `impl` 合法，子模块能看见父模块的**私有字段**）：于是 24+ 个调用点零改动，`state/tests.rs`（2873 行）**一行未改**全绿。纯数据组（`TranscriptState` / `EditorState` / `ViewportState` / `OverlayState`）只装字段 + 组内私有方法。
  - 唯一例外：`state/tests.rs::find_close_keeps_the_scroll_position` 里 `st.scroll = 7` → `st.viewport_mut().scroll = 7`（字段搬进子结构后写法必须换；**断言一字未改**，且正好用上 contract-v2 承诺的访问器）。
- ⚠️ **`use super::*` 会把父文件的 `use` 一起传下去**：`HashMap` / `Rect` / `Line` / `VecDeque` / `json!` / `Map` 全是这样被子模块拿到的。精简父文件 import 的那一刻，报错**落在子模块**（「cannot find type `Rect`」出现在 `viewport.rs`），很容易误判成子模块缺东西。本次给三个新文件补了显式 import，父文件只为「子模块经 glob 取用」的项留 `#[allow(unused_imports)]`。
- ⚠️ **源码扫描护栏会跟着路径失效**：`tui/tests.rs::report_text_has_a_single_source` 里写死了 `["plain.rs", "app.rs"]`，文件一搬成 `app/` 立刻红（报的是「读不到源码」——如果扫描代码自己 `unwrap` 就会变成一条看不懂的 panic）。拆包时把扫描表扩到新文件，**覆盖面反而变大**。
- **层禁写成可执行断言**（新增 `tui/tests.rs::app_layers_do_not_leak`）：`app/ops.rs` 出现 `ratatui::` / `UiState`，或 `app/mod.rs` 出现 `save_setting(` / `apply_setting(` / `compress_session(` / `switch_model(&` / `report::` / `usage::` 即失败。
  - ⚠️ 扫描的是**源码文本**：注释里出现禁词同样会红（`ops.rs` 文件头原本写着「出现 `ratatui::` / `UiState` 即失败」，自己把自己钉住了）。文档注释要绕开字面量。
  - 允许的薄分派：`handle` 里的 `self.set_effort(..)` / `self.switch_model_to(..)` 不算违规（`handle` 的职责就是把 `Action` 转给 `ops`），所以禁的是**底层实现符号**而不是方法名。
- **contract 访问器**：`viewport_mut` / `overlays_mut` 已提供（后者当前无调用点 → `#[allow(dead_code)]` + 一行理由）；`transcript_mut` / `editor_mut` **未提供**（内容写入必须走 `push` / `insert_at` / `touch`，直改 `Vec` 会漏掉行缓存失效；输入框写入都在 `state/key.rs`）—— 方案 §4.2 的表已按现状标注。
- **`dispatch` 不做二次 `route()` match**：`app/commands.rs::dispatch` 保持「`report::report_text` 先试、再 `match cmd`」的形态 —— `report_text` 内部就是 `route() != Report` 判定；再按 `route()` 分一遍支等于把同一条命令写两遍。
- **本批未做**：T8 步骤 5（`cli-keybinds.json` 键位覆盖表）、T5/T9；产品侧 PJ/PK。

**11.109 W5 + 技术侧 T6/T4b/T7（PJ 注意力 · PK 会话管理 · 裁剪模型 · 事件对账 · selftest）** —— 验收：`cargo test -p virlen-cli --lib` **522 passed / 1 ignored**（508 → 522：PJ 3 / PK 3 / T6 5 / T4b 3）；`cargo test --workspace` 绿（core 1329）；`cargo clippy -p virlen-{cli,core} --all-targets -- -D warnings` 零告警。

- **PJ：标题靠 OSC 0，退出只能写回固定串** —— `term::title_sequence` / `restore_title_sequence` / `bell(n)` 全是可单测的纯函数式序列，真正写 stdout 只在 TUI 线程（与 OSC52 同一条「状态机不碰 IO」约定：`pending_title` / `pending_bell` 置位 → `tui_loop` 取出写）。
  - ⚠️ **Windows 没有可移植的「查询当前控制台标题」** → 退出时统一写回 `virlen-cli`，`/help` 与文档都得说明，否则用户以为标题被永久改了。
  - ⚠️ BEL 在 VS Code 集成终端 / 旧版 conhost 可能被静音，标题在部分终端被忽略 —— 验收只钉「序列发对了 + 退出恢复」，不把「听到声音」写成硬指标。
  - 标题的底座只在 `SessionChanged` 里写，且**仅当 `pending_title` 为空**（否则刚写的「✔ 完成」会被紧随的 `SessionChanged` 顶掉）；交互答完后按「还有没有排队交互」决定回底座还是继续「等待」。
- **PK：改名必须「先读再改」** —— `upsert_session` 是**整行覆盖**，凭空造 `Session` 会把工作目录 / 标签 / 参数一起清空。`rename_session` 因此是 `get_session` → 改 `title` → `upsert_session`，并置 `title_is_placeholder = false`（用户改过名后不许 AI 标题再覆盖）。
  - **导出读全量 `get_messages`**：`rt.messages` 只是尾部窗口（滚动分页用），拿它导会少一大半。格式：md（角色分段 + 工具输出放代码块）/ json（`{format, schemaVersion, exportedAt, session, messages}`，消息原样含 `uiData`）。
  - **`/delete` 两段式**：第一次只上膛（`OverlayState.delete_armed_ms`，5s 窗口，与 Esc 双击同一个手感），窗口内再来一次 / 或直接 `/delete confirm` 才发 `Action::DeleteSession`；删完 `activate(None)` 回首页。⚠️ 但与 `/new` 不同：这里**保留**一行「会话已删除 · 会话 … · 模型 …」确认（删除不可撤销，宁可让首页字标被顶掉一次，见 §11.98）。确认状态放在**状态机**（不落库），顺序模式和 TUI 各一份本地实现。
  - **忙闸拍板**：`/rename` `/delete` 忙时拒绝；**`/export` 放行**（只读 + 写文件，不改变运行状态）。
- **T6：`pinned` 是唯一「不裁」的病根解** —— `OutLine.pinned` 只在 `history::history_lines` 一处置位（它产出的每一行都是用户主动要看的），`trim()` 从最老的**未 pinned** 行开始丢。
  - ⚠️ **绝不丢最新一行**：全是 pinned 时若按「可丢的第一行」算，刚写进来的那行会被立刻裁掉（症状：发了消息却看不见）—— 循环里 `i + 1 == n` 直接 break，剩下的改名「不增长」并记日志。
  - `trim()` 改成「一次重排」：先算 `drop[]` 掩码，再一次 `drain` 出保留下标，三张下标表按 `shift[i]`（前 i 行里被丢几条）一次平移 —— 反复 `remove(0)` 是 O(n) 且每删一行都要修三张表，越写越容易漏。
  - 选区失效的唯一落点是 `UiState::touch()`（跨组门面；`TranscriptState::touch` 拿不到视口）。裁剪 / 前插之后还得 `refresh_find()`（命中表存的是 `lines` 下标），否则搜索会指错行。
  - `clamp_u16` 收到 `viewport.rs`：`i32 as u16` 在上界会绕回 0（表现：往上冲过头突然回到底部）。
- **T4b：事件分类表把「漏画」变成 CI 报红** —— `tui/sink/map.rs` 的 `HANDLED` / `IGNORED`（每条带理由）/ `FALLBACK` / `classify`；`sink.rs` 开头对 `Unknown` 记一条日志（每进程每种一次）再 return。
  - ⚠️ **`virlen-core` 没有导出事件类型清单**（`AgentEventType` 只在 TS 侧）→ 这张表是跨 crate 契约的**手抄本**；`tui/tests.rs::every_sink_branch_is_classified` 扫 `sink.rs` 的 `"evt" =>` 分支与表对账，漏登记即红。
- **T7：退出序列改成纯函数才能跨平台断言** —— Windows 上 `DisableMouseCapture` / `EnableMouseCapture` 走 `execute_winapi`、**不写任何字节**，所以「捕获字节断言顺序」只能看到半条序列。改成 `ModeOp { MouseOff, AltScreenOff, PasteOff, CursorShow }` + `leave_plan()`（纯函数，`MouseOff` 必须第 0 位）+ 执行器，两个平台断言同一份计划。
  - 渲染入口也收成一份：`view/draw.rs::frame_text(st, w, h)`（非测试代码，失败返回空表、不 panic），`view/testkit.rs::frame_rows` 转调它，`--tui-selftest` 也用它 —— `testkit` 是 `#![cfg(test)]`，runtime 用不了。
  - `chat --tui-selftest <script.json>`：只驱动**状态机 + 渲染**（不碰引擎 / 库 / 终端），支持 `key` / `paste` / `event` / `expect`，`row:N ` 前缀只在该行里找；帧 dump 落临时目录（失败时按输出里的路径翻）。
  - `VIRLEN_CLI_TUI_STATS=1` → 每 60 帧记 `frame / rows_builds / scroll / max_scroll / view_rows`（`rows_builds` 的 `#[cfg(test)]` 因此摘掉）；`view` 里不加任何条件分支。
- **本批未做**：golden 帧（T7 第 2 步）、T9 profiling 数字、`cli-keybinds.json`。

**11.110 技术侧 T5：渲染分块收口（`rows.rs` → 编排层 + 三个块）** —— 验收：`cargo test -p virlen-cli --lib` **528 passed / 1 ignored**（522 → 528：T5 新增 6 例）；`cargo test --workspace` 绿；`cargo clippy -p virlen-cli --all-targets -- -D warnings` 零告警（新文件过 rustfmt）。

- **落点**：`view/rows.rs`（编排：`build` / `build_marked` / `Built` / `measure` / `line_height` / `gap_between` / `body` / `paint_hits`）+ `tool_block.rs`（摘要 / 结果 / 展开正文与 diff / 实时输出尾部）+ `message_block.rs`（用户块 / 助手正文 / 思考区）+ `plain_block.rs`（提示 / 错误 / 顶部历史提示）。非测试行数：157 / 143 / 115 / 31。
- **`INDENT` / `INDENT_BODY` 搬到 `view/mod.rs`**：`diff` 与三个块都要用它们，块不能反向依赖编排层（`diff.rs` 的 `use` 也跟着改）。
- **新增 `LineKind::is_tool()`**：四种工具行一次分派。不是为了好看 —— 那个四选一的 `match` 分支被 rustfmt 拆成四行后，编排层又爬回 160+ 行；写成 `if line.kind.is_tool() { … } else { match … }` 多出 4 行但挣回 8 行。
- ⚠️ **空行规则唯一变更：`User → User` 从两行空行变一行**。旧实现是「用户块后无条件补一行」+「用户块前非空再补一行」双写，`/retry` 与命令回显（`echo_command` 也是 `User` 行）会撞出双空行。现在一切留白只由 `gap_between(prev, next)` 一条 bool 决定：`prev` 是用户行 → 补；`next` 是用户行 / 助手正文 → 补；其余不补。`User→Assistant` 的一行**没变**（原本由块尾那一行提供，现在由 `gap_between` 提供）。
- **空行矩阵用例是这一步真正的产出**：`gap_matrix_is_pinned` 把 12 种组合钉死（`Tool→Tool` 不留、`Tool→Assistant` 留、`None→*` 不留），以后加一种 kind 编译器会提醒补矩阵。
- **块自己的用例跟着文件走**（`expanded_body_is_indented_and_capped` / `thinking_body_stays_raw` / `edited_mark_sits_on_the_last_row_and_fits`）：留在 `rows.rs` 就会因为 `pub` 可见性把内部函数（`summary_row` / `expanded_body`）无谓放开。
- **`measure` / `line_height` / `paint_hits` 坚决不搬**：前两个与 `Paragraph::line_count` 逐字一致（`RowsCache` 的命门，差一行 = 滚动整体偏一行），最后一个与 PF 的命中底色是同一份实现。
- 顺手：`--tui-selftest` 的 `parse_event` 新增 **工具三帧**（`tool_start` / `tool_output` / `tool_done`，缺省字段兜底）—— 否则「工具块长相」只能靠单测，selftest 里造不出真行。

**11.111 技术侧 T7 收尾：golden 四帧 + perf gate** —— 验收：`cargo test -p virlen-cli --lib` **529 passed / 2 ignored**（528 → 529：golden 用例；ignored 从 1 变 2：多了 perf gate）；`cargo test -p virlen-cli --lib -- --ignored` 两条 perf 用例合计 0.03s；`cargo test --workspace` 绿；`clippy` 零告警。

- **四帧**：`src/tui/view/golden/{home,chat,permission,models}.txt`（100×26，LF），对应 `view/tests.rs::golden_frames_match_snapshots`。重写：`VIRLEN_CLI_TUI_GOLDEN=update cargo test -p virlen-cli --lib golden`（**同一个用例两种模式**，不另设 `#[ignore]` —— 两条路写一份代码，必有一边忘更新）。
- ⚠️ **golden 用例必须放 `view/tests.rs`，不能放 `view/golden.rs`**：`tui/tests.rs` 的两条纪律扫描（`view_does_not_parse_json` / `no_panic_paths_in_tui`）按「`view/` 下所有 `.rs`」扫源码，只按**文件名** `tests.rs` 跳过；golden 用例要造 `json!` 事件载荷，放进新文件会直接把两条扫描打红（实测过一次）。给扫描器开白名单不是选项 —— 白名单一开，以后把生产代码搬进去也没人发现。
- **帧稳定四条**：① workspace 用字面值 `src/virlen-cli`（否则快照里是开发机的真 cwd，`view/tests.rs::state()` 就是真 cwd，不能复用）② `RunFinished.elapsed_ms = 4200` → 快照里是 `用时 4.2s` ③ `st.frame` 恒 0（`⠋` 取第 0 帧，不锁 spinner）④ 不锁上滑回补场景（`pinned` 行数随会话历史变，contract-v5）。
- **已知噪声**：`home.txt` 带 `CARGO_PKG_VERSION`（首页右下角版本号），**版本号一变就重写一次**；这是刻意保留的 —— 把版本号从帧里挖掉，就得在渲染层加一条「只有测试环境才…」的分支，比为换版本跑一次 update 更差。
- **跨机换行**：快照按 LF 写；别的机器 `core.autocrlf=true` 会 checkout 成 CRLF，所以只在**比对时**做 `replace("\r\n", "\n")`，不动落盘格式。
- **perf gate**：`one_frame_of_3000_lines_is_under_300ms`（`#[ignore]`，与 T0 的 `scrolling_a_long_transcript_is_cheap` 同一口径：只抓「退化一个数量级」，不做微基准）。

- **补记（2026-12-08，CI 红过一次）：快照里别钉版本号** —— `home.txt` 第 26 行右下角是
  `env!("CARGO_PKG_VERSION")`，每次发版改版本号这条快照就必红（`1.1.69 → 1.1.72`）。版本号不是布局，
  没有评审价值，所以**比对前把实际帧里的当前版本串换成 `VERSION_PLACEHOLDER`（`<VERSION>`）**，快照里也写占位符；
  `VIRLEN_CLI_TUI_GOLDEN=update` 写出来的也是占位符。这样发版不需要再重写快照。反过来验证过：把快照改回
  `1.1.69` 而实际是 `1.1.72` 仍然会红（占位符替换不是空转）。

**11.112 技术侧 T9 收尾：profiling 数字（release 实测）+ 依赖决策复核** —— 验收：`cargo test --manifest-path src-tauri/Cargo.toml -p virlen-cli --lib` **529 passed / 2 ignored**（数字不变：本步只在两条 perf 用例里加打印与一条断言，不新增用例）；`clippy -p virlen-cli -p virlen-core --all-targets -- -D warnings` 零告警；依赖结论复核见 `docs/cli-tui-tech-plan.md` §8（无变化）。

- **复现命令**（仓库根 `E:/code/virlen/virlen-app` 下没有 `Cargo.toml`，必须带 `--manifest-path`）：
  `cargo test --manifest-path src-tauri/Cargo.toml --release -p virlen-cli --lib -- --ignored --nocapture`
- **实测（2026-12-06 · release，Windows 10 / 本机）**：

  | 口径 | 数字 | 怎么看 |
  |---|---|---|
  | 3000 行首帧（构建行缓存 + 24 行切片） | **2 ms** | `[perf] 3000 行首帧…` |
  | 2000 次滚轮帧（上+下各 1000） | **合计 <1 ms（≈0.5 µs/帧），`rows_builds` 增量 0** | 同上条目 |
  | 整帧渲染 · 纯滚动帧（selftest 100×30） | **≈0.49 ms/帧** | 差值法（1001 帧 − 1 帧）/ 1000 |
  | 整帧渲染 · 每帧内容都变（流式 / 新消息） | **≈2.75 ms/帧** | 同上 |
  | 进程启动 + 读脚本（一次性） | ≈14 ms | n=1 的墙钟 |

- **结论一：滚轮永远不重排，这条现在是断言而非印象** —— `scrolling_a_long_transcript_is_cheap` 里记下 `built = rows_builds()`，滚 2000 次后 `assert_eq!`。滚动帧的成本只剩「切片 + 整帧渲染」（0.5 µs + 0.5 ms），与对话长度无关；`VIRLEN_CLI_TUI_STATS=1` 在真终端里看到的 `rows_builds` 增量同样应为 0。
- **结论二：内容变更帧随行数线性，2.75 ms/3000 行来自「全量重排」而非渲染** —— `transcript_rows` 的失效条件是 `rev` 变，一变就走 `rows::build_marked` + `measure`（整段）；3000 行下 2.7 ms 量级仍远低于 100 ms 的重绘节流与 16 ms 帧预算，所以**这一步不做增量重排**。什么时候该做：单帧超过 ~8 ms（约 1 万行且每帧都在流式追加）时再上「按 `rev` 分段缓存」，否则只是把一份正确实现拆成两份。
- **整帧渲染的固定成本 ≈0.5 ms/帧**（100×30）：这是 selftest 的 `frame_text`，含 TestBackend 构造 + 30 行取 cell（比真终端多一步「把格子拼成字符串」），所以量到的是**上界**；真终端的 `tui.draw` 换成 diff + 写 stdout，同一量级。
- **未做的部分（如实登记）**：协议里的「真终端连续滚轮 100 次 + `VIRLEN_CLI_TUI_STATS=1` 手验」**本环境无交互终端，未跑**。它验证的是同一件事（滚动不重排 + 每帧耗时可接受），而上面两条已由 release 用例与 selftest 卡死；剩余价值只在「conhost 上写字节的耗时」，属于 §11.75 / §11.82 那一类终端侧坑，本步不覆盖。
- **顺手加固**：两条 perf 用例都加了 `eprintln!` 打印（`--nocapture` 才可见），这样「一条命令复现性能结论」不只是能过/不能过，还能拿到数字；用例总数与 `ignored` 数因此不变。
- **依赖复核**：§8 六行结论逐条对代码核对无变化（`base64` 仍手写且单测钉着标准表、`markdown` 仍 `view/markdown.rs` 手写、`match_files` 仍是子串、无 `portable-pty`、ratatui/crossterm 版本未动）。

**11.113 技术侧 T8 步骤 5：键位覆盖表（`<数据根>/cli-keybinds.json`）** —— 验收：`cargo test -p virlen-cli --lib` **538 passed / 2 ignored**（529 → 538：新增 9 例）；`clippy -p virlen-cli -p virlen-core --all-targets -- -D warnings` 零告警；`cargo test --workspace` 绿。

- **落点**：新文件 `tui/keybinds.rs`（`ACTIONS` 名字表 / `parse` / `build` / `apply` / `rewrite_keys` / `load` / `parse_key_name`）；接线三处：`input.rs::map_key`（归一化后查表）、`app/mod.rs::run_tui`（第一帧前 `load`）、`view/help.rs`（`F1` 浮层按覆盖改写键名）。
- **语义只有一条：`Key → Key` 替换** —— `state/key.rs` 的语义 `match` 一行未动（它是唯一实现）。`input.rs` 原来的 `map_key` 改名为私有 `normalize`，`map_key = keybinds::apply(normalize(k))`。
- **哪些能改、哪些不能**：`ACTIONS` 只列非文本输入的动作（滚动 / 取消 / 工具块 / 搜索 / 撤销 / 按词移动 / 删到行尾行首 / 帮助 / 退出 …）；新键**禁止**是输入命脉键（`Enter` / `Newline` / `Tab` / `Backspace` / `Delete` / 任意普通字符）—— 那是 fail-closed：抢走 `Enter` 或 `j` 等于把输入框改坏，宁可报错也不让配。
- **旧键必须失效**：`scrollUp: ctrl+u` 后 `PgUp` 不再上翻（否则一个动作两个键）。实现靠插入顺序：先 `旧键 -> None`，再 `新键 -> 动作的默认键`，后者覆盖前者 —— 「A 的新键正好是 B 的默认键」也自然变成「B 跟随被接管」。
- **冲突 = 抢占别人的默认键，不是错**：双方**互换**键（`scrollUp: ctrl+u` + `killToStart: pgup`）一句警告都不出；只有单方面抢占才警告，文案把双方都点名：
  `键位覆盖：Ctrl+U 原本是「删到行首」（killToStart），已被「上翻一页」（scrollUp）占用；还需要它的话，请把它也映射到别的键`。
- ⚠️ **提示进消息区，不进 stderr**：备用屏全屏接管后，进屏前写的 stderr 会被第一帧清掉；所以冲突 / 配置错误在 `run_tui` 里变成 `UiEvent::Notice`（启动时第一屏就能看到）。无冲突时**不**提示（每次启动一句「已生效」就是噪音），只写 `%TEMP%\virlen-cli-tui.log`。
- ⚠️ **整份不生效而不是静默退回默认**：坏 JSON / 未知动作名 / 未知键名 / 值类型不对 / 绑到命脉键，任何一条都让整份配置作废并报一行错（带文件名）—— 静默退回默认会让用户以为「设了没效果」（与 `parse_palette` 同口径）。唯一不报错的是「指回默认键」（= 没改，不记成覆盖）。
- **`F1` 浮层跟着改**：`rewrite_keys` 把浮层里的默认键名换掉（禁用显示 `(禁用)`，按名字长度降序替换以免短名切碎长名）。`/help` 的**文本**仍是默认键位（它是两种模式的唯一一份，plain 模式没有键盘映射）—— 这是登记的偏差，以 `F1` 为准。
- ⚠️ **键名这层是唯一源**：`selftest::parse_key` 的实现搬进 `keybinds::parse_key_name`（`Result` 版），`--tui-selftest` 脚本、`cli-keybinds.json`、`F1` 浮层三个入口用同一张名字表；名字集与 `input.rs::normalize` 的可达集**逐一对应**，认不出的名字在配置里直接报错（“配了也用不上”的宽容一律不要）。
- **文档示例订正**：技术方案 §4.4 原示例写的 `"cancelTurn": "esc esc"` 是实现不了的 —— 覆盖表只能换「哪个键」，**双击语义属于动作**（Esc 按两次取消回合）；想换就写单个键，双击仍然有效。§4.4 已改成 `"esc"`。
- **未做的部分**：真终端手验（写一份 `cli-keybinds.json` → `chat` → 按新键看效果）**未跑**（本环境无交互终端）；覆盖链路的每一段（解析 / 建表 / 替换 / 警告文案 / 读文件）都有单测，缺的只是「跨进程接一次真实终端」这一步。
- ⚠️ **测试不能装全局表**：`TABLE` 是 `OnceLock`，装一次就撤不掉；用例里装它会随机弄挂 `input.rs` 的 `Ctrl+U` 断言。所以核心逻辑全部做成接受 `&Table` 的纯函数（`rewrite_keys_with` / `apply_key_with`），只有 `load` 负责装。

**11.125 行缓存只认 `rev`，而写入点不推 `rev` —— 按键写进来的内容永远不上屏** —— 验收：`cargo test -p virlen-cli --lib` **543 passed / 2 ignored**（538 → 543）；`clippy -p virlen-cli --all-targets -- -D warnings` 零告警。

- **症状（三处，都是同一根因）**：① 提交后**自己那一句不出现在屏幕上**，要等引擎第一个事件回来才出现；② `/copy` 的回显、`Ctrl+C` 清空草稿的「输入已清空」、忙时「已排队 N 条」这类**纯按键产生**的行**永远不出现**（等到下一次内容变化才迟到地上屏）；③ `/find` 的命中高亮不显示。
- **根因**：`RowsCache` 的失效条件只有 `(width, rev, spin)`，而 `rev` 原先**只在 `state/event.rs::apply` 入口那一处** `touch()` 推进 —— 按键路径（`start_turn`→`push`、`/copy`→`push`、`find_open/find_push/find_next`→高亮）根本不走 `apply`。`apply_key` 只置 `dirty`，于是「该重画」成立、「缓存该失效」不成立。538 条用例没有一条踩到：造内容全走 `st.apply(UiEvent::…)`，检查按键结果的用例又只读 `st.transcript()`（数据）而不是帧。
- **第二条（顺带修的）**：`apply` 原来无条件 `touch()`，而 `UiState::touch()` 顺手把鼠标选区清掉 —— `Usage` / `ContextUsage` 这类**纯计数事件每帧都来**，于是「回合进行中拖选一段复制」必然失败（拖选是 TUI 里唯一能选中正文的手段，终端原生选区已被鼠标捕获吃掉）。
- **修法**：**内容写入点自己推进版本号** —— `TranscriptState::{push, insert_at, prepend, clear}`，以及 `apply` 内的原地改写（`append_assistant` / `set_assistant` / `finish_tool_row` / `tool_tail`）、`UiEvent::Themes`（行里带颜色）、`find_{open,close,push,backspace,next,prev}`（高亮是画进行里的）；`apply` 末尾只按「`rev` 变了没有」决定要不要作废选区。
- ⚠️ **纪律：凡 `rows::build` 读到的状态，都必须进缓存键或自带 `rev` 推进** —— 内容、折叠位、思考开关、实时输出尾巴、搜索命中、主题色。漏一个的症状不是「少画一行」，而是「新内容压根不上屏」，而屏幕上「什么都没发生」是最难自查的一类。
- **回归**：`view/tests.rs` 新增 `the_submitted_prompt_is_visible_in_the_same_frame` / `a_key_driven_notice_is_visible_in_the_same_frame` / `the_find_highlight_invalidates_the_row_cache` / `counter_only_events_keep_the_mouse_selection`（全部是**帧级**断言 + `rows_builds` 计数，不是读数据模型）。
- **另一处（同批）**：`keybinds::build()` 现在拒绝「两个动作绑到同一个新键」。此前是后写覆盖先写 —— 一个动作**静默失效**，而 `conflicts()` 会跳过「双方都在 `moved` 里」的情况，一句警告都没有；与「认不出的一律整份报错」的既有口径也不一致。用例：`two_actions_on_the_same_new_key_are_rejected`。
**11.126 TUI 第二批 review 修复（路径类提问 / 帧内 O(n) 扫描 / 压缩取消 / OSC52 上限）** —— 验收：
`cargo test -p virlen-cli --lib` **549 passed / 2 ignored**（543 → 549）；`-- --ignored`（perf 骨架）
2 passed；`clippy -p virlen-cli --all-targets -- -D warnings` 零告警；golden 四帧未变。

- **① 以 `/` 开头的正文被当成「未知命令」吞掉**：`/etc/hosts 是什么意思`、`/a/b.rs 解释一下` 这类
  **提问**以前一律走 `Slash::Unknown` → 回一句「未知命令」，用户根本问不出去。修法在解析层
  （`commands::is_command_name`）：命令名只可能是字母 / 数字 / `-` / `_` / `?`，**带 `/` `\` `.` `:` 的
  一律当正文**（单独的 `/` 仍算命令，提示用法比把一句 `/` 发给模型好）。`/retry` `/edit` 的
  「跳过命令回显行」判据因此不需要特判：路径类正文本来就 `parse_slash → None`。
- **② 每帧 O(行数) 扫「有没有运行中的工具行」**：`transcript_rows` 决定 spinner 帧是否参与失效时要
  全表 `any(kind == Tool)`（3000 行每帧扫一遍）。改成**派生缓存 key 在 `rev` 上**
  （`TranscriptState::has_running_tool`）：内容不变就命中（两次整数比较），内容一变才重算。
  **不手工增减计数器** —— 那种计数器在 `trim` / `prepend` / 原地翻状态任一处漏掉，症状就是
  「spinner 永远不转」或「工具早结束了还每 100ms 全量重排」，而派生值没有这个失败模式。
- **③ 压缩期间「停止」无响应**：主循环对 `compress_session` 是**阻塞 await**（AI 摘要 = 一次模型
  调用，几十秒），期间收不到 `act_rx`；而状态机在压缩中把 `Ctrl+C` 当成**退出**、`Esc` 什么也不做。
  修法：`compress_session` 收 `&CancellationToken`（以前自己造一个永远不取消的），令牌放在
  `Chat::compress_cancel`（`Arc<Mutex<CancellationToken>>`，**每轮 `reset` 一个新令牌**），
  **TUI 线程**在「压缩中 + `Action::Cancel`」时直接置位 —— 主循环不用先醒过来。
  取消**不是失败**：core 在落库前返回，上下文一字未改，界面只回「已取消压缩」，不弹错误条
  （与桌面端 §11.84 同语义）。状态机侧 `running` → `busy()` 两处（`Esc` / `Ctrl+C`）。
- **④ 两处无界载荷**：`tool_tail` 超限裁剪以前每个 chunk 都 `chars().rev().take().collect::<Vec<_>>()`
  再重建整串（流式高频输出下持续分配抖动）→ 改「`char_indices` 找切点 + `drain` 原地移位」；
  `/copy all` 的 OSC52 载荷**没有上限**（长会话可达几百 KB，个别终端会截断 / 卡住 / 吐字到屏幕）→
  截到 `CLIPBOARD_MAX_CHARS`（10 万字符）并在回显里写明「原文 N 字符，已截断」。
- **回归**：`commands::path_like_input_is_a_prompt_not_a_command` /
  `state::path_like_prompt_starts_a_turn` / `state::spinner_only_repaints_while_a_tool_is_running` /
  `state::cancel_keys_work_while_compressing` / `state::tool_tail_keeps_the_tail_and_cuts_on_char_boundaries` /
  `state::copy_all_is_capped_and_says_so`。
- **未做的**：压缩的取消只有「令牌置位」一条路，**真终端手验未跑**（本环境无交互终端）：要验的是
  「AI 摘要进行中按 Esc 两次 → 秒回『已取消压缩』→ 上下文占用不变」。

**11.127 引擎发了、界面没动静（事件消费闭环）+ 终端集成三件（CSI 2026 / 原生剪贴板 / 工具耗时）** —— 验收：
`cargo test -p virlen-cli --lib` **575 passed / 3 ignored**（549 → 575）；`-- --ignored`（perf 骨架 + 原生剪贴板自检）
3 passed；`cargo test -p virlen-core --lib` **1345 passed / 4 ignored**（1343 → 1345）；
`clippy -p virlen-cli --all-targets -- -D warnings` 零告警；golden 四帧**只有 1 行变**（chat 帧的工具结果行多了 `· 4.2s`）。

- **症状**：引擎在重试（`retrying`）、模型正在生成工具参数（`tool_progress`）时，TUI 的界面上**什么都没有**。
  桌面端两处都有提示（`RetryingBanner` / 「正在写入 · 1.2k 字符」），CLI 端一条都没有。
- **根因一（守门只做了一半）**：`tui/tests.rs::every_sink_branch_is_classified` 只校验「`sink.rs` 有分支 →
  表里登记」，**不校验「引擎会发 → 表里登记」**。于是 `retrying` 落进 `Class::Unknown` → `map::note_unknown`
  往 `%TEMP%\virlen-cli-tui.log` 写一行 → `return`（`sink.rs`）。界面上什么都没发生，日志没人看。
- **根因二（登记了但理由写错）**：`tool_progress` 在 `IGNORED` 里，理由写的是「工具实时输出走 raw
  `agent:tool-output`」—— 把「**模型正在累积工具参数**」(`{index,name,chars}`，`llm_round.rs` 的
  `StreamEvent::ToolArgsProgress`) 与「工具正在跑、正在吐输出」混成了一件。**理由门槛比条目本身更重要**：
  它决定后人能不能分清「故意」与「忘了」。
- **修法 0（先补门，再补功能）**：core 新增 `agent/event_types.rs`，`AGENT_EVENT_TYPES` 由**源码扫描自检**
  （扫 `AgentEvent::new(` 的第一个 `snake_case` 字面量 + `AgentEvent::error(`，跳过本文件与测试段）保证与 emit 点
  逐项相等 → 漏补常量时 **core 自己红**。CLI 侧补方向 2 的断言（清单 ⊆ `HANDLED ∪ IGNORED ∪ FALLBACK`），
  并把 `IGNORED` 的理由检查从「长度 ≥ 6」提到「长度 ≥ 12 且必须归入某一类（重复 / 没有额外信息 / 无信息量 /
  不需要 / 字段）」—— 弱约束，真正的把关仍是评审，但「走别的通道」这种写法现在会被点名。
  `vision_image_created` 顺带补进 `IGNORED`（注入的图片消息角色 `vision_image` 在历史与界面一律跳过）。
- **修法 A（`retrying`）**：`RetryState { attempt, max, deadline_ms, error }`，倒计时用**绝对截止时刻**
  （`now + delayMs`，重绘节拍抖动不累积误差）；`apply()` 入口「**任何非 `Retrying` 事件都清空**」
  （与桌面端 `event-handler.ts` 逐字对齐 —— 连 `Usage` 这种纯计数帧也算「这次重试过去了」）。
  footer 左区**替换**「思考中 Ns」：`正在重试 2/5（3s 后）`（全角括号 = 确定 2 列，不用 `⚠` / `·`）；
  三级宽度降级纯函数 `retry_label`（全形 → `重试 2/5` → 不画）。**不写窗口标题**：重试 3 次会闪 3 次系统标题，
  而恢复要靠别的路径（标题通道归 PJ 的注意力提示）。
- **修法 B（`tool_progress`）**：footer 在「思考中」**之后追加** `正在写入 edit_file（1.2k 字符）`；
  清空点 `ToolStart` / `ToolDone` / `RunFinished` / `Compressing(true)`；优先级低于 retrying。
  字数格式 `count()` 从 `state/event.rs` 提到 `state/mod.rs`：**同一个数在两行必须同一口径**。
- **修法 C（工具耗时，与原方案的一处偏差）**：方案原打算在 `sink.rs` 里用 `Mutex<HashMap<String, Instant>>`
  自己计时；实读代码发现**引擎已经量好了**（`tool_executor.rs` 把 `step.started_at` 的差值写进
  `message.elapsedMs`，落库字段与历史同一份）。于是改成**直接读 `elapsedMs`**：省掉一份内存表，历史回放
  （`history_lines`）与实时路径自动同一个数，也不用担心事件乱序时配对错。没有 `elapsedMs` 就不显示
  （不是 `0.0s`）。detail 变成 `ok · 1.2k 字符 · 4.2s`，`elapsed_text` 上限 6 列（`0.4s` / `12s` / `1m02s` / `3h07m`）。
  ⚠️ **不做「运行中实时秒数」**（与 pi 的差异）：每 100ms 改一次工具行的 `detail` 会 `touch()` 整段行缓存，
  把 T9 的「纯滚动帧 0.49ms / `rows_builds` 增量 0」打回去。运行中已有 spinner + 实时输出尾部，信息够。
- **修法 D（CSI 2026 逐帧同步输出）**：`term.rs` 新增 `SYNC_BEGIN/END` 与 `run_synced`（成对性收在**一处**，
  闭包返回 `Err` / 提前 return 也一定写 end）。`draw` 把 `autoresize + draw` 包进去 —— `view::mark_full_repaint`
  每帧重写整屏，没有它终端会在两批写入之间取帧（流式时撕裂 / 闪烁）。⚠️ **begin/end 的 IO 错误不进 `fails`**：
  否则「不认 2026 的终端（conhost）」会被判成连续绘制失败 → 误降级到顺序输出模式；决定降级的仍然只有 `draw`。
  逃生阀 `VIRLEN_CLI_NO_SYNC_UPDATE=1`。不支持的终端丢弃未知私有模式，**不卡住**（2026 只是「暂缓渲染」提示）。
- **修法 E（原生剪贴板 + 诚实回显）**：新文件 `tui/clipboard.rs`，Windows 走 `CF_UNICODETEXT`
  （`OpenClipboard` 被占用时 3×20ms 重试 → `EmptyClipboard` → `GMEM_MOVEABLE` + UTF-16LE(含 NUL) →
  `SetClipboardData`；成功后句柄归系统，只在失败分支 `GlobalFree`），失败退 OSC52；其余平台保持 OSC52。
  **回显改由 IO 完成方回灌** `UiEvent::CopyResult { chars, total, outcome, report }`：以前那句「已复制 N 字符」
  是状态机**排队时**就写死的 —— conhost 不实现 OSC52，拖选复制会静默无效却报成功。三档文案：
  `已复制 18 字符` / `已发送 OSC52（18 字符，终端不支持时不生效）` / `复制失败：<原因，截 30 字>`；
  `total > chars` 时补「原文 N 字符已截断」。回显去处由 `CopyReport` 定（拖选 → footer，`/copy` → 消息区）。
  依赖 `windows-sys 0.61` **已在 lockfile**（GUI 侧同一套 API），只加在 `virlen-cli`。
- **修法 F（`/sessions` 可搜索）**：`PickerPurpose::filterable()` 的 `matches!` 加上 `Sessions`；构建
  `PanelList` 处要显式 `.filterable(...)`（`open_session_picker` 原来没传这个开关 —— 只改 `filterable()`
  不够，面板照样不吃字符）。
- **修法 G（kill ring / `Ctrl+Y`）**：`EditorState` 新增 `kill_ring: Vec<String>`（上限 10）与 `kill_run`；
  四个删除点（`Ctrl+U` / `Ctrl+K` / `Ctrl+Backspace` / `Ctrl+Delete`）压入；**累积口径按 readline**
  （同一段连续操作合并成一条：向左删 prepend、向右删 append），判据是「上一次动作就是 kill」——在
  `snapshot()` 开头统一清 `kill_run`、`push_kill()` 重新置位，**不用时钟**（单测能断言）。
  `Ctrl+Y` 粘回最近一条，`snapshot(false)` 所以能被 `Ctrl+Z` 撤销。
  ⚠️ **键位冲突的处理**：`Ctrl+Y` 原先绑的是「重做」，本轮按 readline 口径让给 yank，**重做改到
  `Ctrl+Shift+Z`**（跨平台取大写 `Z`：Windows 由 `ToUnicodeEx` 的大小写决定，Unix 带 CSI-u 时同样）。
  老终端不区分 `Ctrl+Shift+Z` 与 `Ctrl+Z`（都送 0x1A），那里重做退回撤销 —— 这是有意的取舍，记在这里。
  `keybinds` 的动作表 / 键名表 / 显示名三处一起改，`F1` 浮层自动跟着变。**不做 `Alt+Y`（yank-pop）**：
  多数终端把它送成 `ESC y`，与「Esc 上膛取消回合」冲突。
- **修法 H（上下文分级 + footer 字形）**：`ctx N%` 按 `>=90` error+BOLD / `>=70` warning / 其余 faint；
  ⚠️ **阈值只影响颜色**，压缩闸门是 core 的 `COMPRESS_MIN_RATIO = 0.4`，两者别混。footer 的
  `⏸ 再按一次 Esc 取消回合` 里 `⏸`（U+23F8）是**歧义宽度**字符，而 footer 是撑满宽度的行 → 去掉图标
  （warning 色已经足够区分）。
- **回归**：core `event_types_match_emit_sites` / `manifest_is_sorted_and_unique`；CLI
  `every_engine_event_is_classified`；state `retrying_shows_attempt_and_countdown` /
  `any_other_event_clears_retrying` / `retrying_does_not_survive_the_turn` / `retry_text_degrades_to_the_short_form` /
  `tool_progress_shows_in_the_footer` / `tool_start_clears_progress` / `tool_detail_carries_the_elapsed` /
  `no_start_means_no_elapsed` / `elapsed_text_is_compact` / `copy_notice_text_has_three_forms` /
  `session_picker_is_filterable` / `model_picker_filter_is_unchanged` / `yank_pastes_the_last_kill` /
  `consecutive_kills_accumulate_as_one` / `yank_is_undoable` / `yank_without_a_kill_does_nothing`；
  view `retrying_shows_attempt_and_countdown_in_the_footer` / `tool_progress_is_appended_to_the_footer` /
  `tool_row_shows_the_elapsed` / `footer_line_has_no_ambiguous_width` / `context_percent_colour_depends_on_the_usage`；
  term `sync_sequences_are_exactly_the_spec_bytes` / `with_sync_writes_end_even_when_the_closure_fails` /
  `sync_can_be_switched_off`。
- **未做 / 未验（逐条写明，别当成已完成）**：
  1. **真终端手验全部未跑**（本环境无交互终端）：D 要在 WT / conhost / tmux 各看一次长回答流式有没有整屏闪烁；
     E 要在 conhost / WT 各复制一次粘到记事本核对（只在 Windows 上用 `--ignored` 跑过 `native_copy_roundtrip`，
     证明 Win32 那段 API 序列是通的，没有验证「粘贴到别的程序」）；A 要拔网线看倒计时、插回看横幅消失；
     G 要按一次 `Ctrl+K` / `Ctrl+Y` / `Ctrl+Z`。
  2. **顺序输出模式（`run/render.rs`）仍然不显示 `retrying` / `tool_progress`**：那条通道是「一行一条、不能重画」
     的形态，重试提示要「原地改一行」或「开始 / 结束两行」，是另一个设计问题（本轮只做 TUI）。它没有分类表，
     所以也不会被项目 0 的断言抓到 —— 这是已知的第二个缺口。
  3. **项目 C 的金快照影响评估修正**：原方案说「C 会让 golden 变」，实际只变了 1 行
     （`chat` 帧的 `⎿ ... ok · 18 字符 · 4.2s … (Ctrl+O 展开)`）；其余三帧没碰。
  4. P3 三项（markdown 表格 / 工具正文语法高亮 / 退出后留 scrollback）按方案继续延后。

**11.128 模型面板的分组头键盘走不进去（只能鼠标点）** —— 动因：用户真机反馈「模型选中时键盘无法移动到分组来展开 / 折叠，只能用鼠标点」。
- **根因：光标只能落在候选上**：`PanelList` 的 `index` 是 `items` 下标，↑/↓ 走的是可见候选，←/→ 折叠的是「光标项所在的组」。于是**默认折叠的组**（模型面板只展开当前 Provider）形成死结：组里没有可见候选 → 光标进不去 → ←/→ 永远作用在当前那组。搜索是唯一绕路，可那本是「找模型」用的。
- **修法：光标从「候选下标」改成行目标 `Sel { Item(i), Group(g) }`**（`state/panel.rs`）。↑/↓ 在 `rows()` 之间走 —— 分组头是停靠点，与鼠标点分组头落在同一个目标上；回车在头上 = 折叠 / 展开（`picker_confirm` 先问 `on_group_header()`）；←/→ 语义不变（`cursor_group()` 读光标所在组，头就是它自己）。
- **三处自愈（`normalize`）**：候选被折叠掉 → 光标回到**自己那一组的分组头**（位置不动，按 → / Enter 就展开）；搜索中 → 第一条命中的候选（打字是「找它」，停在头上还得再按一次 ↓）；目标整组不命中 → 第一行。
- **渲染跟着光标走**：`view/panel.rs` 从 `list.cursor()` 取高亮（不再用 `list.index()`），光标所在分组头整行反显 —— 否则键盘移过去**屏幕上一点变化都没有**，用户会以为按键没生效。面板底部提示改为「↑/↓ 选择（能停在分组头）· Enter 确认/折叠 · 输入筛选」（golden `models.txt` 同步重写）。
- **用例（+3 → 578）**：`state/panel.rs::collapsed_groups_hide_their_items_and_movement_skips_them`（走到分组头 → 展开 → 进组 → 折回头上）、`clicking_a_header_parks_the_cursor_there`（鼠标点完键盘从同一行继续）、`state/tests.rs::arrows_toggle_the_group_under_the_cursor`（↑/↓ + ←/→ + 回车三条路径）、`view/tests.rs::the_group_header_under_the_cursor_is_highlighted`（反显）；既有 `list.index()` 断言（`state/tests.rs` 16 处 + `panel.rs` 2 处）改口成 `Option<usize>`。
- ⚠️ **未实测**：真终端里反显块在浅色主题下的观感、分组多于一屏时的窗口跟随（`selected_row()` 已把分组头算进居中，但没真机验证）。

**11.129 会话清单被截断 / 切 Agent / 切工作目录（core 先行）** —— 验收：`cargo test -p virlen-cli --lib` **590 passed / 3 ignored**（549 → 590）；`cargo test -p virlen-core --lib` **1351 passed**；`clippy -p virlen-cli -p virlen-core --all-targets -D warnings` 零告警；`golden` 未变（没动模型面板的排版）。

- **会话清单不再截断（`/sessions` 面板 10 条、侧边栏 60 条）**：两处 `.take(max)` 是界面层的硬截断 —— 症状不是「列表长」，而是「库里的会话在界面上不存在」：第 11 条以后的会话在面板里永远看不到，而面板的搜索**只搜已下发的候选**，于是「搜也搜不到」。现在 `load_session_choices(None)` 给全部，`SESSION_LIST_MAX` 只剩顺序输出模式（`--no-tui` 不能滚动）在用。
  - 面板补翻页键：`PgUp`/`PgDn` = 10 行、`Home`/`End` = 首尾（`PICKER_PAGE` + `PanelList::select_edge`）—— 几百条时一格一格按 ↓ 不现实。
  - ⚠️ 侧边栏每帧**只拷可见那几行**：原来是先 `Vec<(title, current)>` 拷整张表再切窗口，不截断后就是每帧几百次字符串分配（`view/sidebar.rs`）。
  - **未做**：`list_sessions()` 本身仍是全量读（连 `system_prompt` 一起反序列化），会话上千时会变慢。下一步该在 DB 层做轻量投影 + 分页（`SELECT id,title,model_id,updated_at`），本轮只解除了界面截断。
- **`/agent`：CLI 以前**完全忽略**会话记录里的 `agentId`**（`Resources` 不读 `app_settings.agents`）—— 同一条会话在桌面端被限制成「只能读文件」，在 CLI 里却能删文件。本轮补齐：
  - 新增 `session_rt/agents.rs`：`AgentProfile` 解析（`allowTools` **三态**照抄 `src/domain/tools/allowed.ts`：缺字段 = 不限制 / `[]` = 一个都不给 / `[names]` = 只给名单）、`projectRulesFile` 三态（缺字段 = `AGENTS.md`、显式空串 = 不注入，对齐 `resolveProjectRulesFile`）、技能元信息走 core 的 `native_tools::skill_metas`（与 `list_skills` 工具同一份 SKILL.md 解析，禁止另写一份）。
  - `Resources` 多两份东西：`all_tool_defs`（**未过滤**的全集）与 `apply_agent()` —— ⚠️ 切 Agent 必须从全集重建工具表，在已过滤的表上再过滤只能越切越少（放宽白名单会静默失效）。`rebuild_system_prompt()` 同时重读项目规则（换 Agent / 换目录都要重读，只改环境段那一行会按旧项目约定干活）。
  - 进入会话的最后一步 `apply_session_agent`：有 `agent_id` 用它（被删的 Agent 退回「不限制」，与桌面端 `getAgent` 取不到同口径）；新建会话用 `__default__`（对齐 `createSession(agent ?? getDefaultAgent())`）并写进会话字段。
  - **刻意不跟** `defaultModel` / `defaultParams`：切 Agent 顺手换模型或温度，用户看不出是哪一步改的（要换请 `/model`、`/effort`）。
  - 面板：`PickerPurpose::Agent` + `Action::SwitchAgent`（可搜索、可翻页）；`/agent <id>` 与面板选中同一条链；/status 多一行 `Agent : 名字 (id) · 工具 N · 技能 M`。
- **`/cd`（工作目录切换）—— 逻辑落在 core**（桌面端右键菜单已接同一个函数，见 §11.130）：新建 `virlen-core/src/agent/workspace.rs`
  - `normalize_workspace`：`~`/`%USERPROFILE%` 走 `sandbox::paths::expand_user_path`（唯一实现）、相对路径按**当前会话目录**解析（`/cd ..` 是上一级，不是进程 cwd 的上一级）、必须存在且是目录再 canonicalize。
  - `rebase_system_prompt`：只改 `- Current working directory: …` 那一行；没有环境段（`allowEnvPrompt` 关掉）就**不动** —— 不能凭一次切换凭空塞回用户明确关掉的内容。
  - `switch_session_workspace`：改会话 → 落库；⚠️ **写库失败回滚内存**（否则内存说 A、库里是 B，续连回到旧目录而用户看不出）。
  - 与「工作目录不可变」不矛盾：`resolve_workspace` 拒绝的是**隐式覆盖**（`--workspace` 顶掉记录，当年那个 bug），这里是用户显式动作，写完记录仍是唯一权威值。
  - CLI 侧：`/cd`（查看）/ `/cd <目录>`（改当前会话）/ `/cd -n <目录>`（只给下一条 `/new`，一次性 `pending_workspace`）。切换后必须一起换三处：`security.workspace`（工具 cwd 与沙盒写根）、提示词（环境段 + 新目录的 `AGENTS.md`）、`@` 文件索引（`rescan_files`）。
  - ⚠️ 还没落过库的新会话（首次提交前）走 `NoopSessionRepo`：只改内存，否则会在侧栏留下一条「未命名」空会话。
- **回归**：`switch_agent` 三件（白名单 / 角色段 / 落库）+ 切回宽松 Agent 从全集重建 + 缺 Agent 报错 + 新会话取默认 Agent + `allowTools` 三态（`session_rt/tests.rs`）；Agent 面板开在「当前」上、Esc 回显、空清单给原因、200 条会话搜索命中第 200 条、侧边栏 80 条不截断、翻页/Home/End（`state/tests.rs`）；Agent 面板的帧级断言（`view/tests.rs`）；core 的 `workspace` 6 条（相对路径 / 非法目录 / 只改那一行 / 同目录不算切换 / 落库 + 提示词同步）。
- **未验**：真终端手验没跑（本环境无交互终端）—— 要验的是「`/agent` 切到只读 Agent 后模型确实不再调写工具」「`/cd` 后 `@` 补全落到新目录」「几百条会话的面板翻页手感」。