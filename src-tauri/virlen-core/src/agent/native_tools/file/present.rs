//! `present` 工具（原生）— 把**已存在的文件**或**网址**声明为交付物：右侧面板按标签页打开，不复制内容。
//!
//! 五条口径：
//! 1. **只声明、不产出**：路径必须已经存在且是文件。不存在 / 是目录 / 被安全规则挡下的一律记进
//!    `skipped` 并写进 content —— 绝不为它开一个打不开的标签（UI 只打开 `files` 里那些）；
//! 2. **类型必须能在右侧面板预览**（见 `preview_ext.rs`）：不可预览的类型（ODF / 压缩包 /
//!    可执行文件 …）同样只进 `skipped` —— 面板对它只会显示「暂不支持预览 → 在系统程序中打开」，
//!    那不叫「交付物」，所以宁可报错也不开标签；
//! 3. **网址单独一条队列**（`links`）：`http(s)://…` 在面板里开成**网页标签**（`type = "present"`
//!    的 `links` 字段），不走文件系统那条路。只放行 http(s)（面板的地址校验同一道红线），
//!    带凭据的地址同样拒掉 —— 它会泄进标签标题与右键菜单；
//! 4. **权限判定与其它文件工具同源**（`resolve_safe_path(.., "r", ..)`）：本工具不写盘，
//!    所以只要读得到就不该拒；唯一副作用在 UI（打开标签），由前端按 `uiData.type = "present"` 触发；
//! 5. **模型侧固定英文 + `uiData` 给 UI**（D2 语义，与其余工具一致）。
//!
//! 结构：`execute` 只负责「哪些能交、哪些为什么不能交」（[`PresentData`]），两套投影都从它出 ——
//! 跳过名单既进正文也进 `uiData.skipped`，界面才能说清「为什么一个都没打开」。

use crate::agent::native_tools::common::{arg_str, arg_str_array, resolve_safe_path};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, input_paths, ui_arr, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use serde_json::{json, Value};

use super::common::format_size;
use super::preview_ext::is_previewable;

/// 一次最多声明几个交付物（文件 + 网址合计）：右侧面板是标签页，几十个标签既没人看、打开也慢
const MAX_DELIVERABLES: usize = 10;

/// 路径末段（Windows / POSIX 分隔符都认）
fn file_name_of(path: &str) -> String {
    let normalized = path.replace('\\', "/");
    normalized
        .rsplit('/')
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(normalized.as_str())
        .to_string()
}

/// `path` / `paths` 合成一份请求列表（`path` 在前，与 read_file / parse_document 同口径）
fn requested_paths(args: &Value) -> Vec<String> {
    let mut requested: Vec<String> = arg_str(args, "path").into_iter().collect();
    requested.extend(arg_str_array(args, "paths"));
    requested.retain(|p| !p.trim().is_empty());
    requested
}

/// 解析一个 http(s) 网址：返回（完整 url, 主机名）。
///
/// 只放行 http/https（面板的网页标签对地址有同一道红线），带凭据的地址一并拒掉 ——
/// 它会泄进标签标题与右键菜单。
fn parse_http_link(raw: &str) -> Result<(String, String), String> {
    let text = raw.trim();
    let lower = text.to_ascii_lowercase();
    let scheme = if lower.starts_with("https://") {
        "https"
    } else if lower.starts_with("http://") {
        "http"
    } else {
        return Err("only http(s) URLs can be opened in the side panel".to_string());
    };
    // 前缀是 ASCII，按字节切安全（大小写变体已在 `lower` 上判过）
    let rest = &text[scheme.len() + 3..];
    // 主机 = 第一个 `/` `?` `#` 之前那段（含端口）
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..host_end];
    if authority.is_empty() {
        return Err("URL has no host".to_string());
    }
    if authority.contains('@') {
        return Err("URL must not carry credentials (user:pass@)".to_string());
    }
    if authority.chars().any(char::is_whitespace) {
        return Err("URL contains whitespace".to_string());
    }
    Ok((text.to_string(), authority.to_string()))
}
/// 一个能打开的交付物（文件）
struct PresentFile {
    path: String,
    name: String,
    size_bytes: u64,
}

