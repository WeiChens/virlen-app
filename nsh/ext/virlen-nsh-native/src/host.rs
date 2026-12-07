//! 本机模式：**引擎跑在 NSH 进程里**（S0 第 1 步的落地，见 docs/nsh-client/08-host-spike.md §6）。
//!
//! 与 `core_spike.rs` 的差别：那个是一次性证明，这个是一个**常驻宿主** —— 一个 tokio runtime、
//! 一个会话库（`<dataDir>/virlen.db`）、一个引擎实例，跨多次调用复用。
//!
//! 线程模型同 transport.rs：引擎跑在 tokio 线程，事件经 channel 回 NSH 引擎线程，再由
//! `Callback::post` 交给 TSX（`Callback` 内部是 `Rc`，只能在本线程调用）。
//!
//! 设置解析（providers / workspace / 权限 / 沙盒规则 / 系统提示词）照
//! `virlen-cli/src/session_rt/resources.rs` 的口径逐条搬：那份是 headless 宿主的唯一参考实现，
//! 两边分叉会让「同一份设置，CLI 与 NSH 跑出不同行为」。
//!
//! 配置来源：本机库的 `app_settings` 由 `import_settings` 从桌面端数据根**只读复制**一份
//!（白名单键、只在空表时写一次），见 docs/nsh-client/08-host-spike.md §8.6。

use std::{
    collections::HashSet,
    path::{Path, PathBuf},

    sync::{Arc, Mutex},
};

use async_trait::async_trait;
use nsh_core::prelude::*;
use rusqlite::{Connection, OpenFlags};
use serde::Deserialize;
use serde_json::{Map, Value};

use virlen_core::agent::{
    bridge::{handle_user_interaction_response, AgentBridgeState},
    cancellation::CancellationToken,
    compress::{self as agent_compress, CompressInput, CompressMode},
    engine::AgentEngine,
    event_sink::EventSink,
    host::{compile_time_resource_root, HostEnv},
    prompts::assemble::{compose_system_prompt, PromptParts},
    provider::{create_native_provider, retry::retry_count_from_map, Provider, ProviderFactory},
    types::{
        AgentEvent, ChatRequest, Message, NativeToolSecurity, ProviderConnection, SendMessageOptions,
        Session, SessionParams, StreamEvent, ToolUseContent,
    },
    usage,
};
use virlen_core::attachment::{mime_for_ext, parse_ref, AttachmentStore, PREFIX as ATTACHMENT_PREFIX};
use virlen_core::hooks::ProviderFacts;
use virlen_core::host::cli_host::BUNDLE_IDENTIFIER;
use virlen_core::host::CliHost;
use virlen_core::agent::native_tools::resolve_safe_path;
use virlen_core::sandbox::paths::{canonicalize_path, root_contains_path};
use virlen_core::security::SandboxIgnoreRule;
use virlen_core::session_db::{open_session_db, MessagePage, SearchCursor, SessionDb};

use crate::host_settings;

/// 项目规则文件（与 CLI `PROJECT_RULES_FILE` / 桌面端 `DEFAULT_PROJECT_RULES_FILE` 同名）
const PROJECT_RULES_FILE: &str = "AGENTS.md";
/// 超限**不注入**而非截断（与 CLI / TS 同一口径）
const MAX_PROJECT_RULES_BYTES: u64 = 64 * 1024;
/// 消息检索一页多少条（桌面端默认 40、上限 200）：翻页走 `search_messages` 的 keyset 游标
const SEARCH_LIMIT: usize = 40;
/// 消息页的原始条数（桌面端 `cmd_get_message_page` 的默认值）：尾部窗口与历史回补同一个档。
///
/// 为什么不分「可见行」：那套判据的行模型在 TS（`domain/message-rows.ts`），这里只给原子页，
/// 补足由 store 用**同一份**行模型算 —— 在 Rust 再写一份就是个第四份镜像。
const MESSAGE_PAGE_CHUNK: usize = 60;
/// 输入区单张图的上限：core 的外置上限是 32MB，界面侧更早拒 —— 大图搬过 IPC 一次就很贵
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
/// 附件回收的宽限期：与桌面端 `commands/session_db.rs::GC_GRACE` 同一份（避开“刚进发送队列的图”）
const ATTACHMENT_GRACE: std::time::Duration = std::time::Duration::from_secs(30 * 60);
/// 一次列目录最多回多少条（桌面端 `virlen-remote` 的 `FILE_LIST_MAX_ENTRIES` 同一档）。
///
/// 上千项的目录搬过 IPC 一次就够卡，而界面要的是「知道有那么多个」—— 超了就带上 `truncated`。
const FILE_LIST_MAX_ENTRIES: usize = 500;

/// 从桌面端数据根导入的键 —— **只列引擎在这条宿主上真的会读的**：编辑器 / MCP / 小组件那一类
/// 在 NSH 上没有消费方，搬过来只会让「这份配置到底谁说了算」变模糊。
///
/// 每条都有消费方，删掉任何一条都会让某个能力静默退化：
/// - 模型与请求：`providers` / `defaultSelectModel`（本机装配 Provider）、`modelRequestRetryCount`
///   （`agent/provider/retry.rs`）、`maxTokens` / `maxIterations` / `maxToolRounds`（`SendMessageOptions`）、
///   `contextWindowTokens`（`agent/compress` 的阈值）
/// - 工作目录与安全：`defaultWorkspace` / `permissions` / `sandboxMode` / `allowEnvPrompt` / `sandboxIgnoreRules`
/// - 工具依赖：`searchProviders` / `defaultSearchProviderId`（`web_search`）、
///   `imageMaxDimension` / `imageConvertFormat` / `imageVisionAnalyzeOptimize`（视觉工具）
/// - 记忆：`memoryEnabled` / `memoryNormalTopK` / `memoryRedistillEnabled`（记忆注入）
/// - 界面开关：`theme` / `language` / `accentColor` / `fontSize` / `hideToolCallThink` /
///   `contextAutoCompress` / `contextAutoCompressThreshold` / `notifyOnComplete` /
///   `quickInputTemplates`（设置抽屉的通用 / 聊天 / 快捷输入三组；
///   桌面端存的与这里同一张表，共库时两边看到的就是同一套）
const IMPORTED_SETTINGS: &[&str] = &[
    "providers",
    "defaultSelectModel",
    "modelRequestRetryCount",
    "maxTokens",
    "maxIterations",
    "maxToolRounds",
    "contextWindowTokens",
    "defaultWorkspace",
    "permissions",
    "sandboxMode",
    "allowEnvPrompt",
    "sandboxIgnoreRules",
    "searchProviders",
    "defaultSearchProviderId",
    "imageMaxDimension",
    "imageConvertFormat",
    "imageVisionAnalyzeOptimize",
    "memoryEnabled",
    "memoryNormalTopK",
    "memoryRedistillEnabled",
    "theme",
    "language",
    "accentColor",
    "fontSize",
    "hideToolCallThink",
    "contextAutoCompress",
    "contextAutoCompressThreshold",
    "notifyOnComplete",
    "quickInputTemplates",
];

// ==================== 宿主抽象 ====================

struct HostFs {
    data_dir: PathBuf,
}

impl HostEnv for HostFs {
    fn resource_candidates(&self) -> Vec<PathBuf> {
        // 与 GUI / CLI 同口径：编译期资源根打头（视觉模型 / 分词表都在那儿）
        vec![compile_time_resource_root()]
    }

    fn data_dir(&self) -> PathBuf {
        self.data_dir.clone()
    }
}

// ==================== 事件出口 ====================

struct ChanSink {
    tx: tokio::sync::mpsc::UnboundedSender<String>,
}

impl EventSink for ChanSink {
    fn emit_agent_event(&self, session_id: &str, event: &AgentEvent) {
        let line = serde_json::json!({ "kind": "event", "sessionId": session_id, "event": event });
        let _ = self.tx.send(line.to_string());
    }

    fn emit_raw(&self, event_name: &str, payload: Value) {
        // `agent:user-interaction-request` 也走这里：TSX 据此画审批卡，回执走 `answer()`
        let line =
            serde_json::json!({ "kind": "raw", "name": event_name, "payload": payload });
        let _ = self.tx.send(line.to_string());
    }
}

// ==================== Provider ====================

/// 演示 Provider：没有可用配置时也能把「引擎 → 工具 → 落库 → 上屏」跑通。
///
/// ⚠️ 它只在 `open()` 报 `demo: true` 时启用，界面必须显示「演示模式」—— 否则用户会以为
/// 自己拿到的是模型回复，而实际上一个字都没出网。
struct DemoProvider {
    turn: Mutex<u32>,
}

#[async_trait]
impl Provider for DemoProvider {
    async fn chat(
        &self,
        _request: &ChatRequest,
        _cancel: &CancellationToken,
    ) -> Result<Message, String> {
        Err("演示模式只走 chat_stream".to_owned())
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
            on_event(StreamEvent::TextDelta("（演示模式）我查一下现在的时间。".to_owned()));
            // 工具名取真实定义：走的是引擎的真调度、真沙盒、真落库
            on_event(StreamEvent::ToolUse(ToolUseContent {
                type_: "tool_use".to_owned(),
                id: format!("demo-call-{turn}"),
                name: "get_current_time".to_owned(),
                input: serde_json::json!({ "timezone": "Asia/Shanghai" }),
            }));
        } else {
            on_event(StreamEvent::TextDelta(
                "（演示模式）工具已经跑完了。接入真实模型后，这里会是模型的回复。".to_owned(),
            ));
        }
        on_event(StreamEvent::MessageStop {
            reasoning_content: None,
            usage: None,
        });
        Ok(())
    }
}

/// 配置不可用时的出口：**明确报错**，不悄悄退回演示模式（那会让用户以为模型答了）
struct FailingProvider {
    message: String,
}

#[async_trait]
impl Provider for FailingProvider {
    async fn chat(
        &self,
        _request: &ChatRequest,
        _cancel: &CancellationToken,
    ) -> Result<Message, String> {
        Err(self.message.clone())
    }

    async fn chat_stream(
        &self,
        _request: &ChatRequest,
        _cancel: &CancellationToken,
        _on_event: &mut (dyn FnMut(StreamEvent) + Send),
    ) -> Result<(), String> {
        Err(self.message.clone())
    }
}

struct HostFactory {
    demo: bool,
}

impl ProviderFactory for HostFactory {
    fn create(&self, conn: &ProviderConnection) -> Box<dyn Provider> {
        if self.demo {
            return Box::new(DemoProvider {
                turn: Mutex::new(0),
            });
        }
        match create_native_provider(conn) {
            Ok(provider) => provider,
            // gemini 一类的桥接协议：headless 没有 JS 宿主，直说而不是挂住
            Err(message) => Box::new(FailingProvider { message }),
        }
    }
}

// ==================== 设置解析（照 CLI 口径） ====================

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawProvider {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(rename = "type")]
    type_: String,
    #[serde(default)]
    api_key: String,
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    models: Vec<String>,
    #[serde(default = "default_true")]
    enabled: bool,
    /// 这家允许的推理强度档位（桌面端设置页勾的；空 = 没配过，按协议兜底）
    #[serde(default)]
    reasoning_effort_list: Vec<String>,
    /// 这家的默认强度（会话没选时下发的就是它）
    #[serde(default)]
    reasoning_effort: String,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DefaultModel {
    #[serde(default)]
    provider_config_id: String,
    #[serde(default)]
    model_id: String,
}

/// 一次运行要用的连接信息（`None` = 没配置 → 演示模式）
#[derive(Clone)]
struct Resolved {
    conn: Option<ProviderConnection>,
    model_id: String,
    provider_name: String,
}

