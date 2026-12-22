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
    fn new(bridge: Arc<AgentBridgeState>, response: Value) -> Self {
        Self {
            bridge,
            events: std::sync::Mutex::new(Vec::new()),
            interaction_response: response,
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

/// 压缩的占位与取消（`CompressSlot` / `begin_compress` / `cancel_compress`）。
///
/// 回归背景：命令层曾给 `compress::compress` 传 `&CancellationToken::new()`（**孤儿令牌**，
/// 没有任何人能置位）—— 一旦开始压缩就只能干等，模型端卡住时用户没有出口（2026-12 用户报）。
/// 闸也不能复用 `active_cancels`：那是 run 的并发闸，占住它会把压缩伪装成「正在回复中」。
#[test]
fn compress_slot_gates_and_cancels() {
    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), json!({})));
    let engine = AgentEngine::new(bridge.clone(), sink.clone());

    // ① 首次占到；同一会话第二次被拒（文案与手机端 `E_BUSY` 逐字一致）
    let slot = engine.begin_compress("c1").expect("首次应占到压缩位");
    let busy = match engine.begin_compress("c1") {
        Ok(_) => panic!("同一会话第二次压缩必须被拒绝"),
        Err(e) => e,
    };
    assert_eq!(busy, MSG_COMPRESS_BUSY);

    // ② 取消置位：provider 的 `select!` 靠这个 token 提前返回
    assert!(engine.cancel_compress("c1"), "在跑的压缩必须命中");
    assert!(
        slot.token().is_cancelled(),
        "slot 里的 token 必须是表里那一份（否则取消下发无效）"
    );
    assert!(
        !engine.cancel_compress("c2"),
        "没有在跑的压缩要如实返回 false（前端据此决定要不要提示「已取消」）"
    );

    // ③ Drop 后占位释放，否则该会话永久「正在压缩中」
    drop(slot);
    assert!(
        engine.begin_compress("c1").is_ok(),
        "Drop 之后 c1 的压缩位必须已释放"
    );
}

// ==================== AI 自动回应：引擎端到端 ====================

/// 按脚本逐次回放 `chat()` 响应并记录每次请求（主对话轮与裁决调用共用同一实例）
struct ScriptedChatProvider {
    requests: std::sync::Mutex<Vec<crate::agent::types::ChatRequest>>,
    script: std::sync::Mutex<std::collections::VecDeque<Message>>,
}

impl ScriptedChatProvider {
    fn new(script: Vec<Message>) -> Self {
        Self {
            requests: std::sync::Mutex::new(Vec::new()),
            script: std::sync::Mutex::new(script.into_iter().collect()),
        }
    }
}

#[async_trait::async_trait]
impl Provider for ScriptedChatProvider {
    async fn chat(
        &self,
        request: &crate::agent::types::ChatRequest,
        _cancel: &CancellationToken,
    ) -> Result<Message, String> {
        self.requests.lock().unwrap().push(request.clone());
        self.script
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| "脚本已用尽：多出了一次模型调用".to_string())
    }

    async fn chat_stream(
        &self,
        _request: &crate::agent::types::ChatRequest,
        _cancel: &CancellationToken,
        _on_event: &mut (dyn FnMut(crate::agent::types::StreamEvent) + Send),
    ) -> Result<(), String> {
        panic!("测试会话 stream=false，不应走流式");
    }
}

/// Factory 每次要交出 `Box<dyn Provider>`：用共享代理交出同一个脚本实例，
/// 测试才能同时观察主对话请求与自动回应那一次裁决请求。
struct ScriptedChatProxy(Arc<ScriptedChatProvider>);

#[async_trait::async_trait]
impl Provider for ScriptedChatProxy {
    async fn chat(
        &self,
        request: &crate::agent::types::ChatRequest,
        cancel: &CancellationToken,
    ) -> Result<Message, String> {
        self.0.chat(request, cancel).await
    }

    async fn chat_stream(
        &self,
        request: &crate::agent::types::ChatRequest,
        cancel: &CancellationToken,
        on_event: &mut (dyn FnMut(crate::agent::types::StreamEvent) + Send),
    ) -> Result<(), String> {
        self.0.chat_stream(request, cancel, on_event).await
    }
}

struct ScriptedChatFactory {
    provider: Arc<ScriptedChatProvider>,
}

