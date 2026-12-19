//! 工具剪枝（`prune`）—— 把工具调用 / 工具结果压成**每个工具一行摘要**，保留用户消息、助手正文与思考。
//!
//! 渲染引擎与 `raw`（正文压缩）**共用**（`condense.rs`）：两者都把每一对 `tool_call` /
//! `tool_result` 压成一行 `name(ok|error), detail`（detail 由 `native_tools::summary::ToolDigest`
//! 按工具生成），挂到发起该调用的 assistant 块下的 `### Tools`。唯一区别是**思考**：
//! - `raw`：丢弃深度思考（`reasoning_content`）；
//! - `prune`：保留深度思考（以 `### Thinking` 写进 summary 文本，不碰 Anthropic thinking 块需签名的
//!   限制，见 `agent::llm_round::with_assistant_prefix` 的同一条说明）。
//!
//! 为什么仍渲染成一条 `summary` 文本：压缩的生效机制是 `compactions` 遮罩把区间替换成
//! summary（`agent::context::apply_compaction_masks`），本模块只负责产出那条 summary 的正文；
//! 旧消息仍留在库里（检索 / 已压缩区间照旧）。
//!
//! ⚠️ 产物必须自包含：请求组装会丢掉最后一个 summary 之前的全部消息。

use crate::agent::compress::condense::{condense, CondenseOptions};
use crate::agent::types::Message;

/// 工具剪枝的压缩产物
#[derive(Debug, Clone)]
pub struct PruneCompressResult {
    /// 压缩后的历史文本（写入 summary 消息的 content）
    pub summary: String,
    /// 净省字符数 = Σ(原工具返回 + 工具调用参数) − Σ(摘要行)（供 UI 提示说明）
    pub omitted_chars: usize,
    /// 保留下来的消息块数（0 = 没有任何可保留内容，调用方应按「没有可压缩的消息」处理）
    pub kept_blocks: usize,
}

/// 头部说明第一句（与 raw 的差异只有思考是 kept 还是 removed）
const LEAD_NOTE: &str = "Tool calls and tool results are condensed to one-line digests; user and assistant messages kept verbatim; assistant reasoning kept.";

