//! 引擎侧出口：`HookHost` trait + 全局 attach（与 `mcp::host` 同一模式）。
//!
//! 为什么用全局而不是给 `AgentEngine::with_deps` 再加一个依赖参数：那个构造器已有 7 个依赖，
//! 再加一个会触发 `clippy::too_many_arguments`，还要同步改 GUI / CLI 两处装配点；MCP 已经证明
//! 「trait + 全局 attach + Noop 默认」这条路能同时服务 GUI / CLI / 测试。
//!
//! 未 attach（单元测试、CLI 早期）→ [`NoopHookHost`] → 插件功能整体静默不生效，主流程零影响。
//!
//! ⚠️ 本 trait **只做数据变换，不发事件**：拦截提示由调用方（`llm_round`，手里有 `EventSink`）
//! emit。引擎的「谁持有 sink、谁发事件」边界不因为插件而破例。

use crate::agent::types::ChatRequest;
use async_trait::async_trait;
use once_cell::sync::OnceCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};

/// 这次请求是「哪一类调用」。
///
/// 同一个 `request.before` 会被三种调用触发：正常对话、压缩上下文、生成标题。
/// 它们的入参形状相同（都是 `ChatRequest`），但语义差别很大：
/// * 压缩请求的 `messages` 是**整段待压缩历史**，且末尾多了一条摘要指令；
/// * 标题请求不带系统提示词（`systemPrompt` 恒为 `None`）、`tools` 为空；
/// * 只有 `Chat` 的 `round` 是真实的对话轮次，另外两种是内部一次性调用。
///
/// 不区分的话，插件没法写「只在真实对话时加某个头」这类判断。
/// 默认 `Chat`：老调用点（以及单向的 `HookMeta { .. }` 字面量）不必改。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HookKind {
    /// 正常对话请求（用户在聊天）
    #[default]
    Chat,
    /// 上下文压缩：把一段历史摘要成一条
    Compress,
    /// 生成会话标题：极短输出、非流式
    Title,
}

impl HookKind {
    /// 下发进 JS 快照的 `kind` 值（与前端补全表 / 文档同一套字面量）
    pub fn as_str(self) -> &'static str {
        match self {
            HookKind::Chat => "chat",
            HookKind::Compress => "compress",
            HookKind::Title => "title",
        }
    }
}

/// 一次钩子调用的上下文（只带插件需要的只读事实）
#[derive(Debug, Clone, Default)]
pub struct HookMeta {
    pub session_id: String,
    pub model: String,
    /// 本次 LLM 轮次（1 基），透传自 `iteration` 的计数。
    ///
    /// ⚠️ 只有 [`HookKind::Chat`] 时才是对话轮次；压缩 / 标题传的是调用方当下的计数，
    /// 插件要判断「这是不是一次真实对话」请用 [`HookMeta::kind`]。
    pub round: i64,
    /// 调用场景（见 [`HookKind`]）
    pub kind: HookKind,
    /// 供应商信息（见 [`ProviderFacts`]）。
    ///
    /// ⚠️ **不得包含 apiKey**：插件拿到密钥就能把它发到任意地方。
    /// 构造时只填 [`ProviderFacts::safe`] 允许的字段。
    pub provider: ProviderFacts,
}

/// 下发给插件的**供应商只读事实**（不含密钥）。
///
/// 为什么需要它：插件常见的真实需求是「按供应商路由 / 加头 / 判断协议」，
/// 而这些信息在请求体里都没有 —— `req.model` 只是模型名。
///
/// 四个字段的口径：
/// * `providerType`：接口协议（`openai` / `anthropic` / `responses` / `gemini`），
///   插件据此决定加什么头（如 anthropic 的 `anthropic-version` 侧信息）；
/// * `baseUrl`：API 地址，用于按端点分流（自建网关 vs 官方端点）；
/// * `name`：供应商展示名，比匹配 URL 更稳的判据；
/// * `providerId`：配置 id（同一家供应商可能有多份配置，名字可能重复）。
///
/// ⚠️ **永远不放 apiKey**（见 [`ProviderFacts::safe`]）。
#[derive(Debug, Clone, Default)]
pub struct ProviderFacts {
    pub provider_type: String,
    pub base_url: String,
    pub name: String,
    pub provider_id: String,
}

