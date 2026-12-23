//! AI 自动回应 —— 「交互请求」的裁决器实现（`AdjudicatorKind::AutoRespond`）。
//!
//! ## 做什么
//! Agent 运行中会停下来等用户交互（`user_choice` 提问、`confirm_command_native` / `confirm_mcp_call`
//! 授权、后台服务 / 脚本授权）。开关开启时，这里让同一个会话模型充当「用户代理人」，基于对话上下文
//! 与交互载荷给出具体答案，直接把交互回执喂回引擎 —— 不弹窗、不停等。
//!
//! ## 接入点只有一处
//! [`crate::agent::bridge::AgentBridgeState::request_user_interaction`] 是所有交互的唯一收口
//! （5 个调用点全走它）。运行上下文 [`AutoRespondRuntime`] 由 `AgentEngine::send_message_inner`
//! 开局注册、[`AutoRespondSlot`] Drop 摘除 —— 各工具调用点零改动。
//!
//! ## 安全 / 回退纪律（改动前必读）
//! - **默认关闭**：`app_settings.autoRespondEnabled` 只为 JSON 布尔 `true` 才开；缺省 / 字符串 /
//!   读取失败一律按关（fail-closed）。**联动**：该会话的「自动继续」开关
//!   （`Session.autoContinue.enabled`，会话级、现读会话行）为 `true` 时同样生效
//!   （**整包**接管：提问代答 + 授权自动批准），判据见 [`auto_respond_active`]。
//! - **弹窗 + 倒计时**：开启后**不再静默抢答** —— 人工弹窗照常弹（用户随时可自己答），裁决**并行**
//!   跑；倒计时（`app_settings.autoRespondTimeoutSeconds`，默认 10 秒，1–120）到点仍无人应答 →
//!   用裁决答案；裁决没答案 → 兜底（见 [`fallback_answer`]）：`user_choice` 单选取第一项、多选
//!   自定义「由你决定」、授权类**拒绝**。
//! - **只替换「问用户」这一步**：权限闸门（路径黑白名单 / 只读 / 沙箱 / deny）全部在交互之前
//!   判定，自动回应碰不到它们；批准的请求仍走原执行路径。
//! - **裁决异常只落兜底、不改语义**：模型弃权 / 输出不合契约 / 调用失败 / 超时 → 不采信模型的
//!   任何字节，一律走 [`fallback_answer`]（授权类拒绝，绝不因失败自动放行）。
//! - **取消优先**：裁决期间用户点停止（`cancel` 置位）→ 直接返回 `__kind:"cancelled"` 回执，
//!   不把已取消的 run 再弹成人工交互。
//! - **`presentation == "terminal"` 的命令确认不接管**：终端内确认允许用户改命令再回车，
//!   AI 不能代改，留给人。
//! - **契约护栏**：模型返回工具调用或空正文由 [`super::adjudicate`] 判违约（回退人工），
//!   与摘要同一套口径。
//!
//! ## 输出协议（解析容忍度）
//! 模型输出一个 JSON 对象（容忍 ```json 围栏 / 前后废话，取最外层花括号）：
//! - `user_choice`：`{ "abstain": false, "selected": ["<选项原文>"], "custom": "<可选补充>" }`
//!   - `selected` 每项必须命中 `data.options` 的原文（先精确、再唯一忽略 ASCII 大小写）；
//!     `multi: false` 时最多 1 项；`selected` 可为字符串（单值容错）。
//!   - `custom` 仅在选不出选项时给；两者皆空 → 不合契约。
//!   - 回执 `content` 与桌面端（zh-CN）同形：选项以 `, ` 相接，有自定义回复再以 `；` 相接；
//!     `uiData = { selected, customReply, autoResponse: true }`（最后一项是给 UI 的「AI 代答」标记）。
//! - `confirm_command_native` / `confirm_mcp_call`：
//!   `{ "abstain": false, "decision": "approve" | "deny", "reason": "<短理由>" }`
//!   - `approve` → 回执 `content = "approved"`（与 5 个交互调用点的放行白名单逐字一致）；
//!   - `deny` → `content = "Auto-response denied this request[: 理由]"`（进 `ToolFailure::denied`
//!     或 MCP 错误文本，模型侧可读）；
//!   - 也容忍 `decision: "abstain"` 与布尔 `approved: true|false`。
//! - `abstain: true`（或 `decision: "abstain"`）→ 回退人工。
//!
//! 上下文渲染：读库里的模型上下文（`get_context_messages`）→ 纯文本转录（user / assistant 正文与
//! 工具调用 / tool 结果 / summary / feedback），**从最新往前**取到总字符预算，单条截断；不把原始
//! `Message` 直接塞进请求 —— 免去工具协议悬空调用清洗，且模型只需读懂「发生过什么」。

use super::transcript::{clip_chars, fill_template, parse_json_object, render_context};
use super::{Adjudicator, AdjudicatorKind, AdjudicationInput, AdjudicationPrompt};
use crate::agent::bridge::AgentBridgeState;
use crate::agent::cancellation::CancellationToken;
use crate::agent::provider::Provider;
use crate::agent::types::Session;
use crate::session_db::{SessionRepo, SettingsRepo};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// `app_settings` 键名 —— 与 TS `SettingsStore.autoRespondEnabled` 同名同层（配置下沉纪律）。
pub const AUTO_RESPOND_ENABLED_KEY: &str = "autoRespondEnabled";
/// 自动回应单次调用的墙钟上限：超时即回退人工，不让 run 卡死在自动裁决上
const AUTO_RESPOND_TIMEOUT_MS: u64 = 60_000;
/// 交互载荷（问题选项 / 命令正文 / MCP 参数）的字符上限（命令脚本可能很大）
const INTERACTION_DATA_MAX_CHARS: usize = 12_000;
/// 自定义回复的字符上限
const CUSTOM_REPLY_MAX_CHARS: usize = 1_000;
/// 理由字段的字符上限
const REASON_MAX_CHARS: usize = 300;
/// 放行回执的固定文本 —— ⚠️ 必须与 `execute_command` / `execute_script` / `service::start` /
/// `mcp::bridge` 的 `content == "approved"` 判定逐字一致（改动就是全链路失效）
pub const APPROVED_TEXT: &str = "approved";
/// 拒绝回执前缀（模型侧可读；后接 `: 理由`）
pub const DENIED_PREFIX: &str = "Auto-response denied this request";
/// 埋点事件名（只带类型 / 结果 / 耗时，**不带**交互载荷与模型输出）
const TELEMETRY_EVENT: &str = "adjudicator.auto_respond";

/// 开关是否开启：**只认 JSON 布尔 `true`**（缺省 / 字符串 `"true"` / 数字一律按关）。
///
/// 自动回应会替代用户作答（包括授权），任何含糊配置都必须按关闭处理（fail-closed）。
pub fn auto_respond_enabled(map: &Map<String, Value>) -> bool {
    matches!(map.get(AUTO_RESPOND_ENABLED_KEY), Some(Value::Bool(true)))
}

/// 自动回应是否**生效**：`autoRespondEnabled`（全局 `app_settings`）**或**该会话的「自动继续」开关
/// `session_auto_continue`（**会话级**：调用方现读会话行 `Session.autoContinue.enabled`）任一为真。
///
/// 联动语义（用户定）：开了自动继续就等于开了 AI 自动回应 —— **整包**接管，`user_choice` 代答
/// 与命令 / MCP / 脚本 / 后台服务的授权确认一并由 AI 裁决（会自动批准命令执行）。
///
/// ⚠️ ② 契约同步：改这个判据必须同步 TS 披露文案（`auto-continue-menu.tsx` 的提示）与
/// `docs/adjudicator-plan.md` §3.1 / §3.7、`docs/auto-continue-plan.md` §9 / §10。
pub fn auto_respond_active(map: &Map<String, Value>, session_auto_continue: bool) -> bool {
    auto_respond_enabled(map) || session_auto_continue
}

