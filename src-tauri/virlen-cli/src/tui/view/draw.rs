//! 缓冲区级绘制原语。
//!
//! 为什么不用 widget：面板（用户消息块 / 输入块 / 浮层）要**精确控制每一列**——
//! `Paragraph`/`Block` 会自己决定哪里留白、哪里换行，而这里的行必须
//! ① 涂满到指定宽度（否则底色一块一块）、② 绝不超过内容宽度（否则触发 conhost 的屏底上滚）。
//! 直接按单元格写，两件事都变成显式的。

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::Span;
use unicode_width::UnicodeWidthStr;

/// 把一帧渲染成「逐行文本」（`--tui-selftest` 与 `view::testkit` 共用一份实现）
///
/// 为什么放在非测试代码里：testkit 是 `#![cfg(test)]`，而 runtime 的 selftest 用不了它。
/// 无终端环境只靠 `TestBackend` —— 失败时返回空表（调用方据空表报错），不 panic。
pub(crate) fn frame_text(st: &mut crate::tui::state::UiState, w: u16, h: u16) -> Vec<String> {
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;
    let mut t = match Terminal::new(TestBackend::new(w, h)) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    if t.draw(|f| super::render(f, st)).is_err() {
        return Vec::new();
    }
    let buf = t.backend().buffer();
    let mut rows = Vec::with_capacity(usize::from(buf.area.height));
    for y in 0..buf.area.height {
        let mut line = String::new();
        let mut x = 0u16;
        while x < buf.area.width {
            let sym = buf[(x, y)].symbol();
            line.push_str(sym);
            // 宽字符后面的填充格要跳过：逐格取 `symbol()` 会得到「你 好」
            x += UnicodeWidthStr::width(sym).max(1) as u16;
        }
        rows.push(line);
    }
    rows
}

/// 用空格 + 样式填满一行
pub(crate) fn fill_row(buf: &mut Buffer, x: u16, y: u16, w: u16, style: Style) {
    if y >= buf.area.bottom() {
        return;
    }
    for cx in x..x.saturating_add(w).min(buf.area.right()) {
        let cell = &mut buf[(cx, y)];
        cell.set_symbol(" ");
        cell.set_style(style);
    }
}

/// 在 `(x, y)` 写一段文本，最多占 `max_w` 列；返回实际占用的列数
pub(crate) fn text_at(buf: &mut Buffer, x: u16, y: u16, max_w: u16, s: &str, style: Style) -> u16 {
    if max_w == 0 || y >= buf.area.bottom() || x >= buf.area.right() {
        return 0;
    }
    let max_w = max_w.min(buf.area.right().saturating_sub(x));
    let (nx, _) = buf.set_stringn(x, y, s, usize::from(max_w), style);
    nx.saturating_sub(x)
}

/// 依次写多个 span，最多占 `max_w` 列；返回实际占用的列数
pub(crate) fn spans_at(buf: &mut Buffer, x: u16, y: u16, max_w: u16, spans: &[Span]) -> u16 {
    let mut used = 0u16;
    for sp in spans {
        if used >= max_w {
            break;
        }
        used += text_at(buf, x + used, y, max_w - used, &sp.content, sp.style);
    }
    used
}

/// 文本的显示宽度（中文 2 列）
pub(crate) fn disp_width(s: &str) -> u16 {
    UnicodeWidthStr::width(s).min(usize::from(u16::MAX)) as u16
}

/// 把一块区域逐行拓成**纯文本**（鼠标选区复制用）
///
/// 跳过宽字符的 continuation 格：`Buffer` 里一个汉字占两个快照格（第二格是 `reset` 后的空格），
/// 逐格拼会变成 `你 好`。复制出去的文本要跟眼前看到的一样，所以这里按**显示宽度**步进。
pub(crate) fn row_texts(buf: &Buffer, area: Rect) -> Vec<String> {
    let mut rows = Vec::with_capacity(usize::from(area.height));
    for y in area.y..area.bottom().min(buf.area.bottom()) {
        let mut row = String::new();
        let mut skip = 0u16;
        for x in area.x..area.right().min(buf.area.right()) {
            if skip > 0 {
                skip -= 1;
                continue;
            }
            let sym = buf[(x, y)].symbol();
            row.push_str(sym);
            let w = UnicodeWidthStr::width(sym) as u16;
            skip = w.saturating_sub(1);
        }
        rows.push(row);
    }
    rows
}

