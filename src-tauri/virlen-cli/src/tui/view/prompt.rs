//! 底部输入块 —— opencode 同款形态：
//!
//! ```text
//! ▌                                              ← 顶部内边距（1 行，对齐 opencode 的 paddingTop={1}）
//! ▌  输入内容第一行…                              ← 左侧品牌竖条 + 略亮面板底色
//! ▌  第二行…
//! ▌                                              ← 与元信息之间的呼吸
//! ▌  virlen · deepseek-chat          36% · 12.3k ← 元信息行（左：身份，右：用量）
//! ╹▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀  ← 厚底边（╹ + ▀ 半格）
//! ```
//!
//! 排版全部按**显示列**手算（中文 2 列）：`Paragraph` 没法给每一视觉行涂底色，也没法把光标放到
//! 「第几行第几列」，而这两件事正是输入块的全部内容。

use crate::tui::state::UiState;
use crate::tui::theme::theme;
use crate::tui::view::draw::{fill_row, justify, spans_at, text_at};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use ratatui::Frame;
use unicode_width::UnicodeWidthChar;

/// 左侧竖条（半格实心块 = 一条粗线）
const BAR: &str = "▌";
/// 竖条与文字之间 / 文字与右缘之间的留白
const PAD_LEFT: u16 = 2;
const PAD_RIGHT: u16 = 2;
/// 面板**内部**的顶部留白行数（对齐 opencode `component/prompt/index.tsx` 的 `paddingTop={1}`）。
///
/// 为什么在面板里留而不是在面板外加一行空行：这一行带面板底色与左侧竖条，视觉上属于输入块本身
/// —— 文字上方有一段呼吸感，补全浮层依旧**贴着面板上沿**长（不会与输入文字挤在一起）。
pub(crate) const PAD_TOP: u16 = 1;
/// 输入区最多占几行（超出的部分内部滚动，跟随光标）
pub(crate) const MAX_INPUT_ROWS: u16 = 6;
/// 空输入时的占位提示（对齐 opencode 的「问点什么 + 一个例子」；键位提示在 footer / 首页提示行里）
const PLACEHOLDER: &str = "问点什么...  例如「帮我改一下 tui 的配色」";

/// 输入区（块内可写文字的列数）
pub(crate) fn text_width(block_width: u16) -> u16 {
    block_width.saturating_sub(1 + PAD_LEFT + PAD_RIGHT)
}

/// 输入框的排版结果
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Layout {
    /// 可见的视觉行（已按宽度硬换行、已按光标滚动裁剪）
    pub rows: Vec<String>,
    /// 光标在可见行里的相对行号
    pub cursor_row: u16,
    /// 光标在该行的显示列
    pub cursor_col: u16,
    /// 视觉行总数（未裁剪）
    pub total_rows: u16,
}

impl Layout {
    /// 输入块总高度：顶部内边距 + 可见行 + 呼吸行 + 元信息行 + 底部留白行
    pub(crate) fn height(&self) -> u16 {
        self.rows.len() as u16 + PAD_TOP + 3
    }
}

/// 计算输入框排版（纯函数：高度、光标、滚动窗口都出自这里，视图与 `/status` 口径一致）
pub(crate) fn layout(st: &UiState, width: u16) -> Layout {
    let w = usize::from(width.max(1));
    let mut rows: Vec<String> = vec![String::new()];
    let mut used = 0usize;
    let mut cursor_row = 0u16;
    let mut cursor_col = 0u16;
    let total_chars = st.input().chars().count();
    for (i, ch) in st.input().chars().enumerate() {
        if i == st.cursor() {
            cursor_row = (rows.len() - 1) as u16;
            cursor_col = used as u16;
        }
        if ch == '\n' {
            rows.push(String::new());
            used = 0;
            continue;
        }
        let cw = UnicodeWidthChar::width(ch).unwrap_or(0);
        // 宽字符整字换行（跨行劈开会画成乱码）
        if used + cw > w && used > 0 {
            rows.push(String::new());
            used = 0;
        }
        if let Some(last) = rows.last_mut() {
            last.push(ch);
        }
        used += cw;
    }
    if st.cursor() >= total_chars {
        cursor_row = (rows.len() - 1) as u16;
        cursor_col = used as u16;
    }
    let total_rows = rows.len() as u16;
    let visible = total_rows.min(MAX_INPUT_ROWS);
    // 让光标始终在窗口里：光标跑到第 7 行就整体上滚
    let start = (cursor_row + 1)
        .saturating_sub(visible)
        .min(total_rows.saturating_sub(visible));
    let rows: Vec<String> = rows
        .into_iter()
        .skip(usize::from(start))
        .take(usize::from(visible))
        .collect();
    Layout {
        cursor_row: cursor_row.saturating_sub(start),
        cursor_col,
        total_rows,
        rows,
    }
}

