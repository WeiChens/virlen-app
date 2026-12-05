//! 单行块：提示（`Notice`）/ 错误（`Error`）/ 顶部「还有更早的历史」提示。
//!
//! 三者形状一样 —— 一个缩进 + 一段文字 + 一种暗色，所以共用 [`plain_row`]；
//! `Notice` / `Error` 的唯一差别是颜色（暗色 vs 红），由调用方传进来。

use crate::tui::theme::Theme;
use crate::tui::view::INDENT;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// 缩进的单行（工具块 / 思考区也用它，缩进由调用方给）
pub(crate) fn plain_row(body: &str, indent: usize, style: Style) -> Line<'static> {
    Line::from(vec![
        Span::raw(" ".repeat(indent)),
        Span::styled(body.to_string(), style),
    ])
}

/// `Notice` / `Error`：正文里的 `\n` 必须切成多行（`Paragraph` 不会切 span 内的换行符）
pub(crate) fn render(text: &str, style: Style) -> Vec<Line<'static>> {
    text.split('\n')
        .map(|part| plain_row(part, INDENT, style))
        .collect()
}

/// transcript 顶部那行「还有更早的历史」提示
///
/// 省略号用 ASCII（`…` 是歧义宽度字符），缩进与正文/工具行对齐。
pub(crate) fn history_hint(loading: bool, t: &Theme) -> Line<'static> {
    let what = if loading {
        "... 正在加载更早的消息"
    } else {
        "... 上滚加载更早的消息"
    };
    plain_row(what, INDENT, t.faint_style())
}