/// 倒计时秒数的 `app_settings` 键（与 TS `SettingsStore.autoRespondTimeoutSeconds` 同名同层）。
pub const AUTO_RESPOND_TIMEOUT_SECONDS_KEY: &str = "autoRespondTimeoutSeconds";
/// 倒计时默认秒数
pub const AUTO_RESPOND_DEFAULT_TIMEOUT_SECS: u64 = 10;
/// 倒计时可选范围（设置页与 Rust 共用同一口径；下限 1 秒也是 e2e 测试快速跑完的前提）
pub const AUTO_RESPOND_MIN_TIMEOUT_SECS: u64 = 1;
pub const AUTO_RESPOND_MAX_TIMEOUT_SECS: u64 = 120;

/// 倒计时秒数：缺省 / 非数字 → 默认值；越界 → 夹到 1–120（任何脏配置都不许把倒计时变成 0 或无限）
pub fn auto_respond_timeout_secs(map: &Map<String, Value>) -> u64 {
    let raw = match map.get(AUTO_RESPOND_TIMEOUT_SECONDS_KEY) {
        Some(Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_f64().map(|f| f.max(0.0) as u64)),
        _ => None,
    };
    raw.unwrap_or(AUTO_RESPOND_DEFAULT_TIMEOUT_SECS)
        .clamp(AUTO_RESPOND_MIN_TIMEOUT_SECS, AUTO_RESPOND_MAX_TIMEOUT_SECS)
}

/// 一次自动回应的结算结论（后台裁决的答案，或倒计时到点后的兜底）
#[derive(Debug, Clone, PartialEq)]
pub struct AutoRespondAnswer {
    /// 回执 `content`（`user_choice` = 选项文本 / 自定义回复；授权类 = `approved` 或拒绝文案）
    pub content: String,
    /// 落库 `ui_data`（`user_choice` 带 `selected/customReply/autoResponse`；授权 `None`）
    pub ui_data: Option<Value>,
    /// 是否放行：给前端「已自动应答」终态用（`allow` / `reject`）；`user_choice` 恒 `true`
    pub approved: bool,
}

/// 倒计时到点仍无裁决答案时的**兜底**（用户定，2026-12-23）：
/// - `user_choice` 单选 → 选第一个选项；多选 → 自定义「由你决定」（把决定权交回模型）；
/// - 授权类（命令 / MCP / 脚本 / 后台服务）→ **拒绝**（fail-closed，不确定就不放行）。
pub fn fallback_answer(interaction_type: &str, data: &Value) -> AutoRespondAnswer {
    if interaction_type == "user_choice" {
        let multi = data.get("multi").and_then(Value::as_bool).unwrap_or(false);
        let first = data
            .get("options")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
            .and_then(Value::as_str);
        if !multi {
            if let Some(first) = first {
                return AutoRespondAnswer {
                    content: first.to_string(),
                    ui_data: Some(json!({
                        "selected": [first],
                        "customReply": "",
                        "autoResponse": true,
                    })),
                    approved: true,
                };
            }
        }
        return AutoRespondAnswer {
            content: "由你决定".to_string(),
            ui_data: Some(json!({
                "selected": [],
                "customReply": "由你决定",
                "autoResponse": true,
            })),
            approved: true,
        };
    }
    AutoRespondAnswer {
        content: format!("{}: auto-respond timed out without a verdict", DENIED_PREFIX),
        ui_data: None,
        approved: false,
    }
}

/// 一次 run 的自动回应运行上下文：由 `AgentEngine::send_message_inner` 开局注册到桥上、
/// 由 [`AutoRespondSlot`] 在 run 结束（含 `?` 早退 / panic）时摘除。
///
/// 为什么挂在桥上：`request_user_interaction` 是全部交互的唯一收口，挂这里一处接入即可覆盖
/// 提问 / 命令 / 脚本 / 后台服务 / MCP 五个来源，各工具调用点不用逐层透传依赖。
pub struct AutoRespondRuntime {
    /// 与本次 run 同一个 Provider 实例（同一把 apiKey / 连接配置 / 重试策略）
    pub provider: Arc<dyn Provider>,
    /// 会话快照（模型 / 采样参数）
    pub session: Session,
    /// 会话仓库：读上下文（`get_context_messages`）+ 用量记账
    pub repo: Arc<dyn SessionRepo>,
    /// 应用配置仓库：读开关（每次交互现读）
    pub settings: Arc<dyn SettingsRepo>,
    /// 下发给钩子插件的供应商只读事实（不含 apiKey）
    pub hook_provider: crate::hooks::ProviderFacts,
    /// Provider 协议（用量账本口径）
    pub provider_type: String,
    /// Provider 配置 id（用量账本）
    pub provider_config_id: String,
}

/// 注册占位：Drop 即从桥的运行表里摘除（正常返回 / `?` 早退 / panic 都不泄漏）
pub struct AutoRespondSlot<'a> {
    runtimes: &'a Mutex<HashMap<String, Arc<AutoRespondRuntime>>>,
    session_id: String,
    runtime: Arc<AutoRespondRuntime>,
}

impl<'a> AutoRespondSlot<'a> {
    pub(crate) fn new(
        runtimes: &'a Mutex<HashMap<String, Arc<AutoRespondRuntime>>>,
        session_id: &str,
        runtime: Arc<AutoRespondRuntime>,
    ) -> Self {
        Self {
            runtimes,
            session_id: session_id.to_string(),
            runtime,
        }
    }
}

impl Drop for AutoRespondSlot<'_> {
    fn drop(&mut self) {
        let mut map = match self.runtimes.lock() {
            Ok(g) => g,
            Err(poisoned) => {
                self.runtimes.clear_poison();
                poisoned.into_inner()
            }
        };
        // 只摘自己挂上的那一份（同会话不会并行两个 run；保守起见仍比对指针）
        if map
            .get(&self.session_id)
            .is_some_and(|cur| Arc::ptr_eq(cur, &self.runtime))
        {
            map.remove(&self.session_id);
        }
    }
}

/// 自动回应的裁决结论
#[derive(Debug, Clone, PartialEq)]
pub enum AutoResponseVerdict {
    /// 给出具体回答（可直接当交互回执用）
    Answer {
        /// 回执 `content`
        content: String,
        /// 落库 `ui_data`（`user_choice` 带 `selected/customReply/autoResponse`；授权为 `None`）
        ui_data: Option<Value>,
    },
    /// 模型判断该由用户本人回答（回退到正常人工交互）
    Abstain {
        /// 模型给出的弃权理由（仅排障 / 埋点）
        reason: String,
    },
}

/// 交互载荷类型（决定提示词分支与解析规则）
enum InteractionPayload {
    Choice {
        options: Vec<String>,
        multi: bool,
    },
    Approval,
}

/// 交互类型是否由自动回应接管。
///
/// 目前只接管三类；`confirm_command_native` 的 `presentation == "terminal"` 不接管（终端内确认
/// 允许用户改命令后回车，AI 不能代改）；其余未知类型一律留给人工。
pub fn is_supported_interaction(type_: &str, data: &Value) -> bool {
    match type_ {
        "user_choice" | "confirm_mcp_call" => true,
        "confirm_command_native" => {
            data.get("presentation").and_then(Value::as_str) != Some("terminal")
        }
        _ => false,
    }
}

/// 校验交互载荷并抽出解析所需的约束
fn parse_interaction_payload(type_: &str, data: &Value) -> Result<InteractionPayload, String> {
    match type_ {
        "user_choice" => {
            let question = data
                .get("question")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            if question.is_empty() {
                return Err("user_choice 缺少 question".to_string());
            }
            let raw_options = data
                .get("options")
                .and_then(Value::as_array)
                .ok_or_else(|| "user_choice 缺少 options".to_string())?;
            let mut options = Vec::with_capacity(raw_options.len());
            for item in raw_options {
                let s = item
                    .as_str()
                    .ok_or_else(|| "user_choice 的 options 含非字符串项".to_string())?;
                options.push(s.to_string());
            }
            if options.is_empty() {
                return Err("user_choice 的 options 为空".to_string());
            }
            let multi = data.get("multi").and_then(Value::as_bool).unwrap_or(false);
            Ok(InteractionPayload::Choice { options, multi })
        }
        "confirm_command_native" | "confirm_mcp_call" => Ok(InteractionPayload::Approval),
        other => Err(format!("不支持的交互类型：{}", other)),
    }
}

