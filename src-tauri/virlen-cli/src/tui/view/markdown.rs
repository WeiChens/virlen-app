//! markdown-lite → ratatui 行。
//!
//! 为什么自己做而不是拉一个 markdown crate：这里只需要**看起来像**（标题 / 列表 / 引用 / 代码块 /
//! 行内代码 / 粗斜体 / 链接），而流式正文可能随时在半句话处截断（半个 ``` 也要能画），
//! 通用解析器在这两种情况下要么引入大依赖、要么直接吞内容。
//!
//! 两条硬约束：
//! * **代码块每行都涂满底色**：`Paragraph` 只在有 span 的地方画背景，不补白就会变成一条条短彩色条；
//! * 任何一行都不越过 `width`（全屏帧里越界会撞上 conhost 的「屏底待换行 → 整屏上滚」）。

use crate::tui::theme::{theme, Theme};
use crate::tui::view::text::{self, width as str_width};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

/// 把一段 markdown-lite 文本渲染成若干行（`indent` = 左侧缩进列数）
pub(crate) fn render(s: &str, width: u16, indent: usize) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let t = theme();
    // 极端窄终端（宽 < 缩进）时把缩进压回去 —— 宁可贴左，也不能写出去
    let indent = indent.min(usize::from(width));
    let avail = usize::from(width).saturating_sub(indent);
    let mut code: Option<String> = None;
    for raw in s.split('\n') {
        let line = raw.trim_end();
        if let Some(lang) = code.as_deref() {
            if is_fence(line) {
                // 代码块收尾：补一行底色当内边距，块与下文之间才有呼吸
                out.push(code_fill_row(width, indent, t));
                code = None;
                continue;
            }
            for row in text::wrap(line, avail.saturating_sub(2)) {
                out.push(code_row(&row, width, indent, lang, t));
            }
            continue;
        }
        if is_fence(line) {
            let lang = line.trim_start_matches('`').trim().to_string();
            code = Some(if lang.is_empty() {
                "text".to_string()
            } else {
                lang
            });
            // 语言标签行（代码块的「标题」）
            out.push(code_label_row(
                code.as_deref().unwrap_or(""),
                width,
                indent,
                t,
            ));
            continue;
        }
        out.extend(block_line(line, width, indent, t));
    }
    // 没有闭合的代码块：也要留一行底色，否则最后几行会「悬空」
    if code.is_some() {
        out.push(code_fill_row(width, indent, t));
    }
    out
}

/// 是否围栏（``` 或 ~~~，允许带语言）
fn is_fence(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("```") || t.starts_with("~~~")
}

/// 非代码块的普通行
fn block_line(line: &str, width: u16, indent: usize, t: &Theme) -> Vec<Line<'static>> {
    let body = line.trim_start();
    let lead = line.len() - body.len();
    let pad = (indent + lead.min(8)).min(usize::from(width));
    let avail = usize::from(width).saturating_sub(pad);

    // 空行：原样给一个空行（段落间距靠它）
    if body.is_empty() {
        return vec![Line::from("")];
    }
    // 分隔线
    if body.len() >= 3
        && (body.chars().all(|c| c == '-')
            || body.chars().all(|c| c == '*')
            || body.chars().all(|c| c == '_'))
    {
        return vec![Line::from(Span::styled(
            format!("{}{}", " ".repeat(pad), "─".repeat(avail.min(60))),
            t.faint_style(),
        ))];
    }
    // 标题
    if body.starts_with('#') {
        let level = body.chars().take_while(|c| *c == '#').count();
        let rest = body[level..].trim_start();
        let style = match level {
            1 => Style::default()
                .fg(t.heading)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            2 => Style::default().fg(t.heading).add_modifier(Modifier::BOLD),
            _ => Style::default().fg(t.text).add_modifier(Modifier::BOLD),
        };
        return vec![Line::from(vec![
            Span::raw(" ".repeat(pad)),
            Span::styled(rest.to_string(), style),
        ])];
    }
    // 引用
    if let Some(rest) = body.strip_prefix('>') {
        let rest = rest.trim_start();
        return vec![Line::from(vec![
            Span::raw(" ".repeat(pad)),
            Span::styled("▏ ", Style::default().fg(t.quote)),
            Span::styled(
                rest.to_string(),
                Style::default().fg(t.quote).add_modifier(Modifier::ITALIC),
            ),
        ])];
    }
    // 无序列表：`- ` / `* ` / `+ `
    if let Some(rest) = body
        .strip_prefix("- ")
        .or_else(|| body.strip_prefix("* "))
        .or_else(|| body.strip_prefix("+ "))
    {
        let mut spans = vec![
            Span::raw(" ".repeat(pad)),
            Span::styled("· ", Style::default().fg(t.accent)),
        ];
        spans.extend(inline(rest, t, Style::default().fg(t.text)));
        return vec![Line::from(spans)];
    }
    // 有序列表：`1. ` / `1) `
    if let Some((n, rest)) = numbered(body) {
        let mut spans = vec![
            Span::raw(" ".repeat(pad)),
            Span::styled(format!("{n}. "), Style::default().fg(t.accent)),
        ];
        spans.extend(inline(rest, t, Style::default().fg(t.text)));
        return vec![Line::from(spans)];
    }
    // 普通段落
    let mut spans = vec![Span::raw(" ".repeat(pad))];
    spans.extend(inline(body, t, Style::default().fg(t.text)));
    vec![Line::from(spans)]
}

