//! 按键 → 动作（`impl UiState` 的按键处理段）：多行输入编辑（按字符下标）、历史上下翻、
//! 交互应答键位、滚动、`Ctrl+C` 两义性（运行中 = 取消，空闲 = 退出）；`input.rs` 只把 crossterm
//! 按键归一化成 `Key`。

use super::*;
use crate::tui::commands::{CompressArg, EffortArg, ModelArg, Slash};
use serde_json::json;

/// 滚轮一格滚几行。
///
/// 3 行/格对齐 opencode 的默认值（它把 wheel 交给 `CustomSpeedScroll(3)`）；PgUp/PgDn 才是整页
/// （`view_rows - 1`）。**滚轮负责细看、翻页负责大跳** —— 两者相等的话，滚轮就失去了存在意义
/// （一格跳一屏等于没有平滑滚动）。
const WHEEL_STEP: i32 = 3;

/// 侧边栏一格滚几条会话。
///
/// 与消息区的 [`WHEEL_STEP`] 刻意不同：侧边栏一条就是一个会话（条目短、数量少），一格 1 条太磨人，
/// 3 条又容易错过想找的那条 —— 2 条是手感上的折中。
const SIDEBAR_WHEEL_STEP: i32 = 2;

impl UiState {
    // ==================== 按键 ====================

