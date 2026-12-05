//! 工具块的展开 / 折叠（产品 PA）—— `Ctrl+O` 与「点击摘要行」的唯一实现处。
//!
//! 为什么单独一个文件：展开态只改 `OutLine::collapsed` 这一个位，语义小到不值得进 `state/mod.rs`
//! 那台大机器；单独放一处也让「展开态永远不落库、切会话即复位」这条口径只有一个出口。
//!
//! 展开态**只活在内存里**：它是「此刻想看」而不是会话内容的一部分，所以切会话（`reset_transcript`）
//! 之后新 transcript 的每一行都是默认折叠 —— 不会出现「换了会话，某个块还开着」的错位。

use super::{LineKind, UiState};

impl UiState {
    /// 最近一个「有正文」的工具结果行在 `transcript` 里的下标（`Ctrl+O` 作用的对象）
    ///
    /// 只认 `ToolOutput`（`⎿ …` 那一行）：工具**调用**行（`✓ execute_command …`）没有正文，
    /// 展开它没有任何东西可看。
    pub(crate) fn last_tool_block(&self) -> Option<usize> {
        self.transcript.lines
            .iter()
            .rposition(|l| l.kind == LineKind::ToolOutput && l.has_body())
    }

    /// 切换第 `index` 条 transcript 行的折叠态；返回「真的变了」
    ///
    /// 不是工具结果行、或那一行没有正文时什么也不做（点击落在别处 / 历史消息里的普通提示）。
    pub(crate) fn toggle_tool_block(&mut self, index: usize) -> bool {
        let Some(line) = self.transcript.lines.get_mut(index) else {
            return false;
        };
        if line.kind != LineKind::ToolOutput || !line.has_body() {
            return false;
        }
        line.collapsed = !line.collapsed;
        // 展开 / 折叠改的正是「这块占几行」→ 行缓存必须失效（`touch` 是内容变更的唯一入口）
        self.touch();
        self.dirty = true;
        true
    }

    /// `Ctrl+O`：切换**最近一个**工具块
    pub(crate) fn toggle_last_tool_block(&mut self) -> bool {
        match self.last_tool_block() {
            Some(i) => self.toggle_tool_block(i),
            None => false,
        }
    }
}
