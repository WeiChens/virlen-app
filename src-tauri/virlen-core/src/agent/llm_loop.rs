//! LLM 轮次编排 — 合并「LLM 调用 → 工具执行」为一个共享步骤
//!
//! 移植自 `src/domain/engine/llm-loop.ts`。

use super::bridge::AgentBridgeState;
use super::cancellation::CancellationToken;
use super::compress::context_tokens;
use super::context_limit::ContextLimit;
use super::event_sink::EventSink;
use super::host::HostEnv;
use super::llm_round::{do_llm_round, finalize_assistant_message};
use super::provider::Provider;
use crate::session_db::SessionRepo;
use super::tool_executor::{create_run, execute_tool_steps};
use super::types::{Message, NativeToolSecurity, Run, Session, ToolCallContext, ToolDefinition};

pub struct ExecuteLlmRoundParams<'a> {
    pub session: &'a Session,
    pub provider: &'a dyn Provider,
    pub tool_defs: &'a [ToolDefinition],
    pub messages: &'a [Message],
    pub session_id: &'a str,
    pub cancel: &'a CancellationToken,
    pub sink: &'a dyn EventSink,
    pub bridge: &'a AgentBridgeState,
    pub skills: Option<Vec<String>>,
    /// 原生工具安全配置（None 时工具全部走 JS 桥）
    pub security: Option<NativeToolSecurity>,
    pub effective_max_tokens: i64,
    pub reasoning_effort: Option<String>,
    /// 消息持久化仓库（直接 SQLite 直落，用于执行过程中增量保存）
    pub repo: &'a dyn SessionRepo,
    /// 宿主环境（原生工具 `vision_analyze` 需要「模型文件在哪」）
    pub host: &'a dyn HostEnv,
    /// 应用配置仓储（`app_settings`）—— 原生工具 `web_search` 读搜索源配置
    pub settings: &'a dyn crate::session_db::SettingsRepo,
    /// 长期记忆仓储（`memories` 表）—— 原生工具 `memory_*` 直读它
    pub memory: &'a dyn crate::session_db::MemoryRepo,
    /// Provider 类型（openai / anthropic / gemini）—— 用量记账 + 下发给插件
    pub provider_type: &'a str,
    /// Provider 配置 id —— 用量记账 + 下发给插件
    pub provider_config_id: &'a str,
    /// 下发给 hook 插件的供应商只读事实（地址 / 协议 / 名字，**不含 apiKey**）。
    ///
    /// 为什么单独传而不是从 `provider` 里取：`Provider` trait 刻意不暴露连接信息
    /// （密钥不该在能扩散的 trait 上），所以连接侧事实只能从装配点往下传。
    pub hook_provider: &'a crate::hooks::ProviderFacts,
    pub persist_snapshot: Option<super::PersistSnapshotFn<'a>>,
    pub clear_snapshot: Option<&'a (dyn Fn(&str) + Sync + Send)>,
    /// 当前 LLM 轮次序号（1 基），透传给 engine.round.* 埋点
    pub round: i64,
    /// 上下文硬阈值（默认 250% × 上下文窗口）：本轮 LLM 请求发出前先判一次，
    /// 超线就不再发请求（见 `context_limit` 模块头）
    pub context_limit: ContextLimit,
}

pub struct ExecuteLlmRoundResult {
    /// 非 None 表示本轮有 tool calls
    pub ctx: Option<ToolCallContext>,
    pub assistant_message: Message,
    pub tool_result_messages: Vec<Message>,
    /// 是否被暂停（用户暂存）或取消
    pub paused: bool,
}

