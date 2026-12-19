//! `read_file` 工具（原生）— 读取单个文件或 `paths` 批量读取，带行范围。
//!
//! 结构：`execute`（读盘 + 算窗口）→ [`ReadFileData`] → [`ToolSpec::present`] 出两套投影。
//! `uiData` 额外带 `truncated` / `remainingLines`：模型侧那句「还有 N 行未显示」必须同样能被界面
//! 读到，而 `uiData` 会落库，所以只放**窗口正文 + 统计**，不塞整份文件。

use crate::agent::native_tools::common::{
    arg_bool, arg_i64, arg_str, arg_str_array, resolve_safe_path,
};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, input_i64, input_paths, input_str, path_failure, ui_arr, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use crate::file_ops;
use serde_json::{json, Value};

use super::common::format_size;

/// 窗口参数（已归一：`max_lines` 缺省 2000、`start_line` 缺省 1）
#[derive(Debug, Clone, Copy)]
struct ReadWindow {
    max_lines: usize,
    start_line: usize,
    /// `show_line_numbers: true` 时给模型的正文每行前缀 `{行号}:`（`uiData` 里的 `content` 保持原文）
    show_line_numbers: bool,
}

/// 一个文件的读取结果 — 窗口正文 + 截断参数 + 全量统计，足够重建两个投影。
struct ReadFileEntry {
    full_path: String,
    /// 窗口正文（不含 header）
    content: String,
    hash10: String,
    /// `file_ops` 口径（`lines().count()`，不计末尾空行）；界面沿用它
    line_count: usize,
    byte_size: usize,
    /// 按 `\n` 切分的行数 —— header 的「total N lines」用它，与窗口切分同口径
    total_lines: usize,
    /// 窗口首行（1-based）
    start_line: usize,
    /// 窗口末行（1-based）
    end_line: usize,
    truncated: bool,
    remaining_lines: usize,
    /// 模型侧正文是否带 `{行号}:` 前缀（界面读 `uiData.content`，保持原始行）
    show_line_numbers: bool,
}

impl ReadFileEntry {
    fn to_ui(&self) -> Value {
        json!({
            "content": self.content,
            "hash10": self.hash10,
            "line_count": self.line_count,
            "byte_size": self.byte_size,
            "fullPath": self.full_path,
            "startLine": self.start_line,
            "endLine": self.end_line,
            // 与模型侧文本 `total N lines` 同口径（`line_count` 是 lines().count()，差 1）
            "totalLines": self.total_lines,
            "truncated": self.truncated,
            "remainingLines": self.remaining_lines,
        })
    }

    fn render_text(&self) -> String {
        // ⚠️ 这里**不放 emoji 前缀**：\`uiData\` 已经是同一份事实的另一份投影，界面不需要靠字符认标题；
        // 而 emoji 在 BPE 里没有任何 token / merge（\`📄\` 要 4 字节 4 token），每个前缀都是白烧。
        let mut header = vec![
            format!("File: {}", self.full_path),
            format!("{} lines / {}", self.total_lines, format_size(self.byte_size)),
            format!("hash10: {}", self.hash10),
            format!(
                "Showing: lines {}-{} (total {} lines)",
                self.start_line, self.end_line, self.total_lines
            ),
        ];
        if self.start_line > 1 {
            header.push(format!("Tip: use start_line={} to read more", self.end_line + 1));
        }
        if self.truncated {
            header.push(format!(
                "Tip: content truncated, {} lines remaining. Use start_line={} to read more",
                self.remaining_lines,
                self.end_line + 1
            ));
        }
        format!("{}\n\n{}", header.join("\n"), self.render_body())
    }

