//! `copy_move_file` 工具（原生）— 移动（rename，跨设备自动降级 copy+remove）或复制文件。
//! 目录仅支持 move 模式。
//!
//! 三种「看起来像结果」的拒绝（源不存在 / 目标已存在 / 不支持复制目录）全部走 `Error` 通道：
//! 它们以前是「内容是 Error 的成功」，界面会渲染成绿色。

use crate::agent::native_tools::common::{arg_str, resolve_safe_path};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, input_str, path_failure, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use serde_json::{json, Value};

use super::common::ensure_parent_dir;

pub(crate) struct CopyMoveFile;

/// 结果：模式 + 两端路径 + 是否目录（文本的两处措辞都由这几个字段决定）
pub(crate) struct CopyMoveData {
    mode: &'static str,
    source: String,
    destination: String,
    is_directory: bool,
}

impl ToolSpec for CopyMoveFile {
    type Data = CopyMoveData;

    fn present(data: &CopyMoveData) -> Presenter {
        let text = if data.mode == "move" {
            let type_str = if data.is_directory { "directory" } else { "file" };
            format!(
                "Moved {}: {}\n   -> {}",
                type_str, data.source, data.destination
            )
        } else {
            format!("File copied: {}\n   -> {}", data.source, data.destination)
        };
        Presenter {
            text,
            ui_data: Some(json!({
                "mode": data.mode,
                "source": data.source,
                "destination": data.destination,
                "isDirectory": data.is_directory,
            })),
        }
    }
}

impl ToolDigest for CopyMoveFile {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if let Some(ui) = f.ui_data {
            let ui = Some(ui);
            if f.failed {
                let kind = ui_str(ui, "errorKind")?;
                let path = ui_str(ui, "path").unwrap_or("");
                return Some(path_failure(f, path, kind));
            }
            let mode = ui_str(ui, "mode").unwrap_or("move");
            let source = ui_str(ui, "source").unwrap_or("?");
            let dest = ui_str(ui, "destination").unwrap_or("?");
            return Some(format!("{} {} → {}", mode, source, dest));
        }
        if f.failed {
            return None;
        }
        let source = input_str(f.input, "source")?;
        let dest = input_str(f.input, "destination")?;
        let mode = input_str(f.input, "mode").unwrap_or("move");
        Some(format!("{} {} → {}", mode, source, dest))
    }
}

pub(crate) async fn copy_move_file_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<CopyMoveFile>(execute(ctx, args).await))
}

fn fail(code: &'static str, text: String, path: &str) -> ToolFailure {
    ToolFailure::new(code, text).with_ui(json!({ "path": path }))
}

async fn execute(ctx: &NativeToolCtx<'_>, args: &Value) -> ToolOutcome<CopyMoveData> {
    let source = arg_str(args, "source").unwrap_or_default();
    let dest = arg_str(args, "destination").unwrap_or_default();
    let mode = arg_str(args, "mode").unwrap_or_else(|| "move".to_string());

    let source_path = match resolve_safe_path(&source, "r", ctx.security) {
        Ok(p) => p,
        Err(e) => return ToolOutcome::Fail(fail("move_failed", e, &source)),
    };
    let dest_path = match resolve_safe_path(&dest, "w", ctx.security) {
        Ok(p) => p,
        Err(e) => return ToolOutcome::Fail(fail("move_failed", e, &dest)),
    };

    if !std::path::Path::new(&source_path).exists() {
        return ToolOutcome::Fail(fail(
            "not_found",
            format!("Error: source path does not exist — {}", source_path),
            &source_path,
        ));
    }
    if std::path::Path::new(&dest_path).exists() {
        return ToolOutcome::Fail(fail(
            "already_exists",
            format!(
                "Error: destination path already exists — {}; delete it first or pick another path",
                dest_path
            ),
            &dest_path,
        ));
    }

    let is_dir = std::fs::metadata(&source_path)
        .map(|m| m.is_dir())
        .unwrap_or(false);

    if mode == "move" {
        match std::fs::rename(&source_path, &dest_path) {
            Ok(_) => {}
            Err(e) => {
                // rename 跨设备会失败，此时尝试 copy+remove（仅文件）
                let cross_device = matches!(
                    e.raw_os_error(),
                    Some(18) | Some(17) // Unix EXDEV / Windows ERROR_NOT_SAME_DEVICE
                );
                if cross_device && !is_dir {
                    if let Err(msg) = ensure_parent_dir(&dest_path) {
                        return ToolOutcome::Fail(fail("move_failed", msg, &dest_path));
                    }
                    if let Err(e) = std::fs::copy(&source_path, &dest_path) {
                        return ToolOutcome::Fail(fail(
                            "move_failed",
                            format!("Error: move failed — {}", e),
                            &source_path,
                        ));
                    }
                    if let Err(e) = std::fs::remove_file(&source_path) {
                        return ToolOutcome::Fail(fail(
                            "move_failed",
                            format!("Error: move failed (cleaning up the source file) — {}", e),
                            &source_path,
                        ));
                    }
                } else {
                    return ToolOutcome::Fail(fail(
                        "move_failed",
                        format!("Error: move failed — {}", e),
                        &source_path,
                    ));
                }
            }
        }
        return ToolOutcome::Data(CopyMoveData {
            mode: "move",
            source: source_path,
            destination: dest_path,
            is_directory: is_dir,
        });
    }

    if is_dir {
        return ToolOutcome::Fail(fail(
            "unsupported",
            "Error: copying directories is not supported yet; use the move mode to move a directory, or copy the files inside it one by one".to_string(),
            &source_path,
        ));
    }
    if let Err(msg) = ensure_parent_dir(&dest_path) {
        return ToolOutcome::Fail(fail("copy_failed", msg, &dest_path));
    }
    if let Err(e) = std::fs::copy(&source_path, &dest_path) {
        return ToolOutcome::Fail(fail(
            "copy_failed",
            format!("Error: copy failed — {}", e),
            &source_path,
        ));
    }
    ToolOutcome::Data(CopyMoveData {
        mode: "copy",
        source: source_path,
        destination: dest_path,
        is_directory: false,
    })
}