/// 一个能打开的交付物（网页）
struct PresentLink {
    url: String,
    name: String,
}

/// 被跳过的路径 + 理由（正文与 `uiData` 共用这一份）
struct PresentSkip {
    path: String,
    reason: String,
}

impl PresentSkip {
    fn new(path: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            reason: reason.into(),
        }
    }

    fn render_line(&self) -> String {
        format!("- {} — {}", self.path, self.reason)
    }

    fn to_ui(&self) -> Value {
        json!({ "path": self.path, "reason": self.reason })
    }
}

pub(crate) struct Present;

/// 一次声明的结果：能打开的（文件 / 网址）+ 没打开的（含理由）
pub(crate) struct PresentData {
    files: Vec<PresentFile>,
    links: Vec<PresentLink>,
    skipped: Vec<PresentSkip>,
}

impl PresentData {
    fn skipped_ui(&self) -> Vec<Value> {
        self.skipped.iter().map(PresentSkip::to_ui).collect()
    }
}

/// 文件 / 网址列表的 `uiData` 形状（成功与「全被跳过」的失败共用）
fn deliverables_ui(data: &PresentData) -> Value {
    json!({
        "type": "present",
        "files": data
            .files
            .iter()
            .map(|f| json!({ "path": f.path, "name": f.name, "sizeBytes": f.size_bytes }))
            .collect::<Vec<_>>(),
        "links": data
            .links
            .iter()
            .map(|l| json!({ "url": l.url, "name": l.name }))
            .collect::<Vec<_>>(),
        "skipped": data.skipped_ui(),
    })
}

impl ToolSpec for Present {
    type Data = PresentData;

    fn present(data: &PresentData) -> Presenter {
        let mut lines = vec![format!(
            "Presented {} deliverable(s) to the user (opened in the side panel on desktop; contents are not copied):",
            data.files.len() + data.links.len()
        )];
        for file in &data.files {
            lines.push(format!(
                "- {} ({})",
                file.path,
                format_size(file.size_bytes as usize)
            ));
        }
        for link in &data.links {
            lines.push(format!(
                "- {} (web page, opened in the side panel browser)",
                link.url
            ));
        }
        if !data.skipped.is_empty() {
            lines.push(String::new());
            lines.push(format!("Skipped {} path(s):", data.skipped.len()));
            lines.extend(data.skipped.iter().map(PresentSkip::render_line));
        }

        Presenter {
            text: lines.join("\n"),
            // `type = "present"`：前端（事件处理器 / 工具卡片）据此认出「这些文件要上右侧面板」，
            // 与 `todo` 的 uiData.type 同一套约定
            ui_data: Some(deliverables_ui(data)),
        }
    }
}

impl ToolDigest for Present {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if let Some(ui) = f.ui_data {
            let ui = Some(ui);
            let files = ui_arr(ui, "files");
            let links = ui_arr(ui, "links");
            let skipped = ui_arr(ui, "skipped");
            let mut counts: Vec<String> = Vec::new();
            if !files.is_empty() {
                counts.push(format!("{} file(s)", files.len()));
            }
            if !links.is_empty() {
                counts.push(format!("{} link(s)", links.len()));
            }
            if counts.is_empty() {
                counts.push("0 deliverables".to_string());
            }
            let names: Vec<String> = files
                .iter()
                .filter_map(|v| {
                    ui_str(Some(v), "name")
                        .or_else(|| ui_str(Some(v), "path"))
                        .map(String::from)
                })
                .chain(links.iter().filter_map(|v| {
                    ui_str(Some(v), "name")
                        .or_else(|| ui_str(Some(v), "url"))
                        .map(String::from)
                }))
                .collect();
            let mut detail = counts.join(", ");
            if !names.is_empty() {
                let shown = names.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                detail.push_str(": ");
                detail.push_str(&shown);
                if names.len() > 3 {
                    detail.push_str(&format!(", +{} more", names.len() - 3));
                }
            }
            if !skipped.is_empty() {
                detail.push_str(&format!("; skipped {}", skipped.len()));
            }
            return Some(detail);
        }
        if f.failed {
            return None;
        }
        let paths = input_paths(f.input);
        if paths.is_empty() {
            None
        } else {
            Some(format!("{} file(s): {}", paths.len(), paths.join(", ")))
        }
    }
}

