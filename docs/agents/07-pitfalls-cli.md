# 常见坑 · CLI / TUI / 提示词 / 配置向导（§11.14–§11.27 · §11.90–§11.113）

> 本册是 [`docs/AGENTS.md`](../AGENTS.md) 的分册：**原 §号保持不变**（源码注释与文档里的 §-引用照旧有效）。总入口 / 铁律 / 安全红线见 [`../AGENTS.md`](../AGENTS.md)。

**11.14 workspace 拆包（`virlen-app` / `virlen-core` / `virlen-cli`）后的四条硬约束**
1. **`cargo test` 必须 `--workspace`** —— 裸跑只跑当前 package，core / cli 的用例**静默不跑**。
2. **`virlen-core` 不得出现 `tauri::`** —— `#[tauri::command]` 一律放 `virlen-app/src/commands/`；宿主差异走 `HostEnv` / `EventSink` / `TelemetrySink` 注入；测试 fixture 与资源根用 `CARGO_MANIFEST_DIR` + 多一级 `..`。
3. **CLI 的 bin 目标不能加 `windows_subsystem = "windows"`**；**CLI 逻辑一律放 lib**（bin 目标不被单测引用）。
4. **命令入口不得回到 core** —— core 为 CLI 新开的 `pub` 出口只有 `security::{parse_rules, SandboxIgnoreRule, load_sandbox_ignore_rules}`；搬 `pub(crate)` 项出 crate 会立刻编译不过（有意的护栏）。
自检：`cargo tree -p virlen-cli` 不含 tauri / wry / tao；`[package] default-run = "virlen-app"` 是防御性声明。

**11.15 headless CLI `run` 的四条边界（有意设计，不是缺陷）**
1. **无前端 = 无 JS 桥** —— 39 个工具全原生，但 `security` **必须**下发 `Some(..)`（缺了会去等一个不存在的 JS 宿主而**永久挂起**）；`BridgedProvider`（Gemini 等）在**装配阶段**直接报错。
2. **交互一律 fail-closed** —— `run.rs::ask_user` 只在 stdin 是 TTY 时读一行，否则回 `{__kind:"cancelled"}`。⚠️ **只重定向 stdout/stderr 时 stdin 仍是终端** → 会等输入（看着像卡住）。
3. **桌面端存 localStorage 的白/黑名单、跳过目录 CLI 读不到**（按空处理）—— 路径安全只由「工作目录 + 沙盒 + 权限三态」兜底；`permissions` / `sandboxMode` / `sandboxIgnoreRules` 在 `app_settings`，两侧天然一致。
4. **会话的工作目录创建后不可变更** —— 续跑只认会话记录，`--workspace` 与之不同直接报错；记录为空才按 `--workspace` → `defaultWorkspace` → cwd 回退，且**不写回会话**（`resources.rs::resolve_workspace`）。⚠️ 它同时决定工具 cwd / 沙箱可写根 / 提示词工作目录 / `AGENTS.md` 注入点 —— 曾经取 cwd 并写回会话 = 模型在另一个项目里读写（真实 bug；「同一目录的两种写法」见 §11.31）。

**11.16 配置下沉进度：localStorage 里还剩哪些「业务数据」** —— 已在 `app_settings`（GUI 与 CLI 共用）：`settings` 全量、`sandboxIgnoreRules`、`searchProviders` / `defaultSearchProviderId`、`agents`。仍在 localStorage：`virlen-security` 的 `whitelist` / `blacklist` / `skipEachDirs`；`virlen-skills` 的**启用状态**；UI 偏好 / 埋点缓冲（无需下沉）。判断标准一句：**headless 侧的功能要不要它** —— 要就照 `securityRepo` / `agentRepo` 的模板下沉（表为权威 + 内存快照 + 首启迁移 + debounce 落库 + 退出前 flush）。

**11.17 CLI 交互式 TUI（`virlen-cli chat`）** —— 形态：**备用屏（alt-screen）全屏**（观感对齐 opencode：header / 可滚动消息区 / 底部输入块 / 居中浮层）。
- 分工：`tui/view/`（`mod` / `home` / `completion` / `markdown` / `rows` / `prompt` / `dialog` / `draw` / `text`）· `theme.rs`（**唯一颜色来源**）· `commands.rs`（斜杠命令解析 + 补全候选表）· `state/`（纯状态机）· `term.rs`（终端接管与降级）· `app.rs`（线程编排）。
- 降级三条触发（stdout / stdin 非终端、连续失败 5s、`--no-tui`）→ 复用 `run::CliEventSink` 的文本渲染，**不写第二份**。
- ⚠️ 形态代价：备用屏退出后终端里**不留正文**（内容全在 `UiState::transcript`）；要留记录请用 `--no-tui` 或 `run`。**内联视口时代的「固化 / 分块 / 视口高度写死」整套机制已删除**。
- 配色：`VIRLEN_CLI_THEME=dark|light|mono`（默认 dark，真彩取自桌面端品牌色 `#4f46e5` 的暗色档 `#6f67ea`）；`NO_COLOR` 等同 `mono`。
- ⚠️ 未实测：降级第②条、macOS / Linux 冒烟、双层 PTY、真机观感。验证时**不要用 `… 2>&1 | Out-String` 之类的管道包装**（stdout 变管道 → 直接走顺序输出模式，界面「看不见」，曾被误判为环境不支持）。

**11.18 大文件怎么拆（CLI / core 瘦身口径）** —— 口径 = **目录模块 + 测试外移 + 纯搬运**：`foo.rs` → `foo/{mod.rs,<职责>.rs,tests.rs}`，`mod.rs` 只放本模块公共词汇，必要时 `pub(crate) use self::<sub>::*;` → **搬了文件，没搬调用点**。`tests.rs` 用 `#[cfg(test)] mod tests;`，测试段整体回退 4 空格，**绝不逐条改测试**；一次只动一个文件，搬完立刻跑门禁（`cargo test --workspace` + `cargo check -p <pkg> --all-targets`）。
- ⚠️ 三个搬运陷阱：① `impl Foo { … }` 是整块，切多文件要各自补 `impl Foo {` 与 `}`（跨文件 `impl` 合法，**子模块能访问父模块私有字段**）；② 多行 `use x::{ … }` 必须整块搬；③ 文件以 `}}` 收尾时外移测试要**少留一个 `}`**。
- **代价**：跨文件使用的东西必须放宽可见性（`pub(crate)`）—— 不是设计变差，是把「文件内私有」换成显式 `pub(crate)`。
- 还没拆的：`agent/llm_round.rs` 705、`execute/common/runner/tests.rs` 688、`rag/embedding.rs` 649、`agent/tool_executor.rs` 551、`agent/bridge.rs` 531、`rag/rag_service.rs` 502、`execute_command/tests.rs` 794。

**11.19 conhost 屏底行：光标压在状态行上、输入覆盖状态行（已修）** —— 写到某行**最后一格**会让 conhost 留下「待换行」，在屏底兑现即**整屏上滚一行** → 正文比模型偏上一行、光标仍按模型落位。结论：**任何一行都不能碰到屏的最后一格**。备用屏后仍成立（屏底是 footer 行）：整帧右留 `RIGHT_MARGIN = 2` 列一个格子都不画（`nothing_is_drawn_in_the_right_margin` 逐格断言）。
- 歧义宽度字符（`·` / `—` / `▀` / `…`）在 CJK 字体下终端按 2 列、ratatui 按 1 列 ⇒ **撑满宽度的行最多 1 个**（左侧品牌竖条 `▌`）；**分隔符一律 ASCII `|`**，省略号用 `...`（`view/text.rs::truncate`）。用例 `padded_rows_allow_at_most_one_ambiguous_width_char`。
- ⚠️ **剩余风险**：正文自由文本含歧义宽度字符仍可能轻微错位（只有那 2 列在兜）；未做人眼观感确认。

**11.20 固化正文中文「每字一个空格」（已随形态变更消失）** —— 那是内联视口固化专属的上游 bug（修法曾是 `term.rs::strip_wide_continuations`）；备用屏走 ratatui 常规 diff，**该函数与整条固化链已删除**。

**11.21 中文「残影」（一行变短后多出的汉字不消失，已修）** —— `ratatui-core` 的 diff 在「宽字符被窄字符替换」时**不重发第 2 列**（conhost 不成立）。修法：整帧标 `CellDiffOption::AlwaysUpdate`（⚠️ **只标 `[0, 宽 - RIGHT_MARGIN)` 列**，右侧保留列画了就触发 §11.19 的上滚）。显式选择面板的分隔符也从 `·` 改成 `|`。同为**绕过**上游 bug。

**11.22 工具调用处的「正文重复 / 时序错乱」（已修）** —— 引擎事件顺序：正文增量 → `tool_call` → **收尾帧**（在**工具执行之前**）→ 交互 → `tool_result_created` → 下一轮（**新** `messageId`）。UI 侧根因：旧状态机只记「当前块」而 `ToolStart` 把它置 `None` → 收尾帧被当成新消息又插一块（正文重复）、下一轮增量续写同一块（时序错乱）—— **一个 bug 两个症状**。修法：正文块**按 `messageId` 认**，增量来源改用 `assistant_message_updated.patch.contentDelta`（**与 `stream_event` 同取会双份正文**）。见 §3.8。

**11.23 续连体验（已落地）** —— 退出打印**完整** session id 与 `virlen-cli chat --session <id>`（header **不放 id** —— 截断的 id 不足以续连）；重连先预览**最近 5 条**（`tui/history.rs`，TUI 与顺序输出共用同一份纯函数）。

**11.24 评审后的四项修复（`6beb531..f6c0681`）**
- **① 授权面板 fail-open（安全红线）** —— 旧实现把**空白输入**当「允许」→ 误触 Enter 即**批准危险命令**。改成**显式二选一** `ConfirmChoice { Deny, Allow }`（默认 `Deny`，`Interaction::new()` 唯一构造入口）：←/↑ 拒绝、→/↓ 允许、Enter 确认高亮项、Esc/Ctrl+C 拒绝，**普通字符（含 `y`/`n`/Backspace）一律不参与**；面板不调 `set_cursor_position`。**交互一律 fail-closed**；见 §3.10。
- **② core 的 `println!` 污染 CLI stdout** —— `vision/mod.rs` 的 7 处 `println!` 会插进 `run --json` 的 JSON Lines → 全改 `eprintln!`，模块头写明「进度日志一律走 stderr」。
- **③ 两条渲染路径的事件配对是隐式契约** —— `run/render.rs` 取 `stream_event.delta`、`tui/sink.rs` 取 `patch.contentDelta`（故意忽略前者以免正文双份），两者由 `llm_round.rs::flush_stream_state` 成对发出却**没有东西钉住** → 只发一个会让那一侧**静默丢正文**。修法：文档写明 + 回归 `delta_patch_and_stream_event_are_emitted_in_pairs`。
- **④ GUI 壳残留 23 项死依赖** —— **同一 crate 被两个成员声明时特性相加**，任一处改动会**静默**改变另一处构建。已整批删除。
- **仍未闭环**：§11.23 的 TUI 续连预览需真终端复验；`list/group.rs` 与桌面端侧边栏的分组口径差异（组名 GUI 取 basename / CLI 用全路径；排序 `localeCompare('zh-CN')` vs 码点序）本次未动。

