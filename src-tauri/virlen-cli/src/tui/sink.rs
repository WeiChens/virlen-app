//! TUI 的事件出口 —— 把引擎事件结构化送进 UI 线程（渲染交给 `view`）。
//!
//! 与 `run::CliEventSink` 的差别：那个把事件渲染成文本写流，这个原样转交给 UI（TUI 自决「哪些进
//! 在飞区、哪些进状态行」）。末尾三个纯函数（`input_preview` / `text_of` / `first_line`）是它的
//! 格式化助手。⚠️ `text_of` 是 `session_rt::message_text` 的再导出。

use crate::tui::state::UiEvent;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use virlen_core::agent::bridge::{self, AgentBridgeState};
use virlen_core::agent::event_sink::EventSink;
use virlen_core::agent::types::AgentEvent;

use super::term;

/// 事件名的分类表（T4b）：`HANDLED` / `IGNORED` / `FALLBACK` —— 未登记的事件会记日志
pub(crate) mod map;

// ==================== 事件出口（结构化，不做文本渲染） ====================

/// TUI 的事件出口：把引擎事件结构化送进 UI 线程（渲染交给 `view`）。
pub(crate) struct UiEventSink {
    tx: mpsc::UnboundedSender<UiEvent>,
    bridge: Arc<AgentBridgeState>,
    /// 每条助手消息最近的 token 总数（按 messageId 去重后求和）——
    /// `assistant_message_updated` 一轮会发多次，直接累加会重复计数
    tokens: Mutex<HashMap<String, i64>>,
}

impl UiEventSink {
    pub(crate) fn new(tx: mpsc::UnboundedSender<UiEvent>, bridge: Arc<AgentBridgeState>) -> Self {
        Self {
            tx,
            bridge,
            tokens: Mutex::new(HashMap::new()),
        }
    }

    fn send(&self, ev: UiEvent) {
        let _ = self.tx.send(ev);
    }
}

