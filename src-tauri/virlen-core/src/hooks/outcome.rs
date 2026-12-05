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

/// 各挂载点补丁的共同形状：**解析一条返回值 → 合并多条 → 识别拦截**。
///
/// 抽成 trait 是为了让 `registry.rs` 的串联执行链只写一份（顺序 / 拦截即停 /
/// `onError` 策略 / 埋点全在那一处），而不是每个挂载点各自再写一遍循环。
pub trait HookPatch: Default + Send + 'static {
    /// 解析单个插件的返回值（非对象 / null 一律当「没给补丁」）
    fn parse(value: &Value) -> Result<Self, String>;
    /// 合并后续插件的结果
    fn merge(&mut self, other: Self);
    /// 拦截原因（`None` = 放行）。链上出现 `Some` 即停止后续插件。
    fn blocked(&self) -> Option<&str> {
        None
    }
    /// `onError: block` 的插件出错时写进拦截位。
    ///
    /// 默认空实现：**没有「拦截」语义的挂载点忽略该策略**（`response.after` 的回复
    /// 已经产出，拦断毫无意义）。
    fn set_blocked(&mut self, _reason: String) {}
}

/// 解析 `{ block / reason }`（三种形态共用）：`true` / 非空字符串 = 拦截
fn parse_block(obj: &serde_json::Map<String, Value>) -> Option<String> {
    match obj.get("block") {
        Some(Value::Bool(true)) => Some(
            obj.get("reason")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .unwrap_or("插件拦截了本次请求")
                .to_string(),
        ),
        // 字符串形式：`{ block: "命中屏蔽词" }`
        Some(Value::String(reason)) if !reason.is_empty() => Some(reason.clone()),
        _ => None,
    }
}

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
    /// 解析单个插件的返回值（`HookPatch` 的固有版，保留旧调用形状）
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let Some(obj) = value.as_object() else {
            // 非对象（字符串 / 数字 / 数组）一律当「没给补丁」，不报错：
            // 插件写 `return req` 这类无心之失不该打断对话。
            return Ok(Self::default());
        };
        let mut patch = Self {
            blocked: parse_block(obj),
            ..Self::default()
        };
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

impl HookPatch for RequestPatch {
    fn parse(value: &Value) -> Result<Self, String> {
        Self::from_value(value)
    }
    fn merge(&mut self, other: Self) {
        Self::merge(self, other)
    }
    fn blocked(&self) -> Option<&str> {
        self.blocked.as_deref()
    }
    fn set_blocked(&mut self, reason: String) {
        // 保留第一个拦截原因（与 `merge` 同一口径：先命中者先解释）
        if self.blocked.is_none() {
            self.blocked = Some(reason);
        }
    }
}

/// `message.before` 的补丁
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MessagePatch {
    pub blocked: Option<String>,
    /// 替换该条消息的文本内容
    pub text: Option<String>,
}

impl MessagePatch {
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let Some(obj) = value.as_object() else {
            return Ok(Self::default());
        };
        let mut patch = Self {
            blocked: parse_block(obj),
            ..Self::default()
        };
        if let Some(text) = obj.get("text").and_then(Value::as_str) {
            patch.text = Some(text.to_string());
        }
        Ok(patch)
    }
}

impl HookPatch for MessagePatch {
    fn parse(value: &Value) -> Result<Self, String> {
        Self::from_value(value)
    }
    fn merge(&mut self, other: Self) {
        if self.blocked.is_none() {
            self.blocked = other.blocked;
        }
        if other.text.is_some() {
            self.text = other.text;
        }
    }
    fn blocked(&self) -> Option<&str> {
        self.blocked.as_deref()
    }
    fn set_blocked(&mut self, reason: String) {
        if self.blocked.is_none() {
            self.blocked = Some(reason);
        }
    }
}

/// `tool.before` / `tool.after` 的补丁
#[derive(Debug, Clone, Default)]
pub struct ToolPatch {
    pub blocked: Option<String>,
    /// 替换工具参数（必须是 JSON 对象；其它类型静默忽略）
    pub args: Option<Value>,
    /// 替换工具结果文本
    pub result: Option<String>,
}

impl ToolPatch {
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let Some(obj) = value.as_object() else {
            return Ok(Self::default());
        };
        let mut patch = Self {
            blocked: parse_block(obj),
            ..Self::default()
        };
        if let Some(args) = obj.get("args") {
            // 只收对象：工具 schema 的 `parameters` 恒为 object，别的形状只会让工具收到一堆
            // 自己也没见过的东西，报一个与真实原因无关的错。
            if args.is_object() {
                patch.args = Some(args.clone());
            } else if !args.is_null() {
                eprintln!("[hooks] 插件返回的 args 不是对象，已忽略（工具参数必须是 JSON 对象）");
            }
        }
        if let Some(result) = obj.get("result").and_then(Value::as_str) {
            patch.result = Some(result.to_string());
        }
        Ok(patch)
    }
}

impl HookPatch for ToolPatch {
    fn parse(value: &Value) -> Result<Self, String> {
        Self::from_value(value)
    }
    fn merge(&mut self, other: Self) {
        if self.blocked.is_none() {
            self.blocked = other.blocked;
        }
        if other.args.is_some() {
            self.args = other.args;
        }
        if other.result.is_some() {
            self.result = other.result;
        }
    }
    fn blocked(&self) -> Option<&str> {
        self.blocked.as_deref()
    }
    fn set_blocked(&mut self, reason: String) {
        if self.blocked.is_none() {
            self.blocked = Some(reason);
        }
    }
}

