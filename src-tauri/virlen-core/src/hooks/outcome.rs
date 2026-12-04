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
//!
//! ⚠️ **`messages` 已不在契约内**（2026-12 移除）：入参快照也不再带 `messages`
//! （理由见 `input.rs` 的模块文档）。插件若仍返回 `messages`，这里**静默忽略**，
//! 不报错也不生效 —— 旧脚本降级为「这次请求不做消息改写」，而不是把对话打断。
//! 将来要做消息级处理，另开挂载点、只处理**最新一条** message，不复用这个补丁。

use serde_json::Value;

/// 一次请求要施加的改动（多个插件的结果合并后一次性 apply）
#[derive(Debug, Clone, Default)]
pub struct RequestPatch {
    /// `Some(reason)` = 拦截
    pub blocked: Option<String>,
    /// 额外请求头（后者覆盖前者，与 `provider` 的合并顺序一致）
    pub headers: Vec<(String, String)>,
    pub system_prompt: Option<String>,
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

        // `messages` 一律忽略（契约已移除）。这里不报错：老脚本还能继续用，
        // 只是「消息改写」这一项不再有效果 —— 比让整个插件失败温和得多。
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
    }

    pub fn is_empty(&self) -> bool {
        self.blocked.is_none() && self.headers.is_empty() && self.system_prompt.is_none()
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

    /// `messages` 已从契约移除：返回它 **不报错、也不生效**（老脚本温和降级）。
    ///
    /// 为什么不报错：契约变更不该把还在跑的旧插件变成「每次都失败」；
    /// 也不该生效：消息级处理要走独立挂载点，只针对最新一条（见 `input.rs`）。
    #[test]
    fn messages_are_ignored_not_applied() {
        let p = RequestPatch::from_value(&json!({
            "messages": [{ "role": "user", "content": "改写" }],
            "headers": { "X-A": "1" },
        }))
        .expect("返回 messages 不应报错");
        assert!(p.is_empty() == false, "其余字段仍要生效");
        assert_eq!(p.headers.len(), 1);
        // 结构不合法也不再是致命的：这个字段根本不被读取
        assert!(RequestPatch::from_value(&json!({ "messages": "not-an-array" })).is_ok());
        assert!(RequestPatch::from_value(&json!({ "messages": [{ "role": 1 }] })).is_ok());
    }

    /// `return req`（把入参快照原样返回）现在天然安全：快照里没有 messages，
    /// 也就是没有随历史膨胀的字段。
    #[test]
    fn returning_the_snapshot_is_harmless() {
        let snapshot = json!({
            "hook": "request.before",
            "sessionId": "s-1",
            "model": "m",
            "round": 3,
            "systemPrompt": "sys",
            "headers": { "X-A": "1" },
            "messageCount": 42,
            "tools": ["read_file"],
        });
        let p = RequestPatch::from_value(&snapshot).unwrap();
        assert!(p.blocked.is_none());
        assert_eq!(p.headers.len(), 1, "快照里的 headers 被原样接受");
        assert_eq!(p.system_prompt.as_deref(), Some("sys"));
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
