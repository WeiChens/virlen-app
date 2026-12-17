//! 工具剪枝（`prune`）—— 清掉工具调用与工具返回，保留用户消息、助手正文与思考。
//!
//! 与 `raw`（正文压缩）的分工（见 `raw.rs` 模块头）：
//! - `raw`：**丢弃**深度思考，工具参数 / 结果**截断保留**（正文一字不删）；
//! - `prune`：**保留**深度思考（`reasoning_content`），工具调用与工具结果**整段删除**。
//!
//! 为什么仍渲染成一条 `summary` 文本：压缩的生效机制是 `compactions` 遮罩把区间替换成
//! summary（`agent::context::apply_compaction_masks`），本模块只负责产出那条 summary 的正文；
//! 旧消息仍留在库里（检索 / 已压缩区间照旧）。
//!
//! ⚠️ 产物必须自包含：请求组装会丢掉最后一个 summary 之前的全部消息。
//! 思考写进文本而不是走原消息字段，是为了避开 Anthropic 回传 thinking 块必须带签名的限制
//! （我们没有签名，见 `agent::llm_round::with_assistant_prefix` 的同一条说明）。

use crate::agent::compress::raw::{
    content_to_text_filtered, has_image_block, preamble, role_header, safe_stringify,
};
use crate::agent::types::Message;

/// 工具剪枝的压缩产物
#[derive(Debug, Clone)]
pub struct PruneCompressResult {
    /// 压缩后的历史文本（写入 summary 消息的 content）
    pub summary: String,
    /// 被清除的工具调用 + 工具结果的总字符数（供 UI 提示说明）
    pub omitted_chars: usize,
    /// 保留下来的消息块数（0 = 没有任何可保留内容，调用方应按「没有可压缩的消息」处理）
    pub kept_blocks: usize,
}

/// 一条消息 content 的字符数（按 `raw` 的文本形态计；只用于「清除了多少」的提示量）
fn content_chars(msg: &Message) -> usize {
    content_to_text_filtered(msg, false).chars().count()
}

/// content 数组里的 `tool_use` / `tool_result` 块被清除的字符数。
///
/// 取「带工具块 − 跳过工具块」两种渲染的差：content 可能是数组也可能是字符串，
/// 两种形态都走 `content_to_text_filtered` 同一份实现，不在这里另列块类型去猜
/// （只数结构化的 `tool_calls` 会漏掉它们 → 清了东西却报 0）。
fn dropped_block_chars(msg: &Message) -> usize {
    content_chars(msg).saturating_sub(content_to_text_filtered(msg, true).chars().count())
}

