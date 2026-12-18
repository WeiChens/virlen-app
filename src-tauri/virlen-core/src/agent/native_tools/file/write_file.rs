//! `write_file` 工具（原生）— 全量写入（覆写或创建），返回 hash10 与行/字节统计。
//!
//! `text` 里说的是「创建」还是「覆写」，`uiData` 就必须把 `existed` 一起给出来 ——
//! 界面不能靠解析英文句子判断这件事。

use crate::agent::native_tools::common::{arg_str, resolve_safe_path};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, input_str, path_failure, ui_bool, ui_i64, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use crate::file_ops;
use serde_json::{json, Value};

use super::common::format_size;

pub(crate) struct WriteFile;

/// 写入结果：全量统计 + 是否覆写
pub(crate) struct WriteFileData {
    full_path: String,
    hash10: String,
    line_count: usize,
    byte_size: usize,
    existed: bool,
}

impl ToolSpec for WriteFile {
    type Data = WriteFileData;

    fn present(data: &WriteFileData) -> Presenter {
        let action = if data.existed {
            "File overwritten"
        } else {
            "File created"
        };
        Presenter {
            text: format!(
                "{} ({}): {}\nhash10: {}",
                action,
                format_size(data.byte_size),
                data.full_path,
                data.hash10
            ),
            ui_data: Some(json!({
                "hash10": data.hash10,
                "fullPath": data.full_path,
                "lineCount": data.line_count,
                "byteSize": data.byte_size,
                "existed": data.existed,
            })),
        }
    }
}

impl ToolDigest for WriteFile {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if let Some(ui) = f.ui_data {
            let ui = Some(ui);
            let path = ui_str(ui, "fullPath")
                .or_else(|| input_str(f.input, "path"))
                .unwrap_or("?");
            if f.failed {
                let kind = ui_str(ui, "errorKind")?;
                return Some(path_failure(f, path, kind));
            }
            let action = if ui_bool(ui, "existed").unwrap_or(false) {
                "overwrote"
            } else {
                "created"
            };
            let lines = ui_i64(ui, "lineCount").unwrap_or(0);
            let size = format_size(ui_i64(ui, "byteSize").unwrap_or(0).max(0) as usize);
            return Some(format!("{} ({}, {} lines, {})", path, action, lines, size));
        }
        if f.failed {
            return None;
        }
        input_str(f.input, "path").map(str::to_string)
    }
}

pub(crate) async fn write_file_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<WriteFile>(execute(ctx, args).await))
}

async fn execute(ctx: &NativeToolCtx<'_>, args: &Value) -> ToolOutcome<WriteFileData> {
    let path = arg_str(args, "path").unwrap_or_default();
    let full_path = match resolve_safe_path(&path, "w", ctx.security) {
        Ok(p) => p,
        Err(e) => {
            return ToolOutcome::Fail(
                ToolFailure::new("write_failed", e).with_ui(json!({ "path": path })),
            )
        }
    };
    let content = arg_str(args, "content").unwrap_or_default();

    let full_path_c = full_path.clone();
    let content_c = content.clone();
    let result = match tokio::task::spawn_blocking(move || file_ops::write_file(&full_path_c, &content_c))
        .await
    {
        Ok(Ok(r)) => r,
        Ok(Err(e)) => {
            return ToolOutcome::Fail(
                ToolFailure::new("write_failed", format!("Error: failed to write file — {}", e))
                    .with_ui(json!({ "path": full_path })),
            )
        }
        Err(e) => {
            return ToolOutcome::Fail(ToolFailure::new(
                "write_failed",
                format!("Task join error: {}", e),
            ))
        }
    };

    ToolOutcome::Data(WriteFileData {
        full_path,
        hash10: result.hash10,
        line_count: result.line_count,
        byte_size: result.byte_size,
        existed: result.existed,
    })
}
