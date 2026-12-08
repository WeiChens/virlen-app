//! 工具块：摘要行（图标 + 工具名 + 入参）、结果行（`⎿ 预览 · ok · 12 字符`）、
//! 展开态（有差异块就画 diff，否则画结果全文）、运行中工具的实时输出尾部。
//!
//! 为什么单独一层：加了 `edit_file` 差异与 `Ctrl+O` 展开之后，工具相关的行规则本来就比其它 kind
//! 多一倍；挤在 `rows.rs` 的 `match` 里，编排层（空行 / 行首表 / 命中底色）会被样式细节淹没。
//!
//! ⚠️ 这里只产出 `Line`，不决定「能不能点 / 下标是几」：那些由 `rows.rs` 按 `line.has_body()` 判定。

use crate::tui::state::{LineKind, OutLine, BODY_MAX_CHARS};
use crate::tui::theme::Theme;
use crate::tui::view::diff as diff_view;
use crate::tui::view::plain_block::plain_row;
use crate::tui::view::{INDENT, INDENT_BODY};
use ratatui::style::Style;
use ratatui::text::{Line, Span};

/// 工具实时输出在屏幕上保留几行尾部
const TAIL_ROWS: usize = 4;
/// 展开后最多画几行正文
///
/// 一个 `execute_command` 可以是几 MB：全画出来会把消息区顶到无法翻阅（而且没人真会一屏一屏看完），
/// 所以展开只看前 N 行，剩下给一句「共 N 行」。
const BODY_ROWS: usize = 20;
/// 折叠态的展开提示（只挂在真的能展开的那一行）
const HINT_EXPAND: &str = "… (Ctrl+O 展开)";
/// 展开态正文末尾的说明
const HINT_COLLAPSE: &str = "（Ctrl+O 收起）";
/// 工具结果的引导符
const RESULT_GLYPH: &str = "⎿ ";

/// 一条工具行（`Tool` / `ToolOk` / `ToolFail` / `ToolOutput`）要画的全部行
pub(crate) fn render(line: &OutLine, kind: LineKind, frame: u64, t: &Theme) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    match kind {
        LineKind::Tool | LineKind::ToolOk | LineKind::ToolFail => {
            for part in line.text.split('\n') {
                out.push(summary_row(kind, part, &line.detail, frame, t));
            }
        }
        LineKind::ToolOutput => {
            let expandable = line.has_body();
            let hint = (expandable && line.collapsed).then_some(HINT_EXPAND);
            for part in line.text.split('\n') {
                out.push(result_row(part, &line.detail, hint, t));
            }
            if expandable && !line.collapsed {
                out.extend(expanded_section(line, t));
            }
        }
        _ => {}
    }
    out
}

/// 运行中工具的实时输出尾部（只留最后几行：长命令的输出可以无限长）
pub(crate) fn tail(chunk: &str, t: &Theme) -> Vec<Line<'static>> {
    let rows: Vec<&str> = chunk.lines().collect();
    rows.iter()
        .rev()
        .take(TAIL_ROWS)
        .rev()
        .map(|l| {
            Line::from(vec![
                Span::raw(" ".repeat(INDENT_BODY)),
                Span::styled("│ ", t.faint_style()),
                Span::styled((*l).to_string(), t.faint_style()),
            ])
        })
        .collect()
}

/// 展开态的内容：有差异块就画 diff（`edit_file` 到底改了什么），否则画结果全文
fn expanded_section(line: &OutLine, t: &Theme) -> Vec<Line<'static>> {
    if line.blocks.is_empty() {
        return expanded_body(line, t);
    }
    let mut out = diff_view::render(&line.blocks, t);
    out.push(plain_row(HINT_COLLAPSE, INDENT_BODY, t.faint_style()));
    out
}