    /// 处理一个按键；需要异步侧配合时返回动作
    pub(crate) fn apply_key(&mut self, key: Key) -> Option<Action> {
        self.dirty = true;
        // 「已复制 N 字符」只活到下一次按键（拖动期间不闪也 不清）
        if !matches!(key, Key::Drag(..) | Key::Release(..)) {
            self.copy_notice = None;
        }
        // 鼠标三件事：按下 = 点击（命中可点区域）或选区起点；拖动 = 挪选区终点；
        // 抬起 = 复制。它们**不属于任何按键语义**，因此在下面那三个「谁接管键盘」的
        // 分支**之前**处理 —— 否则面板开着时用户点面板行会什么也不发生。
        match key {
            Key::Click(column, row) => return self.click(column, row),
            Key::Drag(column, row) => {
                self.extend_selection(column, row);
                return None;
            }
            Key::Release(column, row) => {
                // 抬起点也收下：Windows 不一定补最后一帧 Drag（拉得快时终点会差几列）
                self.extend_selection(column, row);
                self.finish_selection();
                return None;
            }
            _ => {}
        }
        // 其余按键：选区属于上一帧的屏幕，一律失效（Ctrl+C / Esc 在自己的分支里处理：
        // 它们对选区有别的意思 —— 复制 / 取消，所以不能先被抹掉）
        if !matches!(key, Key::CtrlC | Key::Esc) {
            self.clear_selection();
        }
        // 面板优先：本地选择面板（TUI 自己发起）> 引擎交互（授权 / 选择）> 正常输入
        if self.picker.is_some() {
            return self.key_for_picker(key);
        }
        if self.interaction.is_some() {
            return self.key_for_interaction(key);
        }
        // 补全浮层：↑↓ 选项、Tab / Enter 采纳、Esc 关闭。**必须排在提交之前** ——
        // 用户敲 `/comp` 按回车是想补全，不是想把半截命令发出去。
        if self.completion_open() && self.key_for_completion(key) {
            return None;
        }
        match key {
            Key::Char(c) => {
                self.insert_char(c);
                None
            }
            Key::Newline => {
                self.insert_char('\n');
                None
            }
            // 补全浮层没开时的 Tab：什么也不做（不当成两个空格，也不往输入框里塞任何东西）
            Key::Tab => None,
            Key::Enter => self.submit_input(),
            Key::Backspace => {
                self.backspace();
                None
            }
            Key::Delete => {
                self.delete();
                None
            }
            Key::Left => {
                self.cursor = self.cursor.saturating_sub(1);
                None
            }
            Key::Right => {
                if self.cursor < self.input.chars().count() {
                    self.cursor += 1;
                }
                None
            }
            Key::Home => {
                let (start, _) = self.line_bounds();
                self.cursor = start;
                None
            }
            Key::End => {
                let (_, end) = self.line_bounds();
                self.cursor = end;
                None
            }
            // 多行输入里 ↑↓ 先走光标行；单行时才翻历史
            Key::Up => {
                if self.multiline() {
                    self.cursor_line_up();
                } else {
                    self.history_prev();
                }
                None
            }
            Key::Down => {
                if self.multiline() {
                    self.cursor_line_down();
                } else {
                    self.history_next();
                }
                None
            }
            Key::PageUp => {
                self.scroll_page(true);
                None
            }
            Key::PageDown => {
                self.scroll_page(false);
                None
            }
            // 滚轮：**按指针位置分流** —— 落在侧边栏上 = 翻会话清单（一格一条），
            // 否则翻消息区（一格 3 行）。（面板开着时走不到这里 —— 上面两个分支接管按键，
            // 滚轮在面板里什么也不做：面板只有 3~10 行，不需要滚，而「滚了背后那段」反而让人
            // 以为改错了行。）
            Key::WheelUp(column, row) => self.wheel(true, column, row),
            Key::WheelDown(column, row) => self.wheel(false, column, row),
            // 点击 / 拖动 / 抬起已在函数开头处理 —— 这里只为枚举穷尽
            Key::Click(..) | Key::Drag(..) | Key::Release(..) => None,
            Key::Esc => {
                if self.running {
                    Some(Action::Cancel)
                } else if self.sel.is_some() {
                    // 有选区时 Esc 先取消选区（与 opencode 同口径）；选区没了再按也什么也不做
                    self.clear_selection();
                    None
                } else {
                    // 空闲时 Esc **什么也不做**（不当成退出，避免误触）。
                    // 以前它还是「回到底部」—— 那个职责已交给输入块面板**外**上方那一行右边的可点
                    // 「跳转到底部」（与 opencode 同一处形态）：一个键在同一时刻只该有一个意思，
                    // 而「滑上去之后怎么回去」在屏幕上看得见、就不需要背键位。
                    None
                }
            }
            Key::CtrlC => {
                if self.running {
                    Some(Action::Cancel)
                } else if self.selection().is_some() {
                    // 有选区时 Ctrl+C = 复制（与 opencode 一致），**不是**清输入 / 退出：
                    // 用户刚拖完一段正文，此刻按 Ctrl+C 想要的百分之百是把它拷走。
                    self.finish_selection();
                    None
                } else if !self.input.is_empty() {
                    // 有草稿时 Ctrl+C 是「丢掉这段」，不是「退出进程」—— 否则一段长输入会因为
                    // 一次手滑蒸发（与 opencode 的 `prompt.clear` 同口径）。再按一次（输入框空了）才退出。
                    self.clear_input();
                    self.push(OutLine::new(
                        LineKind::Notice,
                        "（输入已清空：再按一次 Ctrl+C 退出）",
                    ));
                    None
                } else {
                    self.should_quit = true;
                    Some(Action::Quit)
                }
            }
            Key::CtrlD => {
                self.should_quit = true;
                Some(Action::Quit)
            }
        }
    }

    /// 滚轮：指针在侧边栏上就翻会话清单，否则翻消息区。
    ///
    /// 为什么按**位置**分流而不是按「哪个区域还能滚」猜：同一个滚轮在两块区域上语义本来就不同，
    /// 指针在哪就滚哪儿是用户唯一的预期。侧边栏区域由渲染期登记（[`UiState::set_sidebar_zone`]），
    /// 没画侧边栏时它是 `None` → 一律滚消息区（与加侧边栏之前完全一致）。
    fn wheel(&mut self, up: bool, column: u16, row: u16) -> Option<Action> {
        if let Some(r) = self.sidebar_zone() {
            let inside = column >= r.x && column < r.right() && row >= r.y && row < r.bottom();
            if inside {
                // 上滚 = 看**更新**的会话（回到列表开头）—— 列表把最新排在最上面。
                // 与消息区相反（那里“向上”= 更早的内容）：这里没有「更早」的概念，
                // 只跟“屏幕往上走”对齐。一格 2 条（见 `scroll_sessions`）。
                self.scroll_sessions(if up { -SIDEBAR_WHEEL_STEP } else { SIDEBAR_WHEEL_STEP });
                return None;
            }
        }
        self.scroll_by(if up { WHEEL_STEP } else { -WHEEL_STEP });
        None
    }

