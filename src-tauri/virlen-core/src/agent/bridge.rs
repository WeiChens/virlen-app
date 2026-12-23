//! 双向桥接状态 — Rust 引擎 ↔ JS 侧工具/交互/Provider
//!
//! 协议约定（前端对应 `rust-engine-bridge.ts`）：
//!
//! ## 用户交互（Rust → JS）
//! - `agent:user-interaction-request` { requestId, type, data, autoRespondInMs? } → JS 弹窗后调
//!   `agent_user_interaction_response(requestId, payload)`
//! - `agent:user-interaction-auto-answered` { requestId, sessionId, outcome, uiData? } → 倒计时到点
//!   引擎已自动应答（AI 裁决 / 兜底），前端据此收掉还开着的弹窗（`interactionSettled`）
//! - payload: { __kind: "value"|"error"|"shelved"|"cancelled", value?, uiData?, message? }
//!
//! ## Provider 流（Rust → JS，仅 BridgedProvider）
//! - `agent:provider-request` { requestId, providerType, providerId, apiKey, baseUrl, request, stream } →
//!   JS 流式回调 `agent_provider_stream_event(requestId, event)`，结束调
//!   `agent_provider_stream_done(requestId, result?, error?)`
//! - 非流式 result = Message JSON；流式 result = null（事件已逐条送达）
//!
//! ## 轮次边界注入（工具回复后、下一次 LLM 请求发出前调用）
//!
//! 两个来源，同一时机（都在 [`inject_round_boundary_messages`] 里，调用方不必分别记得）：
//!
//! 1. **本地队列**（后台服务结束通知，见 `native_tools/service/notice.rs`）：在跑的时候发生的「服务已结束」
//!    存本地队列，在这里追加进本次请求并落库 —— 不依赖 JS（CLI / 手机没有桌面端的 JS 队列）；
//! 2. **JS 回执**（下部协议）：Rust → JS 发 `agent:round-boundary` { requestId, sessionId }，
//!    JS 回 `agent_round_boundary_response(requestId, payload)`，payload: { messages: Message[] }。
//!    用途：用户在 AI 回复期间「应用」的清单变更必须在下一次请求之前进入消息列表，模型才能在这一轮
//!    里看到；否则要等整个循环结束、用户再说一句话才生效。

use crate::agent::adjudicator::auto_response::{AutoRespondRuntime, AutoRespondSlot};
use crate::agent::cancellation::CancellationToken;
use crate::agent::event_sink::EventSink;
use crate::agent::types::Message;
use crate::session_db::SessionRepo;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot, Mutex};

/// 轮次边界回执超时 —— JS 侧没装监听器（前端版本不匹配）时不能拖死整个 agent 循环
const ROUND_BOUNDARY_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(5000);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserInteractionRequestPayload {
    pub request_id: String,
    pub session_id: String,
    #[serde(rename = "type")]
    pub type_: String,
    pub data: serde_json::Value,
    /// 自动回应的倒计时毫秒数：`Some` = 开关生效且交互可接管（前端照它显示倒计时）；
    /// 倒计时到点引擎会自己结算并发 `agent:user-interaction-auto-answered`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_respond_in_ms: Option<u64>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderRequestPayload {
    pub request_id: String,
    pub provider_type: String,
    pub provider_id: String,
    pub api_key: String,
    pub base_url: String,
    pub request: serde_json::Value,
    pub stream: bool,
}

/// 轮次边界注入请求（Rust → JS）
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RoundBoundaryRequestPayload {
    pub request_id: String,
    pub session_id: String,
}

/// Provider 桥接流消息（JS → Rust）
#[derive(Debug)]
pub enum ProviderBridgeMsg {
    /// 流式增量（热路径：每个 token 一条）—— `Value` 小，是枚举尺寸的基准
    Event(serde_json::Value),
    /// 结束（每轮一条）—— `Message` 结构体大（>300B），故 **装箱** 以免把整个枚举
    /// （含热路径的 `Event`）撑到 `Message` 的尺寸。
    Done {
        result: Box<Option<Message>>,
        error: Option<String>,
    },
}

