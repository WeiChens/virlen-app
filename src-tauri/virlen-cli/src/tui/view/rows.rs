//! transcript → 带样式的行（渲染层「内容 → 外观」的全部规则都在这里）。
//!
//! 形态（对齐 opencode）：
//! * **用户消息**：左侧品牌竖条 + 略亮面板底色，上下各一行内边距（没有 `>` 前缀）；
//! * **助手正文**：缩进 3 列的 markdown-lite（见 `markdown.rs`）；
//! * **工具行**：缩进 3 列，2 列图标位（`⠋` 运行中 / `✓` 成功 / `✗` 失败），工具名亮、入参暗；
//! * **工具结果**：缩进 5 列的 `⎿ 预览 · ok · 12 字符`；
//! * **提示 / 错误**：缩进 3 列的暗色 / 红色单行；
//!
//! 历史消息没有单独的样式：它走的就是上表那几种 kind（`history.rs::history_lines` 按角色映射），
//! 于是「打开旧会话」与「刚刚说过的话」长得一样 —— 这正是用户要的。
//!
//! ⚠️ 一条 `OutLine` 的正文里可以带 `\n`（工具输出、`/help` 这种多行提示）：必须**自己按 `\n` 切开**
//! 一 visual 行一行 `Line` —— `Paragraph` 不会替你切 span 里的换行符，整段会被挤成一行。

use crate::tui::state::{LineKind, UiState};
use crate::tui::theme::{theme, Theme};
use crate::tui::view::markdown;
use crate::tui::view::text;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

/// 正文 / 工具行的缩进（列）
pub(crate) const INDENT: usize = 3;
/// 工具实时输出在屏幕上保留几行尾部
const TAIL_ROWS: usize = 4;
/// 用户消息块的左侧竖条（`▌` 是半格实心块 —— 一个显示列）
const BAR: &str = "▌";
/// 工具结果的引导符
const RESULT_GLYPH: &str = "⎿ ";

/// 面板底色 + 前景色（`mono` 主题下只有前景）
fn pane(t: &Theme, fg: Color) -> Style {
    let s = Style::default().fg(fg);
    if t.fills {
        s.bg(t.raised)
    } else {
        s
    }
}

/// 构建整段 transcript 的行
///
/// 返回的是**逻辑行**（未折行）：长段落/工具行交给 `Paragraph` 的 `Wrap` 折。
/// 调用方不要每帧重建 —— 整段重排（markdown 重新解析 + 折行）是「滚动卡顿」的真因，
/// 缓存与失效口径见 [`crate::tui::state::RowsCache`]。
///
/// 顶部「还有更早的历史」提示也在这里拼（它是 transcript 的第一行）：放在最后 `insert(0, …)`
/// 就不会多出一个空行（下面「用户消息前插空行」的规则只看正文）。
pub(crate) fn build(st: &UiState, width: u16) -> Vec<Line<'static>> {
    let mut out = body(st, width);
    if st.history_more() {
        out.insert(0, history_hint(st));
    }
    out
}

/// transcript 顶部那行「还有更早的历史」提示
///
/// 省略号用 ASCII（`…` 是歧义宽度字符），缩进与正文/工具行对齐。
fn history_hint(st: &UiState) -> Line<'static> {
    let t = theme();
    let what = if st.history_loading() {
        "... 正在加载更早的消息"
    } else {
        "... 上滚加载更早的消息"
    };
    Line::from(vec![
        Span::raw(" ".repeat(INDENT)),
        Span::styled(what.to_string(), t.faint_style()),
    ])
}

