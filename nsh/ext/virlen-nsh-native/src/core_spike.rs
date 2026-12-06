//! Spike（`feature = "core-spike"`）：把 `virlen-core` 当**普通 Rust 库**链进 nshm，回答一个问题 ——
//! **NSH 能不能当宿主**：跑引擎轮次 / 落 SQLite / 执行原生工具 / 事件回投 TSX。
//!
//! 为什么用脚本化 Provider：真实模型调用要 key + 网络，会把「能不能跑」和「能不能连」混成一件事。
//! `ScriptedProvider` 第一轮吐一个 `get_current_time` 工具调用、第二轮吐一段正文 ——
//! 引擎的轮次循环、工具执行、落库、事件出口全部照真路径走，只换掉那一次 HTTP。
//!
//! 线程模型与真实宿主一致（同 probe.rs）：引擎跑在自己的 tokio 线程，事件经无界 channel 回到
//! NSH 引擎线程，再由 `Callback::post` 交给 TSX —— `Callback` 不能跨线程。

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};

use async_trait::async_trait;
use nsh_core::prelude::*;

use virlen_core::agent::{
    bridge::AgentBridgeState,
    cancellation::CancellationToken,
    engine::AgentEngine,
    event_sink::EventSink,
    host::{compile_time_resource_root, HostEnv},
    provider::{Provider, ProviderFactory},
    types::{
        AgentEvent, ChatRequest, Message, NativeToolSecurity, ProviderConnection,
        SendMessageOptions, Session, SessionParams, StreamEvent, ToolUseContent,
    },
};
use virlen_core::session_db::open_session_db;

/// 「整轮跑完」的哨兵。用哨兵而不是「等所有 sender 掉光」：引擎可能在自己的后台任务里
/// 留着 `Arc<dyn EventSink>`，靠 Drop 收敛会静默挂住。
const DONE: &str = "\u{1}spike-done";

// ==================== 宿主抽象（core 只认这两个方法） ====================

struct SpikeHost {
    data_dir: PathBuf,
}

impl HostEnv for SpikeHost {
    fn resource_candidates(&self) -> Vec<PathBuf> {
        // 与 GUI / CLI 同口径：编译期资源根打头。spike 不碰视觉，够用。
        vec![compile_time_resource_root()]
    }

    fn data_dir(&self) -> PathBuf {
        self.data_dir.clone()
    }
}

// ==================== 事件出口：worker 线程 → channel → 引擎线程 → TSX ====================

#[derive(Default)]
struct EventCounts {
    by_type: HashMap<String, usize>,
    raw: usize,
}

struct ChanSink {
    tx: tokio::sync::mpsc::UnboundedSender<String>,
    counts: Arc<Mutex<EventCounts>>,
}

impl EventSink for ChanSink {
    fn emit_agent_event(&self, session_id: &str, event: &AgentEvent) {
        if let Ok(mut counts) = self.counts.lock() {
            *counts.by_type.entry(event.type_.clone()).or_insert(0) += 1;
        }
        let line = serde_json::json!({ "kind": "event", "sessionId": session_id, "event": event });
        let _ = self.tx.send(line.to_string());
    }

    fn emit_raw(&self, event_name: &str, payload: serde_json::Value) {
        if let Ok(mut counts) = self.counts.lock() {
            counts.raw += 1;
        }
        let line = serde_json::json!({ "kind": "raw", "name": event_name, "payload": payload });
        let _ = self.tx.send(line.to_string());
    }
}

// ==================== 脚本化 Provider（唯一被替换的一层） ====================

struct ScriptedProvider {
    turn: Mutex<u32>,
}

#[async_trait]
impl Provider for ScriptedProvider {
    async fn chat(
        &self,
        _request: &ChatRequest,
        _cancel: &CancellationToken,
    ) -> Result<Message, String> {
        Err("spike 只走 chat_stream".to_owned())
    }

