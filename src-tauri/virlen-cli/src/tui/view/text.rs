//! 显示宽度相关的文本工具 —— 渲染层唯一需要「自己排版」的地方（消息块的面板底色、代码块底色都
//! 必须**每一视觉行都涂满**，交给 `Paragraph` 自动换行就只能涂第一行）。
//!
//! 只用 `unicode-width`：ratatui 排版与终端推进都按显示列，中文占 2 列。

use unicode_width::UnicodeWidthChar;

/// 按**显示宽度**硬换行（不折断词）：返回若干视觉行。
///
/// * `width == 0` 时返回单个空串（调用方随后按空行处理）；
/// * 输入里的 `\n` 保留为硬换行；
/// * 宽字符（中文）整字换行，绝不跨行劈成两半（劈了终端会画成乱码）。
pub(crate) fn wrap(s: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![String::new()];
    }
    let mut out = Vec::new();
    for para in s.split('\n') {
        let mut cur = String::new();
        let mut used = 0usize;
        for ch in para.chars() {
            let w = UnicodeWidthChar::width(ch).unwrap_or(0);
            if used + w > width && used > 0 {
                out.push(std::mem::take(&mut cur));
                used = 0;
            }
            cur.push(ch);
            used += w;
        }
        out.push(cur);
    }
    out
}

/// 显示宽度（中文 2 列；制表符按 1 列算，与 ratatui 一致）
pub(crate) fn width(s: &str) -> usize {
    s.chars()
        .map(|c| UnicodeWidthChar::width(c).unwrap_or(0))
        .sum()
}

/// 按显示宽度截断，末尾加 ASCII `...`（`max` 是**含省略号**的预算）
///
/// ⚠️ 用 ASCII 省略号而不是 `…`（U+2026）：它属**歧义宽度**字符，在 CJK 字体下终端按 2 列推进。
/// 截断后的一行往往还要用空格补满（header 标题就是这么用的），多推一列就会挤到右侧保留列里去。
pub(crate) fn truncate(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    if max <= 3 {
        return ".".repeat(max);
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in s.chars() {
        let w = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w > max - 3 {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push_str("...");
    out
}

/// 按显示宽度从**左边**截断（保留尾部，前缀加 ASCII `...`）
///
/// 路径专用：一条长路径里真正能认出文件的是**尾部**（`.../tui/app.rs`）。
/// 与 [`truncate`] 同一条约定：省略号只用 ASCII（`…` 是歧义宽度字符）。
pub(crate) fn truncate_left(s: &str, max: usize) -> String {
    if width(s) <= max {
        return s.to_string();
    }
    if max <= 3 {
        return ".".repeat(max);
    }
    let budget = max - 3;
    let mut tail: Vec<char> = Vec::new();
    let mut used = 0usize;
    for ch in s.chars().rev() {
        let w = UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w > budget {
            break;
        }
        tail.push(ch);
        used += w;
    }
    let tail: String = tail.into_iter().rev().collect();
    format!("...{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_by_display_width() {
        assert_eq!(wrap("abcdef", 3), vec!["abc", "def"]);
        assert_eq!(wrap("", 5), vec![""]);
        // 中文按 2 列：宽度 4 只放得下两个汉字
        assert_eq!(wrap("你好世界", 4), vec!["你好", "世界"]);
        // 宽字符不跨行劈开：宽度 3 时「你」占 2 列，第二个字放不下
        assert_eq!(wrap("你好", 3), vec!["你", "好"]);
    }

    #[test]
    fn keeps_hard_newlines() {
        assert_eq!(wrap("a\nb", 10), vec!["a", "b"]);
        assert_eq!(wrap("a\n", 10), vec!["a", ""]);
    }

    #[test]
    fn zero_width_degrades_to_empty_rows() {
        assert_eq!(wrap("abc", 0), vec![""]);
    }

    #[test]
    fn truncation_counts_columns() {
        assert_eq!(truncate("abcdef", 5), "ab...");
        assert_eq!(truncate("ab", 4), "ab");
        assert_eq!(truncate("你好世界", 7), "你好...");
        assert_eq!(truncate("你好", 0), "");
        assert_eq!(truncate("你好", 2), "..");
        // 省略号必须是 ASCII：`…` 是歧义宽度，会把补满的行推过头
        assert!(!truncate("abcdefg", 6).contains('…'));
    }

    /// 左截断保留尾部（路径要看得见文件名）
    #[test]
    fn left_truncation_keeps_the_tail() {
        assert_eq!(truncate_left("src/tui/app.rs", 20), "src/tui/app.rs");
        assert_eq!(truncate_left("src-tauri/virlen-cli/src/tui/app.rs", 14), ".../tui/app.rs");
        assert_eq!(truncate_left("abcdef", 0), "");
        // 宽度按显示列算（中文 2 列），不会劈开汉字
        let got = truncate_left("一二三四五六", 9);
        assert_eq!(got, "...四五六", "预算 6 列 = 3 个汉字");
        assert_eq!(width(&got), 9);
    }
}
