//! 正文压缩（本地渲染）
//!
//! 只砍信息密度最低的部分：① 深度思考（`reasoningContent`）整段丢弃（过程性内容，对后续对话价值最
//! 低）；② 工具调用与工具结果压成**每个工具一行摘要**（`name(ok|error), detail`，与 `prune` 共用
//! `condense.rs` 引擎、由 `native_tools::summary::ToolDigest` 生成；见 `prune.rs` 模块头）；
//! ③ 图片块进不了文本 → 降级为占位，该消息做过本地视觉分析则保留分析文本。
//!
//! 用户 / 助手正文一字不删。
//!
//! ⚠️ 产物必须自包含：请求组装会丢掉最后一个 summary 之前的全部消息
//! （`provider::blocks::slice_messages`），所以这里把整段历史渲染成一段纯文本。截断按字符（码点）计
//! （TS 按 UTF-16 码元 → 阈值附近可能差 ±1 字符）；按码点切分不会切出非法字符。

use crate::agent::compress::condense::{condense, CondenseOptions};
use crate::agent::provider::{file_block_to_text, quote_block_to_text, skill_block_to_text};
use crate::agent::types::Message;
use serde_json::Value;

/// 图片块占位（图片本身进不了文本上下文）
const IMAGE_PLACEHOLDER: &str = "[Image]";

/// 压缩结果
#[derive(Debug, Clone)]
pub struct RawCompressResult {
    /// 压缩后的历史文本（写入 summary 消息的 content）
    pub summary: String,
    /// 净省字符数 = Σ(原工具返回 + 工具调用参数) − Σ(摘要行)（供 UI 提示说明）
    pub omitted_chars: usize,
    /// 保留下来的消息块数（0 = 没有任何可保留内容，调用方应按「没有可压缩的消息」处理）
    pub kept_blocks: usize,
}

/// 角色标题（模型可读）—— 与 TS `ROLE_HEADERS` 逐字一致
pub(super) fn role_header(role: &str) -> String {
    match role {
        "user" => "## User".to_string(),
        "assistant" => "## Assistant".to_string(),
        "summary" => "## Earlier summary".to_string(),
        "feedback" => "## Verification feedback".to_string(),
        other => format!("## {}", other),
    }
}

/// 参数对象 → JSON 字符串（非序列化值兜底，**不能**因压缩失败而中断）—— raw / prune 共用
pub(super) fn safe_stringify(input: Option<&Value>) -> String {
    match input {
        None | Some(Value::Null) => "{}".to_string(),
        Some(v) => serde_json::to_string(v).unwrap_or_else(|_| v.to_string()),
    }
}

/// 文本块取值（`{type:"text", text}`）
fn block_text(block: &Value) -> Option<&str> {
    block.get("text").and_then(Value::as_str)
}

