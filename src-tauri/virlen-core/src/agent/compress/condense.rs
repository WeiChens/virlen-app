//! 工具调用摘要渲染（`raw` / `prune` 共用）—— 两遍：收集调用站点 → 渲染块并把摘要回填 `### Tools`。
//!
//! 两个本地压缩模式的唯一差别是**思考要不要保留**（[`CondenseOptions::keep_reasoning`]）与头部说明
//! 第一句（[`CondenseOptions::lead_note`]）：
//! - `raw`（正文压缩）：丢弃深度思考；
//! - `prune`（工具剪枝）：保留深度思考（`### Thinking` / `### Response`）。
//!
//! 工具调用 / 工具结果两边都压成一行摘要 `name(ok|error), detail`（detail 由
//! `native_tools::summary::ToolDigest` 按工具生成），挂到发起该调用的 assistant 块下的 `### Tools`。
//! 思考写进文本而不是走原消息字段，是为了避开 Anthropic 回传 thinking 块必须带签名的限制
//! （我们没有签名，见 `agent::llm_round::with_assistant_prefix` 的同一条说明）。

use crate::agent::compress::raw::{
    content_to_text_filtered, has_image_block, preamble, role_header, safe_stringify,
};
use crate::agent::native_tools::summary::{self, ToolCallFacts};
use crate::agent::types::Message;
use serde_json::Value;
use std::collections::HashMap;

/// 渲染选项（两种本地压缩模式的差异全在这里）
pub(super) struct CondenseOptions {
    /// `true` = 保留 `reasoning_content`（`### Thinking` / `### Response`，prune）；
    /// `false` = 整段丢弃（raw）
    pub keep_reasoning: bool,
    /// 头部说明第一句（告诉模型这段历史被怎么处理过）
    pub lead_note: &'static str,
}

/// 共用引擎的产物
pub(super) struct Condensed {
    /// 压缩后的历史文本（写入 summary 消息的 content）
    pub summary: String,
    /// 净省字符数 = Σ(原工具返回 + 工具调用参数) − Σ(摘要行)（供 UI 提示说明）
    pub omitted_chars: usize,
    /// 保留下来的消息块数（0 = 没有任何可保留内容，调用方应按「没有可压缩的消息」处理）
    pub kept_blocks: usize,
}

/// 一个工具调用的站点（assistant 发起侧）—— tool 结果按 id 挂回它
struct CallSite {
    name: String,
    input: Value,
    /// 所属 assistant 块的下标（渲染时回填）
    owner: Option<usize>,
    has_result: bool,
}

/// 输出块：`base` 是角色标题 + 思考 / 正文；`tools` 是挂在该块下的摘要行（`### Tools`）
struct OutBlock {
    base: String,
    tools: Vec<String>,
}

impl OutBlock {
    fn render(&self) -> String {
        if self.tools.is_empty() {
            return self.base.clone();
        }
        let mut out = String::new();
        if self.base.is_empty() {
            out.push_str("### Tools");
        } else {
            out.push_str(&self.base);
            out.push_str("\n\n### Tools");
        }
        for line in &self.tools {
            let mut lines = line.lines();
            if let Some(first) = lines.next() {
                out.push_str("\n- ");
                out.push_str(first);
            }
            for rest in lines {
                out.push_str("\n  ");
                out.push_str(rest);
            }
        }
        out
    }
}

/// assistant 消息里的全部工具调用（结构化的 `tool_calls` + content 数组里的 `tool_use` 块）
fn collect_assistant_calls(msg: &Message) -> Vec<(String, String, Value)> {
    let mut out: Vec<(String, String, Value)> = Vec::new();
    for tc in msg.tool_calls.iter().flatten() {
        if !tc.id.is_empty() {
            out.push((tc.id.clone(), tc.name.clone(), tc.input.clone()));
        }
    }
    if let Value::Array(blocks) = &msg.content {
        for block in blocks {
            if block.get("type").and_then(Value::as_str) != Some("tool_use") {
                continue;
            }
            let id = block.get("id").and_then(Value::as_str).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            let name = block
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let input = block.get("input").cloned().unwrap_or(Value::Null);
            out.push((id.to_string(), name, input));
        }
    }
    out
}

