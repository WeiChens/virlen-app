//! 居中浮层 —— 授权 / 选择（引擎发起）与本地选择面板（`/compress`）。
//!
//! 浮层画在消息区正中：先 `Clear` 该矩形（否则下面的正文会从缝里透出来），再画圆角边框 + 内容。
//! 授权是**显式二选一**（`[拒绝]` / `[允许]`，默认拒绝、选中项反显），选项用方括号包起来是刻意的
//! —— 它让「选了哪一项」在纯文本上也可断言（`view/tests.rs` 直接断言 `[拒绝]`），不必逐格读属性。

use crate::tui::state::{ConfirmChoice, Interaction, Picker, UiState};
use crate::tui::theme::{theme, Theme};
use crate::tui::view::draw::disp_width;
use crate::tui::view::text;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

/// 浮层最宽多少列（再宽就难读了）
const MAX_WIDTH: u16 = 72;

/// 画浮层的结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Outcome {
    /// 是否画了浮层
    pub open: bool,
    /// 浮层内的文本光标（只有「行输入类交互」有：`user_choice` 要能看见光标）
    pub cursor: Option<Position>,
}

/// 画浮层（有交互 / 有本地选择面板时）
pub(crate) fn render(f: &mut Frame, st: &UiState, area: Rect) -> Outcome {
    let t = theme();
    let spec = if let Some(it) = st.interaction() {
        interaction_spec(it, area.width, t)
    } else if let Some(p) = st.picker() {
        picker_spec(p, area.width, t)
    } else {
        return Outcome {
            open: false,
            cursor: None,
        };
    };
    let width = area.width.saturating_sub(4).clamp(16, MAX_WIDTH);
    let height = (spec.lines.len() as u16 + 2).min(area.height);
    let rect = centered(area, width, height);

    f.render_widget(Clear, rect);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(spec.border))
        .title(Span::styled(
            format!(" {} ", spec.title),
            Style::default()
                .fg(spec.border)
                .add_modifier(Modifier::BOLD),
        ));
    let inner = block.inner(rect);
    f.render_widget(block, rect);
    // 左右各留 1 列内边距
    let body = Rect {
        x: inner.x.saturating_add(1),
        width: inner.width.saturating_sub(2),
        ..inner
    };
    f.render_widget(Paragraph::new(spec.lines).wrap(Wrap { trim: false }), body);
    let cursor = spec.cursor_line.map(|(line_idx, prefix)| {
        Position::new(
            body.x
                .saturating_add(prefix)
                .saturating_add(disp_width(&spec.cursor_text)),
            body.y.saturating_add(line_idx as u16),
        )
    });
    Outcome { open: true, cursor }
}

/// 浮层内容
struct Spec {
    title: String,
    border: ratatui::style::Color,
    lines: Vec<Line<'static>>,
    /// 文本光标所在的内容行 + 前缀列宽（只有行输入类交互才有）
    cursor_line: Option<(usize, u16)>,
    /// 光标前的已输入内容（用于算列）
    cursor_text: String,
}

