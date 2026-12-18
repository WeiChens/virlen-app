//! `delete_file` 工具（原生）— 删除文件/目录（移至系统回收站），支持单个 `path` 或 `paths` 数组。
//!
//! 全部失败走 `Error` 通道（以前是「内容是 Error 的绿色成功」）：一个都没删掉，界面不能显示成功。

use crate::agent::native_tools::common::{arg_str, arg_str_array, resolve_safe_path};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, input_paths, ui_arr, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use serde_json::{json, Value};

pub(crate) struct DeleteFile;

/// 删除结果：成功名单 + 失败原因（两者都要下发给界面，文本里已经同时说了）
pub(crate) struct DeleteFileData {
    deleted: Vec<String>,
    errors: Vec<String>,
}

impl DeleteFileData {
    fn render_text(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if self.deleted.len() == 1 {
            parts.push(format!("Moved to trash: {}", self.deleted[0]));
        } else if self.deleted.len() > 1 {
            let list = self
                .deleted
                .iter()
                .map(|p| format!("  - {}", p))
                .collect::<Vec<_>>()
                .join("\n");
            parts.push(format!(
                "Moved {} item(s) to trash:\n{}",
                self.deleted.len(),
                list
            ));
        }
        if !self.errors.is_empty() {
            let list = self
                .errors
                .iter()
                .map(|e| format!("  - {}", e))
                .collect::<Vec<_>>()
                .join("\n");
            parts.push(format!(
                "Failed to delete {} item(s):\n{}",
                self.errors.len(),
                list
            ));
        }
        parts.join("\n")
    }
}

impl ToolSpec for DeleteFile {
    type Data = DeleteFileData;

    fn present(data: &DeleteFileData) -> Presenter {
        Presenter {
            text: data.render_text(),
            ui_data: Some(json!({ "deleted": data.deleted, "errors": data.errors })),
        }
    }
}

impl ToolDigest for DeleteFile {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if let Some(ui) = f.ui_data {
            let ui = Some(ui);
            let deleted: Vec<&str> = ui_arr(ui, "deleted").iter().filter_map(Value::as_str).collect();
            let errors: Vec<&str> = ui_arr(ui, "errors").iter().filter_map(Value::as_str).collect();
            let mut parts: Vec<String> = Vec::new();
            if !deleted.is_empty() {
                parts.push(format!("{} deleted: {}", deleted.len(), deleted.join(", ")));
            }
            if !errors.is_empty() {
                if deleted.is_empty() && f.failed {
                    if let Some(kind) = ui_str(ui, "errorKind") {
                        return Some(format!("{}: {}", kind, errors.join("; ")));
                    }
                }
                parts.push(format!("failed: {}", errors.join("; ")));
            }
            if !parts.is_empty() {
                return Some(parts.join("; "));
            }
            return None;
        }
        if f.failed {
            return None;
        }
        let paths = input_paths(f.input);
        if paths.is_empty() {
            None
        } else {
            Some(paths.join(", "))
        }
    }
}

pub(crate) async fn delete_file_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<DeleteFile>(execute(ctx, args).await))
}

async fn execute(ctx: &NativeToolCtx<'_>, args: &Value) -> ToolOutcome<DeleteFileData> {
    // 兼容单个 path 与多个 paths；过滤空字符串
    let mut raw_paths = arg_str_array(args, "paths");
    if raw_paths.is_empty() {
        if let Some(p) = arg_str(args, "path") {
            if !p.trim().is_empty() {
                raw_paths.push(p);
            }
        }
    }

    if raw_paths.is_empty() {
        return ToolOutcome::Fail(ToolFailure::new(
            "invalid_argument",
            "Error: no path to delete was provided (use a \"paths\" array, or a single \"path\" string)",
        ));
    }

    // 先解析安全路径，单个路径解析失败不影响其他路径
    let mut full_paths: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();
    for p in &raw_paths {
        match resolve_safe_path(p, "w", ctx.security) {
            Ok(fp) => full_paths.push(fp),
            Err(e) => errors.push(format!("{} — {}", p, e)),
        }
    }

    let mut deleted: Vec<String> = Vec::new();

    for full_path in &full_paths {
        if !std::path::Path::new(full_path).exists() {
            errors.push(format!("Path does not exist — {}", full_path));
            continue;
        }

        let full_path_c = full_path.clone();
        match tokio::task::spawn_blocking(move || trash::delete(&full_path_c)).await {
            Ok(Ok(_)) => deleted.push(full_path.clone()),
            Ok(Err(e)) => errors.push(format!("{} — {}", full_path, e)),
            Err(e) => errors.push(format!("{} — Task join error: {}", full_path, e)),
        }
    }

    let data = DeleteFileData { deleted, errors };
    // 一个都没删掉 → 工具级失败（文本与部分成功时完全一致，只是通道不同）
    if data.deleted.is_empty() {
        return ToolOutcome::Fail(
            ToolFailure::new("delete_failed", data.render_text())
                .with_ui(json!({ "errors": data.errors })),
        );
    }
    ToolOutcome::Data(data)
}