/// `tool_result` 块的正文（字符串或 `{type:"text", text}` 块数组）——
/// 两种形态都要读：字符形态是 OpenAI / 落库消息的主形态，数组形态是 Anthropic 形态
pub(super) fn tool_result_text(block: &Value) -> String {
    match block.get("content") {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(parts)) => parts
            .iter()
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// 消息 content → 纯文本（对齐 TS `contentToText`）
///
/// 正文（text 块）一字不删；file / quote / skill 块复用协议层共用的降级函数，
/// 保证「压缩后的历史」与「消息直接发给模型时」看到同一套文本形式。
///
/// `skip_tool_blocks`：`tool_use` / `tool_result` 块是否跳过 —— 摘要引擎（`condense.rs`）渲染块正文时
/// 为 `true`（工具调用与结果不并入正文，由摘要行单独渲染）；读 `role="tool"` 消息原文时为 `false`
///（工具结果正文就是它的 content）。
pub(super) fn content_to_text_filtered(msg: &Message, skip_tool_blocks: bool) -> String {
    let parts: Vec<String> = match &msg.content {
        Value::String(s) => return s.clone(),
        Value::Array(blocks) => {
            let mut parts: Vec<String> = Vec::new();
            // 视觉分析结果属于消息级、不该在多张图片时重复膨胀，只挂在第一张图上
            let mut vision_used = false;
            let vision_text = msg.image_vision_analyze_result.as_deref().unwrap_or("");
            for block in blocks {
                match block.get("type").and_then(Value::as_str) {
                    Some("text") => parts.push(block_text(block).unwrap_or("").to_string()),
                    Some("file") => parts.push(file_block_to_text(block)),
                    Some("quote") => parts.push(quote_block_to_text(block)),
                    Some("skill") => parts.push(skill_block_to_text(block)),
                    Some("tool_result") => {
                        if !skip_tool_blocks {
                            parts.push(tool_result_text(block));
                        }
                    }
                    Some("tool_use") => {
                        if !skip_tool_blocks {
                            let name = block.get("name").and_then(Value::as_str).unwrap_or("");
                            parts.push(format!(
                                "- [tool call] {}: {}",
                                name,
                                safe_stringify(block.get("input"))
                            ));
                        }
                    }
                    Some("image_url") => {
                        if !vision_text.is_empty() && !vision_used {
                            vision_used = true;
                            parts.push(format!("{}\n{}", IMAGE_PLACEHOLDER, vision_text));
                        } else {
                            parts.push(IMAGE_PLACEHOLDER.to_string());
                        }
                    }
                    // 未知块类型：TS 的 switch 无 default → 同样跳过
                    _ => {}
                }
            }
            parts
        }
        _ => Vec::new(),
    };
    parts
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// 是否有图片块（决定要不要加占位说明）
pub(super) fn has_image_block(messages: &[Message]) -> bool {
    messages.iter().any(|m| match &m.content {
        Value::Array(blocks) => blocks
            .iter()
            .any(|b| b.get("type").and_then(Value::as_str) == Some("image_url")),
        _ => false,
    })
}

/// 头部说明的统一格式（`# Conversation history` + 若干 `> note`）—— 摘要引擎共用的外壳
pub(super) fn preamble(notes: &[String]) -> String {
    format!(
        "# Conversation history\n\n{}",
        notes
            .iter()
            .map(|n| format!("> {}", n))
            .collect::<Vec<_>>()
            .join("\n")
    )
}

/// 头部说明第一句（与 prune 的差异只有这一句：思考是 removed 还是 kept）
const LEAD_NOTE: &str = "Locally compressed historical context: reasoning content removed; user and assistant messages kept verbatim; tool calls and results condensed to one-line digests.";

/// 把历史消息渲染成一段自包含的纯文本（正文压缩的核心；丢弃思考、工具压成摘要行）
///
/// `messages` 应是**已切片**的压缩输入（调用方先用 `compress::compress_slice` 取
/// 「最后一个 summary 起算」的区间）。
pub fn build_raw_summary(messages: &[Message]) -> RawCompressResult {
    let out = condense(
        messages,
        &CondenseOptions {
            keep_reasoning: false,
            lead_note: LEAD_NOTE,
        },
    );
    RawCompressResult {
        summary: out.summary,
        omitted_chars: out.omitted_chars,
        kept_blocks: out.kept_blocks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::types::ToolUseContent;
    use serde_json::json;

    fn msg(role: &str, content: Value) -> Message {
        Message {
            id: "m".into(),
            role: role.into(),
            content,
            timestamp: 0,
            ..Default::default()
        }
    }

    fn tool_call(id: &str, name: &str, input: Value) -> ToolUseContent {
        ToolUseContent {
            type_: "tool_use".into(),
            id: id.into(),
            name: name.into(),
            input,
        }
    }

    /// 正文一字不删 —— 这是正文压缩与「删掉历史」的根本区别
    #[test]
    fn keeps_user_and_assistant_text_verbatim() {
        let out = build_raw_summary(&[
            msg("user", json!("请解释 E:/a/b 这个目录")),
            msg("assistant", json!("它是一段很长的正文……")),
        ]);
        assert!(out.summary.contains("## User\n请解释 E:/a/b 这个目录"));
        assert!(out.summary.contains("## Assistant\n它是一段很长的正文……"));
        assert_eq!(out.omitted_chars, 0);
        assert!(out.summary.starts_with("# Conversation history"));
        assert_eq!(out.kept_blocks, 2);
    }

    /// 深度思考整段丢弃（连占位都不写）
    #[test]
    fn drops_reasoning_content_entirely() {
        let mut m = msg("assistant", json!("正文"));
        m.reasoning_content = Some("很长很长的思考过程".repeat(50));
        let out = build_raw_summary(&[m]);
        assert!(!out.summary.contains("思考过程"));
        assert!(!out.summary.contains("### Thinking"));
        assert!(out.summary.contains("正文"));
    }

    /// 工具调用与工具结果压成 `### Tools` 的一行摘要（与 prune 同一套 `ToolDigest`）
    #[test]
    fn condenses_tool_result_to_digest_line() {
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call("c1", "read_file", json!({ "path": "a.txt" }))]);
        let mut tool = msg("tool", json!("H".repeat(5000)));
        tool.tool_call_id = Some("c1".into());

        let out = build_raw_summary(&[assistant, tool]);
        assert!(out.summary.contains("### Tools"), "{}", out.summary);
        assert!(
            out.summary.contains("- read_file(ok), a.txt"),
            "{}",
            out.summary
        );
        assert!(!out.summary.contains("HHHH"), "工具原文不进摘要");
        assert!(out.summary.contains("reasoning content removed"));
        assert!(out.summary.contains("condensed to one-line digests"));
        // 净省 = 原参数 + 原结果 − 摘要行字符
        let digest_line = "read_file(ok), a.txt";
        let original = "{\"path\":\"a.txt\"}".chars().count() + 5000;
        assert_eq!(out.omitted_chars, original - digest_line.chars().count());
        assert!(out.summary.contains("Condensed "));
        assert_eq!(out.kept_blocks, 1);
    }

    /// 工具参数不再原样写进摘要（内容再长也只剩一行摘要）
    #[test]
    fn long_tool_args_do_not_leak_into_summary() {
        let mut m = msg("assistant", json!("ok"));
        m.tool_calls = Some(vec![tool_call(
            "c1",
            "write_file",
            json!({ "path": "b.ts", "content": "x".repeat(1000) }),
        )]);
        let out = build_raw_summary(&[m]);
        assert!(
            out.summary.contains("- write_file(error), no result recorded"),
            "{}",
            out.summary
        );
        assert!(!out.summary.contains("xxxx"), "参数原文不进摘要");
        assert!(out.omitted_chars > 0);
    }

    /// 工具结果出错时状态为 `(error)` + 原文首行（孤儿结果 → `unknown_tool`）
    #[test]
    fn marks_error_tool_result() {
        let mut tool = msg("tool", json!("boom"));
        tool.is_error = Some(true);
        let out = build_raw_summary(&[tool]);
        assert!(out.summary.contains("## Tool result"), "{}", out.summary);
        assert!(out.summary.contains("unknown_tool(error), boom"), "{}", out.summary);
    }

    /// 图片块 → 占位；做过本地视觉分析则保留分析文本，且只挂第一张图
    #[test]
    fn images_become_placeholders_with_vision_text_once() {
        let mut m = msg(
            "user",
            json!([
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAA" } },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,BBB" } }
            ]),
        );
        m.image_vision_analyze_result = Some("图里有一只猫".into());
        let out = build_raw_summary(&[m]);
        assert_eq!(out.summary.matches("[Image]").count(), 2);
        assert_eq!(out.summary.matches("图里有一只猫").count(), 1);
        assert!(out.summary.contains("Images are represented as placeholders"));
    }

    /// file / quote / skill 块复用协议层降级函数（保证两侧文本形式一致）
    #[test]
    fn reuses_protocol_block_text() {
        let m = msg(
            "user",
            json!([
                { "type": "file", "path": "E:/a/b.txt", "isDir": false },
                { "type": "skill", "name": "s1", "path": "E:/s", "content": "SKILL 正文" }
            ]),
        );
        let out = build_raw_summary(&[m]);
        assert!(out.summary.contains("[User attached file] E:/a/b.txt"));
        assert!(out.summary.contains("[Skill]\nName: s1"));
        assert!(out.summary.contains("SKILL 正文"));
    }

    /// 多轮之间用空行分隔，且段落顺序与输入一致（模型读起来像一段按时间排的历史）
    #[test]
    fn joins_blocks_in_order_with_blank_line() {
        let out = build_raw_summary(&[msg("user", json!("一")), msg("assistant", json!("二"))]);
        let user = out.summary.find("## User").unwrap();
        let assistant = out.summary.find("## Assistant").unwrap();
        assert!(user < assistant);
        assert!(out.summary.contains("一\n\n## Assistant"));
    }

    /// `role="tool"` 的 content 是数组形态（`tool_result` 块，内层 text 块数组）时正文不得丢失
    #[test]
    fn tool_message_with_array_content_keeps_result_text() {
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call("c1", "mcp__srv__tool", json!({}))]);
        let mut tool = msg(
            "tool",
            json!([{
                "type": "tool_result",
                "content": [{ "type": "text", "text": "first line\nsecond line" }]
            }]),
        );
        tool.tool_call_id = Some("c1".into());

        let out = build_raw_summary(&[assistant, tool]);
        assert!(
            out.summary.contains("mcp__srv__tool(ok), first line (+12 chars)"),
            "{}",
            out.summary
        );
        assert!(!out.summary.contains("no result recorded"), "{}", out.summary);
    }
}