/// `response.after` 的补丁
///
/// ⚠️ **没有 `block`**：回复已经产出并流给了用户，拦断只能变成一句毫无意义的错误。
/// 清单里写了 `onError: block` 也只是「出错时本插件不生效」（[`HookPatch::set_blocked`] 默认空实现）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResponsePatch {
    /// 替换本轮最终回复的文本
    pub text: Option<String>,
}

impl ResponsePatch {
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let Some(obj) = value.as_object() else {
            return Ok(Self::default());
        };
        Ok(Self {
            text: obj.get("text").and_then(Value::as_str).map(String::from),
        })
    }
}

impl HookPatch for ResponsePatch {
    fn parse(value: &Value) -> Result<Self, String> {
        Self::from_value(value)
    }
    fn merge(&mut self, other: Self) {
        if other.text.is_some() {
            self.text = other.text;
        }
    }
}

/// `session.before` 的补丁
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SessionPatch {
    pub blocked: Option<String>,
    /// 追加到**本轮**系统提示词末尾（不写库）
    pub system_prompt_append: Option<String>,
}

impl SessionPatch {
    pub fn from_value(value: &Value) -> Result<Self, String> {
        let Some(obj) = value.as_object() else {
            return Ok(Self::default());
        };
        let mut patch = Self {
            blocked: parse_block(obj),
            ..Self::default()
        };
        if let Some(append) = obj.get("systemPromptAppend").and_then(Value::as_str) {
            patch.system_prompt_append = Some(append.to_string());
        }
        Ok(patch)
    }
}

impl HookPatch for SessionPatch {
    fn parse(value: &Value) -> Result<Self, String> {
        Self::from_value(value)
    }
    fn merge(&mut self, other: Self) {
        if self.blocked.is_none() {
            self.blocked = other.blocked;
        }
        // 多段追加按顺序拼接：两个插件各自加一段约定，谁也不该盖掉谁
        if let Some(append) = other.system_prompt_append {
            match &mut self.system_prompt_append {
                Some(existing) => existing.push_str(&append),
                None => self.system_prompt_append = Some(append),
            }
        }
    }
    fn blocked(&self) -> Option<&str> {
        self.blocked.as_deref()
    }
    fn set_blocked(&mut self, reason: String) {
        if self.blocked.is_none() {
            self.blocked = Some(reason);
        }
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
        assert!(!p.is_empty(), "其余字段仍要生效");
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

    // ==================== 新增挂载点的补丁 ====================

    #[test]
    fn message_patch_text_and_block() {
        let p = MessagePatch::from_value(&json!({ "text": "脱敏后" })).unwrap();
        assert_eq!(p.text.as_deref(), Some("脱敏后"));
        assert!(p.blocked.is_none());

        let p = MessagePatch::from_value(&json!({ "block": "含敏感词" })).unwrap();
        assert_eq!(p.blocked.as_deref(), Some("含敏感词"));

        // 非对象 / 无字段 → 无操作
        assert!(MessagePatch::from_value(&json!("x")).unwrap().text.is_none());
    }

    /// `args` 必须是 JSON 对象：别的形状静默丢弃（工具 schema 的 `parameters` 恒为 object）
    #[test]
    fn tool_patch_args_only_objects() {
        let p = ToolPatch::from_value(&json!({ "args": { "a": 1 } })).unwrap();
        assert_eq!(p.args, Some(json!({ "a": 1 })));

        assert!(ToolPatch::from_value(&json!({ "args": "字符串" })).unwrap().args.is_none());
        assert!(ToolPatch::from_value(&json!({ "args": [1, 2] })).unwrap().args.is_none());
        assert!(ToolPatch::from_value(&json!({ "args": null })).unwrap().args.is_none());
    }

    #[test]
    fn tool_patch_result_and_block() {
        let p = ToolPatch::from_value(&json!({ "result": "改写" })).unwrap();
        assert_eq!(p.result.as_deref(), Some("改写"));
        // 非字符串一律不接（避免把对象写进 tool_result 的文本位置）
        assert!(ToolPatch::from_value(&json!({ "result": { "a": 1 } }))
            .unwrap()
            .result
            .is_none());
    }

    /// `response.after` **没有拦截位**：返回 `block` 也不产生拦截，`onError: block` 也不生效
    #[test]
    fn response_patch_has_no_block_semantics() {
        let p = ResponsePatch::from_value(&json!({ "block": true, "text": "x" })).unwrap();
        assert_eq!(p.text.as_deref(), Some("x"));
        assert!(p.blocked().is_none(), "这个挂载点不该能拦断已经发生的回复");

        let mut p = ResponsePatch::default();
        p.set_blocked("插件坏了".to_string());
        assert!(p.blocked().is_none(), "onError=block 对这个点无效");
    }

    /// `session.before` 的多段追加按顺序拼接：两个插件各自的约定谁也不该盖掉谁
    #[test]
    fn session_patch_appends_are_concatenated() {
        let mut a = SessionPatch::from_value(&json!({ "systemPromptAppend": "A" })).unwrap();
        let b = SessionPatch::from_value(&json!({ "systemPromptAppend": "B" })).unwrap();
        a.merge(b);
        assert_eq!(a.system_prompt_append.as_deref(), Some("AB"));
    }

    #[test]
    fn session_patch_block_and_set_blocked() {
        let p = SessionPatch::from_value(&json!({ "block": "不允许" })).unwrap();
        assert_eq!(p.blocked.as_deref(), Some("不允许"));

        let mut p = SessionPatch::default();
        p.set_blocked("插件坏了".to_string());
        assert_eq!(p.blocked.as_deref(), Some("插件坏了"));
    }
}
