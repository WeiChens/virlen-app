//! `get_current_time` 工具（原生）— 返回当前时间（支持 IANA 时区参数）。
//!
//! 结构：`execute` 算出 [`CurrentTimeData`]（本地时间文本 + 时间戳 + 时区）→ `present` 出两套投影。
//! `text` 固定英文，形状取自 `Intl.DateTimeFormat('en-US', …)` 实测输出；`uiData` 只下发
//! `{ timestamp, timezone }`（界面自己本地化，不需要模型那句英文）。时区用 `chrono-tz`
//! （内置 IANA）—— 纯 Rust CLI 没有 `Intl`，写死偏移会在 DST 切换日出错。

use crate::agent::native_tools::summary::{ToolCallFacts, ToolDigest, ui_i64, ui_str};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use chrono::{DateTime, Utc};
use chrono_tz::Tz;
use serde_json::{json, Value};
use std::str::FromStr;

/// 工具标记（无字段）：`present` 挂在它身上
pub(crate) struct GetCurrentTime;

/// 结果数据：模型读 `formatted`，界面读 `timestamp_ms` + `timezone`
pub(crate) struct CurrentTimeData {
    formatted: String,
    timestamp_ms: i64,
    timezone: String,
}

impl ToolSpec for GetCurrentTime {
    type Data = CurrentTimeData;

    fn present(data: &CurrentTimeData) -> Presenter {
        Presenter {
            text: data.formatted.clone(),
            ui_data: Some(json!({
                "timestamp": data.timestamp_ms,
                "timezone": data.timezone,
            })),
        }
    }
}

impl ToolDigest for GetCurrentTime {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if f.failed {
            return None;
        }
        let ui = f.ui_data?;
        let ts = ui_i64(Some(ui), "timestamp")?;
        let tz = ui_str(Some(ui), "timezone").unwrap_or("?");
        Some(format!("{} ({})", ts, tz))
    }
}

/// 默认时区（`args.timezone` 缺省时用它）
const DEFAULT_TIMEZONE: &str = "Asia/Shanghai";

/// 模型侧时间格式：`%A, %m/%d/%Y, %I:%M:%S %p` ↔ `Intl` en-US 组合输出。
/// 字段对应关系：`weekday:'long'`→`%A`、`month/day`→`%m/%d`、`year`→`%Y`、`hour`→`%I`（12 小时制
/// 补零）、`minute/second`→`%M/%S`、AM/PM→`%p`。
const TIME_FORMAT: &str = "%A, %m/%d/%Y, %I:%M:%S %p";

pub(crate) async fn get_current_time_tool(
    _ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    // 假值（`''` / `null` / `undefined` / `0` / `false`）一律视为「不指定」→ 回落默认时区，
    // 其余（非空字符串、非零数字、true、对象…）原样交给时区库判定（非法 → `invalid_timezone`）。
    let tz_name = match args.get("timezone") {
        None | Some(Value::Null) => DEFAULT_TIMEZONE.to_string(),
        Some(Value::String(s)) if s.is_empty() => DEFAULT_TIMEZONE.to_string(),
        Some(Value::Bool(false)) => DEFAULT_TIMEZONE.to_string(),
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => DEFAULT_TIMEZONE.to_string(),
        Some(Value::String(s)) => s.clone(),
        // 非字符串：`String(v)` 语义（与 JS 的字符串化同形；对象/数组的字符串化结果与 JS 不同，
        // 但这条路径只影响「非法时区」的报错文案，不影响任何正常输入）
        Some(other) => other.to_string(),
    };

    let tz = match Tz::from_str(&tz_name) {
        Ok(tz) => tz,
        Err(_) => {
            // 非法时区：模型拿到英文原句，界面拿 `errorKind` + 时区名自己组文案
            let failure = ToolFailure::new(
                "invalid_timezone",
                format!("Invalid time zone: \"{}\"", tz_name),
            )
            .with_ui(json!({ "timezone": tz_name }));
            return Ok(project::<GetCurrentTime>(ToolOutcome::Fail(failure)));
        }
    };

    // 同一个 `now` 同时用于格式化与时间戳，避免两次取时产生擦边不一致
    Ok(project::<GetCurrentTime>(render(tz, tz_name, Utc::now())))
}