/// 输入块高度（布局用）
pub(crate) fn height(st: &UiState, block_width: u16) -> u16 {
    layout(st, text_width(block_width)).height()
}

/// 画输入块；返回文本光标位置
pub(crate) fn render(f: &mut Frame, st: &UiState, area: Rect) -> Option<Position> {
    let t = theme();
    let lay = layout(st, text_width(area.width));
    let panel = t.panel();
    let buf = f.buffer_mut();
    let x_text = area.x + 1 + PAD_LEFT;
    let w_text = text_width(area.width);

    // ① 顶部内边距（面板的第一行：只有底色与竖条，没有文字）
    fill_row(buf, area.x, area.y, area.width, panel);
    text_at(buf, area.x, area.y, 1, BAR, t.bar());

    // ② 输入行
    for (i, row) in lay.rows.iter().enumerate() {
        let y = area.y + PAD_TOP + i as u16;
        fill_row(buf, area.x, y, area.width, panel);
        text_at(buf, area.x, y, 1, BAR, t.bar());
        let text = if row.is_empty() && st.input().is_empty() && i == 0 {
            // 占位提示：不能盖住光标（光标在 x = x_text）
            Span::styled(PLACEHOLDER, Style::default().fg(t.faint))
        } else {
            Span::styled(row.clone(), Style::default().fg(t.text))
        };
        spans_at(buf, x_text, y, w_text, &[text]);
    }
    let mut y = area.y + PAD_TOP + lay.rows.len() as u16;

    // ③ 呼吸行
    fill_row(buf, area.x, y, area.width, panel);
    text_at(buf, area.x, y, 1, BAR, t.bar());
    y += 1;

    // ④ 元信息行
    fill_row(buf, area.x, y, area.width, panel);
    text_at(buf, area.x, y, 1, BAR, t.bar());
    let left = vec![
        Span::styled(
            "virlen",
            Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
        ),
        // `|` 而不是 `·`：这一行是撑满宽度的，歧义宽度字符会把尾巴推到保留列里去
        Span::styled(
            format!(" | {}", model_label(st)),
            Style::default().fg(t.muted),
        ),
    ];
    spans_at(
        buf,
        x_text,
        y,
        w_text,
        &justify(left, usage_spans(st), w_text),
    );
    y += 1;

    // ⑤ 底部留白行（面板的最后一行）
    //
    // ⚠️ 不用 opencode 那种 `╹` + `▀` 的「厚底边」：`▀` / `╹` 属于**歧义宽度**字符，
    //    一重复几十列，在 CJK 字体下终端按 2 列推进就会把整行溢出屏幕（见 `view/mod.rs` 约定 #3）。
    fill_row(buf, area.x, y, area.width, panel);
    text_at(buf, area.x, y, 1, BAR, t.bar());

    // ⑥ 光标（按显示列：中文占 2 列，按字符数算会偏）
    let cx = x_text + lay.cursor_col.min(w_text);
    Some(Position::new(cx, area.y + PAD_TOP + lay.cursor_row))
}

