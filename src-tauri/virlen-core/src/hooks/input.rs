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

use super::host::{HookMeta, SessionFacts};
use crate::agent::types::{ChatRequest, Message, Session, ToolStep};
use serde_json::json;

/// 工具参数快照的体积上限（序列化后字节）。
///
/// `write_file` / `edit_file` 的参数里带着文件正文，能轻易到百 KB 级；而快照会变成一份
/// JS 字符串驻进 48 MB 的堆里。超限时**不给内容**（`argsOmitted: true`），而不是截成半截
/// JSON 让插件去猜 —— 半截数据比没有数据更容易写出错的判断。
pub const TOOL_ARGS_MAX_BYTES: usize = 96 * 1024;
/// 工具结果快照的字数上限。超过这个长度就只能看到开头（`truncated: true`），
/// 且**不允许改结果** —— 拿半截结果去替换真结果等于把文件截断。
pub const TOOL_RESULT_MAX_CHARS: usize = 32 * 1024;

/// 消息内容是否可以安全地被插件改写。
///
/// 只认「纯文本」：字符串，或全为 `text` 块的数组。含图片（`image_url`）的块数组**不可改写**
/// —— 插件只能拿到文本部分，把一个数组换成一段字符串等于把图片从上下文里静默删掉。
pub fn is_text_rewritable(content: &serde_json::Value) -> bool {
    match content {
        serde_json::Value::String(_) => true,
        serde_json::Value::Array(blocks) => !blocks.is_empty()
            && blocks
                .iter()
                .all(|b| b.get("type").and_then(serde_json::Value::as_str) == Some("text")),
        _ => false,
    }
}

/// 消息快照（`message.before`）—— **只带最新一条**。
///
/// 这是「消息级处理」唯一合法的形状：体积有界（一条）、语义确定（改的就是即将发出的那条）。
/// 逐条改历史是不提供的：改中间某条会让模型看到自相矛盾的轨迹（见模块文档）。
///
/// `index` / `messageCount` 只为了让插件能判断「这是不是本轮最后一条」之类的上下文，
/// 拿不到其它条目的任何内容。
pub fn message_snapshot(
    msg: &Message,
    index: usize,
    total: usize,
    meta: &HookMeta,
) -> serde_json::Value {
    json!({
        "hook": super::config::HOOK_MESSAGE_BEFORE,
        "kind": meta.kind.as_str(),
        "sessionId": meta.session_id,
        "model": meta.model,
        "round": meta.round,
        "provider": provider_json(meta),
        "messageCount": total,
        "message": {
            "id": msg.id,
            "role": msg.role,
            // 本消息在请求里的下标（0 基）
            "index": index,
            "text": msg.text_content(),
            // 工具结果消息才有：插件可据此只处理某一类消息
            "toolCallId": msg.tool_call_id,
        },
    })
}

/// 供应商只读事实（四个字段，**永不含 apiKey**）
fn provider_json(meta: &HookMeta) -> serde_json::Value {
    json!({
        "providerType": meta.provider.provider_type,
        "baseUrl": meta.provider.base_url,
        "name": meta.provider.name,
        "providerId": meta.provider.provider_id,
    })
}

/// 工具执行前快照（`tool.before`）
pub fn tool_before_snapshot(step: &ToolStep, meta: &HookMeta) -> serde_json::Value {
    let args = &step.input;
    // 超限的参数不给内容（见 `TOOL_ARGS_MAX_BYTES`），插件用 `argsOmitted` 判断
    let omitted = serde_json::to_string(args)
        .map(|s| s.len() > TOOL_ARGS_MAX_BYTES)
        .unwrap_or(true);
    json!({
        "hook": super::config::HOOK_TOOL_BEFORE,
        "kind": meta.kind.as_str(),
        "sessionId": meta.session_id,
        "model": meta.model,
        "round": meta.round,
        "provider": provider_json(meta),
        "tool": {
            "name": step.tool_name,
            "callId": step.tool_call_id,
            "args": if omitted { serde_json::Value::Null } else { args.clone() },
            "argsOmitted": omitted,
        },
    })
}