/// 按 [`TIME_FORMAT`] 渲染（`now` 由调用方给出 → 单测可固定时刻，与 `Intl` 逐字比对）
fn render(tz: Tz, tz_name: String, now: DateTime<Utc>) -> ToolOutcome<CurrentTimeData> {
    let local = now.with_timezone(&tz);
    ToolOutcome::Data(CurrentTimeData {
        formatted: local.format(TIME_FORMAT).to_string(),
        timestamp_ms: now.timestamp_millis(),
        timezone: tz_name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::bridge::AgentBridgeState;
    use crate::agent::cancellation::CancellationToken;
    use crate::agent::event_sink::TestEventSink;
    use crate::agent::native_tools::execute_native_tool;
    use crate::agent::native_tools::test_util::test_security_bare;
    use chrono::TimeZone;

    fn rfc3339(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn content_and_ui(outcome: &NativeToolOutcome) -> (String, Value) {
        match outcome {
            NativeToolOutcome::Value { content, ui_data } => {
                (content.clone(), ui_data.clone().unwrap_or(Value::Null))
            }
            other => panic!("expected Value, got {other:?}"),
        }
    }

    /// 固定时刻 + 时区 → 投影后的（文本, uiData）
    fn rendered(tz: &str, now: DateTime<Utc>) -> (String, Value) {
        let outcome = project::<GetCurrentTime>(render(
            Tz::from_str(tz).unwrap(),
            tz.to_string(),
            now,
        ));
        content_and_ui(&outcome)
    }

    /// ground truth 由 Node/ICU 实测得到（node 24.10 / ICU 77.1）：
    /// `new Date('2025-09-25T02:03:04Z').toLocaleString('en-US', { timeZone:'Asia/Shanghai',`
    /// `year:'numeric', month:'2-digit', day:'2-digit', hour:'2-digit', minute:'2-digit',`
    /// `second:'2-digit', weekday:'long' })` → `"Thursday, 09/25/2025, 10:03:04 AM"`
    #[test]
    fn format_matches_intl_en_us() {
        let now = rfc3339("2025-09-25T02:03:04Z");
        let (content, ui) = rendered("Asia/Shanghai", now);
        assert_eq!(content, "Thursday, 09/25/2025, 10:03:04 AM");
        assert_eq!(ui["timezone"], json!("Asia/Shanghai"));
        assert_eq!(ui["timestamp"], json!(now.timestamp_millis()));
    }

    /// 12 小时制补零 + 午夜 12 点：UTC `2025-06-01T00:00:00Z` → UTC 下 `12:00:00 AM`
    #[test]
    fn midnight_is_twelve_am() {
        let now = rfc3339("2025-06-01T00:00:00Z");
        let (utc, _) = rendered("UTC", now);
        assert_eq!(utc, "Sunday, 06/01/2025, 12:00:00 AM");
    }

    /// 时区换算 + 补零：上海 = UTC+8 → `08:05:07 AM`（不是 `8:05:07 AM`）
    #[test]
    fn shanghai_offset_and_zero_padding() {
        let now = rfc3339("2025-01-09T00:05:07Z");
        let (content, _) = rendered("Asia/Shanghai", now);
        assert_eq!(content, "Thursday, 01/09/2025, 08:05:07 AM");
    }

    /// DST 生效日必须靠时区库算（固定偏移近似会错）：美东 2025-03-09 12:30Z = 08:30 EDT
    #[test]
    fn dst_is_handled_by_the_timezone_database() {
        let now = rfc3339("2025-03-09T12:30:00Z");
        let (content, _) = rendered("America/New_York", now);
        assert_eq!(content, "Sunday, 03/09/2025, 08:30:00 AM");
    }

    async fn run(args: Value) -> NativeToolOutcome {
        let dir = std::env::temp_dir().join(format!("virlen_time_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let sec = test_security_bare(&dir.to_string_lossy());
        let sink = TestEventSink::new();
        let bridge = AgentBridgeState::default();
        let cancel = CancellationToken::new();
        let ctx = NativeToolCtx {
            session_id: "s_time",
            tool_call_id: "tc_time",
            cancel: &cancel,
            sink: &sink,
            bridge: &bridge,
            security: &sec,
            repo: crate::agent::native_tools::noop_repo(),
            memory: crate::agent::native_tools::noop_memory(),
            skills: None,
            host: crate::host::default_host().as_ref(),
            settings: crate::agent::native_tools::noop_settings(),
        };
        let outcome = execute_native_tool(&ctx, "get_current_time", &args)
            .await
            .expect("get_current_time 不应返回 Err");
        std::fs::remove_dir_all(&dir).ok();
        outcome
    }

    /// 缺省参数 → 默认时区，且内容形状与 `Intl` 一致（真实取当前时间，只校验形状）
    #[tokio::test]
    async fn default_timezone_and_content_shape() {
        let (content, ui) = content_and_ui(&run(json!({})).await);
        assert_eq!(ui["timezone"], json!("Asia/Shanghai"));
        assert!(ui["timestamp"].as_i64().unwrap_or(0) > 1_700_000_000_000);
        let re = regex::Regex::new(
            r"^[A-Z][a-z]+day, \d{2}/\d{2}/\d{4}, \d{2}:\d{2}:\d{2} (AM|PM)$",
        )
        .unwrap();
        assert!(re.is_match(&content), "content: {content}");
        let tz = Tz::from_str("Asia/Shanghai").unwrap();
        let expected = Utc
            .timestamp_millis_opt(ui["timestamp"].as_i64().unwrap())
            .unwrap()
            .with_timezone(&tz)
            .format(TIME_FORMAT)
            .to_string();
        assert_eq!(content, expected, "时间戳与展示文本应来自同一时刻");
    }

    /// 空串 / …→ 默认时区（与 JS falsy 判定一致）
    #[tokio::test]
    async fn falsy_timezone_falls_back_to_default() {
        for args in [json!({ "timezone": "" }), json!({ "timezone": null })] {
            let (_, ui) = content_and_ui(&run(args.clone()).await);
            assert_eq!(ui["timezone"], json!("Asia/Shanghai"), "args: {args}");
        }
    }

    /// 非法时区 → 失败（模型侧英文 + 结构化 uiData 供界面本地化）
    #[tokio::test]
    async fn invalid_timezone_is_a_failure_with_structured_ui_data() {
        match run(json!({ "timezone": "Not/AZone" })).await {
            NativeToolOutcome::Error { content, ui_data } => {
                assert_eq!(content, "Invalid time zone: \"Not/AZone\"");
                let ui = ui_data.expect("失败应带 uiData");
                assert_eq!(ui["errorKind"], json!("invalid_timezone"));
                assert_eq!(ui["timezone"], json!("Not/AZone"));
            }
            other => panic!("expected Error, got {other:?}"),
        }
    }
}