    /// 一次点击：命中哪个目标就做什么（没命中 = 什么也不做）
    ///
    /// ⚠️ 授权 / 选择面板**不接受点击**（只认键盘）：那是安全闸门，误点一下就可能放行一条命令，
    /// 与「不动就回车 = 拒绝」同一条口径（见 `key_for_interaction`）。面板里的鼠标点击没收益。
    fn click(&mut self, column: u16, row: u16) -> Option<Action> {
        let Some(target) = self.click_at(column, row) else {
            // 没点到任何可点区域：落在消息区里就是一次**选区**的开始（鼠标拖选的起点）
            self.begin_selection(column, row);
            return None;
        };
        // 点到了东西：旧选区作废（它属于上一帧的屏幕）
        self.clear_selection();
        match target {
            // 输入块里的模型名 → 与敲 `/model` 完全同一条链（候选由 `app` 下发）
            ClickTarget::Model => {
                if self.picker.is_some() || self.interaction.is_some() {
                    return None;
                }
                Some(Action::Slash(Slash::Model(ModelArg::List)))
            }
            // 输入块里的推理强度 → 面板由状态机自己开（档位已随事件下发，不必问 `app`）
            ClickTarget::Effort => {
                if self.picker.is_some() || self.interaction.is_some() {
                    return None;
                }
                self.open_effort_picker();
                None
            }
            // 面板行：先高亮到这一行再确认 —— 与「↑↓ 移过去 + Enter」等效
            ClickTarget::PickerRow(index) => {
                self.picker.as_ref()?;
                self.picker_select(index);
                self.picker_confirm()
            }
            // 分组头：折叠 / 展开（不关面板、不选东西）
            ClickTarget::PickerGroup(group) => {
                self.picker.as_ref()?;
                self.picker_toggle_group(group);
                None
            }
            // 侧边栏的一条会话：与 `/sessions <id>` 同一条链（忙闸在 `app` 侧）
            ClickTarget::SessionRow(index) => {
                if self.picker.is_some() || self.interaction.is_some() {
                    return None;
                }
                let id = self.sessions.get(index)?.id.clone();
                Some(Action::SwitchSession(id))
            }
            // 侧边栏底部「新建会话」= `/new`
            ClickTarget::NewSession => {
                if self.picker.is_some() || self.interaction.is_some() {
                    return None;
                }
                Some(Action::Slash(Slash::New))
            }
            // 输入块上方的「跳转到底部」：纯视图动作（不读库、不开面板）
            //
            // 面板 / 交互浮层开着时同样不接：那时鼠标归浮层（与「面板开着时滚轮不参与」
            // 同一条口径），否则会出现「点了按钮、背后那段动了、面板还在」的静默行为。
            ClickTarget::JumpToBottom => {
                if self.picker.is_some() || self.interaction.is_some() {
                    return None;
                }
                self.scroll_to_bottom();
                None
            }
        }
    }

    /// 补全浮层期间的按键；返回 `true` = 这个键被浮层消费了。
    ///
    /// 只有「命令没敲全」时 Enter 才用于补全：敲全了（`/help`）回车就是执行 ——
    /// 否则完整命令永远发不出去（用户会觉得命令坏了）。
    fn key_for_completion(&mut self, key: Key) -> bool {
        match key {
            Key::Up => self.completion_move(-1),
            Key::Down => self.completion_move(1),
            Key::Tab => {
                self.completion_accept();
            }
            Key::Enter => {
                if self.completion_command_is_exact() {
                    return false;
                }
                self.completion_accept();
            }
            Key::Esc => self.completion_close(),
            _ => return false,
        }
        true
    }

