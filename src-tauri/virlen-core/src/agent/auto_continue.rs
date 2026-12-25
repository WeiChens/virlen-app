//! 自动继续（auto-continue）—— 引擎停止点的「是否继续 / 怎么压缩」决策与外循环辅助。
//!
//! ## 做什么
//! 大任务跨多轮对话时，模型写完一轮回复（`FinalAnswer`）或工具轮次耗尽（`RoundsExhausted`）
//! 就会停下。开关开启时，这里让**自动继续裁决器**（[`AutoContinueAdjudicator`]）判断任务是否还要
//! 继续；需要时先按裁决结果压缩上下文（上下文达到触发线时）、再自动注入一条 `继续` 用户消息，
//! 把 agent 循环接着跑下去。
//!
//! ## 压缩时机（2026-12-23 用户定）
//! **agent 执行循环（工具轮次之间）不压缩**：轮次边界只在上下文**已超硬阈值**（本会被
//! `execute_llm_round` 入口报错终止本轮）时强制压缩再继续本轮；按触发线的压缩只在
//! **agent 结束循环的停止点**（外循环，裁决 `continue` 之后）。
//!
//! ## 口径（唯一源）
//! - 触发线 `trigger_tokens = min(round(window × contextAutoCompressThreshold / 100), hard)`，
//!   `used >= trigger_tokens` → 停止点需要压缩（**不读** `contextAutoCompress` 开关）。
//! - **超硬阈值必压**：`used > hard` 时轮次边界不看触发线 / no_gain 闸，强制压缩再继续本轮
//!   （不压就会在 `execute_llm_round` 入口报错终止）；裁决失败（非取消）回退设置里的默认压缩方式
//!   `contextCompressMode`（缺省 / 脏值 → `ai`）；压后仍超硬阈值 / 压缩失败 → `Err`。
//!   ⚠️ **压完没降就不再压**：上一轮边界刚压过、这一轮实测占用仍 ≥ 压前（超硬阈值）→ 直接 `Err`
//!   （实际提示与 `contextTokens` 估算不符时，再压只会每轮白烧钱且越压越大，见 `auto_continue_round_boundary`）。
//! - **60% 强制规则**：裁决为 `raw` / `prune` 时干跑估算 `post`；若
//!   `post × 100 >= window × 60`（预计压缩后占用 ≥ 窗口 60%）→ 强制改走 `ai` 摘要压缩
//!   （有过压缩历史后 raw/prune 的压缩率会明显下降，只有摘要能真正腾出空间）。
//! - 「继续」消息：`role="user"`、`content="继续"`、`uiData={autoContinue:true, round:N}`。
//! - 任务文本 `task`：上下文中最后一条**非**自动继续注入的 `user` 消息（截断 2000 字符）。
//!
//! ## 会话级配置（会话隔离）
//! 开关 / 最多继续次数 / 结束条件提示词存在**会话行** `Session.auto_continue`
//! （[`AutoContinuePrefs`]，见 `agent/types.rs`）—— 每个会话独立，互不影响；
//! 新会话默认关 / 30 / 默认提示词。全局 `app_settings` 只保留压缩触发线
//! `contextAutoCompressThreshold` 与默认压缩方式 `contextCompressMode`。
//!
//! ## 安全纪律（fail-closed）
//! - **默认关**：`AutoContinuePrefs.enabled` 默认 `false`（缺省 / 旧数据 / 读库失败按关）；
//!   每次停止点 / 轮次边界**现读会话行** → 会话中途在 UI 开关即时生效。
//! - 裁决失败 / 超时（60s）/ 非法输出 / 矛盾组合 → 停止自动继续（不猜、不注入「继续」）；
//! - 上限：`maxRounds`（默认 30，1–100）+ 连续无工具调用保护（2 次）；
//! - 取消优先：取消令牌贯穿裁决 / 压缩 / 写「继续」，已取消立即结束；
//! - 压缩后仍超硬阈值 → 返回错误（不发下一轮、不写「继续」）；
//! - 与 goal（`iteration_goal`）互斥（有 goal 的 run 不进这个外循环，见 `engine.rs`）。

use super::adjudicator::auto_continue::{
    AutoContinueAction, AutoContinueAdjudicator, AutoContinueVerdict, ContinueStopReason,
    TASK_MAX_CHARS,
};
use super::adjudicator::{adjudicate, AdjudicationEnv, AdjudicationInput};
use super::cancellation::CancellationToken;
use super::compress::{self, CompressInput, CompressMode, CompressOutput};
use super::context_limit::ContextLimit;
use super::engine::AgentEngine;
use super::provider::Provider;
use super::types::{AgentEvent, AutoContinuePrefs, Message, Session, ToolDefinition};
use crate::agent::prompts::AUTO_CONTINUE_STOP;
use serde_json::{json, Map, Value};
use std::time::Duration;