/// `12. 内容` / `12) 内容` → (序号, 内容)
fn numbered(body: &str) -> Option<(&str, &str)> {
    let digits = body.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return None;
    }
    let rest = &body[digits..];
    let rest = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')'))?;
    let rest = rest.strip_prefix(' ')?;
    Some((&body[..digits], rest))
}

/// 行内样式：`` `code` `` / `**粗**` / `*斜*` / `[文本](链接)`
fn inline(s: &str, t: &Theme, base: Style) -> Vec<Span<'static>> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut buf = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        // 行内代码
        if c == '`' {
            if let Some(end) = chars[i + 1..].iter().position(|x| *x == '`') {
                if !buf.is_empty() {
                    out.push(Span::styled(std::mem::take(&mut buf), base));
                }
                let code: String = chars[i + 1..i + 1 + end].iter().collect();
                out.push(Span::styled(
                    code,
                    Style::default().fg(t.inline_code).bg(t.code_bg),
                ));
                i += end + 2;
                continue;
            }
        }
        // 粗体 / 斜体
        if c == '*' && chars.get(i + 1) == Some(&'*') {
            if let Some(end) = find_pat(&chars, i + 2, &['*', '*']) {
                if !buf.is_empty() {
                    out.push(Span::styled(std::mem::take(&mut buf), base));
                }
                let inner: String = chars[i + 2..end].iter().collect();
                out.push(Span::styled(
                    inner,
                    Style::default().fg(t.strong).add_modifier(Modifier::BOLD),
                ));
                i = end + 2;
                continue;
            }
        }
        if c == '*' || c == '_' {
            if let Some(end) = chars[i + 1..].iter().position(|x| *x == c) {
                if end > 0 {
                    if !buf.is_empty() {
                        out.push(Span::styled(std::mem::take(&mut buf), base));
                    }
                    let inner: String = chars[i + 1..i + 1 + end].iter().collect();
                    out.push(Span::styled(
                        inner,
                        Style::default().fg(t.emph).add_modifier(Modifier::ITALIC),
                    ));
                    i += end + 2;
                    continue;
                }
            }
        }
        // 链接
        if c == '[' {
            if let Some(close) = chars[i + 1..].iter().position(|x| *x == ']') {
                let text_end = i + 1 + close;
                if chars.get(text_end + 1) == Some(&'(') {
                    if let Some(paren) = chars[text_end + 2..].iter().position(|x| *x == ')') {
                        if !buf.is_empty() {
                            out.push(Span::styled(std::mem::take(&mut buf), base));
                        }
                        let label: String = chars[i + 1..text_end].iter().collect();
                        let url: String =
                            chars[text_end + 2..text_end + 2 + paren].iter().collect();
                        out.push(Span::styled(
                            label,
                            Style::default()
                                .fg(t.link)
                                .add_modifier(Modifier::UNDERLINED),
                        ));
                        out.push(Span::styled(
                            format!(" ({url})"),
                            Style::default().fg(t.faint),
                        ));
                        i = text_end + 3 + paren;
                        continue;
                    }
                }
            }
        }
        buf.push(c);
        i += 1;
    }
    if !buf.is_empty() {
        out.push(Span::styled(buf, base));
    }
    out
}

/// 在 `from` 之后找连续模式（`**` 用）
fn find_pat(chars: &[char], from: usize, pat: &[char]) -> Option<usize> {
    if from >= chars.len() {
        return None;
    }
    (from..chars.len().saturating_sub(pat.len() - 1)).find(|&i| chars[i..i + pat.len()] == *pat)
}