/// 引擎发起的交互（授权 / 选择）
fn interaction_spec(it: &Interaction, area_width: u16, t: &Theme) -> Spec {
    let width = (area_width.saturating_sub(8)).min(MAX_WIDTH.saturating_sub(4));
    let inner = usize::from(width.saturating_sub(4));
    let mut lines: Vec<Line<'static>> = Vec::new();
    if it.is_confirm() {
        lines.push(Line::from(Span::styled(
            it.question(),
            Style::default().fg(t.text).add_modifier(Modifier::BOLD),
        )));
        let risk = it.risk();
        if !risk.is_empty() {
            lines.push(Line::from(vec![
                Span::styled("风险: ", t.dim()),
                Span::styled(risk, Style::default().fg(t.warning)),
            ]));
        }
        if !it.desc().is_empty() {
            lines.push(Line::from(""));
            for row in text::wrap(&it.desc(), inner) {
                lines.push(Line::from(vec![
                    Span::styled("  ", Style::default()),
                    Span::styled(
                        row,
                        Style::default().fg(t.text).bg(if t.fills {
                            t.code_bg
                        } else {
                            ratatui::style::Color::Reset
                        }),
                    ),
                ]));
            }
        }
        if !it.hint().is_empty() {
            lines.push(Line::from(""));
            for row in text::wrap(&it.hint(), inner) {
                lines.push(Line::from(Span::styled(row, t.dim())));
            }
        }
        lines.push(Line::from(""));
        lines.push(choice_row(it, t));
        lines.push(Line::from(Span::styled(
            "←/→ 选择 · Enter 确认 · Esc 取消",
            t.faint_style(),
        )));
        Spec {
            title: "需要授权".to_string(),
            border: t.warning,
            lines,
            cursor_line: None,
            cursor_text: String::new(),
        }
    } else {
        lines.push(Line::from(Span::styled(
            it.question(),
            Style::default().fg(t.text).add_modifier(Modifier::BOLD),
        )));
        for (i, o) in it.options().iter().enumerate() {
            lines.push(Line::from(vec![
                Span::styled(format!("{}. ", i + 1), Style::default().fg(t.accent)),
                Span::styled(o.clone(), Style::default().fg(t.text)),
            ]));
        }
        lines.push(Line::from(""));
        let prefix = if it.multi() {
            "选择（序号或文本，逗号分隔可多选）: "
        } else {
            "选择（序号或文本）: "
        };
        let input_line = lines.len();
        lines.push(Line::from(vec![
            Span::styled(prefix, Style::default().fg(t.accent)),
            Span::styled(
                it.input.clone(),
                Style::default().fg(t.text).add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::from(Span::styled(
            "Enter 确认 · Esc 取消",
            t.faint_style(),
        )));
        Spec {
            title: "需要选择".to_string(),
            border: t.accent,
            lines,
            // 行输入类交互：光标要停在已输入文本的后面（否则用户不知道自己在哪里）
            cursor_line: Some((input_line, disp_width(prefix))),
            cursor_text: it.input.clone(),
        }
    }
}

/// 授权选项行：选中项加方括号 + 反显加粗，未选中项压暗
fn choice_row(it: &Interaction, t: &Theme) -> Line<'static> {
    let mut spans = vec![Span::styled("允许执行？ ", Style::default().fg(t.muted))];
    for choice in [ConfirmChoice::Deny, ConfirmChoice::Allow] {
        let selected = it.confirm == choice;
        let style = if selected {
            let color = if choice == ConfirmChoice::Allow {
                t.success
            } else {
                t.error
            };
            Style::default()
                .fg(color)
                .add_modifier(Modifier::REVERSED | Modifier::BOLD)
        } else {
            Style::default().fg(t.faint)
        };
        spans.push(Span::styled(
            format!(
                "{}{}{}",
                if selected { "[" } else { " " },
                choice.label(),
                if selected { "]" } else { " " }
            ),
            style,
        ));
        spans.push(Span::raw(" "));
    }
    Line::from(spans)
}

/// 本地选择面板（`/compress`）
fn picker_spec(p: &Picker, area_width: u16, t: &Theme) -> Spec {
    let width = (area_width.saturating_sub(8)).min(MAX_WIDTH.saturating_sub(4));
    let inner = usize::from(width.saturating_sub(4));
    let mut lines = Vec::new();
    for (i, opt) in p.options.iter().enumerate() {
        let selected = i == p.index;
        let style = if selected {
            Style::default()
                .fg(t.success)
                .add_modifier(Modifier::REVERSED | Modifier::BOLD)
        } else {
            Style::default().fg(t.faint)
        };
        let label = text::truncate(&opt.label, inner.saturating_sub(2));
        lines.push(Line::from(Span::styled(
            format!(
                "{}{}{}",
                if selected { "[" } else { " " },
                label,
                if selected { "]" } else { " " }
            ),
            style,
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "↑/↓ 选择 · Enter 确认 · Esc 取消",
        t.faint_style(),
    )));
    Spec {
        title: p.purpose.title().to_string(),
        border: t.accent,
        lines,
        cursor_line: None,
        cursor_text: String::new(),
    }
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