/// 一行里「左边靠左、右边靠右」：中间用空格撑到 `width`。
///
/// `Paragraph` 没有「两端对齐」，而 header / footer / 输入框元信息行都要它 ——
/// 右边放不下时**整块丢掉右边**（宁可少显示一项，也不要挤成一团或越界）。
pub(crate) fn justify(
    left: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    width: u16,
) -> Vec<Span<'static>> {
    let used: u16 = left.iter().map(|s| disp_width(&s.content)).sum();
    let rused: u16 = right.iter().map(|s| disp_width(&s.content)).sum();
    let mut out = left;
    if rused == 0 || used.saturating_add(rused) > width {
        return out;
    }
    out.push(Span::raw(" ".repeat(usize::from(width - used - rused))));
    out.extend(right);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::layout::Rect;

    fn buf(w: u16, h: u16) -> Buffer {
        Buffer::empty(Rect::new(0, 0, w, h))
    }

    /// 逐格拼接时必须跳过宽字符的 continuation cell，否则中文断言会假失败
    fn row_text(b: &Buffer, y: u16) -> String {
        let mut out = String::new();
        let mut x = 0u16;
        while x < b.area.width {
            let sym = b[(x, y)].symbol();
            out.push_str(sym);
            x += UnicodeWidthStr::width(sym).max(1) as u16;
        }
        out.trim_end().to_string()
    }

    #[test]
    fn fill_paints_spaces_with_style() {
        let mut b = buf(6, 2);
        for y in 0..2 {
            fill_row(
                &mut b,
                0,
                y,
                6,
                Style::default().bg(ratatui::style::Color::Rgb(1, 2, 3)),
            );
        }
        assert_eq!(row_text(&b, 1), "");
        assert_eq!(
            b[(5, 1)].style().bg,
            Some(ratatui::style::Color::Rgb(1, 2, 3))
        );
    }

    #[test]
    fn text_is_clipped_to_max_width() {
        let mut b = buf(10, 1);
        let used = text_at(&mut b, 0, 0, 4, "abcdef", Style::default());
        assert_eq!(used, 4);
        assert_eq!(row_text(&b, 0), "abcd");
    }

    /// 宽字符：占 2 列，且不越过 max_w
    #[test]
    fn wide_chars_count_two_columns() {
        let mut b = buf(10, 1);
        let used = text_at(&mut b, 0, 0, 5, "你好世界", Style::default());
        assert_eq!(used, 4, "5 列只放得下 2 个汉字");
        assert_eq!(b[(0, 0)].symbol(), "你");
        assert_eq!(b[(2, 0)].symbol(), "好");
        assert_eq!(row_text(&b, 0), "你好");
    }

    #[test]
    fn spans_advance_by_display_width() {
        let mut b = buf(12, 1);
        let spans = [Span::raw("ab"), Span::raw("你好"), Span::raw("cd")];
        let used = spans_at(&mut b, 0, 0, 12, &spans);
        assert_eq!(used, 8);
        assert_eq!(row_text(&b, 0), "ab你好cd");
    }

    #[test]
    fn writing_never_escapes_the_row() {
        let mut b = buf(5, 1);
        let used = spans_at(&mut b, 3, 0, 10, &[Span::raw("abcdef")]);
        assert_eq!(used, 2, "只剩 2 列可写");
        assert_eq!(disp_width("你好"), 4);
    }

    #[test]
    fn justify_pads_between_left_and_right() {
        let spans = justify(vec![Span::raw("ab")], vec![Span::raw("xy")], 10);
        let flat: String = spans.iter().map(|s| s.content.to_string()).collect();
        assert_eq!(flat, "ab      xy");
        assert_eq!(disp_width(&flat), 10);
    }

    /// 右边放不下就整块丢掉：绝不能靠截断把两边糊在一起
    #[test]
    fn justify_drops_the_right_side_when_it_does_not_fit() {
        let spans = justify(vec![Span::raw("abcdefgh")], vec![Span::raw("xy")], 6);
        let flat: String = spans.iter().map(|s| s.content.to_string()).collect();
        assert_eq!(flat, "abcdefgh");
    }

    /// 逐行文本快照（选区复制的数据源）：宽字符只能出现一次，不能变成「你 好」
    #[test]
    fn row_texts_skips_wide_char_continuation_cells() {
        let mut b = buf(12, 2);
        text_at(&mut b, 0, 0, 12, "═ 你好abc", Style::default());
        text_at(&mut b, 0, 1, 12, "ok", Style::default());
        let rows: Vec<String> = row_texts(&b, Rect::new(0, 0, 12, 2))
            .iter()
            .map(|r| r.trim_end().to_string())
            .collect();
        assert_eq!(rows, vec!["═ 你好abc".to_string(), "ok".to_string()]);
    }

    /// 只抓给定区域：左边界与宽度外面的格子不能跟进来
    #[test]
    fn row_texts_respects_the_area() {
        let mut b = buf(10, 1);
        text_at(&mut b, 0, 0, 10, "0123456789", Style::default());
        let rows = row_texts(&b, Rect::new(3, 0, 4, 1));
        assert_eq!(rows, vec!["3456".to_string()]);
    }
}