    /// 给模型的正文：`show_line_numbers` 开启时每行前加 `{行号}:`（行号是全文件行号，不是窗口内序号）
    fn render_body(&self) -> String {
        if !self.show_line_numbers || self.content.is_empty() {
            return self.content.clone();
        }
        self.content
            .split('\n')
            .enumerate()
            .map(|(i, line)| format!("{}:{}", self.start_line + i, line))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// 读失败的文件（批量时其余文件照常返回）
struct ReadFileFailure {
    path: String,
    message: String,
}

pub(crate) struct ReadFileData {
    files: Vec<ReadFileEntry>,
    failures: Vec<ReadFileFailure>,
}

impl ReadFileData {
    fn failures_ui(&self) -> Vec<Value> {
        self.failures
            .iter()
            .map(|f| json!({ "path": f.path, "message": f.message }))
            .collect()
    }

    fn failures_text(&self) -> String {
        self.failures
            .iter()
            .map(|f| format!("{} — {}", f.path, f.message))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// 工具标记（无字段）：`present` / `digest` 挂在它身上
pub(crate) struct ReadFile;

impl ToolSpec for ReadFile {
    type Data = ReadFileData;

    fn present(data: &ReadFileData) -> Presenter {
        let mut parts: Vec<String> = Vec::new();
        for (i, file) in data.files.iter().enumerate() {
            if i > 0 {
                parts.push("\n---".to_string());
            }
            parts.push(file.render_text());
        }
        if !data.failures.is_empty() {
            let listed = data
                .failures
                .iter()
                .map(|f| format!("  - {} — {}", f.path, f.message))
                .collect::<Vec<_>>()
                .join("\n");
            parts.push(format!(
                "\n\nFailed to read {} file(s):\n{}",
                data.failures.len(),
                listed
            ));
        }

        let mut ui_data = if data.files.len() == 1 {
            // 单文件 → 保持原有平铺结构（旧消息与组件按这些字段读）
            data.files[0].to_ui()
        } else {
            json!({ "files": data.files.iter().map(ReadFileEntry::to_ui).collect::<Vec<_>>() })
        };
        if !data.failures.is_empty() {
            if let Some(map) = ui_data.as_object_mut() {
                map.insert("failed".into(), Value::Array(data.failures_ui()));
            }
        }

        Presenter {
            text: parts.join("\n"),
            ui_data: Some(ui_data),
        }
    }
}

/// 每个文件一段：`{path} ({start}-{end}, all {total})`
fn format_read_entry(v: &Value) -> String {
    let path = v.get("fullPath").and_then(Value::as_str).unwrap_or("?");
    let start = v.get("startLine").and_then(Value::as_i64);
    let end = v.get("endLine").and_then(Value::as_i64);
    let total = v
        .get("totalLines")
        .and_then(Value::as_i64)
        .or_else(|| v.get("line_count").and_then(Value::as_i64));
    match (start, end, total) {
        (Some(s), Some(e), Some(t)) => format!("{} ({}-{}, all {})", path, s, e, t),
        (Some(s), Some(e), None) => format!("{} ({}-{})", path, s, e),
        _ => path.to_string(),
    }
}

impl ToolDigest for ReadFile {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if let Some(ui) = f.ui_data {
            let ui = Some(ui);
            if f.failed {
                let kind = ui_str(ui, "errorKind").unwrap_or("read_failed");
                let failed = ui_arr(ui, "failed");
                if !failed.is_empty() {
                    let mut parts: Vec<String> = Vec::new();
                    if let Some(files) = ui.and_then(|u| u.get("files")).and_then(Value::as_array) {
                        for file in files {
                            parts.push(format_read_entry(file));
                        }
                    }
                    for item in failed {
                        let path = ui_str(Some(item), "path").unwrap_or("?");
                        parts.push(format!("failed: {} ({})", path, kind));
                    }
                    return Some(parts.join("; "));
                }
                let path = ui_str(ui, "path")
                    .or_else(|| ui_str(ui, "fullPath"))
                    .or_else(|| input_str(f.input, "path"))
                    .unwrap_or("?");
                return Some(path_failure(f, path, kind));
            }
            let mut parts: Vec<String> = Vec::new();
            if let Some(files) = ui.and_then(|u| u.get("files")).and_then(Value::as_array) {
                for file in files {
                    parts.push(format_read_entry(file));
                }
            } else if let Some(entry) = ui.filter(|u| u.get("fullPath").is_some()) {
                parts.push(format_read_entry(entry));
            }
            if parts.is_empty() {
                return None;
            }
            for item in ui_arr(ui, "failed") {
                let path = ui_str(Some(item), "path").unwrap_or("?");
                parts.push(format!("failed: {} (read_failed)", path));
            }
            return Some(parts.join("; "));
        }
        if f.failed {
            return None;
        }
        // 老消息没有 ui_data：退到只用入参
        let paths = input_paths(f.input);
        if paths.is_empty() {
            return None;
        }
        let has_range = f.input.get("start_line").is_some() || f.input.get("max_lines").is_some();
        if !has_range {
            return Some(paths.join("; "));
        }
        let start = input_i64(f.input, "start_line").unwrap_or(1).max(1);
        let max_lines = input_i64(f.input, "max_lines").filter(|n| *n > 0).unwrap_or(2000);
        // 饱和加法：老消息里的入参可能被手改成天文数字，debug 构建下 `start + max_lines - 1` 会溢出 panic
        let end = start.saturating_add(max_lines - 1);
        Some(
            paths
                .iter()
                .map(|p| format!("{} ({}-{})", p, start, end))
                .collect::<Vec<_>>()
                .join("; "),
        )
    }
}

/// 读单个文件并算好窗口；失败返回模型侧原句（批量时由调用方汇总）
async fn read_single_file(
    ctx: &NativeToolCtx<'_>,
    path: &str,
    window: ReadWindow,
) -> Result<ReadFileEntry, String> {
    let full_path = resolve_safe_path(path, "r", ctx.security)?;
    let full_path_c = full_path.clone();
    let result = tokio::task::spawn_blocking(move || file_ops::read_file(&full_path_c))
        .await
        .map_err(|e| format!("Task join error: {}", e))?
        .map_err(|e| format!("Error: failed to read file — {}", e))?;

    let lines: Vec<&str> = result.content.split('\n').collect();
    let total_lines = lines.len();
    let start_idx = (window.start_line - 1).min(total_lines);
    let end_idx = (start_idx + window.max_lines).min(total_lines);

    let start_line = start_idx + 1;
    let end_line = end_idx;

    Ok(ReadFileEntry {
        full_path,
        content: lines[start_idx..end_idx].join("\n"),
        hash10: result.hash10,
        line_count: result.line_count,
        byte_size: result.byte_size,
        total_lines,
        start_line,
        end_line,
        truncated: end_line < total_lines,
        remaining_lines: total_lines - end_idx,
        show_line_numbers: window.show_line_numbers,
    })
}

fn window_from(args: &Value) -> ReadWindow {
    // 缺失或 <= 0 时取 2000（与契约里的默认值一致）
    let max_lines = match arg_i64(args, "max_lines") {
        Some(n) if n > 0 => n as usize,
        _ => 2000,
    };
    ReadWindow {
        max_lines,
        start_line: arg_i64(args, "start_line").unwrap_or(1).max(1) as usize,
        // 缺省关闭；只有显式 `show_line_numbers: true` 才给模型加 `{行号}:` 前缀
        show_line_numbers: arg_bool(args, "show_line_numbers").unwrap_or(false),
    }
}

pub(crate) async fn read_file_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    let window = window_from(args);
    Ok(project::<ReadFile>(execute(ctx, args, window).await))
}

async fn execute(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
    window: ReadWindow,
) -> ToolOutcome<ReadFileData> {
    // 支持 paths 数组（批量读取多个文件）
    let paths = arg_str_array(args, "paths");
    if !paths.is_empty() {
        let mut data = ReadFileData {
            files: Vec::new(),
            failures: Vec::new(),
        };
        for path in &paths {
            match read_single_file(ctx, path, window).await {
                Ok(entry) => data.files.push(entry),
                Err(message) => data.failures.push(ReadFileFailure {
                    path: path.clone(),
                    message,
                }),
            }
        }
        // 一个都没读成 → 工具级失败；失败侧也带结构化字段（界面才能按路径本地化）
        if data.files.is_empty() {
            let text = data.failures_text();
            let ui = json!({ "failed": data.failures_ui() });
            return ToolOutcome::Fail(ToolFailure::new("read_failed", text).with_ui(ui));
        }
        return ToolOutcome::Data(data);
    }

    // 单文件路径（向后兼容）
    let path = arg_str(args, "path").unwrap_or_default();
    if path.is_empty() {
        return ToolOutcome::Fail(ToolFailure::new(
            "invalid_argument",
            "Missing required parameter: \"path\" or \"paths\"",
        ));
    }
    match read_single_file(ctx, &path, window).await {
        Ok(entry) => ToolOutcome::Data(ReadFileData {
            files: vec![entry],
            failures: Vec::new(),
        }),
        Err(message) => {
            ToolOutcome::Fail(ToolFailure::new("read_failed", message).with_ui(json!({ "path": path })))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::bridge::AgentBridgeState;
    use crate::agent::cancellation::CancellationToken;
    use crate::agent::event_sink::TestEventSink;
    use crate::agent::native_tools::execute_native_tool;
    use crate::agent::native_tools::test_util::test_security_bare;

    async fn run(dir: &std::path::Path, args: Value) -> NativeToolOutcome {
        let sec = test_security_bare(&dir.to_string_lossy());
        let sink = TestEventSink::new();
        let bridge = AgentBridgeState::default();
        let cancel = CancellationToken::new();
        let ctx = NativeToolCtx {
            session_id: "s_read",
            tool_call_id: "tc_read",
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
        execute_native_tool(&ctx, "read_file", &args)
            .await
            .expect("read_file 不应返回 Err")
    }

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("virlen_read_{}_{}", tag, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn value_of(outcome: NativeToolOutcome) -> (String, Value) {
        match outcome {
            NativeToolOutcome::Value { content, ui_data } => {
                (content, ui_data.expect("成功应带 uiData"))
            }
            other => panic!("expected Value, got {other:?}"),
        }
    }

    /// 两套投影必须同源：文本说「还有 N 行」，`uiData` 就必须有 `remainingLines`
    #[tokio::test]
    async fn truncated_window_is_reported_in_both_projections() {
        let dir = tmp_dir("trunc");
        let file = dir.join("ten.txt");
        std::fs::write(&file, "l1\nl2\nl3\nl4\nl5\nl6\nl7\nl8\nl9\nl10").unwrap();

        let (text, ui) =
            value_of(run(&dir, json!({ "path": file.to_string_lossy(), "max_lines": 3 })).await);

        assert!(text.contains("content truncated, 7 lines remaining"), "text: {text}");
        assert_eq!(ui["startLine"], json!(1));
        assert_eq!(ui["endLine"], json!(3));
        assert_eq!(ui["truncated"], json!(true));
        assert_eq!(ui["remainingLines"], json!(7));
        // 窗口正文只放这 3 行：`uiData` 会落库，整份文件不能进
        assert_eq!(ui["content"], json!("l1\nl2\nl3"));

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 读失败走 Error 通道并保留结构化字段（以前是裸字符串，`uiData` 全丢）
    #[tokio::test]
    async fn read_failure_carries_structured_ui_data() {
        let dir = tmp_dir("fail");
        let missing = dir.join("nope.txt");
        match run(&dir, json!({ "path": missing.to_string_lossy() })).await {
            NativeToolOutcome::Error { content, ui_data } => {
                let ui = ui_data.expect("失败应带 uiData");
                assert_eq!(ui["errorKind"], json!("read_failed"));
                assert_eq!(ui["path"], json!(missing.to_string_lossy()));
                // 模型侧不再出现 `error: error: …` 式的双前缀
                assert!(!content.starts_with("error: "), "content: {content}");
            }
            other => panic!("expected Error, got {other:?}"),
        }
        std::fs::remove_dir_all(&dir).ok();
    }

    /// 批量里部分失败：成功的照常返回，失败的进 `failed`
    #[tokio::test]
    async fn partial_batch_failure_keeps_ok_files() {
        let dir = tmp_dir("batch");
        let ok = dir.join("ok.txt");
        std::fs::write(&ok, "hello\n").unwrap();
        let missing = dir.join("missing.txt");

        let (text, ui) = value_of(
            run(
                &dir,
                json!({ "paths": [ok.to_string_lossy(), missing.to_string_lossy()] }),
            )
            .await,
        );

        assert!(text.contains("Failed to read 1 file(s):"), "text: {text}");
        assert!(ui["fullPath"].as_str().unwrap_or_default().ends_with("ok.txt"));
        let failed = ui["failed"].as_array().expect("应带 failed");
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0]["path"], json!(missing.to_string_lossy()));

        std::fs::remove_dir_all(&dir).ok();
    }

    /// `show_line_numbers: true` → 给模型的正文每行前加 `{行号}:`（行号是全文件行号），
    /// `uiData.content` 保持原始行（界面不重复行号）
    #[tokio::test]
    async fn show_line_numbers_prefixes_lines_with_absolute_numbers() {
        let dir = tmp_dir("numbered");
        let file = dir.join("five.txt");
        std::fs::write(&file, "l1\nl2\nl3\nl4\nl5").unwrap();

        let (text, ui) = value_of(
            run(
                &dir,
                json!({
                    "path": file.to_string_lossy(),
                    "start_line": 3,
                    "max_lines": 2,
                    "show_line_numbers": true
                }),
            )
            .await,
        );

        assert!(text.ends_with("\n\n3:l3\n4:l4"), "text: {text}");
        // 界面读的 content 不被行号污染
        assert_eq!(ui["content"], json!("l3\nl4"));

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 缺省（不传 / false）不带行号前缀
    #[tokio::test]
    async fn line_numbers_are_off_by_default() {
        let dir = tmp_dir("plain");
        let file = dir.join("two.txt");
        std::fs::write(&file, "a\nb").unwrap();

        let (text, _) = value_of(
            run(
                &dir,
                json!({ "path": file.to_string_lossy(), "show_line_numbers": false }),
            )
            .await,
        );
        assert!(text.ends_with("\n\na\nb"), "text: {text}");
        assert!(!text.contains("1:a"), "text: {text}");

        let (text2, _) = value_of(run(&dir, json!({ "path": file.to_string_lossy() })).await);
        assert!(text2.ends_with("\n\na\nb"), "text: {text2}");

        std::fs::remove_dir_all(&dir).ok();
    }

    /// `paths` 批量时每个文件各自按自己的 `start_line` 算行号
    #[tokio::test]
    async fn show_line_numbers_applies_to_each_batched_file() {
        let dir = tmp_dir("numbered_batch");
        let a = dir.join("a.txt");
        let b = dir.join("b.txt");
        std::fs::write(&a, "a1\na2").unwrap();
        std::fs::write(&b, "b1\nb2\nb3").unwrap();

        let (text, ui) = value_of(
            run(
                &dir,
                json!({
                    "paths": [a.to_string_lossy(), b.to_string_lossy()],
                    "start_line": 2,
                    "show_line_numbers": true
                }),
            )
            .await,
        );

        assert!(text.contains("2:a2"), "text: {text}");
        assert!(text.contains("2:b2\n3:b3"), "text: {text}");
        let files = ui["files"].as_array().expect("批量应带 files");
        assert_eq!(files[0]["content"], json!("a2"));
        assert_eq!(files[1]["content"], json!("b2\nb3"));

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 窗口落在 EOF 之后（空正文）时不能凭空多出一行 `N:`
    #[tokio::test]
    async fn show_line_numbers_does_not_invent_lines_for_empty_window() {
        let dir = tmp_dir("numbered_empty");
        let file = dir.join("one.txt");
        std::fs::write(&file, "only").unwrap();

        let (text, ui) = value_of(
            run(
                &dir,
                json!({
                    "path": file.to_string_lossy(),
                    "start_line": 99,
                    "show_line_numbers": true
                }),
            )
            .await,
        );

        assert_eq!(ui["content"], json!(""));
        assert!(text.ends_with("\n\n"), "text: {text}");

        std::fs::remove_dir_all(&dir).ok();
    }
}