impl ProviderFactory for ScriptedChatFactory {
    fn create(
        &self,
        _conn: &crate::agent::types::ProviderConnection,
    ) -> Box<dyn Provider> {
        Box::new(ScriptedChatProxy(self.provider.clone()))
    }
}

fn e2e_session(id: &str) -> Session {
    Session {
        id: id.into(),
        title: "auto respond".into(),
        messages: Vec::new(),
        provider_config_id: "p1".into(),
        model_id: "m1".into(),
        system_prompt: "You are a helpful agent.".into(),
        params: crate::agent::types::SessionParams {
            temperature: 0.2,
            top_p: 1.0,
            max_tokens: 1024,
            stream: false,
            reasoning_effort: None,
        },
        created_at: 1,
        updated_at: 1,
        pinned: false,
        archived: false,
        tags: Vec::new(),
        workspace: None,
        agent_id: None,
        allowed_tools: None,
        skills: None,
        system_prompt_manually_edited: None,
    }
}

fn e2e_provider_conn() -> crate::agent::types::ProviderConnection {
    crate::agent::types::ProviderConnection {
        provider_type: "openai".into(),
        provider_id: "p1".into(),
        api_key: "sk-test".into(),
        base_url: "https://example.com".into(),
        provider_name: "test".into(),
    }
}

/// 主对话第 1 轮：模型发起 `user_choice` 工具调用
fn user_choice_tool_call_message() -> Message {
    Message {
        id: "am-round-1".into(),
        role: "assistant".into(),
        content: json!(""),
        tool_calls: Some(vec![crate::agent::types::ToolUseContent {
            type_: "tool_use".into(),
            id: "tc-choice".into(),
            name: "user_choice".into(),
            input: json!({
                "question": "Which branch should I deploy?",
                "options": ["main", "dev"],
                "multi": false
            }),
        }]),
        timestamp: crate::telemetry::now_ms(),
        ..Default::default()
    }
}

fn assistant_text(id: &str, text: &str) -> Message {
    Message {
        id: id.into(),
        role: "assistant".into(),
        content: json!(text),
        timestamp: crate::telemetry::now_ms(),
        ..Default::default()
    }
}

struct E2eOutcome {
    requests: Vec<crate::agent::types::ChatRequest>,
    messages: Vec<Message>,
    interaction_requests: usize,
    /// `kind = auto_respond` 的用量流水（`kind`, `total_tokens`, `estimated`）
    auto_respond_usage_records: Vec<(String, i64, bool)>,
}

async fn run_auto_respond_scenario(
    enabled: bool,
    script: Vec<Message>,
    sink_reply: Value,
) -> E2eOutcome {
    let dir = std::env::temp_dir().join(format!(
        "virlen_auto_respond_{}_{}",
        if enabled { "on" } else { "off" },
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(crate::host::CliHost::new(vec![], dir.clone()));
    let db = crate::session_db::open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .expect("建库");
    if enabled {
        let mut m = serde_json::Map::new();
        m.insert("autoRespondEnabled".to_string(), json!(true));
        db.settings.upsert(m).await.unwrap();
    }
    let session_id = if enabled { "s_auto_on" } else { "s_auto_off" };
    let session = e2e_session(session_id);
    db.repo.upsert_session(&session).await.unwrap();

    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), sink_reply));
    let provider = Arc::new(ScriptedChatProvider::new(script));
    let factory = Arc::new(ScriptedChatFactory {
        provider: provider.clone(),
    });
    let engine = AgentEngine::with_deps(
        bridge.clone(),
        sink.clone(),
        db.repo.clone(),
        factory,
        host.clone(),
        db.settings.clone(),
        db.memory.clone(),
    );
    let options = SendMessageOptions {
        session: session.clone(),
        messages: vec![Message {
            id: "u-round-1".into(),
            role: "user".into(),
            content: json!("Please deploy the site."),
            timestamp: crate::telemetry::now_ms(),
            ..Default::default()
        }],
        provider: Some(e2e_provider_conn()),
        tool_defs: Vec::new(),
        enable_tools: true,
        max_tokens: None,
        resume_from_snapshot: None,
        reasoning_effort: None,
        max_tool_rounds: 10,
        iteration_goal: None,
        max_iterations: 1,
        session_id: session_id.to_string(),
        security: Some(NativeToolSecurity {
            workspace: dir.to_string_lossy().to_string(),
            sandbox_mode: "on".into(),
            ..Default::default()
        }),
        trace_id: None,
    };
    engine
        .send_message(options)
        .await
        .expect("带 user_choice 的一轮对话应能跑完");

    let messages = db.repo.get_messages(session_id).await.unwrap();
    let requests = provider.requests.lock().unwrap().clone();
    let interaction_requests = sink
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "agent:user-interaction-request")
        .count();
    let page = db
        .repo
        .usage_records(&crate::session_db::UsageQuery {
            kind: Some("auto_respond".into()),
            session_id: Some(session_id.to_string()),
            ..Default::default()
        })
        .await
        .unwrap();

    E2eOutcome {
        requests,
        messages,
        interaction_requests,
        auto_respond_usage_records: page
            .records
            .into_iter()
            .map(|r| (r.kind, r.total_tokens, r.estimated))
            .collect(),
    }
}

