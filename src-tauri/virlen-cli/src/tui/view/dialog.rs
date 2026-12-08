//! 居中浮层 —— 授权 / 选择（引擎发起）与本地选择面板（`/compress`）。
//!
//! 浮层画在消息区正中：先 `Clear` 该矩形（否则下面的正文会从缝里透出来），再画圆角边框 + 内容。
//! 授权是**显式二选一**（`[拒绝]` / `[允许]`，默认拒绝、选中项反显），选项用方括号包起来是刻意的
//! —— 它让「选了哪一项」在纯文本上也可断言（`view/tests.rs` 直接断言 `[拒绝]`），不必逐格读属性。

use crate::tui::state::{ClickTarget, ConfirmChoice, Interaction, Picker, PickerAction, PickerPurpose, UiState};
use crate::tui::theme::{theme, Theme};
use crate::tui::view::draw::disp_width;
use crate::tui::view::panel::{self, RowClick};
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
///
/// 拿 `&mut UiState` 只为了登记可点区域：**面板的每一行都能点**（点哪儿就是选哪儿）。
/// 授权 / 选择面板（`Interaction`）故意不登记 —— 那是安全闸门，只认键盘。
pub(crate) fn render(f: &mut Frame, st: &mut UiState, area: Rect) -> Outcome {
    let t = theme();
    // 浮层最多能用多少行（外围边框占 2 行）—— 列表面板据此决定要不要滚窗口
    let max_height = area.height.saturating_sub(2).max(1);
    let spec = if let Some(it) = st.interaction() {
        interaction_spec(it, area.width, t)
    } else if let Some(p) = st.picker() {
        picker_spec(p, area.width, max_height, t)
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
    // 逐行登记可点区域：行号 → 语义由 `panel` 一起给（分组头与候选交错时也不会猜错）
    for (i, click) in spec.clicks.iter().enumerate() {
        let row = body.y.saturating_add(i as u16);
        if row >= body.bottom() {
            break;
        }
        match click {
            RowClick::None => {}
            RowClick::Item(idx) => st.add_click(
                Rect::new(body.x, row, body.width, 1),
                ClickTarget::PickerRow(*idx),
            ),
            RowClick::Group(group) => st.add_click(
                Rect::new(body.x, row, body.width, 1),
                ClickTarget::PickerGroup(*group),
            ),
        }
    }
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
    /// 与 `lines` 一一对应的点击语义
    clicks: Vec<RowClick>,
    /// 文本光标所在的内容行 + 前缀列宽（只有行输入类交互 / 搜索框才有）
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
            // 授权面板不做点击（安全闸门，只认键盘）
            clicks: vec![RowClick::None; lines.len()],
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
            // 选择面板是**行输入**（序号 / 文本），候选行点了也不等于选了 —— 不登记
            clicks: vec![RowClick::None; lines.len()],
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

/// 本地选择面板（压缩 / 会话 / 模型 / 设置 / 强度）
///
/// 列表本体交给 `view/panel.rs`（分组头 / 折叠 / 过滤 / 高度窗口都在那里），
/// 这里只拼「搜索行 + 列表 + 说明 / 键位」，并保持 `lines` 与 `clicks` 一一对应。
fn picker_spec(p: &Picker, area_width: u16, max_height: u16, t: &Theme) -> Spec {
    let width = (area_width.saturating_sub(8)).min(MAX_WIDTH.saturating_sub(4));
    let inner = usize::from(width.saturating_sub(4));
    let mut head: Vec<Line<'static>> = Vec::new();
    let mut head_clicks: Vec<RowClick> = Vec::new();
    let mut cursor_line = None;
    let mut cursor_text = String::new();

    // 顶部搜索行（只有可过滤面板有）：空搜索词时给一句占位，告诉用户「这里能打字」
    if p.list.is_filterable() {
        let prefix = "搜索 ";
        let query = p.list.query().to_string();
        cursor_text = query.clone();
        let shown = if query.is_empty() {
            "（输入可筛选）".to_string()
        } else {
            query
        };
        head.push(Line::from(vec![
            Span::styled(prefix, Style::default().fg(t.accent)),
            Span::styled(
                text::truncate(&shown, inner.saturating_sub(disp_width(prefix) as usize)),
                if p.list.query().is_empty() {
                    t.faint_style()
                } else {
                    Style::default().fg(t.text)
                },
            ),
        ]));
        head_clicks.push(RowClick::None);
        // 搜索行与列表之间空一行：否则高亮那块反显会贴着搜索词
        head.push(Line::from(""));
        head_clicks.push(RowClick::None);
        cursor_line = Some((0usize, disp_width(prefix)));
    }

    // 底部：设置面板的说明（其余面板没有）+ 键位提示
    let mut tail: Vec<Line<'static>> = Vec::new();
    tail.push(Line::from(""));
    if let Some((desc, key)) = setting_hint(p) {
        for row in text::wrap(&desc, inner) {
            tail.push(Line::from(Span::styled(row, t.dim())));
        }
        tail.push(Line::from(Span::styled(key, t.faint_style())));
        tail.push(Line::from(""));
    }
    tail.push(Line::from(Span::styled(picker_hint(p.purpose), t.faint_style())));

    // 列表能占几行：总高度 - 边框外已算好的 max_height - 头尾固定行
    let budget = usize::from(max_height)
        .saturating_sub(head.len() + tail.len())
        .max(1);
    let body = panel::body(&p.list, inner as u16, budget as u16, t);

    let mut lines = head;
    let mut clicks = head_clicks;
    lines.extend(body.lines);
    clicks.extend(body.clicks);
    let tail_n = tail.len();
    lines.extend(tail);
    clicks.extend(std::iter::repeat_n(RowClick::None, tail_n));

    Spec {
        title: p.purpose.title(),
        border: t.accent,
        lines,
        clicks,
        // 只有搜索框要真光标：列表高亮已经反显了，再放个光标会让人以为那里能打字
        cursor_line,
        cursor_text,
    }
}

/// 面板底部的键位提示 —— 跟着面板用途变（设置面板里 Enter 是「改」而不是「确认」）
fn picker_hint(purpose: PickerPurpose) -> &'static str {
    match purpose {
        PickerPurpose::Settings => "↑/↓ 选择 · Enter 修改 · Esc 关闭",
        PickerPurpose::SettingValue(_) => "↑/↓ 选择 · Enter 写入 · Esc 返回",
        PickerPurpose::Model => "↑/↓ 选择（能停在分组头）· Enter 确认/折叠 · 输入筛选",
        // 会话 / Agent：清单不截断（可能几百条）→ 搜与翻页两条捷径都要写出来
        PickerPurpose::Sessions | PickerPurpose::Agent => {
            "↑/↓ 选择 · PgUp/PgDn/Home/End 翻页 · 输入搜索 · Enter 确认"
        }
        _ => "↑/↓ 选择 · Enter 确认 · Esc 取消",
    }
}

/// 设置面板底部的那两行：说明，以及带生效时机的**键名**
///
/// 键名单独一行（不走 `text::wrap`）：`wrap` 是**按字符**硬折行的，
/// `app_settings.contextWindowTokens` 会被从中间劈成两行，用户反而抄不走。
fn setting_hint(p: &Picker) -> Option<(String, String)> {
    let key = match (p.purpose, p.selected()?.action.clone()) {
        (PickerPurpose::Settings, PickerAction::EditSetting(key)) => key,
        (PickerPurpose::SettingValue(key), _) => key,
        _ => return None,
    };
    let def = crate::session_rt::setting_by_key(key)?;
    Some((
        def.desc.to_string(),
        format!("app_settings.{}（{}）", def.key, def.scope.note()),
    ))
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