/// 执行一轮「LLM 调用 →（如有 tool calls）执行工具」。
pub async fn execute_llm_round(
    params: ExecuteLlmRoundParams<'_>,
) -> Result<ExecuteLlmRoundResult, String> {
    let ExecuteLlmRoundParams {
        session,
        provider,
        tool_defs,
        messages,
        session_id,
        cancel,
        sink,
        bridge,
        skills,
        security,
        effective_max_tokens,
        reasoning_effort,
        repo,
        host,
        settings,
        memory,
        provider_type,
        provider_config_id,
        hook_provider,
        persist_snapshot,
        clear_snapshot,
        round,
        context_limit,
    } = params;

    // 上下文硬阈值：本轮是「下一轮 agent 循环」的入口 —— 上一轮已落进 `messages` 的真实用量
    // 超过阈值就不再发这次 LLM 请求，直接以错误终止本轮对话（口径见 `context_limit` 模块头）。
    // 自动继续开启时，超硬阈值已在轮次边界（`auto_continue_round_boundary`）先强制压缩再
    // 继续本轮 → 这里只在自动继续关闭 / 迭代模式 / 压缩失败 / 压后仍超阈值时兜底报错。
    // ⚠️ 必须在 `do_llm_round` 之前：那里会创建 assistant 占位消息并落库，拦晚了会多一条空回复。
    if let Some(used) = context_tokens(messages) {
        if context_limit.exceeded(used) {
            return Err(context_limit.exceeded_message(used));
        }
    }

    let model = session.model_id.clone();

    // 计时起点：只包住 LLM 请求（不含工具执行），与 TS 引擎 `llm-round.ts` 的
    // `roundStart → recordUsage` 区间对齐（铁律 1），UI 据此算 tok/s。
    let round_started_ms = crate::telemetry::now_ms();
    let output = do_llm_round(
        session,
        provider,
        tool_defs,
        messages,
        cancel,
        sink,
        session_id,
        Some(effective_max_tokens),
        reasoning_effort.as_deref(),
        round,
        repo,
        hook_provider,
    )
    .await?;
    let round_duration_ms = crate::telemetry::now_ms() - round_started_ms;

    // provider 采集的传输侧事实（请求体大小 / 等响应头 / 等首字节）——
    // 必须在本轮结束后立即取走，否则会残留到下一轮请求头上。
    let request_metrics = provider.take_request_metrics();

    // 用量记账（kind=chat_round）——与 TS 引擎 `engine.round.end` 处对齐（铁律 1）。
    // 有 tool calls 时用量在 `ctx.assistant_message` 上（ctx 里的消息才是被流式更新过的那条），
    // 无 tool calls 时在返回的 `assistant_message` 上。
    let (ledger_message_id, ledger_usage) = match output.ctx.as_ref() {
        Some(ctx) => (
            ctx.assistant_message.id.clone(),
            ctx.assistant_message.usage.clone(),
        ),
        None => (
            output.assistant_message.id.clone(),
            output.assistant_message.usage.clone(),
        ),
    };
    crate::agent::usage::record_usage(
        repo,
        session_id,
        session,
        provider_type,
        provider_config_id,
        "chat_round",
        Some(round),
        Some(&ledger_message_id),
        ledger_usage,
        false,
        Some(round_duration_ms),
        request_metrics,
    )
    .await;

    // 没有 tool calls：LLM 直接给出文字回答
    let mut ctx = match output.ctx {
        None => {
            // ⚠️ 纯文本回复也必须**定稿**（streaming=false + model）：否则落库的那一行永远带着
            // `streaming=1` —— 重启后被当成「未定稿」，界面也会一直显示流式光标（线上旧账正是如此）。
            let mut message = output.assistant_message;
            finalize_assistant_message(&mut message, &model, sink, session_id);
            return Ok(ExecuteLlmRoundResult {
                ctx: None,
                assistant_message: message,
                tool_result_messages: Vec::new(),
                paused: false,
            })
        }
        Some(ctx) => ctx,
    };

    // 有 tool calls：结束 streaming 标记
    finalize_assistant_message(&mut ctx.assistant_message, &model, sink, session_id);

    // 关键：LLM 已产出 tool_calls → 在执行工具之前立即落库 assistant 消息，
    // 即使后续工具执行中途崩溃/卡死，这条「agent 调用工具」的记录也不丢失。
    // （不刷新会话时间，见 SessionRepo::append_messages）
    if let Err(e) = repo
        .append_messages_if_alive(session_id, &[ctx.assistant_message.clone()])
        .await
    {
        eprintln!("[session_db] 写入助手(tool_call)消息失败: {}", e);
    }

    let mut run = create_run(session_id, &ctx, round);
    if let Some(p) = persist_snapshot {
        p(session_id, &run);
    }

    let persist_closure: Option<super::BoxedPersistSnapshotFn<'_>> = persist_snapshot.map(|p| {
        let c = move |r: &Run| {
            p(session_id, r);
        };
        Box::new(c) as Box<dyn Fn(&Run) + Sync + Send>
    });
    let persist_ref: Option<&(dyn Fn(&Run) + Sync + Send)> = persist_closure.as_deref();

    // tool.before / tool.after 的上下文：`kind = Tool`（与 request.before 的 chat/compress/title 区分）
    let tool_hook_meta = crate::hooks::HookMeta {
        kind: crate::hooks::HookKind::Tool,
        provider: hook_provider.clone(),
        ..crate::hooks::HookMeta::chat(session_id, model.clone(), round)
    };

    let (completed, tool_result_messages) = execute_tool_steps(
        &mut run,
        cancel,
        sink,
        bridge,
        skills,
        security,
        persist_ref,
        repo,
        host,
        settings,
        memory,
        &tool_hook_meta,
    )
    .await;

    if !completed {
        // 被暂停（用户暂存）或取消 — 快照保留，供断点恢复
        return Ok(ExecuteLlmRoundResult {
            ctx: Some(ctx.clone()),
            assistant_message: ctx.assistant_message.clone(),
            tool_result_messages,
            paused: true,
        });
    }

    if let Some(c) = clear_snapshot {
        c(session_id);
    }
    Ok(ExecuteLlmRoundResult {
        ctx: Some(ctx.clone()),
        assistant_message: ctx.assistant_message.clone(),
        tool_result_messages,
        paused: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::event_sink::TestEventSink;
    use crate::agent::provider::Provider;
    use crate::agent::types::{SessionParams, StreamEvent, TokenUsage};
    use crate::session_db::{NoopMemoryRepo, NoopSettingsRepo};
    use async_trait::async_trait;
    use serde_json::json;

    /// 阈值已超时**一次请求都不该发**：被调即 panic
    struct PanicProvider;

    #[async_trait]
    impl Provider for PanicProvider {
        async fn chat(
            &self,
            _request: &crate::agent::types::ChatRequest,
            _cancel: &CancellationToken,
        ) -> Result<Message, String> {
            panic!("上下文已超阈值，不应再发起 LLM 请求");
        }

        async fn chat_stream(
            &self,
            _request: &crate::agent::types::ChatRequest,
            _cancel: &CancellationToken,
            _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        ) -> Result<(), String> {
            panic!("上下文已超阈值，不应再发起 LLM 请求");
        }
    }

    fn session() -> Session {
        Session {
            id: "s1".into(),
            title: "t".into(),
            messages: vec![],
            provider_config_id: "p1".into(),
            model_id: "model-x".into(),
            system_prompt: String::new(),
            params: SessionParams {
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
            tags: vec![],
            workspace: None,
            agent_id: None,
            allowed_tools: None,
            skills: None,
            system_prompt_manually_edited: None,
            auto_continue: Default::default(),
        }
    }

    /// 上一轮真实用量（`usage.totalTokens`）已超阈值 → 本轮在发请求前就被拦下。
    ///
    /// 顺便钉住两件事：不创建 assistant 占位消息（`PanicProvider` 也证明没发请求）、
    /// 报错文案带占用 / 阈值 / 窗口 / 百分比。
    #[tokio::test]
    async fn context_over_threshold_stops_before_next_llm_request() {
        let messages = vec![Message {
            id: "a1".into(),
            role: "assistant".into(),
            content: json!("reply"),
            usage: Some(TokenUsage {
                prompt_tokens: 200_000,
                completion_tokens: 50_001,
                total_tokens: 250_001,
                cached_tokens: None,
                cache_write_tokens: None,
            }),
            ..Default::default()
        }];
        let limit = ContextLimit::from_map(
            json!({ "contextWindowTokens": 100_000, "contextThresholdPercent": 250 })
                .as_object()
                .unwrap(),
        );
        assert_eq!(limit.threshold_tokens, 250_000);

        let provider = PanicProvider;
        let sink = TestEventSink::new();
        let cancel = CancellationToken::new();
        let bridge = AgentBridgeState::default();
        let host = crate::host::default_host();
        let err = match execute_llm_round(ExecuteLlmRoundParams {
            session: &session(),
            provider: &provider,
            tool_defs: &[],
            messages: &messages,
            session_id: "s1",
            cancel: &cancel,
            sink: &sink,
            bridge: &bridge,
            skills: None,
            security: None,
            effective_max_tokens: 100,
            reasoning_effort: None,
            repo: &crate::session_db::NoopSessionRepo,
            host: host.as_ref(),
            settings: &NoopSettingsRepo,
            memory: &NoopMemoryRepo,
            provider_type: "",
            provider_config_id: "",
            hook_provider: &Default::default(),
            persist_snapshot: None,
            clear_snapshot: None,
            round: 2,
            context_limit: limit,
        })
        .await
        {
            Ok(_) => panic!("超阈值必须返回错误"),
            Err(e) => e,
        };

        assert!(err.contains("250k"), "文案应带占用与阈值: {err}");
        assert!(err.contains("100k"), "文案应带上下文窗口: {err}");
        assert!(err.contains("250%"), "文案应带阈值百分比: {err}");
        assert!(err.contains("已终止本轮对话"), "{err}");
        // 拦在 do_llm_round 之前 → 连 assistant 占位事件也不应发出
        let events = sink.events.lock().unwrap();
        assert!(
            !events
                .iter()
                .any(|(_, v)| v["type"].as_str() == Some("assistant_message_created")),
            "超阈值时不应创建 assistant 占位消息: {events:?}"
        );
    }
}