fn providers_from_settings(settings: &Map<String, Value>) -> Vec<RawProvider> {
    settings
        .get("providers")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// 选中哪一家：`defaultSelectModel` 指定的（仍启用且存在）→ 第一个启用的 → 没有。
///
/// 模型名以 `defaultSelectModel` 为准、**原样**下发；取不到才退回该 Provider 的第一个模型。
fn resolve_provider(settings: &Map<String, Value>) -> Resolved {
    let list = providers_from_settings(settings);
    let default_model: DefaultModel = settings
        .get("defaultSelectModel")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let matched = list
        .iter()
        .find(|p| p.enabled && p.id == default_model.provider_config_id);
    let matched_current = matched.is_some();
    let picked = matched.or_else(|| list.iter().find(|p| p.enabled));

    let Some(p) = picked else {
        return Resolved {
            conn: None,
            model_id: String::new(),
            provider_name: String::new(),
        };
    };
    // 模型名**原样**取 `defaultSelectModel.modelId`：桌面端就是把它直接下发的，而 `provider.models`
    // 只是配置时的目录、会落后于实际选中的模型（实测桌面库有一例：列表里没有 `deepseek-v4-flash`，
    // 但默认选中的正是它）。
    // ⚠️ 只在「选中的就是这家」时原样用：退回另一家时拿它的模型名去问另一家只会 400（本机没有跨供应商的模型表）。
    let model_id = if matched_current && !default_model.model_id.is_empty() {
        default_model.model_id.clone()
    } else {
        p.models.first().cloned().unwrap_or_default()
    };
    Resolved {
        conn: Some(ProviderConnection {
            provider_type: p.type_.clone(),
            provider_id: p.id.clone(),
            api_key: p.api_key.clone(),
            base_url: p.base_url.clone(),
            provider_name: p.name.clone(),
        }),
        model_id,
        provider_name: p.name.clone(),
    }
}

/// 会话自己记的连接：桌面端的模型是**会话级**的（`session.providerConfigId/modelId`），
/// 端级默认只决定新会话。
///
/// 对不上（Provider 被删 / 停用 / 演示期建的会话还写着 "demo"）返回 `None` —— 调用方回退端级默认
/// 并**回写**会话，否则下一轮还会拿着一个不存在的连接去发请求。
fn resolve_for_session(
    settings: &Map<String, Value>,
    provider_id: &str,
    model_id: &str,
) -> Option<Resolved> {
    let list = providers_from_settings(settings);
    let p = list.iter().find(|p| p.enabled && p.id == provider_id)?;
    // 模型名原样用：理由同 `resolve_provider`（`provider.models` 是配置时的目录，会落后于实际选中的）
    let model_id = if model_id.trim().is_empty() {
        p.models.first().cloned().unwrap_or_default()
    } else {
        model_id.trim().to_owned()
    };
    Some(Resolved {
        conn: Some(ProviderConnection {
            provider_type: p.type_.clone(),
            provider_id: p.id.clone(),
            api_key: p.api_key.clone(),
            base_url: p.base_url.clone(),
            provider_name: p.name.clone(),
        }),
        model_id,
        provider_name: p.name.clone(),
    })
}

/// 没有可用 Provider 配置时的连接（演示模式）。`provider_type` 只进记账口径，不参与发请求。
fn demo_connection() -> ProviderConnection {
    ProviderConnection {
        provider_type: "demo".to_owned(),
        provider_id: "demo".to_owned(),
        api_key: String::new(),
        base_url: String::new(),
        provider_name: "演示模式".to_owned(),
    }
}

/// 压缩要用的连接：与回复同一口径（会话自己记的 `(provider, model)`，对不上回退端级默认）。
///
/// 不在这里回写会话（那是 `run_turn` 的职责）：压缩是旁路动作，顺手改会话记录会让
/// 「谁对齐了谁」变得看不出来。
fn session_connection(state: &HostState, session: &Session) -> ProviderConnection {
    let resolved = if state.demo {
        state.provider.clone()
    } else {
        resolve_for_session(&state.settings, &session.provider_config_id, &session.model_id)
            .unwrap_or_else(|| state.provider.clone())
    };
    resolved.conn.unwrap_or_else(demo_connection)
}

/// 这家能选的推理强度（照桌面端 `reasoning-effort-slider` 口径）：设置页勾过的为准；
/// 没勾过时只有 openai 兼容 / responses 用目录的基础档兜底，其余协议没有这个控件。
fn effort_options(settings: &Map<String, Value>, provider_id: &str) -> Vec<String> {
    let list = providers_from_settings(settings);
    let Some(p) = list.iter().find(|p| p.id == provider_id) else {
        return Vec::new();
    };
    let Ok(catalog) = virlen_core::agent::provider::catalog::provider_catalog() else {
        return Vec::new();
    };
    let mut candidates = if p.reasoning_effort_list.is_empty() {
        if p.type_ == "openai" || p.type_ == "responses" {
            catalog.default_reasoning_effort_list.clone()
        } else {
            return Vec::new();
        }
    } else {
        p.reasoning_effort_list.clone()
    };
    // 顺序即语义（展示与拖动都要单调）：按目录并集排序，未知档排末尾
    candidates.sort_by_key(|v| catalog.effort_rank(v));
    candidates.dedup();
    candidates
}

/// 本次请求实际下发的强度：会话级 > Provider 默认；**不在候选集里的值不下发**。
///
/// 这里比桌面端多一道过滤：桌面端的控件把这类历史值显示成「默认」，但 `resolveReasoningEffort`
/// 仍会把原值带走（显示与实际不一致）—— 本端不照抄：带一个服务端不认识的档位只能换来 400。
fn effective_effort(
    settings: &Map<String, Value>,
    provider_id: &str,
    session_effort: &str,
) -> Option<String> {
    let options = effort_options(settings, provider_id);
    if options.is_empty() {
        return None;
    }
    let provider_default = providers_from_settings(settings)
        .into_iter()
        .find(|p| p.id == provider_id)
        .map(|p| p.reasoning_effort)
        .unwrap_or_default();
    let picked = if !session_effort.trim().is_empty()
        && options.iter().any(|v| v == session_effort.trim())
    {
        session_effort.trim().to_owned()
    } else {
        // 会话级值不在候选集里（换了模型 / 历史遗留）→ 按「未设置」处理，走 Provider 默认
        provider_default.trim().to_owned()
    };
    if picked.is_empty() || !options.iter().any(|v| v == &picked) {
        return None;
    }
    Some(picked)
}

/// 会话视图（界面用的那一份）：模型取**会话自己的**，不是端级默认。
///
/// `effort` 是会话级原值（空串 = 「默认」，界面据此高亮第 0 档）；`effortEffective` 才是这一轮
/// 真的会下发的那个（回退到 Provider 默认），两者不同时不能只给一个 —— 否则界面会把「默认」
/// 显示成一个用户没选过的具体档位。
fn session_view(state: &HostState, session: &Session) -> Value {
    let resolved = if state.demo {
        None
    } else {
        resolve_for_session(&state.settings, &session.provider_config_id, &session.model_id)
    };
    let provider_id = resolved
        .as_ref()
        .and_then(|r| r.conn.as_ref().map(|c| c.provider_id.clone()))
        .unwrap_or_else(|| session.provider_config_id.clone());
    let model = if state.demo {
        "demo".to_owned()
    } else {
        resolved
            .as_ref()
            .map(|r| r.model_id.clone())
            .unwrap_or_else(|| session.model_id.clone())
    };
    let effort = session.params.reasoning_effort.clone().unwrap_or_default();
    let effective = effective_effort(&state.settings, &provider_id, &effort).unwrap_or_default();
    // 目录可能在别处被删掉：面板要能给一句实话（`null` = 会话没记目录，跟随端级默认）
    let workspace_exists = session
        .workspace
        .as_deref()
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
        .map(|dir| Path::new(dir).is_dir());
    serde_json::json!({
        "id": session.id,
        "title": session.title,
        "workspace": session.workspace,
        "model": model,
        "providerId": provider_id,
        "providerName": resolved.as_ref().map(|r| r.provider_name.clone()).unwrap_or_default(),
        "effort": effort,
        "effortEffective": effective,
        "effortOptions": effort_options(&state.settings, &provider_id),
        "workspaceExists": workspace_exists,
        "pinned": session.pinned,
        "archived": session.archived,
        "updatedAt": session.updated_at,
        "working": running_ids(state).contains(&session.id),
    })
}

/// 会话写操作的回包：`summary` 那份端级字段 + 会话视图（界面刷一次到位）。
fn session_reply(state: &HostState, session: &Session) -> String {
    let summary: Value = serde_json::from_str(&summary(state)).unwrap_or(Value::Null);
    let mut map = summary.as_object().cloned().unwrap_or_default();
    map.insert("session".to_owned(), session_view(state, session));
    Value::Object(map).to_string()
}

// ==================== 模型清单 ====================

/// 模型清单（回给界面的那份）—— **不回传密钥**：只报 `hasKey`，界面不需要知道它是什么。
///
/// 返回 `(当前生效的 (providerId, modelId), 目录)`。当前值由 `resolve_provider` 算 —— 那才是
/// 真的会被拿去发请求的那一对（可能因为 Provider 被禁用而与 `defaultSelectModel` 不同），
/// 界面按 `defaultSelectModel` 标「当前」就会骗人。
fn catalog_of(settings: &Map<String, Value>) -> (Option<(String, String)>, Vec<Value>) {
    let resolved = resolve_provider(settings);
    let current = resolved
        .conn
        .as_ref()
        .map(|c| (c.provider_id.clone(), resolved.model_id.clone()));
    let providers = providers_from_settings(settings)
        .into_iter()
        .map(|p| {
            serde_json::json!({
                "id": p.id,
                // 名字为空时用协议名（界面上总得有个可读的字）
                "name": if p.name.trim().is_empty() { p.type_.clone() } else { p.name },
                "type": p.type_,
                "enabled": p.enabled,
                "hasKey": !p.api_key.trim().is_empty(),
                "models": p.models,
            })
        })
        .collect();
    (current, providers)
}

/// 换模型前的校验：Provider 必须存在且启用，模型名不能空。
///
/// 不接受「拼错的 Provider」：那会在下一次请求时变成一条服务端 400，界面上看不出原因。
fn validate_choice(settings: &Map<String, Value>, provider_id: &str, model_id: &str) -> Result<(), String> {
    if model_id.trim().is_empty() {
        return Err("模型名为空".to_owned());
    }
    let known = providers_from_settings(settings)
        .into_iter()
        .any(|p| p.id == provider_id && p.enabled);
    if !known {
        return Err("这个 Provider 不存在或已停用".to_owned());
    }
    Ok(())
}

// ==================== Provider 编辑（改 key / 加 Provider） ====================

/// 本端能**原生跑**的协议。
///
/// gemini 一类要走前端 JS 桥，headless 宿主上没有桥 —— 放进来只会得到一个「每次发消息都报同一句错」
/// 的 Provider，所以在入口处就不给选（fail-closed）。
const NATIVE_PROVIDER_TYPES: &[(&str, &str)] = &[
    ("openai", "OpenAI 兼容"),
    ("anthropic", "Anthropic"),
    ("responses", "OpenAI Responses"),
];

/// 密钥的掩码：只留末四位。
///
/// ⚠️ 界面上永远只显示它，**原文不下发**（清单回包、错误文案、日志都不许出现密钥）。
fn key_hint(key: &str) -> String {
    let chars: Vec<char> = key.trim().chars().collect();
    if chars.is_empty() {
        return String::new();
    }
    // 短密钥露四位就接近全文了：只给省略号
    if chars.len() <= 8 {
        return "…".to_owned();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("…{}", tail)
}

/// 编辑用的 Provider 清单：字段与桌面端 `ProviderConfig` 同名同层，密钥换成 `keyHint`。
fn providers_detail(settings: &Map<String, Value>) -> Vec<Value> {
    let Some(list) = settings.get("providers").and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .map(|p| {
            let api_key = p.get("apiKey").and_then(Value::as_str).unwrap_or("");
            let type_name = p.get("type").and_then(Value::as_str).unwrap_or("");
            let name = p.get("name").and_then(Value::as_str).unwrap_or("").trim();
            serde_json::json!({
                "id": p.get("id").cloned().unwrap_or(Value::String(String::new())),
                // 名字为空时用协议名（界面上总得有个可读的字）
                "name": if name.is_empty() { type_name } else { name },
                "templateName": p.get("templateName").and_then(Value::as_str).unwrap_or(""),
                "type": type_name,
                "baseUrl": p.get("baseUrl").and_then(Value::as_str).unwrap_or(""),
                "enabled": p.get("enabled").and_then(Value::as_bool).unwrap_or(true),
                "hasKey": !api_key.trim().is_empty(),
                "keyHint": key_hint(api_key),
                "models": p.get("models").cloned().unwrap_or_else(|| Value::Array(Vec::new())),
            })
        })
        .collect()
}

/// 一份 Provider 草稿（界面提交的那份）。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderDraft {
    /// 空 = 新增
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    template_name: String,
    #[serde(rename = "type", default)]
    type_: String,
    #[serde(default)]
    base_url: String,
    /// `None` = **保持原密钥**（编辑时输入框留空 = 不修改）；`Some("")` = 清空
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    models: Vec<String>,
    #[serde(default = "default_true")]
    enabled: bool,
}

/// 探测（拉模型列表 / 验连接）的入参。字段留空时按 `providerId` 从库里取。
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProviderProbeInput {
    #[serde(default)]
    provider_id: String,
    #[serde(rename = "type", default)]
    type_: String,
    #[serde(default)]
    base_url: String,
    /// 空 = 用库里已存的那个（否则每改一次别的字段都得重敲一遍密钥）
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    model: String,
}

fn dedup_models(models: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for model in models {
        let model = model.trim();
        if model.is_empty() {
            continue;
        }
        if !out.iter().any(|m| m == model) {
            out.push(model.to_owned());
        }
    }
    out
}

fn template_label(template_name: &str) -> Option<String> {
    virlen_core::agent::provider::catalog::provider_catalog()
        .ok()?
        .find_template(template_name)
        .map(|t| t.label.clone())
}

/// 把一份草稿并入 `providers`（纯函数，便于单测）。
///
/// 回 `(新数组, 新的 defaultSelectModel)`；第二个是 `None` = 不动默认模型。
///
/// ⚠️ 默认模型只在它「已经不能用」时才被改写：用户手选过的那一对在编辑名字 / 换密钥之后必须原样留着。
fn merge_provider(
    settings: &Map<String, Value>,
    draft: &ProviderDraft,
) -> Result<(Vec<Value>, Option<Value>), String> {
    let type_name = draft.type_.trim();
    if !NATIVE_PROVIDER_TYPES.iter().any(|(t, _)| *t == type_name) {
        return Err(format!(
            "不支持的协议：{}（本机只能跑 openai / anthropic / responses）",
            if type_name.is_empty() { "（空）" } else { type_name }
        ));
    }
    let base_url = draft.base_url.trim();
    if base_url.is_empty() {
        return Err("Base URL 不能为空".to_owned());
    }
    if !(base_url.starts_with("http://") || base_url.starts_with("https://")) {
        return Err(format!("Base URL 必须是 http(s) 地址：{}", base_url));
    }
    let models = dedup_models(&draft.models);
    if draft.enabled && models.is_empty() {
        return Err("启用中的 Provider 至少要有一个模型（可先点「获取模型列表」）".to_owned());
    }

    let mut list: Vec<Value> = settings
        .get("providers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let id = draft.id.trim();
    let found = if id.is_empty() {
        None
    } else {
        list.iter()
            .position(|p| p.get("id").and_then(Value::as_str) == Some(id))
    };
    if !id.is_empty() && found.is_none() {
        return Err("这个 Provider 不存在（可能已被删除）".to_owned());
    }
    let old = found.map(|index| list[index].clone());
    let stored_key = old
        .as_ref()
        .and_then(|p| p.get("apiKey"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    let api_key = match &draft.api_key {
        Some(key) => key.trim().to_owned(),
        None => stored_key.clone(),
    };

    let new_id = if id.is_empty() {
        format!("prov-{}", uuid::Uuid::new_v4())
    } else {
        id.to_owned()
    };
    let now = now_ms();
    let name = draft.name.trim();
    let mut entry = Map::new();
    entry.insert("id".into(), Value::String(new_id.clone()));
    entry.insert(
        "name".into(),
        Value::String(
            if name.is_empty() {
                template_label(draft.template_name.trim())
                    .unwrap_or_else(|| type_name.to_owned())
            } else {
                name.to_owned()
            },
        ),
    );
    entry.insert(
        "templateName".into(),
        Value::String(if draft.template_name.trim().is_empty() {
            old.as_ref()
                .and_then(|p| p.get("templateName"))
                .and_then(Value::as_str)
                .unwrap_or("custom")
                .to_owned()
        } else {
            draft.template_name.trim().to_owned()
        }),
    );
    entry.insert("type".into(), Value::String(type_name.to_owned()));
    entry.insert("apiKey".into(), Value::String(api_key));
    entry.insert("baseUrl".into(), Value::String(base_url.to_owned()));
    entry.insert(
        "models".into(),
        Value::Array(models.iter().cloned().map(Value::String).collect()),
    );
    entry.insert("enabled".into(), Value::Bool(draft.enabled));
    entry.insert(
        "createdAt".into(),
        Value::from(
            old.as_ref()
                .and_then(|p| p.get("createdAt"))
                .and_then(Value::as_i64)
                .unwrap_or(now),
        ),
    );
    entry.insert("updatedAt".into(), Value::from(now));
    // 本端不编辑的字段原样带着走：丢掉 `reasoningEffortList` 会静默改变桌面端配好的行为
    if let Some(old) = old.as_ref().and_then(Value::as_object) {
        for key in ["reasoningEffortList", "reasoningEffort"] {
            if let Some(value) = old.get(key) {
                entry.insert(key.to_owned(), value.clone());
            }
        }
    }

    let entry = Value::Object(entry);
    match found {
        Some(index) => list[index] = entry,
        None => list.push(entry),
    }

    let default = if !draft.enabled || models.is_empty() {
        None
    } else {
        let current: DefaultModel = settings
            .get("defaultSelectModel")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        // 「还能用」= 指向的那家还在且启用；此时一律不动用户的选择
        let usable = list.iter().any(|p| {
            p.get("id").and_then(Value::as_str) == Some(current.provider_config_id.as_str())
                && p.get("enabled").and_then(Value::as_bool).unwrap_or(true)
        });
        if usable {
            None
        } else {
            // 逐条回退：沿用同一家的旧模型名（在列表里才用），否则取第一个
            let model_id = if current.provider_config_id == new_id
                && models.iter().any(|m| *m == current.model_id)
            {
                current.model_id.clone()
            } else {
                models[0].clone()
            };
            Some(serde_json::json!({ "providerConfigId": new_id, "modelId": model_id }))
        }
    };

    Ok((list, default))
}

/// 从 `providers` 里删掉一家（纯函数）。默认模型指向它时清空，让 `resolve_provider` 退回第一家启用的。
fn drop_provider(
    settings: &Map<String, Value>,
    provider_id: &str,
) -> Result<(Vec<Value>, Option<Value>), String> {
    let list = settings
        .get("providers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !list
        .iter()
        .any(|p| p.get("id").and_then(Value::as_str) == Some(provider_id))
    {
        return Err("这个 Provider 不存在（可能已被删除）".to_owned());
    }
    let kept: Vec<Value> = list
        .into_iter()
        .filter(|p| p.get("id").and_then(Value::as_str) != Some(provider_id))
        .collect();
    let current: DefaultModel = settings
        .get("defaultSelectModel")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    let default = (current.provider_config_id == provider_id)
        .then(|| Value::Object(Map::new()));
    Ok((kept, default))
}

/// 探测入参落成 `(type, apiKey, baseUrl)`：草稿里没填的字段按 `providerId` 从库里补。
fn probe_target(
    settings: &Map<String, Value>,
    input: &ProviderProbeInput,
) -> Result<(String, String, String), String> {
    let stored = settings
        .get("providers")
        .and_then(Value::as_array)
        .and_then(|list| {
            list.iter()
                .find(|p| p.get("id").and_then(Value::as_str) == Some(input.provider_id.trim()))
                .cloned()
        });
    let from_stored = |key: &str| {
        stored
            .as_ref()
            .and_then(|p| p.get(key))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned()
    };
    let pick = |draft: &str, key: &str| {
        let draft = draft.trim();
        if draft.is_empty() { from_stored(key) } else { draft.to_owned() }
    };
    let type_name = pick(&input.type_, "type");
    let base_url = pick(&input.base_url, "baseUrl");
    let api_key = match &input.api_key {
        Some(key) if !key.trim().is_empty() => key.trim().to_owned(),
        _ => from_stored("apiKey").trim().to_owned(),
    };
    if base_url.trim().is_empty() {
        return Err("Base URL 不能为空".to_owned());
    }
    Ok((type_name, api_key, base_url))
}

/// 本端的供应商目录：协议白名单 + 模板（gemini 那类要 JS 桥的已剔除）。
fn catalog_for_host() -> String {
    let templates = virlen_core::agent::provider::catalog::provider_catalog()
        .map(|catalog| {
            catalog
                .templates
                .into_iter()
                .filter(|t| NATIVE_PROVIDER_TYPES.iter().any(|(name, _)| *name == t.type_name))
                .map(|t| {
                    serde_json::json!({
                        "templateName": t.template_name,
                        "label": t.label,
                        "type": t.type_name,
                        "baseUrl": t.base_url,
                        "officialLink": t.official_link,
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    serde_json::json!({
        "ok": true,
        "types": NATIVE_PROVIDER_TYPES
            .iter()
            .map(|(name, label)| serde_json::json!({ "type": name, "label": label }))
            .collect::<Vec<_>>(),
        "templates": templates,
    })
    .to_string()
}

/// 写回 `providers`（必要时连同 `defaultSelectModel`）—— 只动这两个键，其它配置保持不变。
async fn write_providers(
    state: &Arc<HostState>,
    providers: Vec<Value>,
    default: Option<Value>,
) -> Result<(), String> {
    let mut patch = Map::new();
    patch.insert("providers".into(), Value::Array(providers));
    if let Some(default) = default {
        patch.insert("defaultSelectModel".into(), default);
    }
    let settings = state.db.settings.clone();
    state
        .rt
        .spawn(async move { settings.upsert(patch).await })
        .await
        .map_err(|e| format!("写入配置失败：{}", e))?
}

/// 写完配置后重建引擎（库 / runtime / bridge / 事件通道全部复用）。
async fn reload_from(state: &Arc<HostState>) -> Result<Arc<HostState>, String> {
    let st = state.clone();
    match state.rt.spawn(async move { reload_state(&st).await }).await {
        Ok(Ok(next)) => Ok(next),
        Ok(Err(e)) => Err(e),
        Err(e) => Err(format!("重建引擎失败：{}", e)),
    }
}

/// `summary` + 编辑用的清单与当前那对：写操作成功后就地刷新界面，不必再问一轮。
fn summary_full(state: &HostState) -> String {
    let (current, _) = catalog_of(&state.settings);
    let mut reply: Value = serde_json::from_str(&summary(state)).unwrap_or_default();
    if let Some(map) = reply.as_object_mut() {
        map.insert(
            "current".into(),
            current
                .map(|(provider_id, model_id)| {
                    serde_json::json!({ "providerId": provider_id, "modelId": model_id })
                })
                .unwrap_or(Value::Null),
        );
        map.insert(
            "providers".into(),
            Value::Array(providers_detail(&state.settings)),
        );
    }
    reply.to_string()
}

/// 工作目录：设置里的 `defaultWorkspace` → 用户主目录 → 数据根。
///
/// 与 CLI 的唯一差别是第三档：CLI 用 `cwd`（命令行在哪敲的），NSH 是图形应用，没有「当前目录」
/// 这回事，退到数据根（一定存在且可写）比退到 exe 所在目录更稳。
fn workspace_of(settings: &Map<String, Value>, data_dir: &PathBuf) -> String {
    let from_settings = settings
        .get("defaultWorkspace")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(dir) = from_settings {
        return dir.to_string();
    }
    for key in ["USERPROFILE", "HOME"] {
        if let Ok(home) = std::env::var(key) {
            if !home.trim().is_empty() {
                return home;
            }
        }
    }
    data_dir.to_string_lossy().into_owned()
}

fn security_of(
    settings: &Map<String, Value>,
    workspace: &str,
    skills_dir: Option<String>,
    sandbox_ignore_rules: Vec<SandboxIgnoreRule>,
) -> NativeToolSecurity {
    let permissions: std::collections::BTreeMap<String, String> = settings
        .get("permissions")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();
    NativeToolSecurity {
        workspace: workspace.to_owned(),
        // 旧单一审批模式不传：空串 → 走 permissions 表 → 缺失项回退注册表默认值
        approval_mode: String::new(),
        // 桌面的 skipDirs / blacklist / whitelist 存在 localStorage，这里读不到 → 空。
        // 路径安全仍由「工作目录 + 沙盒 + 权限三态」兜底。
        skip_dirs: Vec::new(),
        blacklist: Vec::new(),
        whitelist: Vec::new(),
        skills_dir,
        sandbox_mode: settings
            .get("sandboxMode")
            .and_then(Value::as_str)
            .unwrap_or("on")
            .to_owned(),
        permissions,
        sandbox_ignore_rules,
    }
}

/// 系统提示词里要不要带环境信息（`allowEnvPrompt`，与桌面端 / CLI 同一键同一默认值）。
fn allow_env_of(settings: &Map<String, Value>) -> bool {
    settings
        .get("allowEnvPrompt")
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

fn system_prompt_of(workspace: &str, allow_env: bool) -> String {
    let env_prompt = if allow_env {
        Some(format!(
            "# Current Environment\n- OS: {} ({})\n- Current working directory: {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            workspace
        ))
    } else {
        None
    };
    let project_rules = read_project_rules(workspace);
    compose_system_prompt(&PromptParts {
        env_prompt: env_prompt.as_deref(),
        project_rules: project_rules.as_deref(),
        ..Default::default()
    })
}

fn read_project_rules(workspace: &str) -> Option<String> {
    let path = PathBuf::from(workspace).join(PROJECT_RULES_FILE);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_PROJECT_RULES_BYTES {
        return None;
    }
    std::fs::read_to_string(&path).ok()
}

// ==================== 配置导入（桌面端 → 本机） ====================

/// 桌面端的数据根：`<平台数据根>/<identifier>`，与 GUI 的 `app_data_dir()` 同一口径。
///
/// 复用 core 的 `CliHost` 而不是另拼一份平台路径：identifier 常量只存在那一份。
/// 共库模式直接拿它当**自己的**数据根（S0 §8.28：零迁移，两个进程不能同时跑）。
fn desktop_data_dir() -> PathBuf {
    CliHost::from_env().data_dir()
}

// ==================== 共库互斥（两个进程不能同时跑） ====================

/// 桌面端「单实例」互斥体：`<bundle identifier>-sim`。
///
/// ⚠️ 名字是**跨实现契约**（来自 `tauri-plugin-single-instance` 2.4.5 的 Windows 实现；它未开
/// `semver` feature，所以名字不带版本后缀）。插件改命名只会让本探针退化成「没在跑」（少拦一次），
/// 不会误拦 —— 所以这里不做名字猜测，也不反过来去占这个名字（占住会让桌面端绕过自己的单实例逻辑）。
fn desktop_instance_mutex() -> String {
    format!("{}-sim", BUNDLE_IDENTIFIER)
}

/// 桌面端现在在不在跑（Windows：探它的单实例互斥体；其它平台恒 `false`）。
#[cfg(windows)]
fn desktop_app_running() -> bool {
    use std::os::windows::ffi::OsStrExt;

    const SYNCHRONIZE: u32 = 0x0010_0000;
    const ERROR_ACCESS_DENIED: u32 = 5;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenMutexW(desired_access: u32, inherit_handle: i32, name: *const u16) -> *mut core::ffi::c_void;
        fn CloseHandle(handle: *mut core::ffi::c_void) -> i32;
        fn GetLastError() -> u32;
    }

    let name: Vec<u16> = std::ffi::OsStr::new(&desktop_instance_mutex())
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SYNCHRONIZE 而不是 MUTEX_ALL_ACCESS：只要判断存在性，不需要修改状态
    unsafe {
        let handle = OpenMutexW(SYNCHRONIZE, 0, name.as_ptr());
        if handle.is_null() {
            // 打不开 ≠ 不存在：拒绝访问说明句柄确实在，按「在跑」处理（宁可多拦一次）
            return GetLastError() == ERROR_ACCESS_DENIED;
        }
        CloseHandle(handle);
        true
    }
}

#[cfg(not(windows))]
fn desktop_app_running() -> bool {
    false
}

/// 共库能不能现在开（`None` = 可以）。
///
/// 桌面端跑着时绝不能开：引擎启动期会跑历史迁移 / 孤儿回收 / 附件外置 / 启动修复（都会删行），
/// 两个进程对同一个库各跑一遍，删的就是对方正在用的数据。
///
/// 逃逸开关 `VIRLEN_NSH_IGNORE_DESKTOP_RUNNING=1`：探针万一误报（换用户跑桌面端等 ACL 情形）
/// 时用户仍有一条路，不必改代码。
fn shared_conflict() -> Option<String> {
    if std::env::var("VIRLEN_NSH_IGNORE_DESKTOP_RUNNING").ok().as_deref() == Some("1") {
        return None;
    }
    if !desktop_app_running() {
        return None;
    }
    Some("桌面端正在运行：本机模式与桌面端共用同一个数据目录，两个进程同时跑会互相删对方的会话数据。请先退出桌面端（托盘也要退）再打开本机模式；若确认它没开，设 VIRLEN_NSH_IGNORE_DESKTOP_RUNNING=1 再启动".to_owned())
}

/// 只读打开**别人**的库，只取白名单里的键。
///
/// ⚠️ 三条不许：不许跑迁移（`SqliteSessionRepo::open` 会建表 / 改表，那是写）、不许改任何一行、
/// 不许把读到的值写进日志 —— 源库里有用户的密钥。
fn read_foreign_settings(path: &Path) -> Result<Map<String, Value>, String> {
    if !path.is_file() {
        return Err(format!("找不到配置文件：{}", path.display()));
    }
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|e| format!("打开配置文件失败（{}）：{}", path.display(), e))?;
    // 源库可能正被桌面端写着：等一小会儿就放弃，绝不拖住对方
    let _ = conn.busy_timeout(std::time::Duration::from_millis(1500));

    let placeholders = (1..=IMPORTED_SETTINGS.len())
        .map(|i| format!("?{}", i))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!(
        "SELECT key, value FROM app_settings WHERE key IN ({})",
        placeholders
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| {
        if e.to_string().contains("no such table") {
            format!(
                "{} 里没有 app_settings 表（不是 Virlen 的数据根？）",
                path.display()
            )
        } else {
            format!("读取配置失败（{}）：{}", path.display(), e)
        }
    })?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(IMPORTED_SETTINGS.iter()), |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| format!("读取配置失败（{}）：{}", path.display(), e))?;

    let mut out = Map::new();
    for row in rows {
        let (key, raw) = row.map_err(|e| format!("读取配置失败（{}）：{}", path.display(), e))?;
        // 单行坏掉不让整次导入失败：退化成原始字符串（与 `session_db::settings::read_all` 同一口径）
        let value = serde_json::from_str::<Value>(&raw).unwrap_or(Value::String(raw));
        out.insert(key, value);
    }
    Ok(out)
}

/// 把源库的配置搬进本机库，返回搬了哪些键。
///
/// 只在**目标表为空**时写（`import_if_empty` 的语义）：用户在本机改过以后再点一次导入，
/// 不能把他的改动顶掉。
async fn import_settings_from(
    dst: &dyn virlen_core::session_db::SettingsRepo,
    source: &Path,
) -> Result<Vec<String>, String> {
    let picked = read_foreign_settings(source)?;
    if picked.is_empty() {
        return Err("源数据根里没有可导入的配置（providers 等都没有）".to_owned());
    }
    let keys: Vec<String> = picked.keys().cloned().collect();
    if !dst.import_if_empty(picked).await? {
        return Err("本机库已有配置，未覆盖（要重导请先清空本机 app_settings）".to_owned());
    }
    Ok(keys)
}

// ==================== 常驻状态 ====================

struct HostState {
    /// 引擎自己的线程池。**进程内只有这一个** —— 一次运行建一个 runtime 是 spike 的临时做法。
    /// `Arc` 只为一件事：配置变更后重建状态要复用同一个线程池（不能同时存在两个）。
    rt: Arc<tokio::runtime::Runtime>,
    db: SessionDb,
    engine: AgentEngine,
    bridge: Arc<AgentBridgeState>,
    tx: tokio::sync::mpsc::UnboundedSender<String>,
    settings: Map<String, Value>,
    provider: Resolved,
    /// 没有可用 Provider 配置 → 演示模式（界面必须显示）
    demo: bool,
    workspace: String,
    system_prompt: String,
    tool_defs: Vec<virlen_core::agent::types::ToolDefinition>,
    /// 端级那份安全策略（沙盒根 = `workspace`）；会话记了自己的目录时用 `run_turn` 现建的那份
    security: NativeToolSecurity,
    /// 「按会话工作目录」重建安全策略的两份原料：目录不同就要重新装配一次
    skills_dir: Option<String>,
    sandbox_ignore_rules: Vec<SandboxIgnoreRule>,
    data_dir: PathBuf,
    /// 数据根是不是与桌面端共用的那一份（决定提示文案与导入源）
    shared: bool,
    /// 正在跑的会话（`working` 标记的本地权威；引擎侧另有并发闸）
    running: Mutex<HashSet<String>>,
}

struct Built {
    db: SessionDb,
    engine: AgentEngine,
    bridge: Arc<AgentBridgeState>,
    settings: Map<String, Value>,
    provider: Resolved,
    demo: bool,
    workspace: String,
    system_prompt: String,
    tool_defs: Vec<virlen_core::agent::types::ToolDefinition>,
    security: NativeToolSecurity,
    skills_dir: Option<String>,
    sandbox_ignore_rules: Vec<SandboxIgnoreRule>,
    data_dir: PathBuf,
}

async fn build_state(data_dir: PathBuf, tx: tokio::sync::mpsc::UnboundedSender<String>) -> Result<Built, String> {
    std::fs::create_dir_all(&data_dir)
        .map_err(|e| format!("创建数据目录失败 ({}): {}", data_dir.display(), e))?;

    let host: Arc<dyn HostEnv> = Arc::new(HostFs {
        data_dir: data_dir.clone(),
    });
    // 迁移 / 孤儿回收 / 附件外置 / 启动修复这四条后台任务要有 reactor —— 调用点在 `block_on` 里
    let db = open_session_db(host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })?;

    let settings = db.settings.get_all().await.unwrap_or_default();
    let provider = resolve_provider(&settings);
    let demo = provider.conn.is_none();
    let workspace = workspace_of(&settings, &data_dir);
    let sandbox_ignore_rules =
        virlen_core::security::load_sandbox_ignore_rules(db.settings.as_ref()).await;
    let skills_dir = {
        let dir = data_dir.join("skills");
        dir.is_dir().then(|| dir.to_string_lossy().into_owned())
    };
    // `security` 只是端级那份（会话没记工作目录时兜底）：按会话装配的那份在 `run_turn` 里现建
    let security = security_of(
        &settings,
        &workspace,
        skills_dir.clone(),
        sandbox_ignore_rules.clone(),
    );
    let system_prompt = system_prompt_of(&workspace, allow_env_of(&settings));

    let bridge = Arc::new(AgentBridgeState::default());
    let engine = AgentEngine::with_deps(
        bridge.clone(),
        Arc::new(ChanSink { tx }),
        db.repo.clone(),
        Arc::new(HostFactory { demo }),
        host.clone(),
        db.settings.clone(),
        db.memory.clone(),
    );

    Ok(Built {
        db,
        engine,
        bridge,
        settings,
        provider,
        demo,
        workspace,
        system_prompt,
        tool_defs: virlen_core::agent::tool_defs::list_tool_definitions(),
        security,
        skills_dir,
        sandbox_ignore_rules,
        data_dir,
    })
}

/// 重建状态（配置变了之后）：库 / runtime / 事件通道 / bridge 全部复用，只重算
/// 「读设置 → 解析 Provider → 安全策略 → 系统提示词」这一层，并换一个新引擎。
///
/// ⚠️ `AgentBridgeState` 必须复用同一个：它承载待应答交互，换掉就收不到旧审批卡的回执。
async fn reload_state(state: &Arc<HostState>) -> Result<Arc<HostState>, String> {
    let db = &state.db;
    let settings = db
        .settings
        .get_all()
        .await
        .map_err(|e| format!("读取配置失败：{}", e))?;
    let provider = resolve_provider(&settings);
    let demo = provider.conn.is_none();
    let workspace = workspace_of(&settings, &state.data_dir);
    let sandbox_ignore_rules =
        virlen_core::security::load_sandbox_ignore_rules(db.settings.as_ref()).await;
    let skills_dir = {
        let dir = state.data_dir.join("skills");
        dir.is_dir().then(|| dir.to_string_lossy().into_owned())
    };
    // `security` 只是端级那份（会话没记工作目录时兜底）：按会话装配的那份在 `run_turn` 里现建
    let security = security_of(
        &settings,
        &workspace,
        skills_dir.clone(),
        sandbox_ignore_rules.clone(),
    );
    let system_prompt = system_prompt_of(&workspace, allow_env_of(&settings));
    let host: Arc<dyn HostEnv> = Arc::new(HostFs {
        data_dir: state.data_dir.clone(),
    });
    let engine = AgentEngine::with_deps(
        state.bridge.clone(),
        Arc::new(ChanSink {
            tx: state.tx.clone(),
        }),
        db.repo.clone(),
        Arc::new(HostFactory { demo }),
        host,
        db.settings.clone(),
        db.memory.clone(),
    );

    Ok(Arc::new(HostState {
        rt: state.rt.clone(),
        db: SessionDb {
            repo: db.repo.clone(),
            settings: db.settings.clone(),
            memory: db.memory.clone(),
            maintenance: db.maintenance.clone(),
        },
        engine,
        bridge: state.bridge.clone(),
        tx: state.tx.clone(),
        settings,
        provider,
        demo,
        workspace,
        system_prompt,
        tool_defs: virlen_core::agent::tool_defs::list_tool_definitions(),
        security,
        skills_dir,
        sandbox_ignore_rules,
        data_dir: state.data_dir.clone(),
        shared: state.shared,
        running: Mutex::new(HashSet::new()),
    }))
}

fn now_ms() -> i64 {
    virlen_core::telemetry::now_ms()
}

/// 新会话的标题：首行截取（与 CLI `title_from_prompt` 同一口径：空则「新会话」）。
fn title_of(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    let title: String = line.chars().take(24).collect();
    if title.is_empty() {
        "新会话".to_owned()
    } else {
        title
    }
}

/**
 * 「转移到新对话」的模板字段：换 id、换时间，**其余跟源会话一致**（Provider / 模型 / 提示词 /
 * 工作目录 / Agent / 白名单）—— 搬的是上下文，不是换个环境重开。
 *
 * 置顶与归档不搬：它们是那条会话在侧栏里的位置，新会话应当从空白开始。
 * 抽成纯函数是为了能单测「搬什么、不搬什么」（真落库的路径由用例的替身引擎 + 桌面端同一口径钉）。
 */
fn transferred_session(mut source: Session, new_id: &str, now: i64) -> Session {
    source.id = new_id.to_owned();
    source.messages = Vec::new();
    source.created_at = now;
    source.updated_at = now;
    source.pinned = false;
    source.archived = false;
    source.tags = Vec::new();
    source
}

fn new_session(
    id: &str,
    title: &str,
    provider: &Resolved,
    demo: bool,
    workspace: &str,
    system_prompt: &str,
) -> Session {
    let now = now_ms();
    Session {
        id: id.to_owned(),
        title: title.to_owned(),
        messages: Vec::new(),
        provider_config_id: provider.conn.as_ref().map(|c| c.provider_id.clone()).unwrap_or_default(),
        model_id: if demo {
            "demo".to_owned()
        } else {
            provider.model_id.clone()
        },
        system_prompt: system_prompt.to_owned(),
        params: SessionParams {
            temperature: 0.7,
            top_p: 1.0,
            max_tokens: 8192,
            stream: true,
            reasoning_effort: None,
        },
        created_at: now,
        updated_at: now,
        pinned: false,
        archived: false,
        tags: Vec::new(),
        workspace: Some(workspace.to_owned()),
        agent_id: None,
        allowed_tools: None,
        skills: None,
        system_prompt_manually_edited: None,
    }
}

/// 一条用户消息。
///
/// 没有图片时 `content` 是**字符串**（与桌面端一致：`buildUserContent` 无块时也是纯文本）；
/// 有图片时是块数组，图片块的形状逐字对齐 `src/utils/messageContent.ts`：
/// `{ "type": "image_url", "image_url": { "url": …, "detail": "auto" } }`。
fn user_message(text: &str, images: &[String]) -> Message {
    let content = if images.is_empty() {
        Value::String(text.to_owned())
    } else {
        let mut blocks = vec![serde_json::json!({ "type": "text", "text": text })];
        for url in images {
            blocks.push(serde_json::json!({
                "type": "image_url",
                "image_url": { "url": url, "detail": "auto" },
            }));
        }
        Value::Array(blocks)
    };
    Message {
        id: format!("msg-{}", uuid::Uuid::new_v4()),
        role: "user".to_owned(),
        content,
        timestamp: now_ms(),
        ..Default::default()
    }
}

// ==================== 对外类 ====================

/// 本机模式（引擎在进程内）。TSX 只看得到这一层。
///
/// 生命周期：`open()` 一次 → `sessions()` / `openSession()` / `send()` / `cancel()` / `answer()`。
/// 事件走 `onEvent`（JSON 行，`kind` = `event` / `raw` / `run-end`）。
#[class]
pub struct HostEngine {
    /// 本机模式**自己的**旧数据根（`process.dataDir`）：`shared` 时只用作导入源与回退说明
    data_dir: String,
    /// 与桌面端共库（用户既定方向）：数据根改用 `<平台数据根>/<identifier>`，见 `open`
    shared: bool,
    state: Option<Arc<HostState>>,
    /// 索引即句柄、注销置 `None` 不重排（同 probe.rs / transport.rs）
    listeners: Vec<Option<Callback<String>>>,
}

impl HostEngine {
    fn dispatch(&mut self, line: String) {
        for listener in self.listeners.iter().flatten() {
            listener.post(line.clone());
        }
    }

    fn state_of(&self) -> Result<Arc<HostState>, String> {
        self.state
            .clone()
            .ok_or_else(|| "本机模式尚未打开（先调用 open）".to_owned())
    }
}

#[class]
impl HostEngine {
    /// `dataDir` 传 `process.dataDir`（本机模式的旧数据根）；`shared` = 与桌面端共用数据根
    /// （`true` 时 `dataDir` 只作为导入源，不再用来建库）。
    ///
    /// 无头用例传空串 + `false`：没有可写目录时落系统临时目录。
    pub fn new(data_dir: String, shared: bool) -> Self {
        HostEngine {
            data_dir,
            shared,
            state: None,
            listeners: Vec::new(),
        }
    }

    /// Whether `open` has run and the engine is usable.
    #[getter]
    pub fn ready(&self) -> bool {
        self.state.is_some()
    }

    /// 打开数据根：建库、读设置、装配引擎。重复调用无副作用。
    ///
    /// 数据根按 `shared` 分两种（见 `HostEngine::new`）：共库时就是桌面端那一份 —— 零迁移，
    /// 会话 / 设置 / 附件 / 技能全都在。代价是**两个进程不能同时运行**（引擎启动期会跑历史迁移 /
    /// 孤儿回收 / 附件外置，同库同开会互相删行），所以共库前先探一次桌面端的单实例互斥体。
    pub async fn open(this: Instance<Self>) -> String {
        if let Some(state) = this.with(|h| h.state.clone()) {
            return summary(&state);
        }

        let (raw, shared) = this.with(|h| (h.data_dir.clone(), h.shared));
        if shared {
            if let Some(reason) = shared_conflict() {
                return error_json(&reason);
            }
        }
        let data_dir = if shared {
            desktop_data_dir()
        } else if raw.trim().is_empty() {
            std::env::temp_dir().join("virlen-nsh-host")
        } else {
            PathBuf::from(raw)
        };

        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel::<Result<(Built, tokio::runtime::Runtime), String>>();

        let dir = data_dir.clone();
        let sink_tx = tx.clone();
        std::thread::spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    let _ = ready_tx.send(Err(format!("建 tokio runtime 失败: {}", e)));
                    return;
                }
            };
            let built = rt.block_on(build_state(dir, sink_tx));
            let _ = ready_tx.send(built.map(|b| (b, rt)));
        });

        let built = match ready_rx.await {
            Ok(Ok(built)) => built,
            Ok(Err(e)) => return serde_json::json!({ "ok": false, "error": e }).to_string(),
            Err(_) => {
                return serde_json::json!({ "ok": false, "error": "打开数据根时线程结束" }).to_string()
            }
        };
        let (b, rt) = built;

        let state = Arc::new(HostState {
            rt: Arc::new(rt),
            db: b.db,
            engine: b.engine,
            bridge: b.bridge,
            tx,
            settings: b.settings,
            provider: b.provider,
            demo: b.demo,
            workspace: b.workspace,
            system_prompt: b.system_prompt,
            tool_defs: b.tool_defs,
            security: b.security,
            skills_dir: b.skills_dir,
            sandbox_ignore_rules: b.sandbox_ignore_rules,
            data_dir: b.data_dir,
            shared,
            running: Mutex::new(HashSet::new()),
        });
        this.with_mut(|h| h.state = Some(state.clone()));

        // 引擎线程的泵：channel → Callback::post
        spawn(async move {
            while let Some(line) = rx.recv().await {
                this.with_mut(|h| h.dispatch(line));
            }
        });

        summary(&state)
    }

    /// 从桌面端数据根导入配置（`sourceDir` 省略 → 按模式选：共库时是**本机模式自己的旧数据根**
    ///（共库时桌面端那份就是当前库，从它导等于自己导自己），独立数据根时才是桌面端）。
    ///
    /// 只在**本机库为空**时写一次；成功后立刻重建引擎 —— 新 Provider 当轮生效，不必重开。
    /// 回包在 `summary` 之上多两个字段：`imported`（搬了哪些键）/ `source`（从哪搬的）。
    pub async fn import_settings(this: Instance<Self>, source_dir: Option<String>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        if !running_ids(&state).is_empty() {
            return error_json("有会话正在回复，先停止再导入配置");
        }

        let (own_dir, shared) = this.with(|h| (h.data_dir.clone(), h.shared));
        let source = source_dir
            .map(|dir| dir.trim().to_owned())
            .filter(|dir| !dir.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                if shared {
                    PathBuf::from(own_dir)
                } else {
                    desktop_data_dir()
                }
            });
        let db_path = source.join("virlen.db");

        let dst = state.db.settings.clone();
        let src = db_path.clone();
        let imported = match state
            .rt
            .spawn(async move { import_settings_from(dst.as_ref(), &src).await })
            .await
        {
            Ok(Ok(keys)) => keys,
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("导入失败：{}", e)),
        };

        let st = state.clone();
        let reloaded = match state.rt.spawn(async move { reload_state(&st).await }).await {
            Ok(Ok(state)) => state,
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("重建引擎失败：{}", e)),
        };
        this.with_mut(|h| h.state = Some(reloaded.clone()));

        let mut reply: Value = serde_json::from_str(&summary(&reloaded)).unwrap_or_default();
        if let Some(map) = reply.as_object_mut() {
            map.insert("imported".into(), serde_json::json!(imported));
            map.insert("source".into(), serde_json::json!(db_path.to_string_lossy()));
        }
        reply.to_string()
    }

    /// 本地存储占用（设置 → 存储）：库三件 + 附件目录 + 会话/消息计数。
    ///
    /// 数字全由 core 的 `DbMaintenance` 算（与桌面端同一份口径，含 `camelCase` 字段名）：
    /// 本端不自己 `fs::metadata` 拼一份 —— 两份口径差一次 WAL 截断就对不上。
    pub async fn db_stats(this: Instance<Self>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let maintenance = state.db.maintenance.clone();
        match state
            .rt
            .spawn_blocking(move || maintenance.stats())
            .await
        {
            Ok(Ok(stats)) => serde_json::json!({ "ok": true, "stats": stats }).to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("读取存储占用失败：{}", e)),
        }
    }

    /// 截断 WAL：廉价、不动主库结构（每会话退出时也会做一次）。
    pub async fn db_checkpoint(this: Instance<Self>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let maintenance = state.db.maintenance.clone();
        match state
            .rt
            .spawn(async move { maintenance.checkpoint_truncate().await })
            .await
        {
            Ok(Ok(result)) => serde_json::json!({ "ok": true, "result": result }).to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("截断日志失败：{}", e)),
        }
    }

    /// 整理数据库（`VACUUM`）：独占连接、耗时与临时空间都高，界面必须先确认。
    pub async fn db_maintain(this: Instance<Self>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let maintenance = state.db.maintenance.clone();
        match state
            .rt
            .spawn(async move { maintenance.vacuum().await })
            .await
        {
            Ok(Ok(result)) => serde_json::json!({ "ok": true, "result": result }).to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("整理数据库失败：{}", e)),
        }
    }

    /// 回收无引用的图片附件：宽限期与桌面端同一份（30 分钟），避开“刚进发送队列的图”。
    pub async fn attachments_gc(this: Instance<Self>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let maintenance = state.db.maintenance.clone();
        match state
            .rt
            .spawn(async move { maintenance.gc_attachments(ATTACHMENT_GRACE).await })
            .await
        {
            Ok(Ok(result)) => serde_json::json!({ "ok": true, "result": result }).to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("清理附件失败：{}", e)),
        }
    }

    /// 设置快照（**有效值**）：面板读一次就能画满 —— 缺键时给的就是引擎真会用的那个数，
    /// 不在界面上重写默认值与区间（两份默认值迟早对不上）。
    ///
    /// 除设置表里的键，还带三个数据字段：`dataDir` / `shared` / `desktopRunning`
    ///（共库模式要靠它说清「数据在哪儿、桌面端是不是又开了」），以及 `running`（有会话在回复
    /// —— 此时不让写设置）。
    pub async fn settings(this: Instance<Self>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        serde_json::json!({ "ok": true, "settings": settings_json(&state) }).to_string()
    }

    /// 写设置：**只写传入的键**（不整份覆盖，别处的改动不能被顶掉）→ 立刻重建引擎。
    ///
    /// 校验全在 Rust（白名单 / 夹取 / 枚举，见 `host_settings::apply_patch`）：界面少拦一项也不会
    /// 把库写脏。有会话在回复时拒 —— 这一轮用的是旧设置，写一半会让人以为「改了没生效」。
    pub async fn save_settings(this: Instance<Self>, patch: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        if !running_ids(&state).is_empty() {
            return error_json("有会话正在回复，先停止再改设置");
        }
        let mut entries = match host_settings::apply_patch(&patch) {
            Ok(entries) => entries,
            Err(e) => return error_json(&e),
        };
        // 搜索源密钥永不下发（快照里只有 `hasKey`），所以界面回传的列表里没有 `apiKey`：
        // 从库里那一版接上 —— 否则一次保存就把密钥洗成空串，`web_search` 从此静默失灵。
        if let Some(incoming) = entries.get("searchProviders").cloned() {
            entries.insert(
                "searchProviders".into(),
                host_settings::merge_search_providers(&incoming, &state.settings),
            );
        }
        let repo = state.db.settings.clone();
        match state.rt.spawn(async move { repo.upsert(entries).await }).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("写入设置失败：{}", e)),
        }
        let reloaded = match reload_from(&state).await {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        this.with_mut(|h| h.state = Some(reloaded.clone()));
        let mut reply: Value = serde_json::from_str(&summary(&reloaded)).unwrap_or_default();
        if let Some(map) = reply.as_object_mut() {
            map.insert("settings".into(), settings_json(&reloaded));
        }
        reply.to_string()
    }

    /// 可选的模型清单（**不含密钥**，只报 `hasKey`）：界面用它画 Provider / 模型列表。
    /// `current` 是**当前真的会被拿去发请求**的那一对（不是 `defaultSelectModel` 的原值）。
    pub async fn models(this: Instance<Self>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let (current, providers) = catalog_of(&state.settings);
        serde_json::json!({
            "ok": true,
            "demo": state.demo,
            "current": current.map(|(provider_id, model_id)| serde_json::json!({
                "providerId": provider_id,
                "modelId": model_id,
            })),
            "providers": providers,
        })
        .to_string()
    }

    /// Provider 目录（新建 Provider 用）：协议白名单 + 供应商模板。
    ///
    /// 与 `virlen-core` 的 `provider_catalog.json` 同一份数据：**不另写模板表**（那是第二个权威源）。
    /// gemini 这类要走前端 JS 桥的模板已被剔除 —— 本端造出来只会「一用就报错」。
    pub fn provider_catalog(&mut self) -> String {
        catalog_for_host()
    }

    /// 编辑用的 Provider 清单：**密钥只给掩码**（`keyHint` = 末四位），原文永不下发。
    /// `current` 与 `models()` 同一口径（引擎真会拿去发请求的那一对）。
    pub async fn providers(this: Instance<Self>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let (current, _) = catalog_of(&state.settings);
        serde_json::json!({
            "ok": true,
            "demo": state.demo,
            "current": current.map(|(provider_id, model_id)| serde_json::json!({
                "providerId": provider_id,
                "modelId": model_id,
            })),
            "providers": providers_detail(&state.settings),
        })
        .to_string()
    }

    /// 保存一家 Provider（`id` 空 = 新增）→ 立刻重建引擎。
    ///
    /// `apiKey` 传 `null` 表示**保持原密钥**（编辑时输入框留空 = 不修改）；回写的是整份 provider 对象。
    /// 回包在 `summary` 之上带 `providers` / `current`，界面刷一次就到位。
    pub async fn save_provider(this: Instance<Self>, provider: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        if !running_ids(&state).is_empty() {
            return error_json("有会话正在回复，先停止再改配置");
        }
        let draft: ProviderDraft = match serde_json::from_str(&provider) {
            Ok(draft) => draft,
            Err(e) => return error_json(&format!("配置参数不合法：{}", e)),
        };
        let (list, default) = match merge_provider(&state.settings, &draft) {
            Ok(pair) => pair,
            Err(e) => return error_json(&e),
        };
        if let Err(e) = write_providers(&state, list, default).await {
            return error_json(&e);
        }
        let reloaded = match reload_from(&state).await {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        this.with_mut(|h| h.state = Some(reloaded.clone()));
        summary_full(&reloaded)
    }

    /// 删除一家 Provider（默认模型指向它时一并清空）。
    pub async fn delete_provider(this: Instance<Self>, provider_id: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        if !running_ids(&state).is_empty() {
            return error_json("有会话正在回复，先停止再改配置");
        }
        let (list, default) = match drop_provider(&state.settings, provider_id.trim()) {
            Ok(pair) => pair,
            Err(e) => return error_json(&e),
        };
        if let Err(e) = write_providers(&state, list, default).await {
            return error_json(&e);
        }
        let reloaded = match reload_from(&state).await {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        this.with_mut(|h| h.state = Some(reloaded.clone()));
        summary_full(&reloaded)
    }

    /// 拉这家 Provider 的模型列表（填模型时用；**会真出网**，不存任何东西）。
    ///
    /// `config` 形如 `{providerId, type, baseUrl, apiKey}`；留空的字段按 `providerId` 从库里取。
    pub async fn fetch_models(this: Instance<Self>, config: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let input: ProviderProbeInput = match serde_json::from_str(&config) {
            Ok(input) => input,
            Err(e) => return error_json(&format!("参数不合法：{}", e)),
        };
        let (type_name, api_key, base_url) = match probe_target(&state.settings, &input) {
            Ok(target) => target,
            Err(e) => return error_json(&e),
        };
        match state
            .rt
            .spawn(async move {
                virlen_core::agent::provider::list_models(&type_name, &api_key, &base_url).await
            })
            .await
        {
            Ok(Ok(models)) => serde_json::json!({ "ok": true, "models": models }).to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("拉取模型列表失败：{}", e)),
        }
    }

    /// 验证 key + baseUrl + model 真的能用：**一次极小的真实请求（会计费）**。
    ///
    /// `config` 形如 `{providerId, type, baseUrl, apiKey, model}`；留空的字段同上从库里取。
    pub async fn verify_provider(this: Instance<Self>, config: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let input: ProviderProbeInput = match serde_json::from_str(&config) {
            Ok(input) => input,
            Err(e) => return error_json(&format!("参数不合法：{}", e)),
        };
        let model = input.model.trim().to_owned();
        if model.is_empty() {
            return error_json("先填一个模型再验证");
        }
        let (type_name, api_key, base_url) = match probe_target(&state.settings, &input) {
            Ok(target) => target,
            Err(e) => return error_json(&e),
        };
        let conn = ProviderConnection {
            provider_type: type_name,
            provider_id: input.provider_id.trim().to_owned(),
            api_key,
            base_url,
            provider_name: String::new(),
        };
        match state
            .rt
            .spawn(async move {
                virlen_core::agent::provider::verify_connection(&conn, &model).await
            })
            .await
        {
            Ok(Ok(text)) => serde_json::json!({ "ok": true, "text": text }).to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("验证失败：{}", e)),
        }
    }

    /// 换**端级默认**连接与模型（写 `app_settings.defaultSelectModel`）→ 立刻重建引擎。
    ///
    /// 只影响新会话：已有会话按自己记的 `(provider, model)` 跑（`resolve_for_session`），要改当前
    /// 会话用 `set_session_model`。没有会话时界面调这里（欢迎态选模型 = 选新会话的默认）。
    pub async fn use_model(this: Instance<Self>, provider_id: String, model_id: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        if !running_ids(&state).is_empty() {
            return error_json("有会话正在回复，先停止再换模型");
        }
        let model_id = model_id.trim().to_owned();
        if let Err(e) = validate_choice(&state.settings, &provider_id, &model_id) {
            return error_json(&e);
        }

        let mut patch = Map::new();
        patch.insert(
            "defaultSelectModel".into(),
            serde_json::json!({ "providerConfigId": provider_id, "modelId": model_id }),
        );
        let settings = state.db.settings.clone();
        let written = state
            .rt
            .spawn(async move { settings.upsert(patch).await })
            .await
            .unwrap_or_else(|e| Err(format!("写入配置失败：{}", e)));
        if let Err(e) = written {
            return error_json(&e);
        }

        let st = state.clone();
        let reloaded = match state.rt.spawn(async move { reload_state(&st).await }).await {
            Ok(Ok(state)) => state,
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("重建引擎失败：{}", e)),
        };
        // 回包用重建后的那份：界面拿它刷新「标题栏的模型行」
        let reply = reloaded.clone();
        this.with_mut(|h| h.state = Some(reloaded));
        summary(&reply)
    }

    /// 给**当前会话**换模型（桌面端的模型是会话级的：不影响别的会话与新会话）。
    ///
    /// 换到另一家时旧强度可能不在新家的候选集里 → 一并清掉：留着一个无效档位会让下一次请求
    /// 带上服务端不认识的 `reasoning_effort`（400，且界面上看不出原因）。
    pub async fn set_session_model(
        this: Instance<Self>,
        session_id: String,
        provider_id: String,
        model_id: String,
    ) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        if running_ids(&state).contains(&session_id) {
            return error_json("这个会话正在回复，先停止再换模型");
        }
        if let Err(e) = validate_choice(&state.settings, &provider_id, &model_id) {
            return error_json(&e);
        }
        let mut session = match load_session(&state, &session_id).await {
            Ok(session) => session,
            Err(e) => return error_json(&e),
        };
        session.provider_config_id = provider_id;
        session.model_id = model_id.trim().to_owned();
        let effort = session.params.reasoning_effort.clone().unwrap_or_default();
        if effective_effort(&state.settings, &session.provider_config_id, &effort).is_none() {
            session.params.reasoning_effort = None;
        }
        session.updated_at = now_ms();
        if let Err(e) = save_session(&state, &session).await {
            return error_json(&e);
        }
        session_reply(&state, &session)
    }

    /// 给**当前会话**设推理强度（`""` = 跟随 Provider 默认）。
    ///
    /// 不在该家候选集里的值直接拒：它会被原样下发成 `reasoning_effort`，服务端回 400 时界面
    /// 只能看到一句莫名其妙的话。
    pub async fn set_session_effort(
        this: Instance<Self>,
        session_id: String,
        effort: String,
    ) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        if running_ids(&state).contains(&session_id) {
            return error_json("这个会话正在回复，先停止再改推理强度");
        }
        let mut session = match load_session(&state, &session_id).await {
            Ok(session) => session,
            Err(e) => return error_json(&e),
        };
        let provider_id = resolve_for_session(
            &state.settings,
            &session.provider_config_id,
            &session.model_id,
        )
        .and_then(|r| r.conn.map(|c| c.provider_id))
        .unwrap_or_else(|| session.provider_config_id.clone());
        let options = effort_options(&state.settings, &provider_id);
        let effort = effort.trim().to_owned();
        if !effort.is_empty() && !options.iter().any(|v| v == &effort) {
            let list = if options.is_empty() {
                "无".to_owned()
            } else {
                options.join(" / ")
            };
            return error_json(&format!("这个模型服务不支持这个推理强度：{}（可选：{}）", effort, list));
        }
        session.params.reasoning_effort = if effort.is_empty() { None } else { Some(effort) };
        session.updated_at = now_ms();
        if let Err(e) = save_session(&state, &session).await {
            return error_json(&e);
        }
        session_reply(&state, &session)
    }

    /// 置顶 / 归档（`None` = 不改动那一项）。
    ///
    /// 置顶的**排序在界面侧做**（`sessions()` 回包里带 `pinned`）：改 `list_sessions` 的 SQL
    /// 会同时改变 CLI 与桌面端的顺序，那是另一个决定。
    ///
    /// 不动 `updated_at`：置顶 / 归档不是对话活动，跟着改会让会话在时间分组里跳位。
    pub async fn update_session_flags(
        this: Instance<Self>,
        session_id: String,
        pinned: Option<bool>,
        archived: Option<bool>,
    ) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let mut session = match load_session(&state, &session_id).await {
            Ok(session) => session,
            Err(e) => return error_json(&e),
        };
        if let Some(pinned) = pinned {
            session.pinned = pinned;
        }
        if let Some(archived) = archived {
            session.archived = archived;
        }
        if let Err(e) = save_session(&state, &session).await {
            return error_json(&e);
        }
        session_reply(&state, &session)
    }

    /// 检索消息（会话内 / 跨会话，keyset 游标翻页）。
    ///
    /// 直接调 core 的 `SessionRepo::search_messages`（桌面端 `cmd_search_messages` 用的也是它）：
    /// 不在这边另写一份 LIKE / FTS 查询 —— 命中片段怎么截、哪些消息算可见，那是 core 的口径。
    ///
    /// `cursor` 是上一页回包的 `nextCursor`（`{ timestamp, rowid }`）：TS 侧只能给标量，所以用
    /// JSON 字符串传。坏游标一律报错、不静默从头查 —— 那会把第一页当成下一页，用户只看到重复结果。
    /// 换关键词 / 范围 / 角色必须从首页重查（游标是「上一页最后一条」的位置，条件一变就指到别处）。
    ///
    /// `role` 的口径照 core：`None` 只含 `user` / `assistant`（工具行要显式传 `tool`）。
    pub async fn search_messages(
        this: Instance<Self>,
        query: String,
        session_id: Option<String>,
        role: Option<String>,
        cursor: Option<String>,
    ) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        // 空关键词不是「没结果」而是没意义的检索：回空表，不报错也不查库
        if query.trim().is_empty() {
            return serde_json::json!({ "ok": true, "items": [], "hasMore": false, "nextCursor": null })
                .to_string();
        }
        let cursor = match parse_search_cursor(cursor.as_deref()) {
            Ok(cursor) => cursor,
            Err(e) => return error_json(&e),
        };
        let repo = state.db.repo.clone();
        match state
            .rt
            .spawn(async move {
                repo.search_messages(
                    &query,
                    session_id.as_deref(),
                    role.as_deref(),
                    SEARCH_LIMIT,
                    cursor,
                )
                .await
            })
            .await
        {
            Ok(Ok(page)) => serde_json::json!({
                "ok": true,
                "items": page
                    .items
                    .iter()
                    .map(|item| serde_json::json!({
                        "id": item.id,
                        "sessionId": item.session_id,
                        "role": item.role,
                        "text": item.text,
                        "timestamp": item.timestamp,
                        "sessionTitle": item.session_title,
                        "workspace": item.workspace,
                        "toolName": item.tool_name,
                    }))
                    .collect::<Vec<_>>(),
                "hasMore": page.has_more,
                "nextCursor": page.next_cursor,
            })
            .to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("检索失败: {}", e)),
        }
    }

    /// 改会话标题。
    ///
    /// **不动 `updated_at`**：重命名不是对话活动，跟着改会让会话在列表里跳位、也会把时间分组算错。
    pub async fn rename_session(this: Instance<Self>, session_id: String, title: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let title = match normalize_title(&title) {
            Ok(title) => title,
            Err(e) => return error_json(&e),
        };
        let mut session = match load_session(&state, &session_id).await {
            Ok(session) => session,
            Err(e) => return error_json(&e),
        };
        session.title = title;
        if let Err(e) = save_session(&state, &session).await {
            return error_json(&e);
        }
        session_reply(&state, &session)
    }

    /// 给会话换工作目录（**只允许在会话开始之前**：0 条消息）。
    ///
    /// 为什么不是随时可改：目录同时决定工具的沙盒根、系统提示词里的路径与项目规则
    /// （`AGENTS.md`）从哪注入 —— 会话一旦跑过工具，换根就是让两半对话对不上（见
    /// `workspace_change_block`）。校验与判定都在这一层（界面只负责填，不自己比阈值）。
    ///
    /// **不动 `updated_at`**（与改标题同）：换目录不是对话活动，跟着改会让会话在侧栏跳位。
    pub async fn set_workspace(this: Instance<Self>, session_id: String, workspace: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        // 正在回复时拒：`send` 先占 `running` 再落用户消息，这一小段窗口里「0 条消息」也会成立 ——
        // 不拦就可能在一轮对话刚开始时换掉沙盒根
        if running_ids(&state).contains(&session_id) {
            return error_json("这个会话正在回复，等这一轮结束（或先停止）再换目录");
        }
        let dir = match host_settings::normalize_workspace(&workspace) {
            Ok(dir) if dir.is_empty() => return error_json("工作目录不能为空"),
            Ok(dir) => dir,
            Err(e) => return error_json(&e),
        };
        let mut session = match load_session(&state, &session_id).await {
            Ok(session) => session,
            Err(e) => return error_json(&e),
        };
        let count = {
            let repo = state.db.repo.clone();
            let sid = session.id.clone();
            match state.rt.spawn(async move { repo.message_count(&sid).await }).await {
                Ok(Ok(count)) => count,
                Ok(Err(e)) => return error_json(&e),
                Err(e) => return error_json(&format!("读取消息条数失败：{}", e)),
            }
        };
        if let Some(reason) = workspace_change_block(count) {
            return error_json(&reason);
        }
        // 目录没变：只回一份最新视图（不必写库，也不必碰提示词）
        if session.workspace.as_deref().map(str::trim) == Some(dir.as_str()) {
            return session_reply(&state, &session);
        }
        let old_workspace = session.workspace.clone().unwrap_or_default();
        if let Some(prompt) = rewritten_system_prompt(
            &session.system_prompt,
            &old_workspace,
            &dir,
            allow_env_of(&state.settings),
        ) {
            session.system_prompt = prompt;
        }
        session.workspace = Some(dir);
        if let Err(e) = save_session(&state, &session).await {
            return error_json(&e);
        }
        session_reply(&state, &session)
    }

    /// 列一个目录（侧栏只读文件树的数据源）。
    ///
    /// `path` 相对**会话工作目录**（`''` = 根），与本端工具的相对路径同口径；根依次取会话自己
    /// 的目录 → 端级设置 → 用户主目录（`workspace_of`，与 `send` 交给引擎的沙盒根同一份）。
    ///
    /// ⚠️ 只读也要过闸：这是把目录内容露给界面的一道口子 —— 路径归一化（吃掉 `..`）与「必须仍在
    /// 根之下」（软链指到外面就 fail-closed）都与原生工具同一套实现，见 `list_dir_json`。
    pub async fn list_files(this: Instance<Self>, session_id: String, path: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let session = match load_session(&state, &session_id).await {
            Ok(session) => session,
            Err(e) => return error_json(&e),
        };
        // 会话记了自己的目录就现建一份安全策略（沙盒根 = 那个目录），与 `send` 里 `security` 的
        // 取舍逐字一致 —— 两处不一致会出现「树里看得见、工具读不到」这种自相矛盾
        let (root, security) = match session
            .workspace
            .as_deref()
            .map(str::trim)
            .filter(|dir| !dir.is_empty())
        {
            Some(dir) => (
                dir.to_owned(),
                security_of(
                    &state.settings,
                    dir,
                    state.skills_dir.clone(),
                    state.sandbox_ignore_rules.clone(),
                ),
            ),
            None => (state.workspace.clone(), state.security.clone()),
        };
        // 列目录是 IO：几百项的目录在慢盘上是几十毫秒，不能占着 NSH 引擎线程
        match state
            .rt
            .spawn_blocking(move || list_dir_json(&root, &path, &security))
            .await
        {
            Ok(Ok(value)) => value.to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("列目录失败: {}", e)),
        }
    }

    /// 删一个会话（消息随库级联删）。
    ///
    /// 正在回复的会话拒：引擎那一轮还在往里写，删到一半就是孤儿消息 + 一条「回复中」的幽灵会话。
    pub async fn delete_session(this: Instance<Self>, session_id: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        if running_ids(&state).contains(&session_id) {
            return error_json("这个会话正在回复，先停止再删除");
        }
        let repo = state.db.repo.clone();
        let sid = session_id.clone();
        match state
            .rt
            .spawn(async move { repo.delete_session(&sid).await })
            .await
        {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("删除会话失败：{}", e)),
        }
        summary(&state)
    }

    /// 把一条压缩摘要「转移到新对话」：以源会话为模板新建会话，把那条摘要**按值拷贝**成
    /// 新会话的第一条消息（新 id，不动源会话）。
    ///
    /// 与桌面端 `transferSummaryToNewSession` 同一口径：标题 / Provider / 模型 / 工作目录 /
    /// 系统提示词全部沿用源会话（搬的是上下文，不是换个环境重开）；置顶与归档不搬。
    /// 本路径不跑引擎，所以会话行与消息都得自己落库。
    ///
    /// 回包与其它会话写操作同形（`session` 是新会话视图）：界面拿它切过去，再按需 `open_session` 拉消息。
    pub async fn transfer_summary(
        this: Instance<Self>,
        session_id: String,
        message_id: String,
    ) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };

        let repo = state.db.repo.clone();
        let source_id = session_id.clone();
        let source = match state
            .rt
            .spawn(async move { repo.get_session(&source_id).await })
            .await
        {
            Ok(Ok(Some(session))) => session,
            Ok(Ok(None)) => return error_json("会话不存在（可能已被删除）"),
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("读取会话失败：{}", e)),
        };

        // 摘要可能落在尾部窗口之外：这里要的是「按 id 找到那一条」，所以整段读回来。
        // 只认 `role:'summary'` —— 别的角色的消息搬进新会话就是一条没头没尾的上下文。
        let repo = state.db.repo.clone();
        let wanted = message_id.clone();
        let found = match state
            .rt
            .spawn(async move {
                let messages = repo.get_messages(&session_id).await?;
                Ok::<Option<Message>, String>(
                    messages
                        .into_iter()
                        .find(|message| message.id == wanted && message.role == "summary"),
                )
            })
            .await
        {
            Ok(Ok(Some(message))) => message,
            Ok(Ok(None)) => return error_json("找不到这条摘要（可能已被删除或不是压缩产物）"),
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("读取消息失败：{}", e)),
        };

        let session = transferred_session(
            source,
            &format!("sess-{}", uuid::Uuid::new_v4()),
            now_ms(),
        );

        if let Err(e) = save_session(&state, &session).await {
            return error_json(&e);
        }

        // 按值拷贝：新 id（跨会话复用消息 id 会让「按 id 定位」在两条会话里都命中）
        let mut copy = found;
        copy.id = format!("msg-{}", uuid::Uuid::new_v4());
        let repo = state.db.repo.clone();
        let new_id = session.id.clone();
        match state
            .rt
            .spawn(async move { repo.append_messages(&new_id, &[copy]).await })
            .await
        {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("写入摘要失败：{}", e)),
        }

        session_reply(&state, &session)
    }

    /// 会话列表（库里已有的，按 `updated_at` 降序；`working` 是本进程的实时标记）。
    pub async fn sessions(this: Instance<Self>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let repo = state.db.repo.clone();
        let running = running_ids(&state);
        let rt = state.rt.handle().clone();
        match rt.spawn(async move { repo.list_sessions().await }).await {
            Ok(Ok(sessions)) => serde_json::json!({
                "ok": true,
                "sessions": sessions
                    .into_iter()
                    .map(|s| serde_json::json!({
                        "id": s.id,
                        "title": s.title,
                        "createdAt": s.created_at,
                        "updatedAt": s.updated_at,
                        "pinned": s.pinned,
                        "archived": s.archived,
                        "workspace": s.workspace,
                        "model": s.model_id,
                        "working": running.contains(&s.id),
                    }))
                    .collect::<Vec<_>>(),
            })
            .to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("读取会话列表失败: {}", e)),
        }
    }

    /// 打开（或新建）一个会话，连同消息一起返回。
    pub async fn open_session(this: Instance<Self>, session_id: Option<String>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };

        let id = session_id.unwrap_or_default();
        let existing = if id.is_empty() {
            None
        } else {
            let repo = state.db.repo.clone();
            let id_for_task = id.clone();
            match state
                .rt
                .spawn(async move { repo.get_session(&id_for_task).await })
                .await
            {
                Ok(Ok(session)) => session,
                Ok(Err(e)) => return error_json(&e),
                Err(e) => return error_json(&format!("读取会话失败: {}", e)),
            }
        };

        let session = match existing {
            Some(session) => {
                // 旧会话可能是别的 Provider 建的：会话记录才是权威（照 CLI `align_resources` 的结论，
                // 拿默认连接发会话里的模型名会静默发错）；对不上的在 `run_turn` 里统一对齐
                session
            }
            // 传了 id 但库里没有 = 已被删（或其他窗口删的）：**报错，不静默新建**
            // —— 否则「点一个已删的会话」会得到一条新会话，看上去就像删除没生效
            None if !id.is_empty() => return error_json("会话不存在（可能已被删除）"),
            None => {
                let session = new_session(
                    &format!("sess-{}", uuid::Uuid::new_v4()),
                    "新会话",
                    &state.provider,
                    state.demo,
                    &state.workspace,
                    &state.system_prompt,
                );
                let repo = state.db.repo.clone();
                let row = session.clone();
                match state.rt.spawn(async move { repo.upsert_session(&row).await }).await {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => return error_json(&e),
                    Err(e) => return error_json(&format!("新建会话失败: {}", e)),
                }
                session
            }
        };

        // 只回**尾部窗口**：历史全量搬过 IPC 会让长会话（几千条）点开就卡，更早的由
        // `older_messages` 按 keyset 游标往上补（桌面端 `get_message_page` 同一口径）。
        let repo = state.db.repo.clone();
        let id_for_task = session.id.clone();
        let page = match state
            .rt
            .spawn(async move {
                repo.get_message_page(&id_for_task, MESSAGE_PAGE_CHUNK, None)
                    .await
            })
            .await
        {
            Ok(Ok(page)) => page,
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("读取消息失败: {}", e)),
        };

        let mut reply = message_page_json(&page);
        if let Some(map) = reply.as_object_mut() {
            map.insert("ok".into(), Value::Bool(true));
            map.insert("demo".into(), Value::Bool(state.demo));
            map.insert("session".into(), session_view(&state, &session));
            map.insert(
                "working".into(),
                Value::Bool(running_ids(&state).contains(&session.id)),
            );
        }
        reply.to_string()
    }

    /// 更早一页消息（历史回补）：`before_rowid` 传上一页回的 `oldestRowid`（`null` = 尾部）。
    ///
    /// 只取原子页，不在这里做「补足到一屏」：行模型（连续工具合组 / 空正文不占行）只有
    /// `domain/message-rows.ts` 一份，TS 那边用 `buildRows` 算够不够 —— 在这里再算一遍就是
    /// 两份判据，两处一差就会出现「看着还有历史，滚上去却没东西」。
    pub async fn older_messages(
        this: Instance<Self>,
        session_id: String,
        before_rowid: Option<i64>,
        limit: Option<usize>,
    ) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let limit = limit.unwrap_or(MESSAGE_PAGE_CHUNK).clamp(1, 500);
        let repo = state.db.repo.clone();
        let page = match state
            .rt
            .spawn(async move {
                repo.get_message_page(&session_id, limit, before_rowid).await
            })
            .await
        {
            Ok(Ok(page)) => page,
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("读取更早的消息失败: {}", e)),
        };
        let mut reply = message_page_json(&page);
        if let Some(map) = reply.as_object_mut() {
            map.insert("ok".into(), Value::Bool(true));
        }
        reply.to_string()
    }
    /// 发一条消息：立刻返回，进度看事件（`run-end` 表示这一轮结束）。
    ///
    /// `attachments` 是 `attach_image` 回的那些 `attachment://` 引用：**只认本模块产出的引用**
    /// （别的 url 一律拒绝 —— 那等于给前端一个「让引擎读任意文件 / 任意远程地址」的口子），
    /// 且引用必须真有文件（死引用交给 Provider 只会得到一句「图片无法加载」）。
    pub async fn send(
        this: Instance<Self>,
        session_id: String,
        text: String,
        attachments: Option<Vec<String>>,
    ) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let store = AttachmentStore::new(&state.data_dir);
        let mut images = Vec::new();
        for url in attachments.unwrap_or_default() {
            let Some(name) = parse_ref(&url) else {
                return error_json(&format!("不认识的图片引用: {}", url));
            };
            if !store.root().join(name).is_file() {
                return error_json("图片已不在附件目录里（可能被清理过），请重新选一张");
            }
            images.push(url);
        }
        let text = text.trim().to_owned();
        if text.is_empty() && images.is_empty() {
            return error_json("消息为空");
        }
        // 只发了图：补一句提示（与桌面端 `buildUserContent` 同一句），标题也从它来
        let text = if text.is_empty() {
            if images.len() > 1 {
                format!("分析这 {} 张图片", images.len())
            } else {
                "分析这张图片".to_owned()
            }
        } else {
            text
        };
        {
            let mut running = match state.running.lock() {
                Ok(running) => running,
                Err(e) => return error_json(&e.to_string()),
            };
            if !running.insert(session_id.clone()) {
                return error_json("这个会话正在回复中");
            }
        }

        let st = state.clone();
        let sid = session_id.clone();
        // 用户消息与历史一起交给引擎：它落库（按 id upsert，历史不会重复）后开始跑
        let user = user_message(&text, &images);
        state.rt.spawn(async move {
            let result = run_turn(&st, &sid, user, text).await;
            if let Ok(mut running) = st.running.lock() {
                running.remove(&sid);
            }
            let line = match result {
                Ok(()) => serde_json::json!({ "kind": "run-end", "sessionId": sid }),
                Err(e) => serde_json::json!({ "kind": "run-end", "sessionId": sid, "error": e }),
            };
            let _ = st.tx.send(line.to_string());
        });

        serde_json::json!({ "ok": true }).to_string()
    }

    /// 把一张图落成附件，返回 `attachment://<sha256>.<ext>` 引用（`send` 的 `attachments` 传它）。
    ///
    /// 落盘走 core 的 `AttachmentStore::write`：与 data URL 外置共用同一条内容寻址路径，
    /// 所以库里只会留引用，引擎组装请求前再还原成真图。
    pub async fn attach_image(this: Instance<Self>, mime: String, bytes: Vec<u8>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        if bytes.len() > MAX_IMAGE_BYTES {
            return error_json(&format!("图片太大（最多 {} MB）", MAX_IMAGE_BYTES / 1024 / 1024));
        }
        let store = AttachmentStore::new(&state.data_dir);
        // 写盘不能占着 JS 线程：一张大图落盘在慢盘上是几十毫秒
        match state.rt.spawn_blocking(move || store.write(&mime, &bytes)).await {
            Ok(Ok(name)) => serde_json::json!({
                "ok": true,
                "url": format!("{}{}", ATTACHMENT_PREFIX, name),
            })
            .to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("落盘图片失败: {}", e)),
        }
    }

    /// 按**路径**把一张图落成附件（拖拽 / 粘贴文件管理器里复制的文件用），引用格式同 `attach_image`。
    ///
    /// 为什么由 Rust 读、而不是 TS 侧的 `fs/promises.readFile`：后者在任何宿主都要过
    /// `capabilities.fs.read`（`nsh test` 里直接被拒；真机靠 nsh.json 没写 capabilities 段默认全允许，
    /// 见 [sandbox-and-capabilities](https://nsh.dev/docs/sandbox-and-capabilities.md)），而这里只读
    /// **用户显式拖入 / 粘贴的那一个路径** —— 比给整个 app 开一个读根窄得多。
    /// 扩展名仍是白名单（`mime_for_ext`）：这条通道不能变成任意文件读取口。
    pub async fn attach_image_path(this: Instance<Self>, path: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let file = std::path::PathBuf::from(path);
        let ext = match file.extension().and_then(|e| e.to_str()) {
            Some(ext) => ext.to_ascii_lowercase(),
            None => return error_json("只能添加图片（文件没有扩展名）"),
        };
        let Some(mime) = mime_for_ext(&ext) else {
            return error_json(&format!("只能添加图片（不支持 .{}）", ext));
        };
        let store = AttachmentStore::new(&state.data_dir);
        let limit = MAX_IMAGE_BYTES;
        // 读与落盘都在 blocking 线程：8MB 的图在慢盘上是几十毫秒，不能占着 JS 线程
        match state
            .rt
            .spawn_blocking(move || -> Result<String, String> {
                // 先看大小再读：把 200MB 的文件读进内存再拒，等于白占一次内存
                let meta = std::fs::metadata(&file).map_err(|e| format!("读不到这个文件：{}", e))?;
                if !meta.is_file() {
                    return Err("只能添加文件，不能是目录".to_string());
                }
                if meta.len() as usize > limit {
                    return Err(format!("图片太大（最多 {} MB）", limit / 1024 / 1024));
                }
                let bytes = std::fs::read(&file).map_err(|e| format!("读不到这个文件：{}", e))?;
                store.write(mime, &bytes)
            })
            .await
        {
            Ok(Ok(name)) => serde_json::json!({
                "ok": true,
                "url": format!("{}{}", ATTACHMENT_PREFIX, name),
            })
            .to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("落盘图片失败: {}", e)),
        }
    }

    /// 读一个附件引用 → `data:` URL（本端没有桌面端的自定义协议，气泡里的历史图片只能这样显示）。
    ///
    /// 前端按附件名缓存结果：同一张图每条消息只搬一次。
    pub async fn read_attachment(this: Instance<Self>, url: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let Some(name) = parse_ref(&url) else {
            return error_json("不认识的图片引用");
        };
        let name = name.to_owned();
        let store = AttachmentStore::new(&state.data_dir);
        match state.rt.spawn_blocking(move || store.read_data_url(&name)).await {
            Ok(Ok(data_url)) => serde_json::json!({ "ok": true, "dataUrl": data_url }).to_string(),
            Ok(Err(e)) => error_json(&e),
            Err(e) => error_json(&format!("读取图片失败: {}", e)),
        }
    }

    /// 会话的上下文占用（压缩面板用）：token / 窗口 / 百分比 / 值不值得压。
    ///
    /// 口径全在 core（`context_tokens` = 最后一条带 `contextTokens` 或 `usage` 的消息）：
    /// 界面不自己算 —— 否则面板上那个数字与压缩闸用的那个会各有一套。
    pub async fn context(this: Instance<Self>, session_id: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let session = match load_session(&state, &session_id).await {
            Ok(session) => session,
            Err(e) => return error_json(&e),
        };
        let repo = state.db.repo.clone();
        let sid = session.id.clone();
        let messages = match state.rt.spawn(async move { repo.get_messages(&sid).await }).await {
            Ok(Ok(messages)) => messages,
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("读取消息失败: {}", e)),
        };
        let window = agent_compress::window_tokens_from_settings(&state.settings);
        let used = agent_compress::context_tokens(&messages);
        // 闸在 Rust：界面只按 `canCompress` / `reason` 摆按钮，不自己拿 0.4 去比
        let reason = compress_skip_reason(used, window);
        let mode = compress_mode_of(None, &state.settings).unwrap_or(CompressMode::Ai);
        serde_json::json!({
            "ok": true,
            "sessionId": session.id,
            "tokens": used,
            "tokensText": used.map(agent_compress::format_tokens),
            "windowTokens": window,
            "windowText": agent_compress::format_tokens(window),
            "percent": used.map(|n| agent_compress::context_percent(n, window)),
            "canCompress": reason.is_none(),
            "reason": reason,
            "mode": mode.as_str(),
        })
        .to_string()
    }

    /// 压缩这个会话的上下文（手动触发）。
    ///
    /// 判据 / 切片 / 摘要 / 落库形状全在 `virlen_core::agent::compress`（与桌面端
    /// `cmd_compress_context`、CLI `compress_session` 同一实现），本端只补三条约定：
    /// - **正在回复时拒**：那一轮还在往历史里写，压到一半会留下两份互相踩的 summary；
    /// - **占用 < 40% 拒**（与桌面 token 环 / CLI 同一条闸）：白烧一次模型调用；
    /// - `outcome` 区分 `done` / `skipped` / `cancelled` —— 后两者不是失败，界面不该弹错误条。
    pub async fn compress(this: Instance<Self>, session_id: String, mode: Option<String>) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        if running_ids(&state).contains(&session_id) {
            return error_json("这个会话正在回复，先停止再压缩");
        }
        let session = match load_session(&state, &session_id).await {
            Ok(session) => session,
            Err(e) => return error_json(&e),
        };
        // 压缩必须基于**全量历史**（不是尾窗）：摘要要把整段历史压成一条
        let repo = state.db.repo.clone();
        let sid = session.id.clone();
        let messages = match state.rt.spawn(async move { repo.get_messages(&sid).await }).await {
            Ok(Ok(messages)) => messages,
            Ok(Err(e)) => return error_json(&e),
            Err(e) => return error_json(&format!("读取消息失败: {}", e)),
        };
        let window = agent_compress::window_tokens_from_settings(&state.settings);
        let used = agent_compress::context_tokens(&messages);
        if let Some(reason) = compress_skip_reason(used, window) {
            return serde_json::json!({ "ok": true, "outcome": "skipped", "reason": reason })
                .to_string();
        }
        let mode = match compress_mode_of(mode.as_deref(), &state.settings) {
            Ok(mode) => mode,
            Err(e) => return error_json(&e),
        };
        // 连接取会话自己记的那一对（与 `run_turn` 同口径）：本端不另立一套选模型的规则
        let conn = session_connection(&state, &session);
        // `ai` 摘要需要真 Provider：工厂与聊天同一个（gemini 一类桥接协议会得到一条可读的失败）
        let provider_obj: Option<Box<dyn Provider>> = match mode {
            CompressMode::Ai => {
                let provider = HostFactory { demo: state.demo }.create(&conn);
                // 重试次数同聊天：AI 摘要也是一次模型请求，上游抖一下不该直接失败
                provider.set_retry_count(retry_count_from_map(&state.settings));
                Some(provider)
            }
            CompressMode::Raw => None,
        };
        // 占位 + 取消令牌（同一会话只跑一次）。用户点「停止」后 `cancel_compress` 置位，
        // provider 那次请求的 `select!` 立即返回（raw 纯本地，本来就不会卡）。
        let slot = match state.engine.begin_compress(&session.id) {
            Ok(slot) => slot,
            Err(e) => return error_json(&e),
        };
        let cancel = slot.token();
        // 图片引用还原：库里只有 `attachment://` 引用，上游拿到这个私有协议只会 400。
        // 只还原**这次发给模型的那份副本**，且 `raw` 不还原（纯本地渲染、不发出去）。
        let resolved;
        let input_messages: &[Message] = if mode == CompressMode::Ai {
            let mut copy = messages.clone();
            AttachmentStore::new(&state.data_dir).resolve_messages(&mut copy);
            resolved = copy;
            &resolved
        } else {
            &messages
        };
        let started = now_ms();
        let out = match agent_compress::compress(
            CompressInput {
                mode,
                session: &session,
                messages: input_messages,
                tool_defs: &state.tool_defs,
                provider: provider_obj.as_deref(),
                // 插件要知道「这次压缩发到哪个端点」（不含 apiKey）
                hook_provider: match mode {
                    CompressMode::Ai => ProviderFacts::safe(&conn),
                    CompressMode::Raw => Default::default(),
                },
            },
            &cancel,
        )
        .await
        {
            Ok(out) => out,
            // 取消不是失败：用 core 的统一文案（前端靠它把「已取消」从「失败」里分出来）
            Err(_) if cancel.is_cancelled() => {
                return serde_json::json!({
                    "ok": true,
                    "outcome": "cancelled",
                    "reason": agent_compress::MSG_COMPRESS_CANCELLED,
                })
                .to_string()
            }
            Err(e) => return error_json(&e),
        };
        let elapsed_ms = now_ms() - started;
        // AI 摘要那次请求的传输侧事实（raw 没有 provider → 未采集）
        let request_metrics = provider_obj.as_ref().and_then(|p| p.take_request_metrics());
        // 先落库、再让界面报成功（与引擎「先落库再 emit」同一条口径）
        let repo = state.db.repo.clone();
        let sid = session.id.clone();
        let summary_message = out.message.clone();
        match state
            .rt
            .spawn(async move { repo.append_messages(&sid, &[summary_message]).await })
            .await
        {
            Ok(Ok(())) => {}
            Ok(Err(e)) => return error_json(&format!("压缩结果落库失败: {}", e)),
            Err(e) => return error_json(&format!("压缩结果落库失败（任务结束）: {}", e)),
        }
        // 遮罩记录：区间 = 这次压缩实际盖掉的那一段（与 `compress` 内部同源）。
        // 写失败不影响本次压缩：下次请求回退到「最后一条 summary」切片。
        let slice = agent_compress::compress_slice(&messages);
        if let (Some(first), Some(last)) = (slice.first(), slice.last()) {
            let repo = state.db.repo.clone();
            let (sid, first, last, summary_id) = (
                session.id.clone(),
                first.id.clone(),
                last.id.clone(),
                out.message.id.clone(),
            );
            match state
                .rt
                .spawn(async move { repo.record_compaction(&sid, &first, &last, &summary_id).await })
                .await
            {
                Ok(Ok(())) => {}
                Ok(Err(e)) => eprintln!("[session_db] 写入压缩记录失败（按旧规则切片）: {}", e),
                Err(e) => eprintln!("[session_db] 写入压缩记录失败（任务结束）: {}", e),
            }
        }
        // 记账：AI 摘要是一次真实消费（kind = compress，与桌面 / CLI 同一口径）；raw 没有模型调用
        if let Some(llm) = &out.llm {
            usage::record_usage(
                state.db.repo.as_ref(),
                &session.id,
                &session,
                &conn.provider_type,
                &conn.provider_id,
                "compress",
                None,
                None,
                Some(llm.usage.clone()),
                llm.estimated,
                Some(llm.duration_ms),
                request_metrics,
            )
            .await;
        }
        serde_json::json!({
            "ok": true,
            "outcome": "done",
            "mode": out.mode.as_str(),
            "beforeText": used.map(agent_compress::format_tokens),
            "beforePercent": used.map(|n| agent_compress::context_percent(n, window)),
            "afterText": agent_compress::format_tokens(out.context_tokens),
            "afterPercent": agent_compress::context_percent(out.context_tokens, window),
            "omittedChars": out.omitted_chars,
            // 压缩不删消息：库里是「原历史 + 这条 summary」，请求组装时才按最后一条 summary 切片
            "messageCount": messages.len() + 1,
            "elapsedMs": elapsed_ms,
            "usageText": out
                .llm
                .as_ref()
                .map(|llm| agent_compress::format_tokens(llm.usage.total_tokens)),
            "estimated": out.llm.as_ref().map(|llm| llm.estimated),
            "message": out.message,
        })
        .to_string()
    }

    /// 取消正在跑的压缩（没有则 `cancelled:false`）。返回是否命中 —— 界面只在命中时提示「已取消」。
    ///
    /// 压缩是**旁路能力**，没有 run：令牌在引擎的 `compress_cancels` 表里，与 `cancel()` 的
    /// `active_cancels` 是两张表（见 `AgentEngine::begin_compress`）。
    pub fn cancel_compress(&mut self, session_id: String) -> String {
        match self.state_of() {
            Ok(state) => serde_json::json!({
                "ok": true,
                "cancelled": state.engine.cancel_compress(&session_id),
            })
            .to_string(),
            Err(e) => error_json(&e),
        }
    }

    /// 停止这一轮（引擎侧取消：工具执行与模型流都会收到）。
    pub fn cancel(&mut self, session_id: String) -> String {
        match self.state_of() {
            Ok(state) => {
                state.engine.cancel(&session_id);
                if let Ok(mut running) = state.running.lock() {
                    running.remove(&session_id);
                }
                serde_json::json!({ "ok": true }).to_string()
            }
            Err(e) => error_json(&e),
        }
    }

    /// 回执一次用户交互（审批卡）：`value` 是 JSON 字符串，形如 `{"value":"允许"}`。
    pub async fn answer(this: Instance<Self>, request_id: String, value: String) -> String {
        let state = match this.with(|h| h.state_of()) {
            Ok(state) => state,
            Err(e) => return error_json(&e),
        };
        let payload: Value = match serde_json::from_str(&value) {
            Ok(payload) => payload,
            Err(e) => return error_json(&format!("回执不是合法 JSON: {}", e)),
        };
        let bridge = state.bridge.clone();
        match state
            .rt
            .spawn(async move {
                handle_user_interaction_response(&bridge, &request_id, payload).await
            })
            .await
        {
            Ok(()) => serde_json::json!({ "ok": true }).to_string(),
            Err(e) => error_json(&format!("回执失败: {}", e)),
        }
    }

    /// 订阅事件行（JSON）。返回的句柄交给 `removeListener`。
    pub fn on_event(&mut self, #[args(line)] listener: Callback<String>) -> u64 {
        self.listeners.push(Some(listener));
        (self.listeners.len() - 1) as u64
    }

    /// 注销 `onEvent` 的订阅。重复注销无副作用。
    pub fn remove_listener(&mut self, id: u64) {
        if let Some(slot) = self.listeners.get_mut(id as usize) {
            *slot = None;
        }
    }
}