/// 代码块的语言标签行
fn code_label_row(lang: &str, width: u16, indent: usize, t: &Theme) -> Line<'static> {
    let inner_width = usize::from(width).saturating_sub(indent);
    let label = text::truncate(&format!("  {lang}"), inner_width);
    let pad = inner_width.saturating_sub(str_width(&label));
    Line::from(vec![
        Span::raw(" ".repeat(indent)),
        Span::styled(
            format!("{label}{}", " ".repeat(pad)),
            Style::default()
                .fg(t.comment)
                .bg(t.code_bg)
                .add_modifier(Modifier::ITALIC),
        ),
    ])
}

/// 代码块的一行（左侧 2 空格内边距 + 语法高亮 + 底色补满）
fn code_row(row: &str, width: u16, indent: usize, lang: &str, t: &Theme) -> Line<'static> {
    let inner_width = usize::from(width).saturating_sub(indent);
    // 极端窄终端（可用宽度 < 3）：只给底色，不画内容 —— 宁可少画，也不越过 width
    if inner_width < 3 {
        return code_fill_row(width, indent, t);
    }
    let mut spans = vec![Span::raw(" ".repeat(indent)), Span::raw("  ")];
    let mut used = 2usize;
    for (text, style) in highlight(row, lang, t) {
        used += str_width(&text);
        spans.push(Span::styled(text, style.bg(t.code_bg)));
    }
    // 底色补满（补不满会变成一条条短彩色条）
    let pad = inner_width.saturating_sub(used);
    spans.push(Span::styled(
        " ".repeat(pad),
        Style::default().bg(t.code_bg),
    ));
    Line::from(spans)
}

/// 空白的代码底色行（用于块的内边距 / 收尾）
fn code_fill_row(width: u16, indent: usize, t: &Theme) -> Line<'static> {
    let inner_width = usize::from(width).saturating_sub(indent);
    Line::from(vec![
        Span::raw(" ".repeat(indent)),
        Span::styled(" ".repeat(inner_width), Style::default().bg(t.code_bg)),
    ])
}

/// 极简语法着色：注释 / 字符串 / 数字 / 关键字。
///
/// 不做真正的词法分析（那要一整棵树），这里的目标是「代码块看起来是代码」：
/// 注释压暗、字符串变绿、数字变橙、关键字变紫。误判的代价只是某一小段颜色不对。
fn highlight(line: &str, lang: &str, t: &Theme) -> Vec<(String, Style)> {
    let mut out: Vec<(String, Style)> = Vec::new();
    let plain = Style::default().fg(t.text);
    let comment = Style::default()
        .fg(t.comment)
        .add_modifier(Modifier::ITALIC);
    let string = Style::default().fg(t.string);
    let number = Style::default().fg(t.number);
    let keyword = Style::default().fg(t.keyword);

    let chars: Vec<char> = line.chars().collect();
    let mut i = 0usize;
    let mut buf = String::new();
    while i < chars.len() {
        let c = chars[i];
        // 行注释
        let comment_start = match lang {
            "rust" | "rs" | "js" | "ts" | "tsx" | "jsx" | "go" | "c" | "cpp" | "java" | "jsonc" => {
                Some(&['/', '/'][..])
            }
            "py" | "python" | "sh" | "bash" | "shell" | "toml" | "yaml" | "yml" | "rb" => {
                Some(&['#'][..])
            }
            "sql" | "lua" | "haskell" => Some(&['-', '-'][..]),
            _ => None,
        };
        if let Some(mark) = comment_start {
            if chars[i..].starts_with(mark) {
                if !buf.is_empty() {
                    out.push((std::mem::take(&mut buf), plain));
                }
                let rest: String = chars[i..].iter().collect();
                out.push((rest, comment));
                return out;
            }
        }
        // 字符串（`"` / `'` / 反引号；`\` 转义）
        if c == '"' || c == '\'' || c == '`' {
            let quote = c;
            let start = i;
            i += 1;
            while i < chars.len() {
                if chars[i] == '\\' {
                    i += 2;
                    continue;
                }
                if chars[i] == quote {
                    i += 1;
                    break;
                }
                i += 1;
            }
            if !buf.is_empty() {
                out.push((std::mem::take(&mut buf), plain));
            }
            let s: String = chars[start..i.min(chars.len())].iter().collect();
            out.push((s, string));
            continue;
        }
        // 数字
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '.' || chars[i] == '_')
            {
                i += 1;
            }
            if !buf.is_empty() {
                out.push((std::mem::take(&mut buf), plain));
            }
            let s: String = chars[start..i].iter().collect();
            out.push((s, number));
            continue;
        }
        // 关键字（整词）
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let word: String = chars[start..i].iter().collect();
            let is_kw = KEYWORDS.contains(&word.as_str());
            if !buf.is_empty() {
                let prev = std::mem::take(&mut buf);
                out.push((prev, plain));
            }
            out.push((word, if is_kw { keyword } else { plain }));
            continue;
        }
        buf.push(c);
        i += 1;
    }
    if !buf.is_empty() {
        out.push((buf, plain));
    }
    out
}

