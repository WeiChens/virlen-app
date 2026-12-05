//! `chat` 的纯渲染 —— `&UiState` → 一整帧（用 `TestBackend` 可断言，无需真终端）。
//!
//! 两种布局：
//! * **无会话首页**（`st.landing()`：transcript 全空）—— 字标 + 居中输入块 + 提示行 + 右下角版本号，
//!   没有 header / footer（见 `home.rs`）；
//! * **常规全屏**：
//!
//! ```text
//!  ▌ virlen  重构 tui 布局                  virlen-app · deepseek-chat · ctx 36%   ← header
//!                                                                                ← 空行
//!  ▌ 用户消息（左侧品牌竖条 + 略亮面板）                                          ← transcript
//!    助手正文（缩进 3 列，markdown-lite）
//!    ⠋ execute_command  cargo test               （工具行，图标列 2 列宽）
//!      ⎿ 88 passed · ok · 1.2k 字符              （工具结果）
//!                                                                                ← 空行
//!  ▌  输入内容…                                                                  ← 输入块
//!  ▌  virlen · deepseek-chat                       36% · 12.3k
//!  ╹▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀
//!  ⠋ 思考中 3.2s            Enter 发送 · / 命令 · PgUp/PgDn 翻页 · Ctrl+C 退出    ← footer
//! ```
//!
//! 三条 Windows conhost 的硬约定（真机踩过，改动前先看 `docs/agents/07-pitfalls-cli.md` §11.19–11.21）：
//! 1. **任何一行都不许碰屏幕最后 `RIGHT_MARGIN` 列**：写到最后一格会留下「待换行」，在屏底兑现时
//!    整屏上滚一行，而 ratatui 不知道；
//! 2. **整帧逐格重画**（`CellDiffOption::AlwaysUpdate`）：conhost 在「宽字符被窄字符替换」时不会清掉
//!    第 2 列，diff 会留下半个汉字；
//! 3. **歧义宽度字符**（`·` / `—` / `▀` …）在 CJK 字体下由终端按 2 列推进、ratatui 按 1 列。
//!    搁满宽度的行（header / 输入块元信息 / footer / 消息面板）里最多允许 **1 个**（就是左侧竖条
//!    `▌`），多出来的 1 列正好落在右边那 2 列保留区里；分隔符一律用 ASCII `|`。

pub(crate) mod completion;
pub(crate) mod dialog;
pub(crate) mod draw;
pub(crate) mod home;
pub(crate) mod markdown;
pub(crate) mod prompt;
pub(crate) mod rows;
pub(crate) mod text;

use crate::tui::state::UiState;
use crate::tui::theme::theme;
use ratatui::buffer::CellDiffOption;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::{Paragraph, Wrap};
use ratatui::Frame;

/// 画面右侧永远不画的列数（见文件头约定 #1）
pub(crate) const RIGHT_MARGIN: u16 = 2;
/// 太小就只画一行提示（用户拖窗口时会真的发生，不能 panic）
const MIN_WIDTH: u16 = 8;
const MIN_HEIGHT: u16 = 4;

/// 画一帧
pub(crate) fn render(f: &mut Frame, st: &mut UiState) {
    let outer = f.area();
    let area = Rect {
        width: outer.width.saturating_sub(RIGHT_MARGIN),
        ..outer
    };
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        // 极端尺寸：一行提示，别 panic、也别越界
        draw::fill_row(f.buffer_mut(), area.x, area.y, area.width, Style::default());
        draw::text_at(
            f.buffer_mut(),
            area.x,
            area.y,
            area.width,
            "窗口太小",
            Style::default().fg(theme().muted),
        );
        mark_full_repaint(f, outer, area.width);
        return;
    }

    // 无会话首页：整屏只有字标 + 居中输入块 + 提示行（见 `home.rs`）。
    // 交互 / 选择面板理论上不会在首页出现（要有一次回合才会有），但真出现了也不能让它隐形
    // —— 否则按键全被面板吃掉、界面却什么都没有，用户只能 Ctrl+C。
    if st.landing() {
        let cursor = home::render(f, st, area);
        let outcome = dialog::render(f, st, area);
        set_cursor(f, outcome, cursor);
        mark_full_repaint(f, outer, area.width);
        return;
    }

    let prompt_h = prompt::height(st, area.width).min(area.height.saturating_sub(3));
    let chunks = Layout::vertical([
        Constraint::Length(1),        // header
        Constraint::Length(1),        // 空行
        Constraint::Min(1),           // transcript
        Constraint::Length(prompt_h), // 输入块
        Constraint::Length(1),        // footer
    ])
    .split(area);

    // transcript 的可见行数决定 PgUp/PgDn 的步长（状态机不碰终端，由这里下发）
    st.set_view_rows(chunks[2].height);

    render_header(f, st, chunks[0]);
    render_transcript(f, st, chunks[2]);
    let cursor = prompt::render(f, st, chunks[3]);
    render_footer(f, st, chunks[4]);
    // 补全浮层：贴着输入块上沿往上长（只许落在消息区里）
    completion::render(f, st, chunks[3], chunks[2]);

    // 浮层最后画（盖在最上面）。授权 / 选择面板是**显式选择**，不显示文本光标（留光标会暗示
    // 「这里可以打字」—— 那正是旧实现「回车即放行」被误触的根源）；`user_choice` 的行输入要光标。
    let outcome = dialog::render(f, st, area);
    set_cursor(f, outcome, cursor);
    mark_full_repaint(f, outer, area.width);
}

