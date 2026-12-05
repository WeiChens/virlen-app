//! 固化行的模型与文本清洗（`LineKind` / `OutLine` / `sanitize` / `expand`）：`sanitize` 决定什么
//! 能进终端（ANSI 转义与控制字符须整段剥掉，否则画乱界面），`OutLine` 是**内容模型**——
//! 渲染层（`view`）从它生成带样式的行，顺序输出模式（`plain`）只用它的 `text`。
//! 无状态、不依赖 `UiState`，故单独一层。

use crate::diff::DiffBlock;

/// 一行输出的**语义**（渲染层据此上色与排版；状态机不关心颜色）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LineKind {
    /// 用户输入（渲染成「左侧品牌竖条 + 略亮面板」的消息块）
    User,
    /// 被 `/edit`（或 `Ctrl+E`）取回改过的用户消息（产品 PH）：正文照旧，只在块尾标「已编辑」
    ///
    /// 为什么不直接删掉旧行：用户要看得见「自己改过什么」（与 opencode 的 revert 语义相反 ——
    /// 重发不抹历史，而是新增一条）
    UserEdited,
    /// 助手正文（markdown-lite）
    Assistant,
    /// 模型的思考过程（产品 PE）：折叠成一行 `▸ 思考（N 字）`，展开是原文
    Thinking,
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
}

impl LineKind {
    /// 是不是工具类的行（四种：运行中 / 成功 / 失败 / 结果）—— 编排层靠它一次分派给 `tool_block`
    pub(crate) fn is_tool(self) -> bool {
        matches!(
            self,
            Self::Tool | Self::ToolOk | Self::ToolFail | Self::ToolOutput
        )
    }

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
    /// 全量正文（工具结果全文）：空 = 这一行不可展开
    ///
    /// 只放「展开后才看的内容」，摘要行仍然是 `text` + `detail` —— 于是折叠态一行都不用变粗。
    pub body: String,
    /// 工具结果的**差异块**（`uiData.edits` 解析而来，见 [`crate::diff`]）：非空时展开态画 diff
    ///
    /// 与 `body` 分开：`body` 是模型侧的那段文字，diff 是界面侧的投影；两者都在时优先画 diff
    /// （它就是「这个工具到底改了什么」），收起后仍是一行摘要。
    pub blocks: Vec<DiffBlock>,
    /// `body` 是否因超长被截断（见 [`BODY_MAX_CHARS`]）
    pub truncated: bool,
    /// 默认 `true`：折叠。展开态只活在内存里（切会话即恢复默认）
    pub collapsed: bool,
    /// 用户主动加载的历史（上滑回补 / 切会话的历史窗口）：`trim()` 不裁它
    ///
    /// 由 `history::history_lines` 一处置位（它产出的每一行都是「用户要看的历史」），
    /// 本进程新增的行一律 `false`。contract-v5，见 `docs/cli-tui-tech-plan.md` §4.5。
    pub pinned: bool,
}

/// `body` 的字符数上限（64 KiB）
///
/// `transcript` 有 3000 逻辑行的上限，但**行内长度无上限**：`execute_command` 一次可以吐几 MB，
/// 全留在内存里会让「切会话 / 重排」直接卡住。超限截断并置 [`OutLine::truncated`]（UI 会说明）。
pub(crate) const BODY_MAX_CHARS: usize = 64 * 1024;

impl OutLine {
    pub(crate) fn new(kind: LineKind, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: sanitize(&text.into()),
            detail: String::new(),
            body: String::new(),
            blocks: Vec::new(),
            truncated: false,
            collapsed: true,
            pinned: false,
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
            body: String::new(),
            blocks: Vec::new(),
            truncated: false,
            collapsed: true,
            pinned: false,
        }
    }

    /// 挂上全量正文（清洗 + 按 [`BODY_MAX_CHARS`] 截断）—— 空串等于不挂
    #[must_use]
    pub(crate) fn with_body(mut self, body: impl Into<String>) -> Self {
        let clean = sanitize(&body.into());
        if clean.chars().count() > BODY_MAX_CHARS {
            self.body = clean.chars().take(BODY_MAX_CHARS).collect();
            self.truncated = true;
        } else {
            self.body = clean;
        }
        self
    }

    /// 这一行有没有可展开的内容（结果正文或差异块）
    pub(crate) fn has_body(&self) -> bool {
        !self.body.is_empty() || !self.blocks.is_empty()
    }

    /// 挂上差异块（`uiData.edits`）：`edit_file` 的改动就是这样进界面的
    #[must_use]
    pub(crate) fn with_blocks(mut self, blocks: Vec<DiffBlock>) -> Self {
        self.blocks = blocks;
        self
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
