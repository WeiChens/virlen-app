//! 无会话首页（对齐 opencode 的 home 路由）：字标 + 居中输入块 + 提示行 + 右下角版本号。
//!
//! ```text
//!              _          _    ___   _ __
//!    __   __ (_)  _ __  | |  / _ \ | '_ \      ← 字标（左暗右亮）
//!    \ \ / / | | | '__| | | |  __/ | | | |
//!     \ V /  |_| | |    |_|  \___| |_| |_|
//!
//!               ▌  问点什么...
//!               ▌  virlen | deepseek-chat
//!       E:/code/virlen/virlen-app        Tab 补全 | / 命令 | Ctrl+C 退出   ← 提示行
//!                                                              0.1.x    ← 右下角
//! ```
//!
//! 只在 `st.landing()`（transcript 全空）时出现：第一句话 / 第一条提示一进来就换回常规布局
//! （header + 消息区 + 底部输入块）。所以这里没有 header / footer —— 身份信息（模型 / 工作目录）
//! 由输入块的元信息行与提示行承担。
//!
//! ⚠️ 字标是**纯 ASCII**。`█ ▀ ▄` 那套方块字更接近 opencode，但它们全属**歧义宽度**字符
//! （CJK 字体下终端按 2 列推进、ratatui 按 1 列）—— 一屏几百个，整幅字标会被推成两倍宽并越界
//! （见 `view/mod.rs` 约定 #3）。

use crate::tui::state::UiState;
use crate::tui::theme::theme;
use crate::tui::view::completion;
use crate::tui::view::draw::{disp_width, justify, spans_at, text_at};
use crate::tui::view::{prompt, text};
use ratatui::layout::{Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use ratatui::Frame;

/// 输入块最宽多少列（再宽读起来就累了；opencode 也是 75 上下）
const BLOCK_MAX_W: u16 = 76;
/// 字标的行数、宽度、左右分界列（分界前压暗、分界后用品牌色）
const WORDMARK: [&str; 4] = [
    r"         _          _    ___   _ __  ",
    r"__   __ (_)  _ __  | |  / _ \ | '_ \ ",
    r"\ \ / / | | | '__| | | |  __/ | | | |",
    r" \ V /  |_| | |    |_|  \___| |_| |_|",
];
const LOGO_SPLIT: usize = 18;
const LOGO_W: u16 = 37;
/// 低于这个尺寸就不画字标（先保住输入块与提示行 —— 它们是能用的东西）
const LOGO_MIN_WIDTH: u16 = LOGO_W + 10;
const LOGO_MIN_HEIGHT: u16 = 16;

/// 画首页；返回输入框里的光标位置
///
/// 与常规布局共用 `prompt::render`，所以首页的模型名同样可点（→ `/model`）。
pub(crate) fn render(f: &mut Frame, st: &mut UiState, area: Rect) -> Option<Position> {
    let t = theme();
    let block_w = area.width.clamp(1, BLOCK_MAX_W);
    let block_x = area.x + area.width.saturating_sub(block_w) / 2;
    let prompt_h = prompt::height(st, block_w).min(area.height);
    let show_logo = area.width >= LOGO_MIN_WIDTH && area.height >= LOGO_MIN_HEIGHT;
    let logo_h = if show_logo {
        WORDMARK.len() as u16 + 1
    } else {
        0
    };
    // 整组（字标 + 输入块 + 提示行）垂直居中：上下的空白由终端高度决定，不写死
    let group_h = logo_h + prompt_h + 1;
    let mut y = area.y + area.height.saturating_sub(group_h) / 2;

    if show_logo {
        let x = area.x + area.width.saturating_sub(LOGO_W) / 2;
        for (i, row) in WORDMARK.iter().enumerate() {
            let (left, right) = split_mark(row);
            let spans = [
                Span::styled(left.to_string(), Style::default().fg(t.muted)),
                Span::raw(" "),
                Span::styled(
                    right.to_string(),
                    Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
                ),
            ];
            spans_at(f.buffer_mut(), x, y + i as u16, LOGO_W, &spans);
        }
        y += logo_h;
    }

    let block = Rect {
        x: block_x,
        y,
        width: block_w,
        height: prompt_h,
    };
    let cursor = prompt::render(f, st, block);

    // 提示行：左 = 工作目录（全路径，与 opencode 一致），右 = 键位
    let hints_y = y + prompt_h;
    if hints_y < area.bottom() {
        spans_at(
            f.buffer_mut(),
            block_x,
            hints_y,
            block_w,
            &justify(workspace_span(st, block_w), hint_spans(block_w), block_w),
        );
    }
    // 版本号：右下角（与提示行同一行时让位，别挤成一团）
    let version_y = area.y + area.height.saturating_sub(1);
    if version_y > hints_y {
        let v = env!("CARGO_PKG_VERSION");
        let w = disp_width(v);
        text_at(
            f.buffer_mut(),
            area.right().saturating_sub(w),
            version_y,
            w,
            v,
            t.faint_style(),
        );
    }

    // 补全浮层最后画（贴在输入块上沿，只许落在字标 / 空白那一块里）
    // 用去掉外边距后的块矩形：浮层与输入块的竖条对齐
    let above = Rect {
        height: block.y.saturating_sub(area.y),
        ..area
    };
    completion::render(f, st, prompt::block_rect(block), above);
    cursor
}

/// 字标一行 → (左段, 右段)。用 `get` 而不是切片：尺寸表写错时宁可少画一段，也不能 panic。
fn split_mark(row: &str) -> (&str, &str) {
    match row.get(..LOGO_SPLIT) {
        Some(left) => (left, row.get(LOGO_SPLIT + 1..).unwrap_or("")),
        None => (row, ""),
    }
}

/// 工作目录（没设置就空着 —— 首页不该出现 `-` 这种占位符）
fn workspace_span(st: &UiState, width: u16) -> Vec<Span<'static>> {
    let ws = st.status.workspace.trim();
    if ws.is_empty() {
        return Vec::new();
    }
    // 右边还要放键位提示，左边最多占一半
    let budget = usize::from(width / 2).max(8);
    vec![Span::styled(
        text::truncate(ws, budget),
        Style::default().fg(theme().muted),
    )]
}