/// 光标落点：浮层里的行输入 > 输入框；浮层开着且不收字符时**不显示**光标
fn set_cursor(f: &mut Frame, outcome: dialog::Outcome, prompt_cursor: Option<Position>) {
    match (outcome.cursor, outcome.open) {
        (Some(pos), _) => f.set_cursor_position(pos),
        (None, false) => {
            if let Some(pos) = prompt_cursor {
                f.set_cursor_position(pos);
            }
        }
        (None, true) => {}
    }
}

/// header：品牌 + 会话标题（左）／工作目录 · 模型 · 上下文占用（右）
fn render_header(f: &mut Frame, st: &UiState, area: Rect) {
    let t = theme();
    let title = {
        let title = st.status.title.trim();
        if title.is_empty() {
            "新会话".to_string()
        } else {
            // 标题过长时截断（右边还要放工作目录 / 模型 / 占用）
            text::truncate(title, usize::from(area.width.saturating_sub(20)))
        }
    };
    let left = vec![
        Span::styled(
            "▌ ",
            Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "virlen",
            Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("  {title}"), Style::default().fg(t.text)),
    ];
    let mut right: Vec<Span<'static>> = Vec::new();
    // ⚠️ 分隔符用 ASCII `|`：`·` / `—` 是「歧义宽度」字符，CJK 字体下终端按 2 列推进而 ratatui
    //    按 1 列 —— 这一行是**撑满宽度**的，算错就会写到右侧保留列（见文件头约定 #1）
    let ws = st.status.workspace_short();
    if !ws.is_empty() {
        right.push(Span::styled(ws, Style::default().fg(t.muted)));
    }
    if !st.status.model.is_empty() {
        if !right.is_empty() {
            right.push(Span::styled(" | ", t.faint_style()));
        }
        right.push(Span::styled(
            st.status.model.clone(),
            Style::default().fg(t.muted),
        ));
    }
    if let Some(pct) = st.status.context_percent() {
        if !right.is_empty() {
            right.push(Span::styled(" | ", t.faint_style()));
        }
        right.push(Span::styled(
            format!("ctx {pct}%"),
            Style::default().fg(t.faint),
        ));
    }
    let buf = f.buffer_mut();
    draw::fill_row(buf, area.x, area.y, area.width, Style::default());
    draw::spans_at(
        buf,
        area.x,
        area.y,
        area.width,
        &draw::justify(left, right, area.width),
    );
}

/// transcript：内容按滚动偏移贴底渲染
fn render_transcript(f: &mut Frame, st: &UiState, area: Rect) {
    let lines = rows::build(st, area.width);
    let mut para = Paragraph::new(lines).wrap(Wrap { trim: false });
    let total = para.line_count(area.width) as u16;
    let max_scroll = total.saturating_sub(area.height);
    let from_bottom = st.scroll().min(max_scroll);
    let offset = max_scroll.saturating_sub(from_bottom);
    para = para.scroll((offset, 0));
    f.render_widget(&para, area);
}

/// footer：左边状态（spinner + 已用时），右边键位提示
fn render_footer(f: &mut Frame, st: &UiState, area: Rect) {
    let t = theme();
    let mut left: Vec<Span<'static>> = Vec::new();
    if st.busy() {
        let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧"][(st.frame() as usize) % 8];
        left.push(Span::styled(
            format!(" {spinner} "),
            Style::default().fg(t.accent),
        ));
        let what = if st.compressing() {
            "正在压缩上下文".to_string()
        } else {
            match st.elapsed_ms() {
                Some(ms) => format!("思考中 {:.1}s", ms as f64 / 1000.0),
                None => "思考中".to_string(),
            }
        };
        left.push(Span::styled(what, Style::default().fg(t.text)));
    } else {
        left.push(Span::styled(" 就绪", Style::default().fg(t.faint)));
    }
    // 排队中的提问（回合进行中按的回车不会丢）—— 用警告色：用户需要知道“还有几句没发”
    if st.queued_len() > 0 {
        left.push(Span::styled(
            format!(" | 队列 {}", st.queued_len()),
            Style::default().fg(t.warning),
        ));
    }

    let mut right: Vec<Span<'static>> = Vec::new();
    if !st.following() {
        right.push(Span::styled(
            format!("↑ {} 行 | Esc 回到底部", st.scroll()),
            Style::default().fg(t.warning),
        ));
    } else if st.running() {
        right.push(Span::styled("Esc 取消", t.dim()));
        right.push(Span::styled(" | ", t.faint_style()));
        right.push(Span::styled("/ 命令 | Ctrl+C 退出", t.faint_style()));
    } else if st.busy() {
        right.push(Span::styled("请稍候 | Ctrl+C 退出", t.faint_style()));
    } else {
        right.push(Span::styled(
            "Enter 发送 | / 命令 | PgUp/PgDn 翻页 | Ctrl+C 退出",
            t.faint_style(),
        ));
    }

    let buf = f.buffer_mut();
    draw::fill_row(buf, area.x, area.y, area.width, Style::default());
    draw::spans_at(
        buf,
        area.x,
        area.y,
        area.width,
        &draw::justify(left, right, area.width),
    );
}

/// 整帧标 `AlwaysUpdate`（见文件头约定 #2）：只标内容宽度内，右侧保留列一个格子都不碰
fn mark_full_repaint(f: &mut Frame, outer: Rect, keep: u16) {
    let row_w = usize::from(outer.width);
    let keep = usize::from(keep);
    if row_w == 0 {
        return;
    }
    for (i, cell) in f.buffer_mut().content.iter_mut().enumerate() {
        if keep == 0 || i % row_w < keep {
            cell.set_diff_option(CellDiffOption::AlwaysUpdate);
        }
    }
}

#[cfg(test)]
mod tests;