pub(crate) async fn present_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<Present>(execute(ctx, args).await))
}

async fn execute(ctx: &NativeToolCtx<'_>, args: &Value) -> ToolOutcome<PresentData> {
    let requested = requested_paths(args);
    if requested.is_empty() {
        return ToolOutcome::Fail(ToolFailure::new(
            "invalid_argument",
            "Error: \"path\" or \"paths\" is required — pass the file(s) to present.",
        ));
    }

    let mut data = PresentData {
        files: Vec::new(),
        links: Vec::new(),
        skipped: Vec::new(),
    };
    // 已经收下的绝对路径：同一个文件只开一个标签（标签 id 就是路径），重复声明是模型的小失误
    let mut accepted: Vec<String> = Vec::new();

    for input in requested {
        if data.files.len() + data.links.len() >= MAX_DELIVERABLES {
            data.skipped.push(PresentSkip::new(
                input,
                format!("at most {} deliverables per call", MAX_DELIVERABLES),
            ));
            continue;
        }

        // 网址（带 `://` 的那一类）不是文件：直接进 `links`，**不碰文件系统**
        //（`resolve_safe_path` 会把 `https://…` 当成不存在的路径拒掉，报出的理由还莫名其妙）
        if input.contains("://") {
            match parse_http_link(&input) {
                Ok((url, host)) => {
                    if data.links.iter().any(|l| l.url == url) {
                        continue;
                    }
                    data.links.push(PresentLink { url, name: host });
                }
                Err(reason) => data.skipped.push(PresentSkip::new(input, reason)),
            }
            continue;
        }

        let full_path = match resolve_safe_path(&input, "r", ctx.security) {
            Ok(p) => p,
            Err(reason) => {
                data.skipped.push(PresentSkip::new(input, reason));
                continue;
            }
        };
        if accepted.contains(&full_path) {
            continue;
        }

        let metadata = match std::fs::metadata(&full_path) {
            Ok(m) => m,
            Err(_) => {
                data.skipped
                    .push(PresentSkip::new(full_path, "file does not exist"));
                continue;
            }
        };
        if metadata.is_dir() {
            data.skipped.push(PresentSkip::new(
                full_path,
                "is a directory; present a file instead",
            ));
            continue;
        }
        // 面板预览不了的类型：开标签只会让用户看到「暂不支持预览 / 在系统程序中打开」，
        // 那不是交付物 —— 如实报错，让模型换成受支持的格式再交
        if !is_previewable(&full_path) {
            let ext = crate::doc_parse::extension_of(&full_path);
            data.skipped.push(PresentSkip::new(
                full_path,
                format!(
                    "file type .{ext} cannot be previewed in the side panel; export it to a supported format first"
                ),
            ));
            continue;
        }

        accepted.push(full_path.clone());
        data.files.push(PresentFile {
            name: file_name_of(&full_path),
            size_bytes: metadata.len(),
            path: full_path,
        });
    }

    // 全被跳过 → 当成失败（is_error）：否则模型会以为「已经给用户了」，用户那边什么都没开
    if data.files.is_empty() && data.links.is_empty() {
        let detail = data
            .skipped
            .iter()
            .map(PresentSkip::render_line)
            .collect::<Vec<_>>()
            .join("\n");
        return ToolOutcome::Fail(
            ToolFailure::new(
                "nothing_presented",
                format!(
                    "Error: no deliverable was presented; nothing was opened in the side panel.\n{}",
                    detail
                ),
            )
            // 失败侧也带完整 skipped：界面要能说清「为什么一个都没打开」
            .with_ui(deliverables_ui(&data)),
        );
    }

    ToolOutcome::Data(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::bridge::AgentBridgeState;
    use crate::agent::cancellation::CancellationToken;
    use crate::agent::event_sink::TestEventSink;
    use crate::agent::native_tools::test_util::test_security;
    use crate::agent::native_tools::{noop_memory, noop_repo, noop_settings};

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "virlen_present_{}_{}",
            tag,
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    async fn run(dir: &std::path::Path, args: Value) -> NativeToolOutcome {
        let sec = test_security(&dir.to_string_lossy());
        let sink = TestEventSink::new();
        let bridge = AgentBridgeState::default();
        let cancel = CancellationToken::new();
        let ctx = NativeToolCtx {
            session_id: "s_present",
            tool_call_id: "tc_present",
            cancel: &cancel,
            sink: &sink,
            bridge: &bridge,
            security: &sec,
            repo: noop_repo(),
            memory: noop_memory(),
            skills: None,
            host: crate::host::default_host().as_ref(),
            settings: noop_settings(),
        };
        present_tool(&ctx, &args).await.unwrap()
    }

    #[tokio::test]
    async fn presents_existing_files_and_skips_the_rest() {
        let dir = temp_dir("ok");
        std::fs::write(dir.join("报表.xlsx"), "x").unwrap();

        // 相对路径按工作目录展开；不存在的 / 目录 / 同一个文件重复声明
        let outcome = run(
            &dir,
            json!({ "paths": ["报表.xlsx", "missing.pdf", ".", "报表.xlsx"] }),
        )
        .await;

        match outcome {
            NativeToolOutcome::Value { content, ui_data } => {
                assert!(content.contains("Presented 1 deliverable(s)"), "content: {content}");
                assert!(content.contains("Skipped 2 path(s)"), "content: {content}");
                let ui = ui_data.expect("应下发 uiData");
                assert_eq!(ui.get("type").and_then(|v| v.as_str()), Some("present"));
                let files = ui.get("files").and_then(|v| v.as_array()).unwrap();
                assert_eq!(files.len(), 1, "同一个文件只开一个标签: {ui}");
                assert_eq!(
                    files[0].get("name").and_then(|v| v.as_str()),
                    Some("报表.xlsx")
                );
                assert_eq!(files[0].get("sizeBytes").and_then(|v| v.as_u64()), Some(1));
                assert_eq!(
                    ui.get("skipped").and_then(|v| v.as_array()).map(|a| a.len()),
                    Some(2)
                );
            }
            other => panic!("expected Value, got {other:?}"),
        }

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 一个都不成立 → 失败（`is_error`），否则模型会以为已经交给用户了
    #[tokio::test]
    async fn nothing_presentable_is_an_error() {
        let dir = temp_dir("empty");
        let outcome = run(&dir, json!({ "path": "missing.docx" })).await;
        match outcome {
            NativeToolOutcome::Error { content, ui_data } => {
                assert!(
                    content.contains("no deliverable was presented"),
                    "content: {content}"
                );
                assert!(content.contains("file does not exist"), "content: {content}");
                // 失败侧同样带 skipped 名单：界面要说清「为什么一个都没打开」
                let ui = ui_data.expect("失败也应带 uiData");
                assert_eq!(ui["type"], json!("present"));
                assert_eq!(ui["files"].as_array().unwrap().len(), 0);
                let skipped = ui["skipped"].as_array().expect("应带 skipped");
                assert_eq!(skipped.len(), 1);
                assert!(skipped[0]["reason"]
                    .as_str()
                    .unwrap_or_default()
                    .contains("does not exist"));
            }
            other => panic!("expected Error, got {other:?}"),
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 面板预览不了的类型：只进 skipped（带明确原因），绝不打开一个「暂不支持预览」的标签
    #[tokio::test]
    async fn unsupported_type_is_skipped() {
        let dir = temp_dir("type");
        std::fs::write(dir.join("表.ods"), "x").unwrap();
        std::fs::write(dir.join("报表.xlsx"), "x").unwrap();

        let outcome = run(&dir, json!({ "paths": ["表.ods", "报表.xlsx"] })).await;
        match outcome {
            NativeToolOutcome::Value { content, ui_data } => {
                let ui = ui_data.expect("应下发 uiData");
                let files = ui.get("files").and_then(|v| v.as_array()).unwrap();
                assert_eq!(files.len(), 1, "只应打开 xlsx: {ui}");
                assert_eq!(
                    files[0].get("name").and_then(|v| v.as_str()),
                    Some("报表.xlsx")
                );
                let skipped = ui.get("skipped").and_then(|v| v.as_array()).unwrap();
                assert_eq!(skipped.len(), 1, "ods 应被跳过: {ui}");
                let reason = skipped[0]
                    .get("reason")
                    .and_then(|v| v.as_str())
                    .unwrap();
                assert!(
                    reason.contains("file type .ods cannot be previewed in the side panel"),
                    "reason: {reason}"
                );
                assert!(content.contains("Skipped 1 path(s)"), "content: {content}");
                assert!(content.contains("cannot be previewed"), "content: {content}");
            }
            other => panic!("expected Value, got {other:?}"),
        }

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 全部都是不可预览的类型 → 失败（与「一个都不成立」同一口径）
    #[tokio::test]
    async fn only_unsupported_types_is_an_error() {
        let dir = temp_dir("type_only");
        std::fs::write(dir.join("表.ods"), "x").unwrap();

        let outcome = run(&dir, json!({ "path": "表.ods" })).await;
        match outcome {
            NativeToolOutcome::Error { content, .. } => {
                assert!(
                    content.contains("no deliverable was presented"),
                    "content: {content}"
                );
                assert!(content.contains("cannot be previewed"), "content: {content}");
            }
            other => panic!("expected Error, got {other:?}"),
        }

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 网址与文件可以混着交：网址进 `links`（不碰文件系统），非法的那几种进 `skipped`
    #[tokio::test]
    async fn presents_urls_alongside_files() {
        let dir = temp_dir("url");
        std::fs::write(dir.join("报表.xlsx"), "x").unwrap();

        let outcome = run(
            &dir,
            json!({
                "paths": [
                    "https://docs.rs/tokio",
                    "https://docs.rs/tokio",
                    "https://user:pass@a.com/",
                    "ftp://files.example.com/a",
                    "报表.xlsx"
                ]
            }),
        )
        .await;

        match outcome {
            NativeToolOutcome::Value { content, ui_data } => {
                let ui = ui_data.expect("应下发 uiData");
                let files = ui.get("files").and_then(|v| v.as_array()).unwrap();
                let links = ui.get("links").and_then(|v| v.as_array()).unwrap();
                assert_eq!(files.len(), 1, "只应有 xlsx: {ui}");
                assert_eq!(links.len(), 1, "同一个网址只开一个标签: {ui}");
                assert_eq!(
                    links[0].get("url").and_then(|v| v.as_str()),
                    Some("https://docs.rs/tokio")
                );
                // 标签文字用主机（与前端 `urlLabel` 同口径）
                assert_eq!(
                    links[0].get("name").and_then(|v| v.as_str()),
                    Some("docs.rs")
                );
                let skipped = ui.get("skipped").and_then(|v| v.as_array()).unwrap();
                assert_eq!(skipped.len(), 2, "带凭据 + ftp 都应被跳过: {ui}");
                assert!(content.contains("Presented 2 deliverable(s)"), "content: {content}");
                assert!(
                    content.contains("https://docs.rs/tokio (web page"),
                    "content: {content}"
                );
            }
            other => panic!("expected Value, got {other:?}"),
        }

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 只交网址也算成功（以前没有文件就当失败）
    #[tokio::test]
    async fn url_only_is_a_success() {
        let dir = temp_dir("url_only");
        let outcome = run(&dir, json!({ "path": "https://example.com/" })).await;
        match outcome {
            NativeToolOutcome::Value { content, ui_data } => {
                let ui = ui_data.expect("应下发 uiData");
                assert_eq!(ui.get("files").and_then(|v| v.as_array()).map(|a| a.len()), Some(0));
                assert_eq!(ui.get("links").and_then(|v| v.as_array()).map(|a| a.len()), Some(1));
                assert!(content.contains("Presented 1 deliverable(s)"), "content: {content}");
            }
            other => panic!("expected Value, got {other:?}"),
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 没主机的地址不算交付物（开出来只会是一张错误页）；协议不是 http(s) 也不行
    #[tokio::test]
    async fn malformed_urls_are_skipped() {
        let dir = temp_dir("bad_url");
        let outcome = run(&dir, json!({ "paths": ["http://", "file:///C:/a.txt"] })).await;
        match outcome {
            NativeToolOutcome::Error { content, .. } => {
                assert!(
                    content.contains("no deliverable was presented"),
                    "content: {content}"
                );
                assert!(content.contains("URL has no host"), "content: {content}");
                assert!(
                    content.contains("only http(s) URLs can be opened"),
                    "content: {content}"
                );
            }
            other => panic!("expected Error, got {other:?}"),
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 缺参：给模型一句能照着改的英文，不要静默成功
    #[tokio::test]
    async fn missing_parameters_is_an_error() {
        let dir = temp_dir("noparam");
        let outcome = run(&dir, json!({})).await;
        assert!(matches!(outcome, NativeToolOutcome::Error { .. }));
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 分发也要通：契约里有定义、`is_native_tool` 有名字，但 `execute_native_tool` 漏了分支时，
    /// 模型能看见却调不动（运行期才报 not implemented）—— 这里把它提前到单测。
    #[tokio::test]
    async fn dispatcher_routes_present() {
        let dir = temp_dir("dispatch");
        std::fs::write(dir.join("out.txt"), "x").unwrap();

        let sec = test_security(&dir.to_string_lossy());
        let sink = TestEventSink::new();
        let bridge = AgentBridgeState::default();
        let cancel = CancellationToken::new();
        let ctx = NativeToolCtx {
            session_id: "s_present",
            tool_call_id: "tc_present",
            cancel: &cancel,
            sink: &sink,
            bridge: &bridge,
            security: &sec,
            repo: noop_repo(),
            memory: noop_memory(),
            skills: None,
            host: crate::host::default_host().as_ref(),
            settings: noop_settings(),
        };

        let outcome = crate::agent::native_tools::execute_native_tool(
            &ctx,
            "present",
            &json!({ "path": "out.txt" }),
        )
        .await
        .expect("原生分发不应报错");
        match outcome {
            NativeToolOutcome::Value { ui_data, .. } => {
                let ui = ui_data.expect("应下发 uiData");
                assert_eq!(ui.get("type").and_then(|v| v.as_str()), Some("present"));
            }
            other => panic!("expected Value, got {other:?}"),
        }

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 黑名单命中的路径不能开标签（安全红线：读都读不到的文件不该被「声明为交付物」）
    #[tokio::test]
    async fn blocked_path_is_skipped() {
        let dir = temp_dir("blocked");
        let secret = dir.join("secret.txt");
        std::fs::write(&secret, "x").unwrap();

        let mut sec = test_security(&dir.to_string_lossy());
        sec.blacklist = vec![secret.to_string_lossy().replace('\\', "/")];
        let sink = TestEventSink::new();
        let bridge = AgentBridgeState::default();
        let cancel = CancellationToken::new();
        let ctx = NativeToolCtx {
            session_id: "s_present",
            tool_call_id: "tc_present",
            cancel: &cancel,
            sink: &sink,
            bridge: &bridge,
            security: &sec,
            repo: noop_repo(),
            memory: noop_memory(),
            skills: None,
            host: crate::host::default_host().as_ref(),
            settings: noop_settings(),
        };

        let outcome = present_tool(&ctx, &json!({ "path": "secret.txt" }))
            .await
            .unwrap();
        match outcome {
            NativeToolOutcome::Error { content, .. } => {
                assert!(content.contains("blacklist"), "content: {content}");
            }
            other => panic!("expected Error, got {other:?}"),
        }

        std::fs::remove_dir_all(&dir).ok();
    }
}
