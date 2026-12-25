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
        // `interaction_response = null` = 模拟「没人点弹窗」（倒计时到点自动结算的用例）
        if event_name == "agent:user-interaction-request"
            && !self.interaction_response.is_null()
        {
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
        auto_continue: Default::default(),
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
    /// `agent:user-interaction-auto-answered` 事件数（倒计时到点自动结算并广播）
    auto_answered: usize,
    /// `agent:user-interaction-request` 里的倒计时毫秒数（未启用自动回应时为 None）
    auto_respond_in_ms: Option<u64>,
    /// `kind = auto_respond` 的用量流水（`kind`, `total_tokens`, `estimated`）
    auto_respond_usage_records: Vec<(String, i64, bool)>,
}

/// 会话级自动继续配置（测试夹具）：开 / 默认 30 / 默认提示词
fn ac_on() -> crate::agent::types::AutoContinuePrefs {
    crate::agent::types::AutoContinuePrefs {
        enabled: true,
        max_rounds: crate::agent::auto_continue::DEFAULT_AUTO_CONTINUE_MAX_ROUNDS,
        stop_prompt: String::new(),
    }
}

fn ac_on_with_max_rounds(max_rounds: i64) -> crate::agent::types::AutoContinuePrefs {
    crate::agent::types::AutoContinuePrefs {
        max_rounds,
        ..ac_on()
    }
}

/// `settings`：写入全局 `app_settings` 的额外键；`auto_continue`：会话级自动继续配置。
async fn run_auto_respond_scenario(
    settings: Value,
    auto_continue: crate::agent::types::AutoContinuePrefs,
    script: Vec<Message>,
    sink_reply: Value,
) -> E2eOutcome {
    let dir = std::env::temp_dir().join(format!(
        "virlen_auto_respond_{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(crate::host::CliHost::new(vec![], dir.clone()));
    let db = crate::session_db::open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .expect("建库");
    if let Some(map) = settings.as_object() {
        let mut entries = serde_json::Map::new();
        for (k, v) in map {
            entries.insert(k.clone(), v.clone());
        }
        db.settings.upsert(entries).await.unwrap();
    }
    // session_id 必须每个用例唯一：`storm_breaker` 的工具调用史是**全局**按 session_id 存的，
    // 并行用例撞名会把另一个用例的同参数调用判成死循环风暴。
    let session_id = format!("s_auto_{}", uuid::Uuid::new_v4());
    let mut session = e2e_session(&session_id);
    session.auto_continue = auto_continue;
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
        session_id: session_id.clone(),
        security: Some(NativeToolSecurity {
            workspace: dir.to_string_lossy().to_string(),
            sandbox_mode: "on".into(),
            ..Default::default()
        }),
        trace_id: None,
        retry_from_stop_point: false,
    };
    engine
        .send_message(options)
        .await
        .expect("带 user_choice 的一轮对话应能跑完");

    let messages = db.repo.get_messages(&session_id).await.unwrap();
    let requests = provider.requests.lock().unwrap().clone();
    let (interaction_requests, auto_answered, auto_respond_in_ms) = {
        let events = sink.events.lock().unwrap();
        (
            events
                .iter()
                .filter(|(name, _)| name == "agent:user-interaction-request")
                .count(),
            events
                .iter()
                .filter(|(name, _)| name == "agent:user-interaction-auto-answered")
                .count(),
            events
                .iter()
                .find(|(name, _)| name == "agent:user-interaction-request")
                .and_then(|(_, p)| p.get("autoRespondInMs"))
                .and_then(Value::as_u64),
        )
    };
    let page = db
        .repo
        .usage_records(&crate::session_db::UsageQuery {
            kind: Some("auto_respond".into()),
            session_id: Some(session_id.clone()),
            ..Default::default()
        })
        .await
        .unwrap();

    E2eOutcome {
        requests,
        messages,
        interaction_requests,
        auto_answered,
        auto_respond_in_ms,
        auto_respond_usage_records: page
            .records
            .into_iter()
            .map(|r| (r.kind, r.total_tokens, r.estimated))
            .collect(),
    }
}

/// 开：弹窗照常弹（带倒计时），裁决并行跑，倒计时到点自动结算（选项 + uiData 标记 + 用量账本）
#[tokio::test]
async fn auto_respond_answers_user_choice_after_countdown_and_records_usage() {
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
        // 1 秒倒计时（最小可配值）：测试不必等默认 10 秒
        json!({ "autoRespondEnabled": true, "autoRespondTimeoutSeconds": 1 }),
        Default::default(),
        vec![
            user_choice_tool_call_message(),
            adjudicator_reply,
            assistant_text("am-round-2", "Deploying main now."),
        ],
        // 没人点弹窗（模拟等待者）
        json!(null),
    )
    .await;

    assert_eq!(outcome.interaction_requests, 1, "人工弹窗照常发出（用户随时可自己答）");
    assert_eq!(outcome.auto_respond_in_ms, Some(1000), "弹窗带倒计时秒数");
    assert_eq!(outcome.auto_answered, 1, "倒计时到点自动结算并广播");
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
        json!({}),
        Default::default(),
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

/// 联动：只开该会话的「自动继续」→ AI 自动回应同样生效（提问代答、不弹人工交互）
///
/// 脚本多一条：主对话停下后自动继续裁决器会读一次（`done` → 不再注入「继续」）。
#[tokio::test]
async fn auto_continue_switch_enables_auto_respond() {
    let outcome = run_auto_respond_scenario(
        json!({ "autoRespondTimeoutSeconds": 1 }),
        ac_on(),
        vec![
            user_choice_tool_call_message(),
            assistant_text("adj-1", r#"{"abstain": false, "selected": ["main"]}"#),
            assistant_text("am-round-2", "Deploying main now."),
            assistant_text(
                "ac-1",
                r#"{"action":"done","progress":"task_complete","reason":"done"}"#,
            ),
        ],
        json!(null),
    )
    .await;

    assert_eq!(
        outcome.interaction_requests, 1,
        "只开自动继续时也有人工弹窗（带倒计时）"
    );
    assert_eq!(outcome.auto_answered, 1, "倒计时到点自动结算（整包联动）");
    // 主对话 2 轮 + 自动回应裁决 1 次 + 停止点自动继续裁决 1 次
    assert_eq!(outcome.requests.len(), 4);
    assert_eq!(outcome.requests[1].tool_choice, "none", "第二次请求是自动回应裁决");
    let tool_msg = outcome
        .messages
        .iter()
        .find(|m| m.role == "tool")
        .expect("应有工具结果消息");
    assert_eq!(tool_msg.text_content(), "main");
    let ui = tool_msg.ui_data.as_ref().expect("uiData 应落库");
    assert_eq!(ui["selected"], json!(["main"]));
    assert_eq!(ui["autoResponse"], json!(true));
    assert_eq!(outcome.auto_respond_usage_records.len(), 1);
}

// ==================== 自动继续：引擎端到端 ====================

fn usage_of(total: i64) -> crate::agent::types::TokenUsage {
    crate::agent::types::TokenUsage {
        prompt_tokens: total,
        completion_tokens: 0,
        total_tokens: total,
        cached_tokens: None,
        cache_write_tokens: None,
    }
}

struct AutoContinueOutcome {
    requests: Vec<crate::agent::types::ChatRequest>,
    messages: Vec<Message>,
    /// 引擎 emit 的 agent 事件：`(type, data)`
    events: Vec<(String, Value)>,
    usage_kinds: Vec<String>,
    result: Result<(), String>,
}

impl AutoContinueOutcome {
    fn count(&self, type_: &str) -> usize {
        self.events.iter().filter(|(t, _)| t == type_).count()
    }
    fn statuses(&self) -> Vec<String> {
        self.events
            .iter()
            .filter(|(t, _)| t == "auto_continue")
            .map(|(_, d)| d["status"].as_str().unwrap_or("").to_string())
            .collect()
    }
}

async fn run_auto_continue_scenario(
    settings: Value,
    auto_continue: crate::agent::types::AutoContinuePrefs,
    script: Vec<Message>,
    initial_messages: Vec<Message>,
) -> AutoContinueOutcome {
    let dir = std::env::temp_dir().join(format!(
        "virlen_auto_continue_{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(crate::host::CliHost::new(vec![], dir.clone()));
    let db = crate::session_db::open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .expect("建库");
    if let Some(map) = settings.as_object() {
        let mut entries = serde_json::Map::new();
        for (k, v) in map {
            entries.insert(k.clone(), v.clone());
        }
        db.settings.upsert(entries).await.unwrap();
    }
    let session_id = "s_auto_continue";
    let mut session = e2e_session(session_id);
    session.auto_continue = auto_continue;
    db.repo.upsert_session(&session).await.unwrap();

    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), json!({})));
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
        messages: initial_messages,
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
        retry_from_stop_point: false,
    };
    let result = engine.send_message(options).await;
    let messages = db.repo.get_messages(session_id).await.unwrap();
    let requests = provider.requests.lock().unwrap().clone();
    let events: Vec<(String, Value)> = sink
        .events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "event")
        .map(|(_, v)| {
            (
                v["type"].as_str().unwrap_or("").to_string(),
                v["data"].clone(),
            )
        })
        .collect();
    let page = db
        .repo
        .usage_records(&crate::session_db::UsageQuery {
            session_id: Some(session_id.to_string()),
            limit: Some(200),
            ..Default::default()
        })
        .await
        .unwrap();
    AutoContinueOutcome {
        requests,
        messages,
        events,
        usage_kinds: page.records.into_iter().map(|r| r.kind).collect(),
        result,
    }
}

