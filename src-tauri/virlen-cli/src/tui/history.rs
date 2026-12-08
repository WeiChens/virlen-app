//! 续连 / 会话切换的两处共享格式化 —— 「历史消息 → 行」、「会话清单行」与「退出时的续连提示」。
//!
//! TUI（`app.rs`）与顺序输出模式（`plain.rs`）各调一次，放一处才不会「一条路径显示会话 id、另一条
//! 忘了」这类静默分叉。本模块无 I/O、不碰终端：`history_lines` / `history_preview` /
//! `session_summary` 都是纯函数可直接单测。

use crate::session_rt::UNTITLED;
use crate::tui::sink::{first_line, input_preview};
use crate::tui::state::{LineKind, OutLine};
use virlen_core::agent::types::{Message, Session};

/// 顺序输出模式（`--no-tui`）列几条会话：那里**不能滚动**，列多了会刷满一屏
///
/// TUI 的两个清单（`/sessions` 面板、侧边栏）不再用它：两者都能滚 / 能搜，
/// 截断到固定条数就是「库里的会话看得到却永远翻不到」。
pub(crate) const SESSION_LIST_MAX: usize = 10;

/// 顺序输出模式下打几条历史摘要（TUI **不用**这个数：它按分页窗口显示完整消息）
pub(crate) const HISTORY_PREVIEW: usize = 5;

/// 单行摘要最多显示的字符数（预览是「一眼看清」，不是把整段历史重放一遍）
const PREVIEW_CHARS: usize = 120;

/// 一段历史消息 → transcript 行（**完整内容**，不是一行摘要）。
///
/// 这是 TUI「打开会话就看到真实对话」的转换点：按角色映射成与实时消息**同一种**行
/// （`User` / `Assistant` / 工具行），于是历史与本次进程新说的话长得一样 ——
/// 早先那套 `[你]/[AI]` 单行摘要既看不清正文，也看不出工具调用。
pub(crate) fn history_lines(messages: &[Message]) -> Vec<OutLine> {
    let mut out = Vec::new();
    for m in messages {
        push_message_lines(&mut out, m);
    }
    // 用户主动加载的历史一律钉住（contract-v5）：下一次 `push` 的裁剪不能把刚读出来的内容丢掉
    for l in &mut out {
        l.pinned = true;
    }
    out
}

/// 一条消息 → 可能多行（助手消息 = 正文 + 每个工具调用各一行）
fn push_message_lines(out: &mut Vec<OutLine>, m: &Message) {
    let text = m.text_content();
    let text = text.trim_end();
    match m.role.as_str() {
        "user" => {
            if !text.trim().is_empty() {
                out.push(OutLine::new(LineKind::User, text.to_string()));
            }
        }
        "assistant" => {
            // 思考（产品 PE）：历史里也要有这一行 —— 否则「刚跑完」与「重开会话」长得不一样
            // （与工具块同一条口径：同一个投影）
            if let Some(reasoning) = m.reasoning_content.as_deref() {
                if !reasoning.trim().is_empty() {
                    out.push(OutLine::new(LineKind::Thinking, String::new()).with_body(reasoning));
                }
            }
            if !text.trim().is_empty() {
                out.push(OutLine::new(LineKind::Assistant, text.to_string()));
            }
            // 工具调用：用「已完成」图标（历史里没有「运行中」可言），入参与实时工具行同一个预览函数
            for call in m.tool_calls.as_deref().unwrap_or(&[]) {
                out.push(OutLine::with_detail(
                    LineKind::ToolOk,
                    call.name.clone(),
                    input_preview(Some(&call.input)),
                ));
            }
        }
        "tool" => {
            let preview = first_line(text, PREVIEW_CHARS);
            if !preview.is_empty() {
                // 口径（产品方案 §1.3）：「刚跑完」与「重开会话」必须是同一个块 —— 历史也要带全文，
                // 否则切走再切回来、展开按钮就没了（README 里那句「同一个块」不靠巧合）
                let line = OutLine::with_detail(
                    LineKind::ToolOutput,
                    preview,
                    {
                        let mut d = format!(
                            "{} · {} 字符",
                            if m.is_error.unwrap_or(false) {
                                "failed"
                            } else {
                                "ok"
                            },
                            crate::tui::state::count(text.chars().count() as u64)
                        );
                        // 耗时来自引擎落的 `elapsedMs`：与实时路径同一个字段、同一个格式
                        if let Some(ms) = m.elapsed_ms.and_then(|v| u64::try_from(v).ok()) {
                            d.push_str(" · ");
                            d.push_str(&crate::tui::state::elapsed_text(ms));
                        }
                        d
                    },
                );
                // 差异块同样从 `uiData` 解（与实时事件**同一个** 解析器）—— 切走再回来，
                // `edit_file` 仍能展开看 diff
                let blocks = crate::diff::parse_edit_ui_data(m.ui_data.as_ref());
                // 统计写在**调用行**上（与实时路径同一个位置：`✓ edit_file  src/foo.rs  3 处 · +18/-6`）
                let suffix = crate::diff::summary_suffix(m.ui_data.as_ref(), &blocks);
                if !suffix.is_empty() {
                    if let Some(call) = out.iter_mut().rfind(|l| l.kind == LineKind::ToolOk) {
                        if !call.detail.is_empty() {
                            call.detail.push_str("  ");
                        }
                        call.detail.push_str(&suffix);
                    }
                }
                out.push(line.with_body(text.to_string()).with_blocks(blocks));
            }
        }
        // 压缩产物：它不是「用户说的话」，要让人知道这一条是摘要
        "summary" => out.push(OutLine::new(
            LineKind::Notice,
            format!("—— 上下文摘要 ——\n{}", text),
        )),
        // 图片占位不是给人看的消息（与前端列表一致：跳过）
        "vision_image" => {}
        other => {
            let preview = first_line(text, PREVIEW_CHARS);
            if !preview.is_empty() {
                out.push(OutLine::new(
                    LineKind::Notice,
                    format!("[{}] {}", other, preview),
                ));
            }
        }
    }
}