// ==================== 一轮对话 ====================

async fn run_turn(state: &Arc<HostState>, session_id: &str, user: Message, text: String) -> Result<(), String> {
    let repo = state.db.repo.clone();
    let sid = session_id.to_owned();
    let mut session = repo
        .get_session(&sid)
        .await?
        .ok_or_else(|| "会话不存在（可能已被删除）".to_owned())?;
    let history = repo.get_messages(&sid).await?;

    // 标题：首轮（还没有历史）才用首行覆盖；已有标题的不动
    if history.is_empty() && (session.title.trim().is_empty() || session.title == "新会话") {
        session.title = title_of(&text);
    }
    // 工作目录取自**会话自己**记的那一份（桌面端 `securityService.getWorkspace(sessionId)` 同一口径），
    // 没记（导入的会话 / 早先没选目录）才回退端级。目录后来被删掉**不拦本轮** —— 与 CLI
    // `resolve_workspace` 同一条取舍：工具会给出可读错误，拦在发消息之前只会像功能坏了。
    let workspace = session
        .workspace
        .as_deref()
        .map(str::trim)
        .filter(|dir| !dir.is_empty())
        .map(str::to_owned);
    session.updated_at = now_ms();
    if session.system_prompt.trim().is_empty() {
        // 空提示词按**这个会话**的目录生成：拿端级那份会让提示词里的路径与沙盒根对不上
        session.system_prompt = match &workspace {
            Some(dir) => system_prompt_of(dir, allow_env_of(&state.settings)),
            None => state.system_prompt.clone(),
        };
    }
    // 连接取自**会话自己**记的 `(provider, model)`（桌面端的模型就是会话级的）；对不上（Provider 被删
    // / 停用 / 演示期建的会话还写着 "demo"）才回退端级默认，并把对齐结果回写会话 —— 否则下一轮
    // 还会拿着一个不存在的连接去发请求，而界面上看不出任何原因。
    let resolved = if state.demo {
        state.provider.clone()
    } else {
        resolve_for_session(&state.settings, &session.provider_config_id, &session.model_id)
            .unwrap_or_else(|| state.provider.clone())
    };
    if let Some(conn) = &resolved.conn {
        if resolved.model_id.trim().is_empty() {
            return Err("没有可选模型：这个 Provider 没配模型，也没有默认模型".to_owned());
        }
        session.provider_config_id = conn.provider_id.clone();
        session.model_id = resolved.model_id.clone();
    }
    let effort = effective_effort(
        &state.settings,
        &session.provider_config_id,
        session.params.reasoning_effort.as_deref().unwrap_or(""),
    );

    let mut messages = history;
    messages.push(user);

    let conn = resolved.conn.clone().unwrap_or_else(demo_connection);

    let max_tool_rounds = host_settings::max_tool_rounds_of(&state.settings);
    let max_iterations = host_settings::max_iterations_of(&state.settings);
    let max_tokens = host_settings::max_tokens_of(&state.settings);

    let options = SendMessageOptions {
        session,
        messages,
        provider: Some(conn),
        tool_defs: state.tool_defs.clone(),
        enable_tools: true,
        max_tokens: Some(max_tokens),
        resume_from_snapshot: None,
        reasoning_effort: effort,
        max_tool_rounds,
        iteration_goal: None,
        max_iterations,
        session_id: sid.clone(),
        // 缺了它原生工具会去等一个不存在的 JS 宿主并永久挂起。
        // 会话记了自己的目录就现建一份（沙盒根 / 相对路径都按它算），没记才用端级那份。
        security: Some(match &workspace {
            Some(dir) => security_of(
                &state.settings,
                dir,
                state.skills_dir.clone(),
                state.sandbox_ignore_rules.clone(),
            ),
            None => state.security.clone(),
        }),
        trace_id: None,
    };

    state.engine.send_message(options).await
}