/// 取裁决对象里的 `reason`（trim + 截断 [`REASON_MAX_CHARS`]）
fn reason_of(obj: &Value) -> String {
    obj.get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("")
        .chars()
        .take(REASON_MAX_CHARS)
        .collect()
}

fn is_abstain(obj: &Value) -> bool {
    obj.get("abstain").and_then(Value::as_bool) == Some(true)
}

/// 选项匹配：先精确，再「唯一忽略 ASCII 大小写」；不命中 / 多命中一律 `None`
fn match_option<'a>(raw: &str, options: &'a [String]) -> Option<&'a str> {
    if let Some(exact) = options.iter().find(|o| o.as_str() == raw) {
        return Some(exact.as_str());
    }
    let mut hits = options.iter().filter(|o| o.eq_ignore_ascii_case(raw));
    let first = hits.next()?;
    if hits.next().is_some() {
        return None;
    }
    Some(first.as_str())
}

/// 解析 `user_choice` 的 JSON 结论
fn parse_choice_verdict(
    obj: &Value,
    options: &[String],
    multi: bool,
) -> Result<AutoResponseVerdict, String> {
    if is_abstain(obj) {
        return Ok(AutoResponseVerdict::Abstain {
            reason: reason_of(obj),
        });
    }
    let raw_selected: Vec<String> = match obj.get("selected") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(items)) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                let s = item
                    .as_str()
                    .ok_or_else(|| "selected 含非字符串项".to_string())?;
                out.push(s.to_string());
            }
            out
        }
        Some(_) => return Err("selected 必须是字符串或字符串数组".to_string()),
    };
    let mut selected: Vec<String> = Vec::new();
    for raw in raw_selected {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some(opt) = match_option(trimmed, options) else {
            return Err("selected 含有不在 options 中的项".to_string());
        };
        if !selected.iter().any(|s| s == opt) {
            selected.push(opt.to_string());
        }
    }
    if !multi && selected.len() > 1 {
        return Err("单选交互返回了多个选项".to_string());
    }
    let custom = obj
        .get("custom")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.chars().take(CUSTOM_REPLY_MAX_CHARS).collect::<String>());
    if selected.is_empty() && custom.is_none() {
        return Err("既没有选中选项也没有自定义回复".to_string());
    }

    let mut content = selected.join(", ");
    if let Some(c) = &custom {
        if content.is_empty() {
            content = c.clone();
        } else {
            content.push('；');
            content.push_str(c);
        }
    }
    let ui_data = json!({
        "selected": selected,
        "customReply": custom.unwrap_or_default(),
        "autoResponse": true,
    });
    Ok(AutoResponseVerdict::Answer {
        content,
        ui_data: Some(ui_data),
    })
}

/// 解析授权类交互（`confirm_command_native` / `confirm_mcp_call`）的 JSON 结论
fn parse_approval_verdict(obj: &Value) -> Result<AutoResponseVerdict, String> {
    if is_abstain(obj) {
        return Ok(AutoResponseVerdict::Abstain {
            reason: reason_of(obj),
        });
    }
    #[derive(Clone, Copy)]
    enum Decision {
        Approve,
        Deny,
    }
    let decision_word = obj
        .get("decision")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_ascii_lowercase());
    let decision = match decision_word.as_deref() {
        Some("approve" | "approved" | "allow" | "allowed") => Decision::Approve,
        Some("deny" | "denied" | "reject" | "rejected" | "block" | "blocked") => Decision::Deny,
        Some("abstain") => {
            return Ok(AutoResponseVerdict::Abstain {
                reason: reason_of(obj),
            })
        }
        Some("") | None => match obj.get("approved").and_then(Value::as_bool) {
            Some(true) => Decision::Approve,
            Some(false) => Decision::Deny,
            None => return Err("缺少 decision".to_string()),
        },
        Some(_) => return Err("decision 取值非法".to_string()),
    };
    let reason = reason_of(obj);
    match decision {
        Decision::Approve => Ok(AutoResponseVerdict::Answer {
            content: APPROVED_TEXT.to_string(),
            ui_data: None,
        }),
        Decision::Deny => {
            let content = if reason.is_empty() {
                DENIED_PREFIX.to_string()
            } else {
                format!("{}: {}", DENIED_PREFIX, reason)
            };
            Ok(AutoResponseVerdict::Answer {
                content,
                ui_data: None,
            })
        }
    }
}

/// 自动回应裁决器（无状态：交互类型与载荷从 `input.facts = { type, data }` 取）
pub struct AutoRespondAdjudicator;

impl Adjudicator for AutoRespondAdjudicator {
    type Verdict = AutoResponseVerdict;

    fn kind(&self) -> AdjudicatorKind {
        AdjudicatorKind::AutoRespond
    }

    fn build(&self, input: &AdjudicationInput<'_>) -> Result<AdjudicationPrompt, String> {
        let type_ = input
            .facts
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| "裁决载荷缺少交互类型".to_string())?;
        let data = input.facts.get("data").cloned().unwrap_or(Value::Null);
        if !is_supported_interaction(type_, &data) {
            return Err(format!("不支持的交互类型：{}", type_));
        }
        // 载荷缺字段的交互送模型也没用（解析时同样过这一关）
        parse_interaction_payload(type_, &data)?;

        let context = render_context(input.messages);
        let data_text = clip_chars(
            &serde_json::to_string_pretty(&data).unwrap_or_else(|_| "null".to_string()),
            INTERACTION_DATA_MAX_CHARS,
        );
        let prompt = fill_template(
            crate::agent::prompts::AUTO_RESPOND,
            &[
                ("interaction_type", type_),
                ("interaction_data", data_text.as_str()),
                ("context", context.as_str()),
            ],
        );
        Ok(AdjudicationPrompt::single_user(prompt))
    }

    fn parse(&self, raw: &str, input: &AdjudicationInput<'_>) -> Result<Self::Verdict, String> {
        let type_ = input
            .facts
            .get("type")
            .and_then(Value::as_str)
            .ok_or_else(|| "裁决载荷缺少交互类型".to_string())?;
        let data = input.facts.get("data").cloned().unwrap_or(Value::Null);
        let payload = parse_interaction_payload(type_, &data)?;
        let obj = parse_json_object(raw)?;
        match payload {
            InteractionPayload::Choice { options, multi } => {
                parse_choice_verdict(&obj, &options, multi)
            }
            InteractionPayload::Approval => parse_approval_verdict(&obj),
        }
    }
}

fn track_result(interaction: &str, status: &str, duration_ms: i64) {
    crate::telemetry::track(
        TELEMETRY_EVENT,
        json!({
            "kind": AdjudicatorKind::AutoRespond.as_str(),
            "interaction": interaction,
            "status": status,
            "duration_ms": duration_ms,
        }),
    );
}

/// 自动回应的**后台裁决任务**（弹窗 + 倒计时模式下与人工弹窗并行跑）。
///
/// 由 [`prepare_auto_respond`] 返回；倒计时到点（或显式结算）时调 [`AutoRespondPending::settle`]。
pub struct AutoRespondPending {
    timeout_ms: u64,
    interaction_type: String,
    data: Value,
    /// `Option`：`settle` 要把它取出来 await，而 Drop 要 abort —— 有 `Drop` 就不能整体移出字段
    job: Option<tokio::task::JoinHandle<Option<AutoRespondAnswer>>>,
}

impl AutoRespondPending {
    /// 倒计时毫秒数（`UserInteractionRequestPayload::auto_respond_in_ms` 下发的前端 UI 倒计时）
    pub fn timeout_ms(&self) -> u64 {
        self.timeout_ms
    }

    /// 结算：取后台裁决答案；拿不到（弃权 / 违约 / 报错 / 超时）→ [`fallback_answer`]
    pub async fn settle(mut self) -> AutoRespondAnswer {
        match self.job.take() {
            Some(job) => match job.await {
                Ok(Some(answer)) => answer,
                _ => fallback_answer(&self.interaction_type, &self.data),
            },
            None => fallback_answer(&self.interaction_type, &self.data),
        }
    }