**11.90 TUI 重做：内联视口 → 备用屏全屏（观感对齐 opencode）** —— 抄的是**视觉语言**不是代码：用户消息 = 左侧品牌竖条 + 略亮面板 · 输入块 = 同款竖条 + 元信息行（`virlen | 模型` / 右侧用量）· 助手正文 = 缩进 3 列的 markdown-lite · 工具行 = 缩进 3 列 + 2 列图标位（`⠋` / `✓` / `✗`）+ 暗色入参 · 结果 `⎿ 预览 · ok · 1.2k 字符` · 浮层居中圆角。
- **结构**：`view.rs` → `view/{mod,rows,markdown,prompt,dialog,draw,text,tests}.rs`；新增 `theme.rs`（颜色唯一来源，`VIRLEN_CLI_THEME` 三档）；`state` 里 `inflight` → `transcript`（**累积**）+ `scroll`（距底行数）+ 多行输入（`Key::Newline`，Shift/Alt+Enter）+ `tool_rows`（工具结束**原地**翻状态）。
- **删除**：`term::commit` / `insert_before` / `chunk` / `out_lines_height` / `strip_wide_continuations`、`UiState::take_commit` / `commit_pending`（备用屏没有终端原生滚动区）。
- **新增的坑（已内建对策）**：`Paragraph` **不切** span 里的 `\n` → 每条 `OutLine` 必须自己按行拆（否则 `/help` 整段挤成一行）；代码块 / 面板要**逐视觉行涂满底色** ⇒ 自己按显示宽度硬换行（`view/text.rs`）；提交 / 换行要分清 `Enter` 与 `Shift+Enter`（老 conhost 可能只送 `\r`）。
- **代价**：退出后终端不留正文（§11.17）；`TRANSCRIPT_MAX_LINES = 3000`，裁头时**同步左移** `assistant_blocks` / `tool_rows` 的绝对下标（否则正文会长到别的消息里）。

**11.91 无会话首页 + `/` 命令补全（继续对齐 opencode）** —— 参考 `home.tsx`（垂直居中：字标 → 空行 → 输入块，底部「工作目录 + 快捷键」+ 右下角版本号）。
- **首页判定只认内容**：`UiState::landing()` = `transcript.is_empty()`。⚠️ 为此**删掉启动时那两条提示**（「已就绪 · 会话 …」与「Ctrl+C = 退出」）—— 它们会把首页顶掉。
- **字标是纯 ASCII**（不是 `█ ▀ ▄` 方块字：那些是**歧义宽度**字符，一屏几百个会被推成两倍宽并越界）；用例 `wordmark_is_ascii_aligned_and_split_on_a_space`；窄（< 47 列）或矮（< 16 行）终端**不画字标**。
- **补全三条口径**：① 触发照抄 `slashTriggerIndex`（`/` 必须在行首或空白之后，且到光标之间没有空白）；② Enter **只在「命令没敲全」时**采纳（`commands::is_exact_command`）；③ Esc 只关浮层（`dismissed`，输入一变就复位）。
- ⚠️ 浮层**不画边框**（`─ │ ╭ ╮` 也是歧义宽度字符）→ 改用「面板底色 + 高亮行（`accent_dim` 底 / `mono` 下反显）」，候选行只留左侧那一个 `▌`。
- 候选表是**唯一来源**（`commands::COMPLETIONS`：名字 + 别名 + 说明，说明里禁止歧义宽度字符），排序「前缀 > 别名前缀 > 子串 > 子序列」。用例：`state/tests.rs` / `view/tests.rs`（首页布局、窄终端去字标、首句离开首页、浮层位置与过滤 + §11.19/§11.21 三条 conhost 约定在三种屏上各跑一遍）。⚠️ 未实测真机观感。

**11.92 `/sessions` 会话切换 + 输入块顶部内边距** ——
- **切会话只有一个入口** `SessionRuntime::activate`（工作目录 / 权限三态 / 沙盒规则 / 工具定义 / 系统提示词 / Provider·模型全跟着重算）—— `/sessions <id>`、面板选中、`/new` 同一条链。自己拼「换个 id」的捷径就会得到「跳过去了但工作目录还是上一个」这类**静默**错误（§11.15 第 4 条）。
- **transcript 整块换掉**：`UiEvent::SessionOpened { history }` → `UiState::reset_transcript`（同时清 `assistant_blocks` / `tool_rows` / `started_tools` / `tool_tail` / `scroll` —— 前三个是指向旧 transcript 的**绝对下标**）。切到空会话 = 回首页。
- **清单由 `app.rs` 读库后下发**（`UiEvent::SessionChoices`）：纯状态机不碰库才能无终端单测；清单为空时**不弹空面板**。**面板复用既有 `Picker`**，只多一种 `PickerPurpose` + `PickerAction::SwitchSession(id)`；取消文案随用途走（`PickerPurpose::cancel_line`）。
- **顺序输出模式没有面板**：`/sessions` 打印最近 10 条（`*` = 当前），`/sessions <id>` 直接切；选项文本与 TUI 共用 `history::session_summary`，相对时间 `刚从 / N 分钟前 / …`（时钟回拨按「刚刚」）。
- **输入块顶部 1 行内边距**（`prompt::PAD_TOP`）：那一行带面板底色与竖条，补全浮层仍贴面板上沿 → 弹层与输入文字之间自然多一段呼吸。`prompt::height` 仍是唯一口径。
- ⚠️ 未做：**MCP 服务器不会因切会话而重启**（`activate` 只重建资源）；面板只列最近 10 条。

**11.93 TUI 第二轮完善：队列输入 / `@` 文件补全 / `/model` 面板 / `/usage` / `/copy` / 跨进程历史 + 两个真缺陷** ——
- **① Ctrl+C 先清输入框（真缺陷）**：旧实现「空闲 + 有草稿」直接 `Quit` → 一段长输入被一次手滑蒸发。现分流：运行中 = 取消回合；**有草稿 = 清空输入** + 提示「再按一次 Ctrl+C 退出」；空输入才退出。`clear_input()` 同时复位光标 / 历史浏览位置 / 草稿 / 补全浮层。
- **② 启用 bracketed paste（真缺陷）**：`Event::Paste` 分支一直是**死代码**（从未 `EnableBracketedPaste`）→ 粘贴里的 `\r` 变 `Key::Enter` → **多行粘贴在第一行就提交**。现进出备用屏时 `Enable/DisableBracketedPaste`（panic 钩子也恢复），粘贴归一化 `input::map_paste`（`\r` 丢掉 / `\n` → `Key::Newline`）。
- **③ 队列输入**：旧实现忙时直接拒绕。现回合进行中按回车 = **入队**（`UiState.queued`）+ 回显「（已排队 N 条…）」+ 清输入框；`RunFinished` 后由 **TUI 线程** `take_next_queued()` 走与手敲回车同一条 `start_turn`（用户消息在**真正发送时**才进 transcript）。footer 显示「队列 N」。⚠️ **压缩中不排队**。
- **④ `@` 文件补全**：触发规则与 `/` 共用 `commands::trigger`（`@` 允许查询词里有 `/`）；候选来自**启动时扫一次**的工程文件索引（`tui/files.rs`：跳过 `.git`/`node_modules`/`target` 与二进制后缀，上限 2 万 / 12 层，符号链接去重），扫描在 `spawn_blocking` 里做、经 `UiEvent::FileIndex` 下发（状态机不读盘）。匹配档位「文件名前缀 > 文件名子串 > 路径子串 > 文件名子序列」，**最多 8 条**；长路径在浮层里**从左边截**（`truncate_left`）。切会话后重扫。
- **⑤ `/model` 改选择面板**：候选来自 `Resources::models`，初始高亮当前项，选中 → `SwitchModel` → 与 `/model <id>` 同一条 `switch_model`。⚠️ **忙时拒绝切模型**（本回合 `send_options` 已拍下旧模型）。
- **⑥ `/usage`**：`render_report` 改成**返回 `String`**；默认范围 = **本会话**按 `kind` 分桶；`/usage all` = 全部会话最近 **14 天**按天。认不出的范围不静默退回默认。
- **⑦ `/copy`（OSC52，零依赖）**：状态机只把文本放进 `pending_clip`，**TUI 线程**写 `\x1b]52;c;<base64>\x07`（`TMUX` 存在时包一层 `ESC Ptmux;`）。三种对象：最后一条回复 / 会话 id / 本次全文。⚠️ 顺序输出模式**不写剪贴板**。
- **⑧ 跨进程输入历史**：`tui/prompt_history.rs`（一行一条 JSON 字符串 + 上限 50 + 相邻去重 + 坏行跳过，`<data_dir>/cli-prompt-history.jsonl`）；读在启动时一次，写在主循环 `submit()`。
- **候选表放不下就看不见**：命令 7 → 9 条而浮层 `MAX_ROWS` 是 7 → `/status` `/usage` 在菜单里**直接消失**；`MAX_ROWS` 提到 9 + 用例 `command_menu_fits_every_command`（`MAX_ROWS ≥ COMPLETIONS.len()`）。
- ⚠️ 未实测：真机 OSC52 接受度（WT 需较新版本）、多行粘贴、tmux 包装、`@` 索引冷启耗时。

**11.94 `/settings`：与桌面端共享的配置在 TUI 里直接改** —— 动因：CLI 读 9 个 `app_settings` 键，改一个都得退出再 `config set`（写错键名静默无效）。
- **设置项表只有一份**（`session_rt/settings.rs::SETTINGS`）：键名 = 前端 `SettingsStore` 同名字段，每项带 label / desc / 取值域 / 默认值 / **生效时机**。只收 CLI 真会读的键：`providers` / `agents` / `mcpServers` 与 `memoryEnabled` / `aiGenerateTitle` / `contextAutoCompress*` **故意不在表里**（放了会让用户以为改了有用）。
- **两级面板复用既有 `Picker`**：一级清单（`名称 = 当前值（默认）`，底部给说明 + **键名** + 生效时机）；二级 = 合法取值（Bool / 枚举 / **数字预设档位**）。Esc 在二级**退回清单**（不写回显），清单再 Esc 才关。
- **数字为什么给预设**：布尔 / 枚举 / 数字全走「选一个候选」通路，就不需要第三套输入态。任意值用 `/settings <键> <值>`（按 `min..=max` 校验）。
- **写库 = 落库 + 就地应用**（`save_setting`）：upsert 后**必须**同步 `rt.settings` 与 `rt.resources`（`sandbox_mode` / `max_tool_rounds` / `max_iterations` / `max_tokens` 是**装配期快照**）。只写库的后果是用户看到「已写入」却毫无变化 —— 最坏是以为沙盒关了实际还开着。`allowEnvPrompt` 是唯一「新建会话生效」的（回显写明）。
- **读写都用最新事实**：面板打开前 `app.rs` **现读** `get_all()`；写成功后重开面板并把高亮停在刚改那行（`UiEvent::Settings { values, focus }`）。⚠️ 写的是**桌面端那份配置**；两边同时改是按键覆盖（同 §11.27 的「不是乐观锁」）。
- 错误不静默（未知键列出可用键 / 非法值列出取值域 / 只给键不给值要给用法提示）。顺序输出模式没有面板（打清单 / 直写走同一条 `apply_setting`）。`MAX_ROWS` 9 → 10。
- **顺带记下的环境坑**：PowerShell 把带双引号的字符串传给原生 exe 时会**吃掉引号** → JSON 的引号必须写成 `\"`。