/// 读一条会话（给写会话的两个方法共用；错误文案直接拿去回给界面）。
async fn load_session(state: &Arc<HostState>, session_id: &str) -> Result<Session, String> {
    let repo = state.db.repo.clone();
    let sid = session_id.to_owned();
    match state.rt.spawn(async move { repo.get_session(&sid).await }).await {
        Ok(Ok(Some(session))) => Ok(session),
        Ok(Ok(None)) => Err("会话不存在（可能已被删除）".to_owned()),
        Ok(Err(e)) => Err(e),
        Err(e) => Err(format!("读取会话失败：{}", e)),
    }
}

async fn save_session(state: &Arc<HostState>, session: &Session) -> Result<(), String> {
    let repo = state.db.repo.clone();
    let row = session.clone();
    match state.rt.spawn(async move { repo.upsert_session(&row).await }).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(e),
        Err(e) => Err(format!("保存会话失败：{}", e)),
    }
}

/// 会话标题的归一与校验（空标题在侧栏就是一条认不出来的行）。
const MAX_TITLE_CHARS: usize = 200;
fn normalize_title(raw: &str) -> Result<String, String> {
    let title = raw.trim();
    if title.is_empty() {
        return Err("标题不能为空".to_owned());
    }
    // 按字符数（不是字节）：中文标题按 UTF-8 字节算会被莫名截到很短
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(format!("标题太长（最多 {} 字）", MAX_TITLE_CHARS));
    }
    Ok(title.to_owned())
}