/// 每行折行后占**几个视觉行** —— 前缀和表（渲染只画可见切片，不靠全量 `line_count` 找位置）
///
/// 返回 `prefix`：`prefix[i]` = 前 i 个逻辑行折行合计（`len == lines.len() + 1`），
/// 于是「第 N 个视觉行落在哪个逻辑行」是一次二分（见 [`crate::tui::state::RowsCache::slice`]）。
///
/// 口径与 `Paragraph` 自己的 `line_count` **完全一致**（同一个 `WordWrapper`）：自己数一遍很容易
/// 在宽字符/长单词处差一行，差一行的后果是滚动位置整体偏一行（且只在特定内容下出现）。
pub(crate) fn measure(lines: &[Line<'static>], width: u16) -> Vec<u32> {
    let mut prefix = Vec::with_capacity(lines.len() + 1);
    let mut sum = 0u32;
    prefix.push(0);
    for line in lines {
        sum = sum.saturating_add(u32::from(line_height(line, width)));
        prefix.push(sum);
    }
    prefix
}

/// 单个逻辑行折行后的视觉行数（`Paragraph` 自己的口径；至少 1）
fn line_height(line: &Line<'static>, width: u16) -> u16 {
    if width == 0 {
        return 1;
    }
    let para = Paragraph::new(line.clone()).wrap(Wrap { trim: false });
    u16::try_from(para.line_count(width)).unwrap_or(u16::MAX).max(1)
}

/// transcript 的正文行（不含顶部提示）
fn body(st: &UiState, width: u16) -> Vec<Line<'static>> {
    let t = theme();
    let mut out: Vec<Line<'static>> = Vec::new();
    for line in st.transcript() {
        match line.kind {
            LineKind::User => {
                if !out.is_empty() {
                    out.push(Line::from(""));
                }
                out.extend(user_block(&line.text, width, t));
                out.push(Line::from(""));
            }
            LineKind::Assistant => {
                if has_content(out.last()) {
                    out.push(Line::from(""));
                }
                out.extend(markdown::render(&line.text, width, INDENT));
            }
            kind @ (LineKind::Tool | LineKind::ToolOk | LineKind::ToolFail) => {
                for part in line.text.split('\n') {
                    out.push(tool_row(kind, part, &line.detail, st.frame(), t));
                }
            }
            LineKind::ToolOutput => {
                for part in line.text.split('\n') {
                    out.push(result_row(part, &line.detail, t));
                }
            }
            LineKind::Notice => {
                for part in line.text.split('\n') {
                    out.push(plain_row(part, INDENT, t.dim()));
                }
            }
            LineKind::Error => {
                for part in line.text.split('\n') {
                    out.push(plain_row(part, INDENT, t.error_style()));
                }
            }
        }
    }
    // 运行中的工具实时输出（只留尾部几行：长命令的输出可以无限长）
    let tail: Vec<&str> = st.tool_tail().lines().collect();
    for l in tail.iter().rev().take(TAIL_ROWS).rev() {
        out.push(Line::from(vec![
            Span::raw(" ".repeat(INDENT + 2)),
            Span::styled("│ ", t.faint_style()),
            Span::styled((*l).to_string(), t.faint_style()),
        ]));
    }
    out
}

/// 最后一行是否还有可见内容（用来决定要不要补空行）
fn has_content(line: Option<&Line<'_>>) -> bool {
    line.is_some_and(|l| l.spans.iter().any(|s| !s.content.trim().is_empty()))
}

/// 用户消息块
fn user_block(body: &str, width: u16, t: &Theme) -> Vec<Line<'static>> {
    let inner = usize::from(width.saturating_sub(1 + 2)); // 竖条 1 列 + 左右各 1 列内边距
    let mut out = Vec::new();
    out.push(pane_filler(width, t));
    for row in text::wrap(body, inner) {
        let pad = inner.saturating_sub(text::width(&row));
        out.push(Line::from(vec![
            Span::styled(BAR, t.bar()),
            Span::styled(format!("  {row}{}", " ".repeat(pad)), pane(t, t.text)),
        ]));
    }
    out.push(pane_filler(width, t));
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

/// 工具行
fn tool_row(kind: LineKind, name: &str, detail: &str, frame: u64, t: &Theme) -> Line<'static> {
    // 运行中：转起来（帧号由 `tick` 推进，`app` 按 100ms 节流重绘）；其余用状态图标（宽度固定 2 列）
    let (icon, color) = match kind {
        LineKind::Tool => (
            format!(
                "{} ",
                ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧"][(frame as usize) % 8]
            ),
            t.accent,
        ),
        LineKind::ToolOk => (kind.tool_icon().unwrap_or("✓ ").to_string(), t.success),
        _ => (kind.tool_icon().unwrap_or("✗ ").to_string(), t.error),
    };
    let mut spans = vec![
        Span::raw(" ".repeat(INDENT)),
        Span::styled(icon, Style::default().fg(color)),
        Span::styled(name.to_string(), Style::default().fg(t.text)),
    ];
    if !detail.is_empty() {
        spans.push(Span::raw("  "));
        spans.push(Span::styled(detail.to_string(), t.faint_style()));
    }
    Line::from(spans)
}

/// 工具结果行：`⎿ 预览 · ok · 12 字符`
fn result_row(text_body: &str, detail: &str, t: &Theme) -> Line<'static> {
    let mut spans = vec![
        Span::raw(" ".repeat(INDENT + 2)),
        Span::styled(RESULT_GLYPH, t.faint_style()),
    ];
    if !text_body.is_empty() {
        spans.push(Span::styled(text_body.to_string(), t.dim()));
    }
    if !detail.is_empty() {
        if !text_body.is_empty() {
            spans.push(Span::raw(" "));
        }
        spans.push(Span::styled(format!("· {detail}"), t.faint_style()));
    }
    Line::from(spans)
}