**11.95 鼠标滚轮翻消息区（`EnableMouseCapture`）** —— 备用屏全屏后**终端自己的回滚区根本不存在**，滚轮在 `chat` 里彻底无效。
- **只做滚轮，不做点击**（点击要「第 N 行属于哪条消息」的行索引，是另一件事）。
- **`EnableMouseCapture` 在两个平台上是两种东西**（读 crossterm 0.29 源码）：Windows 上 `is_ansi_code_supported() = false` → 走 `execute_winapi`，只改控制台输入模式（**一个转义序列都不发**）；Unix 上才写 `?1000h ?1002h ?1003h ?1015h ?1006h`。推论：`ENABLE_WINDOW_INPUT` 仍开着 → resize 不受影响；Unix 的 `?1003` 会让鼠标滑动**持续**产生事件（全在 `map_mouse` 被丢掉）。
- **四处必须一一对应**（漏一处 = 退出后终端选不了字、滚轮也不滚回滚区）：`enter()` 里与 `EnterAlternateScreen` 同一条 `execute!`、`enter()` 失败的回滚、`restore()`、`install_panic_hook()`。后三条收敛成 `leave_terminal_modes()` / `rollback_terminal_modes()`。
- ⚠️ **顺序有讲究（Windows 专属）**：`DisableMouseCapture` 恢复的是「enable 那一刻」的整字 console mode，必须赶在 `disable_raw_mode()` **之前**跑（否则会把它改回 raw，终端留在无回显状态）；且它得**单独一条 `execute!`**（没人 enable 过时会返回 Err，而 `execute!` 遇错即停会连带跳过离开备用屏）。
- **事件怎么接**：`Event::Mouse` → `map_mouse`（只认 `ScrollUp/ScrollDown`）→ `Key::WheelUp/WheelDown` → `scroll_by(±3)`，走按键管线（状态机才能无终端单测，且自动继承「面板开着时按键被面板接管」）。**3 行/格**（`WHEEL_STEP`，对齐 opencode），PgUp/PgDn 才是整页。
- **顺带修掉真缺陷**：`scroll` 没人管是否超过内容高度（`view` 只钳**显示**）→ 往上冲过头后要往回滚同样多格屏幕才动 → `view::render_transcript` 每帧调 `UiState::clamp_scroll`，且**不置 dirty**（渲染期自愈置 dirty = 每帧申请下一帧，空转 CPU）。
- 用例：`maps_the_wheel_and_ignores_other_mouse_events`、`state/tests.rs` 三条。⚠️ 未实测真机滚轮是否真被送进来 / 退出后终端选区是否恢复；**若真机无反应**，下一步是在 `enter()` 里额外显式写 `?1000h?1006h`。

**11.96 鼠标点击（可点区域登记 + 反查）** —— **难点是几何不是事件**：ratatui 没有 renderable 树、不给 hit-test，坐标是排版的产物 → 「渲染期登记、点击时反查」：`view::render` 开头 `st.clear_clicks()`，各 widget `st.add_click(rect, target)`，`UiState::click_at` **从后往前**找。
- **`Key::Click(列, 行)`** 走同一条按键管线，但要放在 `apply_key` **开头**、那三个「谁接管键盘」的分支之前（否则面板开着时点面板行什么也不会发生）；用「按下」不用「抬起」。
- **落在哪几处**：① `prompt::render` 元信息行的模型名 → 与敲 `/model` **完全同一条链**（首页复用同一个 `render`，所以首页也能点）；② `dialog::render` 的**面板行**（`ClickTarget::PickerRow(i)`）→ `picker_select(i)` + `picker_confirm()`（`Spec` 新增 `option_rows`）。
- **不做的**：授权 / 选择面板**不登记**任何区域（那是安全门）；消息区不做。模态口径：面板开着时点模型名不再另开面板。
- 用例：`maps_the_wheel_and_the_left_click`、`state/tests.rs`（命中与边界 / `clear_clicks` 后失效 / 点面板行 / 模态拦点击）、`view/tests.rs`（**坐标取自真实渲染**：`col_of` + `find_text_last`）。⚠️ 未实测 Windows 的点击坐标是否与 ratatui 格坐标一致（conhost 的 `dwMousePosition` 是**屏幕缓冲区**坐标，alt-screen 下与视口原点重合才对得上 —— 滚轮不看坐标所以 §11.95 验不出这一项）。

**11.97 TUI 第三轮：侧边栏 / 跨供应商模型面板 / 推理强度 + 「列表面板」抽成小框架** ——
- **小框架**（`state/panel.rs` + `view/panel.rs`）：`PanelList { groups, items, collapsed, query, filterable, sel }`，职责五件：分组 / 折叠 / 过滤 / 高亮 / 可见窗口；六个本地面板**全部**改走它。渲染 `panel::body()` **成对产出 `(lines, clicks)`**（每一行「点了算什么」由排版自己说，`dialog` 不再猜「前 N 行是候选」）。光标永远落在**可见行**上；`selected()` 在光标停在分组头 / 项不可见时返回 `None`；过滤**忽略折叠**，分组名命中算整组命中。
- **侧边栏**（`view/sidebar.rs`，宽 26 列）：整宽 ≥ 88 才出现（80 列终端主区只剩 52 列）。清单由 `app` 经 `UiEvent::SessionList` 下发，下标即点击目标；刷新时机 = 启动 / `/new` / 切会话 / 回合结束。分隔线用 ASCII `|`（`│` 是歧义宽度字符，每行都出现会把主区整体推右）。
- **跨供应商模型面板**：`Resources` 新增 `model_groups` + `reasoning_effort*`；默认**只展开当前 Provider**、顶部带搜索、键盘路径见 §11.128；`Action::SwitchModel` 从 `String` 改成 `{ provider_id, model }`（模型名各家会重名）。`switch_model()` 跳家时**重建连接**、换模型清单与档位表，并把不在新档位表里的会话级强度**清掉并告知**。
- **推理强度**：三层值 —— 会话覆盖（落库）× Provider 默认 × 该家档位；`send_options` 现算生效值（与桌面端同口径）。展示在元信息行（`virlen | <model> | 强度 高 (默认)`），**点它开面板**；键盘等价物 `/effort`。档位为空时这一行**不显示**。
- **顺手修掉的真缺陷**：切会话 / 续用原先按「命令行 > app_settings 默认」装配，而会话记录里的 `provider_config_id` / `model_id` 才是权威 → 引擎拿 A 家连接发 B 家模型名（请求直接失败）。现由 `align_resources()` **先对齐再切**（失败就拒绝切）。
- **输入块左右各留 1 列外边距**（`MARGIN_X`）：`height()` 与 `render()` 必须用**同一个**宽度算折行（两边各算一次迟早错开，症状是输入框比预留高度多一行）。
- 用例（+20 → 388）：`state/panel.rs` 四条 + `state/tests.rs` / `view/tests.rs` / `session_rt/tests.rs`。门禁：`virlen-cli` 388 passed、clippy 0 告警。⚠️ 未实测：真机侧边栏观感、搜索手感、点击分组头坐标、跨供应商切换后的真实请求。

**11.98 侧边栏滚轮 / 侧边栏加宽 1 列 / `/new` 清空消息区** ——
- **滚轮带坐标**（`Key::WheelUp/Down(u16, u16)`）：侧边栏加进来后同一个滚轮必须**按指针位置分流**（落在侧边栏 = 翻会话清单，否则 = 翻消息区）。区域由**渲染期登记**（`UiState::set_sidebar_zone`）—— 与 `ClickArea` 同一条铁律。步长刻意不同：侧边栏一格 = **2 条**（`SIDEBAR_WHEEL_STEP`），消息区仍一格 3 行；上界由 `clamp_sessions_scroll(len - 可见条数)` 每帧收敛。清单上限拆出 `SIDEBAR_LIST_MAX = 60`。
- **「... 还有 N 条」是死路，已删** → 标题行右侧给 `起点-终点/总数`（如 `3-12/24`），放不下就整块不画。
- **侧边栏宽 26 → 27 列**（`MIN_AREA_WIDTH` 88 → **89**）。
- **`/new` 清空消息区 → 直接回首页字标（真缺陷 ×2）**：`/new` 分支漏了 `UiEvent::SessionOpened` → 新建后上一段对话仍在屏幕上；随后**不再**压「已新建会话…」那一行（`landing()` 只认 transcript 全空，多一行就永远回不到首页）。
- 用例（+2 → 390）：`wheel_over_the_sidebar_scrolls_the_session_list`、`the_sidebar_scrolls_with_the_wheel_and_rows_keep_their_identity`（滚动后点击仍落到真实下标）。⚠️ 未实测 27 列排版。

**11.99 历史预览 → 真消息 + 分页回补（切会话不再全量读库）/ 侧边栏滚轮改 2 条** —— 动因：真机「历史预览会卡顿」+「把预览换成真正的消息，但别一次全取」。
- **卡顿的真因不是渲染，是读库**：`bootstrap_chat` 与 `activate` 都走 `get_messages`（**全量**）—— 而屏幕只看得到末几十行。现在只读**尾部窗口**，分页实现**直接用桌面端那份** `virlen_core::session_db::get_message_page_filled`：① 按「可见行」反复向更早取数直到 ≥ `HISTORY_MIN_ROWS`；② 页边界对齐到 `role='user'`（轮次起点），否则前插的接缝落在轮次中间。
- **`SessionRuntime` 新增三项分页状态**：`history_cursor` / `history_more` / `messages_total`。`messages` 从此**只是窗口**，发请求前 `turn_messages` 会换成全量 —— **别拿 `.len()` 当总数**（用 `messages_total`）。
- **历史行 = 真消息**（`history.rs::history_lines`）：按角色映射成与实时消息**同一种** `LineKind`（`User` / `Assistant` / 工具行 `ToolOk` + `ToolOutput` / 摘要 `Notice`）—— 旧的 `[你]/[AI]` 单行摘要（`LineKind::History` + `history_row`）已删。
- **上滑动态回补**（`Action::LoadOlderHistory`）靠一个「待发请求」旗子串两处触发：**滑到顶**（`scroll >= max_scroll`，`clamp_scroll` 顺手把上界记进状态机）与**铺不满一屏**（`render_transcript` 里 `total < area.height`）；旗子由 TUI 线程 `take_history_request()` 取走（与 `take_clipboard` 同一模式），主循环读库后回 `UiEvent::HistoryPrepended`；`history_loading` 防连击。`HistoryPrepended` 插到 transcript **顶部**并把 `assistant_blocks` / `tool_rows` 记的绝对下标**整体右移**（不移位流式正文会写进历史、工具图标翻错行）。视图**不需要额外锚定**（`scroll` 是「距底部的行数」）。空一页（到底 / 读失败）→ `history_more` 关掉；读失败也回空 `HistoryPrepended`（否则永远卡在「加载中」）。顶部一行 `... 上滚加载更早的消息`（加载中换「正在加载」）既是提示也是「已到顶」的标记。
- **侧边栏滚轮改一格 2 条**（`SIDEBAR_WHEEL_STEP`）。顺带：`UiEvent::History` 删除 —— 启动续连与切会话走**同一条** `UiEvent::SessionOpened { history, has_more }`。
- 用例（+8 → 398）：`activate_loads_a_tail_window_then_pages_backwards`（120 条真实库 / `messages_total` 仍是 120 / 一路回补不重不漏 / 到底后得空页）+ `state/tests.rs` / `view/tests.rs` / `history_lines_*`。⚠️ 未实测真机上滑手感与大会话耗时；⚠️ `turn_messages` 仍是每回合全量读（优化的是切会话 / 续连那条路径）。