/// 「会话已经开始、目录不能再改」的理由（`None` = 还没开始，可以改）。
///
/// 桌面端与 CLI 的目录都是**创建会话时**定下的：桌面端工具栏只在没有会话时可改
/// （`WorkspaceDisplay` → `selectedWorkspace`）、CLI `resolve_workspace` 记录非空就与
/// `--workspace` 报错。本端把「等价于创建时」的窗口划在 0 条消息。
fn workspace_change_block(message_count: i64) -> Option<String> {
    (message_count > 0).then(|| {
        format!(
            "这个会话已经开始了（{} 条消息）：工作目录在会话开始时定下，之后不能再改 —— 要换目录请新建对话",
            message_count
        )
    })
}

/// 换目录后要不要重写系统提示词（`None` = 不动）。
///
/// 判据是「当前提示词就是旧目录的自动提示词」（或还空着）：那说明它从没被人改过，
/// 不跟着换的话提示词里的「Current working directory」与项目规则会停在旧目录。
/// 定制过的提示词**一律不动** —— 那可能是 Agent 带来的，换目录不该悄悄覆盖它。
fn rewritten_system_prompt(
    current: &str,
    old_workspace: &str,
    new_workspace: &str,
    allow_env: bool,
) -> Option<String> {
    let current = current.trim();
    if !current.is_empty() && current != system_prompt_of(old_workspace, allow_env).trim() {
        return None;
    }
    Some(system_prompt_of(new_workspace, allow_env))
}

