//! 差异块的渲染（产品 PD）—— `src/diff.rs` 排好的行 → 带颜色的 `Line`。
//!
//! 为什么排版不在这里：顺序输出模式（`run/render.rs`）要的是同一份文本但**不要颜色**，
//! 两处各排一次就会「界面显示 3 处、日志显示 4 处」。这里只做两件事：加缩进、按 kind 上色。

use crate::diff::{unified_lines, DiffBlock, DiffLineKind, DIFF_MAX_LINES};
use crate::tui::theme::Theme;
use crate::tui::view::rows::INDENT_BODY;
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// 改动列表 → 缩进好的行（`-` 红、`+` 绿、块头/说明暗色）
pub(crate) fn render(blocks: &[DiffBlock], t: &Theme) -> Vec<Line<'static>> {
    unified_lines(blocks, DIFF_MAX_LINES)
        .into_iter()
        .map(|l| {
            let style = match l.kind {
                DiffLineKind::Removed => Style::default().fg(t.error),
                DiffLineKind::Added => Style::default().fg(t.success),
                DiffLineKind::Header => Style::default().fg(t.muted),
                DiffLineKind::Note => t.faint_style(),
            };
            Line::from(vec![
                Span::raw(" ".repeat(INDENT_BODY)),
                Span::styled(l.text, style),
            ])
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diff::parse_edit_ui_data;
    use serde_json::json;

    fn text(line: &Line<'_>) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    /// 缩进与 `⎿` 后的文字对齐；`-` / `+` 两色不能弄反（改错了会让人读成「删除就是新增」）
    #[test]
    fn removed_lines_are_red_and_added_are_green() {
        let ui = json!({
            "fullPath": "src/a.rs",
            "edits": [{ "oldStartLine": 5, "oldString": "old", "newString": "new" }]
        });
        let blocks = parse_edit_ui_data(Some(&ui));
        let t = crate::tui::theme::theme();
        let rows = render(&blocks, t);
        assert_eq!(rows.len(), 3, "块头 + 1 旧 + 1 新");
        assert_eq!(text(&rows[0]), format!("{}-- src/a.rs:5 --", " ".repeat(INDENT_BODY)));
        assert!(text(&rows[1]).trim_start().starts_with("- "), "{:?}", text(&rows[1]));
        assert_eq!(rows[1].spans[1].style.fg, Some(t.error));
        assert!(text(&rows[2]).trim_start().starts_with("+ "), "{:?}", text(&rows[2]));
        assert_eq!(rows[2].spans[1].style.fg, Some(t.success));
    }
}
