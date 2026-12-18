//! `memory_write` 工具（原生）— 写入一条长期记忆（`detail` 非空 → 详情落专用知识库）。

use crate::agent::memory::tools::{run_write, WriteRequest};
use crate::agent::native_tools::common::arg_str;
use crate::agent::native_tools::summary::{ToolCallFacts, ToolDigest, clip_head, ui_str};
use crate::agent::native_tools::{NativeToolCtx, NativeToolOutcome};
use serde_json::Value;

use super::common::{deps, to_outcome};

/// 工具标记（无字段）：`digest` 挂在它身上
pub(crate) struct MemoryWrite;

impl ToolDigest for MemoryWrite {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        let ui = f.ui_data?;
        let ui = Some(ui);
        let id = ui_str(ui, "memoryId")?;
        let summary = ui_str(ui, "summary").unwrap_or("");
        Some(format!("{} ({})", id, clip_head(summary, 60)))
    }
}

pub(crate) async fn memory_write_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    let summary = arg_str(args, "summary").unwrap_or_default();
    let kind = arg_str(args, "kind").unwrap_or_default();
    let level = arg_str(args, "level");
    let detail = arg_str(args, "detail");
    // 选填：不传 = 当前工作目录（见 `scope::scope_for_write`）
    let project_path = arg_str(args, "project_path");

    let out = run_write(
        &deps(ctx),
        WriteRequest {
            summary: &summary,
            kind: &kind,
            level: level.as_deref(),
            detail: detail.as_deref(),
            project_path: project_path.as_deref(),
        },
    )
    .await?;
    Ok(to_outcome(out))
}