    /// 本地选择面板期间的按键。
    ///
    /// 与授权面板同一套安全口径：**方向键 / Enter / Esc 以外的键默认不参与选择**，
    /// 普通字符一律不落进输入框（用户此刻很可能在盲打下一句消息）。
    /// 唯一的例外是**可过滤面板**（模型）：那里字符就是搜索词 —— 面板本身是模态的，
    /// 不存在「打到输入框里去」的可能。
    fn key_for_picker(&mut self, key: Key) -> Option<Action> {
        let filterable = self
            .picker
            .as_ref()
            .map(|p| p.list.is_filterable())
            .unwrap_or(false);
        let grouped = self
            .picker
            .as_ref()
            .map(|p| p.list.has_groups())
            .unwrap_or(false);
        match key {
            Key::Up => {
                self.picker_move(-1);
                None
            }
            Key::Down => {
                self.picker_move(1);
                None
            }
            // 分组面板：←/→ = 收起 / 展开当前分组（不再是「上/下一项」——分组本身就是用方向键管的）
            Key::Left if grouped => {
                self.picker_collapse_current(false);
                None
            }
            Key::Right if grouped => {
                self.picker_collapse_current(true);
                None
            }
            Key::Left => {
                self.picker_move(-1);
                None
            }
            Key::Right => {
                self.picker_move(1);
                None
            }
            // 可过滤面板：字符进搜索框（Backspace 删）
            Key::Char(c) if filterable => {
                self.picker_type(c);
                None
            }
            Key::Backspace if filterable => {
                self.picker_backspace();
                None
            }
            Key::Enter => self.picker_confirm(),
            Key::Esc | Key::CtrlC => {
                match self.picker.as_ref().map(|p| p.purpose) {
                    // 设置的第二级：退回设置清单（**不写回显** —— 来回按 Esc 不该把消息区刷满）
                    Some(PickerPurpose::SettingValue(key)) => {
                        self.close_picker();
                        self.reopen_settings_picker(Some(key));
                    }
                    // 其余面板：直接关掉，并按面板用途回一句「刚才取消的是什么」
                    Some(p) => {
                        self.close_picker();
                        self.push(OutLine::new(LineKind::Notice, p.cancel_line()));
                    }
                    None => self.close_picker(),
                }
                None
            }
            // 其余键：不参与选择，也不落进输入框
            _ => None,
        }
    }

    /// 交互待答期间的按键。
    ///
    /// 两种交互的键盘模型刻意不同：授权（`confirm_*`）是显式二选一（←/↑ = 拒绝、→/↓ =
    /// 允许、Enter 确认当前高亮项，默认「拒绝」；普通字符一律不接受 —— 用户此刻很可能正在打下一句
    /// 消息）；选择（`user_choice` 等）仍是行输入（不是安全闸门，序号 / 文本都可用）。
    ///
    /// ⚠️ 历史实现把授权也做成「行输入 + 回车放行」（空白 = 允许）：用户打字时的一次误触 Enter 就直接
    /// 批准了危险命令。这条 fail-open 已被移除，回归用例见
    /// `state/tests.rs::confirm_defaults_to_deny_so_a_stray_enter_never_approves`。
    fn key_for_interaction(&mut self, key: Key) -> Option<Action> {
        // ① 只影响「交互内部状态」的键（选择移动 / 行编辑）：吞掉，不产生动作
        if let Some(it) = self.interaction.as_mut() {
            match (it.is_confirm(), key) {
                (true, Key::Left) | (true, Key::Up) => {
                    it.confirm = it.confirm.left();
                    return None;
                }
                (true, Key::Right) | (true, Key::Down) => {
                    it.confirm = it.confirm.right();
                    return None;
                }
                // 授权面板不吃普通字符（含 Backspace / Delete）：不污染输入框，也不改变选择
                (true, _) => {}
                (false, Key::Char(c)) => {
                    it.input.push(c);
                    return None;
                }
                (false, Key::Backspace) => {
                    it.input.pop();
                    return None;
                }
                (false, _) => {}
            }
        }
        // ② 结束这次交互的键（其余键在此被忽略）
        match key {
            Key::Enter => self.answer_interaction(),
            Key::Esc | Key::CtrlC => self.cancel_interaction(),
            _ => None,
        }
    }

