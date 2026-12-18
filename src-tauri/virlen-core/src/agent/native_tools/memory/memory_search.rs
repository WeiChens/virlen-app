//! `memory_search` 工具（原生）— 检索长期记忆（FTS5 trigram；短查询回退 LIKE）。

use crate::agent::memory::tools::run_search;
use crate::agent::native_tools::common::{arg_i64, arg_str};
use crate::agent::native_tools::summary::{ToolCallFacts, ToolDigest, ui_i64, ui_str};
use crate::agent::native_tools::{NativeToolCtx, NativeToolOutcome};
use serde_json::Value;

use super::common::{deps, to_outcome};

/// 工具标记（无字段）：`digest` 挂在它身上
pub(crate) struct MemorySearch;

impl ToolDigest for MemorySearch {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        let ui = f.ui_data?;
        let query = ui_str(Some(ui), "query")?;
        let count = ui_i64(Some(ui), "count")?;
        Some(format!("\"{}\" → {} memories", query, count))
    }
}

pub(crate) async fn memory_search_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    let query = arg_str(args, "query").unwrap_or_default();
    let level = arg_str(args, "level");
    let kind = arg_str(args, "kind");
    let limit = arg_i64(args, "limit");

    let out = run_search(
        &deps(ctx),
        &query,
        level.as_deref(),
        kind.as_deref(),
        limit,
    )
    .await?;
    Ok(to_outcome(out))
}
