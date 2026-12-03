//! 请求快照（插件入参）构造：`ChatRequest` → JSON。
//!
//! ⚠️ 必须**瘦身**：图片以 data URL 内联在 `content` 里，一张就几 MB。关键字 / 脱敏类插件看的是
//! 文本，把 base64 搬进 JS 只会让每一次请求都多拷贝几 MB，还要在 JS 堆里再算一次内存上限。
//! 这里把 `data:` 开头的 URL 换成 `data:<omitted>`，其余原样保留（含 `attachment://` 引用，它很短）。
//!
//! 只给插件**只读事实**：会话 id / 模型 / 轮次 / 系统提示词 / 已有额外头 / 消息 / 工具名。
//! 不给配置、不给密钥、不给 provider 的 apiKey —— 插件不该看到这些东西。

use super::host::HookMeta;
use crate::agent::types::{ChatRequest, Message};
use serde_json::{json, Value};

/// 构造一次 `request.before` 的入参快照
pub fn request_snapshot(req: &ChatRequest, meta: &HookMeta) -> Value {
    json!({
        "hook": super::config::HOOK_REQUEST_BEFORE,
        "sessionId": meta.session_id,
        "model": meta.model,
        "round": meta.round,
        "systemPrompt": req.system_prompt,
        // 已注入的额外头（多个插件串联时，后者能看到前者加的东西）
        "headers": req
            .extra_headers
            .iter()
            .map(|(name, value)| (name.clone(), Value::String(value.clone())))
            .collect::<serde_json::Map<String, Value>>(),
        "messages": slim_messages(&req.messages),
        // 只给名字：插件不需要也不该改工具 schema（那是 definitions.json / MCP 的权威源）
        "tools": req.tools.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
    })
}

/// 消息瘦身：内联 base64 图片替换成占位符
fn slim_messages(messages: &[Message]) -> Vec<Value> {
    messages
        .iter()
        .map(|m| {
            let mut v = serde_json::to_value(m).unwrap_or(Value::Null);
            if let Some(blocks) = v.get_mut("content").and_then(Value::as_array_mut) {
                for block in blocks {
                    if let Some(url) = block.get_mut("image_url").and_then(|i| i.get_mut("url")) {
                        if url.as_str().map(|s| s.starts_with("data:")).unwrap_or(false) {
                            *url = Value::String("data:<omitted>".to_string());
                        }
                    }
                }
            }
            v
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::types::ToolDefinition;
    use serde_json::json;

    fn meta() -> HookMeta {
        HookMeta {
            session_id: "s-1".to_string(),
            model: "m".to_string(),
            round: 2,
        }
    }

    fn request(messages: Vec<Message>) -> ChatRequest {
        ChatRequest {
            model: "m".to_string(),
            messages,
            system_prompt: Some("sys".to_string()),
            tools: vec![ToolDefinition {
                name: "read_file".to_string(),
                label: None,
                description: "d".to_string(),
                parameters: crate::agent::types::ToolParameters {
                    type_: "object".to_string(),
                    properties: json!({}),
                    required: vec![],
                    one_of: None,
                    extra: serde_json::Map::new(),
                },
            }],
            temperature: 0.7,
            top_p: 1.0,
            max_tokens: 100,
            stream: true,
            tool_choice: "auto".to_string(),
            reasoning_effort: None,
            thinking: None,
            extra_headers: vec![("X-A".to_string(), "1".to_string())],
        }
    }

    #[test]
    fn snapshot_shape() {
        let snap = request_snapshot(&request(vec![Message::default()]), &meta());
        assert_eq!(snap["hook"], "request.before");
        assert_eq!(snap["sessionId"], "s-1");
        assert_eq!(snap["systemPrompt"], "sys");
        assert_eq!(snap["headers"]["X-A"], "1");
        assert_eq!(snap["tools"][0], "read_file");
        assert_eq!(snap["messages"].as_array().unwrap().len(), 1);
        // 不泄露 provider 密钥（快照里根本没有这个字段）
        assert!(snap.get("apiKey").is_none());
    }

    /// 内联图片必须被瘦身：真实请求里一张图就是几 MB，不能让每次插件求值都搬一遍
    #[test]
    fn inline_images_are_omitted() {
        let msg = Message {
            content: json!([
                { "type": "text", "text": "看图" },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } },
                { "type": "image_url", "image_url": { "url": "attachment://abc.png" } }
            ]),
            ..Default::default()
        };
        let snap = request_snapshot(&request(vec![msg]), &meta());
        let blocks = snap["messages"][0]["content"].as_array().unwrap();
        assert_eq!(blocks[1]["image_url"]["url"], "data:<omitted>");
        // 短引用保留：插件可能需要按文件名做判断
        assert_eq!(blocks[2]["image_url"]["url"], "attachment://abc.png");
    }
}