/// `AutoContinuePrefs.maxRounds` 缺省值（会话级：新会话 / 缺省字段）
pub const DEFAULT_AUTO_CONTINUE_MAX_ROUNDS: i64 = 30;
/// `maxRounds` 下界（会话级 `AutoContinuePrefs.max_rounds`）
pub const AUTO_CONTINUE_MAX_ROUNDS_MIN: i64 = 1;
/// `maxRounds` 上界
pub const AUTO_CONTINUE_MAX_ROUNDS_MAX: i64 = 100;
/// 预计压缩后占用 ≥ 窗口的该百分比 → 强制摘要压缩（「不小于」= `>=`）
pub const FORCE_SUMMARY_POST_PERCENT: i64 = 60;
/// 连续多少个「继续」轮次没有任何工具调用就停止（防模型空转刷「继续」）
pub const MAX_NO_TOOL_CONTINUE_STREAK: i64 = 2;
/// 裁决单次调用的墙钟上限：超时即停止自动继续（不猜）
pub const AUTO_CONTINUE_TIMEOUT_MS: u64 = 60_000;
/// 「继续」消息的正文（用户可见）
pub const CONTINUE_MESSAGE_TEXT: &str = "继续";
/// 复用自动压缩阈值（`app_settings.contextAutoCompressThreshold`，默认 100，区间 1–100）
pub const AUTO_COMPRESS_THRESHOLD_KEY: &str = "contextAutoCompressThreshold";
/// 自动压缩阈值缺省值（%）
pub const DEFAULT_AUTO_COMPRESS_THRESHOLD_PERCENT: i64 = 100;
/// 自动压缩阈值下界（%）
pub const AUTO_COMPRESS_THRESHOLD_MIN: i64 = 1;
/// 自动压缩阈值上界（%）
pub const AUTO_COMPRESS_THRESHOLD_MAX: i64 = 100;

/// 埋点事件名（裁决调用；只带枚举 / 数值 / 耗时，**不带**任务正文与模型原文）
const TELEMETRY_EVENT: &str = "adjudicator.auto_continue";

// ==================== 配置 ====================

/// 校正最大继续次数：夹到 `[1, 100]`
pub fn normalize_max_rounds(raw: i64) -> i64 {
    raw.clamp(AUTO_CONTINUE_MAX_ROUNDS_MIN, AUTO_CONTINUE_MAX_ROUNDS_MAX)
}

/// 从配置快照取自动压缩阈值（%）：缺失 / 非法 → 默认 100；越界夹到 1–100
pub fn auto_compress_threshold_percent(map: &Map<String, Value>) -> i64 {
    map.get(AUTO_COMPRESS_THRESHOLD_KEY)
        .and_then(crate::agent::provider::retry::json_i64)
        .map(|n| n.clamp(AUTO_COMPRESS_THRESHOLD_MIN, AUTO_COMPRESS_THRESHOLD_MAX))
        .unwrap_or(DEFAULT_AUTO_COMPRESS_THRESHOLD_PERCENT)
}

/// 结束条件提示词：空串 / 空白 → 默认正文（[`AUTO_CONTINUE_STOP`]）
pub fn stop_criteria_from_text(prompt: &str) -> String {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        AUTO_CONTINUE_STOP.to_string()
    } else {
        trimmed.to_string()
    }
}

/// 一次 run 的自动继续配置快照（每个停止点 / 轮次边界现读，运行中开关即时生效）
#[derive(Debug, Clone, PartialEq)]
pub struct AutoContinueConfig {
    pub enabled: bool,
    pub max_rounds: i64,
    pub window_tokens: i64,
    /// 压缩触发线：`min(round(window × 阈值% / 100), hard)`，`used >=` 触发
    pub trigger_tokens: i64,
    /// 硬阈值（`ContextLimit.threshold_tokens`）—— 压缩后仍超过它 → 停止
    pub hard_threshold_tokens: i64,
    /// 结束条件提示词（用户配置或默认正文）
    pub stop_criteria: String,
    /// 设置里的默认压缩方式（`contextCompressMode`，缺省 / 脏值 → `ai`）——
    /// 超硬阈值强制压缩且裁决失败 / 没给方式时的回退
    pub default_compress_mode: CompressMode,
}

impl AutoContinueConfig {
    /// 从会话级配置（[`AutoContinuePrefs`]）+ 全局 `app_settings` 快照构造。
    ///
    /// 会话级：`enabled` / `maxRounds`（缺省 30，夹 1–100）/ `stopPrompt`；
    /// 全局：压缩触发线 `contextAutoCompressThreshold`、默认压缩方式 `contextCompressMode`。
    pub fn from_prefs(
        prefs: &AutoContinuePrefs,
        map: &Map<String, Value>,
        limit: ContextLimit,
    ) -> Self {
        let window = limit.window_tokens;
        let pct = auto_compress_threshold_percent(map);
        let compress_line = ((window as f64) * (pct as f64) / 100.0).round() as i64;
        Self {
            enabled: prefs.enabled,
            max_rounds: normalize_max_rounds(prefs.max_rounds),
            window_tokens: window,
            trigger_tokens: compress_line.min(limit.threshold_tokens),
            hard_threshold_tokens: limit.threshold_tokens,
            stop_criteria: stop_criteria_from_text(&prefs.stop_prompt),
            default_compress_mode: compress::default_compress_mode_from_map(map),
        }
    }

    /// 关闭态兜底（读设置 / 读会话行失败 → fail-closed）
    pub fn disabled(limit: ContextLimit) -> Self {
        Self::from_prefs(&AutoContinuePrefs::default(), &Map::new(), limit)
    }

    /// 当前占用是否达到压缩触发线
    pub fn triggered(&self, used_tokens: i64) -> bool {
        used_tokens >= self.trigger_tokens
    }
}

// ==================== 消息 / 占用 / 规则（纯函数） ====================

