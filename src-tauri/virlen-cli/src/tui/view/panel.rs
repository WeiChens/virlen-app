//! **通用列表面板**（渲染）—— 分组头 / 候选行 / 高度窗口 / 逐行点击语义。
//!
//! 数据模型在 `state/panel.rs`；这里只负责「把它画成几行，并说明每一行点了算什么」。
//! 之所以把「每行的点击语义」和「行」一起产出（[`RowClick`]）：浮层的坐标是**渲染的产物**，
//! 让 `dialog` 按行号去猜「这一行是分组头还是候选」等于把排版逻辑抄第二份 ——
//! 一旦分组头与候选交错（模型面板就是这样），猜错的表现只是「点了没反应」。

use crate::tui::state::{PanelList, PanelRow};
use crate::tui::theme::Theme;
use crate::tui::view::text;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

/// 一行的点击语义
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowClick {
    /// 不可点（说明行 / 空行 / 截断提示）
    None,
    /// 候选：点 = 高亮并确认（`PanelList::items` 的下标）
    Item(usize),
    /// 分组头：点 = 折叠 / 展开（`PanelList::groups` 的下标）
    Group(usize),
}

/// 渲染结果
pub(crate) struct Body {
    pub(crate) lines: Vec<Line<'static>>,
    /// 与 `lines` 一一对应
    pub(crate) clicks: Vec<RowClick>,
}

/// 画列表主体，最多 `max_rows` 行（放不下就把高亮项居中进去，末尾补一行「还有 N 项」）
pub(crate) fn body(list: &PanelList, width: u16, max_rows: u16, t: &Theme) -> Body {
    let rows = list.rows();
    let total = rows.len();
    let budget = usize::from(max_rows.max(1));
    // 放不下时留一行写「还有多少」（否则用户以为列完了）
    let shown = if total > budget {
        budget.saturating_sub(1).max(1)
    } else {
        budget
    };
    let sel_row = list.selected_row();
    let start = match sel_row {
        Some(sel) if total > shown => sel.saturating_sub(shown / 2).min(total - shown),
        _ => 0,
    };
    let end = (start + shown).min(total);

    let mut lines = Vec::with_capacity(shown + 1);
    let mut clicks = Vec::with_capacity(shown + 1);
    let cursor = list.cursor();
    for row in rows[start..end].iter() {
        render_row(list, *row, cursor, width, t, &mut lines, &mut clicks);
    }
    if total > shown {
        // 省略号用 ASCII：`…` 也是歧义宽度字符（见 `view/mod.rs` 约定 #3）
        lines.push(Line::from(Span::styled(
            format!(" ... 还有 {} 项（↑↓ 或输入筛选）", total - shown),
            t.faint_style(),
        )));
        clicks.push(RowClick::None);
    }
    Body { lines, clicks }
}

fn render_row(
    list: &PanelList,
    row: PanelRow,
    cursor: Option<PanelRow>,
    width: u16,
    t: &Theme,
    lines: &mut Vec<Line<'static>>,
    clicks: &mut Vec<RowClick>,
) {
    let inner = usize::from(width.saturating_sub(1));
    match row {
        PanelRow::Group(g) => {
            let group = &list.groups()[g];
            let collapsed = list.is_collapsed(g);
            let mut label = format!("{} ({})", group.label, list.group_total(g));
            if group.current {
                label.push_str(" | 当前");
            }
            // 光标停在分组头上时整行反显（与候选行同一个「选中」语汇）
            let selected = cursor == Some(PanelRow::Group(g));
            let mut style = if group.current {
                Style::default()
                    .fg(t.accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(t.muted)
            };
            let mut marker = Style::default().fg(t.accent);
            if selected {
                style = style.add_modifier(Modifier::REVERSED | Modifier::BOLD);
                marker = marker.add_modifier(Modifier::REVERSED | Modifier::BOLD);
            }
            lines.push(Line::from(vec![
                Span::styled(
                    format!("{} ", if collapsed { "+" } else { "-" }),
                    marker,
                ),
                Span::styled(text::truncate(&label, inner.saturating_sub(2)), style),
            ]));
            clicks.push(RowClick::Group(g));
        }
        PanelRow::Item(i) => {
            let Some(item) = list.item(i) else {
                return;
            };
            let selected = cursor == Some(PanelRow::Item(i));
            let indent = if list.has_groups() { "  " } else { "" };
            let label = text::truncate(
                &item.label,
                inner.saturating_sub(indent.len() + 2),
            );
            let style = if selected {
                Style::default()
                    .fg(t.success)
                    .add_modifier(Modifier::REVERSED | Modifier::BOLD)
            } else {
                Style::default().fg(t.faint)
            };
            lines.push(Line::from(Span::styled(
                format!(
                    "{indent}{}{}{}",
                    if selected { "[" } else { " " },
                    label,
                    if selected { "]" } else { " " }
                ),
                style,
            )));
            clicks.push(RowClick::Item(i));
        }
    }
}