/// 工具执行后快照（`tool.after`）
///
/// 返回 `(快照, 是否被截断)`：截断时调用方**必须忽略** `result` 改写（见 `TOOL_RESULT_MAX_CHARS`）。
pub fn tool_after_snapshot(
    step: &ToolStep,
    result: &str,
    meta: &HookMeta,
) -> (serde_json::Value, bool) {
    let total_chars = result.chars().count();
    let truncated = total_chars > TOOL_RESULT_MAX_CHARS;
    let shown: String = if truncated {
        result.chars().take(TOOL_RESULT_MAX_CHARS).collect()
    } else {
        result.to_string()
    };
    let omitted = serde_json::to_string(&step.input)
        .map(|s| s.len() > TOOL_ARGS_MAX_BYTES)
        .unwrap_or(true);
    let snapshot = json!({
        "hook": super::config::HOOK_TOOL_AFTER,
        "kind": meta.kind.as_str(),
        "sessionId": meta.session_id,
        "model": meta.model,
        "round": meta.round,
        "provider": provider_json(meta),
        "tool": {
            "name": step.tool_name,
            "callId": step.tool_call_id,
            "args": if omitted { serde_json::Value::Null } else { step.input.clone() },
            "argsOmitted": omitted,
            "result": shown,
            "resultChars": total_chars,
            "truncated": truncated,
            "isError": step.status == crate::agent::types::ToolStepStatus::Failed,
        },
    });
    (snapshot, truncated)
}

/// 模型回复后快照（`response.after`）
pub fn response_snapshot(msg: &Message, meta: &HookMeta) -> serde_json::Value {
    json!({
        "hook": super::config::HOOK_RESPONSE_AFTER,
        "kind": meta.kind.as_str(),
        "sessionId": meta.session_id,
        "model": meta.model,
        "round": meta.round,
        "provider": provider_json(meta),
        "response": {
            "text": msg.text_content(),
            // 本轮发了多少个工具调用（0 = 纯文本回答）
            "toolCallCount": msg.tool_calls.as_ref().map(|c| c.len()).unwrap_or(0),
            "usage": msg.usage,
        },
    })
}

