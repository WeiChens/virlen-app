//! 上下文硬阈值 —— 会话过程中上下文占用超过阈值，**立即停止下一轮 agent 循环**（不再发起 LLM 请求）。
//!
//! ## 口径
//! - 阈值以百分比存 `app_settings.contextThresholdPercent`（默认 **250%**，区间 1–1000）；
//! - 换算 = 上下文窗口（`contextWindowTokens`）× 百分比 / 100 —— 窗口 100K → 阈值 250K；
//! - 「上下文占用」与 token 环 / 自动压缩同一份：`compress::context_tokens`
//!   （最近一条 `uiData.contextTokens` 优先，否则 `usage.totalTokens`），不另算一套。
//!
//! ## 判定时机
//! 每一轮 LLM 请求发出之前（`llm_loop::execute_llm_round` 入口）：上一轮已落进 `current_messages`
//! 的真实用量超过阈值，就不再发起这一轮请求，本轮以错误收场（`error` 事件 → 红色错误条）。
//! 不带工具调用的最终回复本就把循环跑完，不存在「下一轮」。
//!
//! ⚠️ 自动继续开启时不再直接报错：轮次边界（`auto_continue::auto_continue_round_boundary`）
//! 见到 `used > hard` 会先强制自动压缩再继续本轮（裁决失败回退 `contextCompressMode`）——
//! 只在超硬阈值时压，执行循环中不按压缩触发线压；`execute_llm_round` 这里的 `Err` 只在
//! 自动继续关闭 / 迭代模式 / 压缩失败 / 压后仍超阈值时兜底。
//!
//! ⚠️ 默认值 / 区间 / 校正与 TS `domain/usage/context-occupancy.ts` 逐字一致（铁律 1）：
//!    设置页负责输入校正，引擎侧仍要再校正一次（表里可能被手改）。

use crate::agent::compress::{format_tokens, window_tokens_from_settings, CONTEXT_WINDOW_TOKENS};
use crate::agent::provider::retry::json_i64;
use crate::session_db::SettingsRepo;
use serde_json::{Map, Value};

/// `app_settings` 键名 —— 与 TS `SettingsStore.contextThresholdPercent` 同名同层。
pub const CONTEXT_THRESHOLD_KEY: &str = "contextThresholdPercent";
/// 默认 250%（上下文窗口的 2.5 倍）
pub const DEFAULT_CONTEXT_THRESHOLD_PERCENT: i64 = 250;
/// 阈值百分比下界
pub const CONTEXT_THRESHOLD_MIN: i64 = 1;
/// 阈值百分比上界（1000% = 窗口的 10 倍）
pub const CONTEXT_THRESHOLD_MAX: i64 = 1000;

/// 校正阈值百分比：夹到 [`CONTEXT_THRESHOLD_MIN`..=[`CONTEXT_THRESHOLD_MAX`]]（整数口径，设置页已取整）。
pub fn normalize_threshold_percent(raw: i64) -> i64 {
    raw.clamp(CONTEXT_THRESHOLD_MIN, CONTEXT_THRESHOLD_MAX)
}

/// 从配置快照取阈值百分比：缺失 / 非法 → 默认 250%；越界夹到区间。
pub fn threshold_percent_from_map(map: &Map<String, Value>) -> i64 {
    map.get(CONTEXT_THRESHOLD_KEY)
        .and_then(json_i64)
        .map(normalize_threshold_percent)
        .unwrap_or(DEFAULT_CONTEXT_THRESHOLD_PERCENT)
}

/// 阈值换算成 token 数（四舍五入）：窗口 × 百分比 / 100。
///
/// `window_tokens` 非正数时回退默认窗口（与 [`window_tokens_from_settings`] 同一兜底）。
pub fn threshold_tokens(window_tokens: i64, percent: i64) -> i64 {
    let window = if window_tokens > 0 {
        window_tokens
    } else {
        CONTEXT_WINDOW_TOKENS
    };
    let pct = normalize_threshold_percent(percent);
    ((window as f64) * (pct as f64) / 100.0).round() as i64
}

/// 一次会话 run 用到的阈值快照（窗口 + 百分比 + 换算后的 token 数）。
///
/// 一次 run 只读一次（`send_message_inner` 开局快照），整轮循环里的判定用同一份 ——
/// 与 `modelRequestRetryCount` 的开局读法同风格。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextLimit {
    pub window_tokens: i64,
    pub percent: i64,
    pub threshold_tokens: i64,
}

impl ContextLimit {
    /// 从配置快照构造（缺失 / 非法回默认，绝不让一条脏配置把阈值退化成「每次都停」）。
    pub fn from_map(map: &Map<String, Value>) -> Self {
        let window_tokens = window_tokens_from_settings(map);
        let percent = threshold_percent_from_map(map);
        Self {
            window_tokens,
            percent,
            threshold_tokens: threshold_tokens(window_tokens, percent),
        }
    }

