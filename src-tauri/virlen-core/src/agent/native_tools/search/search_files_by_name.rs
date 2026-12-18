//! `search_files_by_name` 工具（原生）— 按文件名搜索（纯文本 / 正则 / glob），带取消支持。
//!
//! `uiData` 里同时给 `query` / `rootPath` / `items`：界面要显示「搜了什么、在哪儿搜、命中哪些」，
//! 这些信息在文本里都有，界面不该靠解析句子拿。

use crate::agent::native_tools::common::{arg_bool, arg_i64, arg_str, resolve_safe_path};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, input_str, path_failure, rel_path, ui_arr, ui_i64, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::common::glob_to_regex;

pub(crate) struct SearchFilesByName;

/// 结果：查询词 + 显示用的根目录 + 命中的绝对路径
pub(crate) struct SearchFilesData {
    query: String,
    /// 文本里展示的根目录（模型传入的原样字符串，不是 canonicalize 之后的值）
    display_root: String,
    results: Vec<String>,
}

impl ToolSpec for SearchFilesByName {
    type Data = SearchFilesData;

    fn present(data: &SearchFilesData) -> Presenter {
        let text = if data.results.is_empty() {
            format!(
                "No files matching \"{}\" found in {}.",
                data.query, data.display_root
            )
        } else {
            format!(
                "{} file(s) matching \"{}\":\n{}",
                data.results.len(),
                data.query,
                data.results
                    .iter()
                    .map(|p| format!("  - {}", p))
                    .collect::<Vec<_>>()
                    .join("\n")
            )
        };
        Presenter {
            text,
            ui_data: Some(json!({
                "query": data.query,
                "rootPath": data.display_root,
                "length": data.results.len(),
                "items": data.results,
            })),
        }
    }
}

impl ToolDigest for SearchFilesByName {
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
            let mut detail = format!("\"{}\" in {} ({} files", query, root, length);
            let names: Vec<String> = items
                .iter()
                .take(3)
                .filter_map(Value::as_str)
                .map(|p| rel_path(p, root))
                .collect();
            if !names.is_empty() {
                detail.push_str(": ");
                detail.push_str(&names.join(", "));
                if length > names.len() as i64 {
                    detail.push_str(&format!(", +{} more", length - names.len() as i64));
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

pub(crate) async fn search_files_by_name_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<SearchFilesByName>(execute(ctx, args).await))
}

async fn execute(ctx: &NativeToolCtx<'_>, args: &Value) -> ToolOutcome<SearchFilesData> {
    let query = arg_str(args, "query").unwrap_or_default();
    if query.trim().is_empty() {
        return ToolOutcome::Fail(ToolFailure::new(
            "invalid_argument",
            "Missing required parameter: \"query\". Please provide a filename pattern to search for.",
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
    let use_regex = arg_bool(args, "use_regex").unwrap_or(false);
    let glob = arg_bool(args, "glob").unwrap_or(false);
    let max_results = arg_i64(args, "max_results")
        .unwrap_or(30)
        .clamp(1, 500) as usize;

    let mut effective_query = query.clone();
    let mut effective_use_regex = use_regex;
    if glob {
        effective_query = glob_to_regex(&query);
        effective_use_regex = true;
    }

    let cancel_flag = Arc::new(AtomicBool::new(false));
    let flag = cancel_flag.clone();
    let root_c = root.clone();
    let q = effective_query.clone();
    let task = tokio::task::spawn_blocking(move || {
        // include_hidden=true + 空剪枝清单 = **保持工具原有行为**：模型可用显式路径 / glob 表达
        // 「就要搜 node_modules」；「默认剪掉依赖目录」是侧边栏搜索框的取舍，不能削弱工具能力。
        crate::search::search_files_by_name(
            &root_c,
            &q,
            effective_use_regex,
            max_results,
            &flag,
            true,
            &[],
            &[],
        )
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

    ToolOutcome::Data(SearchFilesData {
        query,
        display_root,
        results: results.into_iter().map(|r| r.path).collect(),
    })
}
