//! LLM 轮次处理 — 流式/非流式请求、tool_use 收集
//!
//! 移植自 `src/domain/engine/llm-round.ts`，合并了 llm-loop.ts 中的
//! assistant 消息拦截逻辑（Rust 直接构造并返回最终 assistant 消息）。

use super::cancellation::CancellationToken;
use super::event_sink::EventSink;
use super::provider::Provider;
use super::types::{
    AgentEvent, ChatRequest, Message, Session, StreamEvent, ToolCallContext, ToolDefinition,
    ToolUseContent,
};
use crate::session_db::SessionRepo;
use serde_json::json;
use serde_json::Value;

pub struct LlmRoundOutput {
    /// 非 None 表示本轮有 tool calls
    pub ctx: Option<ToolCallContext>,
    /// 本轮最终 assistant 消息
    pub assistant_message: Message,
}

/// 执行一轮 LLM 调用（流式 / 非流式），收集 text + tool_calls
///
/// `#[allow(too_many_arguments)]`：一轮调用的输入本就是「会话 + 供应商 + 工具表 + 历史 +
/// 取消 + 事件出口 + 会话 id + 覆盖项 + 推理档位」，全是独立事实，收结构体只是换个写法。
#[allow(clippy::too_many_arguments)]
pub async fn do_llm_round(
    session: &Session,
    provider: &dyn Provider,
    tool_defs: &[ToolDefinition],
    current_messages: &[Message],
    cancel: &CancellationToken,
    sink: &dyn EventSink,
    session_id: &str,
    override_max_tokens: Option<i64>,
    reasoning_effort: Option<&str>,
    round: i64,
    repo: &dyn SessionRepo,
) -> Result<LlmRoundOutput, String> {
    let model = session.model_id.clone();
    let system_prompt = if session.system_prompt.trim().is_empty() {
        "You are a helpful AI assistant.".to_string()
    } else {
        session.system_prompt.clone()
    };

    let assistant_message = Message {
        id: uuid::Uuid::new_v4().to_string(),
        role: "assistant".to_string(),
        content: Value::String(String::new()),
        timestamp: now_ms(),
        streaming: Some(true),
        ..Default::default()
    };

    // 通知前端创建 assistant 消息（chat-service 会持久化）
    sink.emit_agent_event(
        session_id,
        &AgentEvent::new(
            "assistant_message_created",
            json!({ "message": assistant_message }),
        ),
    );

    // **未定稿占位**：崩溃检测的权威信号（契约见 `SessionRepo::repair_tail`）。
    // 结算时用同 id 整行覆盖（upsert），所以只有“轮次中途退出”才可能把它留在库里。
    // 没有它就无法区分“崩在流式途中”与“用户发了消息但什么都没发生”——
    // 引擎只在结算时落 assistant 消息，崩在途中的那次输出本来会彻底消失。
    let mut pending = assistant_message.clone();
    pending.ui_data = Some(json!({ "pending": true }));
    if let Err(e) = repo
        .append_messages_if_alive(session_id, std::slice::from_ref(&pending))
        .await
    {
        eprintln!("[session_db] 写入未定稿占位失败（崩溃检测将不可用）: {}", e);
    }

    let mut ctx = ToolCallContext {
        assistant_message: assistant_message.clone(),
        tool_uses: Vec::new(),
        round_content: String::new(),
        reasoning_content: String::new(),
    };

    // 过滤掉当前 assistant 消息（避免重复）
    let messages: Vec<Message> = current_messages
        .iter()
        .filter(|m| m.id != assistant_message.id)
        .cloned()
        .collect();

    // ⚠️ 每次请求组装前清洗工具协议：同 `tool_call_id` 重复的 tool 返回、无 id 的孤儿 tool 消息
    // 都会让服务端直接 400（`tool must be a response to a preceding message with 'tool_calls'`）。
    // 这是**唯一收口**（GUI / CLI / 桥接 Provider 同一条路），只修请求副本、不回写库。
    let (messages, repair) = super::message_protocol::repair_tool_protocol(messages);

    let mut request = ChatRequest {
        model: model.clone(),
        messages,
        system_prompt: Some(system_prompt),
        tools: tool_defs.to_vec(),
        temperature: session.params.temperature,
        top_p: session.params.top_p,
        max_tokens: override_max_tokens.unwrap_or(session.params.max_tokens),
        stream: session.params.stream,
        tool_choice: "auto".to_string(),
        reasoning_effort: reasoning_effort.map(String::from),
        // 普通聊天不禁用思考（只有标题生成那种短输出场景才需要）
        thinking: None,
        // hook 插件在这里注入（`request.before`），初始为空
        extra_headers: Vec::new(),
    };

    // ── request.before 插件钩子 ──
    // 位置很关键：在 `repair_tool_protocol` **之后**、provider 之前 ——
    // 插件看到的是已经合法化的消息协议；它改完再冲洗一次，避免插件删/增 tool 消息后上游 400。
    // 未 attach 时是 Noop，零开销。
    let hook_outcome = crate::hooks::host()
        .before_request(
            &mut request,
            &crate::hooks::HookMeta {
                session_id: session_id.to_string(),
                model: model.clone(),
                round,
            },
        )
        .await;
    if let Some(reason) = hook_outcome.blocked {
        // ⚠️ 不新增 `hook_blocked` 事件：`AgentEventType` 是 TS 类型 / TS emit / Rust emit /
        // chat-service 四方共享契约（铁律 2），单边新增等于静默失效。v1 先用既有错误通道
        // 把原因如实带给用户（前端 error banner），P3 接插件界面时再四处一起加事件。
        return Err(reason);
    }
    if hook_outcome.messages_rewritten {
        // 插件改过消息副本 → 必须重跑协议清洗（只修副本，不回写库）
        let (fixed, hook_repair) = super::message_protocol::repair_tool_protocol(request.messages);
        request.messages = fixed;
        if hook_repair.changed() {
            crate::telemetry::track(
                "engine.protocol.repair",
                json!({
                    "source": "hook",
                    "removed_duplicate": hook_repair.removed_duplicate,
                    "removed_orphan": hook_repair.removed_orphan,
                    "moved": hook_repair.moved,
                    "filled": hook_repair.filled,
                }),
            );
        }
    }

    let trace_id = crate::telemetry::get_session_trace(session_id).unwrap_or_default();
    if repair.changed() {
        crate::telemetry::track(
            "engine.protocol.repair",
            json!({
                "trace_id": trace_id,
                "round": round,
                "removed_duplicate": repair.removed_duplicate,
                "removed_orphan": repair.removed_orphan,
                "moved": repair.moved,
                "filled": repair.filled,
            }),
        );
    }
    let round_started = now_ms();
    crate::telemetry::track(
        "engine.round.start",
        json!({
            "trace_id": trace_id,
            "round": round,
            "msg_count": request.messages.len(),
            "req_tokens_est": estimate_req_tokens(&request.messages),
        }),
    );

    let stream_result = if session.params.stream {
        handle_streaming(
            provider,
            &request,
            &mut ctx,
            &model,
            cancel,
            sink,
            session_id,
            repo,
        )
        .await
    } else {
        handle_non_streaming(provider, &request, &mut ctx, cancel).await
    };

    crate::telemetry::track(
        "engine.round.end",
        json!({
            "trace_id": trace_id,
            "round": round,
            "duration_ms": now_ms() - round_started,
            "usage": ctx.assistant_message.usage.as_ref().map(|u| json!({
                "prompt": u.prompt_tokens,
                "completion": u.completion_tokens,
                "total": u.total_tokens,
            })),
            "tool_uses_count": ctx.tool_uses.len(),
            "status": if stream_result.is_err() { "fail" } else { "success" },
        }),
    );

    if let Err(e) = stream_result {
        // 用户取消：保留已收集的部分内容，正常结束（不当作错误）
        if cancel.is_cancelled() {
            finalize_assistant_message(&mut ctx.assistant_message, &model, sink, session_id);
            return Ok(LlmRoundOutput {
                ctx: None,
                assistant_message: ctx.assistant_message,
            });
        }
        return Err(e);
    }

    // 没有 tool calls → 结束循环
    if ctx.tool_uses.is_empty() {
        finalize_assistant_message(&mut ctx.assistant_message, &model, sink, session_id);
        return Ok(LlmRoundOutput {
            ctx: None,
            assistant_message: ctx.assistant_message,
        });
    }

    Ok(LlmRoundOutput {
        ctx: Some(ctx),
        assistant_message,
    })
}

