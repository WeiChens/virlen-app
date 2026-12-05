//! transcript → 带样式的行：**只做编排**（按 kind 分派到各块 + 补空行 + 命中底色）。
//!
//! 具体长相在各自的分册里（这也是 T5 的目的：加一种块不再动这里）：`message_block`（用户消息 /
//! 助手正文 / 思考区）、`tool_block`（摘要 / 结果 / 展开正文与 diff / 实时输出）、`plain_block`
//! （提示 / 错误 / 顶部历史提示）。
//!
//! ⚠️ 一条 `OutLine` 的正文可带 `\n`：各块自己按 `\n` 切开（`Paragraph` 不切 span 内的换行符）。
//! 折行口径（[`measure`]）留在这里：与 `Paragraph::line_count` 逐字一致（`RowsCache` 的命门）。

use crate::tui::state::{ClickTarget, LineKind, UiState};
use crate::tui::theme::{theme, Theme};
use crate::tui::view::{message_block, plain_block, tool_block};
use ratatui::style::Style;
use ratatui::text::Line;
use ratatui::widgets::{Paragraph, Wrap};

/// 构建整段 transcript 的行（**逻辑行**，未折行：长段落交给 `Paragraph` 的 `Wrap`）
/// 不要每帧重建 —— 整段重排是「滚动卡顿」的真因；缓存口径见 [`crate::tui::state::RowsCache`]。
#[cfg(test)]
pub(crate) fn build(st: &UiState, width: u16) -> Vec<Line<'static>> {
    build_marked(st, width).lines
}

/// 同 [`build`]，并额外报出可点行与「transcript 下标 → 逻辑行」表
///
/// 视觉行号是**折行的结果**（`RowsCache::prefix`），这里只说「哪条逻辑行可以点」。
pub(crate) fn build_marked(st: &UiState, width: u16) -> Built {
    let (mut out, mut marks, mut line_start) = body(st, width);
    if st.history_more() {
        out.insert(0, plain_block::history_hint(st.history_loading(), theme()));
        // 顶部提示插在最前面：可点行与行首表的编号也要跟着右移一位（否则点到的会是上一行）
        for (logical, _) in marks.iter_mut() {
            *logical += 1;
        }
        for start in line_start.iter_mut() {
            *start += 1;
        }
    }
    Built {
        lines: out,
        marks,
        line_start,
    }
}

/// [`build_marked`] 的产物
pub(crate) struct Built {
    pub(crate) lines: Vec<Line<'static>>,
    /// 可点行：`(逻辑行下标, 点击目标)`
    pub(crate) marks: Vec<(usize, ClickTarget)>,
    /// `line_start[t]` = 第 t 条 transcript 行的首个逻辑行（搜索跳转要用：`scroll` 靠视觉行换算）
    pub(crate) line_start: Vec<u32>,
}

/// 每行折行后占**几个视觉行** —— 前缀和表（`prefix[i]` = 前 i 个逻辑行合计，`len == lines.len()+1`）
///
/// 口径与 `Paragraph::line_count` **完全一致**（同一个 `WordWrapper`）：自己数一遍很容易在宽字符 /
/// 长单词处差一行，差一行的后果是滚动位置整体偏一行（且只在特定内容下出现）。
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
    u16::try_from(para.line_count(width))
        .unwrap_or(u16::MAX)
        .max(1)
}

/// 块之间要不要补一行空（**唯一**的留白规则）
///
/// ① 用户块自带上下内边距，块后与块前各留一行；② 助手正文之前也留；③ 工具行之间**不留**
/// （一次回合里连续几个工具是一组）。交界处只补一行：`User → User`（`/retry`、命令回显）曾因
/// 「块后一行 + 块前一行」双写而多出空行，这里用一条 bool 收口。
pub(crate) fn gap_between(prev: Option<LineKind>, next: LineKind) -> bool {
    let Some(prev) = prev else {
        return false;
    };
    matches!(prev, LineKind::User | LineKind::UserEdited)
        || matches!(
            next,
            LineKind::User | LineKind::UserEdited | LineKind::Assistant
        )
}

/// transcript 的正文行（不含顶部提示）；同时报出可点行与行首表
fn body(st: &UiState, width: u16) -> (Vec<Line<'static>>, Vec<(usize, ClickTarget)>, Vec<u32>) {
    let t = theme();
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut marks: Vec<(usize, ClickTarget)> = Vec::new();
    let mut line_start: Vec<u32> = Vec::with_capacity(st.transcript().len());
    let mut prev: Option<LineKind> = None;
    for (idx, line) in st.transcript().iter().enumerate() {
        if gap_between(prev, line.kind) {
            out.push(Line::from(""));
        }
        let start = out.len();
        line_start.push(u32::try_from(start).unwrap_or(u32::MAX));
        if line.kind.is_tool() {
            out.extend(tool_block::render(line, line.kind, st.frame(), t));
            // 有正文的结果摘要行可点（展开 / 折叠）
            if line.kind == LineKind::ToolOutput && line.has_body() {
                marks.push((start, ClickTarget::ToolBlock(idx)));
            }
        } else {
            match line.kind {
                kind @ (LineKind::User | LineKind::UserEdited) => {
                    out.extend(message_block::user(
                        &line.text,
                        kind == LineKind::UserEdited,
                        width,
                        t,
                    ));
                }
                LineKind::Assistant => out.extend(message_block::assistant(&line.text, width)),
                // 思考区（产品 PE）：`/think off` 时整块不画（内容仍留在 transcript 里）
                LineKind::Thinking => {
                    if st.show_thinking() {
                        out.extend(message_block::thinking(line, t));
                        // 只有折叠态那一行可点（展开态再点同一行就是收起）
                        marks.push((start, ClickTarget::Thinking(idx)));
                    }
                }
                LineKind::Notice => out.extend(plain_block::render(&line.text, t.dim())),
                LineKind::Error => out.extend(plain_block::render(&line.text, t.error_style())),
                // 工具类四行已在上面的一次分派里处理完（`is_tool`）
                LineKind::Tool | LineKind::ToolOk | LineKind::ToolFail | LineKind::ToolOutput => {}
            }
        }
        // 搜索命中（产品 PF）：整行（含折行）涂底色 —— **只改颜色，字符一个不动**，
        // 于是复制 / 选区取到的仍是同一份屏幕文本
        if let Some(current) = st.find_mark(idx) {
            paint_hits(&mut out[start..], current, t);
        }
        prev = Some(line.kind);
    }
    // 运行中的工具实时输出（只留尾部几行：长命令的输出可以无限长）
    out.extend(tool_block::tail(st.tool_tail(), t));
    (out, marks, line_start)
}

