//! 消息块：用户消息（左侧竖条 + 面板底色 + 上下各一行内边距）、助手正文（markdown-lite）、
//! 思考区（折叠一行 / 展开逐行）。三者都是「一条 `OutLine` 会长成很多行」的块，所以放在一起；
//! `rows.rs` 只负责按 kind 分派与补空行。
//!
//! ⚠️ 思考区**不跑 markdown** 是刻意的：思考里经常带草稿标记，渲染成正式排版会让人以为那是回答。

use crate::tui::state::OutLine;
use crate::tui::theme::Theme;
use crate::tui::view::markdown;
use crate::tui::view::plain_block::plain_row;
use crate::tui::view::text;
use crate::tui::view::INDENT;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

/// 思考行折叠时的那一行前缀（`▸` = 1 显示列，不是歧义宽度字符）
const THINK_GLYPH: &str = "▸ ";
/// 思考展开态的行数上限（与工具正文同一条理由：思考可以很长）
const THINK_ROWS: usize = 40;
/// 用户消息块的左侧竖条（`▌` 是半格实心块 —— 一个显示列）
const BAR: &str = "▌";

/// 用户消息块
pub(crate) fn user(body: &str, edited: bool, width: u16, t: &Theme) -> Vec<Line<'static>> {
    let inner = usize::from(width.saturating_sub(1 + 2)); // 竖条 1 列 + 左右各 1 列内边距
    let mut out = Vec::new();
    out.push(pane_filler(width, t));
    let rows = text::wrap(body, inner);
    let last = rows.len().saturating_sub(1);
    for (i, row) in rows.iter().enumerate() {
        let pad = inner.saturating_sub(text::width(row));
        let mut spans = vec![Span::styled(BAR, t.bar())];
        // 「已编辑」标记只加在**最后一行**尾部（产品 PH）；放不下就把标记前的空格吃回来，
        // 绝不能画到面板外面
        if edited && i == last {
            let mark = "（已编辑）";
            let mark_w = text::width(mark);
            let keep = pad.saturating_sub(mark_w);
            spans.push(Span::styled(format!("  {row}"), pane(t, t.text)));
            spans.push(Span::styled(
                format!("{}{}", " ".repeat(keep), mark),
                Style::default().fg(t.faint),
            ));
            // 追加的标记可能把行撑宽：用满宽减去已用部分补足
            let used = 1 + 2 + text::width(row) + keep + mark_w;
            if used < usize::from(width) {
                spans.push(Span::styled(
                    " ".repeat(usize::from(width) - used),
                    pane(t, t.text),
                ));
            }
        } else {
            spans.push(Span::styled(
                format!("  {row}{}", " ".repeat(pad)),
                pane(t, t.text),
            ));
        }
        out.push(Line::from(spans));
    }
    out.push(pane_filler(width, t));
    out
}

/// 助手正文：缩进 `INDENT` 列的 markdown-lite
pub(crate) fn assistant(body: &str, width: u16) -> Vec<Line<'static>> {
    markdown::render(body, width, INDENT)
}

/// 思考行：折叠 = 一行 `▸ 思考（N 字）`；展开 = 原文（暗色、逐行，不跑 markdown）
pub(crate) fn thinking(line: &OutLine, t: &Theme) -> Vec<Line<'static>> {
    let mut out = vec![plain_row(
        &format!(
            "{THINK_GLYPH}思考（{} 字）",
            kilo(line.body.chars().count())
        ),
        INDENT,
        t.faint_style(),
    )];
    if line.collapsed {
        return out;
    }
    let parts: Vec<&str> = line.body.split('\n').collect();
    let total = parts.len();
    let shown = total.min(THINK_ROWS);
    for p in parts.iter().take(shown) {
        out.push(plain_row(p, INDENT, t.faint_style()));
    }
    if total > shown {
        out.push(plain_row(
            &format!("… 共 {total} 行，已显示前 {shown} 行"),
            INDENT,
            t.faint_style(),
        ));
    }
    out
}

/// 用户块的内边距行（整行都是面板底色）
fn pane_filler(width: u16, t: &Theme) -> Line<'static> {
    let w = usize::from(width.saturating_sub(1));
    Line::from(vec![
        Span::styled(BAR, t.bar()),
        Span::styled(" ".repeat(w), pane(t, t.text)),
    ])
}

/// 面板底色 + 前景色（`mono` 主题下只有前景）
fn pane(t: &Theme, fg: Color) -> Style {
    let s = Style::default().fg(fg);
    if t.fills {
        s.bg(t.raised)
    } else {
        s
    }
}

/// 字数：小于 1000 直接给出，否则 `1.2k`（与工具结果行同一个口径）
fn kilo(n: usize) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{:.1}k", n as f64 / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::state::LineKind;
    use crate::tui::theme::theme;
    use crate::tui::view::draw::disp_width;

    fn text_of(line: &Line<'_>) -> String {
        line.spans.iter().map(|s| s.content.to_string()).collect()
    }

    #[test]
    fn user_block_is_a_panel_with_a_bar() {
        let t = theme();
        let rows: Vec<String> = user("你好\n第二行", false, 30, t)
            .iter()
            .map(text_of)
            .collect();
        // 上内边距 + 2 行正文 + 下内边距
        assert_eq!(rows.len(), 4, "{rows:?}");
        assert!(rows[1].starts_with("▌  你好"), "{rows:?}");
        assert!(rows[2].starts_with("▌  第二行"), "{rows:?}");
        for r in &rows {
            assert_eq!(disp_width(r), 30, "面板每行都要涂满: {r:?}");
        }
    }

    /// 「已编辑」标记只加在最后一行尾部，且整行仍要涂满（不能画到面板外面）
    #[test]
    fn edited_mark_sits_on_the_last_row_and_fits() {
        let t = theme();
        let rows: Vec<String> = user("改过的那句", true, 30, t)
            .iter()
            .map(text_of)
            .collect();
        let last = rows.iter().rev().nth(1).cloned().unwrap_or_default();
        assert!(last.contains("（已编辑）"), "{rows:?}");
        // 顶部内边距行与底部内边距行都不能带标记
        assert!(!rows[0].contains("（已编辑）"), "{rows:?}");
        assert!(
            !rows.last().unwrap_or(&String::new()).contains("（已编辑）"),
            "{rows:?}"
        );
        for r in &rows {
            assert_eq!(disp_width(r), 30, "面板每行都要涂满: {r:?}");
        }
    }

    /// 思考区不跑 markdown（刻意）：草稿标记要原样显示，不能渲染成正式排版
    #[test]
    fn thinking_body_stays_raw() {
        let t = theme();
        let mut line = OutLine::new(LineKind::Thinking, String::new());
        line.body = "**粗**\n- 列表".into();
        line.collapsed = false;
        let rows: Vec<String> = thinking(&line, t).iter().map(text_of).collect();
        assert!(rows.iter().any(|r| r.contains("**粗**")), "{rows:?}");
        // 折叠态只有一行（且带字数）
        line.collapsed = true;
        let folded = thinking(&line, t);
        assert_eq!(folded.len(), 1);
        assert!(text_of(&folded[0]).contains("▸ 思考"), "{folded:?}");
    }
}
