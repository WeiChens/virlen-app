//! `web_fetch` 工具（原生）— 抓取 URL 并（可选）把 HTML 转成 Markdown。
//!
//! 参数默认值（`method=GET` / `htmlToMd=true` / `timeout=10s`）、二进制 Content-Type 清单、截断阈值
//! `MAX_LENGTH=20000` 与文案、HTML 判定（Content-Type 优先，否则形状判定；golden
//! `web-html-detect.golden.json` 锁定）。
//!
//! ⚠️ htmd 不跳过 `script`/`style` 的文本（`skip_tags` 拦不住）→ 转换前用正则整块剥离
//! `script/style/iframe/noscript/footer/header`；正则只能近似 DOM，边界（未闭合标签 / 注释伪标签）
//! 保守放行，宁可多留不吞正文。转换是纯 CPU 工作，放 `spawn_blocking`。

use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, ui_bool, ui_i64, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use once_cell::sync::Lazy;
use regex::Regex;
use serde_json::{json, Value};
use std::time::Duration;

use super::common::{char_count, is_html, slice_head, http_client, MAX_LENGTH};

/// 二进制类型前缀清单（命中即拒绝整次抓取）
const BINARY_CONTENT_TYPES: [&str; 10] = [
    "application/octet-stream",
    "application/pdf",
    "application/zip",
    "application/gzip",
    "application/x-",
    "image/",
    "audio/",
    "video/",
    "font/",
    "application/vnd",
];

pub(crate) struct WebFetch;

/// 抓取结果：正文（可能已截断）+ 元信息
pub(crate) struct WebFetchData {
    url: String,
    method: String,
    status: u16,
    content_type: String,
    /// 响应体原始字符数（截断前）
    total_chars: usize,
    truncated: bool,
    /// 模型侧正文（截断时已带提示）
    body: String,
    /// 正文投影：`Markdown`（HTML 已转换）/ `Text`（未转换的 JSON / 纯文本等）
    format: WebFetchFormat,
}

impl ToolDigest for WebFetch {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if f.failed {
            return None;
        }
        let ui = f.ui_data?;
        let ui = Some(ui);
        let url = ui_str(ui, "url")?;
        let status = ui_i64(ui, "status").unwrap_or(0);
        let total = ui_i64(ui, "totalChars").unwrap_or(0);
        let truncated = ui_bool(ui, "truncated").unwrap_or(false);
        if truncated {
            Some(format!("{} → HTTP {}, {} chars, truncated", url, status, total))
        } else {
            Some(format!("{} → HTTP {}, {} chars", url, status, total))
        }
    }
}

/// 正文的呈现格式（界面据此决定渲染 Markdown 还是等宽原文）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WebFetchFormat {
    Markdown,
    Text,
}

impl WebFetchFormat {
    fn as_str(self) -> &'static str {
        match self {
            WebFetchFormat::Markdown => "markdown",
            WebFetchFormat::Text => "text",
        }
    }
}

impl ToolSpec for WebFetch {
    type Data = WebFetchData;

    fn present(data: &WebFetchData) -> Presenter {
        Presenter {
            text: data.body.clone(),
            // 正文与元信息同时给界面（界面卡片直接展示抓到的内容）；
            // 「被截断了」两侧都说（`content` 里是带截断提示的全文）
            ui_data: Some(json!({
                "url": data.url,
                "method": data.method,
                "status": data.status,
                "contentType": data.content_type,
                "format": data.format.as_str(),
                "totalChars": data.total_chars,
                "truncated": data.truncated,
                "body": data.body,
            })),
        }
    }
}

pub(crate) async fn web_fetch_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<WebFetch>(execute(ctx, args).await))
}