/// 双向桥接状态（Tauri managed state）
#[derive(Default)]
pub struct AgentBridgeState {
    pub pending_interactions: Mutex<HashMap<String, oneshot::Sender<serde_json::Value>>>,
    pub pending_providers: Mutex<HashMap<String, mpsc::Sender<ProviderBridgeMsg>>>,
    /// 轮次边界请求（Rust → JS，等待回执）
    pub pending_round_boundaries: Mutex<HashMap<String, oneshot::Sender<serde_json::Value>>>,
    /// 运行中的原生 execute_command（toolCallId → 取消令牌），支持前端 stop 按钮
    #[allow(dead_code)]
    pub running_commands: Mutex<HashMap<String, crate::agent::cancellation::CancellationToken>>,
    /// AI 自动回应的运行上下文（session_id → 本次 run 的只读依赖，见 `agent::adjudicator::auto_response`）
    ///
    /// 用 `std::sync::Mutex`：只在注册 / 摘除 / 查表瞬间持锁（不跨 await），Drop 守卫里也要能同步加锁。
    pub auto_respond_runtimes: std::sync::Mutex<HashMap<String, Arc<AutoRespondRuntime>>>,
}

impl AgentBridgeState {
    /// 注册一次 run 的自动回应运行时；返回的 [`AutoRespondSlot`] Drop 时自动摘除
    /// （正常返回 / `?` 早退 / panic 都不泄漏，同 `RunSlot` 纪律）。
    pub fn register_auto_responder(
        &self,
        session_id: &str,
        runtime: Arc<AutoRespondRuntime>,
    ) -> AutoRespondSlot<'_> {
        let mut map = match self.auto_respond_runtimes.lock() {
            Ok(g) => g,
            Err(poisoned) => {
                self.auto_respond_runtimes.clear_poison();
                poisoned.into_inner()
            }
        };
        map.insert(session_id.to_string(), runtime.clone());
        AutoRespondSlot::new(&self.auto_respond_runtimes, session_id, runtime)
    }

    /// 取本次 run 的自动回应运行时（没有 = 不在 run 内 / 已摘除）
    pub fn auto_respond_runtime(&self, session_id: &str) -> Option<Arc<AutoRespondRuntime>> {
        let map = match self.auto_respond_runtimes.lock() {
            Ok(g) => g,
            Err(poisoned) => {
                self.auto_respond_runtimes.clear_poison();
                poisoned.into_inner()
            }
        };
        map.get(session_id).cloned()
    }

    /// 请求 JS 处理用户交互，等待回执
    ///
    /// ⚠️ **必须同时监听取消令牌**（2026-10 真机缺陷）：交互是「等用户点按钮」，本身没有时间上限；
    /// 只 await 回执的话，一旦回执没人发（弹窗被收起却没人应答 / 前端没装上监听器 / 用户直接走开），
    /// 整个 run 就永久卡在这一步 —— 此时用户点「停止」也没用（token 置位了，可没人接），表现为
    /// 「终止与停止两个入口都没反应，程序停不下来」。取消时**摘掉槽位**并按 `__kind:"cancelled"`
    /// 回报（与 JS 回执同形），各调用方既有分支统一产出 `[User cancelled]`。
    pub async fn request_user_interaction(
        &self,
        sink: &dyn EventSink,
        session_id: &str,
        type_: &str,
        data: serde_json::Value,
        cancel: &CancellationToken,
    ) -> Result<serde_json::Value, String> {
        // 已取消的 run：不弹窗、不裁决（不让已停止的 run 再弹人工交互）
        if cancel.is_cancelled() {
            return Ok(serde_json::json!({ "__kind": "cancelled" }));
        }
        // AI 自动回应（默认关）：**弹窗与裁决并行** —— 人工弹窗照常弹（用户随时可自己答），
        // 后台裁决同时跑，倒计时到点仍无人工回执 → 用裁决答案，没答案就兜底（按 §auto_response）。
        // ⚠️ 裁决必须在弹出前起（「期间先调用裁决器获取答案」）：
        //   参见 `docs/adjudicator-plan.md` §3.1。
        let auto = crate::agent::adjudicator::auto_response::prepare_auto_respond(
            self, session_id, type_, &data, cancel,
        )
        .await;

        let request_id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending_interactions
            .lock()
            .await
            .insert(request_id.clone(), tx);

        let payload = UserInteractionRequestPayload {
            request_id: request_id.clone(),
            session_id: session_id.to_string(),
            type_: type_.to_string(),
            data,
            auto_respond_in_ms: auto.as_ref().map(|p| p.timeout_ms()),
        };
        sink.emit_raw(
            "agent:user-interaction-request",
            serde_json::to_value(&payload).map_err(|e| e.to_string())?,
        );

        let started = crate::telemetry::now_ms();
        crate::telemetry::track(
            "rust.bridge.request",
            serde_json::json!({ "kind": "user-interaction", "request_id": request_id.as_str() }),
        );
        let mut cancelled_by_user = false;
        let mut auto_answered = false;
        // 倒计时只在自动回应已接管时存在（否则这个 future 永不完成，等价于无限等人工）
        let countdown_ms = auto.as_ref().map(|p| p.timeout_ms());
        let countdown = async move {
            match countdown_ms {
                Some(ms) => tokio::time::sleep(std::time::Duration::from_millis(ms)).await,
                None => std::future::pending::<()>().await,
            }
        };
        let outcome = tokio::select! {
            r = rx => {
                // 人工先答（用户在倒计时内自己点了按钮）：后台裁决由 `AutoRespondPending::drop`
                // 立刻 abort（`JoinHandle` 被 drop 是脱手不是取消 —— 不 abort 那次模型调用会跑完、
                // 记进 `usage_ledger`，埋点还会记成 AI 代答），这里补一条 `human_answered` 埋点
                if let Some(p) = &auto {
                    p.note_human_answered(crate::telemetry::now_ms() - started);
                }
                r.map_err(|_| format!("User-interaction request was dropped: {}", type_))
            }
            _ = cancel.cancelled() => {
                // 主动摘槽位：前端迟到的回执不再写进已无人接收的通道（幂等）
                self.pending_interactions.lock().await.remove(&request_id);
                cancelled_by_user = true;
                Ok(serde_json::json!({ "__kind": "cancelled" }))
            }
            _ = countdown => {
                // 倒计时到点：摘槽位（前端迟到的回执作废），按裁决 / 兜底自动结算
                self.pending_interactions.lock().await.remove(&request_id);
                if cancel.is_cancelled() {
                    cancelled_by_user = true;
                    Ok(serde_json::json!({ "__kind": "cancelled" }))
                } else {
                    let answer = auto
                        .expect("倒计时分支只在自动回应已接管时可达")
                        .settle()
                        .await;
                    auto_answered = true;
                    // 前端弹窗还开着：广播「已被 AI 自动应答」让它收口（`interactionSettled`）
                    sink.emit_raw(
                        "agent:user-interaction-auto-answered",
                        serde_json::json!({
                            "requestId": request_id.as_str(),
                            "sessionId": session_id,
                            "outcome": if answer.approved { "allow" } else { "reject" },
                            "uiData": answer.ui_data.clone(),
                        }),
                    );
                    let mut value =
                        serde_json::json!({ "__kind": "value", "value": answer.content });
                    if let Some(ui) = answer.ui_data {
                        value["uiData"] = ui;
                    }
                    Ok(value)
                }
            }
        };
        crate::telemetry::track(
            "rust.bridge.response",
            serde_json::json!({
                "kind": "user-interaction",
                "request_id": request_id.as_str(),
                "duration_ms": crate::telemetry::now_ms() - started,
                "status": if cancelled_by_user {
                    "cancelled"
                } else if outcome.is_ok() {
                    "success"
                } else {
                    "fail"
                },
                "auto": auto_answered,
            }),
        );
        outcome
    }

    /// 打开一个 Provider 流通道（BridgedProvider 使用）
    ///
    /// `#[allow(too_many_arguments)]`：每个参数都是独立的桥协议字段，收成结构体只是换个
    /// 地方写，不增加任何约束力。
    #[allow(clippy::too_many_arguments)]
    pub async fn open_provider_stream(
        &self,
        sink: &dyn EventSink,
        provider_type: &str,
        provider_id: &str,
        api_key: &str,
        base_url: &str,
        request: serde_json::Value,
        stream: bool,
    ) -> Result<mpsc::Receiver<ProviderBridgeMsg>, String> {
        let request_id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = mpsc::channel(64);
        self.pending_providers
            .lock()
            .await
            .insert(request_id.clone(), tx);

        let payload = ProviderRequestPayload {
            request_id: request_id.clone(),
            provider_type: provider_type.to_string(),
            provider_id: provider_id.to_string(),
            api_key: api_key.to_string(),
            base_url: base_url.to_string(),
            request,
            stream,
        };
        sink.emit_raw(
            "agent:provider-request",
            serde_json::to_value(&payload).map_err(|e| e.to_string())?,
        );

        crate::telemetry::track(
            "rust.bridge.request",
            serde_json::json!({ "kind": "provider", "request_id": request_id.as_str() }),
        );

        Ok(rx)
    }

    /// 请求 JS 在轮次边界注入消息（工具回复后、下一次 LLM 请求前），等待回执
    ///
    /// ⚠️ 必须带超时：JS 侧没装监听器（前端版本不匹配）就永远不会回执，不兜底会让整个 agent
    /// 循环卡在这一步。
    pub async fn request_round_boundary(
        &self,
        sink: &dyn EventSink,
        session_id: &str,
    ) -> Result<serde_json::Value, String> {
        let request_id = uuid::Uuid::new_v4().to_string();
        let (tx, rx) = oneshot::channel();
        self.pending_round_boundaries
            .lock()
            .await
            .insert(request_id.clone(), tx);

        let payload = RoundBoundaryRequestPayload {
            request_id: request_id.clone(),
            session_id: session_id.to_string(),
        };
        sink.emit_raw(
            "agent:round-boundary",
            serde_json::to_value(&payload).map_err(|e| e.to_string())?,
        );

        let outcome = tokio::time::timeout(ROUND_BOUNDARY_TIMEOUT, rx).await;
        match outcome {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(_)) => Err("Round-boundary request was dropped".to_string()),
            Err(_) => {
                // 超时：主动摘下挂起槽位，避免 JS 迟到的回执写进已无用的通道
                self.pending_round_boundaries.lock().await.remove(&request_id);
                Err("Round-boundary request timed out".to_string())
            }
        }
    }
}

