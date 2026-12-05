//! `F1` 键位帮助浮层（产品 PI）——「键位不用背」。
//!
//! 数据只有一份：`commands::KEY_HINTS`（与产品方案 §4 的键位总表同源，也有单测钉住「新键位必须写进去」）。
//! 这里只负责排版：居中浮层、按分组画分组头、键位左列对齐。
//!
//! 两条约定：
//! * **键位列一律 ASCII 且定宽 18**：`↑↓←→` 是歧义宽度字符，用来做列对齐会把整行推歪
//!   （见 `view/mod.rs` 文件头约定 #3）；
//! * **装不下就诚实截断**：24 行终端放不下 30+ 行键位表，硬塞会把边框挤没 —— 截断并补一句
//!   「完整清单见 /help」（`/help` 的文本里每个键都有）。

use crate::tui::commands::KEY_HINTS;
use crate::tui::keybinds;
use crate::tui::state::UiState;
use crate::tui::theme::theme;
use crate::tui::view::draw::disp_width;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

/// 浮层最宽多少列（再宽眼睛要来回扫）
const MAX_WIDTH: u16 = 68;
/// 键位列宽（显示列）：`Ctrl+Backspace` = 14 列，留到 18 位不再加宽
const KEY_COL: usize = 18;

/// 画帮助浮层（`st.help_open()` 为真时由 `view/mod.rs` 调用）
pub(crate) fn render(f: &mut Frame, _st: &UiState, area: Rect) {
    let t = theme();
    let mut lines = body_lines();
    let width = area.width.saturating_sub(4).clamp(16, MAX_WIDTH);
    let height = (lines.len() as u16 + 2).min(area.height);
    // 内容比浮层高：截掉尾部并说清楚（比让边框被内容挤掉强）
    let budget = usize::from(height.saturating_sub(2));
    if lines.len() > budget {
        lines.truncate(budget.saturating_sub(1));
        lines.push(Line::from(Span::styled(
            "  （窗口太小，其余键位见 /help）",
            t.faint_style(),
        )));
    }
    let rect = centered(area, width, height);

    f.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(t.accent))
        .title(Span::styled(
            " 键位帮助（Esc / F1 关闭） ",
            Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    // 左右各留 1 列内边距（与 `dialog.rs` 同一口径）
    let body = Rect {
        x: inner.x.saturating_add(1),
        width: inner.width.saturating_sub(2),
        ..inner
    };
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), body);
}

/// 分组头 + 键位行（声明顺序即展示顺序）
fn body_lines() -> Vec<Line<'static>> {
    let t = theme();
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut section = "";
    for hint in KEY_HINTS {
        if hint.section != section {
            if !section.is_empty() {
                out.push(Line::from(""));
            }
            section = hint.section;
            out.push(Line::from(Span::styled(
                hint.section,
                Style::default()
                    .fg(t.accent)
                    .add_modifier(Modifier::BOLD),
            )));
        }
        out.push(Line::from(vec![
            Span::styled(
                format!("  {}", pad(&keybinds::rewrite_keys(hint.keys), KEY_COL)),
                Style::default().fg(t.text),
            ),
            Span::styled(hint.desc, t.dim()),
        ]));
    }
    out
}

/// 按**显示列**右补空格（中文占 2 列，`format!("{:<18}")` 会把它算成 1）
fn pad(s: &str, width: usize) -> String {
    let w = usize::from(disp_width(s));
    let mut out = s.to_string();
    if w < width {
        out.push_str(&" ".repeat(width - w));
    } else {
        // 超宽也不粘着说明：至少隔一列
        out.push(' ');
    }
    out
}

/// 在 `area` 里居中放一个 `w × h` 的矩形（贴边时收敛到 area 内）
fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect {
        x: area.x + (area.width.saturating_sub(w)) / 2,
        y: area.y + (area.height.saturating_sub(h)) / 2,
        width: w,
        height: h,
    }
}