/// 把历史消息渲染成一段自包含的纯文本（工具剪枝的核心）。
///
/// `messages` 应是**已切片**的压缩输入（调用方先用 `compress::compress_slice` 取
/// 「最后一个 summary 起算」的区间）。
pub fn build_prune_summary(messages: &[Message]) -> PruneCompressResult {
    let mut blocks: Vec<String> = Vec::new();
    let mut omitted_chars = 0usize;

    for msg in messages {
        match msg.role.as_str() {
            // 工具返回：整条清除（工具输出通常是历史里最大的一块）
            "tool" => {
                omitted_chars += content_chars(msg);
                continue;
            }
            // 助手：保留思考与正文，丢掉 tool_calls
            "assistant" => {
                // 工具调用分两处：结构化的 `tool_calls` 与 content 数组里的 `tool_use` 块
                // （后者由 `content_to_text_filtered(.., true)` 跳过，按渲染差计）
                omitted_chars += dropped_block_chars(msg);
                if let Some(tcs) = &msg.tool_calls {
                    for tc in tcs {
                        omitted_chars += tc.name.chars().count()
                            + safe_stringify(Some(&tc.input)).chars().count();
                    }
                }
                let thinking = msg.reasoning_content.as_deref().unwrap_or("").trim();
                let body = content_to_text_filtered(msg, true);
                let body = body.trim();
                // 纯工具轮（只有 tool_calls、没有正文也没有思考）：整条丢弃
                if thinking.is_empty() && body.is_empty() {
                    continue;
                }
                let mut lines = vec![role_header("assistant")];
                if !thinking.is_empty() {
                    lines.push("### Thinking".to_string());
                    lines.push(thinking.to_string());
                }
                if !body.is_empty() {
                    if !thinking.is_empty() {
                        lines.push("### Response".to_string());
                    }
                    lines.push(body.to_string());
                }
                blocks.push(lines.join("\n"));
            }
            // 其它角色（user / summary / feedback / vision_image …）：沿用 raw 的渲染，
            // 只是同样跳过 content 里的 tool_use / tool_result 块
            _ => {
                // content 数组里的 `tool_result` 块同样被清掉，也要计入 omitted_chars
                omitted_chars += dropped_block_chars(msg);
                let body = content_to_text_filtered(msg, true);
                // 去掉工具块后没有正文（空串 / 空数组 / 纯空白 / 只有 tool_result 块）→ 整条丢弃。
                // 不能推一个只剩角色标题的空块：那会让 kept_blocks 失真，绕过调用方的
                // 「kept_blocks == 0 → Err」护栏（切片全是空消息 + 工具轮时会产出只剩 preamble
                // 的 summary = 把历史清空）
                if body.trim().is_empty() {
                    continue;
                }
                blocks.push(format!("{}\n{}", role_header(&msg.role), body));
            }
        }
    }

    let mut notes = vec![
        "Tool calls and tool results removed; user and assistant messages kept verbatim; assistant reasoning kept."
            .to_string(),
    ];
    if has_image_block(messages) {
        notes.push(
            "Images are represented as placeholders (analysis text kept when available).".to_string(),
        );
    }
    if omitted_chars > 0 {
        notes.push(format!(
            "Removed {} characters of tool data in total.",
            omitted_chars
        ));
    }
    let summary = std::iter::once(preamble(&notes))
        .chain(blocks.iter().cloned())
        .collect::<Vec<_>>()
        .join("\n\n");

    PruneCompressResult {
        summary,
        omitted_chars,
        kept_blocks: blocks.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::types::ToolUseContent;
    use serde_json::{json, Value};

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

    /// 核心语义：保留用户消息 / 助手正文 / 思考，清除工具调用与工具返回
    #[test]
    fn keeps_user_text_reasoning_and_response_drops_tool_segments() {
        let mut assistant = msg("assistant", json!("我先读文件。"));
        assistant.reasoning_content = Some("需要先看 a.ts 的接口".into());
        assistant.tool_calls = Some(vec![tool_call("c1", "read_file", json!({ "path": "a.ts" }))]);
        let mut tool = msg("tool", json!("export function hello() { /* 很长 */ }"));
        tool.tool_call_id = Some("c1".into());
        // 纯工具轮：只有 tool_calls，没有正文也没有思考 → 整条丢弃
        let mut bare = msg("assistant", json!(""));
        bare.tool_calls = Some(vec![tool_call("c2", "write_file", json!({ "path": "b.ts" }))]);
        let mut tool2 = msg("tool", json!("ok"));
        tool2.tool_call_id = Some("c2".into());
        let final_reply = msg("assistant", json!("改好了。"));

        let out = build_prune_summary(&[
            msg("user", json!("把 a.ts 改一下")),
            assistant,
            tool,
            bare,
            tool2,
            final_reply,
        ]);

        // 保留
        assert!(out.summary.contains("## User\n把 a.ts 改一下"));
        assert!(out.summary.contains("### Thinking\n需要先看 a.ts 的接口"));
        assert!(out.summary.contains("我先读文件。"));
        assert!(out.summary.contains("### Response\n我先读文件。"));
        assert!(out.summary.contains("改好了。"));
        // 清除
        assert!(!out.summary.contains("tool call"), "工具调用不得出现：{}", out.summary);
        assert!(!out.summary.contains("read_file"));
        assert!(!out.summary.contains("write_file"));
        assert!(!out.summary.contains("export function hello"));
        // 纯工具轮整条丢弃（不留空的 `## Assistant` 块）
        assert_eq!(out.kept_blocks, 3, "user + 助手(带正文) + 最终回复");
        // 被清除的字符量显式写出
        assert!(out.omitted_chars > 0);
        assert!(out.summary.contains("characters of tool data in total"));
    }

    /// 没有思考的助手消息：不加 `### Thinking` / `### Response` 标题
    #[test]
    fn plain_assistant_has_no_thinking_or_response_headers() {
        let out = build_prune_summary(&[msg("assistant", json!("直接回答"))]);
        assert!(out.summary.contains("## Assistant\n直接回答"));
        assert!(!out.summary.contains("### Thinking"));
        assert!(!out.summary.contains("### Response"));
    }

    /// content 数组里的 tool_use / tool_result 块同样要清除
    #[test]
    fn strips_tool_blocks_inside_content_array() {
        let m = msg(
            "assistant",
            json!([
                { "type": "text", "text": "正文" },
                { "type": "tool_use", "id": "c1", "name": "read_file", "input": { "path": "a" } }
            ]),
        );
        let out = build_prune_summary(&[m]);
        assert!(out.summary.contains("正文"));
        assert!(!out.summary.contains("read_file"));
        assert!(!out.summary.contains("[tool call]"));
    }

    /// 历史 summary 保留（二次压缩叠加）与图片占位（与 raw 同一套降级）
    #[test]
    fn keeps_earlier_summary_and_image_placeholder() {
        let mut m = msg(
            "user",
            json!([{ "type": "image_url", "image_url": { "url": "data:image/png;base64,AAA" } }]),
        );
        m.image_vision_analyze_result = Some("图里有个按钮".into());
        let out = build_prune_summary(&[msg("summary", json!("旧摘要")), m]);
        assert!(out.summary.contains("## Earlier summary\n旧摘要"));
        assert!(out.summary.contains("[Image]"));
        assert!(out.summary.contains("图里有个按钮"));
        assert!(out.summary.contains("Images are represented as placeholders"));
    }

    /// 没有任何可保留内容 → kept_blocks = 0（调用方据此报「没有可压缩的消息」）
    #[test]
    fn no_kept_content_reports_zero_blocks() {
        let mut tool = msg("tool", json!("结果"));
        tool.tool_call_id = Some("c1".into());
        let out = build_prune_summary(&[tool]);
        assert_eq!(out.kept_blocks, 0);
    }

    /// 去掉工具块后没有正文的非助手消息（空串 / 空数组 / 纯空白 / 只有 tool_result 块）
    /// **不得**产出只剩角色标题的空块 —— 否则 kept_blocks 失真、调用方的
    /// 「kept_blocks == 0 → Err」护栏被绕过（只剩 preamble 的 summary = 清空历史）
    #[test]
    fn empty_messages_after_pruning_do_not_count_as_kept_blocks() {
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call("c1", "read_file", json!({ "path": "a.ts" }))]);
        let mut tool = msg("tool", json!("结果"));
        tool.tool_call_id = Some("c1".into());
        let out = build_prune_summary(&[
            msg("user", json!("")),
            msg("user", json!([])),
            msg("user", json!("   ")),
            msg("user", json!([{ "type": "text", "text": "" }])),
            msg("user", json!([{ "type": "tool_result", "content": "工具结果块" }])),
            assistant,
            tool,
        ]);
        assert_eq!(out.kept_blocks, 0, "全是空消息 + 工具轮，应无可保留内容：{}", out.summary);
        assert!(
            !out.summary.contains("## User"),
            "不得留下空标题块：{}",
            out.summary
        );
    }

    /// content 数组里的 `tool_use` / `tool_result` 块被清除时同样计入 omitted_chars
    /// （只数结构化的 `tool_calls` 会漏掉它们 → 清了东西却报 0）
    #[test]
    fn omitted_chars_counts_content_array_tool_blocks() {
        let assistant = msg(
            "assistant",
            json!([
                { "type": "text", "text": "正文" },
                { "type": "tool_use", "id": "c1", "name": "read_file", "input": { "path": "a" } }
            ]),
        );
        let user = msg(
            "user",
            json!([
                { "type": "text", "text": "看这个" },
                { "type": "tool_result", "content": "很长很长的工具返回" }
            ]),
        );
        let out = build_prune_summary(&[assistant, user]);
        assert!(out.omitted_chars > 0, "实际: {}", out.omitted_chars);
        assert!(out.summary.contains("正文"));
        assert!(out.summary.contains("看这个"));
        assert!(!out.summary.contains("read_file"));
        assert!(!out.summary.contains("很长很长的工具返回"));
        assert!(out.summary.contains("characters of tool data in total"));
    }
}