**11.100 真机「切会话卡好久 + 滚消息区卡」——两个真因：全表统计 + 每帧重排整段对话** —— 实测环境：`virlen.db` **1.4GB / 11.3 万条 / 295 会话**。
- **卡顿 #1（切会话）= 为了一个数字扫全表**：`load_tail_page` 的 `message_count` 走 `session_stats()`，其中「上下文占用」那条是全表 `json_extract` 扫描（只读实测：`group by` 0.01s、**这条 0.77s**、单会话 `COUNT(*)` **0.000s** 覆盖索引），且它**全程占着那把单写连接** → 期间切会话的每条查询与引擎落库全在排队。修法：`SessionRepo` 新增 `message_count(session_id)`（`SELECT COUNT(*) … WHERE session_id=?1`），CLI 改用它；默认实现返回 0（`Noop` 一行没动）。⚠️ **别把「批量统计」用于「单个数字」**。
- **卡顿 #2（滚动）= 每个纯滚动帧都重排整段 transcript**：旧 `render_transcript` 每帧 `rows::build`（**每条助手消息重跑 markdown 解析**）+ `Paragraph::line_count`（全量折行）+ `Paragraph::render`（从顶部再折一遍） —— 三份开销都是 O(整段)，与「屏幕上看得见几行」无关（上限 `TRANSCRIPT_MAX_LINES = 3000`）。
  - 修法：`state::RowsCache`（+ `UiState::transcript_rows(width)`）+ `rows::measure` + `RowsCache::slice`。缓存键 = **宽度 / 内容版本 `rev` / spinner 帧**；`rev` 只在**事件入口**（`apply` 里的 `touch()`）推进 —— `tick` / 滚动 / 打输入框**不能**推进；spinner 帧只在**存在运行中的工具行**时参与。`measure` 算折行视觉行数 + 前缀和；`slice(offset, height)` 二分定位「第 N 个视觉行落在哪个逻辑行」，只把可见那几十行交给 `Paragraph`。渲染层从此**不再调 `line_count`**。
  - ⚠️ **高度口径必须与 `Paragraph` 一致**：`measure` 内部就是 `Paragraph::new(单行).line_count(width)`（同一个 `WordWrapper`）—— 自己数宽度会在宽字符 / 超长英文单词处差一行，后果不是「少画一行」而是 `max_scroll` 也差一行（只在特定宽度重现）。用例 `rows::measured_heights_match_paragraph_wrapping`。
  - 顶部「还有更早的历史」提示行搬进 `rows::build`（放进缓存才不会被每帧插一次，且必须**最后 `insert(0, …)`**）。
  - 效果（debug、3000 条、120×40）：首帧重排 260ms → **滚动帧 2.47ms/帧**（`rows_builds` 100 帧里重排 0 次）。⚠️ **代价**：内容一变就整段重排（缓存粒度是「整段」）；日后若成瓶颈再按 `OutLine` 做行级 memo。
- 用例（+4 → 402）：`scrolling_and_redrawing_never_rebuilds_the_transcript`、`the_top_of_a_long_transcript_is_reachable`、`measured_heights_match_paragraph_wrapping`、`the_row_cache_slices_by_visual_rows`、core `message_count_counts_one_session_only`。⚠️ 未实测真机手感 / release 绝对数字。

**11.101 「跳转到底部」可点按钮（替掉 Esc 回底）+ 去掉两条「众所周知」的键位提示** —— 按钮长在输入块顶部那一行的**右端**（形态对齐 opencode 的 `Jump to latest ↓`：固定 1 行、只在不在底部时出现、点击回底）。
  - ⚠️ **后来改了位置** → §11.102。
  - 右对齐到**文字区内侧**（已扣掉竖条 1 列 + 左右内边距），所以 `↓` 这个歧义宽度字符不会撞上约定 #3；窄终端（`w_text <= 标签宽`）**不画**。点击目标 `ClickTarget::JumpToBottom` → `scroll_to_bottom`；面板 / 交互浮层开着时**不接**。
- **Esc 不再回底**：空闲 Esc 分支改成**什么都不做**（运行中 = 取消、面板里 = 关闭 / 退回 / 取消、浮层里 = 关浮层）。一个键在同一时刻只该有一个意思。
- **footer 去掉两条**：非底部只留 `↑ N 行`；空闲时 `/ 命令 | PgUp/PgDn/滚轮 翻页 | Ctrl+C 退出`。首页提示行同步（`Enter 发送` 去掉，宽度分档三档 → 两档）。`/help` 补一句「回底靠点输入块上方右边的『跳转到底部』」。
- 用例（+1 → 403）：`paging_shows_older_content_and_reports_it`（改写：按钮出现且 footer 不再提 Esc / 按 Esc 位置不变 / 用**真实渲染坐标**点按钮回底）+ `idle_escape_leaves_the_scroll_alone` + 两处改成断言「Enter 发送」不出现。⚠️ 未实测真机点按钮手感。

**11.102 「跳转到底部」搬到输入块面板「外」那一行外边距** —— 用户指正 §11.101 放错了位置。opencode 的真实形态：独立一行、**不带**输入块底色（`justifyContent="flex-end"` 夹在 `scrollbox` 与 `Composer` 之间），而输入块自己的 `paddingTop={1}` 是另一样东西。
- 改法：`view/prompt.rs::MARGIN_TOP = 1`；`height()` = 面板高度 + `MARGIN_TOP`（布局只认这一个数）；`render(area)` 里先吃掉 `MARGIN_TOP` 得到面板矩形，按钮画在外边距行的右端。
  - ⚠️ 两个「上方」：`MARGIN_TOP` 行**不带**面板底色与竖条；`PAD_TOP` 行**带**（真机一眼能分：外层那行左边没有 `▌`）。
  - ⚠️ 给面板加行却忘了给 `height()` 加 → 「输入框最后一行被吞」/「底部整体被顶上去一屏」。
- 用例（+1 → 411）：`block_height_includes_the_margin_row_outside_the_panel`、`jump_to_bottom_sits_outside_the_prompt_panel`。⚠️ **副作用**：补全浮层与面板上沿之间多了一行（浮层只许长在消息区里）。

**11.103 消息正文可选中复制：自己实现拖选（终端原生拖选被鼠标捕获吃掉）** —— 参考 opencode 的 renderer 选区 + 松手即写剪贴板。
- **为什么必须自己做**：进备用屏就开 `EnableMouseCapture`（滚轮 / 点击都要它），终端自己的拖选从此**不生效**。
- **事件**：`input.rs::map_mouse` 新增 `Down(Left)` → `Click`、`Drag(Left)` → `Drag`、`Up(Left)` → `Release`。`Moved` **必须继续丢**（Windows 关掉快速编辑后每次移动都送 `MOUSE_MOVED`）。
- **状态**：`UiState` 新增 `sel: Option<Selection>`（**屏幕格坐标**，两端都含）+ `zone: Option<Rect>` + `screen: Vec<String>`（上一帧消息区的逐行文本）。按下：落点在 `zone` 里且**没命中可点区域** → 选区起点；`Drag`：终点夹到 `zone` 里；`Release`：`finish_selection()` → `pending_clip`（TUI 线程 OSC52，与 `/copy` 同一条通道）+ footer 一句「已复制 N 字符」；其它任何按键 / 滚轮 / `scroll_to_bottom` 都 `clear_selection()`；有选区时 `Ctrl+C` = 复制，`Esc` 先取消选区。
- ⚠⚠️ **复制的是「屏幕快照」，不是 `transcript`**：`render_transcript` 每帧用 `draw::row_texts(f.buffer_mut(), area)` 逐行拓文本（**跳过宽字符 continuation 格**，否则中文变「你 好」）。从内容模型拼会与眼前不一致（`**粗体**` 带星号），且折行位置只有 `Paragraph` 知道。⚠️ **快照必须每帧都拓**（拖动与抬起可能落在同一个事件批次里，「有选区才拓」会让快速拖拽复制到空）。
- **高亮**：`paint_selection` **只改底色**（`theme::selection`，`mono` 退回 `REVERSED`）—— 「选中什么」与「复制到什么」不可能分叉。
- **裁剪三条**：中间行从**行首**读起；首尾空白行丢掉、行尾 `trim_end`、行首 `▌ ` 剥掉（助手正文的 3 列缩进与代码块缩进是内容，不能动）；列 → 字符按 `UnicodeWidthChar` 走。
- 用例（+7 → 412）：`state/tests.rs` 四个（拖选复制 / 反着拖与拖出边界 / `CtrlC` 复制且不退出不清输入 + `Esc` 取消 + 滚轮失效 / 没画消息区不写剪贴板）、`dragging_over_the_transcript_highlights_and_copies`、`maps_the_wheel_the_click_and_the_drag`、`row_texts_*` 两个。⚠️ 未实测：conhost / Windows Terminal 的拖动事件密度、**Shift+拖**能否绕过捕获走原生选区（未逐终端验证）、跨软折行用 `\n` 还是空格、OSC52 不支持的终端只能看到「已复制」。

**11.25 `assemble.rs` 注释纠错 + 明确写下「CLI 与 GUI 的提示词差异」** —— 原模块头写「没有生产调用方」，而 CLI 早就是它的生产调用方；golden 守的是**组装规则**，**守不住喂进去的片段**。定论差异：环境信息 GUI 有**每个工具版本**、CLI 只有 `OS` + 架构；**角色 / 身份 / 性格 / 技能 CLI 不注入**（是「没有数据」而非「另一份实现」）。
- ⚠️ **顺带发现的真缺陷（未修，等拍板）**：`resources.rs::read_project_rules` 返回文件原文直接当 `PromptParts::project_rules` 传，而该字段契约是「`build_project_rules_prompt` 的产物」→ CLI 会话的模型**看不到**「项目级要求、与通用说明冲突时以它为准」那段说明。修法是一行（改调 `build_project_rules_prompt`），因影响模型行为故未擅自改。

**11.26 提示词「跨语言文件耦合」解耦** —— 改前 `virlen-core` 用 `include_str!("../../../../../src/domain/agent/prompts/*.md")`（**Rust 编译依赖前端目录布局**），且 `verify-prompt.md` 两侧**真分叉**（TS 英文 / Rust 中文）。改后**唯一源** = `src-tauri/virlen-core/src/agent/prompts/*.md`（5 份），前端经 `cmd_agent_prompts` + `prompt-source.ts`（浏览器 / vitest 用 `?raw`）取**同一份**；`verify-prompt.md` 以 TS 英文版合并。⚠️ 未水合时**抛错**而不返回空串（空提示词会静默改变模型行为）。**「文本住哪」与「谁来组装」是两件事**。

**11.27 CLI 配置向导 `provider` / `agent` + 供应商目录迁入 core** —— 改前只能 `config set providers '[{…完整 JSON…}]'`：**整键覆盖**（漏一个字段就毁掉现有配置）、写错键名**静默无效**（退出码却 0）。前置：模板表 / 推理档位表搬到 `virlen-core/src/agent/provider/provider_catalog.json`（Rust `include_str!` + 前端 `?raw`，**同一份物理文件**）+ 命令 `cmd_provider_catalog`；core 新增 `agent/provider/models.rs`（**不加进 trait**）。CLI 新增 `wizard.rs`（问答原语：默认值 / 可重问 / **密文关回显** / 多选；**EOF 一律报错**）、`settings_edit.rs`（数组键按 id 增删改 + **字段级合并** + 回读校验）、`provider.rs` / `agent.rs`（各 10 步向导 + `list` / `test` / `rm`），写入**只动改到的字段**。
- ⚠️ **刻意不做**：`add` / `edit` 不支持命令行开关（脚本逃生口仍是 `config set`）；**stdin 不是终端 → 直接报用法错误（退出码 2）**，绝不半交互挂住。
- **未闭环**：① **不是乐观锁**（桌面端开着时仍可能整组覆盖，回读校验只能把覆盖变成可见错误）；② `config get` 仍**明文输出 `apiKey`**（新命令 `provider list` 已自行打码）；③ 项目规则文件路径校验仍是 TS / Rust **两份**实现；④ raw-mode 密文输入只能人眼验。详见 `docs/cli-tui-plan.md` §10。