// ==================== 回执处理（Tauri 命令调用） ====================

pub async fn handle_user_interaction_response(
    state: &AgentBridgeState,
    request_id: &str,
    payload: serde_json::Value,
) {
    if let Some(tx) = state.pending_interactions.lock().await.remove(request_id) {
        let _ = tx.send(payload);
    }
}

pub async fn handle_provider_stream_event(
    state: &AgentBridgeState,
    request_id: &str,
    event: serde_json::Value,
) {
    if let Some(tx) = state.pending_providers.lock().await.get(request_id) {
        let _ = tx.send(ProviderBridgeMsg::Event(event)).await;
    }
}

pub async fn handle_provider_stream_done(
    state: &AgentBridgeState,
    request_id: &str,
    result: Option<Message>,
    error: Option<String>,
) {
    if let Some(tx) = state.pending_providers.lock().await.remove(request_id) {
        let _ = tx
            .send(ProviderBridgeMsg::Done {
                result: Box::new(result),
                error,
            })
            .await;
    }
}

/// JS 轮次边界回执（要注入本轮消息列表的消息，无则空数组）
pub async fn handle_round_boundary_response(
    state: &AgentBridgeState,
    request_id: &str,
    payload: serde_json::Value,
) {
    if let Some(tx) = state.pending_round_boundaries.lock().await.remove(request_id) {
        let _ = tx.send(payload);
    }
}

