//! 引擎事件合批（GUI）—— 把「每帧一条、与会话数成正比」的 emit 合成一帧一次。
//!
//! 背景：引擎约每 33ms 出一帧（`llm_round::STREAM_THROTTLE_MS`，30fps），而 Tauri 的 `emit` 落到 webview
//! 时是**一次 `webview.eval(脚本)`**（payload 被拼成 JS 对象字面量交给 V8 编译，见
//! `tauri::event::emit_js_script`）。于是每次 flush 的固定成本 × 并发会话数都被编译一遍：
//! 三路并发 ≈ 375 次 eval/s，而 JS 侧每帧实测只有 ~0.3ms —— 大头在**投递**，不在渲染。
//!
//! 做法：`emit` 变成 O(1) 入队 + 一个进程级 worker 攒满一个窗口（16ms）后一次发
//! `agent:events { events: [{ sessionId, event }, …] }`。批内保序，并合并**同一会话、同一消息的
//! 相邻纯增量帧**（`contentDelta` / `reasoningDelta`）；前端一个 `listen` 按会话分发
//! （`services/agent-event-bus.ts`）。
//!
//! ⚠️ 事件内容不变：`AgentEventType` 仍是四方契约，变的只是信封（单条 `agent:event` → 批量
//! `agent:events`）。`stream_event` 在 GUI 出口直接丢弃 —— 正文增量已随
//! `assistant_message_updated.contentDelta` 到达；引擎仍为 CLI 的顺序输出模式保留它。

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};
use tauri::Emitter;
use virlen_core::agent::types::AgentEvent;

/// 批量事件名（前端唯一监听点）
pub const EVENT_NAME: &str = "agent:events";

/// 批窗口：**必须 ≤ 引擎出帧间隔**（现为 33ms）—— 只要不超过它，一批就只含一帧，不会把两帧
/// 拼在一起拉长可见延迟；首条到达即起窗口，因此最多只加这个窗口的延迟。
const BATCH_WINDOW: Duration = Duration::from_millis(16);
/// 一批的上限：再大就不如分成两次 eval（巨型脚本编译更慢）
const BATCH_MAX: usize = 64;
/// 队列积压上限（背压）：超过后只丢**可丢的增量帧**，关键事件永不丢
const QUEUE_MAX: usize = 512;

/// 队列里的一条（信封 = `{ sessionId, event }`，与合批前单条事件的载荷同形）
struct Item {
    session_id: String,
    event: AgentEvent,
}

/// 合批器句柄（`global()` 返回它；对外只需要 `emit`）
pub struct Batch {
    /// 队列（**短锁**：只在入队 / 排空时持有）
    queue: Mutex<Vec<Item>>,
    /// 投递序列化锁（**长锁**：跨一次 `app.emit` 持有）—— 两道锁的取序恒为「先 emit 后 queue」，
    /// 不可能成环。分开的意义：引擎线程 `emit` 只等短锁，不会被一次慢 eval（WebView2 忙时
    /// `ExecuteScript` 可能要排队几十毫秒）连坐。
    emitting: Mutex<()>,
    /// 已经有 worker 在等这个窗口了 —— 避免每次 emit 都吵醒线程
    scheduled: AtomicBool,
    wake: Sender<()>,
    app: tauri::AppHandle,
}

static BATCHER: OnceLock<Batch> = OnceLock::new();

/// 启动合批 worker（进程内只应调用一次；重复调用是 no-op）。
pub fn init(app: tauri::AppHandle) {
    if BATCHER.get().is_some() {
        return;
    }
    let (wake, rx) = std::sync::mpsc::channel::<()>();
    let _ = BATCHER.set(Batch {
        queue: Mutex::new(Vec::new()),
        emitting: Mutex::new(()),
        scheduled: AtomicBool::new(false),
        wake,
        app,
    });
    // 独立线程而不是 tokio 任务：`emit_agent_event` 是同步 trait 方法，可能来自任意运行时上下文
    std::thread::spawn(move || worker(rx));
}

/// 取合批器。返回 `None` 只可能发生在初始化之前（启动窗口期），调用方须退化为直发。
pub fn global() -> Option<&'static Batch> {
    BATCHER.get()
}

/// 立即把队列里的东西全部发出（调用线程同步完成，返回即「已投递」）。
///
/// `agent_send_message` 在 run 结束、交回前端之前调它：前端在 `finally` 里注销本次订阅，
/// 若结尾那帧（`stream_end`）还在攒批窗口里没发出去，就会被摘掉订阅后到达 —— 表现为
/// 「回复完了但界面一直转圈 / 任务清单草稿没落地」。
pub fn flush_now() {
    if let Some(batch) = BATCHER.get() {
        batch.flush();
    }
}

