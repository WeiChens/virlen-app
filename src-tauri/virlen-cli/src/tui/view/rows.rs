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

use crate::tui::state::{ClickTarget, LineKind, OutLine, UiState, BODY_MAX_CHARS};
use crate::tui::theme::{theme, Theme};
use crate::tui::view::diff as diff_view;
use crate::tui::view::markdown;
use crate::tui::view::text;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

/// 正文 / 工具行的缩进（列）
pub(crate) const INDENT: usize = 3;
/// 展开后的正文 / diff 的缩进：与工具结果行 `⎿` 后面的文字对齐（`INDENT + 2`）
pub(crate) const INDENT_BODY: usize = INDENT + 2;
/// 工具实时输出在屏幕上保留几行尾部
const TAIL_ROWS: usize = 4;
/// 展开后最多画几行正文
///
/// 一个 `execute_command` 可以是几 MB：全画出来会把消息区顶到无法翻阅（而且没人真会一屏一屏看完），
/// 所以展开只看前 N 行，剩下给一句「共 N 行」。
const BODY_ROWS: usize = 20;
/// 思考行折叠时的那一行前缀（`▸` = 1 显示列，不是歧义宽度字符）
const THINK_GLYPH: &str = "▸ ";
/// 思考展开态的行数上限（与工具正文同一条理由：思考可以很长）
const THINK_ROWS: usize = 40;
/// 折叠态的展开提示（只挂在真的能展开的那一行）
const HINT_EXPAND: &str = "… (Ctrl+O 展开)";
/// 展开态正文末尾的说明
const HINT_COLLAPSE: &str = "（Ctrl+O 收起）";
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
///
/// 产品代码走 [`build_marked`]（还要可点行）；这个名字方便只看行内容的用例。
#[cfg(test)]
pub(crate) fn build(st: &UiState, width: u16) -> Vec<Line<'static>> {
    build_marked(st, width).lines
}

