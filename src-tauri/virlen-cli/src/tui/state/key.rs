//! 按键 → 动作（`impl UiState` 的按键处理段）：多行输入编辑（按字符下标）、历史上下翻、
//! 交互应答键位、滚动、`Ctrl+C` 两义性（运行中 = 取消，空闲 = 退出）；`input.rs` 只把 crossterm
//! 按键归一化成 `Key`。

use super::*;
use crate::tui::commands::{
    BellArg, CompressArg, DeleteArg, EffortArg, ModelArg, Slash, SlashRoute, ThinkArg,
};
use serde_json::json;

/// 滚轮一格滚几行。
///
/// 3 行/格对齐 opencode 的默认值（它把 wheel 交给 `CustomSpeedScroll(3)`）；PgUp/PgDn 才是整页
/// （`view_rows - 1`）。**滚轮负责细看、翻页负责大跳** —— 两者相等的话，滚轮就失去了存在意义
/// （一格跳一屏等于没有平滑滚动）。
const WHEEL_STEP: i32 = 3;

/// 列表面板一页跳几行（PgUp / PgDn）。
///
/// 取 10 而不取「面板窗口高度」：窗口高度是渲染层的产物（随终端尺寸变），状态机拿不到；
/// 而会话 / Agent 清单现在不截断（可能上千条），一格一格按 ↓ 不现实 —— 固定大步长足够好。
const PICKER_PAGE: isize = 10;

/// 侧边栏一格滚几条会话。///
/// 与消息区的 [`WHEEL_STEP`] 刻意不同：侧边栏一条就是一个会话（条目短、数量少），一格 1 条太磨人，
/// 3 条又容易错过想找的那条 —— 2 条是手感上的折中。
const SIDEBAR_WHEEL_STEP: i32 = 2;

/// 按词移动 / 按词删除的「词字符」
///
/// 非 ASCII（中文等）一律算词字符，但每个字**单独**算一词（见 [`UiState::prev_word`]）：
/// 不这样处理的话按词跳在中文里会“原地不动”或一下跳很远。
fn is_word_char(c: char) -> bool {
    if !c.is_ascii() {
        return true;
    }
    !c.is_whitespace()
        && !matches!(
            c,
            '-' | '_'
                | '.'
                | '/'
                | '\\'
                | '('
                | ')'
                | '['
                | ']'
                | '{'
                | '}'
                | ','
                | ';'
                | ':'
                | '\''
                | '"'
                | '='
                | '<'
                | '>'
                | '|'
                | '&'
                | '!'
                | '?'
                | '*'
                | '+'
                | '#'
                | '@'
                | '~'
                | '`'
                | '^'
                | '%'
                | '$'
        )
}

/// 这一个字符会不会切断「一段连续键入」（撤销点的确定分界之一）
fn is_typing_break(c: char) -> bool {
    c.is_whitespace() || !is_word_char(c)
}

/// 撤销栈压栈（超上限丢最老的一步）
fn push_bounded(stack: &mut Vec<Snapshot>, snap: Snapshot) {
    if stack.len() >= UNDO_MAX {
        stack.remove(0);
    }
    stack.push(snap);
}

impl UiState {
    // ==================== 按键 ====================

