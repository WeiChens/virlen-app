//! 模型请求的重试与「账号余额不足」判定 —— **唯一权威源**。
//!
//! 两件事放在同一个文件，是因为它们共用同一份 HTTP 错误分类：哪些错误该重试、哪些该翻成
//! 「人话」。分成两处，迟早出现「界面说余额不足，引擎还在重试三次」这种自相矛盾。
//!
//! ## 重试口径（用户 2026-12 定：**按字面执行**）
//!
//! - **除「余额不足」外，任何失败都重试**：传输层错误（连接 / DNS / 超时）与非 2xx 响应一律
//!   重试；400 这类参数错也重试（用户明确要求「先不抛异常，先重试」），代价是最多
//!   `retry_count × RETRY_DELAY_MS` 的额外等待。
//! - 余额不足（401 / 429 且报文含 `balance` 或「余额」）**不重试**：再试三次只是三次同样的失败。
//! - 用户取消（`CancellationToken`）立刻退出，绝不在重试等待里继续睡，也绝不卡在「等正文」上
//!   （非流式读体走 [`read_body_cancellable`] —— `send_with_retry` 只盖到响应头，见 §11.115）。
//! - 次数来自设置 `modelRequestRetryCount`（默认 [`DEFAULT_RETRY_COUNT`]），间隔固定
//!   [`RETRY_DELAY_MS`]（4 秒）。
//!
//! ## 重试分两层（各管一段，不能混）
//!
//! 1. **头重试**（本文件，`send_with_retry`）：只盖「发请求 + 判状态码」这一步，在 provider 内；
//! 2. **续传重试**（`llm_round::handle_streaming`）：响应头已到、流读到一半断线（典型报文
//!    `SSE read failed: error decoding response body`）—— 已产出的正文就是「接着写」的前缀，
//!    由引擎带着它重发，增量不重复也不丢。
//!
//! 第一层绝不能包住整个 run（增量已经发给界面，从头重发会重复输出）；第二层能这么做，
//! 是因为它把已产出的正文当作 assistant 前缀交给了模型。两层共用本文件的
//! [`RETRY_DELAY_MS`] 与 [`wait_before_retry`]（同一套节奏、同样可被取消打断）。
//!
//! ## 错误文案为什么要两行
//!
//! 余额不足时返回「人话首行 + 原文第二行」：错误条（`.error-banner-text`）单行省略，用户先看到
//! 能立刻行动的提示；「查看详情」弹窗（`pre-wrap`）里原文一字不少，排查不受影响。

use super::Provider;
use crate::agent::cancellation::CancellationToken;
use crate::session_db::SettingsRepo;
use serde_json::Value;
use std::time::Duration;

/// 失败后等多久再发下一次（ms）。
///
/// 用户口径是「4 秒内再次重试」：取固定 4 秒而不是指数退避 —— 间隔可预期，界面提示也只需要
/// 说「马上重试」，不必做倒计时。
pub const RETRY_DELAY_MS: u64 = 4_000;

/// 测试用的等待时长覆盖（`u64::MAX` = 未设置）。
///
/// 真睡 4 秒会把「续传重试」相关用例的墙钟拖垮，故留一个进程级开关（只编译在测试里）。
#[cfg(test)]
static TEST_RETRY_DELAY_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(u64::MAX);

/// 一次重试前要等多久（ms）—— 生产路径恒为 [`RETRY_DELAY_MS`]。
///
/// 单独抽成函数（而不是各处直接引常量）是为了让引擎侧的续传重试在测试里能把等待压到 1ms：
/// 它不存在「调用方传 delay」的位置（见 `llm_round::handle_streaming`）。
pub fn retry_delay_ms() -> u64 {
    #[cfg(test)]
    {
        let v = TEST_RETRY_DELAY_MS.load(std::sync::atomic::Ordering::Relaxed);
        if v != u64::MAX {
            return v;
        }
    }
    RETRY_DELAY_MS
}

#[cfg(test)]
pub(crate) fn set_retry_delay_for_test(ms: u64) {
    TEST_RETRY_DELAY_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
}