/// 展开态的工具结果正文：缩进与 `⎿` 后的文字对齐，末尾一行说明「一共多少行 / 怎么收起」
fn expanded_body(line: &OutLine, t: &Theme) -> Vec<Line<'static>> {
    let parts: Vec<&str> = line.body.split('\n').collect();
    let total = parts.len();
    let shown = total.min(BODY_ROWS);
    let mut out: Vec<Line<'static>> = parts
        .iter()
        .take(shown)
        .map(|p| plain_row(p, INDENT_BODY, t.dim()))
        .collect();
    let mut tail = if total > shown {
        format!("… 共 {total} 行，已显示前 {shown} 行")
    } else {
        format!("… 共 {total} 行")
    };
    if line.truncated {
        tail.push_str(&format!("，内容过长已截断至前 {BODY_MAX_CHARS} 字符"));
    }
    tail.push_str(HINT_COLLAPSE);
    out.push(plain_row(&tail, INDENT_BODY, t.faint_style()));
    out
}

/// 工具摘要行
fn summary_row(kind: LineKind, name: &str, detail: &str, frame: u64, t: &Theme) -> Line<'static> {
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

/// 工具结果行：`⎿ 预览 · ok · 12 字符`（能展开时末尾再多一句提示）
fn result_row(text_body: &str, detail: &str, hint: Option<&str>, t: &Theme) -> Line<'static> {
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
    if let Some(hint) = hint {
        spans.push(Span::raw(" "));
        spans.push(Span::styled(hint.to_string(), t.faint_style()));
    }
    Line::from(spans)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::state::{Key, UiEvent, UiState};
    use crate::tui::view::rows::build;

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
            body: String::new(),
            ui: None,
    ms: None,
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
            body: String::new(),
            ui: None,
    ms: None,
});
        let rows = rows_of(&st, 60);
        assert!(rows[0].starts_with("   ✗ read_file"), "{rows:?}");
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

    /// 有正文的结果行末尾多一句「Ctrl+O 展开」；没正文的不加（不能凭空许诺一个点不开的块）
    #[test]
    fn expandable_result_row_advertises_ctrl_o() {
        let mut st = UiState::new();
        st.apply(UiEvent::ToolStart {
            id: "t1".into(),
            name: "execute_command".into(),
            detail: "cargo test".into(),
        });
        st.apply(UiEvent::ToolDone {
            ok: true,
            chars: 20,
            preview: "测试通过".into(),
            body: "测试通过\n共 88 个用例".into(),
            ui: None,
    ms: None,
});
        let rows = rows_of(&st, 80);
        assert!(rows[1].contains("Ctrl+O 展开"), "{rows:?}");

        let mut plain = UiState::new();
        plain.apply(UiEvent::ToolDone {
            ok: true,
            chars: 2,
            preview: "ok".into(),
            body: String::new(),
            ui: None,
    ms: None,
});
        let rows = rows_of(&plain, 80);
        assert!(!rows[0].contains("Ctrl+O"), "{rows:?}");
    }

    /// 展开态：正文缩进与 `⎿` 后的文字对齐（`INDENT + 2`），超上限只画前 20 行并报总数
    #[test]
    fn expanded_body_is_indented_and_capped() {
        let mut st = UiState::new();
        st.apply(UiEvent::ToolDone {
            ok: true,
            chars: 1,
            preview: "首行".into(),
            body: (1..=30)
                .map(|i| format!("输出 {i}"))
                .collect::<Vec<_>>()
                .join("\n"),
            ui: None,
    ms: None,
});
        st.apply_key(Key::ToggleToolBlock);
        let rows = rows_of(&st, 80);
        // 第 0 行是摘要，第 1 行是正文第一行：缩进 INDENT + 2 列
        assert!(rows[1].starts_with("     输出 1"), "{rows:?}");
        assert_eq!(
            rows[0].find('⎿'),
            Some(INDENT + 2),
            "摘要行的 `⎿` 在 INDENT + 2 列（正文与它对齐）: {rows:?}"
        );
        assert!(rows.iter().any(|r| r.contains("输出 20")), "{rows:?}");
        assert!(!rows.iter().any(|r| r.contains("输出 21")), "{rows:?}");
        let tail = rows.last().map(String::as_str).unwrap_or("");
        assert!(tail.contains("共 30 行，已显示前 20 行"), "{tail:?}");
        assert!(tail.contains("Ctrl+O 收起"), "{tail:?}");
    }
}