    /// 确认当前交互：授权 = **高亮项**，选择 = 已输入的文本
    fn answer_interaction(&mut self) -> Option<Action> {
        let (request_id, payload, line) = {
            let it = self.interaction.as_ref()?;
            let payload = it.answer();
            let line = it.answer_line(&payload);
            (it.request_id.clone(), payload, line)
        };
        self.push(OutLine::new(LineKind::Notice, line));
        self.close_interaction();
        Some(Action::Reply {
            request_id,
            payload,
        })
    }

    /// 取消当前交互（Esc / Ctrl+C）—— 与授权面板选「拒绝」是同一条回执
    fn cancel_interaction(&mut self) -> Option<Action> {
        let request_id = self.interaction.as_ref()?.request_id.clone();
        self.push(OutLine::new(LineKind::Notice, "→ 已取消"));
        self.close_interaction();
        Some(Action::Reply {
            request_id,
            payload: json!({ "__kind": "cancelled" }),
        })
    }

    fn close_interaction(&mut self) {
        self.interaction = self.queue.pop_front();
    }

    /// 提交输入框：斜杠命令 / 普通提问（忙时排队）/ 退出
    fn submit_input(&mut self) -> Option<Action> {
        let text = self.input.trim().to_string();
        if text.is_empty() {
            return None;
        }
        // 忙时：**回合在跑就把这句排队**（与 opencode 的 queued prompts 同口径）——
        // 用户往往正是在看回答时想到了下一句，拒绝掉只会让它丢掉。
        // 压缩中不排队：压缩会重建上下文，排进去的句子得等到压缩结束后才能发，不如直接提示。
        if self.busy() {
            if self.running {
                self.clear_input();
                self.remember(&text);
                self.queued.push(text.clone());
                // 回显里带一眼预览（带引号才看得出哪是括号、哪是用户原话）
                let mut preview: String = text.chars().take(40).collect();
                if text.chars().count() > 40 {
                    preview.push_str("...");
                }
                self.push(OutLine::new(
                    LineKind::Notice,
                    format!(
                        "（已排队 {} 条，回合结束后自动发送）「{}」",
                        self.queued.len(),
                        preview
                    ),
                ));
            } else {
                self.push(OutLine::new(
                    LineKind::Notice,
                    "（正在压缩上下文，请稍候）",
                ));
            }
            return None;
        }
        self.clear_input();
        self.remember(&text);
        match crate::tui::commands::parse_slash(&text) {
            Some(Slash::Exit) => {
                self.should_quit = true;
                Some(Action::Quit)
            }
            // `/compress <mode>`：方式已定 → **直接发执行动作**（不必绕 `Action::Slash` 再转发一次）
            Some(Slash::Compress(CompressArg::Mode(m))) => {
                self.echo_command(&text);
                Some(Action::Compress(m))
            }
            // `/compress` 不带参数 → 弹选择面板：本回合**不产生动作**
            // （等用户在面板里选定后再由 `picker_confirm` 产生 `Action::Compress`）
            Some(Slash::Compress(CompressArg::Ask)) => {
                self.echo_command(&text);
                self.open_compress_picker();
                None
            }
            // `/effort`（不带参数 → 面板；带参数 → 直接改）：与点元信息行的「强度」同一份数据
            Some(Slash::Effort(arg)) => {
                self.echo_command(&text);
                match arg {
                    EffortArg::List => {
                        self.open_effort_picker();
                        None
                    }
                    EffortArg::Default => Some(Action::SetEffort(None)),
                    EffortArg::Set(v) => Some(Action::SetEffort(Some(v))),
                }
            }
            Some(cmd) => {
                self.echo_command(&text);
                // `/copy` 完全在 UI 侧完成（状态机只把文本放进待写队列，TUI 线程用 OSC52 写出）
                if let Slash::Copy(arg) = cmd {
                    self.copy_to_clipboard(arg);
                    return None;
                }
                Some(Action::Slash(cmd))
            }
            None => {
                // 用户提问：回显 + 进入「运行中」（与队列出队共用同一条 `start_turn`）
                Some(self.start_turn(text))
            }
        }
    }

