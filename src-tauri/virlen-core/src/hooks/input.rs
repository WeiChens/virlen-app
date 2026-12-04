//! 请求快照（插件入参）构造：`ChatRequest` → JSON。
//!
//! ## 为什么不给插件 `messages`
//!
//! v1 曾经把整份对话历史（已做 base64 图片瘦身）塞进快照，结果踩了一个必炸的坑：
//!
//! > 插件为了「顺便改一下」把入参原样 `return req` → 返回值必然 ≥ 入参体积 →
//! > 上下文一长就撞 256 KB 返回值上限，报「插件返回值 X 字节，超过上限 262144 字节」。
//!
//! 而且从**语义**上讲，让 `request.before` 看整份历史也不合理：这个挂载点的职责是
//! 「改请求头 / 改系统提示词 / 拦截」，逐条改历史是另一件事，且必须**只针对最新一条**
//! 才有确定语义（改历史中间某条会让模型看到自相矛盾的轨迹）。
//!
//! 所以 messages 在这里**直接不给**。将来要做消息级处理，另开挂载点（如 `message.before`），
//! 入参只带**最新那一条** message —— 体积有界，语义确定。
//!
//! ## 只给只读事实
//!
//! 会话 id / 模型 / 轮次 / **调用场景（kind）** / 系统提示词 / 已有额外头 / 消息**条数** / 工具名。
//! 不给配置、不给密钥、不给 provider 的 apiKey —— 插件不该看到这些东西。

use super::host::HookMeta;
use crate::agent::types::ChatRequest;
use serde_json::json;