/// 把历史消息渲染成一段自包含的纯文本（工具剪枝的核心；保留思考）。
///
/// `messages` 应是**已切片**的压缩输入（调用方先用 `compress::compress_slice` 取
/// 「最后一个 summary 起算」的区间）。
pub fn build_prune_summary(messages: &[Message]) -> PruneCompressResult {
    let out = condense(
        messages,
        &CondenseOptions {
            keep_reasoning: true,
            lead_note: LEAD_NOTE,
        },
    );
    PruneCompressResult {
        summary: out.summary,
        omitted_chars: out.omitted_chars,
        kept_blocks: out.kept_blocks,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::compress::raw::safe_stringify;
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

    fn read_file_ui(path: &str, start: i64, end: i64, total: i64) -> Value {
        json!({
            "fullPath": path,
            "startLine": start,
            "endLine": end,
            "totalLines": total,
            "line_count": total,
            "truncated": end < total,
        })
    }

    /// 核心语义：保留用户消息 / 助手正文 / 思考；工具调用与结果变成一行摘要，挂在 owner 块下
    #[test]
    fn condenses_tool_call_and_result_to_one_line() {
        let mut assistant = msg("assistant", json!("我先读文件。"));
        assistant.reasoning_content = Some("需要先看 a.ts 的接口".into());
        assistant.tool_calls = Some(vec![tool_call("c1", "read_file", json!({ "path": "a.ts" }))]);
        let ui = read_file_ui("/w/a.ts", 1, 200, 500);
        let mut tool = msg("tool", json!("export function hello() { /* 很长 */ }"));
        tool.tool_call_id = Some("c1".into());
        tool.ui_data = Some(ui);

        let out = build_prune_summary(&[
            msg("user", json!("把 a.ts 改一下")),
            assistant,
            tool,
        ]);

        assert!(out.summary.contains("## User\n把 a.ts 改一下"));
        assert!(out.summary.contains("### Thinking\n需要先看 a.ts 的接口"));
        assert!(out.summary.contains("### Response\n我先读文件。"));
        assert!(out.summary.contains("### Tools"));
        assert!(
            out.summary.contains("- read_file(ok), /w/a.ts (1-200, all 500)"),
            "摘要行不对：\n{}",
            out.summary
        );
        assert!(!out.summary.contains("export function hello"));
        assert_eq!(out.kept_blocks, 2, "user + assistant(带 Tools)");
        assert!(out.omitted_chars > 0);
        assert!(out.summary.contains("condensed to one-line digests"));
        assert!(out.summary.contains("Condensed "));
    }

    /// 没有思考的助手消息：不加 `### Thinking` / `### Response` 标题
    #[test]
    fn plain_assistant_has_no_thinking_or_response_headers() {
        let out = build_prune_summary(&[msg("assistant", json!("直接回答"))]);
        assert!(out.summary.contains("## Assistant\n直接回答"));
        assert!(!out.summary.contains("### Thinking"));
        assert!(!out.summary.contains("### Response"));
        assert!(!out.summary.contains("### Tools"));
    }

    /// 只有工具调用的 assistant 轮不再整条丢弃（它现在有 `### Tools`）
    #[test]
    fn assistant_turn_with_only_tool_calls_is_kept() {
        let mut bare = msg("assistant", json!(""));
        bare.tool_calls = Some(vec![tool_call("c2", "write_file", json!({ "path": "b.ts" }))]);
        let ui = json!({
            "fullPath": "/w/b.ts",
            "lineCount": 12,
            "byteSize": 340,
            "existed": false,
        });
        let mut tool = msg("tool", json!("File created"));
        tool.tool_call_id = Some("c2".into());
        tool.ui_data = Some(ui);

        let out = build_prune_summary(&[bare, tool]);
        assert_eq!(out.kept_blocks, 1);
        assert!(
            out.summary.contains("## Assistant\n\n### Tools\n- write_file(ok), /w/b.ts (created, 12 lines, 340 B)"),
            "{}",
            out.summary
        );
    }

    /// 失败：`(error)` + errorKind + 路径
    #[test]
    fn failed_tool_uses_error_status_and_error_kind() {
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call("c1", "read_file", json!({ "path": "/w/nope.txt" }))]);
        let mut tool = msg("tool", json!("Error: failed to read file — nope"));
        tool.tool_call_id = Some("c1".into());
        tool.is_error = Some(true);
        tool.ui_data = Some(json!({ "path": "/w/nope.txt", "errorKind": "read_failed" }));

        let out = build_prune_summary(&[assistant, tool]);
        assert!(
            out.summary.contains("read_file(error), /w/nope.txt — read_failed: Error: failed to read file — nope"),
            "{}",
            out.summary
        );
    }

    /// is_error 缺失时按 ui_data.errorKind 推断失败
    #[test]
    fn missing_is_error_falls_back_to_error_kind() {
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call("c1", "write_file", json!({ "path": "x" }))]);
        let mut tool = msg("tool", json!("Error: failed to write file — disk full"));
        tool.tool_call_id = Some("c1".into());
        tool.ui_data = Some(json!({ "path": "x", "errorKind": "write_failed" }));

        let out = build_prune_summary(&[assistant, tool]);
        assert!(out.summary.contains("write_file(error)"), "{}", out.summary);
        assert!(out.summary.contains("write_failed"), "{}", out.summary);
    }

    /// content 数组里的 tool_use / tool_result 块：按 tool_use_id 配对并挂回 owner 块
    #[test]
    fn pairs_content_array_tool_use_and_tool_result() {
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
                { "type": "tool_result", "tool_use_id": "c1", "content": "很长很长的工具返回" }
            ]),
        );
        let out = build_prune_summary(&[assistant, user]);
        assert!(out.summary.contains("正文"));
        assert!(out.summary.contains("看这个"));
        // 无 ui_data → read_file 退到入参（老消息兜底）
        assert!(
            out.summary.contains("read_file(ok), a"),
            "{}",
            out.summary
        );
        assert!(!out.summary.contains("很长很长的工具返回"));
        assert!(!out.summary.contains("tool call"));
        assert!(out.omitted_chars > 0);
        assert!(out.summary.contains("Condensed "));
    }

    /// tool_result 块带 is_error → (error) 状态（无 ui_data 走通用失败摘要）
    #[test]
    fn content_array_tool_result_error_is_marked() {
        let assistant = msg(
            "assistant",
            json!([
                { "type": "tool_use", "id": "c1", "name": "read_file", "input": { "path": "a" } }
            ]),
        );
        let user = msg(
            "user",
            json!([
                { "type": "tool_result", "tool_use_id": "c1", "is_error": true, "content": "boom happened" }
            ]),
        );
        let out = build_prune_summary(&[assistant, user]);
        assert!(
            out.summary.contains("read_file(error), boom happened"),
            "{}",
            out.summary
        );
        assert_eq!(out.kept_blocks, 1, "只有 assistant 块（user 全是工具块）");
    }

    /// 孤儿 tool 消息（找不到调用站点）→ `unknown_tool` + 通用摘要
    #[test]
    fn orphan_tool_result_uses_unknown_tool() {
        let mut tool = msg("tool", json!("结果"));
        tool.tool_call_id = Some("c1".into());
        let out = build_prune_summary(&[tool]);
        assert!(out.summary.contains("unknown_tool(ok), 结果"), "{}", out.summary);
        assert_eq!(out.kept_blocks, 1);
    }

    /// 有调用、没结果 → `name(error), no result recorded`（普通缺失与 __SHELVED__ 同此）
    #[test]
    fn call_without_result_is_marked_no_result_recorded() {
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call("c1", "read_file", json!({ "path": "a" }))]);
        let out = build_prune_summary(&[assistant]);
        assert!(
            out.summary.contains("read_file(error), no result recorded"),
            "{}",
            out.summary
        );

        let mut assistant2 = msg("assistant", json!(""));
        assistant2.tool_calls = Some(vec![tool_call("c2", "read_file", json!({ "path": "a" }))]);
        let mut shelved = msg("tool", json!("__SHELVED__"));
        shelved.tool_call_id = Some("c2".into());
        let out2 = build_prune_summary(&[assistant2, shelved]);
        assert!(
            out2.summary.contains("read_file(error), no result recorded"),
            "{}",
            out2.summary
        );
    }

    /// MCP / 外部工具名（不在 39 个原生工具里）走通用摘要
    #[test]
    fn mcp_external_tool_uses_generic_summary() {
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call("c1", "mcp__srv__tool", json!({}))]);
        let mut tool = msg("tool", json!("first line\nsecond line\nthird line"));
        tool.tool_call_id = Some("c1".into());
        let out = build_prune_summary(&[assistant, tool]);
        assert!(
            out.summary.contains("mcp__srv__tool(ok), first line (+23 chars)"),
            "{}",
            out.summary
        );
    }

    /// 老消息没有 ui_data：read_file 退到入参（path + start_line / max_lines）
    #[test]
    fn old_messages_without_ui_data_fall_back_to_input() {
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call(
            "c1",
            "read_file",
            json!({ "path": "a.ts", "start_line": 3, "max_lines": 5 }),
        )]);
        let mut tool = msg("tool", json!("file body"));
        tool.tool_call_id = Some("c1".into());
        let out = build_prune_summary(&[assistant, tool]);
        assert!(
            out.summary.contains("read_file(ok), a.ts (3-7)"),
            "{}",
            out.summary
        );
    }

    /// 终端输出保留换行、续行缩进 2 空格；超长中间省略
    #[test]
    fn terminal_output_keeps_newlines_and_middle_elides() {
        let long_output: String = (0..400)
            .map(|i| format!("line {} of the test output\n", i))
            .collect();
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call(
            "c1",
            "execute_command",
            json!({ "command": "pnpm test" }),
        )]);
        let mut tool = msg("tool", json!("..."));
        tool.tool_call_id = Some("c1".into());
        tool.ui_data = Some(json!({
            "stdout": long_output,
            "stderr": "",
            "exitCode": 0,
            "pty": false,
            "waitReason": "exit",
            "truncated": false,
        }));

        let out = build_prune_summary(&[assistant, tool]);
        let expected_total = long_output.trim_end().chars().count();
        assert!(
            out.summary.contains(&format!(
                "- execute_command(ok), `pnpm test` (exit 0), {} chars:\n  line 0 of the test output",
                expected_total
            )),
            "{}",
            out.summary
        );
        assert!(out.summary.contains("characters omitted"), "{}", out.summary);
        // 续行缩进 2 空格
        assert!(out.summary.contains("\n  line 0 of the test output"));
        assert_eq!(out.kept_blocks, 1);
    }

    /// 终端失败（exit >= 2）仍保留命令 / 退出码 / 输出，状态为 error
    #[test]
    fn terminal_nonzero_exit_is_error_but_keeps_output() {
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call(
            "c1",
            "execute_command",
            json!({ "command": "false" }),
        )]);
        let mut tool = msg("tool", json!("Exit code: 2\nboom"));
        tool.tool_call_id = Some("c1".into());
        tool.is_error = Some(true);
        tool.ui_data = Some(json!({
            "stdout": "",
            "stderr": "boom",
            "exitCode": 2,
            "waitReason": "exit",
            "errorKind": "nonzero_exit",
        }));
        let out = build_prune_summary(&[assistant, tool]);
        assert!(
            out.summary.contains("execute_command(error), `false` (exit 2), "),
            "{}",
            out.summary
        );
        assert!(out.summary.contains("[stderr]\n  boom"), "{}", out.summary);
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

    /// 去掉工具块后没有正文的普通消息不得产出空标题块
    #[test]
    fn empty_messages_do_not_count_as_kept_blocks() {
        let out = build_prune_summary(&[
            msg("user", json!("")),
            msg("user", json!([])),
            msg("user", json!("   ")),
            msg("user", json!([{ "type": "text", "text": "" }])),
            msg("assistant", json!("")),
        ]);
        assert_eq!(out.kept_blocks, 0, "全是空消息，应无可保留内容：{}", out.summary);
        assert!(!out.summary.contains("## User"));
    }

    /// `omitted_chars` = 原工具返回 + 调用参数 − 摘要行字符
    #[test]
    fn omitted_chars_is_net_saving() {
        let input = json!({ "path": "a.ts" });
        let content = "hello world ".repeat(50);
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call("c1", "read_file", input.clone())]);
        let mut tool = msg("tool", json!(content.clone()));
        tool.tool_call_id = Some("c1".into());
        tool.ui_data = Some(read_file_ui("/w/a.ts", 1, 10, 20));

        let out = build_prune_summary(&[assistant, tool]);
        let digest_line = "read_file(ok), /w/a.ts (1-10, all 20)";
        assert!(out.summary.contains(digest_line), "{}", out.summary);
        let original = safe_stringify(Some(&input)).chars().count() + content.chars().count();
        let expected = original - digest_line.chars().count();
        assert_eq!(out.omitted_chars, expected);
        assert!(out.summary.contains(&format!("Condensed {} characters", expected)));
    }

    /// content 数组里的 `tool_result` 块是 `__SHELVED__`（暂存、未执行）→
    /// 同 `role="tool"`：不算有结果，按「无结果」补 `no result recorded`
    #[test]
    fn shelved_tool_result_block_is_marked_no_result_recorded() {
        let assistant = msg(
            "assistant",
            json!([
                { "type": "tool_use", "id": "c1", "name": "read_file", "input": { "path": "a" } }
            ]),
        );
        let user = msg(
            "user",
            json!([{ "type": "tool_result", "tool_use_id": "c1", "content": "__SHELVED__" }]),
        );
        let out = build_prune_summary(&[assistant, user]);
        assert!(
            out.summary.contains("read_file(error), no result recorded"),
            "{}",
            out.summary
        );
        assert!(!out.summary.contains("__SHELVED__"), "{}", out.summary);
    }

    /// 同一条摘要行里，非终端工具的 detail 必须折成单行
    #[test]
    fn non_terminal_details_are_single_line() {
        let mut assistant = msg("assistant", json!(""));
        assistant.tool_calls = Some(vec![tool_call(
            "c1",
            "read_file",
            json!({ "paths": ["a.ts", "b.ts"] }),
        )]);
        let mut tool = msg("tool", json!("..."));
        tool.tool_call_id = Some("c1".into());
        tool.ui_data = Some(json!({
            "files": [
                { "fullPath": "/w/a.ts", "startLine": 1, "endLine": 20, "totalLines": 50 },
                { "fullPath": "/w/b.ts", "startLine": 1, "endLine": 10, "totalLines": 50 }
            ]
        }));
        let out = build_prune_summary(&[assistant, tool]);
        assert!(
            out.summary.contains("- read_file(ok), /w/a.ts (1-20, all 50); /w/b.ts (1-10, all 50)"),
            "{}",
            out.summary
        );
    }
}