**11.104 TUI 产品/技术方案第一批落地：T0 护栏 + contract-v1 事件管道 + PA/PB/PC** —— 文档：`docs/cli-tui-product-plan.md` / `docs/cli-tui-tech-plan.md`。本批交付 **W0 全部 + W1 产品三步**，验收 `virlen-cli --lib` **437 passed / 1 ignored**、clippy 零告警。
- **T0 护栏（新尺子）**：`tui/view/testkit.rs`（`frame_rows` / `assert_fits` / `assert_no_double_ambiguous`）+ 两条**源码扫描**（`view_does_not_parse_json`、`no_panic_paths_in_tui`）+ `#[ignore]` perf 骨架。三个坑：`assert_fits` 必须**先 `trim_end`** 再量宽度（空格会让它永远红）；源码扫描用「切到第一个 `#[cfg(test)]`」当边界（`view/testkit.rs` 整个文件就是 `#![cfg(test)]`）；顺带修掉两处既有 panic 路径（`transcript_rows` 的 `expect` → `get_or_insert_with`；`app.rs` 的 `.expect("起 TUI 线程失败")` → **退回顺序输出模式**）。
- **contract-v1（事件管道）**：`OutLine` 新增 `body` / `truncated` / `collapsed`（`OutLine::new` / `with_detail` 签名不变）；`UiEvent::ToolDone` 多带 `body`；新增 `UiEvent::{ReasoningDelta,ReasoningContent}`。
  - ⚠️ **思考两个字段都不看 `streaming`**：引擎在「快照被整体改写」时会在**流式帧**里改发全量 `reasoningContent`（`llm_round::flush_stream_state`），照正文那套二选一会**整段把思考丢掉**。
  - 思考先按 `messageId` 记账但不画（PE 落地时只补渲染）；截断只在 `OutLine::with_body` **一处**做（上限 64 KiB）。
- **PA 工具块展开**：摘要行末尾 `… (Ctrl+O 展开)`；展开正文缩进 `INDENT + 2`、最多 20 行、尾部 `… 共 N 行，已显示前 M 行（Ctrl+O 收起）`。点击靠 `rows::build_marked` + `RowsCache::mark_clicks` → `ClickTarget::ToolBlock(idx)`。⚠️ **展开 / 收起必须 `touch()`**（否则行缓存命中，「展开了但屏幕不动」，用例 `toggling_a_block_invalidates_the_row_cache`）。**历史也要带全文**（`history.rs`，否则切走再切回来展开按钮就没了；顺手把历史工具结果 `detail` 对齐实时行）。
- **PB 输入编辑**：`Ctrl+Z/Y`、`Ctrl+←/→`、`Ctrl+Backspace/Delete`、`Ctrl+K/U`、`Ctrl+Home/End`。撤销栈存「整串 + 光标」，上限 50 步，**提交 / `clear_input` 时清空**；合并口径分界点是确定的（空白 / 非词字符 / 间隔 > 800ms，只靠时钟单测要真睡）；中文**每个非 ASCII 字单独一词**。
- **PC Esc 两次确认**：`state/interrupt_armed_ms: Option<i64>` + 5s 窗口；第一次上膛并让 footer 显示 `⏸ 再按一次 Esc 取消回合`，第二次才 `Action::Cancel`；`RunFinished` 与 `tick` 都清位。⚠️ 既有用例 `ctrl_c_cancels_when_running_and_quits_when_idle` 的 Esc 断言随语义一起改（这是 PC 的**目的**）。
- ⚠️ contract-v1 的 `uiData` 透传与 `DiffBlock` **故意留到 W2-PD**（当时没有消费方，先加就是两个死字段，`clippy -D warnings` 会红）。

**11.105 TUI 方案第二批：W2 三步（PD diff / PE 思考区 / PF 会话内搜索）** —— 验收：**470 passed / 1 ignored**、clippy 零告警。
- **PD 差异视图**：解析与排版搬到 **`virlen-cli/src/diff.rs`**（不是方案里的 `tui/state/diff.rs`）—— `run/render.rs`（`--no-tui` 日志）要的是**同一份** `-`/`+` 排版，而 `run` 不能反向依赖 `tui`；两处各写一份 parser 就会「界面 +18/-6、日志 +0/-0」。`OutLine.blocks: Vec<DiffBlock>`，`has_body()` = 有正文**或**有块；展开态**优先画 diff**。统计写回**调用行**的 `detail`（`✓ edit_file src/foo.rs 3 处 · +18/-6`），历史走**同一个**位置同一个解析器。⚠️ 字段名与引擎 `uiData` 逐字对齐（`oldStartLine` / `oldString` / `replacedCount` / `fullPath` / `lineCount` / `existed`）—— 引擎改名而这里没跟上，症状是「展开后空白一片」（守卫在 `diff::tests`）。`write_file` 没有 `edits`：靠 `lineCount` + `existed` 给「新增 N 行 / 覆盖 N 行」。
- **PE 思考折叠区**：`LineKind::Thinking`（`text` 为空、正文在 `body`）+ `thinking_blocks` 从「字符串表」改成「**行下标表**」。⚠️ **位置是插出来的**：新行要 `insert_at(正文块下标)` 而不是 `push`，并把 `assistant_blocks` / `tool_rows` / `thinking_blocks` 三张绝对下标表一起右移（否则之后正文增量会写进思考行）。`Ctrl+T` / `/think on|off` 是**全局显示开关**，点 `▸ 思考（N 字）` 展单块。⚠️ **`/think` 与 `/effort` 的别名撞了**：`on|off|true|false|1|0|show|hide` → 显示开关，其余 → 推理强度（`commands::parse_think_arg`）。思考正文**不跑 markdown**。
- **PF 会话内搜索**：`state/find.rs`（`FindState`）+ `Ctrl+F` / `/find <kw>`；查询词进搜索行（输入框内容一点不动）。按键优先级：面板 > 交互 > **搜索** > 补全 > 输入框；搜索只吃「字符 / 退格 / ↑↓ / Enter / Esc」。跳转靠**视觉行**换算（`scroll = total - visual`）→ `RowsCache` 多一张 `line_start[t]`，⚠️ **transcript 下标 ≠ 逻辑行下标**（一条消息可能出好几行，思考还可能整块不画）。高亮**只改底色不改字符**（`t.fills` 为假时退回反显）。首页按 `Ctrl+F` **不开**搜索行。`--no-tui`：`/find` 打一句「本模式请用 grep」。
- 顺手同步：`COMPLETIONS` 多 `find` / `think` → `view/completion.rs::MAX_ROWS` 11→13。

**11.106 首页字标改块状艺术字 + 技术侧 T3（`SlashRoute`）+ W3 两步（PG 排队面板 / PH 消息级操作）** —— 验收：`virlen-cli --lib` **481 passed / 1 ignored**、clippy 零告警。
- **首页字标**：块状 `VIRLEN`（6 行 × 46 列，`█ ╔ ═ ╝`）。⚠️ 这些字符全属**歧义宽度**（终端按 2 列、ratatui 按 1 列）→ 字标是这一屏**唯一豁免**「撑满行最多 1 个」的地方；代价是终端真按 2 列渲染时整幅向右错开一倍宽（用户已确认接受）。顺带把该约定**收窄到「撑满宽度的行」**（`padded_rows_avoid_ambiguous_width_chars` 先判 `reaches_right_edge`）。整幅**同一个样式**（accent + BOLD，旧的 `LOGO_SPLIT` / `split_mark` 已删）。
- **T3 `SlashRoute`（contract-v3）**：`commands.rs` 新增 `SlashRoute { Report, Ui, Act }` + `Slash::route()`，`match` **没有通配分支**（加变体不归类就编译不过）+ 源码扫描钉住 `route()` 里不许出现 `_ =>`。
  - `Report` = `/help` `/status` `/usage` / 未知命令：文本改由**新文件 `tui/report.rs`** 生成**一份**（TUI 折成消息行、`--no-tui` 直接打印）；守卫 `report_text_has_a_single_source`（`plain.rs` / `app.rs` 不许再直接调 `commands::help_text(` 等）。
  - `Ui` = `/compress` `/effort`（无参）`/think` `/find` `/copy` `/queue` `/retry` `/edit`：状态机本地处理；`Act` = 其余（含不带参数的 `/model` `/sessions` `/settings` —— 候选要读库）。**偏差**：`Ui` 类在 `--no-tui` 里不全是「不支持」（`/model` 等本来就有文本等价物），降级成「不支持」等于**退化**。
- **PG 排队项面板**：`PickerPurpose::Queued` + `PickerAction::CancelQueued(i)`；入口三条（`/queue`、footer 的「队列 N（点此取消）」、别名 `queued`），确认 = 从 `queued` 删掉并把文本**放回输入框**（`Ctrl+Z` 可撤销）。⚠️ 顺手修老 bug：忙时任何输入都被排进 `queued`，而 `take_next_queued` **直接当提问发出去** → 回合中敲的 `/new` `/status` 会被发给模型。现在 `submit_input` **先解析命令**再判忙：`Ui` 类立即生效、`Act` 类拒绝并说明「稍后再试」、只有真提问才排队。
- **PH 消息级操作**：`/retry`（走与手敲回车**同一条** `start_turn`）+ `Ctrl+E` `/edit`。`/edit` **不删**旧消息（那一行改 `LineKind::UserEdited`，块尾标「（已编辑）」）；取「上一条提问」时**跳过看着像命令的行**（`key.rs::find_user_prompt`）；输入框有草稿时 `Ctrl+E` **不默默盖掉**。`--no-tui`：`/retry` 在匹配命令**之前**把文本换成上一条提问；`/edit` 说「本模式没有输入框」。
- 顺手同步：`COMPLETIONS` 13 → 16 条 → `view/completion.rs::MAX_ROWS` 13→16。

**11.107 W4 半步：主题数据化（T8）+ 产品 PI（`/theme` 与 `F1` 帮助浮层）** —— 验收：**496 passed / 1 ignored**（+15）；clippy 零告警。
- **主题从常量变成数据**（`tui/theme.rs`）：`THEMES: OnceLock<Vec<NamedTheme>>`（内置 `dark`/`light`/`mono` 在前，外置 palette 按文件名序追加）+ `CURRENT: AtomicUsize`；`theme_names()` / `current_theme_name()` / `set_theme(name)`。
  - ⚠️ **偏差①**：`theme()` 仍返回 `&'static Theme`（表活在整个进程里，`&'static` 与按值返回在调用点完全一样，而 `Theme` 有 22 个字段、按值要给全仓每个 `fn foo(t: &Theme)` 补 `&`）。
  - ⚠️ **偏差②**：外置 palette 落点 = **`<数据根>`**（`HostEnv::data_dir()`，与 `virlen.db` 同目录），不是 `~/.virlen/`；两种写法都认（`cli-theme.json` + `cli-themes/*.json`），**按文件名排序**，**内置名不许被同名外置覆盖**。
  - ⚠️ **偏差③**：键位覆盖表本次未做（见 §11.113）。
  - `parse_palette`（纯函数）：缺字段 = `dark` 那档；**认不出的颜色 / 缺 `name` / 非 JSON 都报错**；颜色支持 `#rrggbb` / `#rgb` / `reset` / 基础 ANSI 名；`fills:false` 可关底色；键名与 `contract-v4` 对齐（camelCase）。
  - ⚠️ `load_palettes` **必须早于第一帧**（`theme()` 首次调用就把表 `OnceLock` 固定），调用点在 `app.rs::run_tui` 开头；读不到 / 解析失败只记日志。⚠️ `set_theme` 是**全进程**开关（切换用例切完立刻切回，并行的渲染用例会读 `theme()`）。
