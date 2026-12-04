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

/// 一次钩子调用的上下文（只带插件需要的只读事实）
#[derive(Debug, Clone)]
pub struct HookMeta {
    pub session_id: String,
    pub model: String,
    /// 本次 LLM 轮次（1 基），透传自 `iteration` 的计数
    pub round: i64,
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
            .before_request(
                &mut req,
                &HookMeta {
                    session_id: "s".to_string(),
                    model: "m".to_string(),
                    round: 1,
                },
            )
            .await;
        assert!(out.blocked.is_none());
        assert!(req.extra_headers.is_empty());
        assert!(req.system_prompt.is_none());
        assert!(!is_attached());
    }
}
