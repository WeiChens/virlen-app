//! transcript → 带样式的行（渲染层「内容 → 外观」的全部规则都在这里）。
//!
//! 形态（对齐 opencode）：
//! * **用户消息**：左侧品牌竖条 + 略亮面板底色，上下各一行内边距（没有 `>` 前缀）；
//! * **助手正文**：缩进 3 列的 markdown-lite（见 `markdown.rs`）；
//! * **工具行**：缩进 3 列，2 列图标位（`⠋` 运行中 / `✓` 成功 / `✗` 失败），工具名亮、入参暗；
//! * **工具结果**：缩进 5 列的 `⎿ 预览 · ok · 12 字符`；
//! * **提示 / 错误**：缩进 3 列的暗色 / 红色单行；
//! * **历史预览**：暗色，`[你]` / `[AI]` / `[工具]` 前缀单独上色。
//!
//! ⚠️ 一条 `OutLine` 的正文里可以带 `\n`（工具输出、`/help` 这种多行提示）：必须**自己按 `\n` 切开**
//! 一 visual 行一行 `Line` —— `Paragraph` 不会替你切 span 里的换行符，整段会被挤成一行。

use crate::tui::state::{LineKind, UiState};
use crate::tui::theme::{theme, Theme};
use crate::tui::view::markdown;
use crate::tui::view::text;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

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
pub(crate) fn build(st: &UiState, width: u16) -> Vec<Line<'static>> {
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
            LineKind::History => {
                for part in line.text.split('\n') {
                    out.push(history_row(part, t));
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

/// 历史预览行：`[你] 内容` —— 前缀按角色上色，正文压暗（一眼看出「这是回看」）
fn history_row(body: &str, t: &Theme) -> Line<'static> {
    let mut spans = vec![Span::raw(" ".repeat(INDENT))];
    if let Some(rest) = body.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            let label = &rest[..end];
            let rest = rest[end + 1..].trim_start();
            let color = match label {
                "你" => t.accent_dim,
                "AI" => t.muted,
                _ => t.faint,
            };
            spans.push(Span::styled(
                format!("[{label}]"),
                Style::default().fg(color),
            ));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(rest.to_string(), t.dim()));
            return Line::from(spans);
        }
    }
    spans.push(Span::styled(body.to_string(), t.dim()));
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
    use crate::tui::state::{OutLine, UiEvent};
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

    #[test]
    fn history_labels_keep_their_role() {
        let mut st = UiState::new();
        st.apply(UiEvent::History(vec![OutLine::new(
            LineKind::User,
            "[你] 你好",
        )]));
        let rows = rows_of(&st, 40);
        assert_eq!(rows[0], "   [你] 你好");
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