/// 缩进的单行
fn plain_row(body: &str, indent: usize, style: Style) -> Line<'static> {
    Line::from(vec![
        Span::raw(" ".repeat(indent)),
        Span::styled(body.to_string(), style),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::state::UiEvent;
    use crate::tui::view::draw::disp_width;

    fn rows_of(st: &UiState, width: u16) -> Vec<String> {
        build(st, width)
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.to_string())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn user_block_is_a_panel_with_a_bar() {
        let t = theme();
        let rows: Vec<String> = user_block("你好\n第二行", 30, t)
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|s| s.content.to_string())
                    .collect::<String>()
            })
            .collect();
        // 上内边距 + 2 行正文 + 下内边距
        assert_eq!(rows.len(), 4, "{rows:?}");
        assert!(rows[1].starts_with("▌  你好"), "{rows:?}");
        assert!(rows[2].starts_with("▌  第二行"), "{rows:?}");
        for r in &rows {
            assert_eq!(disp_width(r), 30, "面板每行都要涂满: {r:?}");
        }
    }

    /// 高度表必须与 `Paragraph` 自己的折行口径**一模一样**
    ///
    /// 差一行的后果不是「少画一行」：`max_scroll` 也跟着差一行，于是滑到顶时第一行被切掉
    /// （或底部永远差一行空白），而且只在特定宽度/内容下重现。
    #[test]
    fn measured_heights_match_paragraph_wrapping() {
        let mut st = UiState::new();
        // 三种难缠内容都要进来：长中文段落（按显示宽度折）、超长英文单词（只能硬切）、
        // 代码块（每行都涂满宽度）
        st.apply(UiEvent::Notice(
            "这是一段很长的中文段落，用来把它折成好几行，看看宽度算得对不对。\n\
             supercalifragilisticexpialidocious-with-a-very-long-tail\n\
             ```rust\nlet a = 1;\n```"
                .into(),
        ));
        for width in [24u16, 40, 80] {
            let lines = build(&st, width);
            let prefix = measure(&lines, width);
            let expected = Paragraph::new(lines)
                .wrap(Wrap { trim: false })
                .line_count(width);
            assert_eq!(
                *prefix.last().unwrap() as usize,
                expected,
                "宽度 {width} 下的总行数对不上"
            );
        }
    }

    #[test]
    fn tool_rows_carry_an_icon_column() {
        let mut st = UiState::new();
        st.apply(UiEvent::ToolStart {
            id: "t1".into(),
            name: "execute_command".into(),
            detail: "cargo test".into(),
        });
        st.apply(UiEvent::ToolDone {
            ok: true,
            chars: 1200,
            preview: "88 passed".into(),
        });
        let rows = rows_of(&st, 60);
        assert!(rows[0].starts_with("   ✓ execute_command"), "{rows:?}");
        assert!(rows[0].contains("cargo test"), "{rows:?}");
        assert!(rows[1].contains("⎿ 88 passed"), "{rows:?}");
        assert!(rows[1].contains("ok · 1.2k 字符"), "{rows:?}");
    }

    #[test]
    fn failed_tool_gets_a_cross() {
        let mut st = UiState::new();
        st.apply(UiEvent::ToolStart {
            id: "t1".into(),
            name: "read_file".into(),
            detail: "a.rs".into(),
        });
        st.apply(UiEvent::ToolDone {
            ok: false,
            chars: 3,
            preview: "err".into(),
        });
        let rows = rows_of(&st, 60);
        assert!(rows[0].starts_with("   ✗ read_file"), "{rows:?}");
    }

    /// 一条提示里的 `\n` 必须是**多行**（`Paragraph` 不会切 span 里的换行符）
    #[test]
    fn embedded_newlines_become_separate_rows() {
        let mut st = UiState::new();
        st.apply(UiEvent::Notice("第一行\n第二行\n第三行".into()));
        let rows = rows_of(&st, 40);
        assert_eq!(rows, vec!["   第一行", "   第二行", "   第三行"]);
    }

    #[test]
    fn notices_and_errors_are_indented_single_lines() {
        let mut st = UiState::new();
        st.apply(UiEvent::Notice("提示".into()));
        st.apply(UiEvent::Error("炸了".into()));
        let rows = rows_of(&st, 40);
        assert_eq!(rows[0], "   提示");
        assert_eq!(rows[1], "   炸了");
    }

    /// 实时输出只保留尾部若干行，且不会把整屏顶满
    #[test]
    fn live_tool_tail_keeps_only_the_last_rows() {
        let mut st = UiState::new();
        st.apply(UiEvent::ToolStart {
            id: "t1".into(),
            name: "execute_command".into(),
            detail: "make".into(),
        });
        for i in 1..=9 {
            st.apply(UiEvent::ToolOutput {
                chunk: format!("line {i}\n"),
            });
        }
        let rows = rows_of(&st, 40);
        let tail: Vec<&String> = rows.iter().filter(|r| r.contains("line ")).collect();
        assert_eq!(tail.len(), TAIL_ROWS, "{rows:?}");
        assert!(rows.last().unwrap().contains("line 9"), "{rows:?}");
        assert!(!rows.iter().any(|r| r.contains("line 1\n")), "{rows:?}");
    }
}
