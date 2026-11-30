use super::*;
use crate::agent::bridge::AgentBridgeState;
use crate::agent::event_sink::EventSink;
use crate::agent::types::Goal;
use serde_json::{json, Value};

/// 自动回执事件收集器 — 收到用户交互请求立即用固定结果回复
///
/// （工具执行不再走桥：39 个工具全在 Rust 原生路径，没有 `agent:tool-request` 可接）
struct AutoRespondSink {
    bridge: Arc<AgentBridgeState>,
    events: std::sync::Mutex<Vec<(String, Value)>>,
    interaction_response: Value,
}

impl AutoRespondSink {
    fn new(bridge: Arc<AgentBridgeState>, _response: Value) -> Self {
        Self {
            bridge,
            events: std::sync::Mutex::new(Vec::new()),
            interaction_response: json!({ "__kind": "value", "value": "ok" }),
        }
    }
}

impl EventSink for AutoRespondSink {
    fn emit_agent_event(&self, _session_id: &str, event: &AgentEvent) {
        self.events
            .lock()
            .unwrap()
            .push(("event".into(), serde_json::to_value(event).unwrap()));
    }
    fn emit_raw(&self, event_name: &str, payload: Value) {
        if event_name == "agent:user-interaction-request" {
            let rid = payload["requestId"].as_str().unwrap_or("").to_string();
            let bridge = self.bridge.clone();
            let resp = self.interaction_response.clone();
            tokio::spawn(async move {
                crate::agent::bridge::handle_user_interaction_response(
                    &bridge,
                    &rid,
                    resp,
                )
                .await;
            });
        }
        self.events
            .lock()
            .unwrap()
            .push((event_name.to_string(), payload));
    }
}

#[tokio::test]
async fn cancel_prevents_snapshot_leak() {
    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(
        bridge.clone(),
        json!({ "__kind": "value", "value": "mock result" }),
    ));
    let engine = AgentEngine::new(bridge.clone(), sink.clone());

    engine.cancel("s1");
    // 取消不存在的会话不应 panic
    assert!(engine.get_run_snapshot("s1").is_none());
}

#[test]
fn snapshot_roundtrip_through_engine() {
    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), json!({})));
    let engine = AgentEngine::new(bridge.clone(), sink.clone());

    let run = Run {
        id: "run_x".into(),
        session_id: "s1".into(),
        assistant_message_id: "am1".into(),
        steps: vec![],
        created_at: 0,
        paused: false,
        round: 2,
    };
    engine.persist_snapshot("s1", &run);
    let snap = engine.get_run_snapshot("s1").unwrap();
    assert_eq!(snap.round, 2);
    engine.clear_run_snapshot("s1");
    assert!(engine.get_run_snapshot("s1").is_none());
}

#[allow(dead_code)]
fn _goal_helper() -> Goal {
    Goal {
        description: "goal".into(),
    }
}


/// 并发闸的占位令牌（`RunSlot`）—— 三条释放路径都必须成立。
///
/// 回归背景：旧实现把 `active_cancels.remove()` 手写在 `send_message_inner().await` **之后**，
/// panic / future 被丢弃（窗口重载、IPC 中途断开）都会跳过它 → 该会话此后**每次**发送都报
/// 「该会话正在回复中」，而前端 `working` 是 false（界面上看不出漏锁，只觉得发不出去）。
/// 所以这里测的不是「忙被拒绝」（那条早有用例），而是「**会不会永远忙**」。
#[test]
fn run_slot_is_released_on_drop_and_on_panic() {
    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), json!({})));
    let engine = AgentEngine::new(bridge.clone(), sink.clone());

    // ① 首次拿到；同一会话重复拿 → 拒绝，文案与前端 MSG_SESSION_BUSY 逐字一致
    let slot = engine
        .acquire_run_slot("s1", &CancellationToken::new())
        .expect("首次应拿到并发闸");
    // RunSlot 故意不实现 Debug（它只是个占位令牌）：用 match 取错误，别用 unwrap_err
    let busy = match engine.acquire_run_slot("s1", &CancellationToken::new()) {
        Ok(_) => panic!("同一会话第二个 run 必须被拒绝"),
        Err(e) => e,
    };
    assert_eq!(busy, "该会话正在回复中，请等待完成或先取消");

    // ② panic 展开也必须放锁（Drop 兜底）—— 静音 panic hook，别把回溯打到测试输出里
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _held = engine
            .acquire_run_slot("s2", &CancellationToken::new())
            .expect("应拿到并发闸");
        panic!("模拟 run 中途 panic");
    }));
    std::panic::set_hook(hook);
    assert!(panicked.is_err(), "闭包应当 panic");
    assert!(
        engine
            .acquire_run_slot("s2", &CancellationToken::new())
            .is_ok(),
        "panic 之后 s2 的闸必须已释放，否则该会话会永久「正在回复中」"
    );

    // ③ 正常 Drop 释放
    drop(slot);
    assert!(
        engine
            .acquire_run_slot("s1", &CancellationToken::new())
            .is_ok(),
        "Drop 之后 s1 的闸必须已释放"
    );
}