impl Batch {
    /// 入队（O(1)，不碰 webview、不等锁之外的任何东西）。
    pub fn emit(&self, session_id: &str, event: &AgentEvent) {
        let mut queue = self.lock();
        if droppable(event) && queue.len() >= QUEUE_MAX {
            return;
        }
        queue.push(Item {
            session_id: session_id.to_string(),
            event: event.clone(),
        });
        let idle = !self.scheduled.swap(true, Ordering::SeqCst);
        if idle {
            let _ = self.wake.send(());
        }
    }

    /// 排空并发出。
    ///
    /// 取锁顺序：`emitting`（长）→ `queue`（短）—— 先占住投递序列，再排空，**排空顺序即投递顺序**。
    /// 不这样做就有两个隐患：①两个 flush 并发时各自排空、后发者可能先投递，批次就倒过来了；
    /// ②若只拿 `queue` 锁跨 emit 持有，引擎线程的 `emit` 会被一次慢 eval 连坐。
    fn flush(&self) {
        let _emit_seq = self
            .emitting
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut queue = self.lock();
        if queue.is_empty() {
            return;
        }
        let items = std::mem::take(&mut *queue);
        drop(queue);
        for chunk in items.chunks(BATCH_MAX) {
            let events = merge(chunk);
            let count = events.len();
            if count == 0 {
                continue;
            }
            if let Err(e) = self.app.emit(EVENT_NAME, json!({ "events": events })) {
                // 合批后一次失败最多丢 64 条（合批前是 1 条）：必须留一行日志，
                // 否则用户只看到「回复突然缺一段」而没有任何线索。
                eprintln!("[agent_events] 投递 {count} 条事件失败: {e}");
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Item>> {
        // 队列本身不承载业务不变量，中毒后继续用更安全（否则一次 panic 会让所有事件静默停摆）
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn worker(rx: Receiver<()>) {
    while rx.recv().is_ok() {
        std::thread::sleep(BATCH_WINDOW);
        if let Some(batch) = BATCHER.get() {
            // 先复位再排空：排空期间新到的 emit 会重新唤醒下一轮，不会漏
            batch.scheduled.store(false, Ordering::SeqCst);
            batch.flush();
        }
    }
}

/// 批内合并 + 装信封。
///
/// 合并只发生在**同一会话、同一消息、相邻的纯增量帧**上（见 `delta_message_id`）：
/// 正文 / 思考增量首尾相接，拼起来与分开发完全等价；其余事件（含收尾的全量帧）各占一条，
/// 顺序原样保留。
fn merge(items: &[Item]) -> Vec<Value> {
    let mut out: Vec<Value> = Vec::with_capacity(items.len());
    // 上一个**已输出**条目若可合并，记下它的 (会话, 消息 id)；否则 None
    let mut anchor: Option<(String, String)> = None;
    for item in items {
        let event = match serde_json::to_value(&item.event) {
            Ok(v) => v,
            Err(_) => continue,
        };
        let mid = delta_message_id(&event).map(str::to_string);
        if let (Some((sid, pmid)), Some(mid)) = (anchor.as_ref(), mid.as_ref()) {
            if sid == &item.session_id && pmid == mid {
                if let Some(last) = out.last_mut() {
                    merge_delta(last, &event);
                    continue;
                }
            }
        }
        out.push(json!({ "sessionId": item.session_id, "event": event }));
        anchor = mid.map(|m| (item.session_id.clone(), m));
    }
    out
}

/// 若这是「纯增量帧」则返回它的 messageId。
///
/// 判据是**键集合**：出现 `content` / `reasoningContent` / `usage` / `toolCalls` 等全量字段
/// 就说明它是同步 / 收尾帧，必须独占一条 —— 合并它会让前端先加后覆盖，白算还打乱 state。
fn delta_message_id(event: &Value) -> Option<&str> {
    if event.get("type")?.as_str()? != "assistant_message_updated" {
        return None;
    }
    let data = event.get("data")?;
    let id = data.get("messageId")?.as_str()?;
    let patch = data.get("patch")?.as_object()?;
    if patch.get("streaming").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    if patch.get("contentDelta").is_none() && patch.get("reasoningDelta").is_none() {
        return None;
    }
    let pure = patch.keys().all(|k| {
        matches!(
            k.as_str(),
            "streaming" | "model" | "contentDelta" | "reasoningDelta"
        )
    });
    if pure {
        Some(id)
    } else {
        None
    }
}

/// 把 `next` 的增量字段接到 `last` 的补丁上。
/// `last` 是**信封**（`{sessionId, event}`），`next` 是裸事件（`{type, data}`）。
fn merge_delta(last: &mut Value, next: &Value) {
    let next_patch = match next.pointer("/data/patch") {
        Some(p) => p,
        None => return,
    };
    let Some(last_patch) = last
        .pointer_mut("/event/data/patch")
        .and_then(|p| p.as_object_mut())
    else {
        return;
    };
    for key in ["contentDelta", "reasoningDelta"] {
        let Some(extra) = next_patch.get(key).and_then(Value::as_str) else {
            continue;
        };
        let merged = match last_patch.get(key).and_then(Value::as_str) {
            Some(prev) => {
                let mut s = String::with_capacity(prev.len() + extra.len());
                s.push_str(prev);
                s.push_str(extra);
                s
            }
            None => extra.to_string(),
        };
        last_patch.insert(key.to_string(), Value::String(merged));
    }
    if let Some(model) = next_patch.get("model") {
        last_patch.insert("model".to_string(), model.clone());
    }
}

/// 背压下可否丢弃：只有「正文 / 思考增量帧」可以（定稿帧会全量纠正内容）。
fn droppable(event: &AgentEvent) -> bool {
    if event.type_ != "assistant_message_updated" {
        return false;
    }
    let Some(patch) = event.data.as_ref().and_then(|d| d.get("patch")) else {
        return false;
    };
    let has_delta = patch.get("contentDelta").is_some() || patch.get("reasoningDelta").is_some();
    let has_full = patch.get("content").is_some()
        || patch.get("reasoningContent").is_some()
        || patch.get("usage").is_some()
        || patch.get("toolCalls").is_some();
    has_delta && !has_full
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(session: &str, event: AgentEvent) -> Item {
        Item {
            session_id: session.to_string(),
            event,
        }
    }

    fn delta(session: &str, msg: &str, text: &str) -> Item {
        item(
            session,
            AgentEvent::new(
                "assistant_message_updated",
                json!({ "messageId": msg, "patch": { "streaming": true, "contentDelta": text } }),
            ),
        )
    }

    fn reasoning(session: &str, msg: &str, text: &str) -> Item {
        item(
            session,
            AgentEvent::new(
                "assistant_message_updated",
                json!({ "messageId": msg, "patch": { "streaming": true, "reasoningDelta": text } }),
            ),
        )
    }

    fn finalize(session: &str, msg: &str, full: &str) -> Item {
        item(
            session,
            AgentEvent::new(
                "assistant_message_updated",
                json!({ "messageId": msg, "patch": { "content": full, "streaming": false } }),
            ),
        )
    }

    fn patch_of(entry: &Value) -> &Value {
        entry.pointer("/event/data/patch").unwrap()
    }

    #[test]
    fn merges_adjacent_content_deltas_of_same_message() {
        let batch = [
            delta("s1", "m1", "你"),
            delta("s1", "m1", "好"),
            delta("s1", "m1", "呀"),
        ];
        let out = merge(&batch);
        assert_eq!(out.len(), 1);
        assert_eq!(patch_of(&out[0])["contentDelta"], json!("你好呀"));
    }

    #[test]
    fn merges_content_and_reasoning_deltas() {
        let batch = [
            reasoning("s1", "m1", "想一想"),
            reasoning("s1", "m1", "再想"),
            delta("s1", "m1", "答"),
        ];
        let out = merge(&batch);
        assert_eq!(out.len(), 1);
        assert_eq!(patch_of(&out[0])["reasoningDelta"], json!("想一想再想"));
        assert_eq!(patch_of(&out[0])["contentDelta"], json!("答"));
    }

    #[test]
    fn does_not_merge_across_messages_or_sessions() {
        let batch = [
            delta("s1", "m1", "a"),
            delta("s1", "m2", "b"),
            delta("s2", "m1", "c"),
            delta("s2", "m1", "d"),
        ];
        let out = merge(&batch);
        assert_eq!(out.len(), 3);
        assert_eq!(patch_of(&out[2])["contentDelta"], json!("cd"));
    }

    #[test]
    fn finalize_frame_is_never_merged_and_resets_anchor() {
        let batch = [
            delta("s1", "m1", "a"),
            finalize("s1", "m1", "ab"),
            delta("s1", "m1", "c"),
        ];
        let out = merge(&batch);
        assert_eq!(out.len(), 3);
        assert_eq!(patch_of(&out[1])["content"], json!("ab"));
        assert_eq!(patch_of(&out[2])["contentDelta"], json!("c"));
    }

    #[test]
    fn sync_frame_with_full_reasoning_is_not_merged() {
        let batch = [
            reasoning("s1", "m1", "x"),
            item(
                "s1",
                AgentEvent::new(
                    "assistant_message_updated",
                    json!({
                        "messageId": "m1",
                        "patch": { "streaming": true, "reasoningContent": "xy" },
                    }),
                ),
            ),
        ];
        let out = merge(&batch);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn keeps_other_events_in_order() {
        let batch = [
            delta("s1", "m1", "a"),
            item(
                "s1",
                AgentEvent::new("tool_call", json!({ "id": "t1", "name": "read_file" })),
            ),
            delta("s1", "m1", "b"),
        ];
        let out = merge(&batch);
        assert_eq!(out.len(), 3);
        assert_eq!(out[1]["event"]["type"], json!("tool_call"));
    }

    #[test]
    fn only_delta_frames_are_droppable() {
        assert!(droppable(&delta("s1", "m1", "a").event));
        assert!(!droppable(&finalize("s1", "m1", "ab").event));
        assert!(!droppable(&AgentEvent::new("tool_call", json!({ "id": "t1" }))));
    }
}