    async fn chat_stream(
        &self,
        _request: &ChatRequest,
        _cancel: &CancellationToken,
        on_event: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<(), String> {
        let turn = {
            let mut turn = self.turn.lock().map_err(|e| e.to_string())?;
            *turn += 1;
            *turn
        };
        if turn == 1 {
            on_event(StreamEvent::TextDelta("我查一下现在的时间。".to_owned()));
            on_event(StreamEvent::ToolUse(ToolUseContent {
                type_: "tool_use".to_owned(),
                id: "spike-call-1".to_owned(),
                name: "get_current_time".to_owned(),
                input: serde_json::json!({ "timezone": "Asia/Shanghai" }),
            }));
        } else {
            on_event(StreamEvent::TextDelta("已经拿到时间了。".to_owned()));
        }
        on_event(StreamEvent::MessageStop {
            reasoning_content: None,
            usage: None,
        });
        Ok(())
    }
}

struct ScriptedFactory;

impl ProviderFactory for ScriptedFactory {
    fn create(&self, _conn: &ProviderConnection) -> Box<dyn Provider> {
        Box::new(ScriptedProvider {
            turn: Mutex::new(0),
        })
    }
}

// ==================== 一次完整轮次 ====================

async fn run_all(
    data_dir: String,
    tx: tokio::sync::mpsc::UnboundedSender<String>,
    counts: Arc<Mutex<EventCounts>>,
) -> Result<String, String> {
    let started = Instant::now();
    let host: Arc<dyn HostEnv> = Arc::new(SpikeHost {
        data_dir: PathBuf::from(&data_dir),
    });
    // 后台任务（历史迁移 / 孤儿回收 / 附件外置 / 启动修复）必须有 reactor ——
    // 调用点已在 `block_on` 里，`tokio::spawn` 合法。
    let db = open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })?;

    let engine = AgentEngine::with_deps(
        Arc::new(AgentBridgeState::default()),
        Arc::new(ChanSink {
            tx,
            counts: counts.clone(),
        }),
        db.repo.clone(),
        Arc::new(ScriptedFactory),
        host.clone(),
        db.settings.clone(),
        db.memory.clone(),
    );

    let now = virlen_core::telemetry::now_ms();
    let session = Session {
        id: format!("spike-{now}"),
        title: "spike".to_owned(),
        messages: Vec::new(),
        provider_config_id: "spike-provider".to_owned(),
        model_id: "spike-model".to_owned(),
        system_prompt: String::new(),
        params: SessionParams {
            temperature: 0.7,
            top_p: 1.0,
            max_tokens: 512,
            stream: true,
            reasoning_effort: None,
        },
        created_at: now,
        updated_at: now,
        pinned: false,
        archived: false,
        tags: Vec::new(),
        workspace: Some(data_dir.clone()),
        agent_id: None,
        allowed_tools: None,
        skills: None,
        system_prompt_manually_edited: None,
    };
    let options = SendMessageOptions {
        session: session.clone(),
        messages: vec![Message {
            id: format!("spike-user-{now}"),
            role: "user".to_owned(),
            content: serde_json::json!("现在几点？"),
            timestamp: now,
            ..Default::default()
        }],
        provider: Some(ProviderConnection {
            provider_type: "openai".to_owned(),
            provider_id: "spike-provider".to_owned(),
            api_key: "spike".to_owned(),
            base_url: "http://127.0.0.1:1".to_owned(),
            provider_name: "spike".to_owned(),
        }),
        tool_defs: virlen_core::agent::tool_defs::list_tool_definitions(),
        enable_tools: true,
        max_tokens: Some(512),
        resume_from_snapshot: None,
        reasoning_effort: None,
        max_tool_rounds: 2,
        iteration_goal: None,
        max_iterations: 5,
        session_id: session.id.clone(),
        // 缺了它会去等一个不存在的 JS 宿主并永久挂起（见 virlen-cli 的 run.rs 文件头）
        security: Some(NativeToolSecurity {
            workspace: data_dir.clone(),
            ..Default::default()
        }),
        trace_id: None,
    };

    engine.send_message(options).await?;

    // 读回来证明「先落库再 emit」这条链在 NSH 进程里也成立
    let messages = db.repo.get_messages(&session.id).await?;
    let roles: Vec<&str> = messages.iter().map(|m| m.role.as_str()).collect();
    let tool_text = messages
        .iter()
        .find(|m| m.role == "tool")
        .map(Message::text_content)
        .unwrap_or_default();
    let assistant_text = messages
        .iter()
        .rev()
        .find(|m| m.role == "assistant")
        .map(Message::text_content)
        .unwrap_or_default();
    let tool_calls: usize = messages
        .iter()
        .map(|m| m.tool_calls.as_ref().map_or(0, Vec::len))
        .sum();
    let counts = counts
        .lock()
        .map(|c| (c.by_type.clone(), c.raw))
        .unwrap_or_default();

    Ok(serde_json::json!({
        "ok": true,
        "dbPath": PathBuf::from(&data_dir).join("virlen.db").to_string_lossy(),
        "sessionId": session.id,
        "messageCount": messages.len(),
        "roles": roles,
        "toolCalls": tool_calls,
        "toolResultHead": tool_text.chars().take(60).collect::<String>(),
        "lastAssistantText": assistant_text,
        "events": counts.0,
        "rawEvents": counts.1,
        "elapsedMs": started.elapsed().as_millis() as u64,
    })
    .to_string())
}