/// 流式事件发送节流间隔（毫秒）— 最多合并约一帧的增量
///
/// 这个值就是正文尾部可见延迟的上限：增量在窗口内积压，只有窗口到点（或流结束的 force_flush）
/// 才发出。而「正文结束 → 工具调用出现」之间存在一段零事件空窗 —— provider 在累积 tool 参数
/// JSON 期间不发任何事件（见 `provider/openai.rs`：tool_calls 分片只进 `tool_acc`，直到
/// `finish_reason` 才发一条 `ToolUse`），空窗里积压的尾部正文就一直不显示，表现为「回复正文
/// 没显示全 / 像是停在半句话」。取一帧（16ms）可把这段延迟压到不可见。
///
/// 不能取消节流：同一帧内到达的多个 token 合并成一次 UI 更新，避免前端为每个 token 都重建
/// 一次消息对象。本值只影响事件密度，不影响载荷大小（见 `flush_stream_state`）。
const STREAM_THROTTLE_MS: i64 = 16;
// 编译期钉住：节流窗口 = 正文尾部可见延迟的上限，必须在一帧内（~16ms）。
// 回归背景：provider 累积 tool 参数 JSON 期间**零事件**，窗口过大时这段空窗里积压的尾部
// 正文就不显示（「回复没显示全 / 停在半句话」）。
const _: () = assert!(
    STREAM_THROTTLE_MS <= 20,
    "STREAM_THROTTLE_MS 须在一帧内（<=20ms）"
);