/// 翻页游标：缺省 / 空串 = 首页；坏 JSON 报错 —— 静默当成首页会把第一页当成下一页，只看到重复结果。
fn parse_search_cursor(raw: Option<&str>) -> Result<Option<SearchCursor>, String> {
    match raw.map(str::trim).filter(|raw| !raw.is_empty()) {
        Some(raw) => serde_json::from_str::<SearchCursor>(raw)
            .map(Some)
            .map_err(|e| format!("翻页游标无法解析: {}", e)),
        None => Ok(None),
    }
}

/// 压缩方式：显式传值必须认识（不认识就报错，不静默落回默认），不传取设置里的
/// `contextCompressMode` —— 与桌面端 / CLI 读**同一个键**；设置里也没有时按桌面端口径 `ai`。
fn compress_mode_of(
    raw: Option<&str>,
    settings: &Map<String, Value>,
) -> Result<CompressMode, String> {
    match raw.map(str::trim).filter(|raw| !raw.is_empty()) {
        Some(raw) => CompressMode::parse(raw).ok_or_else(|| format!("未知的压缩方式: {}", raw)),
        None => Ok(settings
            .get("contextCompressMode")
            .and_then(Value::as_str)
            .and_then(CompressMode::parse)
            .unwrap_or(CompressMode::Ai)),
    }
}