fn user_with_usage(text: &str, total: i64) -> Message {
    Message {
        id: format!("u-{}", uuid::Uuid::new_v4()),
        role: "user".into(),
        content: json!(text),
        usage: Some(usage_of(total)),
        timestamp: crate::telemetry::now_ms(),
        ..Default::default()
    }
}

fn verdict(text: &str) -> Message {
    let mut m = assistant_text(&format!("adj-{}", uuid::Uuid::new_v4()), text);
    m.usage = Some(usage_of(40));
    m
}

/// 开：入参就带着 150k 占用（过触发线 100k，但未超硬阈值 250k）→ 第一轮**不压缩**（执行循环中
/// 不按触发线压）→ 主对话 → 停止点裁决 continue → 到触发线 → prune 压缩 → 写「继续」
/// → 第二轮最终回复 → done；`stream_end` 整条链只发一次
#[tokio::test]
async fn auto_continue_continues_compresses_and_stops_on_done() {
    let outcome = run_auto_continue_scenario(
        json!({ "contextWindowTokens": 100_000 }),
        ac_on(),
        vec![
            // ① 第一轮主对话（最终回复）
            assistant_text("r1", "第一部分完成"),
            // ② 停止点裁决：占用 150k ≥ 触发线 100k → prune 压缩 → 写「继续」
            verdict(r#"{"action":"continue","progress":"mid_task","compressMode":"prune","reason":"还在中途"}"#),
            // ③ 第二轮主对话
            assistant_text("r2", "全部完成"),
            // ④ 停止点裁决：压过之后占用已降，不再压缩；任务完成
            verdict(r#"{"action":"done","progress":"task_complete"}"#),
        ],
        vec![
            user_with_usage("请把三个文件都改完", 150_000),
            assistant_text("a0", "好的，开始处理"),
        ],
    )
    .await;

    outcome.result.as_ref().expect("自动继续场景应能跑完");
    assert_eq!(
        outcome.requests.len(),
        4,
        "两轮主对话 + 两次停止点裁决（执行循环中不再有边界裁决）"
    );
    assert_eq!(outcome.count("auto_continue"), 2);
    assert_eq!(outcome.count("context_compressed"), 1);
    assert_eq!(outcome.count("user_message_created"), 1);
    assert_eq!(outcome.count("stream_end"), 1, "整条链只发一次 stream_end");
    assert_eq!(outcome.statuses(), vec!["continue", "done"]);

    let summary = outcome
        .messages
        .iter()
        .find(|m| m.role == "summary")
        .expect("应有一条压缩摘要");
    assert_eq!(
        summary.ui_data.as_ref().unwrap()["compressMode"],
        json!("prune")
    );
    let cont = outcome
        .messages
        .iter()
        .find(|m| m.role == "user" && m.ui_data.as_ref().is_some_and(|u| u["autoContinue"] == json!(true)))
        .expect("应写入一条自动继续的「继续」消息");
    assert_eq!(cont.content, json!("继续"));
    assert_eq!(cont.ui_data.as_ref().unwrap()["round"], json!(1));

    // 裁决调用进了用量账本（kind = auto_continue）
    assert_eq!(
        outcome
            .usage_kinds
            .iter()
            .filter(|k| *k == "auto_continue")
            .count(),
        2
    );
}

/// 60% 强制规则：停止点裁决 raw 但干跑估算 ≥ 窗口 60% → 实际压缩改成 ai（模型收到摘要请求、记账 kind=compress）
#[tokio::test]
async fn auto_continue_forces_ai_when_estimate_is_at_least_60_percent() {
    let big_body = "a".repeat(50_000); // ASCII → ~12500 tokens；窗口 20k 的 60% = 12000
    let outcome = run_auto_continue_scenario(
        json!({ "contextWindowTokens": 20_000 }),
        ac_on(),
        vec![
            // ① 第一轮主对话
            assistant_text("r1", "阶段一完成"),
            // ② 停止点裁决：raw，但干跑估算 ≥ 60% 窗口 → 强制改走 ai 摘要
            verdict(r#"{"action":"continue","progress":"stage_complete","compressMode":"raw"}"#),
            // ③ ai 摘要请求的响应（compress::compress 会调一次 provider.chat）
            assistant_text("sum", "这是摘要"),
            // ④ 第二轮主对话
            assistant_text("r2", "全部完成"),
            // ⑤ 停止点裁决：压过之后占用已降，不再压缩
            verdict(r#"{"action":"done","progress":"task_complete"}"#),
        ],
        vec![
            user_with_usage("请处理这段长文", 25_000),
            assistant_text("big", &big_body),
        ],
    )
    .await;

    outcome.result.as_ref().expect("强制摘要压缩场景应能跑完");
    assert_eq!(
        outcome.requests.len(),
        5,
        "两轮主对话 + 停止点裁决 + 摘要请求 + 停止点裁决"
    );
    let compressed = outcome
        .events
        .iter()
        .find(|(t, _)| t == "context_compressed")
        .expect("应发出 context_compressed");
    assert_eq!(compressed.1["mode"], json!("ai"), "60% 规则必须把 raw 强制改为 ai");
    let summary = outcome
        .messages
        .iter()
        .find(|m| m.role == "summary")
        .expect("应有摘要消息");
    assert_eq!(
        summary.ui_data.as_ref().unwrap()["compressMode"],
        json!("ai")
    );
    assert!(
        outcome.usage_kinds.iter().any(|k| k == "compress"),
        "ai 摘要调用应记入账本 kind=compress: {:?}",
        outcome.usage_kinds
    );
}

/// 默认关：不做任何裁决、不写「继续」、行为与现状一致
#[tokio::test]
async fn auto_continue_default_off_is_a_no_op() {
    let outcome = run_auto_continue_scenario(
        json!({}),
        Default::default(),
        vec![assistant_text("r1", "完成")],
        vec![user_with_usage("你好", 1_000)],
    )
    .await;
    outcome.result.as_ref().expect("默认关应正常跑完");
    assert_eq!(outcome.requests.len(), 1, "关闭时不得多出裁决调用");
    assert_eq!(outcome.count("auto_continue"), 0);
    assert_eq!(outcome.count("user_message_created"), 0);
    assert!(!outcome.messages.iter().any(|m| m.role == "summary"));
    assert_eq!(outcome.count("stream_end"), 1);
}

/// 裁决输出不合契约 → 停止（不注入「继续」），不发错误
#[tokio::test]
async fn auto_continue_invalid_verdict_stops_without_continue() {
    let outcome = run_auto_continue_scenario(
        json!({ "contextWindowTokens": 100_000 }),
        ac_on(),
        vec![
            assistant_text("r1", "完成"),
            assistant_text("adj", "not json at all"),
        ],
        vec![user_with_usage("任务", 1_000)],
    )
    .await;
    outcome.result.as_ref().expect("裁决非法不是硬错误");
    assert_eq!(outcome.requests.len(), 2);
    assert_eq!(outcome.statuses(), vec!["invalid"]);
    assert_eq!(outcome.count("user_message_created"), 0);
    assert!(!outcome
        .messages
        .iter()
        .any(|m| m.role == "user" && m.content == json!("继续")));
    assert_eq!(outcome.count("stream_end"), 1);
}

/// 上限：`maxRounds = 1`（会话级）→ 写一次「继续」、再跑一轮后以 max_reached 停止（不算错误）
#[tokio::test]
async fn auto_continue_stops_at_max_rounds() {
    let outcome = run_auto_continue_scenario(
        json!({ "contextWindowTokens": 100_000 }),
        ac_on_with_max_rounds(1),
        vec![
            assistant_text("r1", "第一部分"),
            verdict(r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#),
            assistant_text("r2", "第二部分"),
        ],
        vec![user_with_usage("任务", 1_000)],
    )
    .await;
    outcome.result.as_ref().expect("到上限不是错误");
    assert_eq!(outcome.requests.len(), 3, "两轮主对话 + 一次裁决（到上限不再裁决）");
    assert_eq!(outcome.statuses(), vec!["continue", "max_reached"]);
    assert_eq!(outcome.count("user_message_created"), 1);
    assert_eq!(outcome.count("stream_end"), 1);
}

/// 轮次边界压缩：只在上下文**超硬阈值**（本会被 `execute_llm_round` 报错终止本轮）时
/// 在工具轮之间压缩（只消费 compressMode）
#[tokio::test]
async fn auto_continue_round_boundary_compresses() {
    let dir = std::env::temp_dir().join(format!(
        "virlen_auto_continue_boundary_{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(crate::host::CliHost::new(vec![], dir.clone()));
    let db = crate::session_db::open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .expect("建库");
    let mut entries = serde_json::Map::new();
    entries.insert("contextWindowTokens".to_string(), json!(100_000));
    entries.insert("contextThresholdPercent".to_string(), json!(20));
    db.settings.upsert(entries).await.unwrap();
    let session_id = "s_boundary";
    let mut session = e2e_session(session_id);
    session.auto_continue = ac_on();
    db.repo.upsert_session(&session).await.unwrap();

    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), json!({})));
    let provider = Arc::new(ScriptedChatProvider::new(vec![verdict(
        r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#,
    )]));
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

    let messages = vec![
        user_with_usage("请完成任务", 150_000),
        assistant_text("a1", "中间回答"),
    ];
    db.repo.append_messages(session_id, &messages).await.unwrap();
    let limit = crate::agent::context_limit::ContextLimit::from_map(
        json!({ "contextWindowTokens": 100_000, "contextThresholdPercent": 20 })
            .as_object()
            .unwrap(),
    );
    let hook_provider = crate::hooks::ProviderFacts::default();
    let cancel = CancellationToken::new();
    let tool_defs: Vec<ToolDefinition> = Vec::new();
    let run = crate::agent::auto_continue::AutoContinueRun {
        session: &session,
        provider: provider.as_ref(),
        tool_defs: &tool_defs,
        session_id,
        cancel: &cancel,
        context_limit: limit,
        hook_provider: &hook_provider,
        provider_type: "openai",
        provider_config_id: "p1",
    };
    let compressed = engine
        .auto_continue_round_boundary(&run, &messages, 0, None)
        .await
        .expect("轮次边界压缩不应报错");
    assert!(compressed, "占用 150k > 硬阈值 20k → 应压缩");

    let stored = db.repo.get_messages(session_id).await.unwrap();
    let summary = stored
        .iter()
        .find(|m| m.role == "summary")
        .expect("应写入摘要消息");
    assert_eq!(
        summary.ui_data.as_ref().unwrap()["compressMode"],
        json!("prune")
    );
    assert_eq!(provider.requests.lock().unwrap().len(), 1, "只调了一次裁决");
    let events = sink.events.lock().unwrap();
    assert!(
        events
            .iter()
            .any(|(_, v)| v["type"] == json!("context_compressed")),
        "应发出 context_compressed"
    );
}

/// 60% 强制规则在压缩执行里生效（不依赖引擎循环）：估算 ≥ 60% 窗口 → 实际 mode 变 ai
#[test]
fn force_summary_rule_matches_estimate() {
    use crate::agent::auto_continue::enforce_force_summary;
    let session = e2e_session("s_force");
    let msgs = vec![
        Message {
            role: "user".into(),
            content: json!("请处理这段长文"),
            ..Default::default()
        },
        Message {
            role: "assistant".into(),
            content: json!("a".repeat(50_000)),
            ..Default::default()
        },
    ];
    let post = crate::agent::compress::estimate_post_compress_tokens(
        crate::agent::compress::CompressMode::Raw,
        &session,
        &msgs,
        &[],
    )
    .unwrap();
    assert!(post >= 12_000, "估算应 ≥ 20k 窗口的 60%：{post}");
    assert_eq!(
        enforce_force_summary(crate::agent::compress::CompressMode::Raw, post, 20_000),
        crate::agent::compress::CompressMode::Ai
    );
}

// ==================== 自动继续：回归 / 边界场景 ====================

/// 取出引擎发出的 agent 事件：`(type, data)`
fn agent_events(sink: &AutoRespondSink) -> Vec<(String, Value)> {
    sink.events
        .lock()
        .unwrap()
        .iter()
        .filter(|(name, _)| name == "event")
        .map(|(_, v)| {
            (
                v["type"].as_str().unwrap_or("").to_string(),
                v["data"].clone(),
            )
        })
        .collect()
}

fn e2e_send_options(
    session: &Session,
    session_id: &str,
    dir: &std::path::Path,
    messages: Vec<Message>,
) -> SendMessageOptions {
    SendMessageOptions {
        session: session.clone(),
        messages,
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
        retry_from_stop_point: false,
    }
}

/// 共享 `Arc<dyn Provider>` 的 Factory（自定义测试 Provider 用）
struct SharedProviderFactory {
    provider: Arc<dyn Provider>,
}

struct SharedProviderProxy(Arc<dyn Provider>);

#[async_trait::async_trait]
impl Provider for SharedProviderProxy {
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

impl ProviderFactory for SharedProviderFactory {
    fn create(&self, _conn: &crate::agent::types::ProviderConnection) -> Box<dyn Provider> {
        Box::new(SharedProviderProxy(self.provider.clone()))
    }
}

/// 连续无工具调用保护：纯文本最终回复连续两次「继续」都没用工具 → 第 3 个停止点以 no_progress 停
#[tokio::test]
async fn auto_continue_stops_no_progress_after_two_idle_continues() {
    let outcome = run_auto_continue_scenario(
        json!({ "contextWindowTokens": 100_000 }),
        ac_on(),
        vec![
            assistant_text("r1", "第一段"),
            verdict(r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#),
            assistant_text("r2", "第二段"),
            verdict(r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#),
            assistant_text("r3", "第三段"),
        ],
        vec![user_with_usage("任务", 1_000)],
    )
    .await;
    outcome.result.as_ref().expect("no_progress 停止不是错误");
    assert_eq!(
        outcome.requests.len(),
        5,
        "三轮主对话 + 两次裁决（第三次停止点直接 no_progress，不再裁决）"
    );
    assert_eq!(
        outcome.statuses(),
        vec!["continue", "continue", "no_progress"]
    );
    assert_eq!(outcome.count("user_message_created"), 2, "只写两次「继续」");
    assert_eq!(outcome.count("stream_end"), 1);
    let rounds: Vec<i64> = outcome
        .events
        .iter()
        .filter(|(t, _)| t == "auto_continue")
        .map(|(_, d)| d["round"].as_i64().unwrap_or(-1))
        .collect();
    assert_eq!(
        rounds,
        vec![1, 2, 2],
        "裁决事件 round 1 基（第 1、2 次裁决）；no_progress 记已继续 2 轮"
    );
}

/// 调过工具的继续轮次不算空转：每轮「工具调用 → 最终答复」可以连续续到 done（> 2 次）
#[tokio::test]
async fn auto_continue_tool_rounds_do_not_count_as_idle() {
    let tool_call = |id: &str, name: &str| Message {
        id: id.into(),
        role: "assistant".into(),
        content: json!(""),
        tool_calls: Some(vec![crate::agent::types::ToolUseContent {
            type_: "tool_use".into(),
            id: format!("tc-{}", uuid::Uuid::new_v4()),
            name: name.into(),
            input: json!({}),
        }]),
        timestamp: crate::telemetry::now_ms(),
        ..Default::default()
    };
    let outcome = run_auto_continue_scenario(
        json!({ "contextWindowTokens": 100_000 }),
        ac_on(),
        vec![
            tool_call("a1", "get_current_time"),
            assistant_text("r1", "阶段一完成"),
            verdict(r#"{"action":"continue","progress":"stage_complete","compressMode":"prune"}"#),
            tool_call("a2", "list_skills"),
            assistant_text("r2", "阶段二完成"),
            verdict(r#"{"action":"continue","progress":"stage_complete","compressMode":"prune"}"#),
            tool_call("a3", "list_knowledge_bases"),
            assistant_text("r3", "阶段三完成"),
            verdict(r#"{"action":"done","progress":"task_complete"}"#),
        ],
        vec![user_with_usage("把三个阶段都做完", 1_000)],
    )
    .await;
    outcome.result.as_ref().expect("工具轮次的继续不应报错");
    assert_eq!(
        outcome.statuses(),
        vec!["continue", "continue", "done"],
        "用过工具的继续轮次不得计入 no_tool_streak（否则默认上限 10 实际只能续 2 次）"
    );
    assert_eq!(outcome.count("user_message_created"), 2);
    assert_eq!(
        outcome.requests.len(),
        9,
        "每轮 2 次主对话 + 1 次裁决：3×(2+1)"
    );
}

/// 「压了也白压」闸：停止点压缩后仍 ≥ 触发线 → 占用未涨到 2× 时不再压
/// （与 TS auto-compress 的 no_gain 同口径）
#[tokio::test]
async fn auto_continue_skips_compression_when_last_compressed_still_over_trigger() {
    let long_reply = "a".repeat(8_000); // ~2000 tokens：prune 保留正文 → 压缩后仍 ≥ 触发线（20k×5%=1k）
    // 第一轮带一次工具调用（used_tools=true）—— 否则三次无工具继续会先撞到 no_progress 保护
    let tool_call = |id: &str, name: &str| Message {
        id: id.into(),
        role: "assistant".into(),
        content: json!(""),
        tool_calls: Some(vec![crate::agent::types::ToolUseContent {
            type_: "tool_use".into(),
            id: format!("tc-{}", uuid::Uuid::new_v4()),
            name: name.into(),
            input: json!({}),
        }]),
        timestamp: crate::telemetry::now_ms(),
        ..Default::default()
    };
    let outcome = run_auto_continue_scenario(
        json!({
            "contextWindowTokens": 20_000,
            "contextAutoCompressThreshold": 5
        }),
        ac_on(),
        vec![
            // ① 第一轮主对话（先调工具再用工具轮次计数）
            tool_call("a1", "get_current_time"),
            assistant_text("r1", "阶段一完成"),
            // ② 第一次停止点：裁决 prune → 压出仍 ≥ 触发线的 summary
            verdict(r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#),
            // ③ 第二轮主对话
            assistant_text("r2", "阶段二完成"),
            // ④ 第二次停止点：占用仍 ≥ 触发线但被 no_gain 闸拦下 → 直接继续（不压）
            verdict(r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#),
            // ⑤ 第三轮主对话
            assistant_text("r3", "全部完成"),
            // ⑥ 第三次停止点裁决
            verdict(r#"{"action":"done","progress":"task_complete"}"#),
        ],
        vec![
            user_with_usage("请处理这段长文", 25_000),
            assistant_text("a0", &long_reply),
        ],
    )
    .await;
    outcome.result.as_ref().expect("no_gain 只跳过压缩，不报错");
    assert_eq!(
        outcome.count("context_compressed"),
        1,
        "只压一次（后续被 no_gain 闸拦下）"
    );
    assert_eq!(
        outcome.requests.len(),
        7,
        "工具轮 + 三轮主对话 + 三次停止点裁决（执行循环中不按触发线压）"
    );
    assert_eq!(outcome.statuses(), vec!["continue", "continue", "done"]);
}

/// 压缩后仍超硬阈值 → Err（不发下一轮、不写「继续」）
#[tokio::test]
async fn auto_continue_errors_when_post_compress_still_over_hard_threshold() {
    // 窗口 100k×20% = 硬阈值 20k；80k ASCII 正文 ≈ 20k tokens，prune 保留正文 → 压缩后仍 > 20k
    // 且预计压缩后 < 窗口 60%（60k）→ 不被强制改 ai，走 prune 后撞硬阈值
    let huge = "a".repeat(80_000);
    let outcome = run_auto_continue_scenario(
        json!({
            "contextWindowTokens": 100_000,
            "contextThresholdPercent": 20
        }),
        ac_on(),
        vec![
            verdict(r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#),
        ],
        vec![
            user_with_usage("请处理这段长文", 25_000),
            assistant_text("a0", &huge),
        ],
    )
    .await;
    let err = outcome.result.as_ref().expect_err("压缩后仍超硬阈值必须报错");
    assert!(err.contains("仍超过阈值"), "{err}");
    assert_eq!(outcome.requests.len(), 1, "只有一次边界裁决，没有主对话请求");
    assert_eq!(outcome.count("context_compressed"), 1, "压缩本身已落库并广播");
    assert_eq!(outcome.count("user_message_created"), 0, "不得写「继续」");
    assert_eq!(outcome.count("stream_end"), 0, "错误收场不发 stream_end");
    assert!(
        !outcome.messages.iter().any(|m| m.content == json!("继续")),
        "库里不得出现「继续」"
    );
}

/// 上下文超过硬阈值（自动继续开启）→ 不报错终止：强制自动压缩再继续本轮（跳过 no_gain 闸）
#[tokio::test]
async fn auto_continue_compresses_when_over_hard_threshold_and_continues() {
    // 窗口 100k × 20% = 硬阈值 20k；触发线 = min(100% × 100k, 20k) = 20k。
    // 上一条压缩产物 contextTokens = 20k（≥ 触发线）而当前占用 25k（< 2× 20k）→ no_gain 闸
    // 会拦下停止点压缩；但 25k > 硬阈值 20k → 轮次边界必须强制压缩再继续（否则 execute_llm_round 报错）。
    let prior_summary = Message {
        id: "sum-prev".into(),
        role: "summary".into(),
        content: json!("上次摘要"),
        ui_data: Some(json!({ "compressMode": "prune", "contextTokens": 20_000 })),
        ..Default::default()
    };
    let outcome = run_auto_continue_scenario(
        json!({
            "contextWindowTokens": 100_000,
            "contextThresholdPercent": 20
        }),
        ac_on(),
        vec![
            // ① 超硬阈值 → 裁决 → prune 压缩
            verdict(r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#),
            // ② 压缩后本轮主对话照常发出
            assistant_text("r1", "处理完成"),
            // ③ 停止点裁决
            verdict(r#"{"action":"done","progress":"task_complete"}"#),
        ],
        vec![
            prior_summary,
            user_with_usage("继续处理", 25_000),
            assistant_text("a0", &"a".repeat(4_000)),
        ],
    )
    .await;
    outcome
        .result
        .as_ref()
        .expect("超硬阈值应自动压缩再继续，不报错终止");
    assert_eq!(outcome.requests.len(), 3, "超硬阈值边界裁决 + 主对话 + 停止点裁决");
    assert_eq!(outcome.count("context_compressed"), 1);
    assert_eq!(outcome.statuses(), vec!["continue", "done"]);
    assert_eq!(outcome.count("stream_end"), 1);
    let summary = outcome
        .messages
        .iter()
        .rfind(|m| m.role == "summary")
        .expect("应有压缩摘要");
    assert_eq!(
        summary.ui_data.as_ref().unwrap()["compressMode"],
        json!("prune")
    );
}

/// 超硬阈值 + 裁决失败 → 回退设置里的默认压缩方式（contextCompressMode）强行压完再继续
#[tokio::test]
async fn auto_continue_hard_threshold_falls_back_to_default_compress_mode() {
    let prior_summary = Message {
        id: "sum-prev".into(),
        role: "summary".into(),
        content: json!("上次摘要"),
        ui_data: Some(json!({ "compressMode": "prune", "contextTokens": 20_000 })),
        ..Default::default()
    };
    let outcome = run_auto_continue_scenario(
        json!({
            "contextWindowTokens": 100_000,
            "contextThresholdPercent": 20,
            "contextCompressMode": "raw"
        }),
        ac_on(),
        vec![
            // ① 边界裁决非法（不是 JSON）→ 不猜方式，回退默认压缩方式 raw
            assistant_text("adj-bad", "not json at all"),
            // ② 主对话
            assistant_text("r1", "处理完成"),
            // ③ 停止点裁决
            verdict(r#"{"action":"done","progress":"task_complete"}"#),
        ],
        vec![
            prior_summary,
            user_with_usage("继续处理", 25_000),
            assistant_text("a0", &"a".repeat(4_000)),
        ],
    )
    .await;
    outcome
        .result
        .as_ref()
        .expect("裁决失败也必须回退默认方式压缩再继续");
    assert_eq!(outcome.requests.len(), 3, "边界裁决（非法）+ 主对话 + 停止点裁决");
    assert_eq!(outcome.count("context_compressed"), 1);
    let compressed = outcome
        .events
        .iter()
        .find(|(t, _)| t == "context_compressed")
        .expect("应发出 context_compressed");
    assert_eq!(compressed.1["mode"], json!("raw"), "回退设置里的默认压缩方式");
    assert_eq!(outcome.statuses(), vec!["invalid", "done"]);
}

/// 自动继续关闭时行为不变：超硬阈值仍然报错终止（不压缩、不发请求）
#[tokio::test]
async fn context_over_threshold_still_errors_when_auto_continue_off() {
    let outcome = run_auto_continue_scenario(
        json!({
            "contextWindowTokens": 100_000,
            "contextThresholdPercent": 20
        }),
        Default::default(),
        vec![],
        vec![user_with_usage("请处理", 25_000)],
    )
    .await;
    let err = outcome
        .result
        .as_ref()
        .expect_err("关闭自动继续时超硬阈值必须报错");
    assert!(err.contains("已终止本轮对话"), "{err}");
    assert!(err.contains("25k"), "{err}");
    assert_eq!(outcome.requests.len(), 0, "不得发起模型请求");
    assert_eq!(outcome.count("context_compressed"), 0);
}

/// 轮次边界不按触发线压缩（2026-12-23 用户定）：占用过触发线（150k ≥ 100k）但未超硬阈值
/// （250k）→ 执行循环中不裁决、不压缩，直接发本轮主对话；停止点裁决 done 后收尾
#[tokio::test]
async fn auto_continue_round_boundary_skips_compression_below_hard_threshold() {
    let outcome = run_auto_continue_scenario(
        json!({ "contextWindowTokens": 100_000 }),
        ac_on(),
        vec![
            // ① 直接是主对话（没有边界裁决）
            assistant_text("r1", "完成"),
            // ② 停止点裁决 done（不压）
            verdict(r#"{"action":"done","progress":"task_complete"}"#),
        ],
        vec![
            user_with_usage("任务", 150_000),
            assistant_text("a0", "开始处理"),
        ],
    )
    .await;
    outcome.result.as_ref().expect("未超硬阈值不应报错");
    assert_eq!(
        outcome.requests.len(),
        2,
        "主对话 + 停止点裁决（边界无裁决）"
    );
    assert_eq!(
        outcome.count("context_compressed"),
        0,
        "执行循环中不按触发线压缩"
    );
    assert_eq!(outcome.statuses(), vec!["done"]);
}

/// 轮次边界压缩「压了没降」→ 不再压第二次。
///
/// 回归（2026-12-25 真机）：实际 prompt 与 `contextTokens` 估算不符时（当时是遮罩把上一代
/// 摘要留在 prompt 里），每轮边界都超硬阈值 → 每轮都裁一次（裁决 + 摘要调用），新摘要再把
/// 上一代摘要包进去 → 上下文 670k → 687k → 704k → 722k。现在压完实测没降就直接报错停下。
#[tokio::test]
async fn auto_continue_round_boundary_stops_when_compression_does_not_reduce_occupancy() {
    let dir = std::env::temp_dir().join(format!(
        "virlen_auto_continue_boundary_nogain_{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(crate::host::CliHost::new(vec![], dir.clone()));
    let db = crate::session_db::open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .expect("建库");
    let mut entries = serde_json::Map::new();
    entries.insert("contextWindowTokens".to_string(), json!(100_000));
    entries.insert("contextThresholdPercent".to_string(), json!(20));
    db.settings.upsert(entries).await.unwrap();
    let session_id = "s_boundary_nogain";
    let mut session = e2e_session(session_id);
    session.auto_continue = ac_on();
    db.repo.upsert_session(&session).await.unwrap();

    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), json!({})));
    let provider = Arc::new(ScriptedChatProvider::new(vec![verdict(
        r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#,
    )]));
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

    let messages = vec![
        user_with_usage("请完成任务", 150_000),
        assistant_text("a1", "中间回答"),
    ];
    db.repo.append_messages(session_id, &messages).await.unwrap();
    let limit = crate::agent::context_limit::ContextLimit::from_map(
        json!({ "contextWindowTokens": 100_000, "contextThresholdPercent": 20 })
            .as_object()
            .unwrap(),
    );
    let hook_provider = crate::hooks::ProviderFacts::default();
    let cancel = CancellationToken::new();
    let tool_defs: Vec<ToolDefinition> = Vec::new();
    let run = crate::agent::auto_continue::AutoContinueRun {
        session: &session,
        provider: provider.as_ref(),
        tool_defs: &tool_defs,
        session_id,
        cancel: &cancel,
        context_limit: limit,
        hook_provider: &hook_provider,
        provider_type: "openai",
        provider_config_id: "p1",
    };

    // ① 第一次边界：压前 150k → 正常压（prune）
    let compressed = engine
        .auto_continue_round_boundary(&run, &messages, 0, None)
        .await
        .expect("第一次边界压缩不应报错");
    assert!(compressed, "占用 150k > 硬阈值 20k → 应压缩");
    assert_eq!(provider.requests.lock().unwrap().len(), 1, "只调一次裁决");

    // ② 第二次边界：上一轮压前是 150k、这一轮实测仍 150k（没降）→ 直接报错停下，
    //    不再裁决、不再压（否则每轮白烧一次钱 + 新摘要把上一代摘要再包进去）
    let err = engine
        .auto_continue_round_boundary(&run, &messages, 0, Some(150_000))
        .await
        .expect_err("压了没降必须报错停下，而不是再压第二次");
    assert!(err.contains("压缩未生效"), "{err}");
    assert!(err.contains("已停止自动继续"), "{err}");
    assert_eq!(
        provider.requests.lock().unwrap().len(),
        1,
        "第二次边界应在裁决之前就被闸住"
    );
    let summaries = db
        .repo
        .get_messages(session_id)
        .await
        .unwrap()
        .into_iter()
        .filter(|m| m.role == "summary")
        .count();
    assert_eq!(summaries, 1, "只该写一条摘要（没有第二次压缩）");
}

/// 第一次主对话返回后立刻把会话的自动继续开关写进会话行（模拟会话中途在 UI 打开开关）
struct ToggleSwitchAfterFirstReplyProvider {
    requests: std::sync::Mutex<Vec<crate::agent::types::ChatRequest>>,
    script: std::sync::Mutex<std::collections::VecDeque<Message>>,
    repo: Arc<dyn crate::session_db::SessionRepo>,
    session_id: String,
}

#[async_trait::async_trait]
impl Provider for ToggleSwitchAfterFirstReplyProvider {
    async fn chat(
        &self,
        request: &crate::agent::types::ChatRequest,
        _cancel: &CancellationToken,
    ) -> Result<Message, String> {
        let first = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request.clone());
            requests.len() == 1
        };
        let out = self
            .script
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| "脚本已用尽：多出了一次模型调用".to_string())?;
        if first {
            // 会话级配置（会话隔离）：写回会话行 → 下一个停止点现读生效
            let mut session = self
                .repo
                .get_session(&self.session_id)
                .await
                .unwrap()
                .expect("测试会话应存在");
            session.auto_continue.enabled = true;
            self.repo.upsert_session(&session).await.unwrap();
        }
        Ok(out)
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

/// 运行中在 UI 开开关：下一个停止点现读会话行 → 立即生效（自动继续开跑）
#[tokio::test]
async fn auto_continue_switch_flipped_mid_run_takes_effect_at_next_stop_point() {
    let dir = std::env::temp_dir().join(format!(
        "virlen_auto_continue_toggle_{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(crate::host::CliHost::new(vec![], dir.clone()));
    let db = crate::session_db::open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .expect("建库");
    // 开局：会话级开关是关的（新会话默认关）
    {
        let mut entries = serde_json::Map::new();
        entries.insert("contextWindowTokens".to_string(), json!(100_000));
        db.settings.upsert(entries).await.unwrap();
    }
    let session_id = "s_toggle";
    let session = e2e_session(session_id);
    db.repo.upsert_session(&session).await.unwrap();

    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), json!({})));
    let provider = Arc::new(ToggleSwitchAfterFirstReplyProvider {
        requests: std::sync::Mutex::new(Vec::new()),
        script: std::sync::Mutex::new(
            vec![
                assistant_text("r1", "第一部分"),
                verdict(r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#),
                assistant_text("r2", "全部完成"),
                verdict(r#"{"action":"done","progress":"task_complete"}"#),
            ]
            .into(),
        ),
        repo: db.repo.clone(),
        session_id: session_id.to_string(),
    });
    let factory = Arc::new(SharedProviderFactory {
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
    let options = e2e_send_options(&session, session_id, &dir, vec![user_with_usage("任务", 1_000)]);
    engine
        .send_message(options)
        .await
        .expect("开关在停止点现读 → 应以继续收尾并跑完");

    assert_eq!(
        provider.requests.lock().unwrap().len(),
        4,
        "r1 + 停止点裁决 + r2 + 停止点裁决"
    );
    let events = agent_events(&sink);
    let statuses: Vec<String> = events
        .iter()
        .filter(|(t, _)| t == "auto_continue")
        .map(|(_, d)| d["status"].as_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(statuses, vec!["continue", "done"]);
    assert_eq!(
        events.iter().filter(|(t, _)| t == "user_message_created").count(),
        1
    );
}

/// 第二次调用（停止点裁决）挂起到取消令牌置位 —— 供取消 e2e
struct StallOnSecondCallProvider {
    requests: std::sync::Mutex<Vec<crate::agent::types::ChatRequest>>,
    calls: std::sync::atomic::AtomicUsize,
    started: tokio::sync::Notify,
}

#[async_trait::async_trait]
impl Provider for StallOnSecondCallProvider {
    async fn chat(
        &self,
        request: &crate::agent::types::ChatRequest,
        cancel: &CancellationToken,
    ) -> Result<Message, String> {
        self.requests.lock().unwrap().push(request.clone());
        let n = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if n == 0 {
            return Ok(assistant_text("r1", "第一部分"));
        }
        self.started.notify_one();
        cancel.cancelled().await;
        Err("cancelled".to_string())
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

/// 裁决途中取消 → 立即结束整条链：不写「继续」、不发裁决事件与 stream_end、并发闸释放
#[tokio::test]
async fn auto_continue_cancel_during_adjudication_stops_without_continue() {
    let dir = std::env::temp_dir().join(format!(
        "virlen_auto_continue_cancel_{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(crate::host::CliHost::new(vec![], dir.clone()));
    let db = crate::session_db::open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .expect("建库");
    {
        let mut entries = serde_json::Map::new();
        entries.insert("contextWindowTokens".to_string(), json!(100_000));
        db.settings.upsert(entries).await.unwrap();
    }
    let session_id = "s_cancel";
    let mut session = e2e_session(session_id);
    session.auto_continue = ac_on();
    db.repo.upsert_session(&session).await.unwrap();

    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), json!({})));
    let provider = Arc::new(StallOnSecondCallProvider {
        requests: std::sync::Mutex::new(Vec::new()),
        calls: std::sync::atomic::AtomicUsize::new(0),
        started: tokio::sync::Notify::new(),
    });
    let factory = Arc::new(SharedProviderFactory {
        provider: provider.clone(),
    });
    let engine = Arc::new(AgentEngine::with_deps(
        bridge.clone(),
        sink.clone(),
        db.repo.clone(),
        factory,
        host.clone(),
        db.settings.clone(),
        db.memory.clone(),
    ));
    let options = e2e_send_options(&session, session_id, &dir, vec![user_with_usage("任务", 1_000)]);
    let runner = engine.clone();
    let handle = tokio::spawn(async move { runner.send_message(options).await });
    provider.started.notified().await;
    engine.cancel(session_id);
    let result = handle.await.expect("任务不应 panic");
    result.expect("取消不是错误");

    assert_eq!(
        provider.requests.lock().unwrap().len(),
        2,
        "r1 + 被取消的裁决调用"
    );
    let messages = db.repo.get_messages(session_id).await.unwrap();
    assert!(
        !messages.iter().any(|m| m.content == json!("继续")),
        "取消后不得写「继续」"
    );
    let events = agent_events(&sink);
    assert_eq!(
        events.iter().filter(|(t, _)| t == "auto_continue").count(),
        0,
        "取消不发裁决事件"
    );
    assert_eq!(
        events.iter().filter(|(t, _)| t == "user_message_created").count(),
        0
    );
    assert_eq!(
        events.iter().filter(|(t, _)| t == "stream_end").count(),
        0,
        "取消不发 stream_end"
    );
    assert!(
        engine
            .acquire_run_slot(session_id, &CancellationToken::new())
            .is_ok(),
        "取消后并发闸必须已释放"
    );
    // 取消的会话**不记**停止点标记：设置改动后的自动续跑不得把它推着继续
    let retry_options = e2e_send_options(&session, session_id, &dir, Vec::new());
    assert!(
        !engine
            .retry_from_stop_point(retry_options)
            .await
            .unwrap(),
        "被取消的会话不得自动续跑"
    );
    assert_eq!(
        provider.requests.lock().unwrap().len(),
        2,
        "取消后重判必须是 no-op（不再发模型请求）"
    );
}

/// 会话隔离：每个会话各读自己的 `auto_continue`（同一库 / 同一引擎，开关互不影响）
#[tokio::test]
async fn auto_continue_is_isolated_per_session() {
    let dir = std::env::temp_dir().join(format!(
        "virlen_auto_continue_isolation_{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(crate::host::CliHost::new(vec![], dir.clone()));
    let db = crate::session_db::open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .expect("建库");
    {
        let mut entries = serde_json::Map::new();
        entries.insert("contextWindowTokens".to_string(), json!(100_000));
        db.settings.upsert(entries).await.unwrap();
    }
    let sid_a = format!("s_iso_a_{}", uuid::Uuid::new_v4());
    let sid_b = format!("s_iso_b_{}", uuid::Uuid::new_v4());
    let mut session_a = e2e_session(&sid_a);
    session_a.auto_continue = ac_on();
    db.repo.upsert_session(&session_a).await.unwrap();
    let session_b = e2e_session(&sid_b); // 默认关（关 / 30 / 默认提示词）
    db.repo.upsert_session(&session_b).await.unwrap();

    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), json!({})));
    let provider = Arc::new(ScriptedChatProvider::new(vec![
        // A（开着）：主对话 → 停止点裁决 continue → 「继续」→ 第二轮 → 停止点裁决 done
        assistant_text("a-r1", "A 第一部分"),
        verdict(r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#),
        assistant_text("a-r2", "A 全部完成"),
        verdict(r#"{"action":"done","progress":"task_complete"}"#),
        // B（关着）：只有一轮主对话，不得多出裁决
        assistant_text("b-r1", "B 完成"),
    ]));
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

    let options_a = e2e_send_options(&session_a, &sid_a, &dir, vec![user_with_usage("A 任务", 1_000)]);
    engine.send_message(options_a).await.expect("A 应跑完");
    assert_eq!(
        provider.requests.lock().unwrap().len(),
        4,
        "A 开着 → 两轮主对话 + 两次裁决"
    );
    let msgs_a = db.repo.get_messages(&sid_a).await.unwrap();
    assert!(msgs_a.iter().any(|m| m.content == json!("继续")), "A 应注入「继续」");
    assert!(msgs_a
        .iter()
        .any(|m| m.role == "assistant" && m.text_content() == "A 全部完成"));

    let options_b = e2e_send_options(&session_b, &sid_b, &dir, vec![user_with_usage("B 任务", 1_000)]);
    engine.send_message(options_b).await.expect("B 应跑完");
    assert_eq!(
        provider.requests.lock().unwrap().len(),
        5,
        "B 关着 → 只多 1 次主对话，不裁决"
    );
    let msgs_b = db.repo.get_messages(&sid_b).await.unwrap();
    assert!(
        !msgs_b.iter().any(|m| m.content == json!("继续")),
        "B 不得被 A 的开关影响（会话隔离）"
    );
    assert!(msgs_b
        .iter()
        .any(|m| m.role == "assistant" && m.text_content() == "B 完成"));
}

// ==================== 设置改动后的自动续跑（`retry_from_stop_point`）====================

/// 会话级配置改动后的自动续跑：上一轮停在停止点（裁决 done）→ 改该会话的自动继续配置 →
/// `retry_from_stop_point` 按**新配置**重判一次（判 continue 就注入「继续」接着跑）。
///
/// 回归背景（2026-12-23 用户报）：会话「用user-choice提问」停了一次后，用户在浮层里把结束条件
/// 提示词改成「回答了五个问题为止」—— 引擎只在停止点**现读**配置，而那个会话已经停了、
/// 没有下一个停止点，于是「设了却没继续」（会话行里的 `autoContinue.stopPrompt` 比那次裁决晚 89 秒）。
#[tokio::test]
async fn retry_from_stop_point_rejudges_after_settings_change() {
    let dir = std::env::temp_dir().join(format!(
        "virlen_retry_stop_point_{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(crate::host::CliHost::new(vec![], dir.clone()));
    let db = crate::session_db::open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .expect("建库");
    {
        let mut entries = serde_json::Map::new();
        entries.insert("contextWindowTokens".to_string(), json!(100_000));
        db.settings.upsert(entries).await.unwrap();
    }
    let session_id = format!("s_retry_{}", uuid::Uuid::new_v4());
    let mut session = e2e_session(&session_id);
    session.auto_continue = ac_on();
    db.repo.upsert_session(&session).await.unwrap();

    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), json!({})));
    let provider = Arc::new(ScriptedChatProvider::new(vec![
        // 首次 run：主对话最终回复 + 停止点裁决 done（那会儿还没改结束条件）
        assistant_text("r1", "只问了一个问题"),
        verdict(r#"{"action":"done","progress":"stage_complete"}"#),
        // 改设置后重判：continue → 写「继续」→ 第二轮主对话 → 再判 done
        verdict(r#"{"action":"continue","progress":"mid_task","compressMode":"prune"}"#),
        assistant_text("r2", "继续问剩下的问题"),
        verdict(r#"{"action":"done","progress":"task_complete"}"#),
    ]));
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
    let options = e2e_send_options(
        &session,
        &session_id,
        &dir,
        vec![user_with_usage("问我五个问题", 1_000)],
    );

    // ① 首次 run 正常停在停止点
    engine
        .send_message(options.clone())
        .await
        .expect("首次 run 应跑完");
    assert_eq!(
        provider.requests.lock().unwrap().len(),
        2,
        "主对话 + 停止点裁决"
    );

    // ② 用户把该会话的结束条件提示词改成「回答了五个问题为止」
    //（原 bug 就是这里：会话配置是**停住之后**才改的）
    let mut updated_session = session.clone();
    updated_session.auto_continue.stop_prompt = "回答了五个问题为止".to_string();
    db.repo.upsert_session(&updated_session).await.unwrap();
    // 前端触发重判（`messages` 传空：引擎以库为权威读回；session 快照带最新配置）
    let mut retry_options = options.clone();
    retry_options.session = updated_session;
    retry_options.messages = Vec::new();
    assert!(
        engine
            .retry_from_stop_point(retry_options)
            .await
            .expect("重判不应报错"),
        "停在停止点 + 开关开着 → 应真的重判"
    );
    assert_eq!(
        provider.requests.lock().unwrap().len(),
        5,
        "重判裁决 + 第二轮主对话 + 再次裁决"
    );

    // 重判的那次裁决必须**读到新结束条件**（首次那条用的是默认正文 ——
    // 这就是「设了却没继续」那条 bug 的两半：改之前用旧的，改之后必须用新的）
    let (first_adjudication, retry_adjudication) = {
        let requests = provider.requests.lock().unwrap();
        let text = |i: usize| {
            requests[i]
                .messages
                .iter()
                .map(|m| m.text_content())
                .collect::<Vec<_>>()
                .join("\n")
        };
        (text(1), text(2))
    };
    let default_stop = crate::agent::prompts::AUTO_CONTINUE_STOP.trim();
    assert!(
        first_adjudication.contains(default_stop),
        "首次 run 的裁决用的是默认结束条件（设置是停住之后才改的）: {first_adjudication}"
    );
    assert!(
        retry_adjudication.contains("回答了五个问题为止"),
        "重判的裁决请求必须带上用户新写的结束条件提示词: {retry_adjudication}"
    );
    assert!(
        !retry_adjudication.contains(default_stop),
        "用户配了结束条件就不该再注入默认正文: {retry_adjudication}"
    );

    let messages = db.repo.get_messages(&session_id).await.unwrap();
    let cont = messages
        .iter()
        .find(|m| m.role == "user" && m.content == json!("继续"))
        .expect("重判判 continue 应写入「继续」");
    assert_eq!(cont.ui_data.as_ref().unwrap()["autoContinue"], json!(true));
    assert_eq!(
        cont.ui_data.as_ref().unwrap()["round"],
        json!(1),
        "重判那一轮是本次 run 的第 1 次「继续」"
    );
    assert!(
        messages
            .iter()
            .any(|m| m.role == "assistant" && m.text_content() == "继续问剩下的问题"),
        "第二轮主对话应落库"
    );

    let events = agent_events(&sink);
    let statuses: Vec<String> = events
        .iter()
        .filter(|(t, _)| t == "auto_continue")
        .map(|(_, d)| d["status"].as_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(statuses, vec!["done", "continue", "done"]);
}

/// 重判的准入闸：从没跑过 / 开关关着 → `Ok(false)`，不花一次裁决调用、不写消息
#[tokio::test]
async fn retry_from_stop_point_needs_stop_point_marker_and_enabled_switch() {
    let dir = std::env::temp_dir().join(format!(
        "virlen_retry_gate_{}",
        uuid::Uuid::new_v4()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let host = Arc::new(crate::host::CliHost::new(vec![], dir.clone()));
    let db = crate::session_db::open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .expect("建库");
    // 开局：自动继续开关是关的
    {
        let mut entries = serde_json::Map::new();
        entries.insert("contextWindowTokens".to_string(), json!(100_000));
        db.settings.upsert(entries).await.unwrap();
    }
    let session_id = format!("s_retry_gate_{}", uuid::Uuid::new_v4());
    let session = e2e_session(&session_id);
    db.repo.upsert_session(&session).await.unwrap();

    let bridge = Arc::new(AgentBridgeState::default());
    let sink = Arc::new(AutoRespondSink::new(bridge.clone(), json!({})));
    let provider = Arc::new(ScriptedChatProvider::new(vec![
        assistant_text("r1", "完成"),
        verdict(r#"{"action":"done","progress":"task_complete"}"#),
    ]));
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
    let options = e2e_send_options(
        &session,
        &session_id,
        &dir,
        vec![user_with_usage("任务", 1_000)],
    );

    // ① 从没跑过（没有停止点标记）→ 不重判、零请求
    assert!(
        !engine
            .retry_from_stop_point(options.clone())
            .await
            .unwrap(),
        "没有停止点标记的会话不得重判"
    );
    assert_eq!(provider.requests.lock().unwrap().len(), 0);

    // ② 正常运行一轮（开关关着 → 不裁决、停在停止点）
    engine
        .send_message(options.clone())
        .await
        .expect("应跑完");
    assert_eq!(provider.requests.lock().unwrap().len(), 1);
    assert!(
        !engine
            .retry_from_stop_point(options.clone())
            .await
            .unwrap(),
        "开关关着不得偷偷重判 / 续跑"
    );
    assert_eq!(provider.requests.lock().unwrap().len(), 1);

    // ③ 打开该会话的自动继续开关（会话级配置）→ 重判真的跑一次裁决（新配置下仍判 done）
    let mut enabled_session = session.clone();
    enabled_session.auto_continue.enabled = true;
    db.repo.upsert_session(&enabled_session).await.unwrap();
    let mut retry_options = options.clone();
    retry_options.session = enabled_session;
    assert!(
        engine
            .retry_from_stop_point(retry_options)
            .await
            .unwrap()
    );
    assert_eq!(provider.requests.lock().unwrap().len(), 2);
    let events = agent_events(&sink);
    let statuses: Vec<String> = events
        .iter()
        .filter(|(t, _)| t == "auto_continue")
        .map(|(_, d)| d["status"].as_str().unwrap_or("").to_string())
        .collect();
    assert_eq!(statuses, vec!["done"]);
    let messages = db.repo.get_messages(&session_id).await.unwrap();
    assert!(
        !messages.iter().any(|m| m.content == json!("继续")),
        "判 done 不得写「继续」"
    );
}