- **`/theme`**：`ThemeArg { List, Set }`；`List → Ui`、`Set → Act`（主题是进程级全局，状态机不碰）。面板 `PickerPurpose::Theme` + `PickerAction::SetTheme(name)` + `UiEvent::Themes { names, current }`；切完 `app` 重推一次主题表把面板关掉。⚠️ **代价**（已知并接受）：回合进行中 `/theme dark` 会被忙闸拒绝。
- **`F1` 帮助浮层**：`Key::Help` + `view/help.rs`（居中圆角浮层，数据来自 `commands::KEY_HINTS` 四组 27 行）。它是**只读模态**（Esc / F1 / Enter 关，其余键吐掉；`Ctrl+C` / `Ctrl+D` 仍能退出）；⚠️ 排在面板 / 授权**之后**（授权是安全闸门，`help_never_covers_the_authorization_panel`）。24 行终端装不下 30+ 行 → **截断 + 一句「窗口太小，其余键位见 /help」**，键位列定宽 18、**不放歧义宽度字符**。⚠️ **`/help` 没有改成浮层**（它是 `SlashRoute::Report`，文本是 TUI 与 `--no-tui` 的唯一一份）。
- 顺手同步：`COMPLETIONS` 16→17 → `MAX_ROWS` 16→17。**本批未做**：PJ（标题 + BEL）、PK（会话管理）、T1/T2。

**11.108 技术侧 T1（`UiState` 拆包）+ T2（`app.rs` 三拆）** —— 验收：**497 passed / 1 ignored**（+层禁扫描）；clippy 零告警。
- **规模**：`state/mod.rs` 1949 → **450 行**（要求 ≤ 500）；`app.rs` 941 → `app/mod.rs` 492 + `ops.rs` 310 + `commands.rs` 165；新文件 `state/{transcript,editor,viewport,overlays}.rs`。
- **搬法（可复用）**：① 按**行首标记**成块删（脚本，不手抄一千行）② 按字段名正则改访问点 ③ 剩下交给编译器。⚠️ 正则唯一漏网形态是**跨行链式访问**（`self\n .picker\n .as_ref()`）→ 搬迁后**必须先 `cargo build` 再看错误**。⚠️ 成块删时 `impl` 块收尾 `}` 可能落在被删区间里（症状「unclosed delimiter 指向文件末尾」）。
- **组方法写在各文件里的 `impl UiState`**（跨文件 `impl` 合法、子模块能看父模块**私有字段**）→ 24+ 调用点零改动、`state/tests.rs`（2873 行）**一行未改**全绿。唯一例外：`find_close_keeps_the_scroll_position` 里 `st.scroll = 7` → `st.viewport_mut().scroll = 7`。
- ⚠️ **`use super::*` 会把父文件的 `use` 一起传下去**（`HashMap` / `Rect` / `Line` / `json!` …）→ 精简父文件 import 时**报错落在子模块**；本次给三个新文件补显式 import，父文件为 glob 取用项留 `#[allow(unused_imports)]`。
- ⚠️ **源码扫描护栏会跟着路径失效**：`report_text_has_a_single_source` 里写死了 `["plain.rs", "app.rs"]` → 文件搬成 `app/` 立刻红；拆包时把扫描表扩到新文件。
- **层禁写成可执行断言**（`tui/tests.rs::app_layers_do_not_leak`）：`app/ops.rs` 出现 `ratatui::` / `UiState`，或 `app/mod.rs` 出现 `save_setting(` / `apply_setting(` / `compress_session(` / `switch_model(&` / `report::` / `usage::` 即失败。⚠️ 扫的是**源码文本** → 注释里出现禁词同样红（文档注释要绕开字面量）；允许的薄分派（`handle` 里的 `self.set_effort(..)`）不算违规。
- **contract 访问器**：`viewport_mut` / `overlays_mut` 已提供（后者无调用点 → `#[allow(dead_code)]` + 理由）；`transcript_mut` / `editor_mut` **未提供**（内容写入必须走 `push` / `insert_at` / `touch`，直改 `Vec` 会漏掉行缓存失效）。
- **`dispatch` 不做二次 `route()` match**（`report_text` 内部就是 `route() != Report` 判定）。

**11.109 W5 + 技术侧 T6/T4b/T7（PJ 注意力 · PK 会话管理 · 裁剪模型 · 事件对账 · selftest）** —— 验收：**522 passed / 1 ignored**（+14）；workspace 绿（core 1329）；clippy 零告警。
- **PJ：标题靠 OSC 0，退出只能写回固定串** —— `term::title_sequence` / `restore_title_sequence` / `bell(n)` 全是被单测的纯函数序列，真正写 stdout 只在 TUI 线程（`pending_title` / `pending_bell` 置位 → `tui_loop` 取出写）。⚠️ Windows 没有可移植的「查询当前控制台标题」→ 退出统一写回 `virlen-cli`（`/help` 与文档都要说）；BEL 在部分终端被静音，验收只钉「序列发对了 + 退出恢复」。标题底座只在 `SessionChanged` 里写且**仅当 `pending_title` 为空**（否则刚写的「✔ 完成」会被顶掉）。
- **PK：改名必须「先读再改」** —— `upsert_session` 是**整行覆盖**，凭空造 `Session` 会把工作目录 / 标签 / 参数一起清空 → `rename_session` = `get_session` → 改 `title` → `upsert_session`，并置 `title_is_placeholder = false`（用户改过名后不许 AI 标题再覆盖）。**导出读全量 `get_messages`**（`rt.messages` 只是尾部窗口）。**`/delete` 两段式**：第一次只上膛（`OverlayState.delete_armed_ms`，5s 窗口）、窗口内再来一次 / `/delete confirm` 才删，删完 `activate(None)` 回首页，但**保留**一行确认（删除不可撤销）。**忙闸拍板**：`/rename` `/delete` 忙时拒绝，**`/export` 放行**。
- **T6：`pinned` 是唯一「不裁」的病根解** —— `OutLine.pinned` 只在 `history::history_lines` 一处置位，`trim()` 从最老的**未 pinned** 行开始丢。⚠️ **绝不丢最新一行**（全是 pinned 时 `i + 1 == n` 直接 break，剩下的改名「不增长」并记日志）。`trim()` 改成「一次重排」（先算 `drop[]` 掩码，再 `drain` + 三张下标表按 `shift[i]` 一次平移）。选区失效唯一落点是 `UiState::touch()`；裁剪 / 前插后还得 `refresh_find()`。`clamp_u16` 收到 `viewport.rs`（`i32 as u16` 在上界会绕回 0 → 往上冲过头突然回到底部）。
- **T4b：事件分类表把「漏画」变成 CI 报红** —— `tui/sink/map.rs` 的 `HANDLED` / `IGNORED`（每条带理由）/ `FALLBACK` / `classify`；`sink.rs` 对 `Unknown` 记一条日志（每进程每种一次）再 return。⚠️ **`virlen-core` 没导出事件类型清单** → 这张表是跨 crate 契约的**手抄本**；`every_sink_branch_is_classified` 扫 `sink.rs` 的 `"evt" =>` 分支对账。
- **T7：退出序列改成纯函数才能跨平台断言** —— Windows 上 `DisableMouseCapture` 走 `execute_winapi`、**不写任何字节** → 改成 `ModeOp { MouseOff, AltScreenOff, PasteOff, CursorShow }` + `leave_plan()`（纯函数，`MouseOff` 必须第 0 位）+ 执行器。渲染入口收成 `view/draw.rs::frame_text(st, w, h)`（非测试代码、失败返回空表）；`chat --tui-selftest <script.json>`（只驱动状态机 + 渲染，支持 `key` / `paste` / `event` / `expect`，帧 dump 落临时目录）；`VIRLEN_CLI_TUI_STATS=1` 每 60 帧记 `frame / rows_builds / scroll / max_scroll / view_rows`。
- **本批未做**：golden 帧、T9 profiling、`cli-keybinds.json`。

**11.110 技术侧 T5：渲染分块收口（`rows.rs` → 编排层 + 三个块）** —— 验收：`virlen-cli --lib` **528 passed / 1 ignored**（+6）；clippy 零告警。
- **落点**：`view/rows.rs`（编排：`build` / `build_marked` / `Built` / `measure` / `line_height` / `gap_between` / `body` / `paint_hits`）+ `tool_block.rs` + `message_block.rs` + `plain_block.rs`（非测试行数 157 / 143 / 115 / 31）。
- **`INDENT` / `INDENT_BODY` 搬到 `view/mod.rs`**（`diff` 与三个块都要用，块不能反向依赖编排层）；新增 `LineKind::is_tool()`（四种工具行一次分派，顺带把编排层从 160+ 行压回来）。
- ⚠️ **空行规则唯一变更：`User → User` 从两行空行变一行**（旧实现双写，`/retry` 与 `echo_command` 会撞出双空行）。现在一切留白只由 `gap_between(prev, next)` 一条 bool 决定：`prev` 是用户行 → 补；`next` 是用户行 / 助手正文 → 补；其余不补。`User→Assistant` 的一行没变。**空行矩阵用例是这一步真正的产出**：`gap_matrix_is_pinned` 钉死 12 种组合，新增 kind 时编译器会提醒补矩阵。
- **块自己的用例跟着文件走**（留在 `rows.rs` 就得把内部函数 `pub` 放开）。
- **`measure` / `line_height` / `paint_hits` 坚决不搬**：前两个与 `Paragraph::line_count` 逐字一致（`RowsCache` 的命门，差一行 = 滚动整体偏一行）。
- 顺手：`--tui-selftest` 的 `parse_event` 新增**工具三帧**（`tool_start` / `tool_output` / `tool_done`）。

**11.111 技术侧 T7 收尾：golden 四帧 + perf gate** —— 验收：`virlen-cli --lib` **529 passed / 2 ignored**；`-- --ignored` 两条 perf 合计 0.03s。
- **四帧**：`src/tui/view/golden/{home,chat,permission,models}.txt`（100×26，LF），`view/tests.rs::golden_frames_match_snapshots`。重写：`VIRLEN_CLI_TUI_GOLDEN=update cargo test -p virlen-cli --lib golden`（**同一个用例两种模式**，不另设 `#[ignore]`）。
- ⚠️ **golden 用例必须放 `view/tests.rs`，不能放 `view/golden.rs`**：`tui/tests.rs` 的两条纪律扫描（`view_does_not_parse_json` / `no_panic_paths_in_tui`）按「`view/` 下所有 `.rs`」扫源码，只按**文件名** `tests.rs` 跳过；golden 用例要造 `json!` 载荷，换文件会直接把两条扫描打红。给扫描器开白名单不是选项。
- **帧稳定四条**：① workspace 用字面值 `src/virlen-cli`；② `RunFinished.elapsed_ms = 4200` → `用时 4.2s`；③ `st.frame` 恒 0（不锁 spinner）；④ 不锁上滑回补场景（`pinned` 行数随历史变）。
- **跨机换行**：快照按 LF 写，只在**比对时** `replace("\r\n", "\n")`。
- **perf gate**：`one_frame_of_3000_lines_is_under_300ms`（`#[ignore]`，只抓「退化一个数量级」）。
- **补记（2026-12-08，CI 红过一次）：快照里别钉版本号** —— `home.txt` 右下角是 `env!("CARGO_PKG_VERSION")`，每次发版必红 → **比对前把实际帧里的当前版本串换成 `VERSION_PLACEHOLDER`（`<VERSION>`）**，快照里也写占位符，`update` 写出来的同样是占位符。反验过：把快照改回 `1.1.69` 而实际 `1.1.72` 仍会红。

