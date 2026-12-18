//! `file_info` 工具（原生）— 返回文件/目录的存在性、类型、大小与访问/修改时间。
//!
//! 路径不存在是一个**失败**（以前是「内容是 Error 的成功」）：模型会据此决定下一步，
//! 界面也不该把它画成绿色。

use crate::agent::native_tools::common::{arg_str, resolve_safe_path};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, input_str, path_failure, ui_bool, ui_i64, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use serde_json::{json, Value};

use super::common::{format_size, format_system_time};

pub(crate) struct FileInfo;

/// 结果：绝对路径 + 类型/大小/时间（文本用可读串，`uiData` 用毫秒时间戳）
pub(crate) struct FileInfoData {
    path: String,
    is_directory: bool,
    size: u64,
    atime: String,
    mtime: String,
    atime_ms: Option<u64>,
    mtime_ms: Option<u64>,
}

impl ToolSpec for FileInfo {
    type Data = FileInfoData;

    fn present(data: &FileInfoData) -> Presenter {
        let mut lines = vec![
            data.path.clone(),
            format!(
                "  Type: {}",
                if data.is_directory {
                    "Directory"
                } else {
                    "File"
                }
            ),
            format!("  Size: {}", format_size(data.size as usize)),
        ];
        if !data.atime.is_empty() {
            lines.push(format!("  Accessed: {}", data.atime));
        }
        if !data.mtime.is_empty() {
            lines.push(format!("  Modified: {}", data.mtime));
        }

        Presenter {
            text: lines.join("\n"),
            ui_data: Some(json!({
                "path": data.path,
                "isDirectory": data.is_directory,
                "sizeBytes": data.size,
                "atimeMs": data.atime_ms,
                "mtimeMs": data.mtime_ms,
            })),
        }
    }
}

/// 每个工具一个：`file_info` 摘要（`{path} ({dir|file}, {size}, mtime {date})`）
impl ToolDigest for FileInfo {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if let Some(ui) = f.ui_data {
            let ui = Some(ui);
            if f.failed {
                let kind = ui_str(ui, "errorKind")?;
                let path = ui_str(ui, "path")
                    .or_else(|| input_str(f.input, "path"))
                    .unwrap_or("");
                return Some(path_failure(f, path, kind));
            }
            let path = ui_str(ui, "path")?;
            let kind = if ui_bool(ui, "isDirectory").unwrap_or(false) {
                "dir"
            } else {
                "file"
            };
            let size = format_size(ui_i64(ui, "sizeBytes").unwrap_or(0).max(0) as usize);
            let mtime = ui_i64(ui, "mtimeMs")
                .and_then(chrono::DateTime::<chrono::Utc>::from_timestamp_millis)
                .map(|dt| {
                    dt.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                });
            return Some(match mtime {
                Some(t) => format!("{} ({}, {}, mtime {})", path, kind, size, t),
                None => format!("{} ({}, {})", path, kind, size),
            });
        }
        if f.failed {
            return None;
        }
        input_str(f.input, "path").map(str::to_string)
    }
}

/// `SystemTime` → 毫秒时间戳（纪元之前 / 溢出 → None，界面就不显示这一行）
fn epoch_ms(t: std::io::Result<std::time::SystemTime>) -> Option<u64> {
    t.ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
}

pub(crate) async fn file_info_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<FileInfo>(execute(ctx, args).await))
}

async fn execute(ctx: &NativeToolCtx<'_>, args: &Value) -> ToolOutcome<FileInfoData> {
    let path = arg_str(args, "path").unwrap_or_default();
    let full_path = match resolve_safe_path(&path, "r", ctx.security) {
        Ok(p) => p,
        Err(e) => return ToolOutcome::Fail(ToolFailure::new("info_failed", e)),
    };

    if !std::path::Path::new(&full_path).exists() {
        return ToolOutcome::Fail(
            ToolFailure::new(
                "not_found",
                format!("Error: path does not exist — {}", full_path),
            )
            .with_ui(json!({ "path": full_path })),
        );
    }

    let metadata = match std::fs::metadata(&full_path) {
        Ok(m) => m,
        Err(e) => {
            return ToolOutcome::Fail(
                ToolFailure::new(
                    "info_failed",
                    format!("Error: failed to get file info — {}", e),
                )
                .with_ui(json!({ "path": full_path })),
            )
        }
    };

    ToolOutcome::Data(FileInfoData {
        is_directory: metadata.is_dir(),
        size: metadata.len(),
        atime: metadata
            .accessed()
            .ok()
            .map(format_system_time)
            .unwrap_or_default(),
        mtime: metadata
            .modified()
            .ok()
            .map(format_system_time)
            .unwrap_or_default(),
        atime_ms: epoch_ms(metadata.accessed()),
        mtime_ms: epoch_ms(metadata.modified()),
        path: full_path,
    })
}