    /// 读库构造；读库失败 → 默认（窗口 200k × 250% = 500k）——
    /// 读不到配置时按「用户没改过」算，而不是关掉这道闸。
    pub async fn from_settings(settings: &dyn SettingsRepo) -> Self {
        match settings.get_all().await {
            Ok(map) => Self::from_map(&map),
            Err(_) => Self::from_map(&Map::new()),
        }
    }

    /// 当前上下文占用是否**超过**阈值（严格大于 ——「一旦超过」）。
    pub fn exceeded(&self, used_tokens: i64) -> bool {
        used_tokens > self.threshold_tokens
    }

    /// 终止本轮对话的报错文案（错误条 / CLI `[error]` 共用同一句）。
    ///
    /// 中文：由 Rust 生成、跨 IPC 原样展示（与 `MSG_SESSION_BUSY` / 余额不足文案同一做法）。
    pub fn exceeded_message(&self, used_tokens: i64) -> String {
        format!(
            "上下文占用 {} 已超过阈值 {}（上下文窗口 {} × {}%），已终止本轮对话；可先压缩上下文或调高「上下文阈值」",
            format_tokens(used_tokens),
            format_tokens(self.threshold_tokens),
            format_tokens(self.window_tokens),
            self.percent
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map_of(v: Value) -> Map<String, Value> {
        v.as_object().expect("测试里传对象").clone()
    }

    #[test]
    fn default_is_250_percent_of_window() {
        // 100K 窗口 → 默认阈值 250K
        let limit = ContextLimit::from_map(&map_of(json!({ "contextWindowTokens": 100_000 })));
        assert_eq!(limit.percent, 250);
        assert_eq!(limit.threshold_tokens, 250_000);
    }

    #[test]
    fn missing_or_dirty_settings_fall_back_to_defaults() {
        // 两个键都缺 → 默认窗口 200k × 250% = 500k
        let limit = ContextLimit::from_map(&Map::new());
        assert_eq!(limit.window_tokens, 200_000);
        assert_eq!(limit.percent, 250);
        assert_eq!(limit.threshold_tokens, 500_000);

        // 脏值 / 类型不对 → 默认（不是 0：0 会让阈值变成 0 而每轮都停）
        for dirty in [json!("abc"), json!(null), json!([250])] {
            let m = map_of(json!({ "contextThresholdPercent": dirty }));
            assert_eq!(threshold_percent_from_map(&m), DEFAULT_CONTEXT_THRESHOLD_PERCENT);
        }
    }

    #[test]
    fn threshold_follows_window_and_percent() {
        // 改窗口自动跟随：200K 窗口 × 250% = 500K
        let m = map_of(json!({ "contextWindowTokens": 200_000 }));
        assert_eq!(ContextLimit::from_map(&m).threshold_tokens, 500_000);

        // 改百分比：100K 窗口 × 300% = 300K
        let m = map_of(json!({
            "contextWindowTokens": 100_000,
            "contextThresholdPercent": 300,
        }));
        let limit = ContextLimit::from_map(&m);
        assert_eq!(limit.percent, 300);
        assert_eq!(limit.threshold_tokens, 300_000);

        // 浮点 / 数字字符串都认（app_settings 里可能是 250.0 / "250"）
        assert_eq!(threshold_percent_from_map(&map_of(json!({ "contextThresholdPercent": 250.0 }))), 250);
        assert_eq!(threshold_percent_from_map(&map_of(json!({ "contextThresholdPercent": "250" }))), 250);
    }

    #[test]
    fn percent_is_clamped_to_range() {
        assert_eq!(normalize_threshold_percent(0), CONTEXT_THRESHOLD_MIN);
        assert_eq!(normalize_threshold_percent(-5), CONTEXT_THRESHOLD_MIN);
        assert_eq!(normalize_threshold_percent(99_999), CONTEXT_THRESHOLD_MAX);
    }

    #[test]
    fn exceed_is_strict_and_handles_bounds() {
        let m = map_of(json!({
            "contextWindowTokens": 100_000,
            "contextThresholdPercent": 250,
        }));
        let limit = ContextLimit::from_map(&m);
        assert!(!limit.exceeded(0));
        assert!(!limit.exceeded(250_000), "等于阈值不算超过");
        assert!(limit.exceeded(250_001));
    }

    #[test]
    fn message_carries_used_threshold_and_window() {
        let m = map_of(json!({
            "contextWindowTokens": 100_000,
            "contextThresholdPercent": 250,
        }));
        let limit = ContextLimit::from_map(&m);
        let msg = limit.exceeded_message(260_000);
        assert!(msg.contains("260k"), "{msg}");
        assert!(msg.contains("250k"), "{msg}");
        assert!(msg.contains("100k"), "{msg}");
        assert!(msg.contains("250%"), "{msg}");
        assert!(msg.contains("已终止本轮对话"), "{msg}");
    }
}
