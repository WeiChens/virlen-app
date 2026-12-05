//! 固化行的模型与文本清洗（`LineKind` / `OutLine` / `sanitize` / `expand`）：`sanitize` 决定什么
//! 能进终端（ANSI 转义与控制字符须整段剥掉，否则画乱界面），`OutLine` 是**内容模型**——
//! 渲染层（`view`）从它生成带样式的行，顺序输出模式（`plain`）只用它的 `text`。
//! 无状态、不依赖 `UiState`，故单独一层。

/// 一行输出的**语义**（渲染层据此上色与排版；状态机不关心颜色）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineKind {
    /// 用户输入（渲染成「左侧品牌竖条 + 略亮面板」的消息块）
    User,
    /// 助手正文（markdown-lite）
    Assistant,
    /// 工具调用，**运行中**（图标 `│`）
    Tool,
    /// 工具调用，成功（图标 `✓`）
    ToolOk,
    /// 工具调用，失败（图标 `✗`）
    ToolFail,
    /// 工具输出 / 结果摘要（`⎿` 开头的暗色行）
    ToolOutput,
    /// 提示、收尾摘要
    Notice,
    /// 错误
    Error,
    /// 续连时的历史预览（暗色 + 角色前缀着色；与真实消息块区分开）
    History,
}

impl LineKind {
    /// 工具行的状态图标（两个显示列；不是工具行时返回 `None`）
    ///
    /// 宽度固定 2 列 —— 渲染层把它当「图标列」用，正文从同一列起，工具行才不会参差。
    pub(crate) fn tool_icon(self) -> Option<&'static str> {
        match self {
            Self::Tool => Some("│ "),
            Self::ToolOk => Some("✓ "),
            Self::ToolFail => Some("✗ "),
            _ => None,
        }
    }
}

/// 一段输出（`text` / `detail` 里都可以带 `\n`）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutLine {
    pub kind: LineKind,
    /// 主文本
    pub text: String,
    /// 附注：工具行的入参预览 / 结果摘要（渲染成暗色次要信息；纯文本模式下不输出）
    ///
    /// 为什么不直接拼进 `text`：渲染层要让「工具名亮、参数暗」，拼在一起就只能靠猜分隔符；
    /// 而纯文本模式（`plain`）压根不需要这段附注（`run` 那边自己会打）。
    pub detail: String,
}

impl OutLine {
    pub(crate) fn new(kind: LineKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: sanitize(&text.into()),
            detail: String::new(),
        }
    }

    /// 带附注的行（工具行）
    pub(crate) fn with_detail(
        kind: LineKind,
        text: impl Into<String>,
        detail: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            text: sanitize(&text.into()),
            detail: sanitize(&detail.into()),
        }
    }
}

/// 去掉终端转义序列与控制字符（工具输出可能带 ANSI 颜色 / 进度条 / `\r`）—— 不清理会把界面画乱
/// （ratatui 会把 `[31m` 当普通字符算宽度）。保留 `\n` / `\t`。只滤控制字符不够（ESC 被抹掉后
/// `[31m` 仍可见），必须整段识别 CSI（`ESC [ … 终止字节`）与 OSC（`ESC ] … BEL/ST`）。
pub(crate) fn sanitize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' {
            match it.peek().copied() {
                // CSI：ESC [ 参数/中间字节 终止字节(0x40..=0x7e)
                Some('[') => {
                    it.next();
                    for c2 in it.by_ref() {
                        if ('\u{40}'..='\u{7e}').contains(&c2) {
                            break;
                        }
                    }
                }
                // OSC：ESC ] … BEL 或 ST(ESC \)
                Some(']') => {
                    it.next();
                    while let Some(c2) = it.next() {
                        if c2 == '\u{7}' {
                            break;
                        }
                        if c2 == '\u{1b}' {
                            if it.peek() == Some(&'\\') {
                                it.next();
                            }
                            break;
                        }
                    }
                }
                // 其它两字符转义序列（ESC ( B 之类）
                Some(_) => {
                    it.next();
                }
                None => {}
            }
            continue;
        }
        if c.is_control() && c != '\n' && c != '\t' {
            continue;
        }
        out.push(c);
    }
    out
}

/// 把一个 `OutLine` 展开成若干**逻辑行**（按 `\n` 切）。
///
/// 全屏渲染与 `plain` 的纯文本输出都靠它保持「看到的行数 = 算的行数」的口径一致。
#[allow(dead_code)] // 目前只有测试在用；留着是因为它是「内容 ↔ 行」的唯一口径
pub(crate) fn expand(lines: &[OutLine]) -> Vec<(LineKind, &str)> {
    let mut out = Vec::new();
    for l in lines {
        for part in l.text.split('\n') {
            out.push((l.kind, part));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_and_control_chars_are_stripped() {
        assert_eq!(sanitize("\x1b[31mred\x1b[0m\r\n"), "red\n");
        assert_eq!(sanitize("\x1b]0;title\x07ok"), "ok");
        assert_eq!(sanitize("a\x07b"), "ab");
        assert_eq!(sanitize("tab\tkept"), "tab\tkept");
    }

    #[test]
    fn detail_is_sanitized_too() {
        let l = OutLine::with_detail(LineKind::Tool, "execute_command", "\x1b[1mnpm test\x1b[0m");
        assert_eq!(l.text, "execute_command");
        assert_eq!(l.detail, "npm test");
    }

    /// 图标列固定 2 个显示列：工具行才不会参差
    #[test]
    fn tool_icons_are_two_columns_wide() {
        use unicode_width::UnicodeWidthStr;
        for k in [LineKind::Tool, LineKind::ToolOk, LineKind::ToolFail] {
            let icon = k.tool_icon().expect("工具行必须有图标");
            assert_eq!(UnicodeWidthStr::width(icon), 2, "{icon:?}");
        }
        assert_eq!(LineKind::Assistant.tool_icon(), None);
    }

    #[test]
    fn expand_splits_embedded_newlines() {
        let lines = vec![
            OutLine::new(LineKind::Assistant, "a\nb"),
            OutLine::new(LineKind::User, "c"),
        ];
        assert_eq!(
            expand(&lines),
            vec![
                (LineKind::Assistant, "a"),
                (LineKind::Assistant, "b"),
                (LineKind::User, "c"),
            ]
        );
    }
}