/// 构造一条自动继续注入的「继续」用户消息
pub fn continue_message(round: i64) -> Message {
    Message {
        id: uuid::Uuid::new_v4().to_string(),
        role: "user".to_string(),
        content: Value::String(CONTINUE_MESSAGE_TEXT.to_string()),
        timestamp: crate::telemetry::now_ms(),
        ui_data: Some(json!({ "autoContinue": true, "round": round })),
        ..Default::default()
    }
}

/// 是否是自动继续注入的「继续」消息（`uiData.autoContinue === true`）
pub fn is_auto_continue_message(m: &Message) -> bool {
    m.ui_data
        .as_ref()
        .and_then(|u| u.get("autoContinue"))
        .and_then(Value::as_bool)
        == Some(true)
}

/// 任务文本：最后一条**非**自动继续注入的 `user` 消息正文（截断 [`TASK_MAX_CHARS`] 字符）
pub fn task_text(messages: &[Message]) -> String {
    for m in messages.iter().rev() {
        if m.role != "user" || is_auto_continue_message(m) {
            continue;
        }
        let text = m.text_content();
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            return trimmed.chars().take(TASK_MAX_CHARS).collect();
        }
    }
    String::new()
}

/// 裁决 facts 里的占用快照
pub fn occupancy_json(used_tokens: i64, window_tokens: i64) -> Value {
    json!({
        "usedTokens": used_tokens,
        "windowTokens": window_tokens,
        "percent": compress::context_percent(used_tokens, window_tokens),
    })
}

/// 最近一次压缩产物的「压缩后占用」（消息里最后一条带 `uiData.contextTokens` 的）。
///
/// ⚠️ 不能按 `role == summary` 找：`load_model_context` 应用压缩遮罩后 summary 已降级为 `user`
/// （见 `agent/context.rs`），字段本身才是稳定判据（与 `compress::context_tokens` 同一口径）。
pub fn last_compressed_tokens(messages: &[Message]) -> Option<i64> {
    messages.iter().rev().find_map(|m| {
        m.ui_data
            .as_ref()
            .and_then(|u| u.get("contextTokens"))
            .and_then(Value::as_i64)
            .filter(|n| *n > 0)
    })
}

/// 「压了也白压」闸（与 TS `auto-compress.ts` 的 `no_gain` 同口径，铁律 1）：
/// 上次压缩后的占用仍 ≥ 触发线（说明阈值对当前会话不可达：底噪 / 摘要本身就超线）时，
/// 只有当前占用已涨到 `≥ 2 × 上次压缩后占用`（压一次至少能砍掉一半）才值得再压；
/// 上次压缩已把占用降到触发线以下 → 照常按触发线判。
pub fn compress_gain_allows(
    cfg: &AutoContinueConfig,
    used_tokens: i64,
    last_compressed: Option<i64>,
) -> bool {
    match last_compressed {
        Some(last) if last >= cfg.trigger_tokens => used_tokens >= last.saturating_mul(2),
        _ => true,
    }
}

/// 停止点时当前占用是否该进入一次自动压缩：到触发线 + 过「白压」闸（不过闸记埋点并跳过，不报错）。
///
/// 只用于**停止点**（agent 结束循环之后）；执行循环（轮次边界）不按触发线压缩，见模块头。
/// `scope` 只进埋点。
pub(super) fn should_auto_compress(
    cfg: &AutoContinueConfig,
    used_tokens: i64,
    messages: &[Message],
    scope: &str,
) -> bool {
    if used_tokens <= 0 || !cfg.triggered(used_tokens) {
        return false;
    }
    let last_compressed = last_compressed_tokens(messages);
    if compress_gain_allows(cfg, used_tokens, last_compressed) {
        return true;
    }
    crate::telemetry::track(
        "engine.auto_continue.compress_no_gain",
        json!({
            "scope": scope,
            "used_tokens": used_tokens,
            "last_compressed_tokens": last_compressed,
            "trigger_tokens": cfg.trigger_tokens,
        }),
    );
    false
}

/// **60% 强制规则**：裁决为 `raw` / `prune` 且预计压缩后占用 `post × 100 >= window × 60` → 强制 `ai`。
///
/// 整数乘法避免浮点；`ai` 原样返回（摘要压缩没有更优选项）。
pub fn enforce_force_summary(
    mode: CompressMode,
    post_tokens: i64,
    window_tokens: i64,
) -> CompressMode {
    if mode != CompressMode::Ai
        && window_tokens > 0
        && post_tokens * 100 >= window_tokens * FORCE_SUMMARY_POST_PERCENT
    {
        CompressMode::Ai
    } else {
        mode
    }
}

// ==================== 一次 run 的执行上下文 ====================

/// 一次 run 的自动继续执行上下文（`send_message_inner` 开局构造，外循环与轮次边界共用）
pub(super) struct AutoContinueRun<'a> {
    pub session: &'a Session,
    pub provider: &'a dyn Provider,
    pub tool_defs: &'a [ToolDefinition],
    pub session_id: &'a str,
    pub cancel: &'a CancellationToken,
    pub context_limit: ContextLimit,
    pub hook_provider: &'a crate::hooks::ProviderFacts,
    pub provider_type: &'a str,
    pub provider_config_id: &'a str,
}