/// 关键字表（够用就好：只为了让代码块有「语法色」，不追求完备）
const KEYWORDS: &[&str] = &[
    // 通用 / 声明
    "fn",
    "let",
    "mut",
    "const",
    "static",
    "struct",
    "enum",
    "trait",
    "impl",
    "type",
    "mod",
    "use",
    "pub",
    "crate",
    "self",
    "super",
    "where",
    "async",
    "await",
    "move",
    "dyn",
    "ref",
    // 控制流
    "if",
    "else",
    "match",
    "for",
    "while",
    "loop",
    "break",
    "continue",
    "return",
    "in",
    "do",
    "switch",
    "case",
    "default",
    "try",
    "catch",
    "finally",
    "throw",
    "yield",
    // 值 / 类型
    "true",
    "false",
    "null",
    "nil",
    "none",
    "None",
    "Some",
    "Ok",
    "Err",
    "this",
    "new",
    "def",
    "class",
    "import",
    "from",
    "as",
    "export",
    "function",
    "var",
    "func",
    "package",
    "interface",
    "extends",
    "implements",
    "public",
    "private",
    "protected",
    "void",
    "int",
    "str",
    "string",
    "bool",
    "float",
    "char",
    "u8",
    "u16",
    "u32",
    "u64",
    "i32",
    "i64",
    "f32",
    "f64",
    "usize",
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tui::view::text::width as w;

    fn render_text(s: &str) -> Vec<String> {
        render(s, 40, 3)
            .iter()
            .map(|l| {
                l.spans
                    .iter()
                    .map(|sp| sp.content.to_string())
                    .collect::<String>()
            })
            .collect()
    }

    #[test]
    fn headings_lists_and_rules() {
        let rows = render_text("# 标题\n- 一\n1. 二\n---");
        assert_eq!(rows[0], "   标题");
        assert!(rows[1].contains("· 一"), "{rows:?}");
        assert!(rows[2].contains("1. 二"), "{rows:?}");
        assert!(rows[3].contains("───"), "{rows:?}");
    }

    #[test]
    fn code_block_rows_are_filled_to_full_width() {
        let lines = render("```rust\nlet a = 1;\n```", 40, 3);
        // 标签行 + 一行代码 + 收尾底色行
        assert_eq!(lines.len(), 3);
        for l in &lines {
            let cols: usize = l.spans.iter().map(|s| w(&s.content)).sum();
            assert_eq!(cols, 40, "代码块每行都要涂满: {:?}", l.spans);
        }
    }

    /// 未闭合的代码块（流式正文常见）也要能画，且不丢内容
    #[test]
    fn unclosed_code_block_renders() {
        let rows = render_text("```js\nconst a = 1");
        assert!(rows.iter().any(|r| r.contains("const a = 1")), "{rows:?}");
    }

    #[test]
    fn inline_styles_do_not_panic_on_partial_markup() {
        // 流式正文会截在任意位置：半个 `**`、半个 `` ` `` 都不能 panic
        for s in ["**粗", "`代码", "[链接](半", "*斜", "**"] {
            let _ = render(s, 30, 3);
        }
    }

    /// 极窄终端下代码块也不能越界（越界会撞上 conhost 的屏底上滚）
    #[test]
    fn narrow_widths_never_overflow() {
        for cols in [0u16, 1, 2, 3, 5, 10] {
            for l in render("```rust\nlet a = 1;\n```", cols, 3) {
                let w: usize = l.spans.iter().map(|s| w(&s.content)).sum();
                assert!(w <= usize::from(cols), "{cols} 列下越界: {w}");
            }
        }
    }
}