**11.112 技术侧 T9 收尾：profiling 数字（release 实测）+ 依赖决策复核** —— 验收：**529 passed / 2 ignored**（只加打印与一条断言）；clippy 零告警。
- **复现命令**（仓库根没有 `Cargo.toml`，必须带 `--manifest-path`）：`cargo test --manifest-path src-tauri/Cargo.toml --release -p virlen-cli --lib -- --ignored --nocapture`
- **实测（2026-12-06 release，Windows 10）**：3000 行首帧 **2 ms**；2000 次滚轮帧 **合计 <1 ms（≈0.5 µs/帧）、`rows_builds` 增量 0**；整帧渲染纯滚动帧 **≈0.49 ms/帧**；每帧内容都变（流式）**≈2.75 ms/帧**；进程启动 + 读脚本 ≈14 ms。
- **结论一：滚轮永远不重排，现在是断言而非印象** —— `scrolling_a_long_transcript_is_cheap` 记下 `rows_builds()`，滚 2000 次后 `assert_eq!`；滚动帧成本只剩「切片 + 整帧渲染」，与对话长度无关。
- **结论二：内容变更帧随行数线性** —— 2.75 ms/3000 行来自「全量重排」而非渲染；`transcript_rows` 的失效条件是 `rev` 变，一变就整段 `rows::build_marked` + `measure`。3000 行下仍远低于 100 ms 重绘节流 → **这一步不做增量重排**；单帧超过 ~8 ms（约 1 万行且每帧流式追加）时再上「按 `rev` 分段缓存」。
- **整帧渲染固定成本 ≈0.5 ms/帧**（selftest 的 `frame_text`，含 TestBackend，量到的是**上界**）。
- **未做**：真终端连续滚轮 100 次 + `VIRLEN_CLI_TUI_STATS=1` 手验**未跑**（本环境无交互终端）。
- 依赖复核：§8 六行结论逐条对代码核对无变化（`base64` 仍手写、`markdown` 仍手写、`match_files` 仍子串、无 `portable-pty`）。

**11.113 技术侧 T8 步骤 5：键位覆盖表（`<数据根>/cli-keybinds.json`）** —— 验收：**538 passed / 2 ignored**（+9）；clippy 零告警。
- **落点**：新 `tui/keybinds.rs`（`ACTIONS` / `parse` / `build` / `apply` / `rewrite_keys` / `load` / `parse_key_name`）；接线三处：`input.rs::map_key`（归一化后查表）、`app/mod.rs::run_tui`（第一帧前 `load`）、`view/help.rs`（`F1` 浮层按覆盖改写键名）。
- **语义只有一条：`Key → Key` 替换**（`state/key.rs` 的语义 `match` 一行未动）；`input.rs::map_key` 拆成私有 `normalize` + `keybinds::apply`。
- **哪些能改**：`ACTIONS` 只列非文本输入动作；新键**禁止**是输入命脉键（`Enter` / `Newline` / `Tab` / `Backspace` / `Delete` / 任意普通字符）—— fail-closed。
- **旧键必须失效**：靠插入顺序先 `旧键 -> None` 再 `新键 -> 动作默认键`（「A 的新键正好是 B 的默认键」自然变成 B 被接管）。
- **冲突 = 抢占别人的默认键，不是错**：双方**互换**键不警告；单方面抢占才警告，文案点名双方。
- ⚠️ **提示进消息区，不进 stderr**（进屏前写的 stderr 会被第一帧清掉）→ `UiEvent::Notice`；无冲突时不提示，只写 `%TEMP%\virlen-cli-tui.log`。
- ⚠️ **整份不生效而不是静默退回默认**：坏 JSON / 未知动作名 / 未知键名 / 值类型不对 / 绑到命脉键，任一条都让整份配置作废并报一行错（与 `parse_palette` 同口径）。唯一不报错的是「指回默认键」。
- **`F1` 浮层跟着改**：`rewrite_keys` 换掉默认键名（禁用显示 `(禁用)`，按名字长度降序替换）；`/help` 的**文本**仍是默认键位（plain 模式没有键盘映射）—— 已登记的偏差，以 `F1` 为准。
- ⚠️ **键名这层是唯一源**：`selftest::parse_key` 搬进 `keybinds::parse_key_name`（`Result` 版），三个入口用同一张名字表；认不出的名字在配置里直接报错。
- **文档示例订正**：`"cancelTurn": "esc esc"` 实现不了 —— 覆盖表只能换「哪个键」，**双击语义属于动作**；§4.4 已改成 `"esc"`。
- ⚠️ **测试不能装全局表**：`TABLE` 是 `OnceLock`，装一次撤不掉 → 核心逻辑全做成接受 `&Table` 的纯函数，只有 `load` 负责装。
- **未做**：真终端手验（写配置 → 按新键看效果）未跑。

**11.125 行缓存只认 `rev`，而写入点不推 `rev` —— 按键写进来的内容永远不上屏** —— 验收：**543 passed / 2 ignored**；clippy 零告警。
- **症状（同一根因）**：① 提交后**自己那一句不出现**，要等引擎第一个事件；② `/copy` 回显、`Ctrl+C` 清空草稿的「输入已清空」、忙时「已排队 N 条」这类**纯按键产生**的行**永远不出现**；③ `/find` 命中高亮不显示。
- **根因**：`RowsCache` 失效条件只有 `(width, rev, spin)`，而 `rev` 原先**只在 `state/event.rs::apply` 入口一处** `touch()` 推进 —— 按键路径根本不走 `apply`；`apply_key` 只置 `dirty` →「该重画」成立、「缓存该失效」不成立。538 条用例没有一条踩到（造内容全走 `st.apply`，检查按键的又只读 `st.transcript()` 不读帧）。
- **第二条（顺带修）**：`apply` 无条件 `touch()` 而 `touch()` 顺手清鼠标选区 → `Usage` / `ContextUsage` 这类**纯计数事件每帧都来**，「回合中拖选复制」必然失败。
- **修法**：**内容写入点自己推进版本号** —— `TranscriptState::{push, insert_at, prepend, clear}` + `apply` 内的原地改写（`append_assistant` / `set_assistant` / `finish_tool_row` / `tool_tail`）、`UiEvent::Themes`、`find_{open,close,push,backspace,next,prev}`；`apply` 末尾只按「`rev` 变了没有」决定要不要作废选区。
- ⚠️ **纪律：凡 `rows::build` 读到的状态，都必须进缓存键或自带 `rev` 推进**（内容、折叠位、思考开关、实时输出尾巴、搜索命中、主题色）。漏一个的症状不是「少画一行」，而是「新内容压根不上屏」。
- 回归：`view/tests.rs` 新增 `the_submitted_prompt_is_visible_in_the_same_frame` / `a_key_driven_notice_is_visible_in_the_same_frame` / `the_find_highlight_invalidates_the_row_cache` / `counter_only_events_keep_the_mouse_selection`（都是**帧级**断言 + `rows_builds` 计数）。
- **另一处**：`keybinds::build()` 现在拒绝「两个动作绑到同一个新键」（此前后写覆盖先写 → 一个动作**静默失效**且一句警告都没有）；用例 `two_actions_on_the_same_new_key_are_rejected`。