/// 搜索命中的底色（**只改颜色**；`mono` 主题没有颜色可用，才退回反显）
fn paint_hits(rows: &mut [Line<'static>], current: bool, t: &Theme) {
    for line in rows.iter_mut() {
        line.style = highlight_style(line.style, current, t);
        for span in line.spans.iter_mut() {
            span.style = highlight_style(span.style, current, t);
        }
    }
}

fn highlight_style(base: Style, current: bool, t: &Theme) -> Style {
    use ratatui::style::Modifier;
    if t.fills {
        let bg = if current { t.accent } else { t.selection };
        base.bg(bg)
    } else if current {
        base.add_modifier(Modifier::REVERSED | Modifier::BOLD)
    } else {
        base.add_modifier(Modifier::REVERSED)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::state::{OutLine, UiEvent};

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

    /// 留白矩阵：一块一块地钉住「哪里该有空行、哪里不该有」（这是「莫名多一行」的唯一来源）
    #[test]
    fn gap_matrix_is_pinned() {
        use LineKind::*;
        // 用户块自带上下内边距，块后统一留一行；块前也要留
        for next in [
            User, UserEdited, Assistant, Tool, ToolOutput, Notice, Error, Thinking,
        ] {
            assert!(gap_between(Some(User), next), "User → {next:?} 要留空行");
        }
        // 工具行之间不留（一次回合里连续几个工具是一组）
        assert!(!gap_between(Some(Tool), Tool));
        assert!(!gap_between(Some(ToolOutput), Tool));
        assert!(!gap_between(Some(Tool), Notice));
        // 助手正文之前要留（不然和上一段粘住）
        assert!(gap_between(Some(Tool), Assistant));
        assert!(gap_between(Some(Assistant), Assistant));
        // 交界处只留一行：`/retry`、命令回显会造成连续两条用户行
        assert!(gap_between(Some(User), User));
        // 空 transcript 之前没有「上一块」，不能冒出空行
        assert!(!gap_between(None, User));
        assert!(!gap_between(None, Assistant));
    }

    /// 编排层只产出空行，不产出任何带内容的 span（块的长相归各块管）
    #[test]
    fn the_orchestrator_only_emits_blank_rows() {
        let mut st = UiState::new();
        st.push(OutLine::new(LineKind::Notice, "提示".to_string()));
        st.push(OutLine::new(LineKind::User, "问".to_string()));
        st.push(OutLine::new(LineKind::Notice, "再提示".to_string()));
        let rows = rows_of(&st, 40);
        assert!(
            rows.iter().any(|r| r.is_empty()),
            "应当有补出来的空行：{rows:?}"
        );
        // 面板内边距（用户块）是块自己的行，不是编排层补的：它必须涂满宽度
        for r in rows.iter().filter(|r| r.contains('▌')) {
            assert!(!r.trim().is_empty(), "面板行不会是空行: {r:?}");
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

    /// 用户消息块结束后只留**一行**空行（曾经是两行：块后一行 + 块前一行各写一次）
    #[test]
    fn consecutive_user_messages_keep_a_single_blank_row() {
        let mut st = UiState::new();
        st.push(OutLine::new(LineKind::User, "第一问".to_string()));
        st.push(OutLine::new(LineKind::User, "第二问".to_string()));
        let rows = rows_of(&st, 40);
        let blanks = rows.iter().filter(|r| r.is_empty()).count();
        assert_eq!(blanks, 1, "{rows:?}");
    }

    /// 顶部提示插在第 0 行时，可点行与行首表要整体右移（否则点到的是上一行）
    #[test]
    fn the_top_hint_shifts_marks_and_line_start() {
        let mut st = UiState::new();
        st.apply(UiEvent::Notice("提示".into()));
        let before = build_marked(&st, 60).line_start;
        st.apply(UiEvent::SessionOpened {
            history: Vec::new(),
            has_more: true,
        });
        let after = build_marked(&st, 60);
        let first: String = after.lines[0]
            .spans
            .iter()
            .map(|s| s.content.to_string())
            .collect();
        assert!(first.contains("上滚加载更早的消息"), "{first:?}");
        for (b, a) in before.iter().zip(after.line_start.iter()) {
            assert_eq!(*a, b + 1, "行首表要跟着下移一行");
        }
    }
}