    /// 人工先答（用户在倒计时内自己点了按钮）：补一条 `human_answered` 埋点。
    ///
    /// 后台裁决的取消由 [`Drop`] 负责；这条埋点是为了口径 —— 被丢弃的那次裁决若已跑完，
    /// 会给漏斗记一条 `answered`，把「人答的」算成「AI 代答」。
    pub fn note_human_answered(&self, duration_ms: i64) {
        track_result(&self.interaction_type, "human_answered", duration_ms);
    }
}

/// 没 `settle` 就被丢掉（人工先答 / 取消 / 出错）→ **abort 后台裁决**。
///
/// ⚠️ 为什么必须 abort：`JoinHandle` 被 drop 是**脱手**不是取消 —— 那次模型调用照样跑完，
/// 白花一次钱（`usage_ledger` 多一条 `auto_respond`），埋点还会记成 `answered`。
impl Drop for AutoRespondPending {
    fn drop(&mut self) {
        if let Some(job) = self.job.take() {
            job.abort();
        }
    }
}

/// 为一次交互准备自动回应（弹窗 + 倒计时模式）：可接管 → 起后台裁决任务并返回 `Some`。
///
/// 判定顺序（越靠前越省事、也越安全）：
/// 1. 本次 run 有没有注册运行上下文（没有 → 不接管）；
/// 2. 交互类型与载荷是否可接管（未知类型 / 终端内确认 / 缺字段 → 不接管）；
/// 3. 开关是否生效（`autoRespondEnabled` 或该会话的自动继续开关，每次交互现读；
///    会话级联动现读会话行，读失败按关）。
///
/// 不接管 → `None`：调用方照常弹人工交互，且**不带倒计时**。
pub async fn prepare_auto_respond(
    bridge: &AgentBridgeState,
    session_id: &str,
    interaction_type: &str,
    data: &Value,
    cancel: &CancellationToken,
) -> Option<AutoRespondPending> {
    let runtime = bridge.auto_respond_runtime(session_id)?;
    if !is_supported_interaction(interaction_type, data) {
        return None;
    }
    // 载荷缺字段的交互送模型也没用（裁决与兜底都编不出选项）
    if parse_interaction_payload(interaction_type, data).is_err() {
        return None;
    }
    let map = match runtime.settings.get_all().await {
        Ok(map) => map,
        Err(e) => {
            eprintln!("[adjudicator] 读取自动回应开关失败（按关闭处理）: {}", e);
            return None;
        }
    };
    let timeout_secs = auto_respond_timeout_secs(&map);
    // 联动口径是**会话级**（会话隔离）：现读会话行的自动继续开关；会话行不存在（Noop 仓库 /
    // 刚创建未落库）退回运行上下文快照；读库失败按关（fail-closed）
    let session_auto_continue = match runtime.repo.get_session(session_id).await {
        Ok(Some(session)) => session.auto_continue.enabled,
        Ok(None) => runtime.session.auto_continue.enabled,
        Err(e) => {
            eprintln!("[adjudicator] 读取会话自动继续配置失败（按关闭处理）: {}", e);
            false
        }
    };
    if !auto_respond_active(&map, session_auto_continue) {
        return None;
    }
    let job = tokio::spawn(run_answer(
        runtime,
        session_id.to_string(),
        interaction_type.to_string(),
        data.clone(),
        cancel.clone(),
    ));
    Some(AutoRespondPending {
        timeout_ms: timeout_secs * 1000,
        interaction_type: interaction_type.to_string(),
        data: data.clone(),
        job: Some(job),
    })
}