**11.126 TUI 第二批 review 修复（路径类提问 / 帧内 O(n) 扫描 / 压缩取消 / OSC52 上限）** —— 验收：**549 passed / 2 ignored**；clippy 零告警；golden 未变。
- **① 以 `/` 开头的正文被当「未知命令」吞掉**：`/etc/hosts 是什么意思`、`/a/b.rs 解释一下` 这类**提问**以前一律 `Slash::Unknown`。修在解析层 `commands::is_command_name`：命令名只可能是字母 / 数字 / `-` / `_` / `?`，**带 `/` `\` `.` `:` 的一律当正文**（单独的 `/` 仍算命令）。`/retry` `/edit` 的「跳过命令回显行」判据因此不需要特判。
- **② 每帧 O(行数) 扫「有没有运行中的工具行」**：改成**派生缓存 key 在 `rev` 上**（`TranscriptState::has_running_tool`），内容不变两次整数比较即命中。**不手工增减计数器**（`trim` / `prepend` / 原地翻状态漏一处就是「spinner 永远不转」或「工具早结束了还每 100ms 全量重排」）。
- **③ 压缩期间「停止」无响应**：主循环对 `compress_session` 是**阻塞 await**（AI 摘要几十秒），期间收不到 `act_rx`；状态机在压缩中又把 `Ctrl+C` 当退出、`Esc` 什么都不做。修法：`compress_session` 收 `&CancellationToken`，令牌放在 `Chat::compress_cancel`（`Arc<Mutex<CancellationToken>>`，**每轮 `reset` 新令牌**），**TUI 线程**在「压缩中 + `Action::Cancel`」时直接置位。取消**不是失败**：core 在落库前返回，上下文一字未改，界面只回「已取消压缩」（与桌面端 §11.84 同语义）。
- **④ 两处无界载荷**：`tool_tail` 超限裁剪改成「`char_indices` 找切点 + `drain` 原地移位」（原来每个 chunk 都 `chars().rev().take()` 再重建整串）；`/copy all` 的 OSC52 载荷截到 `CLIPBOARD_MAX_CHARS`（10 万字符）并在回显写明「原文 N 字符，已截断」。
- 回归：`commands::path_like_input_is_a_prompt_not_a_command`、`state::path_like_prompt_starts_a_turn`、`spinner_only_repaints_while_a_tool_is_running`、`cancel_keys_work_while_compressing`、`tool_tail_keeps_the_tail_and_cuts_on_char_boundaries`、`copy_all_is_capped_and_says_so`。
- **未做**：真终端手验未跑（「AI 摘要中按 Esc 两次 → 秒回『已取消压缩』→ 上下文占用不变」）。

**11.127 引擎发了、界面没动静（事件消费闭环）+ 终端集成三件（CSI 2026 / 原生剪贴板 / 工具耗时）** —— 验收：`cargo test -p virlen-cli --lib` **575 passed / 3 ignored**、`-p virlen-core --lib` **1345 passed**、clippy 零告警；golden 四帧只有 1 行变（工具结果行多 `· 4.2s`）。
- **症状**：引擎在重试（`retrying`）、模型正在累积工具参数（`tool_progress`）时，TUI 界面**什么都没有**（桌面端两处都有提示）。
- **根因一（守门只做了一半）**：`tui/tests.rs::every_sink_branch_is_classified` 只校验「`sink.rs` 有分支 → 表里登记」，**不校验「引擎会发 → 表里登记」** → `retrying` 落进 `Class::Unknown`，`map::note_unknown` 写一行日志就 `return`，界面上什么都没发生。**根因二（登记了但理由写错）**：`tool_progress` 在 `IGNORED` 里，理由写「工具实时输出走 raw `agent:tool-output`」—— 把「**模型正在累积工具参数**」（`{index,name,chars}`，`llm_round.rs` 的 `StreamEvent::ToolArgsProgress`）与「工具正在跑」混成一件。**理由门槛比条目本身更重要**（它决定后人能否分清「故意」与「忘了」）。
- **修法 0（先补门再补功能）**：core 新增 `agent/event_types.rs`，`AGENT_EVENT_TYPES` 由**源码扫描自检**（扫 `AgentEvent::new(` 的首个 `snake_case` 字面量 + `AgentEvent::error(`）保证与 emit 点逐项相等 → 漏补常量时 **core 自己红**；CLI 侧断言清单 ⊆ `HANDLED ∪ IGNORED ∪ FALLBACK`，`IGNORED` 理由门槛提到「长度 ≥ 12 且归入某一类」；`vision_image_created` 顺带补进 `IGNORED`。
- **修法 A（`retrying`）**：`RetryState { attempt, max, deadline_ms, error }`，倒计时用**绝对截止时刻**；`apply()` 入口「**任何非 `Retrying` 事件都清空**」（与桌面端 `event-handler.ts` 逐字对齐）。footer 左区**替换**「思考中 Ns」为 `正在重试 2/5（3s 后）`（全角括号 = 确定 2 列），三级宽度降级 `retry_label`。**不写窗口标题**（重试 3 次会闪 3 次系统标题）。
- **修法 B（`tool_progress`）**：footer 在「思考中」**之后追加** `正在写入 edit_file（1.2k 字符）`；清空点 `ToolStart` / `ToolDone` / `RunFinished` / `Compressing(true)`；优先级低于 retrying。字数格式 `count()` 提到 `state/mod.rs`（**同一个数在两行必须同一口径**）。
- **修法 C（工具耗时，与原方案的一处偏差）**：原打算在 `sink.rs` 自己计时，实读发现**引擎已量好**（`message.elapsedMs`，落库字段与历史同一份）→ 直接读它（省一份内存表，历史回放与实时自动同一个数）。没有就不显示（不是 `0.0s`）。detail 变成 `ok · 1.2k 字符 · 4.2s`，`elapsed_text` 上限 6 列。⚠️ **不做「运行中实时秒数」**：每 100ms 改工具行 `detail` 会 `touch()` 整段行缓存，把 T9 的「纯滚动帧 0.49ms / `rows_builds` 增量 0」打回去。
- **修法 D（CSI 2026 逐帧同步）**：`term.rs` 新增 `SYNC_BEGIN/END` 与 `run_synced`（成对性收在**一处**）；`draw` 把 `autoresize + draw` 包进去（否则流式时撕裂 / 闪烁）。⚠️ **begin/end 的 IO 错误不进 `fails`**（否则不认 2026 的 conhost 会被判成连续绘制失败 → 误降级）；逃生阀 `VIRLEN_CLI_NO_SYNC_UPDATE=1`。
- **修法 E（原生剪贴板 + 诚实回显）**：新 `tui/clipboard.rs`，Windows 走 `CF_UNICODETEXT`（`OpenClipboard` 被占用 3×20ms 重试 → `EmptyClipboard` → `GMEM_MOVEABLE` + UTF-16LE → `SetClipboardData`；成功句柄归系统），失败退 OSC52。**回显改由 IO 完成方回灌** `UiEvent::CopyResult { chars, total, outcome, report }`（以前那句「已复制 N 字符」是排队时就写死的 —— conhost 不实现 OSC52，拖选复制会静默无效却报成功）。三档文案 + `total > chars` 补「原文 N 字符已截断」；回显去处由 `CopyReport` 定（拖选 → footer，`/copy` → 消息区）。依赖 `windows-sys 0.61` 已在 lockfile，只加在 `virlen-cli`。
- **修法 F（`/sessions` 可搜索）**：`PickerPurpose::filterable()` 的 `matches!` 加上 `Sessions`；构建 `PanelList` 处还要显式 `.filterable(...)`（只改前者不够，面板照样不吃字符）。
- **修法 G（kill ring / `Ctrl+Y`）**：`EditorState` 新增 `kill_ring: Vec<String>`（上限 10）与 `kill_run`；四个删除点（`Ctrl+U` / `Ctrl+K` / `Ctrl+Backspace` / `Ctrl+Delete`）压入，**累积口径按 readline**（判据是「上一次动作就是 kill」，在 `snapshot()` 开头清 `kill_run`，**不用时钟**）；`Ctrl+Y` 粘回最近一条且 `snapshot(false)` 所以可 `Ctrl+Z` 撤销。⚠️ **键位冲突**：`Ctrl+Y` 原是「重做」，本轮按 readline 让给 yank，**重做改到 `Ctrl+Shift+Z`**（老终端不区分两者，那里重做退回撤销）。`keybinds` 的动作表 / 键名表 / 显示名三处一起改。**不做 `Alt+Y`**（多数终端送 `ESC y`，与「Esc 上膛取消回合」冲突）。
- **修法 H（上下文分级 + footer 字形）**：`ctx N%` 按 `>=90` error+BOLD / `>=70` warning / 其余 faint；⚠️ **阈值只影响颜色**（压缩闸门是 core 的 `COMPRESS_MIN_RATIO = 0.4`，别混）。footer 的 `⏸`（U+23F8）是**歧义宽度**字符而 footer 是撑满宽度的行 → 去掉图标。
- **未做 / 未验**：① **真终端手验全部未跑**（WT / conhost / tmux 各看一次长回答有没有整屏闪烁；剪贴板粘到别的程序；拔网线看倒计时；`Ctrl+K` / `Ctrl+Y` / `Ctrl+Z`）。② **顺序输出模式（`run/render.rs`）仍不显示 `retrying` / `tool_progress`**（那一通道一行一条不能重画，是另一个设计问题；它没有分类表，也不会被断言抓到 —— 第二个已知缺口）。③ 本项只让 golden 变 1 行。④ P3 三项（markdown 表格 / 工具正文语法高亮 / 退出后留 scrollback）延后。
- 回归：core `event_types_match_emit_sites` / `manifest_is_sorted_and_unique`；CLI `every_engine_event_is_classified`；state / view / term 共 20 余条（`retrying_*`、`tool_progress_*`、`tool_row_shows_the_elapsed`、`footer_line_has_no_ambiguous_width`、`context_percent_colour_depends_on_the_usage`、`sync_sequences_are_exactly_the_spec_bytes`、`with_sync_writes_end_even_when_the_closure_fails`、`sync_can_be_switched_off` 等）。

**11.128 模型面板的分组头键盘走不进去（只能鼠标点）** —— 根因：`PanelList` 的 `index` 只是 `items` 下标，↑/↓ 走可见候选、←/→ 折叠光标项所在组 → **默认折叠的组**（模型面板只展开当前 Provider）形成死结（组里没有可见候选 → 光标进不去）。
- **修法：光标从「候选下标」改成行目标 `Sel { Item(i), Group(g) }`**（`state/panel.rs`）：↑/↓ 在 `rows()` 之间走（分组头是停靠点，与鼠标点分组头同一目标）；回车在头上 = 折叠 / 展开（`picker_confirm` 先问 `on_group_header()`）；←/→ 语义不变。
- **三处自愈（`normalize`）**：候选被折叠掉 → 回到**自己那一组的分组头**；搜索中 → 第一条命中的候选；目标整组不命中 → 第一行。
- **渲染跟着光标走**：`view/panel.rs` 从 `list.cursor()` 取高亮，光标所在分组头整行反显（否则键盘移过去屏幕上没变化）；底部提示改「↑/↓ 选择（能停在分组头）· Enter 确认/折叠 · 输入筛选」（golden `models.txt` 重写）。
- 用例（+3 → 578）：`collapsed_groups_hide_their_items_and_movement_skips_them`、`clicking_a_header_parks_the_cursor_there`、`arrows_toggle_the_group_under_the_cursor`、`the_group_header_under_the_cursor_is_highlighted`；既有 `list.index()` 断言（18 处）改口成 `Option<usize>`。⚠️ 未实测：浅色主题下的反显观感、分组多于一屏时的窗口跟随。

**11.129 会话清单被截断 / 切 Agent / 切工作目录（core 先行）** —— 验收：`virlen-cli --lib` **590 passed / 3 ignored**、`virlen-core --lib` **1351 passed**、clippy 零告警、golden 未变。
- **会话清单不再截断**（`/sessions` 面板 10 条、侧边栏 60 条原来是界面层 `.take(max)` 硬截断 → 第 11 条以后的会话在界面上不存在，而面板搜索**只搜已下发候选** → 「搜也搜不到」）：`load_session_choices(None)` 给全部，`SESSION_LIST_MAX` 只剩顺序输出模式在用。面板补翻页键 `PgUp`/`PgDn` = 10 行、`Home`/`End`（`PICKER_PAGE` + `PanelList::select_edge`）。⚠️ 侧边栏每帧**只拷可见那几行**（原来整张表拷贝，不截断后就是每帧几百次字符串分配）。**未做**：`list_sessions()` 仍是全量读（连 `system_prompt` 反序列化），下一步该在 DB 层做轻量投影 + 分页。
- **`/agent`：CLI 以前完全忽略会话里的 `agentId`**（`Resources` 不读 `app_settings.agents`）—— 同一条会话在桌面端被限制成「只能读文件」，CLI 里却能删文件。新增 `session_rt/agents.rs`：`AgentProfile` 解析（`allowTools` **三态**照抄 `src/domain/tools/allowed.ts`：缺字段 = 不限制 / `[]` = 一个都不给 / `[names]` = 只给名单）、`projectRulesFile` 三态、技能元信息走 core 的 `native_tools::skill_metas`（禁止另写一份；技能对每个 Agent 全局可见）。`Resources` 多 `all_tool_defs`（**未过滤**全集）与 `apply_agent()` —— ⚠️ 切 Agent 必须从全集重建工具表（在已过滤的表上再过滤只能越切越少）；`rebuild_system_prompt()` 同时重读项目规则。进入会话最后一步 `apply_session_agent`（被删的 Agent 退回「不限制」；新会话用 `__default__` 并写进会话字段）。**刻意不跟** `defaultModel` / `defaultParams`。面板 `PickerPurpose::Agent` + `Action::SwitchAgent`（可搜索可翻页）；`/agent <id>` 同一条链；/status 多一行 `Agent : 名字 (id) · 工具 N`。
- **`/cd` 逻辑落在 core**（桌面端右键菜单同一个函数，§11.130）：新建 `virlen-core/src/agent/workspace.rs` —— `normalize_workspace`（`~` / `%USERPROFILE%` 走 `sandbox::paths::expand_user_path`、相对路径按**当前会话目录**解析、必须存在且是目录再 canonicalize）、`rebase_system_prompt`（只改 `- Current working directory: …` 那一行；没有环境段就**不动**）、`switch_session_workspace`（⚠️ **写库失败回滚内存**，否则内存 A / 库里 B）。与「工作目录不可变」不矛盾：`resolve_workspace` 拒绝的是**隐式覆盖**，这里是用户显式动作。CLI 侧 `/cd`（查看）/ `/cd <目录>` / `/cd -n <目录>`（只给下一条 `/new`，一次性 `pending_workspace`）；切换后必须一起换三处：`security.workspace`、提示词（环境段 + 新目录 `AGENTS.md`）、`@` 文件索引（`rescan_files`）。⚠️ 还没落库的新会话走 `NoopSessionRepo` → 只改内存。
- 回归：`switch_agent` 三件 + 从全集重建 + 缺 Agent 报错 + 新会话取默认 Agent + `allowTools` 三态；面板相关（开在「当前」上 / 200 条会话搜索命中第 200 条 / 侧边栏 80 条不截断 / 翻页）；core `workspace` 6 条。**未验**：真终端手验（切只读 Agent 后模型不再调写工具 / `/cd` 后 `@` 补全落到新目录 / 几百条会话翻页手感）。