impl ProviderFacts {
    /// 从连接信息里挑出**可以给插件看**的那几个字段。
    ///
    /// 这是唯一的下发口：所有构造点都走它，就不会有人顺手把 `api_key` 带进快照。
    /// （`ProviderConnection::api_key` 字段本身就在那里，直接 `..Default::default()`
    /// 或逐字段抄很容易错。）
    pub fn safe(conn: &crate::agent::types::ProviderConnection) -> Self {
        Self {
            provider_type: conn.provider_type.clone(),
            base_url: conn.base_url.clone(),
            name: conn.provider_name.clone(),
            provider_id: conn.provider_id.clone(),
        }
    }
}

impl HookMeta {
    /// 构造对话请求的 meta（最常见的一种，`kind = Chat`）
    pub fn chat(session_id: impl Into<String>, model: impl Into<String>, round: i64) -> Self {
        Self {
            session_id: session_id.into(),
            model: model.into(),
            round,
            kind: HookKind::Chat,
            // 调用点自己填（拿得到连接信息时用 `ProviderFacts::safe`）；
            // 默认空 = 插件看到空串，不报错也不猜
            provider: ProviderFacts::default(),
        }
    }
}

/// 钩子执行结果
///
/// ⚠️ 曾经有个 `messages_rewritten`，插件改过消息时要让调用方重跑一次协议清洗。
/// `messages` 已从契约移除（见 `outcome.rs`），这个字段也随之不存在了 ——
/// 插件现在能动的东西里只有 `systemPrompt`，不涉及工具协议。
#[derive(Debug, Clone, Default)]
pub struct RequestHookOutcome {
    /// `Some(reason)` → 调用方**必须**放弃本次请求（并把 reason 如实给用户）
    pub blocked: Option<String>,
}

#[async_trait]
pub trait HookHost: Send + Sync {
    /// 请求发送前：允许改 `req`（额外头 / 系统提示词 / 消息副本），或整体拦截。
    async fn before_request(&self, req: &mut ChatRequest, meta: &HookMeta) -> RequestHookOutcome;
}

/// 未接入插件时的空实现
pub struct NoopHookHost;

#[async_trait]
impl HookHost for NoopHookHost {
    async fn before_request(&self, _req: &mut ChatRequest, _meta: &HookMeta) -> RequestHookOutcome {
        RequestHookOutcome::default()
    }
}

static HOST: OnceCell<RwLock<Arc<dyn HookHost>>> = OnceCell::new();
static ATTACHED: AtomicBool = AtomicBool::new(false);

fn slot() -> &'static RwLock<Arc<dyn HookHost>> {
    HOST.get_or_init(|| RwLock::new(Arc::new(NoopHookHost)))
}

/// 挂上真实实现（GUI / CLI 启动时各调一次）
pub fn attach(host: Arc<dyn HookHost>) {
    match slot().write() {
        Ok(mut g) => *g = host,
        Err(poisoned) => *poisoned.into_inner() = host,
    }
    ATTACHED.store(true, Ordering::SeqCst);
}

/// 摘掉实现（测试收尾用；进程内正常运行时不需要）
pub fn detach() {
    match slot().write() {
        Ok(mut g) => *g = Arc::new(NoopHookHost),
        Err(poisoned) => *poisoned.into_inner() = Arc::new(NoopHookHost),
    }
    ATTACHED.store(false, Ordering::SeqCst);
}

/// 当前实现（未 attach 时是 Noop）
pub fn host() -> Arc<dyn HookHost> {
    match slot().read() {
        Ok(g) => g.clone(),
        Err(poisoned) => poisoned.into_inner().clone(),
    }
}

pub fn is_attached() -> bool {
    ATTACHED.load(Ordering::SeqCst)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_request() -> ChatRequest {
        ChatRequest {
            model: "m".to_string(),
            messages: Vec::new(),
            system_prompt: None,
            tools: Vec::new(),
            temperature: 0.0,
            top_p: 1.0,
            max_tokens: 1,
            stream: false,
            tool_choice: "auto".to_string(),
            reasoning_effort: None,
            thinking: None,
            extra_headers: Vec::new(),
        }
    }

    /// 未 attach → Noop：请求一点也不能被动过
    #[tokio::test]
    async fn noop_host_changes_nothing() {
        detach();
        let mut req = empty_request();
        let out = host()
            .before_request(&mut req, &HookMeta::chat("s", "m", 1))
            .await;
        assert!(out.blocked.is_none());
        assert!(req.extra_headers.is_empty());
        assert!(req.system_prompt.is_none());
        assert!(!is_attached());
    }
}
