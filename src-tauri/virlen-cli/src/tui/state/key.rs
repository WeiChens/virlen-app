//! 按键 → 动作（`impl UiState` 的按键处理段）：多行输入编辑（按字符下标）、历史上下翻、
//! 交互应答键位、滚动、`Ctrl+C` 两义性（运行中 = 取消，空闲 = 退出）；`input.rs` 只把 crossterm
//! 按键归一化成 `Key`。

use super::*;
use crate::tui::commands::{CompressArg, Slash};
use serde_json::json;

impl UiState {
    // ==================== 按键 ====================

    /// 处理一个按键；需要异步侧配合时返回动作
    pub(crate) fn apply_key(&mut self, key: Key) -> Option<Action> {
        self.dirty = true;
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
            Key::Esc => {
                if self.running {
                    Some(Action::Cancel)
                } else {
                    // 空闲时 Esc 没有可取消的东西（不当成退出，避免误触）；在看历史时回到底部
                    self.scroll_to_bottom();
                    None
                }
            }
            Key::CtrlC => {
                if self.running {
                    Some(Action::Cancel)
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
    /// 与授权面板同一套安全口径：**只认方向键 + Enter + Esc**，普通字符一律不参与 ——
    /// 用户此刻很可能在盲打下一句消息，那些字符不该被当成一次「选择」。
    fn key_for_picker(&mut self, key: Key) -> Option<Action> {
        match key {
            Key::Up | Key::Left => {
                self.picker_move(-1);
                None
            }
            Key::Down | Key::Right => {
                self.picker_move(1);
                None
            }
            Key::Enter => self.picker_confirm(),
            Key::Esc | Key::CtrlC => {
                // 取消文案跟着面板走：两种面板取消的东西不一样（写死成「压缩」会让人误解）
                let line = self
                    .picker
                    .as_ref()
                    .map(|p| p.purpose.cancel_line())
                    .unwrap_or("→ 已取消");
                self.close_picker();
                self.push(OutLine::new(LineKind::Notice, line));
                None
            }
            // 其余键（含字符 / Backspace）：不参与选择，也不落进输入框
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