/// 默认重试次数（首次之外再试的次数）。
///
/// ⚠️ 与 `src/domain/provider/retry.ts::DEFAULT_MODEL_RETRY_COUNT` 同值：设置页用它做默认值，
/// 这里用它兜底「没配置 / 读库失败」。
pub const DEFAULT_RETRY_COUNT: u32 = 3;

/// 重试次数上限（设置页的输入区间也以它为准，见 `src/domain/provider/retry.ts`）。
pub const MAX_RETRY_COUNT: u32 = 10;

/// 设置键名 —— 与 `SettingsStore.modelRequestRetryCount` **同名同层**（配置下沉的既有约定，
/// 两侧不建映射表，见 `session_db/settings.rs` 文件头）。
pub const SETTINGS_KEY_RETRY_COUNT: &str = "modelRequestRetryCount";

/// 余额不足时错误条的**首行**（人话）；原文另起一行跟在后面。
///
/// 文案与 `services/chat/common.ts::transformApiError` 一样是**面向用户的中文**：
/// 它由 Rust 生成、经字符串跨 IPC，前端无从翻译（同 `MSG_SESSION_BUSY` 的既有做法）。
pub const MSG_INSUFFICIENT_BALANCE: &str =
    "可能当前供应商账号余额不足，请到供应商后台检查余额或更换供应商";

/// 用户取消时返回的错误文案（重试驱动器与非流式读体共用一份）。
pub const MSG_CANCELLED: &str = "cancelled";

// ==================== 取消 ====================

/// 「等一个异步结果，但令牌一置位就立即放弃」—— **所有可取消等待的唯一入口**。
///
/// 为什么单独抽出来：`select!` 写漏一处就是「点了取消没反应」，而这处的漏很难在测试里发现
/// （详见 [`read_body_cancellable`]）。
pub async fn cancellable<T, F>(cancel: &CancellationToken, fut: F) -> Result<T, String>
where
    F: std::future::Future<Output = Result<T, String>>,
{
    tokio::select! {
        _ = cancel.cancelled() => Err(MSG_CANCELLED.to_string()),
        r = fut => r,
    }
}

/// 读非流式响应体 —— **可取消**。
///
/// ⚠️ `reqwest::Response::text()` 只是「等到响应头」之后的**第二步**：非流式请求（压缩的
/// AI 摘要就是它，`stream: false`）在响应头回来之后，正文要等模型**生成完**才一次性到齐。
/// 只把令牌交给 `send_with_retry` 而不包这一步，用户看到的就是「刚点下去能取消、等几秒再点
/// 就取消不了」—— 那段等待里没任何东西在轮询令牌（2026-12 用户报）。取消即丢弃连接。
pub async fn read_body_cancellable(
    resp: reqwest::Response,
    cancel: &CancellationToken,
) -> Result<String, String> {
    cancellable(cancel, async move {
        resp.text()
            .await
            .map_err(|e| format!("Failed to read the response: {}", e))
    })
    .await
}

// ==================== 分类 ====================

/// 是否「供应商账号余额不足」—— 401 / 429 且报文提到余额。
///
/// 只看这两个状态码：500 里出现 "balance" 是服务端自己的事，重试仍可能成功；
/// 而 401（无效 key）与 429（限流 / 欠费）恰恰是各厂商报「余额不足 / 欠费」的两种码。
pub fn is_insufficient_balance(status: u16, body: &str) -> bool {
    if status != 401 && status != 429 {
        return false;
    }
    // 英文关键字不区分大小写（Insufficient Balance / insufficient_balance / BALANCE_EXCEEDED）
    body.to_ascii_lowercase().contains("balance") || body.contains("余额")
}

/// 组装 HTTP 错误文案 —— **唯一出口**（三个原生 provider 都经它）。
///
/// 非余额错误保持历史格式 `API Error (<status>): <body>` 逐字不变：前端
/// `event-handler.ts` 的 `/API Error \((\d{3})\)/` 埋点、以及既有测试都依赖它。
pub fn format_http_error(status: u16, body: &str) -> String {
    let raw = format!("API Error ({}): {}", status, body);
    if is_insufficient_balance(status, body) {
        format!("{}\n{}", MSG_INSUFFICIENT_BALANCE, raw)
    } else {
        raw
    }
}

