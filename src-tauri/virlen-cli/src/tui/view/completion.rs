//! 输入框上方的补全浮层（对齐 opencode 的 autocomplete 弹层形态）。
//!
//! ```text
//!   ▌  /compress  压缩上下文（ai 摘要 / raw 正文压缩）   ← 命令：两列（命令名 + 说明）
//!   ▌  /exit      退出会话
//! ```
//!
//! ```text
//!   ▌  @src-tauri/virlen-cli/src/tui/app.rs                 ← 文件：单列（路径本身就够长）
//!   ▌  @src-tauri/virlen-cli/src/tui/view/mod.rs
//! ```
//!
//! 位置：**贴着输入块上沿往上长**（落在消息区的底部），左边界与输入块的品牌竖条对齐 ——
//! 视觉上像输入块「长出来」的一层。上方空间不够就少画几项（绝不越界、绝不盖掉 header）。
//!
//! 为什么**不画边框**：圆角 / 直边框用的 `─ │ ╭ ╮` 全是**歧义宽度**字符（CJK 字体下终端按 2 列推进、
//! ratatui 按 1 列），一行几十个会把整行推过右边界（`view/mod.rs` 约定 #3）。这里用
//! 「整片面板底色 + 高亮行」代替边框 —— 每一行只有左侧那一个 `▌` 是歧义宽度字符，与输入块同一条约定。

use crate::tui::state::{CompletionItem, UiState};
use crate::tui::theme::theme;
use crate::tui::view::draw::{fill_row, text_at};
use crate::tui::view::text;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::Frame;

/// 最多画几项（再多也看不过来）
///
/// ⚠️ 必须 ≥ `commands::COMPLETIONS.len()`：菜单里少一条命令，用户就以为那条命令没了
/// （没有“列表还能滚”的视觉提示）。`view/tests.rs::command_menu_fits_every_command` 钉住了这条。
/// 实际能画几行还受「输入块上方剩余高度」限制（矮终端下窗口跟着高亮项走）。
pub(crate) const MAX_ROWS: u16 = 26;
/// 最窄多少列才值得画（再窄连命令名都放不下）
const MIN_WIDTH: u16 = 20;
/// 最宽多少列（说明再长也不把浮层拉满整屏）
const MAX_WIDTH: u16 = 72;
/// 高亮行的左侧竖条
const BAR: &str = "▌";
/// 竖条与命令名之间的留白（= 输入块的左内边距，命令名才能与输入的文字对齐）
const PAD: u16 = 2;

/// 画补全浮层。
///
/// * `block` —— 输入块占的矩形（浮层与它左右对齐、贴在它上沿）；
/// * `above` —— 输入块上方的可用区域（消息区 / 首页的空白），浮层只许长在这里面。
pub(crate) fn render(f: &mut Frame, st: &UiState, block: Rect, above: Rect) {
    let items = st.completion_items();
    if items.is_empty() || above.height == 0 || block.width == 0 {
        return;
    }
    let t = theme();
    // 命令名 / 文件路径按最长的一条对齐，说明从同一列开始（扫起来是一列，不是锯齿）
    let labels: Vec<String> = items.iter().map(|i| i.insert_text()).collect();
    let descs: Vec<&'static str> = items
        .iter()
        .map(|i| match i {
            CompletionItem::Command(c) => c.desc,
            CompletionItem::File(_) => "",
        })
        .collect();
    let desc_w = descs.iter().map(|d| text::width(d)).max().unwrap_or(0) as u16;
    let label_w = labels.iter().map(|l| text::width(l)).max().unwrap_or(1) as u16;
    let label_w = label_w.min(MAX_WIDTH.saturating_sub(1 + PAD + 2));
    let need = if desc_w == 0 {
        1 + PAD + label_w + 1
    } else {
        1 + PAD + label_w + 2 + desc_w + 1
    };
    let width = need.min(MAX_WIDTH).min(block.width);
    if width < MIN_WIDTH {
        return;
    }
    let total = items.len();
    let rows = (total as u16).min(MAX_ROWS).min(above.height);
    let selected = st.completion_index(total);
    // 窗口跟着高亮项滚：上方只剩两三行时（消息区被顶满），↓ 到底也得看得见高亮
    let start = if total > usize::from(rows) {
        selected.saturating_sub(usize::from(rows).saturating_sub(1))
    } else {
        0
    };
    // 贴着输入块上沿往上长
    let top = above
        .y
        .saturating_add(above.height.saturating_sub(rows))
        .min(above.bottom().saturating_sub(rows));

    let x = block.x;
    let x_label = x + 1 + PAD;
    let x_desc = x_label + label_w + 2;
    let w_desc = width.saturating_sub(x_desc.saturating_sub(x));

    let buf = f.buffer_mut();
    for (i, item) in items.iter().skip(start).take(usize::from(rows)).enumerate() {
        let idx = start + i;
        let y = top + i as u16;
        let on = idx == selected;
        // 高亮项：整行亮底（`mono` 主题没有底色 → 反显）；其余行与输入块同底色
        let row = match (on, t.fills) {
            (true, true) => Style::default().fg(t.text).bg(t.accent_dim),
            (true, false) => Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD),
            (false, _) => t.panel(),
        };
        fill_row(buf, x, y, width, row);
        // 左侧竖条：高亮时用亮色（底已经是 accent_dim，再用 accent 会糊）
        text_at(
            buf,
            x,
            y,
            1,
            BAR,
            Style::default().fg(if on { t.text } else { t.accent_dim }),
        );
        // 命令名 / 文件路径：高亮项加粗
        let label_style = if on {
            Style::default().fg(t.text).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(t.muted)
        };
        // 长路径从**左边**截（尾部才是文件名）；命令名很短，照旧右边截
        let label = match item {
            CompletionItem::Command(_) => text::truncate(&labels[idx], usize::from(label_w)),
            CompletionItem::File(_) => text::truncate_left(&labels[idx], usize::from(label_w)),
        };
        text_at(buf, x_label, y, label_w, &label, label_style);
        // 说明：压暗一档（高亮项跟着提亮，否则在 accent_dim 底上读不清）
        if w_desc > 0 && !descs[idx].is_empty() {
            let desc_style = if on {
                Style::default().fg(t.text)
            } else {
                Style::default().fg(t.faint)
            };
            let desc = text::truncate(descs[idx], usize::from(w_desc));
            text_at(buf, x_desc, y, w_desc, &desc, desc_style);
        }
    }
}