/// 「值不值得压」的拦截理由（`None` = 放行）。
///
/// 与桌面 token 环（`ratio < COMPRESS_MIN_RATIO`）和 CLI `compress_session` 同一条闸；
/// 「还没有用量数据」同样拦 —— 没有数据就不该假设上下文快满了。
/// 句子照抄 CLI：两处对同一个用户说同一件事，措辞分叉只会让人以为是两个问题。
fn compress_skip_reason(used: Option<i64>, window: i64) -> Option<String> {
    if agent_compress::should_compress(used, window) {
        return None;
    }
    Some(match used {
        Some(n) => format!(
            "当前上下文很充裕（{}%，{} / {}），无需压缩",
            agent_compress::context_percent(n, window),
            agent_compress::format_tokens(n),
            agent_compress::format_tokens(window)
        ),
        None => "该会话还没有用量数据（先发一条消息），暂时无法判断上下文占用".to_owned(),
    })
}

fn running_ids(state: &HostState) -> HashSet<String> {    state
        .running
        .lock()
        .map(|running| running.clone())
        .unwrap_or_default()
}

fn summary(state: &HostState) -> String {
    serde_json::json!({
        "ok": true,
        "dbPath": state.data_dir.join("virlen.db").to_string_lossy(),
        // 数据根与来源：界面要说清「数据在哪儿、和桌面端是不是同一份」
        "dataDir": state.data_dir.to_string_lossy(),
        "shared": state.shared,
        "demo": state.demo,
        "workspace": state.workspace,
        "providerName": state.provider.provider_name,
        "model": if state.demo { "demo".to_owned() } else { state.provider.model_id.clone() },
    })
    .to_string()
}

/// 设置快照（引擎键的有效值 + 三个数据字段）。
///
/// `running` 由这里算而不是界面自己拼：禁用输入区的判据必须与「引擎会不会拒」同源，
/// 否则会出现「按钮能点、点了报错」那个观感。
fn settings_json(state: &HostState) -> Value {
    let mut snapshot = host_settings::snapshot(&state.settings);
    if let Some(map) = snapshot.as_object_mut() {
        map.insert(
            "dataDir".into(),
            Value::String(state.data_dir.to_string_lossy().into_owned()),
        );
        map.insert("shared".into(), Value::Bool(state.shared));
        // 共库时它是「桌面端是不是又开起来了」—— 面板据此报警（开的时候桌面端肯定不在）
        map.insert("desktopRunning".into(), Value::Bool(desktop_app_running()));
        map.insert("running".into(), Value::Bool(!running_ids(state).is_empty()));
    }
    snapshot
}

// ==================== 工作区文件树（只读列目录） ====================

/// 相对路径归一化：`\\` → `/`，吃掉空段与 `.`，`..` 弹一级。
///
/// 与桌面端 `virlen-remote` 的 `normalizeRelPath` 同语义：**相对根**归一化，`../x` 弹到根
/// 就停在根，不会真往上一级走。少了这一步，`a/../..` 这类输入只能靠 realpath 兜底，
/// 而 realpath 在目录不存在时什么也返回不了。
fn normalize_rel_path(input: &str) -> String {
    let raw = input.replace('\\', "/");
    let mut out: Vec<&str> = Vec::new();
    for segment in raw.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out.join("/")
}

/// 错误文案里的路径写法：根就叫 `/`（界面上根的位置显示的就是这个名字）。
fn rel_label(rel: &str) -> String {
    if rel.is_empty() {
        "/".to_owned()
    } else {
        format!("/{rel}")
    }
}

/// 一条目录项的中间形态（排序在 JSON 之前做，字段才拆得开）。
struct DirEntryView {
    name: String,
    is_dir: bool,
    size: u64,
    mtime_ms: Option<u64>,
}

/// 列目录并按界面的口径排好序（目录在前、名字不区分大小写）。
///
/// 抽成自由函数是为了能在单测里直接调（`Instance` 拉不起来）；它不做「哪个会话」的判断 ——
/// 根与安全策略都由调用方给进来。
fn list_dir_json(root: &str, rel_path: &str, security: &NativeToolSecurity) -> Result<Value, String> {
    if root.trim().is_empty() {
        return Err("这个会话没有工作目录：先选一个目录再浏览".to_owned());
    }
    let rel = normalize_rel_path(rel_path);
    let resolved = resolve_safe_path(&rel, "r", security)?;
    // 归一化只吃掉 `..`；根是软链、或路径中间有一段指向外面时，还是得比一次真实路径
    let canon_root = canonicalize_path(Path::new(root));
    let canon_target = canonicalize_path(Path::new(&resolved));
    if !root_contains_path(&canon_root, &canon_target) {
        return Err(format!("不在工作目录内：{}", rel_label(&rel)));
    }
    if !canon_target.exists() {
        return Err(format!("目录不存在：{}", rel_label(&rel)));
    }
    if !canon_target.is_dir() {
        return Err(format!("不是文件夹：{}", rel_label(&rel)));
    }

    let dir = std::fs::read_dir(&canon_target).map_err(|e| format!("读不到这个目录：{}", e))?;
    let mut all: Vec<DirEntryView> = Vec::new();
    for entry in dir {
        // 单个条目读不出来（权限 / 竞态中被删）不该把整页打断：跳过它，剩下的照列
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.is_empty() || name == "." || name == ".." {
            continue;
        }
        // metadata 跟着软链走：软链指向目录时就该显示成能展开的目录（真展开时上面那道
        // realpath 会拦住「指到根外面」的那一支）
        let meta = entry.metadata().ok();
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        all.push(DirEntryView {
            name,
            is_dir,
            size: if is_dir {
                0
            } else {
                meta.as_ref().map(|m| m.len()).unwrap_or(0)
            },
            mtime_ms: meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64),
        });
    }
    all.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    let total = all.len();
    all.truncate(FILE_LIST_MAX_ENTRIES);
    let truncated = total > all.len();
    let entries: Vec<Value> = all
        .into_iter()
        .map(|entry| {
            let mut item = serde_json::json!({
                "name": entry.name,
                "isDir": entry.is_dir,
                "size": entry.size,
            });
            if let Some(ms) = entry.mtime_ms {
                item["mtimeMs"] = Value::from(ms);
            }
            item
        })
        .collect();
    let mut out = serde_json::json!({
        "ok": true,
        "relPath": rel,
        // 桌面端协议回的是同一个字段（根目录时就是根本身），界面拿它显示「这份树是哪棵」      
        "absPath": canon_target.to_string_lossy().replace('\\', "/"),
        "entries": entries,
    });
    if truncated {
        out["truncated"] = Value::Bool(true);
        out["total"] = Value::from(total);
    }
    Ok(out)
}

fn error_json(message: &str) -> String {
    serde_json::json!({ "ok": false, "error": message }).to_string()
}