/// 流式正文**落库**的节流窗口（比 UI 节流粗得多）。
///
/// 两个节流的服务对象不同：`STREAM_THROTTLE_MS` 控制「屏幕一帧看到多少字」，这里控制
/// 「每秒写几条 SQL」。取值只影响「进程被杀时最多丢多少已产出内容」—— 定在 700ms
/// 意味着最长丢小半句，而一轮长回复的写入次数仍在个位数。
const STREAM_PERSIST_MS: i64 = 700;

/// 流式事件节流器 — 距上次发送不足 interval_ms 时丢弃中间事件，force_flush 强制补发
struct StreamEventThrottle {
    interval_ms: i64,
    last_emit_ms: i64,
}

impl StreamEventThrottle {
    fn new(interval_ms: i64) -> Self {
        Self {
            interval_ms,
            last_emit_ms: 0,
        }
    }

    /// 距上次发送已超过间隔 → 允许发送并更新时间戳
    fn allow(&mut self) -> bool {
        let now = now_ms();
        if now - self.last_emit_ms >= self.interval_ms {
            self.last_emit_ms = now;
            true
        } else {
            false
        }
    }

    /// 强制下一次 allow() 返回 true（流结束时补发剩余增量）
    fn force_flush(&mut self) {
        self.last_emit_ms = 0;
    }
}

/// 批量发送累积的流式增量（assistant_message_updated + stream_event）；无 pending 内容时直接返回。
///
/// 正文只回传增量（`patch.contentDelta`）：本函数约每 60ms 触发一次，若每次回传累积全量，单次载荷随内容
/// 线性增长、整轮通信量即 O(n²)。全量正文由流结束帧兜底（`sync_assistant` /
/// `finalize_assistant_message`），个别增量丢失也会被最终帧纠正。
///
/// ⚠️ 两个事件必须成对发出（同一次调用、同一份 delta）：`virlen-cli` 的两条输出路径各取其一（`run` /
/// 顺序输出模式读 `stream_event.delta`，TUI 读 `patch.contentDelta`）。只发其中一个不会让任何一侧报错，
/// 只会让那一侧静默丢正文 —— 由单测逐条钉住。
fn flush_stream_state(
    ctx: &ToolCallContext,
    model: &str,
    sink: &dyn EventSink,
    session_id: &str,
    pending_delta: &str,
    pending_reasoning: &Option<String>,
) {
    let has_delta = !pending_delta.is_empty();
    let has_reasoning = pending_reasoning.is_some();
    if !has_delta && !has_reasoning {
        return;
    }
    // 一个 flush 只发一条 assistant_message_updated：正文走增量，思考走全量快照
    // （思考内容是累积快照、且只在变化时才下发，故保持全量）
    let mut patch = json!({ "streaming": true, "model": model });
    if has_delta {
        patch["contentDelta"] = json!(pending_delta);
    }
    if let Some(rc) = pending_reasoning {
        patch["reasoningContent"] = json!(rc);
    }
    sink.emit_agent_event(
        session_id,
        &AgentEvent::new(
            "assistant_message_updated",
            json!({ "messageId": ctx.assistant_message.id, "patch": patch }),
        ),
    );
    if has_delta {
        // stream_event 只承载增量本身（首 token 埋点 / pendingContent 计量）；
        // `fullContent` 无任何消费方，已移除（否则同一份全量正文一轮传两遍）
        sink.emit_agent_event(
            session_id,
            &AgentEvent::new("stream_event", json!({ "delta": pending_delta })),
        );
    }
}