// ==================== 对外类（TSX 只看得到这一层） ====================

/// Spike 跑一次的结果（TS 侧 `run(): Promise<string>`，内容是上面的 JSON）。
#[class]
pub struct CoreSpike {
    data_dir: String,
    /// 索引即句柄、注销置 `None` 不重排（同 probe.rs）
    listeners: Vec<Option<Callback<String>>>,
}

#[class]
impl CoreSpike {
    /// `dataDir` 一般传 `process.dataDir`：库落在 `<dataDir>/virlen.db`。
    pub fn new(data_dir: String) -> Self {
        CoreSpike {
            data_dir,
            listeners: Vec::new(),
        }
    }

    /// 订阅引擎事件（JSON 行）；返回的句柄交给 `removeListener`。
    pub fn on_event(&mut self, #[args(line)] listener: Callback<String>) -> u64 {
        self.listeners.push(Some(listener));
        (self.listeners.len() - 1) as u64
    }

    /// 注销 `onEvent` 的订阅。重复注销同一句柄无副作用。
    pub fn remove_listener(&mut self, id: u64) {
        if let Some(slot) = self.listeners.get_mut(id as usize) {
            *slot = None;
        }
    }

    /// 跑一轮（脚本化模型 → 一次原生工具 → 定稿），返回汇总 JSON。
    /// `dataDir` 传空串时用系统临时目录：无头 runner 只授予 `process.dataDir`，
    /// 而它在 `nsh test` 里是 null —— 建目录/开库都放 Rust 侧做，避开 `capabilities.fs.write`。
    pub async fn run(this: Instance<Self>) -> String {
        let raw = this.with(|spike| spike.data_dir.clone());
        let data_dir = if raw.is_empty() {
            std::env::temp_dir()
                .join("virlen-nsh-spike")
                .to_string_lossy()
                .into_owned()
        } else {
            raw
        };
        let _ = std::fs::create_dir_all(&data_dir);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let counts = Arc::new(Mutex::new(EventCounts::default()));
        let worker_counts = counts.clone();

        let worker = std::thread::spawn(move || {
            let done = tx.clone();
            // 不能用 `peer::rt()`：那是 nsh 自己的 Runtime 抽象（`block_on` 只接 unit future）。
            // 这里要的是带着返回值回来的 tokio runtime —— 也正是真实宿主会做的那件事。
            let rt = tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
                .expect("建 tokio runtime 失败");
            let result = rt.block_on(run_all(data_dir, tx, worker_counts));
            let _ = done.send(DONE.to_owned());
            result
        });

        while let Some(line) = rx.recv().await {
            if line == DONE {
                break;
            }
            let listeners: Vec<Callback<String>> =
                this.with(|spike| spike.listeners.iter().flatten().cloned().collect());
            for listener in listeners {
                listener.post(line.clone());
            }
        }

        match worker.join() {
            Ok(Ok(summary)) => summary,
            Ok(Err(err)) => serde_json::json!({ "ok": false, "error": err }).to_string(),
            Err(_) => serde_json::json!({ "ok": false, "error": "worker panicked" }).to_string(),
        }
    }
}