impl AgentEngine {
    /// 现读一份自动继续配置（每个停止点 / 轮次边界调用 → 运行中改会话开关 / 次数 / 提示词即时生效）。
    ///
    /// - 会话级（[`AutoContinuePrefs`]）**现读会话行** `repo.get_session`，不只看 run 开局快照；
    /// - 全局 `app_settings` 只取压缩触发线 / 默认压缩方式；
    /// - fail-closed：读设置失败 / 读会话行失败 → 按关闭处理；
    ///   会话行不存在（`Ok(None)`：Noop 仓库单元测试 / 会话刚被删）→ 退回内存快照。
    pub(super) async fn auto_continue_config(
        &self,
        session_id: &str,
        session_fallback: &Session,
        limit: ContextLimit,
    ) -> AutoContinueConfig {
        let map = match self.settings.get_all().await {
            Ok(map) => map,
            Err(e) => {
                eprintln!("[auto_continue] 读取设置失败（按关闭处理）: {}", e);
                return AutoContinueConfig::disabled(limit);
            }
        };
        let prefs = match self.repo.get_session(session_id).await {
            Ok(Some(session)) => session.auto_continue,
            Ok(None) => session_fallback.auto_continue.clone(),
            Err(e) => {
                eprintln!("[auto_continue] 读取会话自动继续配置失败（按关闭处理）: {}", e);
                return AutoContinueConfig::disabled(limit);
            }
        };
        AutoContinueConfig::from_prefs(&prefs, &map, limit)
    }

    /// 发出 `auto_continue` 事件（无裁决结论的停止原因：max_reached / no_progress）。
    ///
    /// `round` = 已注入的「继续」轮次（1 基计数；裁决事件同口径：第 N 次裁决 → `round = N`）
    pub(super) fn emit_auto_continue_status(&self, session_id: &str, status: &str, round: i64) {
        self.sink.emit_agent_event(
            session_id,
            &AgentEvent::new(
                "auto_continue",
                json!({ "round": round, "status": status }),
            ),
        );
    }

    fn emit_auto_continue_verdict(
        &self,
        session_id: &str,
        round: i64,
        status: &str,
        verdict: Option<&AutoContinueVerdict>,
        error: Option<&str>,
    ) {
        let mut data = json!({ "round": round, "status": status });
        if let Some(v) = verdict {
            data["action"] = json!(v.action.as_str());
            data["progress"] = json!(v.progress.as_str());
            if let Some(m) = v.compress_mode {
                data["compressMode"] = json!(m.as_str());
            }
            if !v.reason.is_empty() {
                data["reason"] = json!(v.reason);
            }
        }
        if let Some(e) = error {
            data["error"] = json!(e);
        }
        self.sink
            .emit_agent_event(session_id, &AgentEvent::new("auto_continue", data));
    }

    /// 调一次自动继续裁决（含 60s 超时、埋点、事件）。
    ///
    /// `Err(status)`：`status` ∈ `cancelled` / `invalid` / `error` / `timeout` —— 调用方一律
    /// **停止自动继续**（fail-closed，不猜）。
    pub(super) async fn adjudicate_auto_continue(
        &self,
        run: &AutoContinueRun<'_>,
        cfg: &AutoContinueConfig,
        messages: &[Message],
        stop_reason: ContinueStopReason,
        continue_rounds: i64,
        used_tokens: i64,
    ) -> Result<AutoContinueVerdict, &'static str> {
        if run.cancel.is_cancelled() {
            return Err("cancelled");
        }
        // 事件 / 埋点的 `round` 一律 1 基：本次是第几次自动继续裁决（「继续」消息的 round 同口径）
        let round = continue_rounds + 1;
        // facts 只放裁决器真正消费的字段（任务 / 停点 / 占用 / 结束条件提示词）——
        // 不塞 `build` 不读的死字段（模型看不到，读代码的人却以为它们生效）
        let facts = json!({
            "task": task_text(messages),
            "stopReason": stop_reason.as_str(),
            "occupancy": occupancy_json(used_tokens, cfg.window_tokens),
            "stopCriteria": cfg.stop_criteria,
        });
        let input = AdjudicationInput {
            session: run.session,
            messages,
            facts: &facts,
            round,
        };
        let env = AdjudicationEnv {
            provider: run.provider,
            cancel: run.cancel,
            session_id: run.session_id,
            provider_type: run.provider_type,
            provider_config_id: run.provider_config_id,
            hook_provider: run.hook_provider,
            repo: self.repo.as_ref(),
        };
        let started = crate::telemetry::now_ms();
        let result = tokio::time::timeout(
            Duration::from_millis(AUTO_CONTINUE_TIMEOUT_MS),
            adjudicate(&AutoContinueAdjudicator, &input, &env),
        )
        .await;
        let duration_ms = crate::telemetry::now_ms() - started;

        let track = |status: &str| {
            crate::telemetry::track(
                TELEMETRY_EVENT,
                json!({
                    "kind": super::adjudicator::AdjudicatorKind::AutoContinue.as_str(),
                    "stop_reason": stop_reason.as_str(),
                    "status": status,
                    "duration_ms": duration_ms,
                    "round": round,
                }),
            );
        };