/// 流式 LLM 调用处理
// 八个参数都是流式回调的上下文（取消信号 / 事件出口 / 落库口各一份），打包成结构体
// 只会把解构再写一遍（同 `cmd_compress_context` 的取舍）。
#[allow(clippy::too_many_arguments)]
async fn handle_streaming(
    provider: &dyn Provider,
    request: &ChatRequest,
    ctx: &mut ToolCallContext,
    model: &str,
    cancel: &CancellationToken,
    sink: &dyn EventSink,
    session_id: &str,
    repo: &dyn SessionRepo,
) -> Result<(), String> {
    let mut reasoning_start: Option<i64> = None;
    let mut throttle = StreamEventThrottle::new(STREAM_THROTTLE_MS);
    // 落库节流：见 `STREAM_PERSIST_MS`（首次调用即允许——`last_emit_ms` 初值为 0）
    let mut persist_throttle = StreamEventThrottle::new(STREAM_PERSIST_MS);
    let mut pending_delta = String::new();
    let mut pending_reasoning: Option<String> = None;

    let mut on_event = |event: StreamEvent| match event {
        StreamEvent::TextDelta(delta) => {
            // 首次输出正式内容 = 思考结束
            if let Some(start) = reasoning_start.take() {
                if ctx.assistant_message.reasoning_elapsed_ms.is_none() {
                    ctx.assistant_message.reasoning_elapsed_ms = Some(now_ms() - start);
                    sync_assistant(ctx, model, sink, session_id);
                }
            }
            ctx.round_content.push_str(&delta);
            let current = ctx.assistant_message.text_content();
            ctx.assistant_message.content = Value::String(current + &delta);
            // 崩溃保护：定期把已产出的正文写回 pending 行。进程若在此被杀，重开能看到
            // 半截回复（由 `repair_tail` 标成「已中断」）—— 否则那次输出会彻底消失。
            if persist_throttle.allow() {
                repo.persist_streaming_text(session_id, &ctx.assistant_message);
            }
            // 节流：累积 delta，满足 60ms 间隔才批量发送（末尾 MessageStop 强制补发）
            pending_delta.push_str(&delta);
            if throttle.allow() {
                flush_stream_state(
                    ctx,
                    model,
                    sink,
                    session_id,
                    &pending_delta,
                    &pending_reasoning,
                );
                pending_delta.clear();
                pending_reasoning = None;
            }
        }
        StreamEvent::ToolUse(tool_use) => {
            if collect_tool_use(ctx, tool_use, sink, session_id) {
                sync_assistant(ctx, model, sink, session_id);
            }
        }
        StreamEvent::Error(err) => {
            sink.emit_agent_event(session_id, &AgentEvent::error(err));
        }
        StreamEvent::Retrying {
            attempt,
            max,
            delay_ms,
            error,
        } => {
            // 请求失败、马上就要重试：给界面一条「在重试」的提示。
            // 不能当成 `error`（那会点亮错误条并写进 `sessionRuntime.error`）—— 这次并没有失败，
            // 只是多等几秒；真正的失败仍由重试耗尽后的 `Err` 走 `error` 事件。
            sink.emit_agent_event(
                session_id,
                &AgentEvent::new(
                    "retrying",
                    json!({
                        "attempt": attempt,
                        "max": max,
                        "delayMs": delay_ms,
                        // 原文给界面放在 title 里（条上只显次数）；换行不能再拼进提示文案
                        "error": error,
                    }),
                ),
            );
        }
        StreamEvent::ToolArgsProgress { index, name, chars } => {
            // ① 借这次事件把**积压的正文**发出去。
            //    参数累积期没有正文增量，尾部那段正文本来要憋到 MessageStop 的 force_flush
            //    才可见（用户看到的就是「停在半句话，该轮结束才补全」）。进度事件的到达
            //    恰好是「正文已不再增长」的信号，用它把尾巴补上。
            throttle.force_flush();
            flush_stream_state(ctx, model, sink, session_id, &pending_delta, &pending_reasoning);
            pending_delta.clear();
            pending_reasoning = None;
            // ② 上报进度（provider 已按 TOOL_PROGRESS_INTERVAL_MS 节流，此处不再节流）
            sink.emit_agent_event(
                session_id,
                &AgentEvent::new(
                    "tool_progress",
                    json!({ "index": index, "name": name, "chars": chars }),
                ),
            );
        }
        StreamEvent::Idle => {
            // 静默心跳（§27）：provider 长时间没有新 chunk 时，把节流器里扣着的
            // 正文 / 思考增量刷出去 —— 无积压则是 no-op（正常流式下几乎不会走到这里）。
            if !pending_delta.is_empty() || pending_reasoning.is_some() {
                throttle.force_flush();
                flush_stream_state(
                    ctx,
                    model,
                    sink,
                    session_id,
                    &pending_delta,
                    &pending_reasoning,
                );
                pending_delta.clear();
                pending_reasoning = None;
            }
        }
        StreamEvent::ReasoningContentChange(rc) => {
            if reasoning_start.is_none() {
                reasoning_start = Some(now_ms());
            }
            ctx.reasoning_content = rc.clone();
            ctx.assistant_message.reasoning_content = Some(rc.clone());
            // 与正文同一道崩溃保护：思考内容也属于「已产出、但只存在内存里」
            if persist_throttle.allow() {
                repo.persist_streaming_text(session_id, &ctx.assistant_message);
            }
            // 节流：累积 reasoning，满足 60ms 间隔才批量发送
            pending_reasoning = Some(rc);
            if throttle.allow() {
                flush_stream_state(
                    ctx,
                    model,
                    sink,
                    session_id,
                    &pending_delta,
                    &pending_reasoning,
                );
                pending_delta.clear();
                pending_reasoning = None;
            }
        }
        StreamEvent::MessageStop {
            reasoning_content,
            usage,
        } => {
            // 流结束，若思考尚未结算则在此结算
            if let Some(start) = reasoning_start.take() {
                if ctx.assistant_message.reasoning_elapsed_ms.is_none() {
                    ctx.assistant_message.reasoning_elapsed_ms = Some(now_ms() - start);
                    sync_assistant(ctx, model, sink, session_id);
                }
            }
            if let Some(rc) = reasoning_content {
                ctx.reasoning_content = rc.clone();
                pending_reasoning = Some(rc.clone());
                ctx.assistant_message.reasoning_content = Some(rc);
            }
            if let Some(u) = usage {
                ctx.assistant_message.usage = Some(u);
            }
            // 流结束：强制补发所有剩余增量（含最终内容 / usage）
            throttle.force_flush();
            flush_stream_state(
                ctx,
                model,
                sink,
                session_id,
                &pending_delta,
                &pending_reasoning,
            );
            pending_delta.clear();
            pending_reasoning = None;
            // 确保最终状态一定同步（即使没有 pending 增量）
            sync_assistant(ctx, model, sink, session_id);
            // 流结束立即把完整正文落库：从这一刻到上游结算还有工具执行等若干步，
            // 期间被杀也不至于丢掉整轮回复（最多丢掉“未定稿”这个事实）。
            repo.persist_streaming_text(session_id, &ctx.assistant_message);
        }
    };

    provider
        .chat_stream(request, cancel, &mut on_event)
        .await
}