// ==================== 次数 ====================

/// 校正重试次数：夹到 `[0, MAX_RETRY_COUNT]`。负数按 0（= 不重试）处理。
pub fn normalize_retry_count(raw: i64) -> u32 {
    raw.clamp(0, MAX_RETRY_COUNT as i64) as u32
}

/// 从 JSON 值取整数（`3` 与 `3.0` 都认：前端存的是 number，序列化后可能是浮点）。
///
/// `pub(crate)`：`context_limit` 读同形的数值设置也走这一份（不在两处各写一套转换）。
pub(crate) fn json_i64(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_f64().map(|f| f.round() as i64))
        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<f64>().ok()).map(|f| f.round() as i64))
}

/// 从一整份配置表里取重试次数（CLI 的 `SessionRuntime.settings` 就是这种形状）。
///
/// 缺失 / 类型不对 → [`DEFAULT_RETRY_COUNT`]；与 `retry_count_from_settings` 共用这一份提取逻辑，
/// 两条读取路径（读库 / 读已加载的 map）不会出现两套口径。
pub fn retry_count_from_map(map: &serde_json::Map<String, Value>) -> u32 {
    map.get(SETTINGS_KEY_RETRY_COUNT)
        .and_then(json_i64)
        .map(normalize_retry_count)
        .unwrap_or(DEFAULT_RETRY_COUNT)
}

/// 读设置里的重试次数；读库失败 → [`DEFAULT_RETRY_COUNT`]。
///
/// 读库失败退回默认值而不是 0：用户没要求「不重试」，网络抖一下不该把重试关掉。
pub async fn retry_count_from_settings(settings: &dyn SettingsRepo) -> u32 {
    match settings.get_all().await {
        Ok(map) => retry_count_from_map(&map),
        Err(_) => DEFAULT_RETRY_COUNT,
    }
}

/// 按设置给 provider 下发重试次数（引擎 / 压缩 / 标题三条创建点共用）。
pub async fn apply_retry_count(provider: &dyn Provider, settings: &dyn SettingsRepo) {
    provider.set_retry_count(retry_count_from_settings(settings).await);
}

// ==================== 重试驱动 ====================

/// 一次尝试的结局。
pub enum AttemptResult<T> {
    /// 成功
    Ok(T),
    /// 可重试的失败（文案已成型，直接就是最终错误文案）
    Retryable(String),
    /// 不可重试的失败（余额不足 / 用户取消）
    Fatal(String),
}

/// 重试提示（provider → 引擎 → 界面）。
///
/// 让用户知道「现在在重试，不是卡死了」；`error` 是这次失败的原文（界面放在 title 里即可）。
pub struct RetryNotice<'a> {
    /// 第几次重试（1 基：1 = 首次失败后的第一次重试）
    pub attempt: u32,
    /// 最多重试几次
    pub retries: u32,
    /// 这次要等多久
    pub delay_ms: u64,
    /// 触发重试的错误原文
    pub error: &'a str,
}