/// content 数组里 `tool_result` 块的正文（字符串或 text 块数组）
fn tool_result_text(block: &Value) -> String {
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

fn ui_has_error_kind(ui: Option<&Value>) -> bool {
    ui.and_then(|u| u.get("errorKind"))
        .map(|v| !v.is_null())
        .unwrap_or(false)
}

/// 生成一条摘要行并挂到 owner 块（找不到 owner → 独立 `## Tool result` 块）；返回摘要字符数
fn attach_result(
    calls: &mut HashMap<String, CallSite>,
    blocks: &mut Vec<OutBlock>,
    id: &str,
    content: &str,
    ui_data: Option<&Value>,
    failed: bool,
) -> usize {
    let (name, input, owner) = match calls.get_mut(id) {
        Some(site) => {
            site.has_result = true;
            (site.name.clone(), site.input.clone(), site.owner)
        }
        None => ("unknown_tool".to_string(), Value::Null, None),
    };
    let facts = ToolCallFacts {
        name: &name,
        input: &input,
        content,
        ui_data,
        failed,
    };
    let line = summary::digest(&facts);
    let len = line.chars().count();
    match owner {
        Some(idx) if idx < blocks.len() => blocks[idx].tools.push(line),
        _ => blocks.push(OutBlock {
            base: "## Tool result".to_string(),
            tools: vec![line],
        }),
    }
    len
}

/// 把历史消息渲染成一段自包含的纯文本（`raw` / `prune` 共用的核心）。
///
/// `messages` 应是**已切片**的压缩输入（调用方先用 `compress::compress_slice` 取
/// 「最后一个 summary 起算」的区间）。
pub(super) fn condense(messages: &[Message], opts: &CondenseOptions) -> Condensed {
    // 第一遍：收集全部调用站点（assistant 的 tool_calls / tool_use），按 id 去重。
    // 切片可能从任意位置起（孤儿 tool 结果 / 历史导入），所以先建全表再渲染。
    let mut calls: HashMap<String, CallSite> = HashMap::new();
    let mut call_order: Vec<String> = Vec::new();
    let mut original_chars = 0usize;

    for msg in messages {
        if msg.role != "assistant" {
            continue;
        }
        for (id, name, input) in collect_assistant_calls(msg) {
            if calls.contains_key(&id) {
                continue;
            }
            original_chars += safe_stringify(Some(&input)).chars().count();
            calls.insert(
                id.clone(),
                CallSite {
                    name,
                    input,
                    owner: None,
                    has_result: false,
                },
            );
            call_order.push(id);
        }
    }

    // 第二遍：渲染块并把摘要回填到 owner assistant 块
    let mut blocks: Vec<OutBlock> = Vec::new();
    let mut digest_chars = 0usize;

    for msg in messages {
        match msg.role.as_str() {
            "tool" => {
                let content = content_to_text_filtered(msg, false);
                original_chars += content.chars().count();
                // `__SHELVED__` = 暂存（没真正执行）→ 不算有结果，末尾补 `name(error), no result recorded`
                if content.trim() == "__SHELVED__" {
                    continue;
                }
                let failed = match msg.is_error {
                    Some(b) => b,
                    None => ui_has_error_kind(msg.ui_data.as_ref()),
                };
                let id = msg.tool_call_id.clone().unwrap_or_default();
                digest_chars += attach_result(
                    &mut calls,
                    &mut blocks,
                    &id,
                    &content,
                    msg.ui_data.as_ref(),
                    failed,
                );
            }
            "assistant" => {
                let thinking = if opts.keep_reasoning {
                    msg.reasoning_content.as_deref().unwrap_or("").trim()
                } else {
                    ""
                };
                let body = content_to_text_filtered(msg, true);
                let body = body.trim();
                let call_list = collect_assistant_calls(msg);
                if thinking.is_empty() && body.is_empty() && call_list.is_empty() {
                    continue;
                }
                // 只有「新调用」（owner 尚未分配）才需要这个块；重复 id 且无正文/思考时不建空块
                if thinking.is_empty() && body.is_empty() {
                    let has_new_call = call_list.iter().any(|(id, _, _)| {
                        calls.get(id).map(|s| s.owner.is_none()).unwrap_or(false)
                    });
                    if !has_new_call {
                        continue;
                    }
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
                let idx = blocks.len();
                blocks.push(OutBlock {
                    base: lines.join("\n"),
                    tools: Vec::new(),
                });
                for (id, _, _) in &call_list {
                    if let Some(site) = calls.get_mut(id) {
                        if site.owner.is_none() {
                            site.owner = Some(idx);
                        }
                    }
                }
            }
            _ => {
                // content 数组里的 `tool_result` 块（Anthropic 形态）—— 按 tool_use_id 配对
                if let Value::Array(arr) = &msg.content {
                    for block in arr {
                        if block.get("type").and_then(Value::as_str) != Some("tool_result") {
                            continue;
                        }
                        let id = block
                            .get("tool_use_id")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        let content = tool_result_text(block);
                        original_chars += content.chars().count();
                        let failed = block
                            .get("is_error")
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        digest_chars += attach_result(
                            &mut calls,
                            &mut blocks,
                            id,
                            &content,
                            None,
                            failed,
                        );
                    }
                }
                // 其它角色（user / summary / feedback / vision_image …）：沿用 raw 的渲染，
                // 只是同样跳过 content 里的 tool_use / tool_result 块
                let body = content_to_text_filtered(msg, true);
                if body.trim().is_empty() {
                    continue;
                }
                blocks.push(OutBlock {
                    base: format!("{}\n{}", role_header(&msg.role), body),
                    tools: Vec::new(),
                });
            }
        }
    }

    // 有调用、没结果（取消 / 暂存 / 历史截断）→ `name(error), no result recorded`
    for id in &call_order {
        let Some(site) = calls.get(id) else { continue };
        if site.has_result {
            continue;
        }
        let name = if site.name.is_empty() {
            "unknown_tool"
        } else {
            site.name.as_str()
        };
        let line = format!("{}(error), no result recorded", name);
        digest_chars += line.chars().count();
        match site.owner {
            Some(idx) if idx < blocks.len() => blocks[idx].tools.push(line),
            _ => blocks.push(OutBlock {
                base: "## Tool result".to_string(),
                tools: vec![line],
            }),
        }
    }

    let omitted_chars = original_chars.saturating_sub(digest_chars);
    let mut notes = vec![opts.lead_note.to_string()];
    if has_image_block(messages) {
        notes.push(
            "Images are represented as placeholders (analysis text kept when available).".to_string(),
        );
    }
    if omitted_chars > 0 {
        notes.push(format!(
            "Condensed {} characters of tool data in total.",
            omitted_chars
        ));
    }
    let summary = std::iter::once(preamble(&notes))
        .chain(blocks.iter().map(OutBlock::render))
        .collect::<Vec<_>>()
        .join("\n\n");

    Condensed {
        summary,
        omitted_chars,
        kept_blocks: blocks.len(),
    }
}