/// 非流式 LLM 调用处理
async fn handle_non_streaming(
    provider: &dyn Provider,
    request: &ChatRequest,
    ctx: &mut ToolCallContext,
    cancel: &CancellationToken,
) -> Result<(), String> {
    let response = provider.chat(request, cancel).await?;
    if let Value::String(s) = &response.content {
        ctx.round_content = s.clone();
        ctx.assistant_message.content = Value::String(s.clone());
    }
    if let Some(tcs) = &response.tool_calls {
        ctx.tool_uses.extend(tcs.clone());
        ctx.assistant_message.tool_calls = Some(tcs.clone());
    }
    Ok(())
}

/// 收集 tool_use，去重并同步到 assistant 消息。
/// 返回 true 表示 assistant 消息新增了 tool_call（需要触发 sync 事件）
fn collect_tool_use(
    ctx: &mut ToolCallContext,
    tool_use: ToolUseContent,
    sink: &dyn EventSink,
    session_id: &str,
) -> bool {
    let exists = ctx.tool_uses.iter().any(|t| t.id == tool_use.id);
    if !exists {
        ctx.tool_uses.push(tool_use.clone());
    }
    let already_in_assistant = ctx
        .assistant_message
        .tool_calls
        .as_ref()
        .is_some_and(|tcs| tcs.iter().any(|t| t.id == tool_use.id));
    let needs_sync = if !already_in_assistant {
        ctx.assistant_message
            .tool_calls
            .get_or_insert_with(Vec::new)
            .push(tool_use.clone());
        true
    } else {
        false
    };
    sink.emit_agent_event(session_id, &AgentEvent::new("tool_call", json!(tool_use)));
    needs_sync
}

/// 同步 assistant 消息增量到前端
fn sync_assistant(ctx: &ToolCallContext, model: &str, sink: &dyn EventSink, session_id: &str) {
    let msg = &ctx.assistant_message;
    sink.emit_agent_event(
        session_id,
        &AgentEvent::new(
            "assistant_message_updated",
            json!({
                "messageId": msg.id,
                "patch": {
                    "content": msg.content,
                    "streaming": msg.streaming.unwrap_or(false),
                    "toolCalls": msg.tool_calls,
                    "reasoningContent": msg.reasoning_content,
                    "reasoningElapsedMs": msg.reasoning_elapsed_ms,
                    "usage": msg.usage,
                    "model": model,
                }
            }),
        ),
    );
}

/// 收到 tool calls 后结束 assistant 消息的 streaming 状态（通过事件通知）
/// 同时把消息对象本身的 streaming/model 补齐（与 TS 引擎一致，保证持久化内容正确）
pub fn finalize_assistant_message(
    assistant_message: &mut Message,
    model: &str,
    sink: &dyn EventSink,
    session_id: &str,
) {
    assistant_message.streaming = Some(false);
    // 记录模型名，供 SQLite 直落时保存（此前一直为 None，导致 assistant 行 model 列为空）
    assistant_message.model = Some(model.to_string());
    sink.emit_agent_event(
        session_id,
        &AgentEvent::new(
            "assistant_message_updated",
            json!({
                "messageId": assistant_message.id,
                "patch": {
                    "content": assistant_message.content,
                    "streaming": false,
                    "toolCalls": assistant_message.tool_calls,
                    "reasoningContent": assistant_message.reasoning_content,
                    "reasoningElapsedMs": assistant_message.reasoning_elapsed_ms,
                    "usage": assistant_message.usage,
                    "model": model,
                }
            }),
        ),
    );
}

/// 粗估请求 token（字符数/4），仅用于埋点趋势，非精确计费
fn estimate_req_tokens(messages: &[Message]) -> usize {
    let mut chars = 0usize;
    for m in messages {
        match &m.content {
            Value::String(s) => chars += s.chars().count(),
            Value::Array(blocks) => {
                for b in blocks {
                    if let Some(t) = b.get("text").and_then(Value::as_str) {
                        chars += t.chars().count();
                    }
                }
            }
            _ => {}
        }
    }
    chars / 4
}

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

#[cfg(test)]
mod tests {
    use super::super::event_sink::TestEventSink;
    use super::super::provider::Provider;
    use super::super::types::SessionParams;
    use super::*;
    use async_trait::async_trait;