async fn execute(ctx: &NativeToolCtx<'_>, args: &Value) -> ToolOutcome<WebFetchData> {
    let url = args
        .get("url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let method_str = args
        .get("method")
        .and_then(|v| v.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("GET")
        .to_string();
    let req_body = args.get("body").and_then(|v| v.as_str()).map(|s| s.to_string());
    // TS: `args.htmlToMd ?? true`
    let html_to_md = args
        .get("htmlToMd")
        .and_then(|v| v.as_bool())
        .unwrap_or(true);
    // TS: `(args.timeout as number) ?? 10`
    let timeout_secs = args
        .get("timeout")
        .and_then(|v| v.as_i64())
        .unwrap_or(10)
        .max(0);

    let method = match reqwest::Method::from_bytes(method_str.as_bytes()) {
        Ok(m) => m,
        Err(e) => {
            return ToolOutcome::Fail(ToolFailure::new(
                "invalid_argument",
                format!(
                    "web_fetch failed: invalid HTTP method \"{}\": {}",
                    method_str, e
                ),
            ))
        }
    };

    let mut req = http_client().request(method, &url);
    if let Some(b) = req_body {
        req = req.body(b);
    }

    // ---- 1. 发请求（取消 / 超时）----
    let resp = tokio::select! {
        _ = ctx.cancel.cancelled() => {
            return ToolOutcome::Fail(ToolFailure::new(
                "cancelled",
                format!("web_fetch was cancelled: {}", url),
            ));
        }
        r = req.timeout(Duration::from_secs(timeout_secs as u64)).send() => match r {
            Ok(r) => r,
            Err(e) => {
                // TS 区分「手动取消」与「超时」两种 AbortError；这里按 reqwest 的错误类型分派
                if e.is_timeout() {
                    return ToolOutcome::Fail(ToolFailure::new(
                        "timeout",
                        format!("web_fetch timed out after {}s: {}", timeout_secs, url),
                    ));
                }
                return ToolOutcome::Fail(ToolFailure::new(
                    "fetch_failed",
                    format!("web_fetch failed: {}", e),
                ));
            }
        },
    };

    // ---- 2. 拒绝明显的二进制响应 ----
    let status = resp.status();
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let normalized_ct = content_type.to_lowercase();
    if BINARY_CONTENT_TYPES
        .iter()
        .any(|t| normalized_ct.starts_with(t))
    {
        return ToolOutcome::Fail(ToolFailure::new(
            "binary_response",
            format!(
                "web_fetch: response has binary Content-Type \"{}\" for {}. \
                 This tool only supports text-based responses (HTML, JSON, XML, plain text, etc.).",
                content_type, url
            ),
        ));
    }

    // ---- 3. 读响应体 ----
    let mut result = match resp.text().await {
        Ok(t) => t,
        Err(e) => {
            return ToolOutcome::Fail(ToolFailure::new(
                "fetch_failed",
                format!("web_fetch failed to read response body: {}", e),
            ))
        }
    };

    // ---- 4. HTML → Markdown（最耗时的一步）----
    let mut format = WebFetchFormat::Text;
    if html_to_md && is_html(&result, &content_type) {
        let html = std::mem::take(&mut result);
        match tokio::task::spawn_blocking(move || convert_html_to_markdown(&html)).await {
            Ok(md) => {
                result = md;
                format = WebFetchFormat::Markdown;
            }
            Err(e) => {
                return ToolOutcome::Fail(ToolFailure::new(
                    "convert_failed",
                    format!("web_fetch failed to convert HTML to Markdown: {}", e),
                ))
            }
        }
    }

    // ---- 5. 截断 ----
    let total = char_count(&result);
    let truncated = total > MAX_LENGTH;
    if truncated {
        result = format!(
            "{}\n\n... [truncated: response body was {} chars, showing first {}]",
            slice_head(&result, MAX_LENGTH),
            total,
            MAX_LENGTH
        );
    }

    ToolOutcome::Data(WebFetchData {
        url,
        method: method_str,
        status: status.as_u16(),
        content_type,
        total_chars: total,
        truncated,
        body: result,
        format,
    })
}

/// 「不可见内容」节点：整块剥离（含子节点文本）—— `script / style / iframe / noscript /
/// footer / header` 六种。
///
/// 不用 `htmd::skip_tags`：实测（htmd 0.5.5）它只跳过标签本身的 handler，元素内的文本仍会进
/// Markdown（`<script>alert(1)</script>` → `alert(1)`）。
static INVISIBLE_BLOCK: Lazy<Regex> = Lazy::new(|| {
    // Rust 的 `regex` crate 不支持反向引用（`\1`）—— 只能把六种标签逐一写开，每种都要求
    // 「同名标签成对」闭合。
    Regex::new(
        r"(?is)<script\b[^>]*>.*?</script\s*>|<style\b[^>]*>.*?</style\s*>|<iframe\b[^>]*>.*?</iframe\s*>|<noscript\b[^>]*>.*?</noscript\s*>|<footer\b[^>]*>.*?</footer\s*>|<header\b[^>]*>.*?</header\s*>",
    )
    .expect("静态正则必然可编译")
});

/// 剥离「不可见内容」块（正则近似，见模块头的已知差异说明）
fn strip_invisible_blocks(html: &str) -> String {
    INVISIBLE_BLOCK.replace_all(html, "").into_owned()
}

/// HTML → Markdown（`htmd`；先剔除不可见块再转换）
fn convert_html_to_markdown(html: &str) -> String {
    let cleaned = strip_invisible_blocks(html);
    // 每次调用新建转换器（构建成本只是装配 handler 表，相对解析网页可忽略）
    htmd::convert(&cleaned).unwrap_or(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::bridge::AgentBridgeState;
    use crate::agent::cancellation::CancellationToken;
    use crate::agent::event_sink::TestEventSink;
    use crate::agent::native_tools::noop_repo;
    use crate::agent::native_tools::test_util::test_security;
    use crate::session_db::NoopSettingsRepo;

    async fn run(args: Value) -> NativeToolOutcome {
        let sec = test_security("C:/tmp");
        let sink = TestEventSink::new();
        let bridge = AgentBridgeState::default();
        let cancel = CancellationToken::new();
        let settings = NoopSettingsRepo;
        let ctx = NativeToolCtx {
            session_id: "s1",
            tool_call_id: "tc_fetch",
            cancel: &cancel,
            sink: &sink,
            bridge: &bridge,
            security: &sec,
            repo: noop_repo(),
            memory: crate::agent::native_tools::noop_memory(),
            skills: None,
            host: crate::host::default_host().as_ref(),
            settings: &settings,
        };
        web_fetch_tool(&ctx, &args).await.expect("不应返回 Err")
    }

    fn content_of(outcome: &NativeToolOutcome) -> String {
        match outcome {
            NativeToolOutcome::Value { content, .. } => content.clone(),
            NativeToolOutcome::Error { content, .. } => content.clone(),
            other => panic!("unexpected outcome: {other:?}"),
        }
    }

    /// 二进制 Content-Type 一律拒绝，且文案固定
    #[tokio::test]
    async fn binary_content_type_is_rejected_with_same_wording() {
        // 用 data: URL 不可行（reqwest 不支持）；改为直接断言清单匹配逻辑
        for ct in [
            "application/pdf",
            "IMAGE/PNG",
            "application/octet-stream; charset=binary",
            "application/vnd.ms-excel",
        ] {
            let normalized = ct.to_lowercase();
            assert!(
                BINARY_CONTENT_TYPES
                    .iter()
                    .any(|t| normalized.starts_with(t)),
                "应判定为二进制: {}",
                ct
            );
        }
        // 文本类型不得被误判
        for ct in ["text/html; charset=utf-8", "application/json", "application/xml"] {
            let normalized = ct.to_lowercase();
            assert!(
                !BINARY_CONTENT_TYPES
                    .iter()
                    .any(|t| normalized.starts_with(t)),
                "不应判定为二进制: {}",
                ct
            );
        }
    }

    /// 无 url / 非法 URL → 失败但**不 panic**
    #[tokio::test]
    async fn invalid_url_reports_failure() {
        let out = run(json_utils_args("not a url")).await;
        let text = content_of(&out);
        assert!(text.starts_with("web_fetch failed:"), "实际: {}", text);
    }

    fn json_utils_args(url: &str) -> Value {
        serde_json::json!({ "url": url })
    }

    /// HTML → Markdown：脚本/样式/页脚的内容不进入正文，标题保留
    #[test]
    fn html_to_markdown_drops_script_and_keeps_headings() {
        let html = "<!DOCTYPE html><html><head><style>body{color:red}</style>\
                    <script>alert('x')</script></head><body><h1>Title</h1><p>Hello</p>\
                    <footer>footer text</footer></body></html>";
        let md = convert_html_to_markdown(html);
        assert!(md.contains("# Title"), "实际: {:?}", md);
        assert!(md.contains("Hello"), "实际: {:?}", md);
        assert!(!md.contains("alert"), "脚本内容不应出现: {:?}", md);
        assert!(!md.contains("color:red"), "样式内容不应出现: {:?}", md);
        assert!(!md.contains("footer text"), "页脚内容不应出现: {:?}", md);
    }

    /// 正则剥离的边界：只删**成对闭合**的块，宁可多留也不吞掉正文
    #[test]
    fn strip_invisible_blocks_is_conservative() {
        assert_eq!(strip_invisible_blocks("<p>a</p>"), "<p>a</p>");
        assert_eq!(
            strip_invisible_blocks("<p>a</p><script>1</script>"),
            "<p>a</p>"
        );
        assert_eq!(
            strip_invisible_blocks("<p>a</p><style>x{y:1}</style><p>b</p>"),
            "<p>a</p><p>b</p>"
        );
        // 未闭合 → 正则不匹配 → 原样保留
        let unclosed = "<p>a</p><script>oops";
        assert_eq!(strip_invisible_blocks(unclosed), unclosed);
    }

    /// 两套投影同源：`uiData` 带正文 + 格式，界面才能直接展示抓到的内容
    #[test]
    fn present_carries_body_and_format_for_ui() {
        let data = WebFetchData {
            url: "https://example.com".into(),
            method: "GET".into(),
            status: 200,
            content_type: "text/html; charset=utf-8".into(),
            total_chars: 9,
            truncated: false,
            body: "# Title\n\nHi".into(),
            format: WebFetchFormat::Markdown,
        };
        let p = WebFetch::present(&data);
        assert_eq!(p.text, "# Title\n\nHi");
        let ui = p.ui_data.expect("成功应带 uiData");
        assert_eq!(ui["url"], json!("https://example.com"));
        assert_eq!(ui["status"], json!(200));
        assert_eq!(ui["contentType"], json!("text/html; charset=utf-8"));
        assert_eq!(ui["format"], json!("markdown"));
        assert_eq!(ui["body"], json!("# Title\n\nHi"));
        assert_eq!(ui["truncated"], json!(false));
        assert_eq!(ui["totalChars"], json!(9));

        // 非 HTML（JSON / 纯文本）→ 格式为 text，正文原样给界面
        let raw = WebFetchData {
            format: WebFetchFormat::Text,
            body: "{\"ok\":true}".into(),
            ..data
        };
        let ui = WebFetch::present(&raw).ui_data.unwrap();
        assert_eq!(ui["format"], json!("text"));
        assert_eq!(ui["body"], json!("{\"ok\":true}"));
    }
}