/// 一页消息的对外字段（`open_session` / `older_messages` 共用）。
///
/// 名字是 TS 契约：少一个 `hasMore`，界面就永远不出现「加载更早」（store 当成到底了）；
/// 所以两处命令共用这一份，不各写一遍。
fn message_page_json(page: &MessagePage) -> Value {
    serde_json::json!({
        "messages": page.messages,
        "hasMore": page.has_more,
        "oldestRowid": page.oldest_rowid,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use virlen_core::session_db::{SettingsRepo, SqliteSettingsRepo};

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("virlen-nsh-{}-{}", tag, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// 造一份「桌面端的库」：只有 `app_settings` 一张表，绝不跑 core 的迁移
    fn source_db(dir: &Path, rows: &[(&str, &str)]) -> PathBuf {
        let path = dir.join("src.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(
            "CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL);",
        )
        .unwrap();
        for (key, value) in rows {
            conn.execute(
                "INSERT INTO app_settings (key, value, updated_at) VALUES (?1, ?2, 0)",
                rusqlite::params![key, value],
            )
            .unwrap();
        }
        path
    }

    /// 目标（本机）库：同样是空表，后续由 `SqliteSettingsRepo` 写
    fn dst_repo(dir: &Path) -> SqliteSettingsRepo {
        let conn = Connection::open(dir.join("dst.db")).unwrap();
        conn.execute_batch(
            "CREATE TABLE app_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL, updated_at INTEGER NOT NULL);",
        )
        .unwrap();
        SqliteSettingsRepo::new(Arc::new(Mutex::new(conn)))
    }

    /// 「转移到新对话」只换身份，不换模板：Provider / 模型 / 提示词 / 目录 / Agent 全沿，
    /// 置顶与归档不沿（新会话从空白开始）。
    #[test]
    fn transferred_session_keeps_the_template_and_drops_placement() {
        let resolved = Resolved {
            conn: None,
            model_id: "m1".to_owned(),
            provider_name: "DeepSeek".to_owned(),
        };
        let mut source = new_session(
            "sess-old",
            "会话二",
            &resolved,
            false,
            "E:\\code\\virlen",
            "你是助手",
        );
        source.pinned = true;
        source.archived = true;
        source.tags = vec!["a".to_owned()];
        source.agent_id = Some("agent-1".to_owned());
        source.allowed_tools = Some(vec!["read_file".to_owned()]);
        source.messages = vec![Message {
            id: "m".to_owned(),
            role: "summary".to_owned(),
            content: serde_json::json!("摘要"),
            ..Message::default()
        }];

        let next = transferred_session(source, "sess-new", 1234);
        assert_eq!(next.id, "sess-new");
        assert_eq!(next.created_at, 1234);
        assert_eq!(next.updated_at, 1234);
        assert_eq!(next.title, "会话二");
        assert_eq!(next.model_id, "m1");
        assert_eq!(next.system_prompt, "你是助手");
        assert_eq!(next.workspace.as_deref(), Some("E:\\code\\virlen"));
        assert_eq!(next.agent_id.as_deref(), Some("agent-1"));
        assert_eq!(next.allowed_tools.as_deref(), Some(&["read_file".to_owned()][..]));
        // 位置 / 归档 / 标签不搬，消息清空（摘要另走 `append_messages`）
        assert!(!next.pinned);
        assert!(!next.archived);
        assert!(next.tags.is_empty());
        assert!(next.messages.is_empty());
    }

    #[test]
    fn only_whitelisted_keys_are_read_and_corrupt_rows_degrade() {
        let dir = temp_dir("import-read");
        let providers = r#"[{"id":"p1","name":"DeepSeek","type":"openai","apiKey":"sk-x","baseUrl":"https://api.deepseek.com","models":["m1"],"enabled":true}]"#;
        let path = source_db(
            &dir,
            &[
                ("providers", providers),
                ("defaultSelectModel", r#"{"providerConfigId":"p1","modelId":"m2"}"#),
                // 白名单里的坏行 → 退化成原文，不炸整次导入
                ("maxTokens", "{not json"),
                // 外观也在白名单：主题两边共用同一套取值
                ("theme", "\"dark\""),
                // 不在白名单：编辑器配置
                ("editorOpenConfigs", "{}"),
            ],
        );

        let got = read_foreign_settings(&path).unwrap();
        assert_eq!(got["providers"][0]["name"], Value::String("DeepSeek".into()));
        assert_eq!(got["maxTokens"], Value::String("{not json".into()), "坏行应降级为原文");
        assert_eq!(got["theme"], Value::String("dark".into()), "主题现在会一起搬");
        assert!(!got.contains_key("editorOpenConfigs"));

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_source_and_missing_table_report_readable_errors() {
        let dir = temp_dir("import-missing");
        let err = read_foreign_settings(&dir.join("nope.db")).unwrap_err();
        assert!(err.contains("找不到配置文件"), "{err}");

        let empty = dir.join("empty.db");
        Connection::open(&empty).unwrap(); // 空库：没有 app_settings 表
        let err = read_foreign_settings(&empty).unwrap_err();
        assert!(err.contains("没有 app_settings 表"), "{err}");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn import_writes_once_and_never_overwrites() {
        let dir = temp_dir("import-write");
        let src = source_db(
            &dir,
            &[("providers", "[]"), ("defaultWorkspace", "\"C:\\\\work\"")],
        );
        let repo = dst_repo(&dir);

        let keys = import_settings_from(&repo, &src).await.unwrap();
        assert_eq!(keys.len(), 2);
        let all = repo.get_all().await.unwrap();
        assert_eq!(all["defaultWorkspace"], Value::String("C:\\work".into()));

        // 用户在本机改过之后又点一次导入：不覆盖
        let err = import_settings_from(&repo, &src).await.unwrap_err();
        assert!(err.contains("已有配置"), "{err}");

        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn import_refuses_empty_source() {
        let dir = temp_dir("import-empty");
        let src = source_db(&dir, &[("editorOpenConfigs", "{}")]);
        let repo = dst_repo(&dir);
        let err = import_settings_from(&repo, &src).await.unwrap_err();
        assert!(err.contains("没有可导入的配置"), "{err}");
        assert!(repo.get_all().await.unwrap().is_empty());

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 默认模型不在 `provider.models` 里（实测桌面库有一例）时必须**原样**下发：
    /// 静默换成另一个模型名，服务端要么 400、要么回了另一个模型的回答，界面上都看不出来。
    #[test]
    fn resolve_provider_keeps_default_model_verbatim() {
        let settings: Map<String, Value> = serde_json::from_str(
            r#"{
                "providers": [{"id":"p1","name":"DeepSeek","type":"openai","apiKey":"sk-x","models":["deepseek-flash","deepseek-v4-pro"],"enabled":true}],
                "defaultSelectModel": {"providerConfigId":"p1","modelId":"deepseek-v4-flash"}
            }"#,
        )
        .unwrap();
        let resolved = resolve_provider(&settings);
        assert_eq!(resolved.model_id, "deepseek-v4-flash");
        assert_eq!(resolved.provider_name, "DeepSeek");
    }

    #[test]
    fn resolve_provider_falls_back_to_first_model_and_demo_when_absent() {
        let no_default: Map<String, Value> = serde_json::from_str(
            r#"{"providers": [{"id":"p1","type":"openai","apiKey":"sk-x","models":["m1","m2"],"enabled":true}]}"#,
        )
        .unwrap();
        assert_eq!(resolve_provider(&no_default).model_id, "m1");

        // 一个启用项都没有 → 演示模式
        assert!(resolve_provider(&Map::new()).conn.is_none());
    }

    /// 模型清单**不回传密钥**（只报 `hasKey`），且 `current` 是「真的会被拿去发请求」的那一对：
    /// p1 被停用时，生效的是 p2 的第一个模型 —— 界面若按 `defaultSelectModel` 标「当前」就会骗人。
    #[test]
    fn catalog_hides_keys_and_reports_the_effective_current() {
        let settings: Map<String, Value> = serde_json::from_str(
            r#"{
                "providers": [
                  {"id":"p1","name":"","type":"openai","apiKey":"sk-secret","models":["m1"],"enabled":false},
                  {"id":"p2","name":"openCode","type":"openai","apiKey":"sk-other","models":["a","b"],"enabled":true}
                ],
                "defaultSelectModel": {"providerConfigId":"p1","modelId":"m1"}
            }"#,
        )
        .unwrap();

        let (current, providers) = catalog_of(&settings);
        assert_eq!(current, Some(("p2".to_owned(), "a".to_owned())));
        let dumped = serde_json::to_string(&providers).unwrap();
        assert!(
            !dumped.contains("sk-secret") && !dumped.contains("sk-other"),
            "清单不得携带密钥：{dumped}"
        );
        assert_eq!(
            providers[0]["name"],
            Value::String("openai".into()),
            "名字为空时退回协议名"
        );
        assert_eq!(providers[0]["hasKey"], Value::Bool(true));
        assert_eq!(providers[0]["enabled"], Value::Bool(false));
    }

    // ==================== Provider 编辑（改 key / 加 Provider） ====================

    fn draft_json(raw: &str) -> ProviderDraft {
        serde_json::from_str(raw).unwrap()
    }

    fn probe_json(raw: &str) -> ProviderProbeInput {
        serde_json::from_str(raw).unwrap()
    }

    fn settings_of(raw: &str) -> Map<String, Value> {
        serde_json::from_str(raw).unwrap()
    }

    /// 密钥只能以尾号出现：短密钥连尾号也不给（露四位就接近全文）
    #[test]
    fn key_hint_never_leaks_the_key() {
        assert_eq!(key_hint(""), "");
        assert_eq!(key_hint("   "), "");
        assert_eq!(key_hint("sk-1234567890abcd"), "…abcd");
        assert_eq!(key_hint("sk-1234"), "…");
        // 清单里塞的是掩码：整份 JSON 不许出现原文
        let settings = settings_of(
            r#"{"providers":[{"id":"p1","type":"openai","apiKey":"sk-secret-value","models":["m1"]}]}"#,
        );
        let dumped = serde_json::to_string(&providers_detail(&settings)).unwrap();
        assert!(!dumped.contains("sk-secret-value"), "{dumped}");
        assert!(dumped.contains("…alue"), "{dumped}");
    }

    /// 新增 → 写进清单、默认模型跟上；改名 / 换模型时**不动**密钥（`apiKey: null` = 保持）
    #[test]
    fn merge_provider_adds_then_keeps_the_key() {
        let empty = Map::new();
        let (list, default) = merge_provider(
            &empty,
            &draft_json(
                r#"{"name":"My DeepSeek","templateName":"deepseek","type":"openai",
                    "baseUrl":"https://api.deepseek.com","apiKey":"sk-1234567890abcd",
                    "models":["m1"," m1 ","m2"],"enabled":true}"#,
            ),
        )
        .unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["apiKey"], Value::String("sk-1234567890abcd".into()));
        // 模型去重且去空白
        assert_eq!(list[0]["models"], serde_json::json!(["m1", "m2"]));
        // 首次配置 → 默认模型自动指向它（否则界面一直停在演示模式）
        let default = default.unwrap();
        assert_eq!(default["providerConfigId"], list[0]["id"]);
        assert_eq!(default["modelId"], Value::String("m1".into()));

        // 改名：apiKey 传 null → 沿用旧密钥
        let mut settings = Map::new();
        settings.insert("providers".into(), Value::Array(list.clone()));
        settings.insert("defaultSelectModel".into(), default.clone());
        let id = list[0]["id"].as_str().unwrap().to_owned();
        let (edited, same_default) = merge_provider(
            &settings,
            &draft_json(&format!(
                r#"{{"id":"{id}","name":"Renamed","type":"openai",
                    "baseUrl":"https://api.deepseek.com","models":["m1"],"enabled":true}}"#
            )),
        )
        .unwrap();
        assert_eq!(edited.len(), 1);
        assert_eq!(edited[0]["name"], Value::String("Renamed".into()));
        assert_eq!(edited[0]["apiKey"], Value::String("sk-1234567890abcd".into()));
        // 默认模型指向的这家仍然启用 → 用户手选过的那一对不动
        assert!(same_default.is_none());

        // 显式给新密钥 → 覆盖
        let (rekeyed, _) = merge_provider(
            &settings,
            &draft_json(&format!(
                r#"{{"id":"{id}","name":"Renamed","type":"openai",
                    "baseUrl":"https://api.deepseek.com","apiKey":"sk-new-key-0","models":["m1"],"enabled":true}}"#
            )),
        )
        .unwrap();
        assert_eq!(rekeyed[0]["apiKey"], Value::String("sk-new-key-0".into()));
    }

    #[test]
    fn merge_provider_rejects_unusable_input() {
        let empty = Map::new();
        let bad = |raw: &str| merge_provider(&empty, &draft_json(raw)).unwrap_err();
        assert!(bad(
            r#"{"type":"gemini","baseUrl":"https://x.y","apiKey":"k","models":["m1"]}"#
        )
        .contains("不支持的协议"));
        assert!(bad(r#"{"type":"openai","baseUrl":"","apiKey":"k","models":["m1"]}"#)
            .contains("Base URL 不能为空"));
        assert!(bad(
            r#"{"type":"openai","baseUrl":"api.deepseek.com","apiKey":"k","models":["m1"]}"#
        )
        .contains("http(s)"));
        // 启用中的 Provider 没有模型 → 拒（否则会在下次发消息时变成一句看不懂的错）
        assert!(bad(
            r#"{"type":"openai","baseUrl":"https://x.y","apiKey":"k","models":[],"enabled":true}"#
        )
        .contains("至少要有一个模型"));
        // 停用的可以没有模型
        assert!(merge_provider(
            &empty,
            &draft_json(r#"{"type":"openai","baseUrl":"https://x.y","enabled":false}"#)
        )
        .is_ok());
        // id 对不上 → 报「不存在」，不悄悄当成新增
        assert!(bad(
            r#"{"id":"nope","type":"openai","baseUrl":"https://x.y","apiKey":"k","models":["m1"]}"#
        )
        .contains("不存在"));

        // 没有密钥也能存（本地推理服务就是空 key），只是界面上会标「没有密钥」
        let (list, _) = merge_provider(
            &empty,
            &draft_json(r#"{"type":"openai","baseUrl":"http://127.0.0.1:8080/v1","models":["m1"]}"#),
        )
        .unwrap();
        assert_eq!(list[0]["apiKey"], Value::String(String::new()));
    }

    /// 删除指向默认模型的那家 → 默认模型清空（`resolve_provider` 会退回第一家启用的）
    #[test]
    fn drop_provider_clears_the_default_only_when_it_points_at_it() {
        let settings = settings_of(
            r#"{"providers":[{"id":"p1","enabled":true},{"id":"p2","enabled":true}],
                "defaultSelectModel":{"providerConfigId":"p2","modelId":"m2"}}"#,
        );
        let (kept, default) = drop_provider(&settings, "p1").unwrap();
        assert_eq!(kept.len(), 1);
        assert!(default.is_none(), "默认指向 p2，删 p1 不该动它");

        let (kept, default) = drop_provider(&settings, "p2").unwrap();
        assert_eq!(kept.len(), 1);
        assert_eq!(default.unwrap(), Value::Object(Map::new()));

        assert!(drop_provider(&settings, "nope").unwrap_err().contains("不存在"));
    }

    /// 探测入参：草稿留空的字段按 providerId 从库里补（改地址时不必重敲密钥）
    #[test]
    fn probe_target_falls_back_to_the_stored_provider() {
        let settings = settings_of(
            r#"{"providers":[{"id":"p1","type":"anthropic","baseUrl":"https://api.anthropic.com/v1",
                "apiKey":"sk-stored-key","models":["m1"]}]}"#,
        );
        let (type_name, api_key, base_url) =
            probe_target(&settings, &probe_json(r#"{"providerId":"p1"}"#)).unwrap();
        assert_eq!(type_name, "anthropic");
        assert_eq!(api_key, "sk-stored-key");
        assert_eq!(base_url, "https://api.anthropic.com/v1");

        // 草稿里给了新 Base URL / 新密钥 → 优先
        let (_, api_key, base_url) = probe_target(
            &settings,
            &probe_json(r#"{"providerId":"p1","baseUrl":"http://127.0.0.1:1","apiKey":"sk-new"}"#),
        )
        .unwrap();
        assert_eq!(api_key, "sk-new");
        assert_eq!(base_url, "http://127.0.0.1:1");

        assert!(probe_target(&settings, &probe_json(r#"{"providerId":"nope"}"#))
            .unwrap_err()
            .contains("Base URL"));
    }

    /// 目录里只留本端能原生跑的协议：gemini 要前端 JS 桥，放进来就是「一用就报错」
    #[test]
    fn host_catalog_drops_bridge_only_providers() {
        let reply: Value = serde_json::from_str(&catalog_for_host()).unwrap();
        let templates = reply["templates"].as_array().unwrap();
        assert!(templates.iter().all(|t| t["type"] != "gemini"), "{reply}");
        assert!(templates.iter().any(|t| t["templateName"] == "deepseek"));
        assert!(templates.iter().any(|t| t["templateName"] == "custom"));
        assert_eq!(reply["types"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn validate_choice_rejects_unknown_provider_and_empty_model() {
        let settings: Map<String, Value> = serde_json::from_str(
            r#"{"providers":[
                {"id":"p1","type":"openai","apiKey":"k","models":["m1"],"enabled":true},
                {"id":"p2","type":"openai","apiKey":"k","models":["m2"],"enabled":false}
            ]}"#,
        )
        .unwrap();
        assert!(validate_choice(&settings, "p1", "m1").is_ok());
        assert!(validate_choice(&settings, "p1", "  ").is_err());
        assert!(validate_choice(&settings, "nope", "m1")
            .unwrap_err()
            .contains("不存在"));
        assert!(validate_choice(&settings, "p2", "m2")
            .unwrap_err()
            .contains("已停用"));
    }

    // ==================== 会话级选模型 + 推理强度 ====================

    fn session_settings() -> Map<String, Value> {
        serde_json::from_str(
            r#"{
                "providers": [
                  {"id":"p1","name":"DeepSeek","type":"openai","apiKey":"k1","models":["a","b"],"enabled":true,
                   "reasoningEffortList":["high","low"],"reasoningEffort":"low"},
                  {"id":"p2","name":"Claude","type":"anthropic","apiKey":"k2","models":["c"],"enabled":true}
                ]
            }"#,
        )
        .unwrap()
    }

    /// 会话记的模型优先于端级默认：桌面端的模型就是会话级的，拿默认去覆盖它等于悄悄换了模型。
    #[test]
    fn resolve_for_session_prefers_the_sessions_own_choice() {
        let settings = session_settings();
        let resolved = resolve_for_session(&settings, "p2", "c").expect("p2 启用着");
        assert_eq!(resolved.model_id, "c");
        let conn = resolved.conn.unwrap();
        assert_eq!(conn.provider_id, "p2");
        assert_eq!(conn.provider_type, "anthropic");

        // 模型名为空 → 该家第一个（新会话刚建出来时就是空的）
        assert_eq!(resolve_for_session(&settings, "p1", "").unwrap().model_id, "a");
        // 不存在 / 停用 → 调用方回退端级默认
        assert!(resolve_for_session(&settings, "nope", "a").is_none());
    }

    /// 候选集 = 设置页勾的（按目录顺序，不是勾选顺序）；没勾过的只有 openai 兼容 / responses 有基础档。
    #[test]
    fn effort_options_follow_config_then_protocol_default() {
        let settings = session_settings();
        assert_eq!(effort_options(&settings, "p1"), vec!["low", "high"]);
        // anthropic 没勾过 → 没有这个控件（与桌面端同一句「其余类型不显示」）
        assert!(effort_options(&settings, "p2").is_empty());

        let fallback: Map<String, Value> = serde_json::from_str(
            r#"{"providers":[{"id":"p3","type":"openai","apiKey":"k","models":["m"],"enabled":true}]}"#,
        )
        .unwrap();
        assert!(!effort_options(&fallback, "p3").is_empty());
    }

    /// 会话级 > Provider 默认；值不在候选集里 → 不下发（历史值不能带去一个服务端不认识的档位）。
    #[test]
    fn effective_effort_prefers_session_then_provider_then_none() {
        let settings = session_settings();
        assert_eq!(effective_effort(&settings, "p1", "high"), Some("high".to_owned()));
        assert_eq!(effective_effort(&settings, "p1", ""), Some("low".to_owned()));
        assert_eq!(effective_effort(&settings, "p1", "max"), Some("low".to_owned()));
        assert_eq!(effective_effort(&settings, "p2", "low"), None);
    }

    /// 空标题在侧栏就是一条认不出来的行；长度按**字符**算（中文字的字节数不是字数）。
    #[test]
    fn message_page_json_pins_the_ts_contract_keys() {
        let page = MessagePage {
            messages: vec![Message::default()],
            has_more: true,
            oldest_rowid: Some(7),
        };
        let value = message_page_json(&page);
        // 三个名字都是 TS 直接读的（`state/host.ts::loadOlderMessages`）：改了就是静默失效
        assert_eq!(value["messages"].as_array().map(Vec::len), Some(1));
        assert_eq!(value["hasMore"], Value::Bool(true));
        assert_eq!(value["oldestRowid"], Value::Number(7.into()));
    }

    #[test]
    fn normalize_title_trims_and_rejects_empty_or_flood() {
        assert_eq!(normalize_title("  会话一 ").unwrap(), "会话一");
        assert!(normalize_title("   ").unwrap_err().contains("不能为空"));
        let long = "汉".repeat(MAX_TITLE_CHARS + 1);
        assert!(normalize_title(&long).unwrap_err().contains("太长"));
        assert!(normalize_title(&"汉".repeat(MAX_TITLE_CHARS)).is_ok());
    }

    /// 游标：缺省 / 空串是首页；坏 JSON 报错（静默退化成首页只会给出重复结果）。
    #[test]
    fn parse_search_cursor_treats_blank_as_first_page() {
        assert!(parse_search_cursor(None).unwrap().is_none());
        assert!(parse_search_cursor(Some("  ")).unwrap().is_none());

        let cursor = parse_search_cursor(Some(r#"{"timestamp":1700,"rowid":42}"#))
            .unwrap()
            .unwrap();
        assert_eq!((cursor.timestamp, cursor.rowid), (1700, 42));

        assert!(parse_search_cursor(Some(r#"{"timestamp":1}"#)).is_err());
        assert!(parse_search_cursor(Some("nope")).is_err());
    }

    /// 用户消息的 content：无图是**字符串**（与桌面端同口径），有图是块数组，且图片块的形状
    /// 逐字对齐 `src/utils/messageContent.ts` 的 `buildUserContent`。
    #[test]
    fn user_message_carries_images_in_the_desktop_block_shape() {
        assert_eq!(user_message("你好", &[]).content, Value::String("你好".to_owned()));

        let refs = [
            "attachment://aaa.png".to_owned(),
            "attachment://bbb.jpg".to_owned(),
        ];
        let message = user_message("看图", &refs);
        let blocks = message.content.as_array().unwrap();
        assert_eq!(blocks.len(), 3);
        assert_eq!(blocks[0]["type"], "text");
        assert_eq!(blocks[0]["text"], "看图");
        assert_eq!(blocks[1]["type"], "image_url");
        assert_eq!(blocks[1]["image_url"]["url"], "attachment://aaa.png");
        assert_eq!(blocks[1]["image_url"]["detail"], "auto");
        assert_eq!(blocks[2]["image_url"]["url"], "attachment://bbb.jpg");
    }

    /// 压缩方式：显式值 > 设置里的 `contextCompressMode` > `ai`；显式传了但不认识必须报错
    /// （与搜索游标同一条纪律：静默落回默认只会让用户以为「选的方式生效了」）。
    #[test]
    fn compress_mode_prefers_explicit_then_setting_then_ai() {
        let mut settings = Map::new();
        assert_eq!(compress_mode_of(None, &settings).unwrap(), CompressMode::Ai);

        settings.insert("contextCompressMode".to_owned(), Value::String(" RAW ".to_owned()));
        assert_eq!(compress_mode_of(None, &settings).unwrap(), CompressMode::Raw);
        // 显式值优先于设置
        assert_eq!(compress_mode_of(Some("ai"), &settings).unwrap(), CompressMode::Ai);

        assert!(compress_mode_of(Some("summary"), &settings).is_err());
        // 设置里是垃圾值 → 缺省 ai，不炸（那是别人的库，不该让面板打不开）
        settings.insert("contextCompressMode".to_owned(), Value::String("??".to_owned()));
        assert_eq!(compress_mode_of(None, &settings).unwrap(), CompressMode::Ai);
    }

    /// 压缩闸：< 40% 与「没有用量数据」都拦，且拦的理由要说清百分比与两个数。
    #[test]
    fn compress_gate_reports_percent_and_missing_usage() {
        let missing = compress_skip_reason(None, 200_000).unwrap();
        assert!(missing.contains("还没有用量数据"), "{missing}");

        let low = compress_skip_reason(Some(40_000), 200_000).unwrap();
        assert!(low.contains("20%") && low.contains("40k") && low.contains("200k"), "{low}");

        // 阈值本身放行 —— 与 core `should_compress`（`>= 0.4`）同口径
        assert!(compress_skip_reason(Some(80_000), 200_000).is_none());
        assert!(compress_skip_reason(Some(199_000), 200_000).is_none());
    }

    // ==================== 会话工作目录 ====================

    /// 工作目录必须能用、必须是绝对路径；展开（`~` / `%USERPROFILE%`）走 core 那一份。
    ///
    /// 空串在端级设置里是合法值（= 不设置，引擎退回用户主目录），所以这里返回 `Ok("")`；
    /// 会话级另有「不能为空」的闸（`set_workspace` 自己拦）。
    #[test]
    fn normalize_workspace_requires_an_existing_absolute_dir() {
        use virlen_core::sandbox::paths::canonicalize_path;

        let dir = temp_dir("workspace");
        let canon = host_settings::normalize_workspace(&format!("  {}  ", dir.display())).unwrap();
        assert_eq!(Path::new(&canon), canonicalize_path(&dir));

        assert_eq!(host_settings::normalize_workspace("   ").unwrap(), "");
        assert!(host_settings::normalize_workspace("relative/dir")
            .unwrap_err()
            .contains("绝对路径"));

        let missing = dir.join("nope");
        assert!(host_settings::normalize_workspace(&missing.to_string_lossy())
            .unwrap_err()
            .contains("目录不存在"));

        // 文件不是目录：选它当沙盒根会让所有工具落在「根目录不存在」上
        let file = dir.join("a.txt");
        std::fs::write(&file, "x").unwrap();
        assert!(host_settings::normalize_workspace(&file.to_string_lossy())
            .unwrap_err()
            .contains("目录不存在"));

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 目录只在会话开始前可改：0 条消息放行，有消息就把条数与出口说清。
    #[test]
    fn workspace_locks_after_the_first_message() {
        assert!(workspace_change_block(0).is_none());
        let blocked = workspace_change_block(3).unwrap();
        assert!(
            blocked.contains("3 条消息") && blocked.contains("新建对话"),
            "{blocked}"
        );
    }

    /// 文件树的数据源：归一化吃掉 `..`、目录排在前、`size` 是字节；列到文件 / 不存在都要说清。
    ///
    /// 这三条错文案是界面能给出的全部提示（侧栏里只有一行位置），所以逐条钉住。
    #[test]
    fn list_dir_normalizes_sorts_and_explains_errors() {
        let dir = temp_dir("list");
        std::fs::create_dir_all(dir.join("src").join("deep")).unwrap();
        std::fs::write(dir.join("b.txt"), "hello").unwrap();
        std::fs::write(dir.join("A.md"), "x").unwrap();
        let root = dir.to_string_lossy().into_owned();
        let sec = security_of(&Map::new(), &root, None, Vec::new());

        let value = list_dir_json(&root, "", &sec).unwrap();
        let names: Vec<&str> = value["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["name"].as_str().unwrap())
            .collect();
        // 目录在前；名字不区分大小写（`A.md` 排在 `b.txt` 前）
        assert_eq!(names, vec!["src", "A.md", "b.txt"]);
        assert_eq!(value["entries"][2]["size"], 5);
        assert_eq!(value["relPath"], "");
        assert_eq!(
            value["absPath"],
            canonicalize_path(&dir).to_string_lossy().replace('\\', "/")
        );

        // 子目录 + `..` 弹回根：仍然只列根，不会真的往上一级走
        let nested = list_dir_json(&root, "src/deep/../..", &sec).unwrap();
        assert_eq!(nested["relPath"], "");
        assert_eq!(nested["entries"].as_array().unwrap().len(), 3);

        // 子目录本身：`relPath` 是拼出来的，里面只有那一层
        let sub = list_dir_json(&root, "src", &sec).unwrap();
        assert_eq!(sub["relPath"], "src");
        assert_eq!(sub["entries"][0]["name"], "deep");

        assert!(list_dir_json(&root, "b.txt", &sec)
            .unwrap_err()
            .contains("不是文件夹"));
        assert!(list_dir_json(&root, "nope", &sec)
            .unwrap_err()
            .contains("目录不存在"));
        // 没有工作目录就不该去列整个磁盘
        assert!(list_dir_json("  ", "", &sec).unwrap_err().contains("没有工作目录"));

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 自动提示词跟着目录走；定制过的不动（换目录不该悄悄覆盖 Agent 带来的提示词）。
    #[test]
    fn auto_prompt_follows_workspace_unless_customised() {
        let old = temp_dir("ws-old");
        let new = temp_dir("ws-new");
        let old_dir = old.to_string_lossy().into_owned();
        let new_dir = new.to_string_lossy().into_owned();
        let auto = system_prompt_of(&old_dir, true);

        let rewritten = rewritten_system_prompt(&auto, &old_dir, &new_dir, true).unwrap();
        assert!(rewritten.contains(&new_dir), "{rewritten}");
        assert!(!rewritten.contains(&old_dir), "{rewritten}");
        // 还空着的（导入的会话）也按新目录生成
        assert!(rewritten_system_prompt("  ", &old_dir, &new_dir, true)
            .unwrap()
            .contains(&new_dir));

        assert!(rewritten_system_prompt("你是代码审查员", &old_dir, &new_dir, true).is_none());

        std::fs::remove_dir_all(&old).ok();
        std::fs::remove_dir_all(&new).ok();
    }
}