    /// 快速连续吐出大量 TextDelta 的 mock Provider
    struct ThrottleMockProvider {
        deltas: Vec<String>,
    }

    #[async_trait]
    impl Provider for ThrottleMockProvider {
        async fn chat(
            &self,
            _request: &ChatRequest,
            _cancel: &CancellationToken,
        ) -> Result<Message, String> {
            unreachable!("throttle 测试只走 chat_stream")
        }

        async fn chat_stream(
            &self,
            _request: &ChatRequest,
            _cancel: &CancellationToken,
            on_event: &mut (dyn FnMut(StreamEvent) + Send),
        ) -> Result<(), String> {
            for d in &self.deltas {
                on_event(StreamEvent::TextDelta(d.clone()));
            }
            on_event(StreamEvent::MessageStop {
                reasoning_content: None,
                usage: None,
            });
            Ok(())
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
        }
    }

    fn count_events(sink: &TestEventSink, event_type: &str) -> usize {
        let events = sink.events.lock().unwrap();
        events
            .iter()
            .filter(|(_, v)| v["type"].as_str() == Some(event_type))
            .count()
    }

    #[test]
    fn stream_events_are_throttled_but_final_content_is_complete() {
        // 快速连续发送 200 个 delta（远快于 60ms 间隔，节流后应只发少量事件）
        let deltas: Vec<String> = (0..200).map(|i| format!("{}", i % 10)).collect();
        let provider = ThrottleMockProvider {
            deltas: deltas.clone(),
        };
        let sink = TestEventSink::new();
        let cancel = CancellationToken::new();

        let rt = tokio::runtime::Runtime::new().unwrap();
        let out = rt.block_on(do_llm_round(
            &session(),
            &provider,
            &[],
            &[],
            &cancel,
            &sink,
            "s1",
            None,
            None,
            1,
            &crate::session_db::NoopSessionRepo,
        ));

        let output = out.expect("llm round 应成功");
        // 无 tool calls → ctx 为 None，assistant 消息内容应为全量拼接（节流不丢内容）
        assert!(output.ctx.is_none());
        assert_eq!(output.assistant_message.text_content(), deltas.concat());

        // 节流生效：stream_event 数量应远小于 delta 数量
        let stream_events = count_events(&sink, "stream_event");
        assert!(
            stream_events < deltas.len() / 4,
            "stream_event 应被节流：{} events for {} deltas",
            stream_events,
            deltas.len()
        );

        // 关键控制事件不应被节流
        assert!(count_events(&sink, "assistant_message_created") >= 1);
        assert!(count_events(&sink, "assistant_message_updated") >= 1);
    }

    /// 工具参数累积期的进度（§27）：**既要上报进度，也要顺手把积压的正文发出去**。
    ///
    /// 回归背景：provider 在累积 tool 参数期间不发任何事件，正文尾部本来要憋到
    /// `MessageStop` 的 force_flush 才可见 —— 用户看到的是「正文停在半句话，该轮结束才补全」。
    /// 本用例断言两件事：
    ///   1. `tool_progress` 事件带 `{ index, name, chars }`，**不带参数内容**；
    ///   2. 积压的正文在进度事件到达时就已成帧（紧邻在进度事件之前）——这正是「停半句话」的解药。
    struct ToolProgressThenStopProvider;

    #[async_trait]
    impl Provider for ToolProgressThenStopProvider {
        async fn chat(
            &self,
            _request: &ChatRequest,
            _cancel: &CancellationToken,
        ) -> Result<Message, String> {
            unreachable!("进度测试只走 chat_stream")
        }

        async fn chat_stream(
            &self,
            _request: &ChatRequest,
            _cancel: &CancellationToken,
            on_event: &mut (dyn FnMut(StreamEvent) + Send),
        ) -> Result<(), String> {
            // 正文（因节流窗口而积压），随后转入参数累积期 —— 与真实 provider 的时序一致
            on_event(StreamEvent::TextDelta("正文".into()));
            on_event(StreamEvent::TextDelta("尾巴".into()));
            on_event(StreamEvent::ToolArgsProgress {
                index: 0,
                name: "write_file".into(),
                chars: 1200,
            });
            on_event(StreamEvent::MessageStop {
                reasoning_content: None,
                usage: None,
            });
            Ok(())
        }
    }