/// 顺序输出模式的「历史摘要」：最近 `max` 条、最旧在前（保持时序），一条一行。
///
/// 与 TUI 分开是因为文本模式**不能滚动**：把整段历史打一遍会把终端刷满（真正要看的那轮就滚没了），
/// 所以这里给的是「带条数说明的摘要」而不是完整消息（完整消息请用 TUI 或 `virlen-cli session show`）。
/// `total` 是会话在库里的总条数（调用方从 `SessionRuntime::messages_total` 拿）：`messages` 只是尾部窗口。
pub(crate) fn history_preview(messages: &[Message], total: usize, max: usize) -> Vec<OutLine> {
    if messages.is_empty() || max == 0 {
        return Vec::new();
    }
    let start = messages.len().saturating_sub(max);
    let shown = &messages[start..];
    let mut out = Vec::with_capacity(shown.len() + 1);
    // 表头写明「取了几条 / 一共几条」：用户才知道上面看到的不是全部历史
    out.push(OutLine::new(
        LineKind::Notice,
        format!(
            "—— 历史预览：最近 {} 条 / 共 {} 条 ——",
            shown.len(),
            total.max(shown.len())
        ),
    ));
    out.extend(shown.iter().map(preview_line));
    out
}

/// 退出时的续连提示（两种模式共用）。
///
/// 会话 id 完整给出（不截断）：它要能被直接复制回命令行 —— 与状态行里只显示前 8 位的 `short_id` 是两种
/// 用途，不要图省事合并。
pub(crate) fn resume_hint(session_id: &str) -> String {
    format!(
        "[chat] 会话 id: {id}\n[chat] 续连本会话: virlen-cli chat --session {id}",
        id = session_id
    )
}

/// 一条消息 → 一行预览
fn preview_line(m: &Message) -> OutLine {
    let (kind, label) = role_label(&m.role);
    OutLine::new(kind, format!("[{}] {}", label, preview_body(m)))
}

/// 角色 → （着色 + 前缀）。称呼与桌面端一致（`你` / `AI`）。
fn role_label(role: &str) -> (LineKind, &str) {
    match role {
        "user" => (LineKind::User, "你"),
        "assistant" => (LineKind::Assistant, "AI"),
        "tool" => (LineKind::ToolOutput, "工具"),
        "system" => (LineKind::Notice, "系统"),
        other => (LineKind::Notice, other),
    }
}

/// 消息的**单行**摘要：正文压平 + 截断；正文为空时退回工具调用 / 占位。
///
/// 「正文为空」不是罕见情况：纯工具调用的助手消息（只有 `tool_calls`、没有 text）也会落库，
/// 直接取 `text_content()` 会得到空串 —— 那样预览里会出现一行光秃秃的 `[AI]`，看不出发生过什么。
fn preview_body(m: &Message) -> String {
    let flat = first_line(&m.text_content(), PREVIEW_CHARS);
    if !flat.is_empty() {
        return flat;
    }
    let names: Vec<&str> = m
        .tool_calls
        .as_deref()
        .unwrap_or(&[])
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    if names.is_empty() {
        "（空）".to_string()
    } else {
        format!("（调用工具 {}）", names.join("、"))
    }
}

