//! 插件返回值 → [`RequestPatch`]。
//!
//! ## v1 契约（唯一权威表述，UI 文案与文档都以这里为准）
//!
//! | 返回 | 语义 |
//! |---|---|
//! | 无 / `null` / 非对象 | 放行，不改动 |
//! | `{ block: true, reason?: string }` | **拦截**本次请求（`reason` 原样给用户看） |
//! | `{ block: "原因" }` | 同上（字符串形式当原因） |
//! | `{ headers: { k: v } }` | 合并进本次请求头（保留头仍会被 `provider::apply_extra_headers` 拒绝） |
//! | `{ systemPrompt: string }` | 替换本次请求的系统提示词（**不写库**） |
//! | `{ messages: Message[] }` | 替换本次请求的消息副本（**不写库**），改完必须重跑协议清洗 |
//!
//! ⚠️ `messages` 解析失败 → **整条补丁作废**（返回 Err），绝不「能改几条改几条」：
//! 半改的消息列表比不改更危险 —— 缺一条 tool 响应上游就整轮 400
//!（`tool must be a response to a preceding message with 'tool_calls'`，引擎侧已踩过一次）。

use crate::agent::types::Message;
use serde_json::Value;

/// 一次请求要施加的改动（多个插件的结果合并后一次性 apply）
#[derive(Debug, Clone, Default)]
pub struct RequestPatch {
    /// `Some(reason)` = 拦截
    pub blocked: Option<String>,
    /// 额外请求头（后者覆盖前者，与 `provider` 的合并顺序一致）
    pub headers: Vec<(String, String)>,
    pub system_prompt: Option<String>,
    /// 替换后的消息副本
    pub messages: Option<Vec<Message>>,
}

impl RequestPatch {
    /// 解析单个插件的返回值
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let Some(obj) = value.as_object() else {
            // 非对象（字符串 / 数字 / 数组）一律当「没给补丁」，不报错：
            // 插件写 `return req` 这类无心之失不该打断对话。
            return Ok(Self::default());
        };
        let mut patch = Self::default();

        match obj.get("block") {
            Some(Value::Bool(true)) => {
                patch.blocked = Some(
                    obj.get("reason")
                        .and_then(Value::as_str)
                        .filter(|s| !s.is_empty())
                        .unwrap_or("插件拦截了本次请求")
                        .to_string(),
                );
            }
            // 字符串形式：`{ block: "命中屏蔽词" }`
            Some(Value::String(reason)) if !reason.is_empty() => {
                patch.blocked = Some(reason.clone());
            }
            _ => {}
        }

        if let Some(headers) = obj.get("headers").and_then(Value::as_object) {
            for (name, value) in headers {
                // 只接受字符串值：数字 / 布尔多半是笔误，静默丢掉比猜它的意图安全
                if let Some(s) = value.as_str() {
                    patch.headers.push((name.clone(), s.to_string()));
                }
            }
        }

        if let Some(sp) = obj.get("systemPrompt").and_then(Value::as_str) {
            patch.system_prompt = Some(sp.to_string());
        }

        if let Some(messages) = obj.get("messages") {
            if !messages.is_null() {
                let parsed: Vec<Message> = serde_json::from_value(messages.clone())
                    .map_err(|e| format!("messages 不是合法的消息数组: {}", e))?;
                patch.messages = Some(parsed);
            }
        }

        Ok(patch)
    }

    /// 合并后续插件的结果。拦截原因保留**第一个**（先命中者先解释，后面的不再执行）。
    pub fn merge(&mut self, other: Self) {
        if self.blocked.is_none() {
            self.blocked = other.blocked;
        }
        self.headers.extend(other.headers);
        if other.system_prompt.is_some() {
            self.system_prompt = other.system_prompt;
        }
        if other.messages.is_some() {
            self.messages = other.messages;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.blocked.is_none()
            && self.headers.is_empty()
            && self.system_prompt.is_none()
            && self.messages.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn null_and_non_object_are_noop() {
        assert!(RequestPatch::from_value(&Value::Null).unwrap().is_empty());
        assert!(RequestPatch::from_value(&json!("oops")).unwrap().is_empty());
        assert!(RequestPatch::from_value(&json!({})).unwrap().is_empty());
    }

    #[test]
    fn block_forms() {
        let p = RequestPatch::from_value(&json!({ "block": true, "reason": "命中屏蔽词" })).unwrap();
        assert_eq!(p.blocked.as_deref(), Some("命中屏蔽词"));

        // 没给 reason → 默认文案（不能是空串，否则界面显示一个空错误框）
        let p = RequestPatch::from_value(&json!({ "block": true })).unwrap();
        assert_eq!(p.blocked.as_deref(), Some("插件拦截了本次请求"));

        let p = RequestPatch::from_value(&json!({ "block": "不许发" })).unwrap();
        assert_eq!(p.blocked.as_deref(), Some("不许发"));

        // false / 空串 → 不拦截
        assert!(RequestPatch::from_value(&json!({ "block": false })).unwrap().blocked.is_none());
        assert!(RequestPatch::from_value(&json!({ "block": "" })).unwrap().blocked.is_none());
    }

    #[test]
    fn headers_only_strings() {
        let p = RequestPatch::from_value(&json!({
            "headers": { "X-A": "1", "X-B": 2, "X-C": true }
        }))
        .unwrap();
        assert_eq!(p.headers, vec![("X-A".to_string(), "1".to_string())]);
    }

    #[test]
    fn system_prompt_replacement() {
        let p = RequestPatch::from_value(&json!({ "systemPrompt": "新提示词" })).unwrap();
        assert_eq!(p.system_prompt.as_deref(), Some("新提示词"));
    }

    #[test]
    fn messages_roundtrip() {
        let msg = crate::agent::types::Message {
            id: "m1".to_string(),
            role: "user".to_string(),
            content: json!("原文"),
            ..Default::default()
        };
        let p = RequestPatch::from_value(&json!({ "messages": [msg] })).unwrap();
        assert_eq!(p.messages.as_ref().unwrap().len(), 1);
    }

    /// 结构不对的 messages 必须整条作废 —— 半改的消息列表会在上游 400
    #[test]
    fn invalid_messages_void_the_whole_patch() {
        let r = RequestPatch::from_value(&json!({ "messages": "not-an-array" }));
        assert!(r.is_err());
        let r = RequestPatch::from_value(&json!({ "messages": [{ "role": 1 }] }));
        assert!(r.is_err());
    }

    #[test]
    fn merge_keeps_first_block_reason() {
        let mut a = RequestPatch::from_value(&json!({ "block": true, "reason": "第一条" })).unwrap();
        let b = RequestPatch::from_value(&json!({ "block": true, "reason": "第二条" })).unwrap();
        a.merge(b);
        assert_eq!(a.blocked.as_deref(), Some("第一条"));
    }

    #[test]
    fn merge_accumulates_headers_and_overrides_later_fields() {
        let mut a = RequestPatch::from_value(&json!({
            "headers": { "X-A": "1" }, "systemPrompt": "A"
        }))
        .unwrap();
        let b = RequestPatch::from_value(&json!({
            "headers": { "X-B": "2" }, "systemPrompt": "B"
        }))
        .unwrap();
        a.merge(b);
        assert_eq!(a.headers.len(), 2);
        assert_eq!(a.system_prompt.as_deref(), Some("B"));
    }
}