    #[test]
    fn tool_args_progress_reports_progress_and_flushes_pending_text() {
        let sink = TestEventSink::new();
        let cancel = CancellationToken::new();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(do_llm_round(
            &session(),
            &ToolProgressThenStopProvider,
            &[],
            &[],
            &cancel,
            &sink,
            "s1",
            None,
            None,
            1,
            &crate::session_db::NoopSessionRepo,
        ))
        .expect("llm round 应成功");

        let events = sink.events.lock().unwrap();
        let kinds: Vec<&str> = events
            .iter()
            .map(|(_, v)| v["type"].as_str().unwrap_or(""))
            .collect();
        let progress_idx = kinds
            .iter()
            .position(|k| *k == "tool_progress")
            .expect("应发出 tool_progress 事件");

        // ① 载荷：只带工具名与字符数（**不带参数内容** —— 带宽 / 隐私都不允许）
        let payload = &events[progress_idx].1["data"];
        assert_eq!(payload["name"], "write_file");
        assert_eq!(payload["chars"], 1200);
        assert_eq!(payload["index"], 0);
        assert!(
            payload.get("text").is_none() && payload.get("input").is_none(),
            "进度事件不得携带参数内容：{payload}"
        );

        // ② 积压的那一段在**进度事件之前**已成帧 —— 而不是等到 MessageStop。
        //    节流语义：首个 delta 会直接发出（`last_emit_ms` 初值为 0），**窗口内**到达的
        //    "尾巴" 才会积压；进度事件到达时正好把它补上。
        //    若去掉进度分支里的 flush，这里拿到的会是 "正文"（首个 delta 已发过），断言立即失败。
        let flushed_before = events[..progress_idx]
            .iter()
            .rev()
            .filter(|(_, v)| v["type"].as_str() == Some("assistant_message_updated"))
            .find_map(|(_, v)| v["data"]["patch"]["contentDelta"].as_str());
        assert_eq!(
            flushed_before,
            Some("尾巴"),
            "进度事件到达时应立即把积压正文成帧（否则就是「停在半句话、结束才补全」）"
        );
    }

    /// 静默兜底（§27 补充）：正文之后 provider **长时间零 chunk** —— 只发一个 `Idle`，
    /// 引擎就必须把扣住的正文尾部刷出去，而**不是**等到 `MessageStop`。
    ///
    /// 判别手法：在 `Idle` 与 `MessageStop` 之间插一条 `Error`（引擎的 Error 分支只发错误、
    /// **不刷正文**）。于是「尾巴」的成帧必须排在 error 事件**之前**，才能证明是 `Idle` 刷的。
    /// 去掉引擎的 `Idle` 分支后，尾巴会落到 error 之后（由 MessageStop 的 force_flush 补发），
    /// 本断言立即失败。
    struct TextThenIdleProvider;

    #[async_trait]
    impl Provider for TextThenIdleProvider {
        async fn chat(
            &self,
            _request: &ChatRequest,
            _cancel: &CancellationToken,
        ) -> Result<Message, String> {
            unreachable!("静默兜底测试只走 chat_stream")
        }

        async fn chat_stream(
            &self,
            _request: &ChatRequest,
            _cancel: &CancellationToken,
            on_event: &mut (dyn FnMut(StreamEvent) + Send),
        ) -> Result<(), String> {
            on_event(StreamEvent::TextDelta("正文".into()));
            on_event(StreamEvent::TextDelta("尾巴".into()));
            // 长时间无 chunk：读循环（sse.rs）发出的静默心跳
            on_event(StreamEvent::Idle);
            // 标记：一条**不刷正文**的事件（Error 分支只发错误）
            on_event(StreamEvent::Error("marker".into()));
            on_event(StreamEvent::MessageStop {
                reasoning_content: None,
                usage: None,
            });
            Ok(())
        }
    }

    #[test]
    fn idle_tick_flushes_pending_text_before_stream_end() {
        let sink = TestEventSink::new();
        let cancel = CancellationToken::new();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(do_llm_round(
            &session(),
            &TextThenIdleProvider,
            &[],
            &[],
            &cancel,
            &sink,
            "s1",
            None,
            None,
            1,
            &crate::session_db::NoopSessionRepo,
        ))
        .expect("llm round 应成功");

        let events = sink.events.lock().unwrap();
        let tail_idx = events
            .iter()
            .position(|(_, v)| {
                v["type"].as_str() == Some("assistant_message_updated")
                    && v["data"]["patch"]["contentDelta"].as_str() == Some("尾巴")
            })
            .expect("尾部「尾巴」应被成帧");
        let error_idx = events
            .iter()
            .position(|(_, v)| v["type"].as_str() == Some("error"))
            .expect("标记事件应存在");
        assert!(
            tail_idx < error_idx,
            "静默心跳到达时应立即把积压正文成帧（由 Idle 刷，而非等 MessageStop）"
        );
    }

