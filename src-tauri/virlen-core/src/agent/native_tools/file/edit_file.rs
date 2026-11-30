//! `edit_file` 工具（原生）— 基于 `edits` 数组的精确替换（含 expected_hash 冲突检测）。
//!
//! 文本里有「N block(s) / M replacement(s) / K lines in file」，`uiData` 因此也带
//! `blockCount` / `replacedCount` / `lineCount`：界面不必去解析那句话，也不用自己再统计一遍。

use crate::agent::native_tools::common::{arg_str, resolve_safe_path};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use crate::file_ops;
use serde_json::{json, Value};

struct EditFile;

/// 单块编辑的落地位置（1-based 行号 + 上下文，供界面做差异渲染）
struct EditBlock {
    old_start_line: usize,
    old_end_line: usize,
    new_end_line: usize,
    old_string: String,
    new_string: String,
    replaced_count: usize,
}

impl EditBlock {
    fn to_ui(&self) -> Value {
        json!({
            "oldStartLine": self.old_start_line,
            "oldEndLine": self.old_end_line,
            "newEndLine": self.new_end_line,
            "oldString": self.old_string,
            "newString": self.new_string,
            "replacedCount": self.replaced_count,
        })
    }
}

/// 编辑结果：文件级统计 + 每块的落地位置
struct EditFileData {
    full_path: String,
    hash10: String,
    line_count: usize,
    edits: Vec<EditBlock>,
}

impl ToolSpec for EditFile {
    type Data = EditFileData;

    fn present(data: &EditFileData) -> Presenter {
        let replaced_total: usize = data.edits.iter().map(|e| e.replaced_count).sum();
        Presenter {
            text: format!(
                "✅ File edited: {}\n  - Edits: {} block(s) ({} replacement(s) total)\n  - {} lines in file\n  - hash10: {}",
                data.full_path,
                data.edits.len(),
                replaced_total,
                data.line_count,
                data.hash10
            ),
            ui_data: Some(json!({
                "fullPath": data.full_path,
                "hash10": data.hash10,
                "lineCount": data.line_count,
                "blockCount": data.edits.len(),
                "replacedCount": replaced_total,
                "edits": data.edits.iter().map(EditBlock::to_ui).collect::<Vec<_>>(),
            })),
        }
    }
}

pub(crate) async fn edit_file_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<EditFile>(execute(ctx, args).await))
}

async fn execute(ctx: &NativeToolCtx<'_>, args: &Value) -> ToolOutcome<EditFileData> {
    let path = arg_str(args, "path").unwrap_or_default();
    let full_path = match resolve_safe_path(&path, "w", ctx.security) {
        Ok(p) => p,
        Err(e) => {
            return ToolOutcome::Fail(
                ToolFailure::new("edit_failed", e).with_ui(json!({ "path": path })),
            )
        }
    };
    let expected_hash = arg_str(args, "expected_hash").unwrap_or_default();

    // edits 是唯一入口：必填且不能为空数组
    let edits_arr = match args.get("edits").and_then(|v| v.as_array()) {
        Some(arr) => arr,
        None => {
            return ToolOutcome::Fail(ToolFailure::new(
                "invalid_argument",
                "Missing required parameter: \"edits\" (array)",
            ))
        }
    };
    if edits_arr.is_empty() {
        return ToolOutcome::Fail(ToolFailure::new(
            "invalid_argument",
            "\"edits\" must be a non-empty array",
        ));
    }

    // 解析 edits 数组
    let mut edits: Vec<file_ops::EditEntry> = Vec::with_capacity(edits_arr.len());
    for (i, e) in edits_arr.iter().enumerate() {
        let old_string = e
            .get("old_string")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let new_string = e
            .get("new_string")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let replace_count = e
            .get("replace_count")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .unwrap_or(1);
        if old_string.is_empty() {
            return ToolOutcome::Fail(ToolFailure::new(
                "invalid_argument",
                format!("Edit #{}: old_string is required and cannot be empty", i + 1),
            ));
        }
        edits.push(file_ops::EditEntry {
            old_string,
            new_string,
            replace_count,
        });
    }

    let full_path_c = full_path.clone();
    let result = match tokio::task::spawn_blocking(move || {
        file_ops::edit_file_multi(&full_path_c, &edits, &expected_hash)
    })
    .await
    {
        Ok(Ok(r)) => r,
        Ok(Err(msg)) => {
            return ToolOutcome::Fail(
                ToolFailure::new("edit_failed", format!("Error: edit failed — {}", msg))
                    .with_ui(json!({ "path": full_path })),
            )
        }
        Err(e) => {
            return ToolOutcome::Fail(ToolFailure::new(
                "edit_failed",
                format!("Task join error: {}", e),
            ))
        }
    };

    let blocks: Vec<EditBlock> = result
        .edits
        .iter()
        .map(|e| {
            let old_line_count = e.old_string_context.split('\n').count();
            let new_line_count = e.new_string_context.split('\n').count();
            EditBlock {
                old_start_line: e.old_start_line,
                old_end_line: e.old_start_line + old_line_count - 1,
                new_end_line: e.old_start_line + new_line_count - 1,
                old_string: e.old_string_context.clone(),
                new_string: e.new_string_context.clone(),
                replaced_count: e.replaced_count,
            }
        })
        .collect();

    ToolOutcome::Data(EditFileData {
        full_path,
        hash10: result.hash10,
        line_count: result.line_count,
        edits: blocks,
    })
}