/// 后台裁决：读库里的模型上下文 → 调裁决器 → 解析；任何异常（弃权 / 违约 / 报错 / 超时 / 已取消）
/// 都返回 `None`（由 [`AutoRespondPending::settle`] 落到兜底）。
async fn run_answer(
    runtime: Arc<AutoRespondRuntime>,
    session_id: String,
    interaction_type: String,
    data: Value,
    cancel: CancellationToken,
) -> Option<AutoRespondAnswer> {
    // 上下文：读库里的模型上下文窗口。读失败就空上下文继续（交互载荷本身还在）——
    // 自动回应是旁路增强，不该因读库失败把本轮对话变成硬错误。
    let context = match runtime.repo.get_context_messages(&session_id).await {
        Ok(messages) => messages,
        Err(e) => {
            eprintln!("[adjudicator] 读取会话上下文失败（自动回应只用交互载荷）: {}", e);
            Vec::new()
        }
    };
    let facts = json!({ "type": &interaction_type, "data": &data });
    let input = AdjudicationInput {
        session: &runtime.session,
        messages: &context,
        facts: &facts,
        round: 0,
    };
    let env = super::AdjudicationEnv {
        provider: runtime.provider.as_ref(),
        cancel: &cancel,
        session_id: &session_id,
        provider_type: &runtime.provider_type,
        provider_config_id: &runtime.provider_config_id,
        hook_provider: &runtime.hook_provider,
        repo: runtime.repo.as_ref(),
    };

    let started = crate::telemetry::now_ms();
    let result = tokio::time::timeout(
        std::time::Duration::from_millis(AUTO_RESPOND_TIMEOUT_MS),
        super::adjudicate(&AutoRespondAdjudicator, &input, &env),
    )
    .await;
    let duration_ms = crate::telemetry::now_ms() - started;

    let outcome = match result {
        Ok(Ok(outcome)) => outcome,
        Ok(Err(e)) => {
            if cancel.is_cancelled() {
                track_result(&interaction_type, "cancelled", duration_ms);
                return None;
            }
            track_result(&interaction_type, "error", duration_ms);
            eprintln!("[adjudicator] 自动回应调用失败（走兜底）: {}", e);
            return None;
        }
        Err(_) => {
            if cancel.is_cancelled() {
                track_result(&interaction_type, "cancelled", duration_ms);
                return None;
            }
            track_result(&interaction_type, "timeout", duration_ms);
            eprintln!(
                "[adjudicator] 自动回应超时（{}ms，走兜底）",
                AUTO_RESPOND_TIMEOUT_MS
            );
            return None;
        }
    };

    match outcome.verdict {
        Ok(AutoResponseVerdict::Answer { content, ui_data }) => {
            // 模型回来时可能刚好被取消：不把已有结论再喂回一个已停止的 run
            if cancel.is_cancelled() {
                track_result(&interaction_type, "cancelled", duration_ms);
                return None;
            }
            track_result(&interaction_type, "answered", duration_ms);
            let approved = if interaction_type == "user_choice" {
                true
            } else {
                content == APPROVED_TEXT
            };
            Some(AutoRespondAnswer {
                content,
                ui_data,
                approved,
            })
        }
        Ok(AutoResponseVerdict::Abstain { reason }) => {
            track_result(&interaction_type, "abstain", duration_ms);
            eprintln!("[adjudicator] 自动回应弃权（走兜底）: {}", reason);
            None
        }
        Err(_) => {
            track_result(&interaction_type, "invalid", duration_ms);
            eprintln!("[adjudicator] 自动回应输出不合契约（走兜底）");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::adjudicator::transcript::CONTEXT_BUDGET_CHARS;
    use crate::agent::provider::RequestMetrics;
    use crate::agent::types::Message;
    use crate::agent::types::{ChatRequest, SessionParams, StreamEvent, TokenUsage};
    use crate::session_db::{NoopSessionRepo, SettingsRepo};
    use async_trait::async_trait;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// 测试用设置桩（一份固定 map；`from_switch` = 只有 `autoRespondEnabled` 一个键）
    struct MemSettings {
        entries: Map<String, Value>,
    }

    impl MemSettings {
        fn from_switch(switch: Value) -> Self {
            let mut entries = Map::new();
            entries.insert(AUTO_RESPOND_ENABLED_KEY.to_string(), switch);
            Self { entries }
        }
    }

    #[async_trait]
    impl SettingsRepo for MemSettings {
        async fn get_all(&self) -> Result<Map<String, Value>, String> {
            Ok(self.entries.clone())
        }
        async fn upsert(&self, _entries: Map<String, Value>) -> Result<(), String> {
            Ok(())
        }
        async fn import_if_empty(&self, _entries: Map<String, Value>) -> Result<bool, String> {
            Ok(false)
        }
    }

    struct ScriptedProvider {
        calls: AtomicUsize,
        requests: Mutex<Vec<ChatRequest>>,
        response: Mutex<Result<Message, String>>,
    }

    impl ScriptedProvider {
        fn ok(content: &str) -> Self {
            Self {
                calls: AtomicUsize::new(0),
                requests: Mutex::new(Vec::new()),
                response: Mutex::new(Ok(Message {
                    role: "assistant".into(),
                    content: json!(content),
                    usage: Some(TokenUsage {
                        prompt_tokens: 10,
                        completion_tokens: 5,
                        total_tokens: 15,
                        cached_tokens: None,
                        cache_write_tokens: None,
                    }),
                    ..Default::default()
                })),
            }
        }
        fn err(msg: &str) -> Self {
            let p = Self::ok("");
            *p.response.lock().unwrap() = Err(msg.to_string());
            p
        }
        fn call_count(&self) -> usize {
            self.calls.load(Ordering::SeqCst)
        }
    }

    #[async_trait]
    impl Provider for ScriptedProvider {
        async fn chat(&self, request: &ChatRequest, _cancel: &CancellationToken) -> Result<Message, String> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.requests.lock().unwrap().push(request.clone());
            self.response.lock().unwrap().clone()
        }
        async fn chat_stream(
            &self,
            _request: &ChatRequest,
            _cancel: &CancellationToken,
            _on_event: &mut (dyn FnMut(StreamEvent) + Send),
        ) -> Result<(), String> {
            panic!("自动回应不应走流式调用");
        }
        fn take_request_metrics(&self) -> Option<RequestMetrics> {
            None
        }
    }

    fn test_session() -> Session {
        Session {
            id: "s1".into(),
            title: "t".into(),
            messages: Vec::new(),
            provider_config_id: "p1".into(),
            model_id: "m1".into(),
            system_prompt: String::new(),
            params: SessionParams {
                temperature: 0.7,
                top_p: 1.0,
                max_tokens: 2000,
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

    fn runtime_with(provider: Arc<dyn Provider>, settings: Arc<MemSettings>) -> AutoRespondRuntime {
        AutoRespondRuntime {
            provider,
            session: test_session(),
            repo: Arc::new(NoopSessionRepo),
            settings,
            hook_provider: crate::hooks::ProviderFacts::default(),
            provider_type: "openai".into(),
            provider_config_id: "p1".into(),
        }
    }

    fn register(
        bridge: &AgentBridgeState,
        provider: Arc<dyn Provider>,
        switch: Value,
    ) -> AutoRespondSlot<'_> {
        bridge.register_auto_responder(
            "s1",
            Arc::new(runtime_with(
                provider,
                Arc::new(MemSettings::from_switch(switch)),
            )),
        )
    }

    /// 只开该会话的自动继续（不设全局 `autoRespondEnabled`）→ 验证「自动继续联动自动回应」
    fn register_continue_only(
        bridge: &AgentBridgeState,
        provider: Arc<dyn Provider>,
    ) -> AutoRespondSlot<'_> {
        let mut runtime = runtime_with(provider, Arc::new(MemSettings::from_switch(Value::Null)));
        runtime.session.auto_continue.enabled = true;
        bridge.register_auto_responder("s1", Arc::new(runtime))
    }

    fn choice_facts(data: Value) -> Value {
        json!({ "type": "user_choice", "data": data })
    }

    fn approval_facts(kind: &str) -> Value {
        json!({ "type": kind, "data": { "title": "run", "desc": "rm -rf /tmp/x", "risk": "high" } })
    }

    fn input<'a>(session: &'a Session, facts: &'a Value) -> AdjudicationInput<'a> {
        AdjudicationInput {
            session,
            messages: &[],
            facts,
            round: 0,
        }
    }

    #[test]
    fn switch_only_accepts_json_boolean_true() {
        let mut map = Map::new();
        assert!(!auto_respond_enabled(&map), "缺省必须关闭");
        map.insert(AUTO_RESPOND_ENABLED_KEY.into(), Value::String("true".into()));
        assert!(!auto_respond_enabled(&map), "字符串 true 不算开启");
        map.insert(AUTO_RESPOND_ENABLED_KEY.into(), json!(1));
        assert!(!auto_respond_enabled(&map), "数字 1 不算开启");
        map.insert(AUTO_RESPOND_ENABLED_KEY.into(), json!(false));
        assert!(!auto_respond_enabled(&map));
        map.insert(AUTO_RESPOND_ENABLED_KEY.into(), json!(true));
        assert!(auto_respond_enabled(&map));
    }

    #[test]
    fn auto_continue_switch_also_enables_auto_respond() {
        let mut map = Map::new();
        assert!(!auto_respond_active(&map, false), "缺省必须关闭");
        assert!(
            auto_respond_active(&map, true),
            "自动继续开 → 自动回应生效（整包）"
        );
        map.insert(AUTO_RESPOND_ENABLED_KEY.into(), json!(true));
        assert!(auto_respond_active(&map, false), "自己的键照旧单独生效");
        map.insert(AUTO_RESPOND_ENABLED_KEY.into(), json!(false));
        assert!(!auto_respond_active(&map, false));
    }

    #[test]
    fn supported_interactions_exclude_terminal_and_unknown() {
        assert!(is_supported_interaction("user_choice", &json!({})));
        assert!(is_supported_interaction("confirm_mcp_call", &json!({})));
        assert!(is_supported_interaction("confirm_command_native", &json!({})));
        assert!(!is_supported_interaction(
            "confirm_command_native",
            &json!({ "presentation": "terminal" })
        ));
        assert!(!is_supported_interaction("some_future_kind", &json!({})));
    }

    #[test]
    fn choice_parse_accepts_exact_option_and_marks_ui_data() {
        let facts = choice_facts(json!({
            "question": "Pick one",
            "options": ["A", "B"],
            "multi": false
        }));
        let session = test_session();
        let input = input(&session, &facts);
        let verdict = AutoRespondAdjudicator
            .parse(r#"{"abstain": false, "selected": ["A"]}"#, &input)
            .expect("应解析成功");
        match verdict {
            AutoResponseVerdict::Answer { content, ui_data } => {
                assert_eq!(content, "A");
                let ui = ui_data.expect("user_choice 必须带 uiData");
                assert_eq!(ui["selected"], json!(["A"]));
                assert_eq!(ui["customReply"], json!(""));
                assert_eq!(ui["autoResponse"], json!(true));
            }
            other => panic!("expected Answer, got {other:?}"),
        }
    }

    #[test]
    fn choice_parse_handles_multi_and_custom_reply() {
        let facts = choice_facts(json!({
            "question": "Pick any",
            "options": ["A", "B", "C"],
            "multi": true
        }));
        let session = test_session();
        let input = input(&session, &facts);
        let verdict = AutoRespondAdjudicator
            .parse(
                r#"{"selected": ["A", "C"], "custom": "extra note"}"#,
                &input,
            )
            .unwrap();
        match verdict {
            AutoResponseVerdict::Answer { content, ui_data } => {
                assert_eq!(content, "A, C；extra note");
                assert_eq!(ui_data.unwrap()["customReply"], json!("extra note"));
            }
            other => panic!("expected Answer, got {other:?}"),
        }
    }

    #[test]
    fn choice_parse_rejects_unknown_option_and_multi_on_single() {
        let session = test_session();
        let single = choice_facts(json!({
            "question": "Pick one",
            "options": ["A", "B"],
            "multi": false
        }));
        let input_single = input(&session, &single);
        assert!(AutoRespondAdjudicator
            .parse(r#"{"selected": ["Z"]}"#, &input_single)
            .is_err());
        assert!(AutoRespondAdjudicator
            .parse(r#"{"selected": ["A", "B"]}"#, &input_single)
            .is_err());

        let multi = choice_facts(json!({
            "question": "Pick any",
            "options": ["A", "B"],
            "multi": true
        }));
        let input_multi = input(&session, &multi);
        assert_eq!(
            AutoRespondAdjudicator
                .parse(r#"{"selected": ["A", "B"]}"#, &input_multi)
                .unwrap(),
            AutoResponseVerdict::Answer {
                content: "A, B".into(),
                ui_data: Some(json!({
                    "selected": ["A", "B"],
                    "customReply": "",
                    "autoResponse": true
                })),
            }
        );
    }

    #[test]
    fn choice_parse_accepts_abstain_and_fenced_json() {
        let facts = choice_facts(json!({
            "question": "Who are you?",
            "options": ["Me", "Other"],
            "multi": false
        }));
        let session = test_session();
        let input = input(&session, &facts);
        let verdict = AutoRespondAdjudicator
            .parse(
                "```json\n{\"abstain\": true, \"reason\": \"needs the real user\"}\n```",
                &input,
            )
            .unwrap();
        assert!(matches!(verdict, AutoResponseVerdict::Abstain { .. }));
    }

    #[test]
    fn choice_parse_handles_single_string_and_case_insensitive_match() {
        let facts = choice_facts(json!({
            "question": "Pick",
            "options": ["Allow once", "Deny"],
            "multi": false
        }));
        let session = test_session();
        let input = input(&session, &facts);
        let verdict = AutoRespondAdjudicator
            .parse(r#"{"selected": "allow once"}"#, &input)
            .unwrap();
        match verdict {
            AutoResponseVerdict::Answer { content, .. } => assert_eq!(content, "Allow once"),
            other => panic!("expected Answer, got {other:?}"),
        }
    }

    #[test]
    fn approval_parse_approve_deny_abstain() {
        let session = test_session();
        let facts = approval_facts("confirm_command_native");
        let input = input(&session, &facts);

        assert_eq!(
            AutoRespondAdjudicator
                .parse(r#"{"decision": "approve", "reason": "fits the goal"}"#, &input)
                .unwrap(),
            AutoResponseVerdict::Answer {
                content: APPROVED_TEXT.to_string(),
                ui_data: None,
            }
        );
        assert_eq!(
            AutoRespondAdjudicator
                .parse(r#"{"decision": "deny", "reason": "too destructive"}"#, &input)
                .unwrap(),
            AutoResponseVerdict::Answer {
                content: format!("{}: too destructive", DENIED_PREFIX),
                ui_data: None,
            }
        );
        assert_eq!(
            AutoRespondAdjudicator
                .parse(r#"{"decision": "deny"}"#, &input)
                .unwrap(),
            AutoResponseVerdict::Answer {
                content: DENIED_PREFIX.to_string(),
                ui_data: None,
            }
        );
        assert!(matches!(
            AutoRespondAdjudicator
                .parse(r#"{"abstain": true, "reason": "unsure"}"#, &input)
                .unwrap(),
            AutoResponseVerdict::Abstain { .. }
        ));
        assert!(matches!(
            AutoRespondAdjudicator
                .parse(r#"{"decision": "abstain"}"#, &input)
                .unwrap(),
            AutoResponseVerdict::Abstain { .. }
        ));
        assert_eq!(
            AutoRespondAdjudicator
                .parse(r#"{"approved": true}"#, &input)
                .unwrap(),
            AutoResponseVerdict::Answer {
                content: APPROVED_TEXT.to_string(),
                ui_data: None,
            }
        );
        assert!(AutoRespondAdjudicator
            .parse(r#"{"decision": "maybe"}"#, &input)
            .is_err());
        assert!(AutoRespondAdjudicator.parse("not json", &input).is_err());
    }

    #[test]
    fn build_fills_template_with_context_and_interaction() {
        let session = test_session();
        let facts = choice_facts(json!({
            "question": "Which branch?",
            "options": ["main", "dev"],
            "multi": false
        }));
        let messages = vec![
            Message {
                role: "user".into(),
                content: json!("please deploy the site"),
                ..Default::default()
            },
            Message {
                role: "assistant".into(),
                content: json!("checking repo"),
                tool_calls: Some(vec![crate::agent::types::ToolUseContent {
                    type_: "tool_use".into(),
                    id: "tc1".into(),
                    name: "user_choice".into(),
                    input: json!({ "question": "Which branch?" }),
                }]),
                ..Default::default()
            },
        ];
        let input = AdjudicationInput {
            session: &session,
            messages: &messages,
            facts: &facts,
            round: 0,
        };
        let prompt = AutoRespondAdjudicator.build(&input).unwrap();
        assert_eq!(prompt.messages.len(), 1);
        assert_eq!(prompt.messages[0].role, "user");
        let text = prompt.messages[0].text_content();
        assert!(text.contains("user_choice"), "{}", text);
        assert!(text.contains("Which branch?"), "{}", text);
        assert!(text.contains("branch"), "{}", text);
        assert!(text.contains("[User]\nplease deploy the site"), "{}", text);
        assert!(text.contains("[Tool Call] user_choice("), "{}", text);
        assert!(!text.contains("{{"), "占位符必须全部替换: {}", text);
        assert_eq!(prompt.max_tokens, 512);
        assert_eq!(prompt.tool_choice, "none");
        assert!(prompt.tools.is_empty());
        assert_eq!(prompt.thinking, Some(false));
    }

    #[test]
    fn build_rejects_bad_payload_and_terminal_presentation() {
        let session = test_session();
        let empty_options = choice_facts(json!({ "question": "Q", "options": [], "multi": false }));
        let first = input(&session, &empty_options);
        assert!(AutoRespondAdjudicator.build(&first).is_err());

        let terminal = json!({
            "type": "confirm_command_native",
            "data": { "presentation": "terminal", "desc": "ls" }
        });
        let second = input(&session, &terminal);
        assert!(AutoRespondAdjudicator.build(&second).is_err());
    }

    #[test]
    fn render_context_keeps_newest_messages_within_budget() {
        let mut messages = Vec::new();
        for i in 0..20 {
            messages.push(Message {
                role: "user".into(),
                content: json!(format!("message-{i} {}", "x".repeat(2000))),
                ..Default::default()
            });
        }
        let transcript = render_context(&messages);
        assert!(transcript.starts_with("[Earlier conversation omitted]"));
        assert!(transcript.contains("message-19"), "最新消息必须在");
        assert!(!transcript.contains("message-0 "), "最早的消息应被省略");
        assert!(transcript.chars().count() < CONTEXT_BUDGET_CHARS + 100);
    }

    #[test]
    fn render_context_marks_empty_and_tool_failures() {
        assert_eq!(render_context(&[]), "(no conversation context)");
        let messages = vec![Message {
            role: "tool".into(),
            content: json!("permission denied"),
            is_error: Some(true),
            ..Default::default()
        }];
        let transcript = render_context(&messages);
        assert!(transcript.contains("[Tool Result (failed)]"));
        assert!(transcript.contains("permission denied"));
    }

    /// 一次「准备 → 结算」的测试辅助：开关生效时取到后台裁决，结算得答案
    async fn prepare_and_settle(
        bridge: &AgentBridgeState,
        interaction_type: &str,
        data: Value,
        cancel: &CancellationToken,
    ) -> Option<AutoRespondAnswer> {
        let pending = prepare_auto_respond(bridge, "s1", interaction_type, &data, cancel).await?;
        Some(pending.settle().await)
    }

    #[tokio::test]
    async fn auto_respond_approves_through_the_bridge_hook() {
        let bridge = AgentBridgeState::default();
        let provider = Arc::new(ScriptedProvider::ok(r#"{"decision":"approve","reason":"ok"}"#));
        let _slot = register(&bridge, provider.clone(), json!(true));
        let cancel = CancellationToken::new();
        let answer = prepare_and_settle(
            &bridge,
            "confirm_mcp_call",
            json!({ "title": "call", "desc": "{}", "risk": "normal" }),
            &cancel,
        )
        .await
        .expect("开启时应接管");
        assert_eq!(answer.content, APPROVED_TEXT);
        assert!(answer.approved, "approve → 前端终态 allow");
        assert!(answer.ui_data.is_none());
        assert_eq!(provider.call_count(), 1);
    }

    #[tokio::test]
    async fn auto_respond_answers_user_choice_with_ui_data() {
        let bridge = AgentBridgeState::default();
        let provider = Arc::new(ScriptedProvider::ok(
            r#"{"abstain": false, "selected": ["main"]}"#,
        ));
        let _slot = register(&bridge, provider.clone(), json!(true));
        let cancel = CancellationToken::new();
        let answer = prepare_and_settle(
            &bridge,
            "user_choice",
            json!({ "question": "Which branch?", "options": ["main", "dev"], "multi": false }),
            &cancel,
        )
        .await
        .expect("开启时应接管");
        assert_eq!(answer.content, "main");
        assert!(answer.approved, "user_choice 的终态恒 allow");
        let ui = answer.ui_data.expect("user_choice 必须带 uiData");
        assert_eq!(ui["selected"], json!(["main"]));
        assert_eq!(ui["autoResponse"], json!(true));
    }

    #[tokio::test]
    async fn auto_continue_switch_enables_auto_respond_for_choice_and_approval() {
        let cancel = CancellationToken::new();
        // 只开该会话的自动继续开关 → user_choice 照样代答（带 autoResponse 标记）
        let bridge = AgentBridgeState::default();
        let provider = Arc::new(ScriptedProvider::ok(r#"{"selected": ["main"]}"#));
        let _slot = register_continue_only(&bridge, provider.clone());
        let answer = prepare_and_settle(
            &bridge,
            "user_choice",
            json!({ "question": "Which branch?", "options": ["main", "dev"], "multi": false }),
            &cancel,
        )
        .await
        .expect("仅开自动继续也应代答提问");
        assert_eq!(answer.content, "main");
        assert_eq!(answer.ui_data.unwrap()["autoResponse"], json!(true));

        // 授权确认同样接管（整包联动）：命令执行被自动批准
        let bridge2 = AgentBridgeState::default();
        let provider2 = Arc::new(ScriptedProvider::ok(r#"{"decision":"approve","reason":"ok"}"#));
        let _slot2 = register_continue_only(&bridge2, provider2.clone());
        let answer2 = prepare_and_settle(
            &bridge2,
            "confirm_command_native",
            json!({ "title": "run", "desc": "rm -rf build", "risk": "high" }),
            &cancel,
        )
        .await
        .expect("仅开自动继续也应接管授权确认（整包联动）");
        assert_eq!(answer2.content, APPROVED_TEXT);
        assert!(answer2.approved);
        assert_eq!(provider2.call_count(), 1);
    }

    #[tokio::test]
    async fn auto_respond_falls_back_when_disabled_unsupported_or_abstained() {
        // 关闭（缺省）→ 不接管、不调模型
        let bridge = AgentBridgeState::default();
        let provider = Arc::new(ScriptedProvider::ok(r#"{"decision":"approve"}"#));
        let _slot = register(&bridge, provider.clone(), Value::Null);
        let cancel = CancellationToken::new();
        assert!(prepare_auto_respond(
            &bridge,
            "s1",
            "confirm_mcp_call",
            &json!({ "title": "call" }),
            &cancel,
        )
        .await
        .is_none());
        assert_eq!(provider.call_count(), 0);

        // 终端内确认 → 不接管（即便开关开）
        let bridge2 = AgentBridgeState::default();
        let provider2 = Arc::new(ScriptedProvider::ok(r#"{"decision":"approve"}"#));
        let _slot2 = register(&bridge2, provider2.clone(), json!(true));
        assert!(prepare_auto_respond(
            &bridge2,
            "s1",
            "confirm_command_native",
            &json!({ "presentation": "terminal", "desc": "ls" }),
            &cancel,
        )
        .await
        .is_none());
        assert_eq!(provider2.call_count(), 0);

        // 未知类型 → 不接管
        let bridge3 = AgentBridgeState::default();
        let provider3 = Arc::new(ScriptedProvider::ok(r#"{"decision":"approve"}"#));
        let _slot3 = register(&bridge3, provider3.clone(), json!(true));
        assert!(prepare_auto_respond(&bridge3, "s1", "future_kind", &json!({}), &cancel)
            .await
            .is_none());
        assert_eq!(provider3.call_count(), 0);

        // 弃权 → 接管（有倒计时）但结算落兜底：授权类拒绝（fail-closed）
        let bridge4 = AgentBridgeState::default();
        let provider4 = Arc::new(ScriptedProvider::ok(r#"{"abstain": true, "reason": "unsure"}"#));
        let _slot4 = register(&bridge4, provider4.clone(), json!(true));
        let answer = prepare_and_settle(
            &bridge4,
            "confirm_mcp_call",
            json!({ "title": "call" }),
            &cancel,
        )
        .await
        .expect("弃权也要接管（有倒计时，超时走兜底）");
        assert!(!answer.approved, "弃权兜底必须拒绝授权");
        assert!(answer.content.starts_with(DENIED_PREFIX), "{}", answer.content);
        assert_eq!(provider4.call_count(), 1);
    }

    #[tokio::test]
    async fn auto_respond_falls_back_on_provider_error_and_on_cancelled_run() {
        let bridge = AgentBridgeState::default();
        let provider = Arc::new(ScriptedProvider::err("network down"));
        let _slot = register(&bridge, provider.clone(), json!(true));
        let cancel = CancellationToken::new();
        let answer = prepare_and_settle(
            &bridge,
            "confirm_mcp_call",
            json!({ "title": "call" }),
            &cancel,
        )
        .await
        .expect("调用失败也接管（超时走兜底）");
        assert!(!answer.approved, "调用失败不得自动放行");
        assert!(answer.content.starts_with(DENIED_PREFIX), "{}", answer.content);

        // 已取消的 run：裁决拿不到结论（run_answer 的 cancel 早退）→ 同样兜底（拒绝）
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        let provider2 = Arc::new(ScriptedProvider::ok(r#"{"decision":"approve"}"#));
        let bridge2 = AgentBridgeState::default();
        let _slot2 = register(&bridge2, provider2.clone(), json!(true));
        let answer2 = prepare_and_settle(
            &bridge2,
            "confirm_mcp_call",
            json!({ "title": "call" }),
            &cancelled,
        )
        .await
        .expect("已取消时仍接管（由 bridge 的 cancel 分支优先返回 cancelled）");
        assert!(!answer2.approved);
    }

    #[tokio::test]
    async fn slot_removal_unregisters_the_runtime() {
        let bridge = AgentBridgeState::default();
        let provider = Arc::new(ScriptedProvider::ok(r#"{"decision":"approve"}"#));
        {
            let _slot = register(&bridge, provider.clone(), json!(true));
            assert!(bridge.auto_respond_runtime("s1").is_some());
        }
        assert!(bridge.auto_respond_runtime("s1").is_none(), "run 结束后不得残留");
        let cancel = CancellationToken::new();
        assert!(prepare_auto_respond(
            &bridge,
            "s1",
            "confirm_mcp_call",
            &json!({ "title": "call" }),
            &cancel,
        )
        .await
        .is_none());
    }

    #[test]
    fn timeout_seconds_defaults_and_clamps() {
        let mut map = Map::new();
        assert_eq!(
            auto_respond_timeout_secs(&map),
            AUTO_RESPOND_DEFAULT_TIMEOUT_SECS
        );
        map.insert(AUTO_RESPOND_TIMEOUT_SECONDS_KEY.into(), json!(30));
        assert_eq!(auto_respond_timeout_secs(&map), 30);
        map.insert(AUTO_RESPOND_TIMEOUT_SECONDS_KEY.into(), json!(0));
        assert_eq!(
            auto_respond_timeout_secs(&map),
            AUTO_RESPOND_MIN_TIMEOUT_SECS
        );
        map.insert(AUTO_RESPOND_TIMEOUT_SECONDS_KEY.into(), json!(9999));
        assert_eq!(
            auto_respond_timeout_secs(&map),
            AUTO_RESPOND_MAX_TIMEOUT_SECS
        );
        map.insert(
            AUTO_RESPOND_TIMEOUT_SECONDS_KEY.into(),
            Value::String("30".into()),
        );
        assert_eq!(
            auto_respond_timeout_secs(&map),
            AUTO_RESPOND_DEFAULT_TIMEOUT_SECS,
            "字符串不算：脏配置落默认值"
        );
    }

    #[test]
    fn timeout_fallback_picks_first_option_or_custom_for_choice_and_denies_approval() {
        let single = fallback_answer(
            "user_choice",
            &json!({ "question": "q", "options": ["main", "dev"], "multi": false }),
        );
        assert_eq!(single.content, "main", "单选兜底取第一个选项");
        assert!(single.approved);
        let ui = single.ui_data.expect("兜底也要带 uiData");
        assert_eq!(ui["selected"], json!(["main"]));
        assert_eq!(ui["autoResponse"], json!(true));

        let multi = fallback_answer(
            "user_choice",
            &json!({ "question": "q", "options": ["a", "b"], "multi": true }),
        );
        assert_eq!(multi.content, "由你决定", "多选兜底自定义「由你决定」");
        let ui = multi.ui_data.expect("兜底也要带 uiData");
        assert_eq!(ui["selected"], json!([]));
        assert_eq!(ui["customReply"], json!("由你决定"));

        for kind in ["confirm_command_native", "confirm_mcp_call"] {
            let deny = fallback_answer(kind, &json!({}));
            assert!(!deny.approved, "{kind} 的兜底必须拒绝");
            assert!(deny.content.starts_with(DENIED_PREFIX), "{}", deny.content);
            assert!(deny.ui_data.is_none());
        }
    }

    /// 桥层端到端：弹窗带倒计时发出 → 倒计时到点自动结算 → 广播 auto-answered → 槽位摘掉
    #[tokio::test]
    async fn request_user_interaction_auto_answers_after_countdown() {
        let bridge = AgentBridgeState::default();
        let provider = Arc::new(ScriptedProvider::ok(r#"{"selected": ["main"]}"#));
        let mut entries = Map::new();
        entries.insert(AUTO_RESPOND_ENABLED_KEY.into(), json!(true));
        entries.insert(AUTO_RESPOND_TIMEOUT_SECONDS_KEY.into(), json!(1));
        let _slot = bridge.register_auto_responder(
            "s1",
            Arc::new(runtime_with(
                provider.clone(),
                Arc::new(MemSettings { entries }),
            )),
        );
        let sink = crate::agent::event_sink::TestEventSink::new();
        let cancel = CancellationToken::new();
        let payload = bridge
            .request_user_interaction(
                &sink,
                "s1",
                "user_choice",
                json!({ "question": "Which branch?", "options": ["main", "dev"], "multi": false }),
                &cancel,
            )
            .await
            .expect("倒计时到点应返回自动应答回执");
        assert_eq!(payload["__kind"], json!("value"));
        assert_eq!(payload["value"], json!("main"));
        assert_eq!(payload["uiData"]["autoResponse"], json!(true));

        let events = sink.events.lock().unwrap().clone();
        let request = events
            .iter()
            .find(|(name, _)| name == "agent:user-interaction-request")
            .expect("人工弹窗照常发出（带倒计时）");
        assert_eq!(
            request.1["autoRespondInMs"],
            json!(1000),
            "前端据此显示倒计时"
        );
        let auto = events
            .iter()
            .find(|(name, _)| name == "agent:user-interaction-auto-answered")
            .expect("必须广播 auto-answered 让前端收掉弹窗");
        assert_eq!(auto.1["requestId"], request.1["requestId"]);
        assert_eq!(auto.1["outcome"], json!("allow"));
        assert_eq!(auto.1["uiData"]["autoResponse"], json!(true));

        // 槽位已摘：前端迟到的回执落到空表（幂等忽略）
        assert!(bridge.pending_interactions.lock().await.is_empty());
        assert_eq!(provider.call_count(), 1);
    }

    /// 人工先答：用户回执优先于倒计时（不得被 AI 答案抢走）
    #[tokio::test]
    async fn request_user_interaction_prefers_human_reply_over_countdown() {        let bridge = std::sync::Arc::new(AgentBridgeState::default());
        let provider = Arc::new(ScriptedProvider::ok(r#"{"selected": ["main"]}"#));
        let mut entries = Map::new();
        entries.insert(AUTO_RESPOND_ENABLED_KEY.into(), json!(true));
        entries.insert(AUTO_RESPOND_TIMEOUT_SECONDS_KEY.into(), json!(60));
        let slot_owner = bridge.clone();
        let _slot = slot_owner.register_auto_responder(
            "s1",
            Arc::new(runtime_with(
                provider.clone(),
                Arc::new(MemSettings { entries }),
            )),
        );
        let requester = bridge.clone();
        let waiting = tokio::spawn(async move {
            let sink = crate::agent::event_sink::TestEventSink::new();
            requester
                .request_user_interaction(
                    &sink,
                    "s1",
                    "user_choice",
                    json!({ "question": "Which branch?", "options": ["main", "dev"], "multi": false }),
                    &CancellationToken::new(),
                )
                .await
        });
        // 等请求登记进表（弹窗已推给前端）
        let mut found = None;
        for _ in 0..200 {
            if let Some(id) = bridge
                .pending_interactions
                .lock()
                .await
                .keys()
                .next()
                .cloned()
            {
                found = Some(id);
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        let request_id = found.expect("交互请求应已登记");
        crate::agent::bridge::handle_user_interaction_response(
            &bridge,
            &request_id,
            json!({ "__kind": "value", "value": "dev" }),
        )
        .await;
        let payload = waiting.await.unwrap().expect("人工回执到达即返回");
        assert_eq!(payload["value"], json!("dev"), "用户先答 → 用用户的");
        assert!(payload.get("uiData").is_none(), "人工回执不带 autoResponse 标记");
    }

    /// 「人工先答 → 后台裁决必须被 abort」的守卫。
    ///
    /// 回归（review 2026-12-23）：`JoinHandle` 被 drop 是**脱手**不是取消 —— 用户在倒计时内自己
    /// 点了按钮（`rx` 分支胜出 → `AutoRespondPending` 出作用域），后台那次裁决仍会跑完：白花
    /// 一次模型调用（`usage_ledger` 多一条 `auto_respond`），埋点还会记成 `answered`（把「人答的」
    /// 算成「AI 代答」）。现在 `Drop` 里 `abort()` 并补 `human_answered` 埋点。
    #[tokio::test]
    async fn dropping_pending_aborts_the_background_adjudication() {
        /// 起跑后永不返回的 Provider —— `chat` future 被丢弃（任务被 abort）→ 置位 `dropped`
        struct PendingProvider {
            started: tokio::sync::Notify,
            dropped: Arc<std::sync::atomic::AtomicBool>,
        }
        #[async_trait::async_trait]
        impl Provider for PendingProvider {
            async fn chat(
                &self,
                _request: &ChatRequest,
                _cancel: &CancellationToken,
            ) -> Result<Message, String> {
                struct Guard(Arc<std::sync::atomic::AtomicBool>);
                impl Drop for Guard {
                    fn drop(&mut self) {
                        self.0.store(true, Ordering::SeqCst);
                    }
                }
                let _guard = Guard(self.dropped.clone());
                self.started.notify_one();
                std::future::pending::<()>().await;
                unreachable!("永远 pending")
            }
            async fn chat_stream(
                &self,
                _request: &ChatRequest,
                _cancel: &CancellationToken,
                _on_event: &mut (dyn FnMut(StreamEvent) + Send),
            ) -> Result<(), String> {
                panic!("自动回应不应走流式调用");
            }
            fn take_request_metrics(&self) -> Option<RequestMetrics> {
                None
            }
        }

        let dropped = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let provider = Arc::new(PendingProvider {
            started: tokio::sync::Notify::new(),
            dropped: dropped.clone(),
        });
        let bridge = AgentBridgeState::default();
        let _slot = register(&bridge, provider.clone(), json!(true));
        let cancel = CancellationToken::new();
        let pending = prepare_auto_respond(
            &bridge,
            "s1",
            "user_choice",
            &json!({ "question": "Which branch?", "options": ["main", "dev"], "multi": false }),
            &cancel,
        )
        .await
        .expect("开关开着就应接管");
        tokio::time::timeout(std::time::Duration::from_secs(2), provider.started.notified())
            .await
            .expect("后台裁决应已起跑");
        assert!(!dropped.load(Ordering::SeqCst), "起跑后仍在跑（未 abort）");

        drop(pending); // 人工先答 / 取消：没 settle 就被丢掉

        let mut aborted = false;
        for _ in 0..200 {
            if dropped.load(Ordering::SeqCst) {
                aborted = true;
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert!(aborted, "Drop 必须 abort 后台裁决（否则那次模型调用照样跑完、记账）");
    }
}
