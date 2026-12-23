//! 裁决器的上下文转录（共享）—— `auto_response` 与 `auto_continue` 共用同一份渲染与预算。
//!
//! 把模型上下文消息渲染成纯文本转录（从最新往前攒到预算，保持时间顺序输出），不把原始
//! `Message` 直接塞进裁决请求 —— 免去工具协议悬空调用清洗，模型只需读懂「发生过什么」。
//!
//! ⚠️ 两处裁决器必须共用这一份：渲染 / 预算 / 截断各自写一份必然漂移（铁律 3）。

use crate::agent::types::Message;
use serde_json::Value;

/// 上下文转录总字符预算（从最新消息往前取，超出标 `[Earlier conversation omitted]`）
pub const CONTEXT_BUDGET_CHARS: usize = 24_000;
/// 单条消息转录的字符上限（防止一条超大工具输出把预算吃光）
pub const MESSAGE_MAX_CHARS: usize = 4_000;

/// 按字符数截断并附截断说明（模型能看出「后面还有」）
pub fn clip_chars(s: &str, max: usize) -> String {
    let total = s.chars().count();
    if total <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max).collect();
    format!("{}\n…[truncated {} chars]", head, total - max)
}

/// 模板填充（**单遍**）：把 `{{key}}` 一次性换成对应值，换上去的内容**不再参与后续替换**。
///
/// ⚠️ 不能用串行 `.replace()`（铁律 3：两份裁决器共用一份）：用户可控文本（`task` /
/// `stopCriteria` / 交互载荷）里写着 `{{context}}` 就会被展开成整段转录 —— 等于把用户输入
/// 当模板再跑一遍。未知占位符原样保留（模型能从提示词里看出来）。
pub fn fill_template(template: &str, pairs: &[(&str, &str)]) -> String {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else {
            out.push_str(&rest[open..]);
            return out;
        };
        let key = &after[..close];
        match pairs.iter().find(|(k, _)| *k == key) {
            Some((_, value)) => out.push_str(value),
            None => {
                out.push_str("{{");
                out.push_str(key);
                out.push_str("}}");
            }
        }
        rest = &after[close + 2..];
    }
    out.push_str(rest);
    out
}

/// 模型原始正文 → JSON 对象（容忍 ```json 围栏 / 前后废话，取最外层花括号）
pub fn parse_json_object(raw: &str) -> Result<Value, String> {
    let trimmed = raw.trim();
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        if v.is_object() {
            return Ok(v);
        }
    }
    if let (Some(start), Some(end)) = (trimmed.find('{'), trimmed.rfind('}')) {
        if end > start {
            if let Ok(v) = serde_json::from_str::<Value>(&trimmed[start..=end]) {
                if v.is_object() {
                    return Ok(v);
                }
            }
        }
    }
    Err("模型输出不是 JSON 对象".to_string())
}

/// 把模型上下文消息渲染成纯文本转录（从最新往前攒到预算，保持时间顺序输出）
pub fn render_context(messages: &[Message]) -> String {
    let mut blocks: Vec<String> = Vec::new();
    let mut total = 0usize;
    let mut omitted = false;
    for m in messages.iter().rev() {
        let block = render_message(m);
        if block.is_empty() {
            continue;
        }
        let block = clip_chars(&block, MESSAGE_MAX_CHARS);
        let len = block.chars().count();
        if total + len > CONTEXT_BUDGET_CHARS {
            omitted = true;
            break;
        }
        total += len;
        blocks.push(block);
    }
    if blocks.is_empty() {
        return "(no conversation context)".to_string();
    }
    blocks.reverse();
    let mut out = String::new();
    if omitted {
        out.push_str("[Earlier conversation omitted]\n\n");
    }
    out.push_str(&blocks.join("\n\n"));
    out
}

/// 单条消息 → 转录块；无内容返回空串（由 [`render_context`] 跳过）
fn render_message(m: &Message) -> String {
    let header = match m.role.as_str() {
        "user" => "[User]".to_string(),
        "assistant" => "[Assistant]".to_string(),
        "tool" if m.is_error == Some(true) => "[Tool Result (failed)]".to_string(),
        "tool" => "[Tool Result]".to_string(),
        "summary" => "[Conversation Summary]".to_string(),
        "feedback" => "[System Feedback]".to_string(),
        "vision_image" => return String::new(),
        other => format!("[{}]", other),
    };
    let mut parts: Vec<String> = Vec::new();
    let text = m.text_content();
    let text = text.trim();
    if !text.is_empty() {
        parts.push(text.to_string());
    }
    if let Some(calls) = &m.tool_calls {
        for tc in calls {
            let args = serde_json::to_string(&tc.input).unwrap_or_else(|_| "{}".to_string());
            parts.push(format!(
                "[Tool Call] {}({})",
                tc.name,
                clip_chars(&args, 800)
            ));
        }
    }
    if parts.is_empty() {
        return String::new();
    }
    format!("{}\n{}", header, parts.join("\n"))
}