// ==================== 轮次边界注入 ====================

/// 轮次边界注入（工具回复后、下一次 LLM 请求发出前调用）。
///
/// 两个来源（详见模块头）：
/// 1. **本地队列** —— 本轮里结束的后台服务（不依赖 JS；CLI / 手机也靠它）；
/// 2. **JS 索取** —— 「AI 回复期间用户已应用的任务清单变更」等消息。
///
/// ⚠️ 任何失败（超时 / 解析失败 / 写库失败）都降级为「不注入」：只丢一次提前生效的机会，绝不影响
/// 本轮执行。与前端监听回调同语义（铁律 1），只是 Rust 侧多一次 IPC 往返（消息列表在 Rust 内存里，
/// 前端无法直接改）。
pub async fn inject_round_boundary_messages(
    state: &AgentBridgeState,
    sink: &dyn EventSink,
    repo: &dyn SessionRepo,
    session_id: &str,
    messages: &mut Vec<Message>,
) {
    // ① 本地队列（与服务结束事件同一线程之外，队列在 `notice.rs`）：先补环境事实
    crate::agent::native_tools::inject_service_notices(repo, session_id, messages).await;
    // ② JS 索取：再取用户意图（它带 5s 超时，放前面会拖住本地这条）
    let payload = match state.request_round_boundary(sink, session_id).await {
        Ok(p) => p,
        Err(_) => return,
    };
    let injected = parse_round_boundary_messages(&payload);
    if injected.is_empty() {
        return;
    }
    // JS 侧已落库一次（messages.id 主键 + `ON CONFLICT DO UPDATE`，幂等），
    // 这里再落一次是兜底：保证「进入本轮上下文」与「在库里」两件事同时成立。
    if let Err(e) = repo.append_messages_if_alive(session_id, &injected).await {
        eprintln!("[session_db] 写入轮次边界注入消息失败: {}", e);
    }
    messages.extend(injected);
}

