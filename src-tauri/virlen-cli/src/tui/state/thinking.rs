//! 思考的折叠区（产品 PE）—— 「思考行怎么长、显示不显示、单块展不展」的唯一实现处。
//!
//! 为什么单独一个文件：思考有自己的**记账口径**（按 `messageId` 一行，位置在正文之前），
//! 与工具块（按结果行）只是长得像、语义完全不同；塞进 `state/mod.rs` 那台大机器里，
//! 「思考串进正文」这类错误就没有一个地方能被一眼看出来。
//!
//! 三条口径：
//! 1. **一块一行**：一条消息只有一个思考行，增量都写进它的 `body`（不再往 transcript 里追加行，
//!    否则一屏全是碎片）；
//! 2. **在正文之前**：正文可能先到（事件交错），所以用「按位置插入」而不是 `push`；
//! 3. **只活在内存里**：`collapsed` / `show_thinking` 都是「此刻想看」，切会话即回默认。

use super::line::BODY_MAX_CHARS;
use super::{sanitize, LineKind, OutLine, UiState};

impl UiState {
    /// 思考增量：接在**这条消息**的思考行上（没有就建一行）
    ///
    /// 与正文**各记各的账**：思考与正文的增量是交错到达的（引擎按 throttle 合并后一起发），
    /// 共用一个块会把思考写进正文里（历史教训见 `assistant_blocks` 的注释）。
    pub(crate) fn append_thinking(&mut self, msg_id: &str, delta: &str) {
        if delta.is_empty() {
            return;
        }
        let idx = self.thinking_line(msg_id);
        let line = &mut self.transcript.lines[idx];
        if line.body.chars().count() < BODY_MAX_CHARS {
            line.body.push_str(&sanitize(delta));
        }
        if line.body.chars().count() > BODY_MAX_CHARS {
            line.body = line.body.chars().take(BODY_MAX_CHARS).collect();
            line.truncated = true;
        }
        self.touch();
    }

    /// 思考全量（快照被整体改写时的纠正帧，与 `AssistantContent` 同构）：**整块替换**
    pub(crate) fn set_thinking(&mut self, msg_id: &str, content: &str) {
        if content.is_empty() {
            return;
        }
        let idx = self.thinking_line(msg_id);
        let clean: String = sanitize(content).chars().take(BODY_MAX_CHARS).collect();
        self.transcript.lines[idx].truncated = content.chars().count() > BODY_MAX_CHARS;
        self.transcript.lines[idx].body = clean;
        self.touch();
    }

    /// 这条消息的思考行在 `transcript` 里的下标：有就给出，没有就**插到它的正文块之前**
    ///
    /// 文本不放在行里也能算：`OutLine::text` 为空、正文在 `body`（渲染层按 `body` 的字数报
    /// `▸ 思考（N 字）`），于是折叠态永远只占一行。
    fn thinking_line(&mut self, msg_id: &str) -> usize {
        if let Some(&i) = self.transcript.thinking_blocks.get(msg_id) {
            if i < self.transcript.lines.len() && self.transcript.lines[i].kind == LineKind::Thinking {
                return i;
            }
        }
        // 正文先到的情况：插在正文块前面，读起来才是「想了什么 → 说了什么」
        let at = self
            .transcript
            .assistant_blocks
            .get(msg_id)
            .copied()
            .filter(|i| *i < self.transcript.lines.len())
            .unwrap_or(self.transcript.lines.len());
        self.insert_at(at, OutLine::new(LineKind::Thinking, String::new()));
        self.transcript.thinking_blocks.insert(msg_id.to_string(), at);
        at
    }

    /// `Ctrl+T` / `/think on|off`：全局显示开关（`false` = 整屏不画思考行，内容仍留着）
    pub(crate) fn set_show_thinking(&mut self, on: bool) {
        if self.transcript.show_thinking == on {
            return;
        }
        self.transcript.show_thinking = on;
        // 行数会变（少一行 / 多一行）→ 缓存必须失效
        self.touch();
        self.dirty = true;
    }

    /// `Ctrl+T`：翻转显示开关，返回新的状态
    pub(crate) fn toggle_show_thinking(&mut self) -> bool {
        let on = !self.transcript.show_thinking;
        self.set_show_thinking(on);
        on
    }

    /// 最近一个思考行（点击之外的键盘路径暂时不用它）
    #[cfg(test)]
    pub(crate) fn last_thinking_block(&self) -> Option<usize> {
        self.transcript.lines
            .iter()
            .rposition(|l| l.kind == LineKind::Thinking)
    }

    /// 切换某个思考块的折叠态（点击 `▸ 思考（N 字）` 那一行）；返回「真的变了」
    pub(crate) fn toggle_thinking_block(&mut self, index: usize) -> bool {
        let Some(line) = self.transcript.lines.get_mut(index) else {
            return false;
        };
        if line.kind != LineKind::Thinking {
            return false;
        }
        line.collapsed = !line.collapsed;
        // 展开 / 折叠改的正是「这块占几行」→ 行缓存必须失效（`touch` 是内容变更的唯一入口）
        self.touch();
        self.dirty = true;
        true
    }
}