    /// ⚠️ 隐式契约回归：一次流式回合里 `assistant_message_updated(patch.contentDelta)` 与
    /// `stream_event.delta` 必须逐个成对、同序、同内容。
    ///
    /// 为什么必须钉住：`virlen-cli` 的两条渲染路径各取其一（`run` / 顺序输出取 `stream_event.delta`，
    /// TUI 取 `patch.contentDelta`）。若将来只发其中一个，两条路径都不会报错，只会有一条静默丢正文。
    /// 这里把顺序与内容都比对，任何单侧改动立即失败。
    #[test]
    fn delta_patch_and_stream_event_are_emitted_in_pairs() {
        let deltas: Vec<String> = (0..40).map(|i| format!("词{}", i % 7)).collect();
        let provider = ThrottleMockProvider {
            deltas: deltas.clone(),
        };
        let sink = TestEventSink::new();
        let cancel = CancellationToken::new();

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(do_llm_round(
            &session(),
            &provider,
            &[],
            &[],
            &cancel,
            &sink,
            "s1",
            None,
            None,
            1,
            &crate::session_db::NoopSessionRepo,
        ))
        .expect("llm round 应成功");

        // 按事件顺序各收一份（同一份 delta 的两种载体）
        let (patches, stream): (Vec<String>, Vec<String>) = {
            let events = sink.events.lock().unwrap();
            let patches = events
                .iter()
                .filter(|(_, v)| v["type"].as_str() == Some("assistant_message_updated"))
                .filter_map(|(_, v)| v["data"]["patch"]["contentDelta"].as_str().map(String::from))
                .collect();
            let stream = events
                .iter()
                .filter(|(_, v)| v["type"].as_str() == Some("stream_event"))
                .filter_map(|(_, v)| v["data"]["delta"].as_str().map(String::from))
                .collect();
            (patches, stream)
        };

        assert!(!patches.is_empty(), "流式回合必须发出正文增量帧");
        assert_eq!(
            patches, stream,
            "contentDelta 与 stream_event.delta 必须逐个成对且同序同内容"
            // 顺序不同 → 客户端拼接出的正文会错位；数量不同 → 某条路径静默丢正文
        );
        // 两份载体拼出来的正文必须等于 provider 发出的全量（节流不丢内容）
        assert_eq!(patches.concat(), deltas.concat());
    }

    /// 节流窗口 = 正文尾部可见延迟的上限，必须在一帧内
    ///
    /// 回归背景：provider 在累积 tool 参数 JSON 期间**零事件**（见 tool_acc 的注释），
    /// 若窗口过大，这段空窗里积压的尾部正文就一直不显示
    ///（「回复正文没显示全 / 停在半句话」）。
    #[test]
    fn stream_throttle_tail_is_within_one_frame() {
        // 上界已由模块顶部的 `const _` 断言在编译期钉住（见 `STREAM_THROTTLE_MS`）。
        // 本用例只验运行期行为：窗口内的多次到达被合并、跨过窗口才放行。

        // 窗口内多次到达 → 只放行第一次（合并）；跨过窗口 → 放行
        let mut throttle = StreamEventThrottle::new(STREAM_THROTTLE_MS);
        assert!(throttle.allow(), "首次应放行");
        assert!(!throttle.allow(), "窗口内应合并，不重复发");
        throttle.last_emit_ms = now_ms() - STREAM_THROTTLE_MS;
        assert!(throttle.allow(), "跨过窗口应放行");

        // 流结束时 force_flush 必须让下一次 allow() 放行（补发积压增量）
        throttle.last_emit_ms = now_ms();
        throttle.force_flush();
        assert!(throttle.allow(), "force_flush 后必须放行");
    }

    /// 流式补丁只带增量：单次 IPC 载荷与内容长度无关，全量正文只在流结束帧出现
    #[test]
    fn streaming_patches_carry_delta_and_full_content_only_at_stream_end() {
        use serde_json::json;

        let deltas: Vec<String> = (0..50).map(|i| format!("{}", i % 10)).collect();
        let provider = ThrottleMockProvider {
            deltas: deltas.clone(),
        };
        let sink = TestEventSink::new();
        let cancel = CancellationToken::new();

        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(do_llm_round(
            &session(),
            &provider,
            &[],
            &[],
            &cancel,
            &sink,
            "s1",
            None,
            None,
            1,
            &crate::session_db::NoopSessionRepo,
        ))
        .expect("llm round 应成功");

        let events = sink.events.lock().unwrap();
        let patches: Vec<&serde_json::Value> = events
            .iter()
            .filter(|(_, v)| v["type"].as_str() == Some("assistant_message_updated"))
            .map(|(_, v)| &v["data"]["patch"])
            .collect();

        for patch in &patches {
            // 增量与全量不得同帧下发（否则同一份正文一轮传两遍）
            assert!(
                !(patch["contentDelta"].is_string() && patch["content"].is_string()),
                "同一条补丁不应既传增量又传全量正文：{}",
                patch
            );
            if patch["contentDelta"].is_string() {
                assert!(
                    patch["content"].is_null(),
                    "流式补丁不应回传全量正文：{}",
                    patch
                );
            }
        }

        // 全量正文帧数恒定（本场景：MessageStop 收尾 + finalize，共 2 帧），
        // 不随 delta 数量增长 —— 这是「载荷与内容长度无关」的关键
        let full_frames = patches
            .iter()
            .filter(|p| p["content"].is_string())
            .count();
        assert_eq!(
            full_frames, 2,
            "全量正文应只在流结束帧出现（收尾 + finalize）：{:?}",
            patches
        );

        // 末帧为 finalize：全量正文 + streaming=false
        let last = patches.last().expect("至少应有一条补丁");
        assert_eq!(last["content"], json!(deltas.concat()));
        assert_eq!(last["streaming"], json!(false));

        // stream_event 不再携带无人消费的 fullContent
        assert!(events
            .iter()
            .all(|(_, v)| v["data"]["fullContent"].is_null()));
    }
}