/// 元信息行左半边的模型名（空则 `-`）
fn model_label(st: &UiState) -> String {
    let m = st.status.model.trim();
    if m.is_empty() {
        "-".to_string()
    } else {
        m.to_string()
    }
}

/// 元信息行右半边：上下文占用 + 累计 token（没有数据就不显示，而不是显示 0）
pub(crate) fn usage_spans(st: &UiState) -> Vec<Span<'static>> {
    let t = theme();
    let mut parts: Vec<String> = Vec::new();
    if let Some(pct) = st.status.context_percent() {
        parts.push(format!("ctx {pct}%"));
    }
    if let Some(tok) = st.status.tokens {
        parts.push(format!(
            "{} tok",
            virlen_core::agent::compress::format_tokens(tok)
        ));
    }
    if parts.is_empty() {
        return Vec::new();
    }
    vec![Span::styled(
        parts.join(" | "),
        Style::default().fg(t.faint),
    )]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::state::{Key, UiState};
    use crate::tui::view::draw::disp_width;

    fn type_text(st: &mut UiState, s: &str) {
        for c in s.chars() {
            st.apply_key(Key::Char(c));
        }
    }

    fn width_of(row: &str) -> u16 {
        disp_width(row)
    }

    #[test]
    fn empty_input_is_one_row() {
        let st = UiState::new();
        let lay = layout(&st, 40);
        assert_eq!(lay.rows.len(), 1);
        assert_eq!(lay.cursor_row, 0);
        assert_eq!(lay.cursor_col, 0);
        // 顶部内边距 + 1 行输入 + 呼吸 + 元信息 + 底部留白
        assert_eq!(lay.height(), 5);
    }

    /// 中文按 2 列换行，光标按显示列定位
    #[test]
    fn cjk_wraps_by_display_width() {
        let mut st = UiState::new();
        type_text(&mut st, "你好世界");
        let lay = layout(&st, 4);
        assert_eq!(lay.rows, vec!["你好", "世界"]);
        assert_eq!((lay.cursor_row, lay.cursor_col), (1, 4));
        assert_eq!(width_of(&lay.rows[1]), 4);
    }

    /// 换行符产生新的逻辑行，Home/End 只在当前行内移动
    #[test]
    fn newline_starts_a_new_row() {
        let mut st = UiState::new();
        type_text(&mut st, "ab");
        st.apply_key(Key::Newline);
        type_text(&mut st, "cd");
        let lay = layout(&st, 20);
        assert_eq!(lay.rows, vec!["ab", "cd"]);
        assert_eq!(lay.cursor_row, 1);
        st.apply_key(Key::Home);
        assert_eq!(st.cursor(), 3, "Home 回到本行开头（'ab\\n' 之后）");
        st.apply_key(Key::End);
        assert_eq!(st.cursor(), 5);
    }

    /// 行数超过上限时内部滚动：光标永远可见
    #[test]
    fn window_follows_the_cursor() {
        let mut st = UiState::new();
        for _ in 0..(MAX_INPUT_ROWS + 3) {
            type_text(&mut st, "x");
            st.apply_key(Key::Newline);
        }
        type_text(&mut st, "end");
        let lay = layout(&st, 20);
        assert_eq!(lay.rows.len(), usize::from(MAX_INPUT_ROWS));
        assert_eq!(lay.total_rows, MAX_INPUT_ROWS + 4);
        assert_eq!(lay.cursor_row, MAX_INPUT_ROWS - 1, "光标在最底可见行");
        assert!(lay.rows.last().unwrap().contains("end"), "{:?}", lay.rows);
    }

    #[test]
    fn height_grows_with_input_but_is_capped() {
        let mut st = UiState::new();
        assert_eq!(height(&st, 40), PAD_TOP + 4);
        type_text(&mut st, "a\nb");
        assert_eq!(height(&st, 40), PAD_TOP + 5);
        for _ in 0..20 {
            st.apply_key(Key::Newline);
        }
        assert_eq!(height(&st, 40), MAX_INPUT_ROWS + PAD_TOP + 3);
    }
}