impl EventSink for UiEventSink {
    fn emit_agent_event(&self, _session_id: &str, event: &AgentEvent) {
        let data = event.data.as_ref();
        // T4b：没登记的事件类型先留痕再丢（“新事件静默消失”是这条债的原始症状）
        if map::classify(&event.type_) == map::Class::Unknown {
            map::note_unknown(&event.type_);
            return;
        }
        match event.type_.as_str() {
            // 正文增量：**只认** `assistant_message_updated.patch.contentDelta`（下面那个分支）。
            // `stream_event` 里带着同一份 delta —— 两者都取会出现双份正文；而
            // `assistant_message_updated` 多带一个 `messageId`，UI 靠它把「工具行插在正文
            // 中间」这种情况认对（见 `state/mod.rs` 的 `assistant_blocks`）。故此处只记不送。
            "stream_event" => {}
            // 流式帧：增量走 `contentDelta`（带 messageId）；收尾帧（streaming=false）
            // 才用全量 `content` 纠正 —— 流式帧的 `content` 是「已累积内容」，
            // 与随后的 delta 会重复（引擎侧实测语义：先发 patch，再发 delta）
            "assistant_message_updated" => {
                let Some(patch) = data.and_then(|d| d.get("patch")) else {
                    return;
                };
                let msg_id = data
                    .and_then(|d| d.get("messageId"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let streaming = patch
                    .get("streaming")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if streaming {
                    if let Some(d) = patch.get("contentDelta").and_then(Value::as_str) {
                        if !d.is_empty() {
                            self.send(UiEvent::TextDelta {
                                message_id: msg_id.clone(),
                                delta: d.to_string(),
                            });
                        }
                    }
                } else if let Some(c) = patch.get("content").and_then(Value::as_str) {
                    if !c.is_empty() {
                        self.send(UiEvent::AssistantContent {
                            message_id: msg_id.clone(),
                            content: c.to_string(),
                        });
                    }
                }
                // 思考：**两个字段互不影响、也都不看 `streaming`**。引擎在「快照被整体改写」时
                // 会在**流式帧**里改发全量 `reasoningContent`（见 `llm_round::flush_stream_state`），
                // 因此不能像正文那样用 `streaming` 二选一 —— 否则整段思考会被丢掉。
                if let Some(d) = patch.get("reasoningDelta").and_then(Value::as_str) {
                    if !d.is_empty() {
                        self.send(UiEvent::ReasoningDelta {
                            message_id: msg_id.clone(),
                            delta: d.to_string(),
                        });
                    }
                }
                if let Some(c) = patch.get("reasoningContent").and_then(Value::as_str) {
                    if !c.is_empty() {
                        self.send(UiEvent::ReasoningContent {
                            message_id: msg_id,
                            content: c.to_string(),
                        });
                    }
                }
                self.collect_usage(data, patch);
            }
            // 工具开始帧（结束帧带 result，结果统一由 tool_result_created 呈现）
            "tool_call" => {
                let Some(d) = data else { return };
                if d.get("result").is_some() {
                    return;
                }
                self.send(UiEvent::ToolStart {
                    id: d.get("id").and_then(Value::as_str).unwrap_or("").to_string(),
                    name: d
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("tool")
                        .to_string(),
                    detail: input_preview(d.get("input")),
                });
            }
            "tool_result_created" => {
                let msg = data.and_then(|d| d.get("message"));
                let content = msg
                    .and_then(|m| m.get("content"))
                    .map(text_of)
                    .unwrap_or_default();
                let failed = msg
                    .and_then(|m| m.get("isError"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                // 耗时由引擎量（`tool_result_created.message.elapsedMs`）：TUI 自己拿 `Instant`
                // 重新计时只会把「排队等授权」那段算进去，且历史回放时无法复现
                let ms = msg
                    .and_then(|m| m.get("elapsedMs"))
                    .and_then(Value::as_u64);
                self.send(UiEvent::ToolDone {
                    ok: !failed,
                    chars: content.chars().count(),
                    preview: first_line(&content, 80),
                    // 全文原样下去：清洗与截断只在 `OutLine::with_body` 一处做
                    body: content,
                    // `uiData` 原样下去（`edit_file` 的差异块从这里解）——
                    // 只认 `message.uiData`：引擎把它落进 `messages.ui_data`，历史与实时是同一份
                    ui: msg.and_then(|m| m.get("uiData")).cloned().filter(|v| !v.is_null()),
                    ms,
                });
            }
            // 模型正在生成工具参数（只有名字与字数）—— footer 显示「正在写入 …」
            "tool_progress" => {
                let Some(d) = data else { return };
                let Some(name) = d.get("name").and_then(Value::as_str) else {
                    return;
                };
                self.send(UiEvent::ToolProgress {
                    name: name.to_string(),
                    chars: d.get("chars").and_then(Value::as_u64).unwrap_or(0),
                });
            }
            // 「请求失败、正在重试」（不是失败）：footer 显一个倒计时，不点错误条
            "retrying" => {
                let Some(d) = data else { return };
                let u32_of = |k: &str| {
                    d.get(k)
                        .and_then(Value::as_u64)
                        .and_then(|v| u32::try_from(v).ok())
                        .unwrap_or(0)
                };
                self.send(UiEvent::Retrying {
                    attempt: u32_of("attempt"),
                    max: u32_of("max"),
                    delay_ms: d.get("delayMs").and_then(Value::as_u64).unwrap_or(0),
                    error: d
                        .get("error")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string(),
                });
            }
            "error" => {
                self.send(UiEvent::Error(format!(
                    "[error] {}",
                    event.error.as_deref().unwrap_or("unknown error")
                )));
            }
            // 迭代验证（默认不启用，只有传 iterationGoal 时才有）
            "iteration_start" => {
                let n = data
                    .and_then(|d| d.get("iteration"))
                    .and_then(Value::as_i64)
                    .unwrap_or(1);
                self.send(UiEvent::Notice(format!("[iteration] 第 {} 轮", n)));
            }
            "iteration_verify_start" => self.send(UiEvent::Notice("[iteration] 验证中…".to_string())),
            "iteration_verify_pass" => self.send(UiEvent::Notice("[iteration] 验证通过".to_string())),
            "iteration_verify_fail" => {
                self.send(UiEvent::Notice("[iteration] 验证未通过，继续修复".to_string()))
            }
            "iteration_max_exceeded" => {
                self.send(UiEvent::Notice("[iteration] 已达最大迭代次数".to_string()))
            }
            // 自动继续：裁决结果 / 停止原因（与 headless 同一份文案）
            "auto_continue" => {
                let Some(d) = data else { return };
                if let Some(text) = crate::run::render::auto_continue_notice(d) {
                    self.send(UiEvent::Notice(text));
                }
            }
            // 自动继续压缩成功：一行提示（方式 + 压缩后占用）
            "context_compressed" => {
                let d = data.unwrap_or(&Value::Null);
                self.send(UiEvent::Notice(crate::run::render::compressed_notice(d)));
            }
            // 引擎注入的用户消息（自动继续的「继续」）：按用户行呈现
            "user_message_created" => {
                let Some(text) = data
                    .and_then(|d| d.get("message"))
                    .and_then(|m| m.get("content"))
                    .map(text_of)
                else {
                    return;
                };
                if !text.is_empty() {
                    self.send(UiEvent::Notice(format!("[你] {}", first_line(&text, 80))));
                }
            }
            // 其余（assistant_message_created / update_message_id / stream_end …）对界面无信息量
            _ => {}
        }
    }

    fn emit_raw(&self, event_name: &str, payload: Value) {
        match event_name {
            // 引擎倒计时到点已自动应答（AI 裁决 / 兜底）→ 收掉 TUI 里的待答面板
            "agent:user-interaction-auto-answered" => {
                if let Some(request_id) = payload.get("requestId").and_then(Value::as_str) {
                    self.send(UiEvent::InteractionAutoAnswered {
                        request_id: request_id.to_string(),
                    });
                }
            }
            // 真的在问用户（命令授权 / 选择）：送进 UI 渲染，等按键回来再回执。
            // 这里不能同步阻塞读 stdin —— 那会和输入框抢同一个 stdin（`run.rs` 的做法不适用）
            "agent:user-interaction-request" => {
                let kind = payload
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let data = payload.get("data").cloned().unwrap_or(Value::Null);
                let Some(request_id) = payload
                    .get("requestId")
                    .and_then(Value::as_str)
                    .map(String::from)
                else {
                    return;
                };
                self.send(UiEvent::Interaction {
                    request_id,
                    kind,
                    data,
                });
            }
            // 不可达的两条（工具全原生化；BridgedProvider 在装配期就拒绝）——
            // 仍然要应答：宁可给出可读失败，也不能把引擎挂住
            "agent:round-boundary" | "agent:tool-output" | "agent:tool-request"
            | "agent:provider-request" => {
                let Some(request_id) = payload
                    .get("requestId")
                    .and_then(Value::as_str)
                    .map(String::from)
                else {
                    // 实时输出带的是 toolCallId 而不是 requestId —— 用它渲染「实时输出尾部」
                    if event_name == "agent:tool-output" {
                        if let Some(chunk) = payload.get("chunk").and_then(Value::as_str) {
                            self.send(UiEvent::ToolOutput {
                                chunk: chunk.to_string(),
                            });
                        }
                    }
                    return;
                };
                let bridge = self.bridge.clone();
                let name = event_name.to_string();
                let spawned = tokio::runtime::Handle::try_current().map(|h| {
                    h.spawn(async move {
                        match name.as_str() {
                            "agent:round-boundary" => {
                                bridge::handle_round_boundary_response(
                                    &bridge,
                                    &request_id,
                                    json!({ "messages": [] }),
                                )
                                .await;
                            }
                            "agent:tool-request" => {
                                // 不该发生：工具全部 Rust 原生，引擎不再发这条请求。
                                // 真收到也不应答（没槽位可填），直接当未知事件丢掉。
                            }
                            _ => {
                                bridge::handle_provider_stream_done(
                                    &bridge,
                                    &request_id,
                                    None,
                                    Some(
                                        "CLI has no JS runtime: provider requires the JS bridge"
                                            .to_string(),
                                    ),
                                )
                                .await;
                            }
                        }
                    })
                });
                if spawned.is_err() {
                    term::log(&format!(
                        "桥请求 {} 无法回执（不在 tokio 运行时里）",
                        event_name
                    ));
                }
            }
            _ => {}
        }
    }
}

impl UiEventSink {
    /// 采集 token 用量：`patch.usage` 按 messageId 去重后求和
    fn collect_usage(&self, data: Option<&Value>, patch: &Value) {
        let Some(msg_id) = data.and_then(|d| d.get("messageId")).and_then(Value::as_str) else {
            return;
        };
        let Some(usage) = patch.get("usage") else {
            return;
        };
        let total = usage
            .get("totalTokens")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| {
                usage
                    .get("promptTokens")
                    .and_then(Value::as_i64)
                    .unwrap_or(0)
                    + usage
                        .get("completionTokens")
                        .and_then(Value::as_i64)
                        .unwrap_or(0)
            });
        if total <= 0 {
            return;
        }
        let mut map = match self.tokens.lock() {
            Ok(m) => m,
            Err(p) => p.into_inner(),
        };
        map.insert(msg_id.to_string(), total);
        let sum: i64 = map.values().sum();
        drop(map);
        self.send(UiEvent::Usage { total: sum });
    }
}

/// 工具入参的短预览（状态行/工具行只显示一行的信息量）
pub(crate) fn input_preview(input: Option<&Value>) -> String {
    let Some(v) = input else {
        return String::new();
    };
    let obj = match v.as_object() {
        Some(o) => o,
        None => return String::new(),
    };
    // 优先挑「最像命令/路径」的字段，与桌面端工具行的观感一致
    for key in ["command", "path", "query", "url", "pattern", "name"] {
        if let Some(s) = obj.get(key).and_then(Value::as_str) {
            return first_line(s, 60);
        }
    }
    if let Some(arr) = obj.get("paths").and_then(Value::as_array) {
        if let Some(s) = arr.first().and_then(Value::as_str) {
            return first_line(s, 60);
        }
    }
    // 兜底：第一个字符串值
    for v in obj.values() {
        if let Some(s) = v.as_str() {
            if !s.is_empty() {
                return first_line(s, 60);
            }
        }
    }
    String::new()
}

/// 消息内容 → 纯文本（string 或 text block 数组；与引擎侧同一口径）
///
/// 实现已搬到 `session_rt::message_text`（`session show` 也要用它，而它不属于界面层）；
/// 这里保留原名再导出，呼叫点与测试都不必改，且**只有一份实现**。
pub(crate) use crate::session_rt::message_text as text_of;

/// 取首行并截断（预览绝不带换行，否则会把动态区顶掉）
pub(crate) fn first_line(s: &str, max: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut out: String = flat.chars().take(max).collect();
    out.push('…');
    out
}