// ==================== 会话清单 / 选择面板（`/sessions`） ====================

/// 会话标题的展示值（新会话还没有标题 → 占位）。
///
/// 三处（header / `/sessions` 清单 / 切换提示）都用它，免得一处显示 `(未命名)`、另一处空白。
pub(crate) fn session_title(s: &Session) -> &str {
    let t = s.title.trim();
    if t.is_empty() {
        UNTITLED
    } else {
        t
    }
}

/// 会话清单 / 选择面板里的一行摘要：`标题 | 相对时间 | 模型[ | 当前]`。
///
/// `label` = 顺序输出模式那一列与 TUI 选择面板的选项文本共用同一份 —— 两种界面对「这个会话叫什么、
/// 什么时候用过」不可能给出不同答案。分隔符用 ASCII `|`：`·` 是**歧义宽度**字符，在 CJK 字体下
/// 会被终端按 2 列推进，面板选项会被推过右边界（见 `view/mod.rs` 约定 #3）。
///
/// `title` 为空（新会话还没标题）时由调用方先换掉；这里不做猜测。
pub(crate) fn session_summary(
    title: &str,
    model: &str,
    updated_at: i64,
    now: i64,
    current: bool,
) -> String {
    let mut s = format!("{} | {}", title, relative_time(updated_at, now));
    if !model.trim().is_empty() {
        s.push_str(" | ");
        s.push_str(model.trim());
    }
    if current {
        s.push_str(" | 当前");
    }
    s
}

/// 毫秒时间戳 → 相对时间（`刚刚` / `3 分钟前` / `2 小时前` / `5 天前`，超过一个月给日期）。
///
/// 为什么不用绝对时间：选择会话时用户脑子里想的是「刚才那个」而不是「2026-07-12 14:03」。
/// 时钟回拨（`updated_at` 在未来）按 `刚刚` 处理，不输出负号。
pub(crate) fn relative_time(updated_at: i64, now: i64) -> String {
    const MIN: i64 = 60_000;
    let d = now.saturating_sub(updated_at).max(0);
    if d < MIN {
        "刚刚".to_string()
    } else if d < 60 * MIN {
        format!("{} 分钟前", d / MIN)
    } else if d < 24 * 60 * MIN {
        format!("{} 小时前", d / (60 * MIN))
    } else if d < 30 * 24 * 60 * MIN {
        format!("{} 天前", d / (24 * 60 * MIN))
    } else {
        chrono::DateTime::from_timestamp_millis(updated_at)
            .map(|dt| {
                dt.with_timezone(&chrono::Local)
                    .format("%Y-%m-%d")
                    .to_string()
            })
            .unwrap_or_else(|| "-".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_time_buckets() {
        let now = 1_000_000_000_000i64;
        assert_eq!(relative_time(now, now), "刚刚");
        assert_eq!(relative_time(now - 59_000, now), "刚刚");
        assert_eq!(relative_time(now - 3 * 60_000, now), "3 分钟前");
        assert_eq!(relative_time(now - 5 * 3_600_000, now), "5 小时前");
        assert_eq!(relative_time(now - 2 * 86_400_000, now), "2 天前");
        // 时钟回拨（未来时间）不能说「-1 分钟前」
        assert_eq!(relative_time(now + 60_000, now), "刚刚");
        // 超过一个月 → 日期（不是「400 天前」）
        let old = relative_time(now - 400 * 86_400_000, now);
        assert_eq!(old.chars().count(), 10, "应该是 YYYY-MM-DD: {old}");
    }

    /// 选择面板的选项：标题 + 相对时间 + 模型，当前会话带标记；没有歧义宽度字符
    #[test]
    fn session_summary_marks_the_current_one() {
        let now = 1_000_000_000_000i64;
        let s = session_summary("重构 tui 布局", "deepseek-chat", now - 120_000, now, true);
        assert_eq!(s, "重构 tui 布局 | 2 分钟前 | deepseek-chat | 当前");
        let other = session_summary("旧会话", "", now, now, false);
        assert_eq!(other, "旧会话 | 刚刚", "模型为空时不留下多余的分隔符");
        // 面板选项没有边框，一旦出现歧义宽度字符就会被推过右边界
        use unicode_width::UnicodeWidthChar;
        let amb = s
            .chars()
            .filter(|c| UnicodeWidthChar::width_cjk(*c) != UnicodeWidthChar::width(*c))
            .count();
        assert_eq!(amb, 0, "{s}");
    }
}