/// 构造一次 `request.before` 的入参快照。
///
/// ⚠️ `messageCount` 只是**条数**，不是内容：给插件一个「这轮对话多长了」的只读信号，
/// 需要按长度做决策（比如只在长对话时加某个头）时够用，又不搬运任何正文。
///
/// `kind` 告诉插件这是哪一种调用（聊天 / 压缩 / 标题）：同一个入口函数会被三种场景共用，
/// 而它们的 `round` / `systemPrompt` / `tools` 语义并不相同（见 `HookKind` 文档）。
pub fn request_snapshot(req: &ChatRequest, meta: &HookMeta) -> serde_json::Value {
    json!({
        "hook": super::config::HOOK_REQUEST_BEFORE,
        // 调用场景：chat / compress / title。老插件不读它也能跑（向后兼容）
        "kind": meta.kind.as_str(),
        "sessionId": meta.session_id,
        "model": meta.model,
        "round": meta.round,
        // 供应商只读事实（**不含 apiKey**）—— 插件需要按端点 / 协议 / 供应商分流时用它，
        // 详见 `ProviderFacts::safe`。未提供时各项为空串（不是 null，免插件写 typeof 判断）。
        "provider": {
            "providerType": meta.provider.provider_type,
            "baseUrl": meta.provider.base_url,
            "name": meta.provider.name,
            "providerId": meta.provider.provider_id,
        },
        "systemPrompt": req.system_prompt,
        // 已注入的额外头（多个插件串联时，后者能看到前者加的东西）
        "headers": req
            .extra_headers
            .iter()
            .map(|(name, value)| (name.clone(), serde_json::Value::String(value.clone())))
            .collect::<serde_json::Map<String, serde_json::Value>>(),
        // ⚠️ 这里**刻意没有 `messages`**（见模块文档）：它的体积随上下文线性增长，
        //    而本挂载点不需要它。需要消息级处理请另开挂载点，只带最新一条。
        "messageCount": req.messages.len(),
        // 只给名字：插件不需要也不该改工具 schema（那是 definitions.json / MCP 的权威源）
        "tools": req.tools.iter().map(|t| t.name.clone()).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::types::{Message, ToolDefinition};
    use serde_json::json;

    fn meta() -> HookMeta {
        HookMeta::chat("s-1", "m", 2)
    }

    /// 供应商事实：四项都在，且每一项都能被插件读到。
    #[test]
    fn provider_facts_are_exposed() {
        let meta = HookMeta {
            provider: super::super::host::ProviderFacts {
                provider_type: "anthropic".to_string(),
                base_url: "https://api.example.com".to_string(),
                name: "My Gateway".to_string(),
                provider_id: "p-1".to_string(),
            },
            ..meta()
        };
        let snap = request_snapshot(&request(vec![Message::default()]), &meta);
        assert_eq!(snap["provider"]["providerType"], "anthropic");
        assert_eq!(snap["provider"]["baseUrl"], "https://api.example.com");
        assert_eq!(snap["provider"]["name"], "My Gateway");
        assert_eq!(snap["provider"]["providerId"], "p-1");
    }

    /// 🔒 **安全红线**：`ProviderConnection` 里带着 apiKey，但快照里绝不能出现它。
    ///
    /// 这条断言盯着 `ProviderFacts::safe`：它是唯一的下发口，一旦有人图方便直接
    /// 序列化整个 connection，插件就能把用户的密钥发到任意地方。
    #[test]
    fn provider_api_key_never_reaches_the_plugin() {
        let conn = crate::agent::types::ProviderConnection {
            provider_type: "openai".to_string(),
            provider_id: "p-1".to_string(),
            api_key: "sk-super-secret-key".to_string(),
            base_url: "https://api.example.com".to_string(),
            provider_name: "Example".to_string(),
        };
        let meta = HookMeta {
            provider: super::super::host::ProviderFacts::safe(&conn),
            ..meta()
        };
        let snap = request_snapshot(&request(vec![Message::default()]), &meta);
        let text = snap.to_string();
        assert!(
            !text.contains("sk-super-secret-key"),
            "密钥不得进入插件快照: {text}"
        );
        assert!(!text.contains("apiKey"), "快照不应携带 apiKey 字段: {text}");
    }

    /// 未提供连接信息时（压缩 / 标题的内部调用）四项是空串而不是 null：
    /// 插件可以直接做字符串比较，不必先 `typeof` 判断。
    #[test]
    fn provider_defaults_are_empty_strings() {
        let snap = request_snapshot(&request(vec![Message::default()]), &meta());
        for key in ["providerType", "baseUrl", "name", "providerId"] {
            assert_eq!(snap["provider"][key], "", "{key} 应为空串");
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
        assert_eq!(snap["kind"], "chat", "默认场景是正常对话");
        assert_eq!(snap["sessionId"], "s-1");
        assert_eq!(snap["systemPrompt"], "sys");
        assert_eq!(snap["headers"]["X-A"], "1");
        assert_eq!(snap["tools"][0], "read_file");
        // 不泄露 provider 密钥（快照里根本没有这个字段）
        assert!(snap.get("apiKey").is_none());
    }

    /// 压缩 / 标题走的是同一个入口函数，插件得能分辨它们 —— 否则写不出
    /// 「只在真实对话时加头」这类判断。
    #[test]
    fn kind_tells_the_call_site_apart() {
        let req = request(vec![Message::default()]);
        for (kind, expected) in [
            (super::super::host::HookKind::Chat, "chat"),
            (super::super::host::HookKind::Compress, "compress"),
            (super::super::host::HookKind::Title, "title"),
        ] {
            let meta = HookMeta {
                kind,
                ..meta()
            };
            assert_eq!(request_snapshot(&req, &meta)["kind"], expected);
        }
    }

    /// **核心不变量**：快照里不能有 `messages`。
    ///
    /// 这是「历史一长就炸」的根因 —— 插件 `return req` 时，返回值体积等于入参体积。
    /// 一旦有人把 messages 加回来，这条断言会立刻红。
    #[test]
    fn messages_are_not_in_the_snapshot() {
        let snap = request_snapshot(
            &request(vec![
                Message {
                    content: json!("一二三四五六七八九十".repeat(100)),
                    ..Default::default()
                };
                3
            ]),
            &meta(),
        );
        assert!(snap.get("messages").is_none(), "快照不得携带 messages: {snap}");
        // 只留条数，让插件还能做「长对话才加头」这类判断
        assert_eq!(snap["messageCount"], 3);
    }

    /// 快照体积必须与历史长度**无关**：把正文从 10 字撑到 10 万字，快照大小不变
    #[test]
    fn snapshot_size_is_independent_of_history_length() {
        let short = request_snapshot(
            &request(vec![Message {
                content: json!("短"),
                ..Default::default()
            }]),
            &meta(),
        )
        .to_string()
        .len();
        let long = request_snapshot(
            &request(vec![Message {
                content: json!("长".repeat(100_000)),
                ..Default::default()
            }]),
            &meta(),
        )
        .to_string()
        .len();
        assert_eq!(short, long, "快照体积不得随历史增长");
    }

    /// 内联 base64 图片也不在快照里了（messages 整个没给，自然也不会有 data URL）
    #[test]
    fn inline_image_data_urls_never_reach_the_plugin() {
        let msg = Message {
            content: json!([
                { "type": "text", "text": "看图" },
                { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } }
            ]),
            ..Default::default()
        };
        let text = request_snapshot(&request(vec![msg]), &meta()).to_string();
        assert!(!text.contains("data:image/png"), "图片 data URL 不应进插件: {text}");
        assert!(!text.contains("base64"), "base64 不应进插件: {text}");
    }
}