/// 同 [`build`]，并额外报出可点行与「transcript 下标 → 逻辑行」表
///
/// 为什么不在渲染时重算位置：视觉行号是**折行的结果**（`RowsCache::prefix`），只有缓存里那份是权威的；
/// 这里只负责「哪条逻辑行可以点」，屏幕坐标由 `view::render_transcript` 换算并登记。
pub(crate) fn build_marked(st: &UiState, width: u16) -> Built {
    let (mut out, mut marks, mut line_start) = body(st, width);
    if st.history_more() {
        out.insert(0, history_hint(st));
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

/// transcript 的正文行（不含顶部提示）；同时报出可点行与行首表
fn body(st: &UiState, width: u16) -> (Vec<Line<'static>>, Vec<(usize, ClickTarget)>, Vec<u32>) {
    let t = theme();
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut marks: Vec<(usize, ClickTarget)> = Vec::new();
    let mut line_start: Vec<u32> = Vec::with_capacity(st.transcript().len());
    for (idx, line) in st.transcript().iter().enumerate() {
        // 用户消息前的空行属于「上一段」的节奏，不是这一行的内容（高亮不该涂到它上面）
        if matches!(line.kind, LineKind::User | LineKind::UserEdited) && !out.is_empty() {
            out.push(Line::from(""));
        }
        let start = out.len();
        line_start.push(u32::try_from(start).unwrap_or(u32::MAX));
        match line.kind {
            kind @ (LineKind::User | LineKind::UserEdited) => {
                out.extend(user_block(
                    &line.text,
                    kind == LineKind::UserEdited,
                    width,
                    t,
                ));
                out.push(Line::from(""));
            }
            LineKind::Assistant => {
                let before = if start > 0 { out.get(start - 1) } else { None };
                if has_content(before) {
                    out.push(Line::from(""));
                }
                out.extend(markdown::render(&line.text, width, INDENT));
            }
            // 思考区（产品 PE）：`/think off` 时整块不画（内容仍留在 transcript 里）
            LineKind::Thinking => {
                if st.show_thinking() {
                    out.extend(thinking_block(line, t));
                    // 只有折叠态那一行可点（展开态再点同一行就是收起）
                    marks.push((start, ClickTarget::Thinking(idx)));
                }
            }
            kind @ (LineKind::Tool | LineKind::ToolOk | LineKind::ToolFail) => {
                for part in line.text.split('\n') {
                    out.push(tool_row(kind, part, &line.detail, st.frame(), t));
                }
            }
            LineKind::ToolOutput => {
                let expandable = line.has_body();
                let hint = (expandable && line.collapsed).then_some(HINT_EXPAND);
                for part in line.text.split('\n') {
                    out.push(result_row(part, &line.detail, hint, t));
                }
                if expandable {
                    // 摘要行可点（展开 / 折叠）；展开态再把 diff 或正文画在它下面
                    marks.push((start, ClickTarget::ToolBlock(idx)));
                    if !line.collapsed {
                        out.extend(expanded_section(line, t));
                    }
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
        // 搜索命中（产品 PF）：整行（含折行）涂底色 —— **只改颜色，字符一个不动**，
        // 于是复制 / 选区取到的仍是同一份屏幕文本
        if let Some(current) = st.find_mark(idx) {
            paint_hits(&mut out[start..], current, t);
        }
    }
    // 运行中的工具实时输出（只留尾部几行：长命令的输出可以无限长）
    let tail: Vec<&str> = st.tool_tail().lines().collect();
    for l in tail.iter().rev().take(TAIL_ROWS).rev() {
        out.push(Line::from(vec![
            Span::raw(" ".repeat(INDENT_BODY)),
            Span::styled("│ ", t.faint_style()),
            Span::styled((*l).to_string(), t.faint_style()),
        ]));
    }
    (out, marks, line_start)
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

/// 思考行：折叠 = 一行 `▸ 思考（N 字）`；展开 = 原文（暗色、逐行，不跑 markdown）
///
/// 不跑 markdown 是刻意的：思考里经常带草稿用的标记，渲染成正式排版会让人以为那是回答。
fn thinking_block(line: &OutLine, t: &Theme) -> Vec<Line<'static>> {
    let mut out = vec![plain_row(
        &format!("{THINK_GLYPH}思考（{} 字）", kilo(line.body.chars().count())),
        INDENT,
        t.faint_style(),
    )];
    if line.collapsed {
        return out;
    }
    let parts: Vec<&str> = line.body.split('\n').collect();
    let total = parts.len();
    let shown = total.min(THINK_ROWS);
    for p in parts.iter().take(shown) {
        out.push(plain_row(p, INDENT, t.faint_style()));
    }
    if total > shown {
        out.push(plain_row(
            &format!("… 共 {total} 行，已显示前 {shown} 行"),
            INDENT,
            t.faint_style(),
        ));
    }
    out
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

/// 字数：小于 1000 直接给出，否则 `1.2k`（与工具结果行同一个口径）
fn kilo(n: usize) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{:.1}k", n as f64 / 1000.0)
    }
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

/// 最后一行是否还有可见内容（用来决定要不要补空行）
fn has_content(line: Option<&Line<'_>>) -> bool {
    line.is_some_and(|l| l.spans.iter().any(|s| !s.content.trim().is_empty()))
}

/// 用户消息块
fn user_block(body: &str, edited: bool, width: u16, t: &Theme) -> Vec<Line<'static>> {
    let inner = usize::from(width.saturating_sub(1 + 2)); // 竖条 1 列 + 左右各 1 列内边距
    let mut out = Vec::new();
    out.push(pane_filler(width, t));
    let rows = text::wrap(body, inner);
    let last = rows.len().saturating_sub(1);
    for (i, row) in rows.iter().enumerate() {
        let pad = inner.saturating_sub(text::width(row));
        let mut spans = vec![Span::styled(BAR, t.bar())];
        // 「已编辑」标记只加在**最后一行**尾部（产品 PH）：旧消息留在对话里，但要看得出来它已被改过
        if edited && i == last {
            let mark = "（已编辑）";
            let mark_w = text::width(mark);
            // 本行放不下就把标记前那几个空格吃回来（宁可挤一点，也不能画到面板外面）
            let keep = pad.saturating_sub(mark_w);
            spans.push(Span::styled(format!("  {row}"), pane(t, t.text)));
            spans.push(Span::styled(
                format!("{}{}", " ".repeat(keep), mark),
                Style::default().fg(t.faint),
            ));
            // 追加的标记可能把行撑宽：用满宽减去已用部分补足
            let used = 1 + 2 + text::width(row) + keep + mark_w;
            if used < usize::from(width) {
                spans.push(Span::styled(
                    " ".repeat(usize::from(width) - used),
                    pane(t, t.text),
                ));
            }
        } else {
            spans.push(Span::styled(
                format!("  {row}{}", " ".repeat(pad)),
                pane(t, t.text),
            ));
        }
        out.push(Line::from(spans));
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
        let rows: Vec<String> = user_block("你好\n第二行", false, 30, t)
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
            body: String::new(),
            ui: None,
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
        });
        st.apply_key(crate::tui::state::Key::ToggleToolBlock);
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