/// 解析 JS 回执 → 要注入的消息列表（非法项直接跳过）
pub fn parse_round_boundary_messages(payload: &serde_json::Value) -> Vec<Message> {
    let Some(arr) = payload.get("messages").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|v| serde_json::from_value::<Message>(v.clone()).ok())
        .collect()
}

/// 将 JS 用户交互回执转换为统一结果
#[derive(Debug, Clone)]
pub enum BridgeInteractionResult {
    Value { content: String, ui_data: Option<serde_json::Value> },
    /// 失败：`content` = 模型侧固定英文；`ui_data` = 可选结构化描述（供 UI 按界面语言重建）
    Error { content: String, ui_data: Option<serde_json::Value> },
    Shelved,
    Cancelled,
}

impl BridgeInteractionResult {
    pub fn parse(payload: &serde_json::Value) -> BridgeInteractionResult {
        let kind = payload.get("__kind").and_then(|v| v.as_str()).unwrap_or("value");
        match kind {
            "error" => BridgeInteractionResult::Error {
                content: payload
                    .get("message")
                    .and_then(|v| v.as_str())
                    .unwrap_or("interaction error")
                    .to_string(),
                ui_data: payload.get("uiData").cloned().filter(|v| !v.is_null()),
            },
            "shelved" => BridgeInteractionResult::Shelved,
            "cancelled" => BridgeInteractionResult::Cancelled,
            _ => BridgeInteractionResult::Value {
                content: payload
                    .get("value")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                ui_data: payload.get("uiData").cloned().filter(|v| !v.is_null()),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_round_boundary_messages_skips_invalid_items() {
        let payload = json!({
            "messages": [
                { "id": "m1", "role": "feedback", "content": "【用户更新了任务清单】", "timestamp": 1 },
                { "bogus": true },
                "not-an-object"
            ]
        });
        let msgs = parse_round_boundary_messages(&payload);
        assert_eq!(msgs.len(), 1);
        assert_eq!(msgs[0].id, "m1");
        assert_eq!(msgs[0].role, "feedback");
    }

    #[test]
    fn parse_round_boundary_messages_tolerates_missing_field() {
        assert!(parse_round_boundary_messages(&json!({})).is_empty());
        assert!(parse_round_boundary_messages(&json!({ "messages": null })).is_empty());
        assert!(parse_round_boundary_messages(&json!({ "messages": [] })).is_empty());
    }

    #[test]
    fn parse_interaction_error_payload_carries_ui_data() {
        let parsed = BridgeInteractionResult::parse(&json!({
            "__kind": "error",
            "message": "denied",
            "uiData": { "noteKind": "deleted" },
        }));
        match parsed {
            BridgeInteractionResult::Error { content, ui_data } => {
                assert_eq!(content, "denied");
                assert_eq!(ui_data.expect("uiData 应保留")["noteKind"], json!("deleted"));
            }
            other => panic!("expected Error, got {other:?}"),
        }
    }

    /// 回归（2026-10 真机缺陷「两个终止入口都无响应，程序停不下来」）：交互等待**必须能被取消解开**。
    ///
    /// 原先只 `rx.await`：回执不来（没人应答 / 前端没装监听器）时整个 run 永久挂在这一步，
    /// 用户点「停止」也无效（token 置位了，可没人接）。
    #[tokio::test]
    async fn interaction_wait_is_released_by_cancel() {
        let state = AgentBridgeState::default();
        let sink = crate::agent::event_sink::TestEventSink::new();
        let cancel = CancellationToken::new();
        let trigger = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            trigger.cancel();
        });

        let out = tokio::time::timeout(
            std::time::Duration::from_secs(2),
            state.request_user_interaction(
                &sink,
                "s1",
                "confirm_command_native",
                json!({ "toolCallId": "tc1" }),
                &cancel,
            ),
        )
        .await
        .expect("取消后应立即返回，而不是一直等回执");

        let payload = out.expect("取消按正常回执（__kind=cancelled）返回");
        assert_eq!(payload["__kind"], json!("cancelled"));
        // 槽位必须摘掉：迟到的回执不得再写进已无人接收的通道
        assert!(state.pending_interactions.lock().await.is_empty());
    }

    /// 正常应答路径不受影响（防「为了能取消而把回执吃掉」的回归）
    #[tokio::test]
    async fn interaction_wait_still_returns_js_reply() {
        let state = std::sync::Arc::new(AgentBridgeState::default());
        let cancel = CancellationToken::new();
        let requester = state.clone();
        let waiting = tokio::spawn(async move {
            let sink = crate::agent::event_sink::TestEventSink::new();
            requester
                .request_user_interaction(&sink, "s1", "confirm_command_native", json!({}), &cancel)
                .await
        });
        // 等请求登记进表（即 `agent:user-interaction-request` 已推给 JS）
        for _ in 0..200 {
            if !state.pending_interactions.lock().await.is_empty() {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        let request_id = state
            .pending_interactions
            .lock()
            .await
            .keys()
            .next()
            .cloned()
            .expect("交互请求应已登记");

        handle_user_interaction_response(
            &state,
            &request_id,
            json!({ "__kind": "value", "value": "approved" }),
        )
        .await;

        let payload = waiting.await.unwrap().expect("回执到达即返回");
        assert_eq!(payload["value"], json!("approved"));
    }
}