        match result {
            Ok(Ok(outcome)) => match outcome.verdict {
                Ok(verdict) => {
                    if run.cancel.is_cancelled() {
                        track("cancelled");
                        return Err("cancelled");
                    }
                    track(verdict.action.as_str());
                    self.emit_auto_continue_verdict(
                        run.session_id,
                        round,
                        verdict.action.as_str(),
                        Some(&verdict),
                        None,
                    );
                    Ok(verdict)
                }
                Err(e) => {
                    track("invalid");
                    eprintln!("[auto_continue] 裁决输出不合契约，停止自动继续: {}", e);
                    self.emit_auto_continue_verdict(
                        run.session_id,
                        round,
                        "invalid",
                        None,
                        Some(&e),
                    );
                    Err("invalid")
                }
            },
            Ok(Err(e)) => {
                if run.cancel.is_cancelled() {
                    track("cancelled");
                    return Err("cancelled");
                }
                track("error");
                eprintln!("[auto_continue] 裁决调用失败，停止自动继续: {}", e);
                self.emit_auto_continue_verdict(
                    run.session_id,
                    round,
                    "error",
                    None,
                    Some(&e),
                );
                Err("error")
            }
            Err(_) => {
                if run.cancel.is_cancelled() {
                    track("cancelled");
                    return Err("cancelled");
                }
                track("timeout");
                eprintln!(
                    "[auto_continue] 裁决超时（{}ms），停止自动继续",
                    AUTO_CONTINUE_TIMEOUT_MS
                );
                self.emit_auto_continue_verdict(
                    run.session_id,
                    round,
                    "timeout",
                    None,
                    None,
                );
                Err("timeout")
            }
        }
    }

    /// 按裁决方式压缩上下文（含 60% 强制规则、落库、记账、事件、后置硬阈值闸）。
    ///
    /// 失败 → `Err`（调用方结束 run，交还用户）；已取消 → `MSG_COMPRESS_CANCELLED`。
    pub(super) async fn compress_for_auto_continue(
        &self,
        run: &AutoContinueRun<'_>,
        cfg: &AutoContinueConfig,
        requested: CompressMode,
        before_tokens: i64,
    ) -> Result<CompressOutput, String> {
        if run.cancel.is_cancelled() {
            return Err(compress::MSG_COMPRESS_CANCELLED.to_string());
        }
        // 全量历史（`persist_result` 的整批替换需要它；compress 内部再按 compress_slice 切片）
        let full = self
            .repo
            .get_messages(run.session_id)
            .await
            .map_err(|e| format!("读取会话历史失败: {}", e))?;
        if full.is_empty() {
            return Err("没有可压缩的消息（会话历史为空）".to_string());
        }

        // 60% 强制规则：raw / prune 先干跑估算（本地、不落库、不调模型），
        // 预计压缩后仍 ≥ 窗口 60% → 强制改走 ai 摘要压缩。
        let mode = if requested == CompressMode::Ai {
            CompressMode::Ai
        } else {
            let post = compress::estimate_post_compress_tokens(
                requested,
                run.session,
                &full,
                run.tool_defs,
            )?;
            let forced = enforce_force_summary(requested, post, cfg.window_tokens);
            if forced != requested {
                crate::telemetry::track(
                    "engine.auto_continue.force_summary",
                    json!({
                        "from": requested.as_str(),
                        "post_tokens": post,
                        "window_tokens": cfg.window_tokens,
                    }),
                );
                eprintln!(
                    "[auto_continue] 预计压缩后 {} tokens ≥ 窗口 {} 的 {}%，{} 强制改为 ai",
                    post,
                    cfg.window_tokens,
                    FORCE_SUMMARY_POST_PERCENT,
                    requested.as_str()
                );
            }
            forced
        };

        // 并发闸（与手动压缩互斥：占用中手动压缩得到 MSG_COMPRESS_BUSY；Drop 释放）
        let slot = self.begin_compress(run.session_id)?;
        // 取消联动：run 的取消令牌与压缩槽令牌任一置位 → 中止压缩
        let linked = CancellationToken::new();
        let link_run = {
            let linked = linked.clone();
            let run_cancel = run.cancel.clone();
            tokio::spawn(async move {
                run_cancel.cancelled().await;
                linked.cancel();
            })
        };
        let link_compress = {
            let linked = linked.clone();
            let compress_cancel = slot.token();
            tokio::spawn(async move {
                compress_cancel.cancelled().await;
                linked.cancel();
            })
        };

        // AI 模式只对发给模型的副本还原附件（落库仍用原始 full：`attachment://` 引用）
        let resolved: Option<Vec<Message>> = if mode == CompressMode::Ai {
            let mut copy = full.clone();
            crate::attachment::AttachmentStore::new(&self.host.data_dir())
                .resolve_messages(&mut copy);
            Some(copy)
        } else {
            None
        };
        let messages: &[Message] = resolved.as_deref().unwrap_or(&full);
        let out = compress::compress(
            CompressInput {
                mode,
                session: run.session,
                messages,
                tool_defs: run.tool_defs,
                provider: Some(run.provider),
                hook_provider: run.hook_provider.clone(),
            },
            &linked,
        )
        .await;
        link_run.abort();
        link_compress.abort();
        let out = match out {
            Ok(out) => out,
            Err(_) if run.cancel.is_cancelled() || linked.is_cancelled() => {
                return Err(compress::MSG_COMPRESS_CANCELLED.to_string())
            }
            Err(e) => return Err(e),
        };

        // 记账：AI 摘要是一次真实消费（raw / prune 没有模型调用 → 不记账）
        if let Some(llm) = &out.llm {
            let request_metrics = run.provider.take_request_metrics();
            super::usage::record_usage(
                self.repo.as_ref(),
                run.session_id,
                run.session,
                run.provider_type,
                run.provider_config_id,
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

        // 落库（整批替换 + 遮罩）—— 失败必须回 Err（否则内存与库不一致）
        compress::persist::persist_result(self.repo.as_ref(), run.session_id, &full, &out.message)
            .await?;

        // 事件：让界面把 summary 消息加进内存（与手动压缩同一条消息形状）
        let llm_json = out.llm.as_ref().map(|l| {
            json!({
                "usage": l.usage,
                "estimated": l.estimated,
                "durationMs": l.duration_ms,
            })
        });
        self.sink.emit_agent_event(
            run.session_id,
            &AgentEvent::new(
                "context_compressed",
                json!({
                    "message": &out.message,
                    "mode": out.mode.as_str(),
                    "contextTokens": out.context_tokens,
                    "beforeTokens": before_tokens,
                    "omittedChars": out.omitted_chars,
                    "llm": llm_json,
                }),
            ),
        );

        // 后置安全闸：压缩后仍超硬阈值 → 不能继续（不发下一轮、不写「继续」）
        if out.context_tokens > cfg.hard_threshold_tokens {
            return Err(format!(
                "压缩后上下文占用 {} 仍超过阈值 {}，已停止自动继续",
                compress::format_tokens(out.context_tokens),
                compress::format_tokens(cfg.hard_threshold_tokens)
            ));
        }
        Ok(out)
    }

    /// 轮次边界压缩（`execute_tool_loop` 每轮注入边界消息之后、LLM 请求之前）。
    ///
    /// 返回 `true` 表示压过（调用方需重载 `current_messages`）。
    ///
    /// **只在 `used > hard_threshold_tokens` 时动手**：这是 `execute_llm_round` 入口本会报错
    /// 终止本轮对话的点 —— 不压就没了这一轮。不看触发线 / no_gain 闸；裁决失败（非取消）/
    /// 没给 `compressMode` 回退设置里的默认压缩方式 `contextCompressMode`；压完继续本轮
    /// （压后仍超阈值 → `Err`）。
    ///
    /// **未超硬阈值 → 一律不压**（即使占用已到 `contextAutoCompressThreshold` 触发线）：
    /// 执行循环中不压缩，触发线压缩只在停止点（`send_message_inner` 外循环）做。
    ///
    /// 压缩本身失败 / 压缩后仍超硬阈值 → `Err`（结束 run，与手动压缩失败同一类可见错误）。
    ///
    /// `last_boundary_compress_used`：上一次轮次边界压缩**前的实测占用**（本轮内没压过传 `None`）。
    /// **无效压缩循环闸**：上一次边界刚压过、这一轮的实测占用却**不比压前低**
    /// （压完下一轮仍超硬阈值 = 压缩没真的腾出空间：实际提示与 `contextTokens` 估算不符）
    /// → 直接 `Err` 停下，不再压第二次 —— 否则每轮白烧一次裁决 + 一次摘要调用，
    /// 新摘要还会把上一代摘要再包进去，上下文越压越大。
    pub(super) async fn auto_continue_round_boundary(
        &self,
        run: &AutoContinueRun<'_>,
        messages: &[Message],
        continue_rounds: i64,
        last_boundary_compress_used: Option<i64>,
    ) -> Result<bool, String> {
        let cfg = self
            .auto_continue_config(run.session_id, run.session, run.context_limit)
            .await;
        if !cfg.enabled {
            return Ok(false);
        }
        let Some(used) = compress::context_tokens(messages) else {
            return Ok(false);
        };
        // 执行循环中不压缩：只有已超硬阈值（`execute_llm_round` 入口会报错终止本轮）才强制压缩
        if !run.context_limit.exceeded(used) {
            return Ok(false);
        }
        // 无效压缩循环闸（见函数注释）：压完没降又超阈值 → 不再压第二次
        if let Some(prev) = last_boundary_compress_used {
            if used >= prev {
                crate::telemetry::track(
                    "engine.auto_continue.boundary_compress_no_gain",
                    json!({
                        "before_tokens": prev,
                        "after_tokens": used,
                        "hard_threshold_tokens": cfg.hard_threshold_tokens,
                    }),
                );
                eprintln!(
                    "[auto_continue] 轮次边界压缩未生效（压前 {} / 下一轮实测 {} / 硬阈值 {}），停止自动继续",
                    prev, used, cfg.hard_threshold_tokens
                );
                return Err(format!(
                    "上下文压缩未生效（压前 {}，下一轮实测 {}，仍超阈值 {}），已停止自动继续；可先手动压缩上下文或调高「上下文阈值」",
                    compress::format_tokens(prev),
                    compress::format_tokens(used),
                    compress::format_tokens(cfg.hard_threshold_tokens),
                ));
            }
        }
        let adjudicated = match self
            .adjudicate_auto_continue(
                run,
                &cfg,
                messages,
                ContinueStopReason::RoundBoundary,
                continue_rounds,
                used,
            )
            .await
        {
            Ok(v) => v.compress_mode,
            Err("cancelled") => return Err(compress::MSG_COMPRESS_CANCELLED.to_string()),
            // 超硬阈值：不能因裁决失败就回到「报错终止」→ 回退默认压缩方式
            Err(_) => None,
        };
        let fallback = adjudicated.is_none();
        let requested = adjudicated.unwrap_or(cfg.default_compress_mode);
        crate::telemetry::track(
            "engine.auto_continue.hard_limit_compress",
            json!({
                "used_tokens": used,
                "hard_threshold_tokens": cfg.hard_threshold_tokens,
                "mode": requested.as_str(),
                "fallback": fallback,
            }),
        );
        if fallback {
            eprintln!(
                "[auto_continue] 上下文已超硬阈值（{} / 阈值 {}）且裁决未给方式，回退默认压缩方式 {}",
                used,
                cfg.hard_threshold_tokens,
                requested.as_str()
            );
        }
        self.compress_for_auto_continue(run, &cfg, requested, used)
            .await?;
        Ok(true)
    }
}

/// 裁决动作是否是「继续」
pub fn is_continue(verdict: &AutoContinueVerdict) -> bool {
    verdict.action == AutoContinueAction::Continue
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::context_limit::ContextLimit;
    use serde_json::json;

    fn map_of(v: Value) -> Map<String, Value> {
        v.as_object().expect("测试里传对象").clone()
    }

    #[test]
    fn prefs_default_is_off_30_and_default_stop_prompt() {
        let prefs = AutoContinuePrefs::default();
        assert!(!prefs.enabled, "缺省必须关闭");
        assert_eq!(prefs.max_rounds, 30);
        assert_eq!(stop_criteria_from_text(&prefs.stop_prompt), AUTO_CONTINUE_STOP);
        // 只带部分字段的 JSON：缺的字段走 Default（maxRounds = 30）
        let partial: AutoContinuePrefs = serde_json::from_value(json!({ "enabled": true })).unwrap();
        assert!(partial.enabled);
        assert_eq!(partial.max_rounds, 30, "缺 maxRounds → 默认 30");
        assert_eq!(partial.stop_prompt, "");
        let empty: AutoContinuePrefs = serde_json::from_value(json!({})).unwrap();
        assert_eq!(empty, AutoContinuePrefs::default());
    }

    #[test]
    fn max_rounds_is_normalized_and_defaults_to_thirty() {
        assert_eq!(normalize_max_rounds(0), 1);
        assert_eq!(normalize_max_rounds(-5), 1);
        assert_eq!(normalize_max_rounds(5), 5);
        assert_eq!(normalize_max_rounds(999), 100);
        assert_eq!(normalize_max_rounds(AutoContinuePrefs::default().max_rounds), 30);
        assert_eq!(normalize_max_rounds(500), 100);
        assert_eq!(normalize_max_rounds(25), 25);
    }

    #[test]
    fn trigger_line_is_min_of_compress_threshold_and_hard_limit() {
        let limit = ContextLimit::from_map(&map_of(json!({
            "contextWindowTokens": 100_000,
            "contextThresholdPercent": 250,
        })));
        let off = AutoContinuePrefs::default();
        // 默认阈值 100% → 100k（< 硬阈值 250k）
        let cfg = AutoContinueConfig::from_prefs(&off, &Map::new(), limit);
        assert_eq!(cfg.trigger_tokens, 100_000);
        assert_eq!(cfg.window_tokens, 100_000);
        assert_eq!(cfg.hard_threshold_tokens, 250_000);
        // 阈值 50% → 50k
        let cfg = AutoContinueConfig::from_prefs(
            &off,
            &map_of(json!({ "contextAutoCompressThreshold": 50 })),
            limit,
        );
        assert_eq!(cfg.trigger_tokens, 50_000);
        // 阈值被夹到 1..100（脏值 0 → 1%；999 → 100%）
        let cfg = AutoContinueConfig::from_prefs(
            &off,
            &map_of(json!({ "contextAutoCompressThreshold": 0 })),
            limit,
        );
        assert_eq!(cfg.trigger_tokens, 1_000);
        let cfg = AutoContinueConfig::from_prefs(
            &off,
            &map_of(json!({ "contextAutoCompressThreshold": 999 })),
            limit,
        );
        assert_eq!(cfg.trigger_tokens, 100_000);
        // 硬阈值比压缩线更低时取硬阈值
        let tight = ContextLimit::from_map(&map_of(json!({
            "contextWindowTokens": 100_000,
            "contextThresholdPercent": 80,
        })));
        let cfg = AutoContinueConfig::from_prefs(&off, &Map::new(), tight);
        assert_eq!(cfg.hard_threshold_tokens, 80_000);
        assert_eq!(cfg.trigger_tokens, 80_000);
        assert!(cfg.triggered(80_000));
        assert!(!cfg.triggered(79_999));
    }

    #[test]
    fn stop_criteria_defaults_to_the_prompt_text() {
        assert_eq!(stop_criteria_from_text(""), AUTO_CONTINUE_STOP);
        assert_eq!(stop_criteria_from_text("   "), AUTO_CONTINUE_STOP);
        assert_eq!(stop_criteria_from_text(" 测试通过即结束 "), "测试通过即结束");
    }

    #[test]
    fn force_summary_rule_uses_window_and_inclusive_boundary() {
        // 窗口 200k：post = 120k → 120000×100 == 200000×60 → 强制 ai
        assert_eq!(
            enforce_force_summary(CompressMode::Raw, 120_000, 200_000),
            CompressMode::Ai
        );
        assert_eq!(
            enforce_force_summary(CompressMode::Prune, 120_000, 200_000),
            CompressMode::Ai
        );
        // 差 1 token → 保留原方式
        assert_eq!(
            enforce_force_summary(CompressMode::Raw, 119_999, 200_000),
            CompressMode::Raw
        );
        assert_eq!(
            enforce_force_summary(CompressMode::Prune, 119_999, 200_000),
            CompressMode::Prune
        );
        // ai 永远原样
        assert_eq!(
            enforce_force_summary(CompressMode::Ai, 199_999, 200_000),
            CompressMode::Ai
        );
    }

    #[test]
    fn continue_message_is_marked_and_task_text_skips_it() {
        let msg = continue_message(3);
        assert_eq!(msg.role, "user");
        assert_eq!(msg.content, json!("继续"));
        let ui = msg.ui_data.as_ref().unwrap();
        assert_eq!(ui["autoContinue"], json!(true));
        assert_eq!(ui["round"], json!(3));
        assert!(is_auto_continue_message(&msg));

        let messages = vec![
            Message {
                role: "user".into(),
                content: json!("把三个文件都改完"),
                ..Default::default()
            },
            Message {
                role: "assistant".into(),
                content: json!("改了第一个"),
                ..Default::default()
            },
            msg,
        ];
        assert_eq!(task_text(&messages), "把三个文件都改完");
        // 超长任务文本截断到 2000 字符
        let long = vec![Message {
            role: "user".into(),
            content: json!("x".repeat(TASK_MAX_CHARS + 100)),
            ..Default::default()
        }];
        assert_eq!(task_text(&long).chars().count(), TASK_MAX_CHARS);
        // 没有用户消息 → 空串
        assert_eq!(task_text(&[]), "");
    }

    #[test]
    fn occupancy_json_reports_used_window_and_percent() {
        let v = occupancy_json(120_000, 200_000);
        assert_eq!(v["usedTokens"], json!(120_000));
        assert_eq!(v["windowTokens"], json!(200_000));
        assert_eq!(v["percent"], json!(60));
    }

    fn compressed_summary(ctx_tokens: i64) -> Message {
        Message {
            // 压缩遮罩重建后 summary 降级为 user（见 context.rs）—— 认字段不认 role
            role: "user".into(),
            content: json!("摘要"),
            ui_data: Some(json!({ "compressMode": "prune", "contextTokens": ctx_tokens })),
            ..Default::default()
        }
    }

    #[test]
    fn last_compressed_tokens_reads_newest_context_tokens_field() {
        assert_eq!(last_compressed_tokens(&[]), None);
        let older = compressed_summary(5_000);
        let newer = compressed_summary(3_000);
        let plain = Message {
            role: "assistant".into(),
            content: json!("回复"),
            ..Default::default()
        };
        assert_eq!(last_compressed_tokens(std::slice::from_ref(&older)), Some(5_000));
        assert_eq!(
            last_compressed_tokens(&[older, plain, newer]),
            Some(3_000),
            "取最后一条带 contextTokens 的消息"
        );
    }

    #[test]
    fn compress_gain_gate_matches_ts_no_gain_rule() {
        let limit = ContextLimit::from_map(&map_of(json!({ "contextWindowTokens": 100_000 })));
        let cfg = AutoContinueConfig::from_prefs(
            &AutoContinuePrefs::default(),
            &map_of(json!({ "contextAutoCompressThreshold": 10 })),
            limit,
        );
        assert_eq!(cfg.trigger_tokens, 10_000);
        assert!(compress_gain_allows(&cfg, 10_000, None), "没压过 → 放行");
        assert!(
            compress_gain_allows(&cfg, 10_000, Some(9_999)),
            "上次压缩已降到触发线以下 → 照常按触发线判"
        );
        assert!(
            !compress_gain_allows(&cfg, 19_999, Some(10_000)),
            "上次压缩后仍 ≥ 触发线且未涨到 2 倍 → 拦（同 TS no_gain）"
        );
        assert!(
            compress_gain_allows(&cfg, 20_000, Some(10_000)),
            "涨到 2 倍（压一次至少砍一半）→ 值得再压"
        );
    }

    #[test]
    fn default_compress_mode_falls_back_to_ai() {
        use crate::agent::compress::default_compress_mode_from_map;
        assert_eq!(default_compress_mode_from_map(&Map::new()), CompressMode::Ai);
        assert_eq!(
            default_compress_mode_from_map(&map_of(json!({ "contextCompressMode": "raw" }))),
            CompressMode::Raw
        );
        assert_eq!(
            default_compress_mode_from_map(&map_of(json!({ "contextCompressMode": "PRUNE" }))),
            CompressMode::Prune
        );
        // 脏值 / 类型不对 → 默认 ai（与 TS `contextCompressMode ?? 'ai'` 同口径）
        assert_eq!(
            default_compress_mode_from_map(&map_of(json!({ "contextCompressMode": "bogus" }))),
            CompressMode::Ai
        );
        assert_eq!(
            default_compress_mode_from_map(&map_of(json!({ "contextCompressMode": 1 }))),
            CompressMode::Ai
        );
    }

    #[test]
    fn should_auto_compress_gates_trigger_and_no_gain() {
        let limit = ContextLimit::from_map(&map_of(json!({ "contextWindowTokens": 100_000 })));
        let cfg = AutoContinueConfig::from_prefs(
            &AutoContinuePrefs::default(),
            &map_of(json!({ "contextAutoCompressThreshold": 10 })),
            limit,
        );
        let msgs = vec![compressed_summary(10_000)];
        assert!(!should_auto_compress(&cfg, 0, &msgs, "stop_point"));
        assert!(!should_auto_compress(&cfg, 9_999, &msgs, "stop_point"));
        assert!(
            !should_auto_compress(&cfg, 10_000, &msgs, "stop_point"),
            "上次压完仍 ≥ 触发线且未涨到 2 倍 → 不再压"
        );
        assert!(
            should_auto_compress(&cfg, 20_000, &msgs, "stop_point"),
            "涨到 2 倍 → 放行"
        );
        assert!(
            should_auto_compress(&cfg, 10_000, &[], "stop_point"),
            "没压过 → 到触发线就放行"
        );
    }
}