    /// 处理一个按键；需要异步侧配合时返回动作
    pub(crate) fn apply_key(&mut self, key: Key) -> Option<Action> {
        self.dirty = true;
        // 「已复制 N 字符」只活到下一次按键（拖动期间不闪也 不清）
        if !matches!(key, Key::Drag(..) | Key::Release(..)) {
            self.viewport.copy_notice = None;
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
        if self.overlays.picker.is_some() {
            return self.key_for_picker(key);
        }
        if self.overlays.interaction.is_some() {
            return self.key_for_interaction(key);
        }
        // 帮助浮层（产品 PI）：只读模态 —— Esc / F1 / Enter 关，其余键一律吐掉
        // （盖在消息区上却让字符漏进输入框，用户会以为输入坏了）。
        // 它排在面板 / 授权**之后**：授权是安全闸门，F1 不许把它盖住。
        if self.overlays.help {
            if matches!(key, Key::Help | Key::Esc | Key::Enter) {
                self.overlays.help = false;
                return None;
            }
            // 退出类键照旧生效（否则「帮助盖着时退不出去」）
            if !matches!(key, Key::CtrlC | Key::CtrlD) {
                return None;
            }
            self.overlays.help = false;
        }
        if matches!(key, Key::Help) {
            self.overlays.help = true;
            return None;
        }
        // 搜索行（产品 PF）：**输入框之上、补全之下**的一层 —— 字符进查询词而不是草稿，
        // 但 Ctrl+O / Tab 这类键仍能落下去（搜索不该把界面冻住）。
        if self.transcript.find.active() && self.key_for_find(key) {
            return None;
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
            // 工具块展开 / 折叠：只改最近一个有正文的工具结果行
            Key::ToggleToolBlock => {
                self.toggle_last_tool_block();
                None
            }
            // 思考区全局开关（产品 PE）：`/think off` 同义
            Key::ToggleThinking => {
                let on = self.toggle_show_thinking();
                self.push(OutLine::new(
                    LineKind::Notice,
                    if on {
                        "（思考区：显示；Ctrl+T 隐藏）"
                    } else {
                        "（思考区：隐藏；Ctrl+T 恢复）"
                    },
                ));
                None
            }
            // 会话内搜索（产品 PF）：`/find <kw>` 同义
            Key::Find => {
                // 首页（transcript 全空）没有消息区：开了搜索行也看不见，直接说清楚
                if self.landing() {
                    self.push(OutLine::new(
                        LineKind::Notice,
                        "（还没有内容可搜索：先问一句）",
                    ));
                    return None;
                }
                self.find_open("");
                None
            }
            // 消息级操作（产品 PH）：把上一条用户消息取回输入框（`/edit` 同义）
            Key::EditLast => {
                self.edit_last();
                None
            }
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
                self.editor.cursor = self.editor.cursor.saturating_sub(1);
                None
            }
            Key::Right => {
                if self.editor.cursor < self.editor.input.chars().count() {
                    self.editor.cursor += 1;
                }
                None
            }
            // ---- 按词移动 / 按词删除 / 删到行首尾 / 文档首尾（产品 PB）----
            Key::WordLeft => {
                self.editor.cursor = self.prev_word();
                None
            }
            Key::WordRight => {
                self.editor.cursor = self.next_word();
                None
            }
            Key::WordDeleteBackward => {
                self.delete_word_backward();
                None
            }
            Key::WordDeleteForward => {
                self.delete_word_forward();
                None
            }
            Key::KillToStart => {
                self.kill_to_start();
                None
            }
            Key::KillToEnd => {
                self.kill_to_end();
                None
            }
            // 粘回刚删掉的那一段（readline 的 `Ctrl+Y`）
            Key::Yank => {
                self.yank();
                None
            }
            Key::DocStart => {
                self.editor.cursor = 0;
                None
            }
            Key::DocEnd => {
                self.editor.cursor = self.editor.input.chars().count();
                None
            }
            Key::Undo => {
                self.undo();
                None
            }
            Key::Redo => {
                self.redo();
                None
            }
            Key::Home => {
                let (start, _) = self.line_bounds();
                self.editor.cursor = start;
                None
            }
            Key::End => {
                let (_, end) = self.line_bounds();
                self.editor.cursor = end;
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
                if self.busy() {
                    // ⚠️ 长任务里一次误触 Esc 不该直接中断回合（取消不可撤销）：第一次只「上膛」并在
                    // footer 提示，窗口期内再按一次才真的取消。
                    // 压缩中同一条口径（压缩也是一次模型调用，桌面端可取消，见 §11.84）
                    if self.interrupt_armed() {
                        self.interrupt_armed_ms = None;
                        Some(Action::Cancel)
                    } else {
                        self.interrupt_armed_ms = Some(virlen_core::telemetry::now_ms());
                        None
                    }
                } else if self.viewport.sel.is_some() {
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
                // 回合 / 压缩进行中：Ctrl+C = 取消当前动作（压缩中也一样 —— 以前这里直接退出，
                // 而主循环正阻塞在压缩上，用户看到的就是「按了没反应」）
                if self.busy() {
                    Some(Action::Cancel)
                } else if self.selection().is_some() {
                    // 有选区时 Ctrl+C = 复制（与 opencode 一致），**不是**清输入 / 退出：
                    // 用户刚拖完一段正文，此刻按 Ctrl+C 想要的百分之百是把它拷走。
                    self.finish_selection();
                    None
                } else if !self.editor.input.is_empty() {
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
            // `F1` 已在函数开头接走（开 / 关帮助浮层）——这里只为枚举穷尽
            Key::Help => None,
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
                if self.overlays.picker.is_some() || self.overlays.interaction.is_some() {
                    return None;
                }
                Some(Action::Slash(Slash::Model(ModelArg::List)))
            }
            // 输入块里的推理强度 → 面板由状态机自己开（档位已随事件下发，不必问 `app`）
            ClickTarget::Effort => {
                if self.overlays.picker.is_some() || self.overlays.interaction.is_some() {
                    return None;
                }
                self.open_effort_picker();
                None
            }
            // 面板行：先高亮到这一行再确认 —— 与「↑↓ 移过去 + Enter」等效
            ClickTarget::PickerRow(index) => {
                self.overlays.picker.as_ref()?;
                self.picker_select(index);
                self.picker_confirm()
            }
            // 分组头：折叠 / 展开（不关面板、不选东西）
            ClickTarget::PickerGroup(group) => {
                self.overlays.picker.as_ref()?;
                self.picker_toggle_group(group);
                None
            }
            // 侧边栏的一条会话：与 `/sessions <id>` 同一条链（忙闸在 `app` 侧）
            ClickTarget::SessionRow(index) => {
                if self.overlays.picker.is_some() || self.overlays.interaction.is_some() {
                    return None;
                }
                let id = self.overlays.sessions.get(index)?.id.clone();
                Some(Action::SwitchSession(id))
            }
            // 侧边栏底部「新建会话」= `/new`
            ClickTarget::NewSession => {
                if self.overlays.picker.is_some() || self.overlays.interaction.is_some() {
                    return None;
                }
                Some(Action::Slash(Slash::New))
            }
            // 输入块上方的「跳转到底部」：纯视图动作（不读库、不开面板）
            //
            // 面板 / 交互浮层开着时同样不接：那时鼠标归浮层（与「面板开着时滚轮不参与」
            // 同一条口径），否则会出现「点了按钮、背后那段动了、面板还在」的静默行为。
            ClickTarget::JumpToBottom => {
                if self.overlays.picker.is_some() || self.overlays.interaction.is_some() {
                    return None;
                }
                self.scroll_to_bottom();
                None
            }
            // 工具摘要行：展开 / 折叠（与 `Ctrl+O` 同一个实现，只是点名到具体那一块）
            ClickTarget::ToolBlock(index) => {
                if self.overlays.picker.is_some() || self.overlays.interaction.is_some() {
                    return None;
                }
                self.toggle_tool_block(index);
                None
            }
            // 思考摘要行：展开 / 折叠（产品 PE；与 `▸ 思考（N 字）` 那一行一一对应）
            ClickTarget::Thinking(index) => {
                if self.overlays.picker.is_some() || self.overlays.interaction.is_some() {
                    return None;
                }
                self.toggle_thinking_block(index);
                None
            }
            // footer 的「队列 N」：打开排队项面板（与 `/queue` 同一条入口）
            ClickTarget::QueueBadge => {
                if self.overlays.picker.is_some() || self.overlays.interaction.is_some() {
                    return None;
                }
                self.open_queue_picker();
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
    ///
    /// 自定义面板的 ↑/↓ 走的是**渲染行**：分组头也停（见 `state/panel.rs::Sel`），
    /// Enter 在分组头上 = 折叠 / 展开。
    fn key_for_picker(&mut self, key: Key) -> Option<Action> {
        let filterable = self
            .overlays
            .picker
            .as_ref()
            .map(|p| p.list.is_filterable())
            .unwrap_or(false);
        let grouped = self
            .overlays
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
            // 光标停在分组头上时就是那一组（与 Enter 同语义，鼠标点分组头也走这一条）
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
            // 长清单翻页（会话 / Agent 现在**不截断**，几百条时一格一格按 ↓ 不现实）：
            // 一页 = 10 行（与“一屏”无关 —— 面板窗口高度由渲染层决定，这里只给个大步长）
            Key::PageUp => {
                self.picker_move(-PICKER_PAGE);
                None
            }
            Key::PageDown => {
                self.picker_move(PICKER_PAGE);
                None
            }
            Key::Home => {
                self.picker_jump(false);
                None
            }
            Key::End => {
                self.picker_jump(true);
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
                match self.overlays.picker.as_ref().map(|p| p.purpose) {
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
        if let Some(it) = self.overlays.interaction.as_mut() {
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
            let it = self.overlays.interaction.as_ref()?;
            let payload = it.answer();
            let line = it.answer_line(&payload);
            (it.request_id.clone(), payload, line)
        };
        self.push(OutLine::new(LineKind::Notice, line));
        self.close_interaction();
        self.restore_attention_title();
        Some(Action::Reply {
            request_id,
            payload,
        })
    }

    /// 取消当前交互（Esc / Ctrl+C）—— 与授权面板选「拒绝」是同一条回执
    fn cancel_interaction(&mut self) -> Option<Action> {
        let request_id = self.overlays.interaction.as_ref()?.request_id.clone();
        self.push(OutLine::new(LineKind::Notice, "→ 已取消"));
        self.close_interaction();
        self.restore_attention_title();
        Some(Action::Reply {
            request_id,
            payload: json!({ "__kind": "cancelled" }),
        })
    }

    fn close_interaction(&mut self) {
        self.overlays.interaction = self.overlays.queue.pop_front();
    }

    /// 交互答完 / 取消后把窗口标题收回底座（PJ）
    ///
    /// 还有排队的交互就继续「等待」——否则标题会先报「已结束」再把下一个授权弹出来，
    /// 用户会以为那声提示是上一件事的。
    fn restore_attention_title(&mut self) {
        if let Some(next) = self.overlays.interaction.as_ref() {
            self.show_title(if next.is_confirm() {
                "⚠ virlen · 等待授权"
            } else {
                "⚠ virlen · 等待回答"
            });
            return;
        }
        let base = self.base_title();
        self.show_title(base);
    }

    /// 提交输入框：斜杠命令 / 普通提问（忙时排队）/ 退出
    fn submit_input(&mut self) -> Option<Action> {
        let text = self.editor.input.trim().to_string();
        if text.is_empty() {
            return None;
        }
        // 命令**先**解析：忙时排队只针对「提问」—— 命令排进队列后会被当成提问发给模型（老 bug），
        // 而 `/queue` 本身正是「忙的时候才用」的命令。
        let cmd = crate::tui::commands::parse_slash(&text);
        // 忙时：**回合在跑就把这句话排队**（与 opencode 的 queued prompts 同口径）——
        // 用户往往正是在看回答时想到了下一句，拒绝掉只会让它丢掉。
        // 压缩中不排队：压缩会重建上下文，排进去的句子得等到压缩结束后才能发，不如直接提示。
        if self.busy() {
            return self.submit_while_busy(text, cmd);
        }
        self.clear_input();
        self.remember(&text);
        match cmd {
            Some(Slash::Exit) => {
                self.should_quit = true;
                Some(Action::Quit)
            }
            // `/compress <mode>`：方式已定 → **直接发执行动作**（不必绕 `Action::Slash` 再转发一次）
            Some(Slash::Compress(CompressArg::Mode(m))) => {
                self.echo_command(&text);
                Some(Action::Compress(m))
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
            // 界面自己的命令（开面板 / 进搜索 / 回填输入框 / 写剪贴板）：一条实现走到底
            Some(c) if c.route() == SlashRoute::Ui => {
                self.echo_command(&text);
                self.run_ui_command(c)
            }
            // 其余（引擎 / 会话 / 库）：原样转发给异步侧
            Some(cmd) => {
                self.echo_command(&text);
                Some(Action::Slash(cmd))
            }
            None => {
                // 用户提问：回显 + 进入「运行中」（与队列出队共用同一条 `start_turn`）
                Some(self.start_turn(text))
            }
        }
    }

    /// 忙时的提交：提问排队；命令按 `route()` 分派（`Ui` 类立即执行，其余拒绝并说明）
    ///
    /// 为什么命令不排队：`take_next_queued` 是直接把文本当提问发出去的 —— 排进去的
    /// `/new` / `/status` 会变成发给模型的一句话。
    fn submit_while_busy(&mut self, text: String, cmd: Option<Slash>) -> Option<Action> {
        match cmd {
            // 界面自己的命令（`/queue` 就是为这一刻存在的）：立刻生效
            Some(c) if c.route() == SlashRoute::Ui => {
                self.clear_input();
                self.remember(&text);
                self.echo_command(&text);
                self.run_ui_command(c)
            }
            // 要动引擎 / 会话 / 库：拒绝，输入**留在框里**（用户等下再发，不丢）
            Some(c) => {
                let what = if self.running {
                    "回合进行中"
                } else {
                    "正在压缩上下文"
                };
                self.push(OutLine::new(
                    LineKind::Notice,
                    format!("（{what}：/{} 稍后再试）", c.name()),
                ));
                None
            }
            None => {
                if self.running {
                    self.clear_input();
                    self.remember(&text);
                    self.overlays.queued.push(text.clone());
                    // 回显里带一眼预览（带引号才看得出哪是括号、哪是用户原话）
                    self.push(OutLine::new(
                        LineKind::Notice,
                        format!(
                            "（已排队 {} 条，回合结束后自动发送）「{}」",
                            self.overlays.queued.len(),
                            preview(&text, 40)
                        ),
                    ));
                } else {
                    self.push(OutLine::new(
                        LineKind::Notice,
                        "（正在压缩上下文，请稍候）",
                    ));
                }
                None
            }
        }
    }

    /// `route() == Ui` 的命令：状态机自己的活（不碰引擎、不读库）
    ///
    /// 回显由调用方负责（忙时与空闲时的回显时机不同）。
    fn run_ui_command(&mut self, cmd: Slash) -> Option<Action> {
        match cmd {
            // `/compress` 不带参数 → 弹选择面板：本回合**不产生动作**
            // （等用户在面板里选定后再由 `picker_confirm` 产生 `Action::Compress`）
            Slash::Compress(_) => {
                self.open_compress_picker();
                None
            }
            Slash::Effort(_) => {
                self.open_effort_picker();
                None
            }
            // `/think on|off`：思考区显示开关（纯 UI，不落库）；`/think high` 已在更前面归给强度
            Slash::Thinking(arg) => {
                match arg {
                    ThinkArg::Show => {
                        self.set_show_thinking(true);
                        self.push(OutLine::new(LineKind::Notice, "（思考区：显示）"));
                    }
                    ThinkArg::Hide => {
                        self.set_show_thinking(false);
                        self.push(OutLine::new(LineKind::Notice, "（思考区：隐藏）"));
                    }
                }
                None
            }
            // `/find <kw>`：打开搜索行（跳转靠 ↑↓ / Enter；TUI 里不看屏幕坐标）
            Slash::Find(q) => {
                self.find_open(&q);
                None
            }
            // `/copy`：完全在 UI 侧完成（只把文本放进待写队列，TUI 线程用 OSC52 写出）
            Slash::Copy(arg) => {
                self.copy_to_clipboard(arg);
                None
            }
            // `/queue`（产品 PG）：列出排队的那几句，回车 = 取回输入框并取消排队
            Slash::Queue => {
                self.open_queue_picker();
                None
            }
            // `/retry`（产品 PH）：重发上一条用户消息（与手敲回车同一条 `start_turn`）
            Slash::Retry => self.retry_last(),
            // `/edit`（产品 PH）：取回上一条消息改完再发（与 Ctrl+E 同一条实现）
            Slash::Edit => {
                self.edit_last();
                None
            }
            // `/bell on|off`（产品 PJ）：提示音开关（回显当前状态，不静默吞参数）
            Slash::Bell(arg) => {
                match arg {
                    BellArg::On => {
                        self.set_bell(true);
                        self.push(OutLine::new(LineKind::Notice, "→ 提示音: 开"));
                    }
                    BellArg::Off => {
                        self.set_bell(false);
                        self.push(OutLine::new(LineKind::Notice, "→ 提示音: 关"));
                    }
                    BellArg::Show => {
                        let state = if self.bell_enabled() { "开" } else { "关" };
                        self.push(OutLine::new(
                            LineKind::Notice,
                            format!("提示音: {}（/bell on|off）", state),
                        ));
                    }
                }
                None
            }
            // `/theme` 不带参数：主题面板（带参数的已在 `app` 侧真正换主题）
            Slash::Theme(_) => {
                self.open_theme_picker();
                None
            }
            // `/delete`（产品 PK）：两段式确认 —— 第一次只提示，窗口期内再来一次才发动作
            Slash::Delete(arg) => match arg {
                DeleteArg::Confirm => {
                    self.clear_delete_arm();
                    Some(Action::DeleteSession)
                }
                DeleteArg::Ask => {
                    if self.delete_armed() {
                        self.clear_delete_arm();
                        Some(Action::DeleteSession)
                    } else {
                        self.arm_delete();
                        self.push(OutLine::new(
                            LineKind::Notice,
                            "⚠ 这会删除当前会话及其全部消息（不可恢复）。\
                             5 秒内再输一次 /delete（或 /delete confirm）确认",
                        ));
                        None
                    }
                }
            },
            // 防御：`route()` 说是 Ui、这里没列到的，交给异步侧（不静默吞）
            other => Some(Action::Slash(other)),
        }
    }

    // ==================== 输入框编辑 ====================

    /// 回显一条斜杠命令（不进入「运行中」：命令不一定有回合）
    fn echo_command(&mut self, text: &str) {
        self.push(OutLine::new(LineKind::User, text.to_string()));
        self.scroll_to_bottom();
    }

    // ==================== 消息级操作（产品 PH） ====================

    /// 上一条**提问**在 transcript 里的下标
    ///
    /// 两条口径是刻意的：
    /// 1. `UserEdited` 也算 —— 改过的那条仍然是「用户说过的话」；
    /// 2. 跳过**命令回显**行（`/status` 的回显也是 `User` 行）：`/retry` 要重发的是**提问**，
    ///    把 `/status` 当问题发给模型没有任何意义。
    ///
    /// 路径类正文（`/etc/hosts 是什么`）不会被误跳：`parse_slash` 只把命令名认作命令（见
    /// `commands::is_command_name`），它以 `None` 回应，于是算提问。
    fn find_user_prompt(&self) -> Option<usize> {
        self.transcript.lines
            .iter()
            .rposition(|l| {
                matches!(l.kind, LineKind::User | LineKind::UserEdited)
                    && crate::tui::commands::parse_slash(&l.text).is_none()
            })
    }

    /// `/retry`：把上一条用户消息**原样**再发一次
    ///
    /// 走与手敲回车**同一条** `start_turn`（于是回显 / running / 队列语义天然一致，不会分叉）。
    /// 忙时按既有的「忙闸」拒绝：本回合的上下文已经拍下，此时插一句会让用户以为它在等。
    pub(crate) fn retry_last(&mut self) -> Option<Action> {
        if self.busy() {
            self.push(OutLine::new(
                LineKind::Notice,
                "（忙时不能重发：等当前回合结束，或按 Esc 取消）",
            ));
            return None;
        }
        let Some(text) = self
            .find_user_prompt()
            .map(|i| self.transcript.lines[i].text.clone())
        else {
            self.push(OutLine::new(
                LineKind::Notice,
                "（没有可重发的消息：先问一句）",
            ));
            return None;
        };
        self.push(OutLine::new(
            LineKind::Notice,
            format!("（重发上一条：「{}」）", preview(&text, 40)),
        ));
        Some(self.start_turn(text))
    }

    /// `Ctrl+E` / `/edit`：把上一条用户消息取回输入框（旧消息**不删**，标成 `UserEdited`）
    pub(crate) fn edit_last(&mut self) {
        let Some(i) = self.find_user_prompt() else {
            self.push(OutLine::new(
                LineKind::Notice,
                "（没有可编辑的消息：先问一句）",
            ));
            return;
        };
        let text = self.transcript.lines[i].text.clone();
        if !self.editor.input.trim().is_empty() {
            // 输入框里已有草稿：不默默盖掉它（用户可能敲了一半），说清楚再继续
            self.push(OutLine::new(
                LineKind::Notice,
                "（输入框里还有内容：先清空（Ctrl+C）再用 Ctrl+E 取回）",
            ));
            return;
        }
        self.snapshot(false);
        self.editor.input = text;
        self.editor.cursor = self.editor.input.chars().count();
        self.completion_reset();
        // 旧消息标记成「已编辑」：用户要看得见自己改过哪一条（内容仍留在历史里）
        if let Some(line) = self.transcript.lines.get_mut(i) {
            line.kind = LineKind::UserEdited;
        }
        self.touch();
        self.push(OutLine::new(
            LineKind::Notice,
            "（已取回上一条消息：改完回车 = 重发；旧消息会留在对话里并标「已编辑」）",
        ));
    }

    /// 取消第 `index` 条排队（产品 PG）：文本**放回输入框**，队列里去掉
    ///
    /// 为什么回填而不是直接丢：用户排队的那句往往就是现在想改的那句，丢掉等于让他重打。
    pub(crate) fn cancel_queued(&mut self, index: usize) {
        if index >= self.overlays.queued.len() {
            return;
        }
        let text = self.overlays.queued.remove(index);
        self.snapshot(false);
        self.editor.input = text;
        self.editor.cursor = self.editor.input.chars().count();
        self.completion_reset();
        self.touch();
        self.push(OutLine::new(
            LineKind::Notice,
            format!("→ 已取消第 {} 条排队（文本已放回输入框）", index + 1),
        ));
    }

    /// 输入框是否是多行（含换行符）
    fn multiline(&self) -> bool {
        self.editor.input.contains('\n')
    }

    /// 字符下标 → 字节下标
    pub(super) fn byte_at(&self, char_idx: usize) -> usize {
        self.editor.input
            .char_indices()
            .nth(char_idx)
            .map(|(b, _)| b)
            .unwrap_or(self.editor.input.len())
    }

    /// 光标所在**逻辑行**的字符区间 `[start, end)`（不含换行符）
    fn line_bounds(&self) -> (usize, usize) {
        let chars: Vec<char> = self.editor.input.chars().collect();
        let c = self.editor.cursor.min(chars.len());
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
        let col = self.editor.cursor - start;
        // 上一行 = [prev_start, start - 1)（`start - 1` 是换行符本身）
        let chars: Vec<char> = self.editor.input.chars().collect();
        let prev_nl = chars[..start - 1]
            .iter()
            .rposition(|ch| *ch == '\n')
            .map(|i| i + 1)
            .unwrap_or(0);
        self.editor.cursor = (prev_nl + col).min(start - 1);
    }

    /// 光标下移一行（保持列位置，越界时贴到行尾）
    fn cursor_line_down(&mut self) {
        let (_, end) = self.line_bounds();
        let chars: Vec<char> = self.editor.input.chars().collect();
        if end >= chars.len() {
            return;
        }
        let col = self.editor.cursor - self.line_bounds().0;
        // 下一行 = [end + 1, next_nl)
        let next_nl = chars[end + 1..]
            .iter()
            .position(|ch| *ch == '\n')
            .map(|i| end + 1 + i)
            .unwrap_or(chars.len());
        self.editor.cursor = (end + 1 + col).min(next_nl);
    }

    // ---- 撤销 / 重做（产品 PB）：提交点集中在下面每一个「改输入框」的方法里 ----

    /// 压一个撤销点（**所有**改输入框的动作前都走这里）
    ///
    /// `merging` = 本次动作是「连续键入中的一个字符」：只有它才允许与上一步合并（否则一次
    /// `Ctrl+Z` 只退一个字，等于没有撤销）。两个分界点：键入间隔超 [`UNDO_MERGE_MS`]，或刚敲下的
    /// 是分隔符（空白 / 标点 —— 于是「逐词退回」是确定的，不靠时钟，单测能直接断言）。
    fn snapshot(&mut self, merging: bool) {
        // 任何一次编辑都结束「连续 kill」：kill 自己会在 `push_kill` 里重新置位（
        // 否则先删一句、再打字、再删一句，三句会错合成一条）
        self.editor.kill_run = false;
        let now = virlen_core::telemetry::now_ms();
        // 任何新的编辑都会让「重做」失效（与所有编辑器同口径）
        self.editor.redo.clear();
        if merging
            && self.editor.typing_run
            && now.saturating_sub(self.editor.last_edit_ms) <= UNDO_MERGE_MS
        {
            self.editor.last_edit_ms = now;
            return;
        }
        let snap = Snapshot {
            input: self.editor.input.clone(),
            cursor: self.editor.cursor,
        };
        push_bounded(&mut self.editor.undo, snap);
        self.editor.typing_run = merging;
        self.editor.last_edit_ms = now;
    }

    /// 撤销：退回上一步的「整串 + 光标」
    fn undo(&mut self) {
        let Some(snap) = self.editor.undo.pop() else {
            return;
        };
        let current = Snapshot {
            input: std::mem::take(&mut self.editor.input),
            cursor: self.editor.cursor,
        };
        push_bounded(&mut self.editor.redo, current);
        self.editor.input = snap.input;
        self.editor.cursor = snap.cursor.min(self.editor.input.chars().count());
        // 撤销后再打字必须新起一段（否则下一次键入会并进刚退回来的那一步里）
        self.editor.typing_run = false;
        self.editor.kill_run = false;
        self.completion_reset();
    }

    /// 重做
    fn redo(&mut self) {
        let Some(snap) = self.editor.redo.pop() else {
            return;
        };
        let current = Snapshot {
            input: std::mem::take(&mut self.editor.input),
            cursor: self.editor.cursor,
        };
        push_bounded(&mut self.editor.undo, current);
        self.editor.input = snap.input;
        self.editor.cursor = snap.cursor.min(self.editor.input.chars().count());
        self.editor.typing_run = false;
        self.editor.kill_run = false;
        self.completion_reset();
    }

    /// 光标左侧那一词的起始字符下标
    ///
    /// 非 ASCII 字（中文）**每个字单独一词**：否则整段中文会被当成一个词，按词跳变成「跳到段首」。
    fn prev_word(&self) -> usize {
        let chars: Vec<char> = self.editor.input.chars().collect();
        let mut i = self.editor.cursor.min(chars.len());
        while i > 0 && !is_word_char(chars[i - 1]) {
            i -= 1;
        }
        if i == 0 {
            return 0;
        }
        if !chars[i - 1].is_ascii() {
            return i - 1;
        }
        while i > 0 && is_word_char(chars[i - 1]) && chars[i - 1].is_ascii() {
            i -= 1;
        }
        i
    }

    /// 光标右侧那一词的结束字符下标
    fn next_word(&self) -> usize {
        let chars: Vec<char> = self.editor.input.chars().collect();
        let mut i = self.editor.cursor.min(chars.len());
        if i < chars.len() && !chars[i].is_ascii() {
            return i + 1;
        }
        while i < chars.len() && is_word_char(chars[i]) {
            i += 1;
        }
        while i < chars.len() && !is_word_char(chars[i]) {
            i += 1;
        }
        i
    }

    /// 删掉光标左侧一词（`Ctrl+Backspace`）
    fn delete_word_backward(&mut self) {
        let to = self.prev_word();
        if to >= self.editor.cursor {
            return;
        }
        self.snapshot(false);
        let (from, tod) = (self.byte_at(to), self.byte_at(self.editor.cursor));
        let killed = self.editor.input[from..tod].to_string();
        self.editor.input.replace_range(from..tod, "");
        self.editor.cursor = to;
        // 向左删 = 新删的那段在已有累积的**前面**（readline 口径）
        self.push_kill(&killed, false);
        self.completion_reset();
    }

    /// 删掉光标右侧一词（`Ctrl+Delete`）
    fn delete_word_forward(&mut self) {
        let to = self.next_word();
        if to <= self.editor.cursor {
            return;
        }
        self.snapshot(false);
        let (from, tod) = (self.byte_at(self.editor.cursor), self.byte_at(to));
        let killed = self.editor.input[from..tod].to_string();
        self.editor.input.replace_range(from..tod, "");
        self.push_kill(&killed, true);
        self.completion_reset();
    }

    /// 删到行首（`Ctrl+U`）：只到**本逻辑行**开头，不跨行
    fn kill_to_start(&mut self) {
        let (start, _) = self.line_bounds();
        if start >= self.editor.cursor {
            return;
        }
        self.snapshot(false);
        let (from, to) = (self.byte_at(start), self.byte_at(self.editor.cursor));
        let killed = self.editor.input[from..to].to_string();
        self.editor.input.replace_range(from..to, "");
        self.editor.cursor = start;
        self.push_kill(&killed, false);
        self.completion_reset();
    }

    /// 删到行尾（`Ctrl+K`）；已在行尾时删掉这个换行符（readline 口径：把下一行接上来）
    fn kill_to_end(&mut self) {
        let (_, end) = self.line_bounds();
        let stop = if end > self.editor.cursor {
            end
        } else if end < self.editor.input.chars().count() {
            // `end` 指向换行符本身：连它一起删
            end + 1
        } else {
            return;
        };
        self.snapshot(false);
        let (from, to) = (self.byte_at(self.editor.cursor), self.byte_at(stop));
        let killed = self.editor.input[from..to].to_string();
        self.editor.input.replace_range(from..to, "");
        self.push_kill(&killed, true);
        self.completion_reset();
    }

    /// 把刚删掉的一段压进 kill ring（**连续 kill 合并成一条**，readline 口径）
    ///
    /// `forward` = 删的是光标**右边**的内容 → 新段落接在已有累积的后面；否则接在前面。
    /// 「连续」的判据是 `kill_run`（上一次动作就是 kill，中途没有任何其它编辑）。
    fn push_kill(&mut self, killed: &str, forward: bool) {
        if killed.is_empty() {
            return;
        }
        if self.editor.kill_run {
            if let Some(last) = self.editor.kill_ring.last_mut() {
                if forward {
                    last.push_str(killed);
                } else {
                    last.insert_str(0, killed);
                }
                return;
            }
        }
        if self.editor.kill_ring.last().map(String::as_str) == Some(killed) {
            // 相邻相同不重复（连按 `Ctrl+K` 删同一段空白时不刷屏）
            self.editor.kill_run = true;
            return;
        }
        if self.editor.kill_ring.len() >= KILL_RING_MAX {
            self.editor.kill_ring.remove(0);
        }
        self.editor.kill_ring.push(killed.to_string());
        self.editor.kill_run = true;
    }

    /// 粘回 kill ring 最近一条（`Ctrl+Y`）；可被 `Ctrl+Z` 撤销
    ///
    /// 不做 yank-pop（`Alt+Y`）：多个终端把 `Alt+Y` 送成 `ESC y`，与「Esc 上瞑取消回合」冲突。
    fn yank(&mut self) {
        let Some(text) = self.editor.kill_ring.last().cloned() else {
            return; // 没 kill 过：什么也不做（与 readline 一致，不弹提示）
        };
        self.snapshot(false);
        let b = self.byte_at(self.editor.cursor);
        self.editor.input.insert_str(b, &text);
        self.editor.cursor += text.chars().count();
        self.completion_reset();
    }

    fn insert_char(&mut self, c: char) {
        self.snapshot(!is_typing_break(c));
        let b = self.byte_at(self.editor.cursor);
        self.editor.input.insert(b, c);
        self.editor.cursor += 1;
        self.completion_reset();
    }

    fn backspace(&mut self) {
        if self.editor.cursor == 0 {
            return;
        }
        self.snapshot(false);
        let (from, to) = (self.byte_at(self.editor.cursor - 1), self.byte_at(self.editor.cursor));
        self.editor.input.replace_range(from..to, "");
        self.editor.cursor -= 1;
        self.completion_reset();
    }

    fn delete(&mut self) {
        if self.editor.cursor >= self.editor.input.chars().count() {
            return;
        }
        self.snapshot(false);
        let (from, to) = (self.byte_at(self.editor.cursor), self.byte_at(self.editor.cursor + 1));
        self.editor.input.replace_range(from..to, "");
        self.completion_reset();
    }

    fn history_prev(&mut self) {
        if self.editor.history.is_empty() {
            return;
        }
        let pos = match self.editor.history_pos {
            None => {
                self.editor.draft = self.editor.input.clone();
                self.editor.history.len() - 1
            }
            Some(0) => 0,
            Some(p) => p - 1,
        };
        self.editor.history_pos = Some(pos);
        self.editor.input = self.editor.history[pos].clone();
        self.editor.cursor = self.editor.input.chars().count();
        self.completion_reset();
    }

    fn history_next(&mut self) {
        match self.editor.history_pos {
            None => {}
            Some(p) if p + 1 < self.editor.history.len() => {
                self.editor.history_pos = Some(p + 1);
                self.editor.input = self.editor.history[p + 1].clone();
                self.editor.cursor = self.editor.input.chars().count();
                self.completion_reset();
            }
            Some(_) => {
                // 回到末尾 = 恢复进入历史前的草稿
                self.editor.history_pos = None;
                self.editor.input = std::mem::take(&mut self.editor.draft);
                self.editor.cursor = self.editor.input.chars().count();
                self.completion_reset();
            }
        }
    }
}
