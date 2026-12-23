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
    // 下发给 hook 插件的供应商只读事实（不含 apiKey）。默认空 → 老调用点无需改。
    hook_provider: &crate::hooks::ProviderFacts,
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

    // `kind = Chat`：另两种调用（压缩 / 标题）共用同一个入口函数，靠 `kind` 区分。
    // `provider` 是只读事实（地址 / 协议 / 名字）—— 插件据此分流，拿不到密钥。
    let hook_meta = crate::hooks::HookMeta {
        provider: hook_provider.clone(),
        ..crate::hooks::HookMeta::chat(session_id, model.clone(), round)
    };

    // ── message.before 插件钩子 ──
    // 只给**最新一条**消息：体积因此恒定（历史长短无关），语义也确定 —— 改的就是即将发出的那条。
    // 逐条改历史是不提供的：改中间某条会让模型看到自相矛盾的轨迹。
    // ⚠️ 含图片的块数组直接跳过（见 `hooks::input::is_text_rewritable`）：插件只拿得到文本，
    //    把一个数组换成一段字符串等于把图片从上下文里静默删掉。
    if let Some(index) = request.messages.len().checked_sub(1) {
        if crate::hooks::input::is_text_rewritable(&request.messages[index].content) {
            let total = request.messages.len();
            if let Some(reason) = crate::hooks::host()
                .before_message(&mut request.messages[index], index, total, &hook_meta)
                .await
            {
                return Err(reason);
            }
        }
    }

    // ── request.before 插件钩子 ──
    // 位置：在 `repair_tool_protocol` **之后**、provider 之前。
    // ⚠️ 插件**改不到 messages**（契约里没有这个字段，见 `hooks/outcome.rs`），
    //    它只能改 `extra_headers` / `system_prompt` 或拦截；两者都不影响工具协议，
    //    所以这里**不需要**再跑一次协议清洗（`messages_rewritten` 已随契约一起移除）。
    // 未 attach 时是 Noop，零开销。
    let hook_outcome = crate::hooks::host().before_request(&mut request, &hook_meta).await;
    if let Some(reason) = hook_outcome.blocked {
        // ⚠️ 不新增 `hook_blocked` 事件：`AgentEventType` 是 TS 类型 / TS emit / Rust emit /
        // chat-service 四方共享契约（铁律 2），单边新增等于静默失效。v1 先用既有错误通道
        // 把原因如实带给用户（前端 error banner），P3 接插件界面时再四处一起加事件。
        return Err(reason);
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
        handle_non_streaming(provider, &request, &mut ctx, cancel, sink, session_id).await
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

    // ── response.after 插件钩子 ──
    // 流式增量已经上屏，但两条路径（这里与 `llm_loop`）的 `finalize_assistant_message` 都会用
    // **全量正文**覆盖界面，所以这里改写是有效的：用户最终看到、库里落下的都是改写后的文本。
    // 拦截无意义（回复已经产出），`onError: block` 对这个点不生效。
    //
    // ⚠️ 上面那条「用户取消」分支**不经过这里**（提前 return 了）：取消 =「就停在这」，
    //    改写一段被中断的回复没有意义，库里与界面上留的也是原文。
    crate::hooks::host()
        .after_response(&mut ctx.assistant_message, &hook_meta)
        .await;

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

/// 流式事件发送节流间隔（毫秒）— 合并约两帧（30fps）的增量。
///
/// **这是「帧率 × CPU」的总开关**：下游的一切成本都与它成正比 —— IPC 投递的 `webview.eval`
/// 次数（每次都要在主线程编译一遍脚本）、前端 markdown 解析、DOM 变更、布局与绘制、MobX 通知。
/// 改这一个值，等于同时给上面每一项翻倍 / 减半。
///
/// 取 33ms（≈30fps）：文本流式下尾部延迟 ≤33ms，人眼已无感；而 16ms 等于要求每一帧都改一次
/// DOM，实测 WebView2 进程 CPU 跟着回复一路爬（§11.87）。
///
/// 上限约束：节流窗口 = 正文尾部可见延迟的上限。增量在窗口内积压，只有窗口到点（或流结束的
/// force_flush）才发出；而「正文结束 → 工具调用出现」之间有一段零事件空窗 —— provider 在累积
/// tool 参数 JSON 期间不发任何事件（见 `provider/openai.rs`：tool_calls 分片只进 `tool_acc`，
/// 直到 `finish_reason` 才发一条 `ToolUse`），空窗里积压的尾部正文就一直不显示，表现为
/// 「回复正文没显示全 / 像是停在半句话」。故窗口上限钉在两帧（34ms）。
///
/// 不能取消节流：窗口内到达的多个 token 合并成一次 UI 更新，避免前端为每个 token 都重建
/// 一次消息对象。本值只影响事件密度，不影响载荷大小（见 `flush_stream_state`）。
const STREAM_THROTTLE_MS: i64 = 33;
// 编译期钉住：节流窗口 = 正文尾部可见延迟的上限，两帧（~34ms）是上限。
// 回归背景：provider 累积 tool 参数 JSON 期间**零事件**，窗口过大时这段空窗里积压的尾部
// 正文就不显示（「回复没显示全 / 停在半句话」）。
const _: () = assert!(
    STREAM_THROTTLE_MS <= 34,
    "STREAM_THROTTLE_MS 须在 30fps 以内（<=34ms）"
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

/// 待下发的流式增量（正文 + 思考）。
///
/// 两者都只存**增量**：payload 与帧数无关，才不会随回复 / 思考变长而增大（O(n²) 的老病）。
#[derive(Default)]
struct PendingStream {
    content: String,
    /// 思考增量（provider 给的是累积快照，这里按前缀差换算成增量）
    reasoning: String,
    /// 思考快照被整体改写（前缀对不上）→ 本帧改发全量 `reasoningContent`，前端按覆盖处理
    reasoning_replace: bool,
}

impl PendingStream {
    fn is_empty(&self) -> bool {
        self.content.is_empty() && self.reasoning.is_empty()
    }

    fn clear(&mut self) {
        self.content.clear();
        self.reasoning.clear();
        self.reasoning_replace = false;
    }
}

/// 批量发送累积的流式增量（assistant_message_updated + stream_event）；无 pending 内容时直接返回。
///
/// 正文只回传增量（`patch.contentDelta`）：本函数约每 `STREAM_THROTTLE_MS` 触发一次，若每次回传累积全量，单次载荷随内容
/// 线性增长、整轮通信量即 O(n²)。思考同理（`patch.reasoningDelta`，前缀对不上时退化为全量
/// `patch.reasoningContent` 覆盖）。全量正文由流结束帧兜底（`sync_assistant` /
/// `finalize_assistant_message`），个别增量丢失也会被最终帧纠正。
///
/// ⚠️ 两个事件必须成对发出（同一次调用、同一份 delta）：`virlen-cli` 的顺序输出模式读
/// `stream_event.delta`，TUI 读 `patch.contentDelta`。只发其中一个不会让任何一侧报错，
/// 只会让那一侧静默丢正文 —— 由单测逐条钉住。
fn flush_stream_state(
    ctx: &ToolCallContext,
    model: &str,
    sink: &dyn EventSink,
    session_id: &str,
    pending: &PendingStream,
) {
    if pending.is_empty() {
        return;
    }
    let mut patch = json!({ "streaming": true, "model": model });
    if !pending.content.is_empty() {
        patch["contentDelta"] = json!(pending.content);
    }
    if !pending.reasoning.is_empty() {
        if pending.reasoning_replace {
            patch["reasoningContent"] = json!(pending.reasoning);
        } else {
            patch["reasoningDelta"] = json!(pending.reasoning);
        }
    }
    sink.emit_agent_event(
        session_id,
        &AgentEvent::new(
            "assistant_message_updated",
            json!({ "messageId": ctx.assistant_message.id, "patch": patch }),
        ),
    );
    if !pending.content.is_empty() {
        // stream_event 只承载正文增量本身（CLI 顺序输出用；GUI 出口已丢弃，见 `commands/agent.rs`）；
        // `fullContent` 无任何消费方，已移除（否则同一份全量正文一轮传两遍）
        sink.emit_agent_event(
            session_id,
            &AgentEvent::new("stream_event", json!({ "delta": pending.content })),
        );
    }
}

/// 一次流式回合的累积状态 —— **跨「续传重试」的多次尝试共享**。
///
/// 为什么不每次尝试重建：`pending` 里可能还扣着上一段正文，节流器 / 思考快照前缀描述的也都是
/// 「已经发给界面的内容」；重建等于让状态与界面各说一套。
struct StreamAcc {
    pending: PendingStream,
    throttle: StreamEventThrottle,
    persist_throttle: StreamEventThrottle,
    /// 上一次收到的思考全量快照：用它算前缀差（provider 发的是累积值，不是增量）
    reasoning_seen: String,
    reasoning_start: Option<i64>,
    /// 续传前的思考快照：新一段思考是「从零开始的快照」，要接在它后面（否则会顶掉前一段）
    reasoning_prefix: String,
    /// 续传后模型可能把上一段的尾巴重说一遍 → 缓冲首包做重叠去重（见 [`ResumeDeduper`]）
    resume: Option<ResumeDeduper>,
}

impl StreamAcc {
    fn new() -> Self {
        Self {
            pending: PendingStream::default(),
            throttle: StreamEventThrottle::new(STREAM_THROTTLE_MS),
            // 落库节流：见 `STREAM_PERSIST_MS`（首次调用即允许——`last_emit_ms` 初值为 0）
            persist_throttle: StreamEventThrottle::new(STREAM_PERSIST_MS),
            reasoning_seen: String::new(),
            reasoning_start: None,
            reasoning_prefix: String::new(),
            resume: None,
        }
    }

    /// 把积压的增量成帧（不动节流器 —— 本函数也会从「节流器已放行」的路径里调）
    fn flush(&mut self, ctx: &ToolCallContext, model: &str, sink: &dyn EventSink, session_id: &str) {
        flush_stream_state(ctx, model, sink, session_id, &self.pending);
        self.pending.clear();
    }

    /// 强制成帧：顺手让下一次 `allow()` 立刻放行（流结束 / 静默心跳 / 进入参数累积期）
    fn flush_now(
        &mut self,
        ctx: &ToolCallContext,
        model: &str,
        sink: &dyn EventSink,
        session_id: &str,
    ) {
        self.throttle.force_flush();
        self.flush(ctx, model, sink, session_id);
    }

    /// 推入一段**新正文**（已过续传去重）并按帧节流下发
    fn push_content(
        &mut self,
        ctx: &mut ToolCallContext,
        delta: &str,
        model: &str,
        sink: &dyn EventSink,
        session_id: &str,
        repo: &dyn SessionRepo,
    ) {
        if delta.is_empty() {
            return;
        }
        // 首次输出正式内容 = 思考结束
        if let Some(start) = self.reasoning_start.take() {
            if ctx.assistant_message.reasoning_elapsed_ms.is_none() {
                ctx.assistant_message.reasoning_elapsed_ms = Some(now_ms() - start);
                sync_assistant(ctx, model, sink, session_id);
            }
        }
        ctx.round_content.push_str(delta);
        let current = ctx.assistant_message.text_content();
        ctx.assistant_message.content = Value::String(current + delta);
        // 崩溃保护：定期把已产出的正文写回 pending 行。进程若在此被杀，重开能看到
        // 半截回复（由 `repair_tail` 标成「已中断」）—— 否则那次输出会彻底消失。
        if self.persist_throttle.allow() {
            repo.persist_streaming_text(session_id, &ctx.assistant_message);
        }
        // 节流：累积 delta，满足一帧间隔才批量发送（末尾 MessageStop 强制补发）
        self.pending.content.push_str(delta);
        if self.throttle.allow() {
            self.flush(ctx, model, sink, session_id);
        }
    }

    /// 放出去重器里还扣着的正文 —— 流的最后几个字不能因为它还在「等重叠」就丢掉
    fn release_resume(
        &mut self,
        ctx: &mut ToolCallContext,
        model: &str,
        sink: &dyn EventSink,
        session_id: &str,
        repo: &dyn SessionRepo,
    ) {
        if let Some(mut deduper) = self.resume.take() {
            let rest = deduper.take_rest();
            self.push_content(ctx, &rest, model, sink, session_id, repo);
        }
    }

    /// 开始一次续传：记下去重基准（已产出正文的尾巴）与思考前缀
    fn begin_resume(&mut self, ctx: &ToolCallContext, prefix: &str) {
        self.resume = Some(ResumeDeduper::new(prefix));
        self.reasoning_prefix = ctx.reasoning_content.clone();
        self.reasoning_seen = ctx.reasoning_content.clone();
    }
}

/// 续传首包去重 —— 模型有时会把上一段的尾巴重说一遍（「……结尾」+「结尾，接着写」）。
///
/// 做法：把续传后的首段正文缓冲起来，识别「它是不是在重说已产出正文的尾巴」，是就把重叠剥掉。
/// 难点在于**增量是逐 token 到的**：单个「结」字既可能是「结尾」的开头（要按住），也可能是
/// 一段全新文字（该立刻放行）。所以不能只比「tail 后缀 == head 前缀」，而要维护**候选重叠长度**：
/// 只要还有候选活着就继续缓冲，候选举尽才下结论（有重叠剥、没重叠原样放行）；
/// 超过 [`RESUME_HEAD_MAX`] 字符还判断不了，就按已确认的最长重叠收口。
struct ResumeDeduper {
    /// 已产出正文的尾部（字符级，上限 [`RESUME_TAIL_CHARS`]）
    tail: Vec<char>,
    /// 续传后已缓冲的首部
    head: Vec<char>,
    /// 仍然可能的重叠长度（升序；都满足「head 前缀 == tail 对应后缀的前缀」）
    alive: Vec<usize>,
    /// 已确认成立的最长重叠
    best: usize,
    /// 已有结论 → 之后原样放行
    done: bool,
}

/// 去重基准长度：够覆盖一整句被重说的尾巴。
const RESUME_TAIL_CHARS: usize = 120;
/// 去重判定最多缓冲多少个字符：够识别「重说半句话」，又不至于把首字压太久。
const RESUME_HEAD_MAX: usize = 16;

impl ResumeDeduper {
    fn new(prefix: &str) -> Self {
        let all: Vec<char> = prefix.chars().collect();
        let start = all.len().saturating_sub(RESUME_TAIL_CHARS);
        let tail: Vec<char> = all[start..].to_vec();
        Self {
            alive: (1..=tail.len()).collect(),
            tail,
            head: Vec::new(),
            best: 0,
            done: false,
        }
    }

    /// 推入一段增量；返回可放行的正文（`None` = 还在判断重叠，本段先按住）
    fn push(&mut self, delta: &str) -> Option<String> {
        if self.done {
            return Some(delta.to_string());
        }
        let chars: Vec<char> = delta.chars().collect();
        for (idx, &c) in chars.iter().enumerate() {
            let i = self.head.len();
            self.head.push(c);
            // 候选 m：head 的前 min(len, m) 个字符要等于 tail 从 len-m 开始的那一段
            {
                let tail = &self.tail;
                self.alive
                    .retain(|&m| i >= m || tail[tail.len() - m + i] == c);
            }
            // 满 m 个字符全对上 → 这个重叠成立，转入 `best`
            let len = self.head.len();
            if let Some(confirmed) = self.alive.iter().copied().filter(|&m| m == len).max() {
                self.best = self.best.max(confirmed);
            }
            self.alive.retain(|&m| m != len);
            // 候选举尽 / 缓冲已到上限 → 下结论（同段剩余字符也是新正文，一并结算）
            if self.alive.is_empty() || len >= RESUME_HEAD_MAX {
                self.done = true;
                self.head.extend_from_slice(&chars[idx + 1..]);
                return Some(self.head[self.best..].iter().collect());
            }
        }
        None
    }

    /// 流出完了还在缓冲（或中途需要强制成帧）→ 交出剥掉已确认重叠后的剩余
    fn take_rest(&mut self) -> String {
        if self.done {
            return String::new();
        }
        self.done = true;
        self.head[self.best..].iter().collect()
    }
}

/// 读到一半失败后的下一步。
enum ResumePlan {
    /// 已产出正文 → 把它当 assistant 前缀重发，模型接着写
    Continue(String),
    /// 一个字的正文都没产出（首字节前就断了）→ **原样重发**：界面还没有任何内容，不会重复
    Restart,
    /// 重发只会重复 / 无意义 → 直接报错
    Stop,
}

/// 决定续传策略。
///
/// ⚠️ 工具调用一旦发出就不再续传：Anthropic 在 `content_block_stop`、OpenAI 在 `finish_reason`
/// 才发 `ToolUse`，收到它说明这一轮其实已经结束，重发只会再造一遍工具调用。
fn resume_plan(ctx: &ToolCallContext) -> ResumePlan {
    if !ctx.tool_uses.is_empty() {
        return ResumePlan::Stop;
    }
    // 尾随空白会让 Anthropic 直接 400（prefill 不允许以空白结尾），故去尾
    let text = ctx.round_content.trim_end();
    if text.trim().is_empty() {
        return ResumePlan::Restart;
    }
    ResumePlan::Continue(text.to_string())
}

/// 续传请求：把已产出的正文作为 assistant 前缀追加在末尾（模型从此接着写）。
///
/// 三个原生协议都吃这条消息：OpenAI 兼容 → `{role:"assistant",content}`；Anthropic → 末尾的
/// assistant 文本块即官方 prefill；Responses → `input` 末尾的 assistant message。
/// ⚠️ 不带 `reasoning_content` / `tool_calls`：Anthropic 回传 thinking 块必须带签名（我们没有），
/// 工具调用则根本走不到这里（见 [`resume_plan`]）。
fn with_assistant_prefix(request: &ChatRequest, prefix: &str) -> ChatRequest {
    let mut resumed = request.clone();
    resumed.messages.push(Message {
        id: uuid::Uuid::new_v4().to_string(),
        role: "assistant".to_string(),
        content: Value::String(prefix.to_string()),
        timestamp: now_ms(),
        ..Default::default()
    });
    resumed
}

/// 「请求失败，正在重试」提示 —— provider 的头重试与引擎的续传重试共用一份（口径见 §11.86）。
///
/// ⚠️ 它**不是失败**：不写 `sessionRuntime.error`、不点亮错误条；界面只显「在重试」。
fn emit_retrying(
    sink: &dyn EventSink,
    session_id: &str,
    attempt: u32,
    max: u32,
    delay_ms: u64,
    error: &str,
) {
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

/// 续传 / 整条重发前的一次等待：提示 + 埋点 + 可取消睡眠（流式与非流式共用的唯一入口）。
async fn wait_retry(
    attempt: u32,
    retries: u32,
    error: &str,
    cancel: &CancellationToken,
    sink: &dyn EventSink,
    session_id: &str,
) -> Result<(), String> {
    let delay = crate::agent::provider::retry::retry_delay_ms();
    let mut notice = |n: crate::agent::provider::retry::RetryNotice<'_>| {
        emit_retrying(sink, session_id, n.attempt, n.retries, n.delay_ms, n.error);
    };
    crate::agent::provider::retry::wait_before_retry(attempt, retries, error, delay, cancel, &mut notice).await
}

/// 流式 LLM 调用处理 —— **读到一半断线会带着已产出的正文续传**（§11.116）。
///
/// provider 的 `send_with_retry` 只盖住「发请求 + 判状态码」；一旦进入读流阶段，增量已经发给
/// 界面，从头重发会把正文重复输出一遍。所以续传在这里做（`ctx` 里就是已产出的正文）：
/// 把正文当 assistant 前缀追加到请求末尾，模型接着写，新增量直接续在后面 —— 不丢、不重复。
/// 一个字的正文都没产出时（首字节前就断）原样重发：界面还没有内容，重发是安全的。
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
    let retries = provider.retry_count();
    let mut acc = StreamAcc::new();
    // 本次尝试用的请求：首次 / 原样重发都是原请求，续传时换成「带 prefill 的副本」
    let mut resumed: Option<ChatRequest> = None;
    let mut attempt: u32 = 0;

    loop {
        let result = {
            let attempt_request: &ChatRequest = resumed.as_ref().unwrap_or(request);
            let mut on_event = |event: StreamEvent| {
                apply_stream_event(event, ctx, &mut acc, model, sink, session_id, repo);
            };
            provider.chat_stream(attempt_request, cancel, &mut on_event).await
        };

        match result {
            Ok(()) => return Ok(()),
            Err(err) => {
                // 先把扣在去重器 / 节流器里的正文全放出去：报错 / 重试提示都不该让最后半句话消失
                acc.release_resume(ctx, model, sink, session_id, repo);
                acc.flush_now(ctx, model, sink, session_id);
                repo.persist_streaming_text(session_id, &ctx.assistant_message);
                // 用户取消不是失败（上层按「保留已产出部分」收尾），也不该再重试
                if cancel.is_cancelled() || attempt >= retries {
                    return Err(err);
                }
                match resume_plan(ctx) {
                    ResumePlan::Stop => return Err(err),
                    ResumePlan::Restart => resumed = None,
                    ResumePlan::Continue(prefix) => {
                        resumed = Some(with_assistant_prefix(request, &prefix));
                        acc.begin_resume(ctx, &prefix);
                    }
                }
                attempt += 1;
                wait_retry(attempt, retries, &err, cancel, sink, session_id).await?;
            }
        }
    }
}

/// 处理一条流事件（一次流式回合内，跨「续传重试」的多次尝试共用）。
fn apply_stream_event(
    event: StreamEvent,
    ctx: &mut ToolCallContext,
    acc: &mut StreamAcc,
    model: &str,
    sink: &dyn EventSink,
    session_id: &str,
    repo: &dyn SessionRepo,
) {
    match event {
        StreamEvent::TextDelta(delta) => {
            // 续传首包先过去重（模型有时把上一段的尾巴重说一遍）
            let delta = match acc.resume.take() {
                Some(mut deduper) => match deduper.push(&delta) {
                    Some(out) => out,
                    None => {
                        acc.resume = Some(deduper);
                        return;
                    }
                },
                None => delta,
            };
            if delta.is_empty() {
                return;
            }
            acc.push_content(ctx, &delta, model, sink, session_id, repo);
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
            // 头重试（发请求 / 判状态码阶段失败）—— 与引擎续传重试共用一个提示出口
            emit_retrying(sink, session_id, attempt, max, delay_ms, &error);
        }
        StreamEvent::ToolArgsProgress { index, name, chars } => {
            // ① 借这次事件把**积压的正文**发出去。
            //    参数累积期没有正文增量，尾部那段正文本来要憋到 MessageStop 的 force_flush
            //    才可见（用户看到的就是「停在半句话，该轮结束才补全」）。进度事件的到达
            //    恰好是「正文已不再增长」的信号，用它把尾巴补上。
            acc.release_resume(ctx, model, sink, session_id, repo);
            acc.flush_now(ctx, model, sink, session_id);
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
            acc.release_resume(ctx, model, sink, session_id, repo);
            if !acc.pending.is_empty() {
                acc.flush_now(ctx, model, sink, session_id);
            }
        }
        StreamEvent::ReasoningContentChange(rc) => {
            if acc.reasoning_start.is_none() {
                acc.reasoning_start = Some(now_ms());
            }
            // 续传：新一段思考的快照从零开始 —— 接在前一段后面，否则界面上的思考会被整段顶掉
            let rc = if acc.reasoning_prefix.is_empty() {
                rc
            } else {
                format!("{}{}", acc.reasoning_prefix, rc)
            };
            ctx.reasoning_content = rc.clone();
            ctx.assistant_message.reasoning_content = Some(rc.clone());
            // 与正文同一道崩溃保护：思考内容也属于「已产出、但只存在内存里」
            if acc.persist_throttle.allow() {
                repo.persist_streaming_text(session_id, &ctx.assistant_message);
            }
            // 节流：累积思考**增量**（provider 每次给的是累积快照，这里按前缀差换算）。
            // 前缀对不上（快照被整体改写）→ 标记整段重发，前端按覆盖处理 —— 宁可多发一次，
            // 也不能把两份快照首尾相接拼成重复文本。
            match rc.strip_prefix(acc.reasoning_seen.as_str()) {
                Some(extra) => acc.pending.reasoning.push_str(extra),
                None => {
                    acc.pending.reasoning.clear();
                    acc.pending.reasoning.push_str(&rc);
                    acc.pending.reasoning_replace = true;
                }
            }
            acc.reasoning_seen = rc;
            if acc.throttle.allow() {
                acc.flush(ctx, model, sink, session_id);
            }
        }
        StreamEvent::MessageStop {
            reasoning_content,
            usage,
        } => {
            // 流结束，若思考尚未结算则在此结算
            if let Some(start) = acc.reasoning_start.take() {
                if ctx.assistant_message.reasoning_elapsed_ms.is_none() {
                    ctx.assistant_message.reasoning_elapsed_ms = Some(now_ms() - start);
                    sync_assistant(ctx, model, sink, session_id);
                }
            }
            if let Some(rc) = reasoning_content {
                // 同 `ReasoningContentChange`：续传后要接在前一段思考之后
                let rc = if acc.reasoning_prefix.is_empty() {
                    rc
                } else {
                    format!("{}{}", acc.reasoning_prefix, rc)
                };
                ctx.reasoning_content = rc.clone();
                ctx.assistant_message.reasoning_content = Some(rc.clone());
                // 终值是权威快照：本帧改发全量覆盖（紧跟其后的 `sync_assistant` 也会带全量兜底）
                acc.reasoning_seen = rc.clone();
                acc.pending.reasoning = rc;
                acc.pending.reasoning_replace = true;
            }
            if let Some(u) = usage {
                ctx.assistant_message.usage = Some(u);
            }
            // 流结束：强制补发所有剩余增量（含最终内容 / usage）。
            // 去重器里可能还扣着最后几个字 → 先放出来
            acc.release_resume(ctx, model, sink, session_id, repo);
            acc.flush_now(ctx, model, sink, session_id);
            // 确保最终状态一定同步（即使没有 pending 增量）
            sync_assistant(ctx, model, sink, session_id);
            // 流结束立即把完整正文落库：从这一刻到上游结算还有工具执行等若干步，
            // 期间被杀也不至于丢掉整轮回复（最多丢掉“未定稿”这个事实）。
            repo.persist_streaming_text(session_id, &ctx.assistant_message);
        }
    }
}

/// 非流式 LLM 调用处理。
///
/// 非流式没有「已产出的内容」可续：失败就是整条重发（界面还没收到正文，不会重复）。
/// 次数与间隔与流式续传同一套口径（`Provider::retry_count` / `retry_delay_ms`）。
async fn handle_non_streaming(
    provider: &dyn Provider,
    request: &ChatRequest,
    ctx: &mut ToolCallContext,
    cancel: &CancellationToken,
    sink: &dyn EventSink,
    session_id: &str,
) -> Result<(), String> {
    let retries = provider.retry_count();
    let mut attempt: u32 = 0;
    let response = loop {
        match provider.chat(request, cancel).await {
            Ok(response) => break response,
            Err(err) => {
                if cancel.is_cancelled() || attempt >= retries {
                    return Err(err);
                }
                attempt += 1;
                wait_retry(attempt, retries, &err, cancel, sink, session_id).await?;
            }
        }
    };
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
            auto_continue: Default::default(),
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
        // 快速连续发送 200 个 delta（远快于一帧的节流窗口，节流后应只发少量事件）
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
            &Default::default(),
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

    /// 思考流：provider 给的是**累积快照**，引擎要换算成增量下发（`reasoningDelta`）。
    ///
    /// 回归背景：快照逐帧全量重发是 O(n²) 载荷（12000 字 / 240 chunk ≈ 1.4MB 累计外发）。
    /// 这里钉三件事：
    ///  1. 快照是上一帧的前缀延伸 → 本帧只发**差**；
    ///  2. 快照被整体改写（前缀对不上）→ 本帧改发全量 `reasoningContent`（前端按覆盖处理）；
    ///  3. 两路都不丢内容：把增量拼起来正好是当时的快照。
    struct ReasoningSnapshotsProvider;

    #[async_trait]
    impl Provider for ReasoningSnapshotsProvider {
        async fn chat(
            &self,
            _request: &ChatRequest,
            _cancel: &CancellationToken,
        ) -> Result<Message, String> {
            unreachable!("思考流测试只走 chat_stream")
        }

        async fn chat_stream(
            &self,
            _request: &ChatRequest,
            _cancel: &CancellationToken,
            on_event: &mut (dyn FnMut(StreamEvent) + Send),
        ) -> Result<(), String> {
            // 每帧之间跨过一帧的节流窗口，让它们各自成帧（同步连续发会被合进同一帧）。
            // 间隔必须 **大于** `STREAM_THROTTLE_MS`，否则这三条会被合并成一帧（断言见下）
            let gap = || std::thread::sleep(std::time::Duration::from_millis(STREAM_THROTTLE_MS as u64 + 7));
            on_event(StreamEvent::ReasoningContentChange("想".into()));
            gap();
            on_event(StreamEvent::ReasoningContentChange("想一想".into()));
            gap();
            // 前缀对不上：模型重写了整段思考
            on_event(StreamEvent::ReasoningContentChange("另起".into()));
            on_event(StreamEvent::MessageStop {
                reasoning_content: None,
                usage: None,
            });
            Ok(())
        }
    }

    /// 取出所有 `assistant_message_updated` 帧里某个补丁字段的值（按时间顺序）
    fn patch_field(sink: &TestEventSink, field: &str) -> Vec<String> {
        let events = sink.events.lock().unwrap();
        events
            .iter()
            .filter_map(|(_, v)| {
                if v["type"].as_str() != Some("assistant_message_updated") {
                    return None;
                }
                v["data"]["patch"][field]
                    .as_str()
                    .map(std::string::ToString::to_string)
            })
            .collect()
    }

    #[test]
    fn reasoning_snapshot_is_converted_to_delta() {
        let sink = TestEventSink::new();
        let cancel = CancellationToken::new();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let out = rt.block_on(do_llm_round(
            &session(),
            &ReasoningSnapshotsProvider,
            &[],
            &[],
            &cancel,
            &sink,
            "s1",
            None,
            None,
            1,
            &crate::session_db::NoopSessionRepo,
            &Default::default(),
        ));
        let output = out.expect("llm round 应成功");

        // 增量拼接 = 前缀延伸那一段（“想” + “一想”），不是两条全量快照
        let deltas = patch_field(&sink, "reasoningDelta");
        assert_eq!(
            deltas.concat(),
            "想一想",
            "思考应下发增量，实际帧：{:?}",
            deltas
        );

        // 改写那一帧走全量覆盖（且不能同时带增量，否则前端会先拼后覆）
        let full = patch_field(&sink, "reasoningContent");
        assert!(
            full.iter().any(|s| s == "另起"),
            "快照改写应发全量 reasoningContent，实际：{:?}",
            full
        );

        // 最终消息里的思考仍是最后一次快照
        assert_eq!(output.assistant_message.reasoning_content.as_deref(), Some("另起"));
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
            &Default::default(),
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
            &Default::default(),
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
            &Default::default(),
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
            &Default::default(),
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

    // ==================== 续传重试（§11.116） ====================

    /// 「读到一半断线」的 mock：第 1 次吐完 `first` 后报错（真实报文见 `provider/sse.rs`），
    /// 之后每次吐 `second` 后正常结束 —— 正是「回复中网络抽风」的形状。
    struct BrokenMidwayProvider {
        first: Vec<&'static str>,
        second: Vec<&'static str>,
        /// 每次尝试收到的 messages（用来断言续传请求带上了 prefill）
        seen: std::sync::Mutex<Vec<Vec<Message>>>,
        /// 吐正文前先发一条 ToolUse（模拟工具已收齐后才断）
        with_tool: bool,
        /// 之后每次都失败（次数耗尽用例）
        always_fail: bool,
    }

    impl BrokenMidwayProvider {
        fn new(first: Vec<&'static str>, second: Vec<&'static str>) -> Self {
            Self {
                first,
                second,
                seen: std::sync::Mutex::new(Vec::new()),
                with_tool: false,
                always_fail: false,
            }
        }

        fn attempts(&self) -> usize {
            self.seen.lock().unwrap().len()
        }
    }

    #[async_trait]
    impl Provider for BrokenMidwayProvider {
        async fn chat(
            &self,
            _request: &ChatRequest,
            _cancel: &CancellationToken,
        ) -> Result<Message, String> {
            unreachable!("续传测试只走 chat_stream")
        }

        // 与设置默认值一致；用例把等待压到 1ms（`set_retry_delay_for_test`）
        fn retry_count(&self) -> u32 {
            3
        }

        async fn chat_stream(
            &self,
            request: &ChatRequest,
            _cancel: &CancellationToken,
            on_event: &mut (dyn FnMut(StreamEvent) + Send),
        ) -> Result<(), String> {
            let attempt = {
                let mut seen = self.seen.lock().unwrap();
                seen.push(request.messages.clone());
                seen.len()
            };
            let deltas = if attempt == 1 { &self.first } else { &self.second };
            if self.with_tool {
                on_event(StreamEvent::ToolUse(ToolUseContent {
                    type_: "tool_use".into(),
                    id: "t1".into(),
                    name: "read_file".into(),
                    input: json!({ "path": "a.txt" }),
                }));
            }
            for d in deltas {
                on_event(StreamEvent::TextDelta((*d).to_string()));
            }
            if self.always_fail || attempt == 1 {
                return Err("SSE read failed: error decoding response body".into());
            }
            on_event(StreamEvent::MessageStop {
                reasoning_content: None,
                usage: None,
            });
            Ok(())
        }
    }

    /// 跑一轮，返回最终正文（无工具调用的场景）
    fn run_round(provider: &dyn Provider, sink: &TestEventSink) -> Result<String, String> {
        let cancel = CancellationToken::new();
        let rt = tokio::runtime::Runtime::new().unwrap();
        rt.block_on(do_llm_round(
            &session(),
            provider,
            &[],
            &[],
            &cancel,
            sink,
            "s1",
            None,
            None,
            1,
            &crate::session_db::NoopSessionRepo,
            &Default::default(),
        ))
        .map(|o| o.assistant_message.text_content())
    }

    /// 读到一半断线 → **带着已产出的正文续传**：不丢、不重复、显「重试」而不是错误。
    ///
    /// 回归背景（用户报）：响应头能重试，但回复中网络一断就整轮报错且不再尝试，
    /// 典型报文 `SSE read failed: error decoding response body`。
    #[test]
    fn stream_broken_midway_resumes_with_partial_text() {
        crate::agent::provider::retry::set_retry_delay_for_test(1);
        let provider = BrokenMidwayProvider::new(vec!["前半句", "，还在写"], vec!["后半句", "。"]);
        let sink = TestEventSink::new();
        let content = run_round(&provider, &sink).expect("续传后应成功");

        // ① 不丢：两段的正文都在，且顺序正确
        assert_eq!(content, "前半句，还在写后半句。");

        // ② 续传请求末尾带上了已产出的正文（assistant prefill）—— 模型才能「接着写」
        {
            let seen = provider.seen.lock().unwrap();
            assert_eq!(seen.len(), 2, "断线应再试一次");
            assert!(seen[0].last().is_none(), "首次请求不应带 prefill");
            let prefill = seen[1].last().expect("续传请求应有消息");
            assert_eq!(prefill.role, "assistant");
            assert_eq!(prefill.text_content(), "前半句，还在写");
            assert!(
                prefill.reasoning_content.is_none() && prefill.tool_calls.is_none(),
                "prefill 不得带思考与工具调用（思考块要签名、工具已发就不再续传）"
            );
        }

        // ③ 是「在重试」而不是失败：错误条不该点亮
        assert!(count_events(&sink, "retrying") >= 1);
        assert_eq!(count_events(&sink, "error"), 0);
    }

    /// 首字节前就断（一个字正文都没产出）→ 原样重发，内容不重复
    #[test]
    fn stream_broken_before_output_restarts_clean() {
        crate::agent::provider::retry::set_retry_delay_for_test(1);
        let provider = BrokenMidwayProvider::new(vec![], vec!["完整回复"]);
        let sink = TestEventSink::new();
        let content = run_round(&provider, &sink).expect("重发后应成功");
        assert_eq!(content, "完整回复");
        let seen = provider.seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[1].is_empty(), "没有可续的内容时应原样重发（不带 prefill）");
    }

    /// 续传时模型把上一段的尾巴重说一遍 → 只保留一份
    #[test]
    fn resume_drops_repeated_tail() {
        crate::agent::provider::retry::set_retry_delay_for_test(1);
        let provider = BrokenMidwayProvider::new(
            vec!["这是上一段的", "结尾"],
            vec!["结尾", "，接着写"],
        );
        let sink = TestEventSink::new();
        let content = run_round(&provider, &sink).expect("续传后应成功");
        assert_eq!(content, "这是上一段的结尾，接着写");
    }

    /// 工具调用已收齐后才断：不续传（重发只会再造一遍工具调用），按失败收场
    #[test]
    fn stream_broken_after_tool_use_does_not_resume() {
        crate::agent::provider::retry::set_retry_delay_for_test(1);
        let mut provider = BrokenMidwayProvider::new(vec!["看图"], vec!["再来"]);
        provider.with_tool = true;
        let sink = TestEventSink::new();
        let err = run_round(&provider, &sink).expect_err("不应续传");
        assert!(err.contains("SSE read failed"));
        assert_eq!(provider.attempts(), 1, "工具已发出就不该再发请求");
    }

    /// 次数用尽：原始报文原样交出（与头重试同一口径），不无限重试
    #[test]
    fn stream_resume_gives_up_after_retries() {
        crate::agent::provider::retry::set_retry_delay_for_test(1);
        let mut provider = BrokenMidwayProvider::new(vec!["写一半"], vec!["写一半"]);
        provider.always_fail = true;
        let sink = TestEventSink::new();
        let err = run_round(&provider, &sink).expect_err("应报错");
        assert!(err.contains("SSE read failed"));
        assert_eq!(provider.attempts(), 4, "retries=3 → 总共 4 次尝试");
    }

    /// 去重器：正常续写首字就放行；重叠的尾巴被剥掉（且不会无限压着不吐）
    #[test]
    fn resume_deduper_strips_overlap_only() {
        // 无重叠 → 立刻放行（零延迟，正常续写不该被缓冲）
        let mut d = ResumeDeduper::new("前面的结尾");
        assert_eq!(d.push("全新"), Some("全新".to_string()));
        assert_eq!(d.push("后续"), Some("后续".to_string()));

        // 整段缓冲都还在重叠里 → 先按住（`None`），凑满「结尾」就下结论：重叠 2 字全剥
        let mut d = ResumeDeduper::new("前面的结尾");
        assert_eq!(d.push("结"), None);
        assert_eq!(d.push("尾"), Some(String::new()));
        // 结论已定 → 之后原样放行
        assert_eq!(d.push("，继续"), Some("，继续".to_string()));
    }
}