    // ==================== 输入框编辑 ====================

    /// 回显一条斜杠命令（不进入「运行中」：命令不一定有回合）
    fn echo_command(&mut self, text: &str) {
        self.push(OutLine::new(LineKind::User, text.to_string()));
        self.scroll_to_bottom();
    }

    /// 输入框是否是多行（含换行符）
    fn multiline(&self) -> bool {
        self.input.contains('\n')
    }

    /// 字符下标 → 字节下标
    pub(super) fn byte_at(&self, char_idx: usize) -> usize {
        self.input
            .char_indices()
            .nth(char_idx)
            .map(|(b, _)| b)
            .unwrap_or(self.input.len())
    }

    /// 光标所在**逻辑行**的字符区间 `[start, end)`（不含换行符）
    fn line_bounds(&self) -> (usize, usize) {
        let chars: Vec<char> = self.input.chars().collect();
        let c = self.cursor.min(chars.len());
        let start = chars[..c]
            .iter()
            .rposition(|ch| *ch == '\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        let end = chars[c..]
            .iter()
            .position(|ch| *ch == '\n')
            .map(|i| c + i)
            .unwrap_or(chars.len());
        (start, end)
    }

    /// 光标上移一行（保持列位置，越界时贴到行尾）
    fn cursor_line_up(&mut self) {
        let (start, _) = self.line_bounds();
        if start == 0 {
            return;
        }
        let col = self.cursor - start;
        // 上一行 = [prev_start, start - 1)（`start - 1` 是换行符本身）
        let chars: Vec<char> = self.input.chars().collect();
        let prev_nl = chars[..start - 1]
            .iter()
            .rposition(|ch| *ch == '\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        self.cursor = (prev_nl + col).min(start - 1);
    }

    /// 光标下移一行（保持列位置，越界时贴到行尾）
    fn cursor_line_down(&mut self) {
        let (_, end) = self.line_bounds();
        let chars: Vec<char> = self.input.chars().collect();
        if end >= chars.len() {
            return;
        }
        let col = self.cursor - self.line_bounds().0;
        // 下一行 = [end + 1, next_nl)
        let next_nl = chars[end + 1..]
            .iter()
            .position(|ch| *ch == '\n')
            .map(|i| end + 1 + i)
            .unwrap_or(chars.len());
        self.cursor = (end + 1 + col).min(next_nl);
    }

    fn insert_char(&mut self, c: char) {
        let b = self.byte_at(self.cursor);
        self.input.insert(b, c);
        self.cursor += 1;
        self.completion_reset();
    }

    fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let (from, to) = (self.byte_at(self.cursor - 1), self.byte_at(self.cursor));
        self.input.replace_range(from..to, "");
        self.cursor -= 1;
        self.completion_reset();
    }

    fn delete(&mut self) {
        if self.cursor >= self.input.chars().count() {
            return;
        }
        let (from, to) = (self.byte_at(self.cursor), self.byte_at(self.cursor + 1));
        self.input.replace_range(from..to, "");
        self.completion_reset();
    }

    fn history_prev(&mut self) {
        if self.history.is_empty() {
            return;
        }
        let pos = match self.history_pos {
            None => {
                self.draft = self.input.clone();
                self.history.len() - 1
            }
            Some(0) => 0,
            Some(p) => p - 1,
        };
        self.history_pos = Some(pos);
        self.input = self.history[pos].clone();
        self.cursor = self.input.chars().count();
        self.completion_reset();
    }

    fn history_next(&mut self) {
        match self.history_pos {
            None => {}
            Some(p) if p + 1 < self.history.len() => {
                self.history_pos = Some(p + 1);
                self.input = self.history[p + 1].clone();
                self.cursor = self.input.chars().count();
                self.completion_reset();
            }
            Some(_) => {
                // 回到末尾 = 恢复进入历史前的草稿
                self.history_pos = None;
                self.input = std::mem::take(&mut self.draft);
                self.cursor = self.input.chars().count();
                self.completion_reset();
            }
        }
    }
}