/// 开：交互不弹 UI，模型代答（选项 + uiData 标记 + 用量账本）
#[tokio::test]
async fn auto_respond_answers_user_choice_without_ui_and_records_usage() {
    let adjudicator_reply = {
        let mut m = assistant_text("adj-1", r#"{"abstain": false, "selected": ["main"]}"#);
        m.usage = Some(crate::agent::types::TokenUsage {
            prompt_tokens: 100,
            completion_tokens: 10,
            total_tokens: 110,
            cached_tokens: None,
            cache_write_tokens: None,
        });
        m
    };
    let outcome = run_auto_respond_scenario(
        true,
        vec![
            user_choice_tool_call_message(),
            adjudicator_reply,
            assistant_text("am-round-2", "Deploying main now."),
        ],
        json!({ "__kind": "value", "value": "SHOULD_NOT_BE_USED" }),
    )
    .await;

    assert_eq!(
        outcome.interaction_requests, 0,
        "自动回应接管后不应弹人工交互"
    );
    assert_eq!(outcome.requests.len(), 3, "两轮主对话 + 一次裁决调用");
    let adjudication = &outcome.requests[1];
    assert_eq!(adjudication.tool_choice, "none");
    assert!(!adjudication.stream);
    assert_eq!(adjudication.thinking, Some(false));
    assert_eq!(adjudication.max_tokens, 512);
    assert!(adjudication.system_prompt.is_none());
    assert_eq!(adjudication.messages.len(), 1);
    let prompt = adjudication.messages[0].text_content();
    assert!(prompt.contains("user_choice"), "{prompt}");
    assert!(prompt.contains("Which branch should I deploy?"), "{prompt}");
    assert!(
        prompt.contains("[User]\nPlease deploy the site."),
        "裁决请求必须带对话上下文: {prompt}"
    );

    let tool_msg = outcome
        .messages
        .iter()
        .find(|m| m.role == "tool")
        .expect("应有工具结果消息");
    assert_eq!(tool_msg.text_content(), "main");
    let ui = tool_msg.ui_data.as_ref().expect("uiData 应落库");
    assert_eq!(ui["selected"], json!(["main"]));
    assert_eq!(ui["autoResponse"], json!(true));
    assert!(outcome
        .messages
        .iter()
        .any(|m| m.role == "assistant" && m.text_content() == "Deploying main now."));

    assert_eq!(outcome.auto_respond_usage_records.len(), 1);
    let (kind, total_tokens, estimated) = &outcome.auto_respond_usage_records[0];
    assert_eq!(kind, "auto_respond");
    assert_eq!(*total_tokens, 110);
    assert!(!*estimated);
}

/// 默认关：交互照常弹给用户，不产生任何裁决调用 / 裁决用量
#[tokio::test]
async fn auto_respond_default_off_shows_interaction_and_skips_adjudication() {
    let outcome = run_auto_respond_scenario(
        false,
        vec![
            user_choice_tool_call_message(),
            assistant_text("am-round-2", "Done via user answer."),
        ],
        json!({ "__kind": "value", "value": "dev" }),
    )
    .await;

    assert_eq!(outcome.interaction_requests, 1, "默认关必须走人工交互");
    assert_eq!(outcome.requests.len(), 2, "关闭时不得多出裁决调用");
    let tool_msg = outcome
        .messages
        .iter()
        .find(|m| m.role == "tool")
        .expect("应有工具结果消息");
    assert_eq!(tool_msg.text_content(), "dev");
    assert!(tool_msg.ui_data.is_none(), "用户回执未带 uiData");
    assert!(outcome.auto_respond_usage_records.is_empty());
}
