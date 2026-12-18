//! `search_text_in_files` 工具（原生）— 按文件内容（正则）搜索，模型侧输出带 32000 字符截断。
//!
//! 截断只影响**文本**；`uiData` 里 `items`（path / line / text）与 `truncated` 一并给出 ——
//! 以前 `uiData` 只有 `length`，界面拿不到任何命中内容，也看不到「被截断了」。

use crate::agent::native_tools::common::{arg_i64, arg_str, resolve_safe_path};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, input_str, path_failure, rel_path, ui_arr, ui_i64, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// 模型侧输出上限（界面侧不受它约束：`items` 数量本来就由 `max_results` 控制）
const MAX_CHARS: usize = 32000;

pub(crate) struct SearchTextInFiles;

/// 一条命中
struct TextMatch {
    path: String,
    line_number: usize,
    text: String,
}

/// 结果：查询词 + 根目录 + 命中列表
pub(crate) struct SearchTextData {
    query: String,
    display_root: String,
    matches: Vec<TextMatch>,
}

impl ToolSpec for SearchTextInFiles {
    type Data = SearchTextData;

    fn present(data: &SearchTextData) -> Presenter {
        let mut output = format!("{} match(es) for \"{}\":\n", data.matches.len(), data.query);
        let mut shown = 0usize;
        let mut truncated = false;
        for m in &data.matches {
            let line = format!("  {}:{}  {}", m.path, m.line_number, m.text.trim());
            if output.len() + line.len() + 1 > MAX_CHARS {
                output.push_str(&format!(
                    "\n... (truncated, {} total matches)",
                    data.matches.len()
                ));
                truncated = true;
                break;
            }
            output.push_str(&line);
            output.push('\n');
            shown += 1;
        }

        let items: Vec<Value> = data.matches[..shown]
            .iter()
            .map(|m| {
                json!({
                    "path": m.path,
                    "line": m.line_number,
                    "text": m.text,
                })
            })
            .collect();

        Presenter {
            text: output,
            ui_data: Some(json!({
                "query": data.query,
                "rootPath": data.display_root,
                "length": data.matches.len(),
                // 文本里说了 `truncated`，这里必须同样说出来（否则界面以为全都显示了）
                "truncated": truncated,
                "shown": shown,
                "items": items,
            })),
        }
    }
}

impl ToolDigest for SearchTextInFiles {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if let Some(ui) = f.ui_data {
            let ui = Some(ui);
            if f.failed {
                let kind = ui_str(ui, "errorKind")?;
                let path = ui_str(ui, "path").unwrap_or("");
                return Some(path_failure(f, path, kind));
            }
            let query = ui_str(ui, "query")?;
            let root = ui_str(ui, "rootPath").unwrap_or(".");
            let length = ui_i64(ui, "length").unwrap_or(0);
            let items = ui_arr(ui, "items");
            let mut detail = format!("\"{}\" in {} ({} matches", query, root, length);
            let hits: Vec<String> = items
                .iter()
                .take(3)
                .map(|m| {
                    let path = ui_str(Some(m), "path").unwrap_or("?");
                    let line = ui_i64(Some(m), "line").unwrap_or(0);
                    format!("{}:{}", rel_path(path, root), line)
                })
                .collect();
            if !hits.is_empty() {
                detail.push_str(": ");
                detail.push_str(&hits.join(", "));
                if length > hits.len() as i64 {
                    detail.push_str(&format!(", +{} more", length - hits.len() as i64));
                }
            }
            detail.push(')');
            return Some(detail);
        }
        if f.failed {
            return None;
        }
        let query = input_str(f.input, "query")?;
        let root = input_str(f.input, "path").unwrap_or(".");
        Some(format!("\"{}\" in {}", query, root))
    }
}

pub(crate) async fn search_text_in_files_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<SearchTextInFiles>(execute(ctx, args).await))
}

async fn execute(ctx: &NativeToolCtx<'_>, args: &Value) -> ToolOutcome<SearchTextData> {
    let query = arg_str(args, "query").unwrap_or_default();
    if query.trim().is_empty() {
        return ToolOutcome::Fail(ToolFailure::new(
            "invalid_argument",
            "Missing required parameter: \"query\". Please provide a text or regex pattern to search for.",
        ));
    }

    let display_root = arg_str(args, "path").unwrap_or_else(|| ".".into());
    let root = match resolve_safe_path(&display_root, "r", ctx.security) {
        Ok(p) => p,
        Err(e) => {
            return ToolOutcome::Fail(
                ToolFailure::new("search_failed", e).with_ui(json!({ "path": display_root })),
            )
        }
    };
    let max_results = arg_i64(args, "max_results")
        .unwrap_or(30)
        .clamp(1, 500) as usize;

    let cancel_flag = Arc::new(AtomicBool::new(false));
    let flag = cancel_flag.clone();
    let root_c = root.clone();
    let q = query.clone();
    let task = tokio::task::spawn_blocking(move || {
        crate::search::search_text_in_files(&root_c, &q, max_results, &flag)
    });

    let results = tokio::select! {
        _ = ctx.cancel.cancelled() => {
            cancel_flag.store(true, Ordering::SeqCst);
            return ToolOutcome::Fail(ToolFailure::new(
                "cancelled",
                format!("[Search cancelled] Search for \"{}\" was cancelled.", query),
            ));
        }
        r = task => match r {
            Ok(results) => results,
            Err(e) => {
                return ToolOutcome::Fail(ToolFailure::new(
                    "search_failed",
                    format!("Search failed: {}", e),
                ))
            }
        },
    };

    ToolOutcome::Data(SearchTextData {
        query,
        display_root,
        matches: results
            .into_iter()
            .map(|r| TextMatch {
                path: r.path,
                line_number: r.line_number,
                text: r.line,
            })
            .collect(),
    })
}