/// 一轮对话开始前快照（`session.before`）
pub fn session_snapshot(
    session: &Session,
    facts: &SessionFacts,
    meta: &HookMeta,
) -> serde_json::Value {
    json!({
        "hook": super::config::HOOK_SESSION_BEFORE,
        "kind": meta.kind.as_str(),
        "sessionId": session.id,
        "model": session.model_id,
        "round": meta.round,
        "provider": provider_json(meta),
        "title": session.title,
        // 第一轮（库里还没有任何消息）—— 插件常用来「只在新会话里注入初始上下文」
        "isNewSession": facts.is_new,
        "messageCount": facts.message_count,
        "systemPrompt": session.system_prompt,
    })
}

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
        "provider": provider_json(meta),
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

    /// 压缩 / 标题 / 裁决走的是同一个入口函数，插件得能分辨它们 —— 否则写不出
    /// 「只在真实对话时加头」这类判断。
    #[test]
    fn kind_tells_the_call_site_apart() {
        let req = request(vec![Message::default()]);
        for (kind, expected) in [
            (super::super::host::HookKind::Chat, "chat"),
            (super::super::host::HookKind::Compress, "compress"),
            (super::super::host::HookKind::Title, "title"),
            (super::super::host::HookKind::Adjudicate, "adjudicate"),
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

    // ==================== 新增挂载点的快照 ====================

    /// **核心不变量**：`message.before` 的快照里只有**一条**消息的正文。
    ///
    /// 一旦有人把整份历史塞回来（“反正只读一次”），「上下文一长就炸」就会重演，
    /// 而且逐条改历史会让模型看到自相矛盾的轨迹。
    #[test]
    fn message_snapshot_carries_exactly_one_message() {
        let latest = Message {
            id: "u2".to_string(),
            role: "user".to_string(),
            content: json!("最新一条"),
            ..Default::default()
        };
        let snap = message_snapshot(&latest, 1, 2, &meta());
        assert_eq!(snap["hook"], "message.before");
        assert_eq!(snap["message"]["text"], "最新一条");
        assert_eq!(snap["message"]["role"], "user");
        assert_eq!(snap["message"]["index"], 1);
        assert_eq!(snap["messageCount"], 2);
        assert!(snap.get("messages").is_none(), "不得携带整份历史: {snap}");
        // 体积与历史长度无关（这里只验证“只有一条正文”这个形状）
        assert_eq!(snap.as_object().unwrap().keys().count(), 8);
    }

    /// 含图片的块数组不参与改写（插件只拿得到文本，换掉数组等于丢掉图片）
    #[test]
    fn only_text_messages_are_rewritable() {
        assert!(is_text_rewritable(&json!("纯文本")));
        assert!(is_text_rewritable(&json!([{ "type": "text", "text": "a" }])));
        assert!(!is_text_rewritable(&json!([])));
        assert!(is_text_rewritable(&json!([
            { "type": "text", "text": "a" }
        ])));
        assert!(
            !is_text_rewritable(&json!([
                { "type": "text", "text": "a" },
                { "type": "image_url", "image_url": { "url": "data:x" } }
            ])),
            "带图片的数组不能当纯文本改写"
        );
        assert!(!is_text_rewritable(&json!(null)));
        assert!(!is_text_rewritable(&json!({ "a": 1 })));
    }

    fn step(args: serde_json::Value) -> crate::agent::types::ToolStep {
        crate::agent::types::ToolStep {
            tool_call_id: "call_1".to_string(),
            tool_name: "read_file".to_string(),
            input: args,
            status: crate::agent::types::ToolStepStatus::Completed,
            result: None,
            error: None,
            started_at: None,
            ui_data: None,
        }
    }

    #[test]
    fn tool_before_snapshot_shape() {
        let snap = tool_before_snapshot(
            &step(json!({ "file_path": "/w/a.txt" })),
            &super::super::host::HookMeta {
                kind: super::super::host::HookKind::Tool,
                ..meta()
            },
        );
        assert_eq!(snap["hook"], "tool.before");
        assert_eq!(snap["kind"], "tool");
        assert_eq!(snap["tool"]["name"], "read_file");
        assert_eq!(snap["tool"]["args"]["file_path"], "/w/a.txt");
        assert_eq!(snap["tool"]["argsOmitted"], false);
    }

    /// 超大参数（如 `write_file` 的正文）**不给内容**：否则一份 JS 字符串就能把 48 MB 堆撑满
    #[test]
    fn tool_before_snapshot_hides_oversized_args() {
        let big = "x".repeat(TOOL_ARGS_MAX_BYTES + 1024);
        let snap = tool_before_snapshot(&step(json!({ "content": big })), &meta());
        assert_eq!(snap["tool"]["argsOmitted"], true);
        assert!(snap["tool"]["args"].is_null(), "超限时不带内容");
        assert!(
            snap.to_string().len() < TOOL_ARGS_MAX_BYTES,
            "快照本身不得把巨量参数带进来"
        );
    }

    /// 工具结果过长 → 只给开头，且标记 `truncated`（调用方据此**忽略**改写）
    #[test]
    fn tool_after_snapshot_truncates_long_result() {
        let long = "y".repeat(TOOL_RESULT_MAX_CHARS + 5);
        let (snap, truncated) = tool_after_snapshot(&step(json!({})), &long, &meta());
        assert!(truncated);
        assert_eq!(snap["hook"], "tool.after");
        assert_eq!(snap["tool"]["truncated"], true);
        assert_eq!(snap["tool"]["resultChars"], TOOL_RESULT_MAX_CHARS + 5);
        assert_eq!(
            snap["tool"]["result"].as_str().unwrap().chars().count(),
            TOOL_RESULT_MAX_CHARS
        );

        // 正常长度：不截断
        let (snap, truncated) = tool_after_snapshot(&step(json!({})), "短结果", &meta());
        assert!(!truncated);
        assert_eq!(snap["tool"]["result"], "短结果");
        assert_eq!(snap["tool"]["resultChars"], 3);
        assert_eq!(snap["tool"]["isError"], false);
    }

    #[test]
    fn response_snapshot_shape() {
        let msg = Message {
            id: "a1".to_string(),
            role: "assistant".to_string(),
            content: json!("回答"),
            ..Default::default()
        };
        let snap = response_snapshot(&msg, &meta());
        assert_eq!(snap["hook"], "response.after");
        assert_eq!(snap["response"]["text"], "回答");
        assert_eq!(snap["response"]["toolCallCount"], 0);
    }

    #[test]
    fn session_snapshot_shape() {
        let sess = crate::agent::types::Session {
            id: "s-1".to_string(),
            title: "标题".to_string(),
            messages: Vec::new(),
            provider_config_id: "p1".to_string(),
            model_id: "m".to_string(),
            system_prompt: "sys".to_string(),
            params: crate::agent::types::SessionParams {
                temperature: 0.7,
                top_p: 1.0,
                max_tokens: 100,
                stream: true,
                reasoning_effort: None,
            },
            created_at: 0,
            updated_at: 0,
            pinned: false,
            archived: false,
            tags: Vec::new(),
            workspace: None,
            agent_id: None,
            allowed_tools: None,
            skills: None,
            system_prompt_manually_edited: None,
            auto_continue: Default::default(),
        };
        let facts = super::super::host::SessionFacts {
            is_new: true,
            message_count: 0,
        };
        let snap = session_snapshot(&sess, &facts, &meta());
        assert_eq!(snap["hook"], "session.before");
        assert_eq!(snap["kind"], "chat");
        assert_eq!(snap["title"], "标题");
        assert_eq!(snap["isNewSession"], true);
        assert_eq!(snap["messageCount"], 0);
        assert_eq!(snap["systemPrompt"], "sys");
        // 快照里没有历史正文（只有条数）
        assert!(snap.get("messages").is_none());
    }
}