/// 键位提示（宽度不够就只留最要紧的几条 —— `justify` 挤不下会整块丢掉右边）
///
/// 「Enter 发送」不在这里：提交键是人人皆知的常识，占着一条提示位不如留给「Tab 补全 / `/` 命令」
/// 这种真需要看一眼的东西（footer 同一口径）。
fn hint_spans(width: u16) -> Vec<Span<'static>> {
    let t = theme();
    let full = "Tab 补全 | / 命令 | Ctrl+C 退出";
    let short = "Ctrl+C 退出";
    let hint = if width >= 44 { full } else { short };
    vec![Span::styled(hint, t.faint_style())]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 字标必须纯 ASCII、每行等宽、分界处正好是空格 —— 三条任一破了都会在真终端里错位
    #[test]
    fn wordmark_is_ascii_aligned_and_split_on_a_space() {
        for (i, row) in WORDMARK.iter().enumerate() {
            assert!(row.is_ascii(), "第 {i} 行不是纯 ASCII: {row:?}");
            assert_eq!(
                disp_width(row),
                LOGO_W,
                "第 {i} 行宽度不是 {LOGO_W}: {row:?}"
            );
            assert_eq!(
                row.chars().nth(LOGO_SPLIT),
                Some(' '),
                "第 {i} 行的分界列（{LOGO_SPLIT}）不是空格"
            );
        }
    }

    /// 分界列写错也不许 panic（尺寸表是常量，写错了要降级不是崩）
    #[test]
    fn split_mark_never_panics() {
        assert_eq!(split_mark(""), ("", ""));
        assert_eq!(split_mark("abc"), ("abc", ""));
        assert_eq!(split_mark("0123456789"), ("0123456789", ""));
    }

    /// 提示行按宽度分档（右边放不下就只留最要紧的）
    #[test]
    fn hints_shrink_with_the_width() {
        let wide: String = hint_spans(80)
            .iter()
            .map(|s| s.content.to_string())
            .collect();
        let narrow: String = hint_spans(30)
            .iter()
            .map(|s| s.content.to_string())
            .collect();
        assert!(wide.contains("Tab 补全"), "{wide}");
        assert!(wide.contains("/ 命令"), "{wide}");
        assert!(!narrow.contains("Tab 补全"), "{narrow}");
        assert!(narrow.contains("Ctrl+C 退出"), "{narrow}");
        // 「Enter 发送」是常识，两档都不再占位置
        assert!(!wide.contains("Enter 发送"), "{wide}");
    }
}