/// 一次重试前的等待：埋点 + 提示 + 可取消睡眠 —— **唯一实现**。
///
/// 两个调用方：`drive`（发请求 / 判状态码阶段的头重试）与 `llm_round::handle_streaming`
/// （读完一半断线的续传重试）。两处必须同一套节奏（`RETRY_DELAY_MS` + 可被取消打断），
/// 否则总会出现「一种失败能停、另一种停不了」。
///
/// 返回 `Err(MSG_CANCELLED)` = 等待期间用户点了停止。
pub async fn wait_before_retry(
    attempt: u32,
    retries: u32,
    error: &str,
    delay_ms: u64,
    cancel: &CancellationToken,
    on_notice: &mut (dyn FnMut(RetryNotice<'_>) + Send),
) -> Result<(), String> {
    crate::telemetry::track(
        "provider.request.retry",
        serde_json::json!({ "attempt": attempt, "max": retries }),
    );
    on_notice(RetryNotice {
        attempt,
        retries,
        delay_ms,
        error,
    });
    // 等待也要能被取消：用户点「停止」后不该再睡满 4 秒才响应
    tokio::select! {
        _ = cancel.cancelled() => Err(MSG_CANCELLED.into()),
        _ = tokio::time::sleep(Duration::from_millis(delay_ms)) => Ok(()),
    }
}

/// 重试驱动器：`attempt` 返回 `Retryable` 就等 `delay_ms` 再试，最多 `retries` 次。
///
/// 与 HTTP 解耦（`AttemptResult` 抽象掉 reqwest）是为了能单测「试了几次 / 什么时候放弃」——
/// 那才是重试最容易写错的地方（多试一次、少试一次、取消后还在睡）。
pub async fn drive<T, F, Fut>(
    retries: u32,
    delay_ms: u64,
    cancel: &CancellationToken,
    mut attempt: F,
    // `+ Send`：provider 的 `async_trait` future 要求 `Send`，回调把它带进了 future
    on_retry: &mut (dyn FnMut(RetryNotice<'_>) + Send),
) -> Result<T, String>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = AttemptResult<T>>,
{
    let mut tried: u32 = 0;
    loop {
        let outcome = tokio::select! {
            _ = cancel.cancelled() => return Err(MSG_CANCELLED.into()),
            r = attempt() => r,
        };
        match outcome {
            AttemptResult::Ok(v) => return Ok(v),
            AttemptResult::Fatal(e) => return Err(e),
            AttemptResult::Retryable(e) => {
                if tried >= retries {
                    return Err(e);
                }
                tried += 1;
                wait_before_retry(tried, retries, &e, delay_ms, cancel, on_retry).await?;
            }
        }
    }
}

/// 一次成功请求的产物。
pub struct HttpOutcome {
    pub resp: reqwest::Response,
    /// 成功那一次请求的**发出时刻**（绝对 ms）。
    ///
    /// 指标必须以它为起点：否则前面几次失败的 4 秒等待会被算进「等响应头 / 首字节」，
    /// 轨迹检查器上就成了一条凭空的超长延迟。
    pub attempt_started_ms: i64,
    /// 成功那一次请求的「等响应头」耗时（ms）
    pub response_start_ms: i64,
}

/// 发请求 + 判状态码，失败按 [`drive`] 的规则重试。成功时把响应原样交回调用方去读流 / 读体。
///
/// `build` 每次尝试都要给一个**新的** `RequestBuilder`（reqwest 的 builder 被 `send` 消费）。
pub async fn send_with_retry<F>(
    mut build: F,
    cancel: &CancellationToken,
    retries: u32,
    on_retry: &mut (dyn FnMut(RetryNotice<'_>) + Send),
) -> Result<HttpOutcome, String>
where
    F: FnMut() -> reqwest::RequestBuilder,
{
    drive(
        retries,
        RETRY_DELAY_MS,
        cancel,
        move || {
            let started = crate::telemetry::now_ms();
            let req = build();
            async move {
                match req.send().await {
                    Ok(resp) if resp.status().is_success() => {
                        let response_start_ms = (crate::telemetry::now_ms() - started).max(1);
                        AttemptResult::Ok(HttpOutcome {
                            resp,
                            attempt_started_ms: started,
                            response_start_ms,
                        })
                    }
                    Ok(resp) => {
                        let status = resp.status().as_u16();
                        let body = resp.text().await.unwrap_or_default();
                        let err = format_http_error(status, &body);
                        // 余额不足是**确定结论**：重试只会再烧三次同样的失败，也不再换文案
                        if is_insufficient_balance(status, &body) {
                            AttemptResult::Fatal(err)
                        } else {
                            AttemptResult::Retryable(err)
                        }
                    }
                    Err(e) => AttemptResult::Retryable(format!("API Error: {}", e)),
                }
            }
        },
        on_retry,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use serde_json::Map;

    #[test]
    fn balance_needs_status_and_keyword() {
        assert!(is_insufficient_balance(429, r#"{"error":"Insufficient balance"}"#));
        assert!(is_insufficient_balance(401, r#"{"message":"账户余额不足"}"#));
        // 大小写不敏感
        assert!(is_insufficient_balance(429, "BALANCE_EXCEEDED"));
        // 状态码不对：5xx 里出现 balance 不算（可能是服务端自己的账务问题，重试仍有机会）
        assert!(!is_insufficient_balance(500, "insufficient balance"));
        // 状态码对但报文无关：限流 / 无效 key，不是余额问题
        assert!(!is_insufficient_balance(429, "rate limit exceeded"));
        assert!(!is_insufficient_balance(401, "invalid api key"));
    }

    #[test]
    fn format_keeps_raw_line_for_balance() {
        let raw = r#"{"error":{"message":"Insufficient Balance"}}"#;
        let msg = format_http_error(429, raw);
        let mut lines = msg.lines();
        assert_eq!(lines.next(), Some(MSG_INSUFFICIENT_BALANCE));
        // 详情里必须能看到真实错误（用户明确要求）
        assert!(msg.contains("API Error (429)"));
        assert!(msg.contains("Insufficient Balance"));
    }

    #[test]
    fn format_keeps_legacy_shape_otherwise() {
        assert_eq!(format_http_error(400, "bad request"), "API Error (400): bad request");
        assert!(!format_http_error(500, "boom").contains(MSG_INSUFFICIENT_BALANCE));
    }

    #[test]
    fn normalize_clamps() {
        assert_eq!(normalize_retry_count(-5), 0);
        assert_eq!(normalize_retry_count(0), 0);
        assert_eq!(normalize_retry_count(3), 3);
        assert_eq!(normalize_retry_count(99), MAX_RETRY_COUNT);
    }

    struct FakeSettings(Option<Value>);

    #[async_trait]
    impl SettingsRepo for FakeSettings {
        async fn get_all(&self) -> Result<Map<String, Value>, String> {
            let mut map = Map::new();
            if let Some(v) = self.0.clone() {
                map.insert(SETTINGS_KEY_RETRY_COUNT.into(), v);
            }
            Ok(map)
        }
        async fn upsert(&self, _entries: Map<String, Value>) -> Result<(), String> {
            Ok(())
        }
        async fn import_if_empty(&self, _entries: Map<String, Value>) -> Result<bool, String> {
            Ok(false)
        }
    }

    struct FailingSettings;

    #[async_trait]
    impl SettingsRepo for FailingSettings {
        async fn get_all(&self) -> Result<Map<String, Value>, String> {
            Err("库打不开".into())
        }
        async fn upsert(&self, _entries: Map<String, Value>) -> Result<(), String> {
            Ok(())
        }
        async fn import_if_empty(&self, _entries: Map<String, Value>) -> Result<bool, String> {
            Ok(false)
        }
    }

    #[tokio::test]
    async fn retry_count_reads_settings_with_default_fallback() {
        // 没配过 → 默认 3
        assert_eq!(
            retry_count_from_settings(&FakeSettings(None)).await,
            DEFAULT_RETRY_COUNT
        );
        // 配了 0 → 真的不重试（用户主动关掉）
        assert_eq!(
            retry_count_from_settings(&FakeSettings(Some(serde_json::json!(0)))).await,
            0
        );
        assert_eq!(
            retry_count_from_settings(&FakeSettings(Some(serde_json::json!(5)))).await,
            5
        );
        // 浮点 / 字符串也能读（老版本或手改库）
        assert_eq!(
            retry_count_from_settings(&FakeSettings(Some(serde_json::json!(2.0)))).await,
            2
        );
        assert_eq!(
            retry_count_from_settings(&FakeSettings(Some(serde_json::json!("4")))).await,
            4
        );
        // 越界夹紧
        assert_eq!(
            retry_count_from_settings(&FakeSettings(Some(serde_json::json!(999)))).await,
            MAX_RETRY_COUNT
        );
        // 读库失败 → 默认值（不是 0：不能因为网络抖一下就把重试关掉）
        assert_eq!(
            retry_count_from_settings(&FailingSettings).await,
            DEFAULT_RETRY_COUNT
        );
    }

    /// 驱动器的三种收尾：成功 / 用尽次数后失败 / 不可重试。
    #[tokio::test]
    async fn drive_retries_until_success_or_exhausted() {
        let cancel = CancellationToken::new();
        let mut notices = 0u32;

        // ① 失败两次后成功：共 3 次尝试、2 条提示
        let mut attempts = 0u32;
        let out: Result<u32, String> = drive(
            3,
            0,
            &cancel,
            || {
                attempts += 1;
                let n = attempts;
                async move {
                    if n < 3 {
                        AttemptResult::Retryable(format!("fail {}", n))
                    } else {
                        AttemptResult::Ok(n)
                    }
                }
            },
            &mut |n| {
                notices += 1;
                assert_eq!(n.attempt, notices);
                assert_eq!(n.retries, 3);
                assert!(n.error.starts_with("fail "));
            },
        )
        .await;
        assert_eq!(out.unwrap(), 3);
        assert_eq!(attempts, 3);
        assert_eq!(notices, 2);

        // ② 次数用尽：原始错误文案原样交出（首次之外再试 `retries` 次）
        let mut attempts = 0u32;
        let out: Result<u32, String> = drive(
            2,
            0,
            &cancel,
            || {
                attempts += 1;
                async move { AttemptResult::Retryable("API Error (500): boom".to_string()) }
            },
            &mut |_| {},
        )
        .await;
        assert_eq!(out.unwrap_err(), "API Error (500): boom");
        assert_eq!(attempts, 3, "retries=2 → 总共 3 次尝试");

        // ③ Fatal 不重试
        let mut attempts = 0u32;
        let out: Result<u32, String> = drive(
            3,
            0,
            &cancel,
            || {
                attempts += 1;
                async move { AttemptResult::Fatal(MSG_INSUFFICIENT_BALANCE.to_string()) }
            },
            &mut |_| {},
        )
        .await;
        assert_eq!(out.unwrap_err(), MSG_INSUFFICIENT_BALANCE);
        assert_eq!(attempts, 1);
    }

    /// 取消要能在**等待期间**生效：用户点停止后不该再睡满 4 秒。
    #[tokio::test]
    async fn drive_aborts_on_cancel_during_wait() {
        let cancel = CancellationToken::new();
        let token = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            token.cancel();
        });
        let started = std::time::Instant::now();
        let out: Result<u32, String> = drive(
            3,
            60_000, // 远大于测试超时：只有取消才能让它返回
            &cancel,
            || async move { AttemptResult::Retryable("boom".to_string()) },
            &mut |_| {},
        )
        .await;
        assert_eq!(out.unwrap_err(), "cancelled");
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    /// 非流式读体期间取消要立刻返回：压缩的 AI 摘要（`stream: false`）在响应头回来之后
    /// 正文还要等模型生成完，这一段以前没人轮询令牌 —— 用户报的「等几秒再点取消就不生效」。
    #[tokio::test]
    async fn cancellable_aborts_while_reading_body() {
        let cancel = CancellationToken::new();
        let token = cancel.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(30)).await;
            token.cancel();
        });
        let started = std::time::Instant::now();
        // 模拟「响应头已到、正文还在生成」：一个远大于用例超时的读取
        let out: Result<String, String> = cancellable(&cancel, async {
            tokio::time::sleep(Duration::from_secs(60)).await;
            Ok("摘要正文".to_string())
        })
        .await;
        assert_eq!(out.unwrap_err(), MSG_CANCELLED);
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "取消后必须立即返回，不能等读取自己结束"
        );
    }

    /// 没取消时原样透传结果与错误（包一层不能改变语义）
    #[tokio::test]
    async fn cancellable_passes_through() {
        let cancel = CancellationToken::new();
        let ok: Result<u32, String> = cancellable(&cancel, async { Ok(7) }).await;
        assert_eq!(ok.unwrap(), 7);
        let err: Result<u32, String> =
            cancellable(&cancel, async { Err("boom".to_string()) }).await;
        assert_eq!(err.unwrap_err(), "boom");
    }
}
