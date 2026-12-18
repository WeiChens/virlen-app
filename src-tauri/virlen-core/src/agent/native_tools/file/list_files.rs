//! `list_files` 工具（原生）— 目录树列举（可递归 / 含隐藏项）。
//!
//! 只有**一棵树**（[`TreeNode`]）是事实来源：文本、`uiData.items`（扁平相对路径）、
//! `uiData.nodes`（嵌套树）都从它派生，并且共用同一个条目预算 [`MAX_ITEMS`] ——
//! 以前 `items` 截断到 600 而 `nodes` 是全量，大目录下 `uiData` 会整棵树落进 `messages.ui_data`。
//! `count` / `totalItems` / `truncated` 也都是从这棵树数出来的，不再各写一遍。

use crate::agent::native_tools::common::{arg_bool, arg_i64, arg_str, resolve_safe_path};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, input_str, path_failure, ui_bool, ui_i64, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use super::common::format_size;

/// 文本与两个投影共用的条目上限（`uiData` 会落库，必须有界）
const MAX_ITEMS: usize = 600;

struct TreeNode {
    name: String,
    is_dir: bool,
    size: Option<u64>,
    /// 命中 `skip_dirs`：文本标 `# elided`，`uiData` 标 `elided: true`
    elided: bool,
    children: Vec<TreeNode>,
}

fn build_tree_rec(
    entries: &[crate::search::DirEntry],
    idx: &mut usize,
    skip_dirs: &[String],
) -> Vec<TreeNode> {
    use crate::search::DirEntryType;
    let mut nodes = Vec::new();
    while *idx < entries.len() {
        match entries[*idx].r#type {
            DirEntryType::EnterDir => {
                let name = entries[*idx].name.clone();
                *idx += 1;
                let children = build_tree_rec(entries, idx, skip_dirs);
                nodes.push(TreeNode {
                    elided: skip_dirs.contains(&name),
                    name,
                    is_dir: true,
                    size: None,
                    children,
                });
            }
            DirEntryType::LeaveDir => {
                *idx += 1;
                return nodes;
            }
            _ => {
                let is_dir = entries[*idx].r#type == DirEntryType::Dir;
                nodes.push(TreeNode {
                    // 非递归时目录不进 `EnterDir` 分支，这里同样要标 elided
                    elided: is_dir && skip_dirs.contains(&entries[*idx].name),
                    name: entries[*idx].name.clone(),
                    is_dir,
                    size: entries[*idx].size,
                    children: vec![],
                });
                *idx += 1;
            }
        }
    }
    nodes
}

fn count_nodes(nodes: &[TreeNode]) -> usize {
    nodes.iter().map(|n| 1 + count_nodes(&n.children)).sum()
}

/// 树 → 树形文本行（`budget` 与两个投影共用同一个剩余额度）
///
/// ⚠️ **模型侧不用框线字符**（`├──` / `└──` / `│`），只用 **2 空格缩进**。用仓库自带的
/// DeepSeek 分词器实测（真实目录 259 项 → 600 项外推）：
///
/// | 写法 | token / 600 行 |
/// |---|---|
/// | 现在（2 空格缩进） | ~3625 |
/// | 框线树 `├──` / `└──` / `│` | ~6584 |
/// | 「换成 ASCII 树」`|--` / `` `-- `` / `|` | ~6584（**一分不省**） |
///
/// 「换 ASCII 更省」是错觉：`├` 的 UTF-8 字节序列在 merges 里能合成单个 token，而 `|   ` 这种
/// 前缀本身就要 3 个 token —— 换字符等于没动。真正省 token 的是**删掉连接符**：层级靠缩进
/// 表达（目录/文件靠尾随 `/` 区分），而「谁是最后一个子项」这种信息模型用不到。
/// 界面侧另行渲染：`ListFilesMessage.tsx` 从 `uiData.nodes` 自己画框线树（不进上下文，随便好看）。
fn render_tree(nodes: &[TreeNode], indent: &str, lines: &mut Vec<String>, budget: &mut usize) {
    for node in nodes {
        if *budget == 0 {
            return;
        }
        let size_str = if !node.is_dir {
            match node.size {
                Some(sz) => format!("  ({})", format_size(sz as usize)),
                None => String::new(),
            }
        } else {
            String::new()
        };
        lines.push(format!(
            "{}{}{}{}{}",
            indent,
            node.name,
            if node.is_dir { "/" } else { "" },
            size_str,
            if node.elided { "  # elided" } else { "" }
        ));
        *budget -= 1;
        if !node.children.is_empty() {
            let next_indent = format!("{}  ", indent);
            render_tree(&node.children, &next_indent, lines, budget);
        }
    }
}

/// 树 → 嵌套 `uiData.nodes`（同一份预算，防止整棵树落库）
fn tree_to_json(nodes: &[TreeNode], budget: &mut usize) -> Vec<Value> {
    let mut out = Vec::new();
    for node in nodes {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        let mut obj = serde_json::Map::new();
        obj.insert("name".to_string(), Value::String(node.name.clone()));
        obj.insert("isDir".to_string(), Value::Bool(node.is_dir));
        if let Some(sz) = node.size {
            obj.insert("size".to_string(), json!(sz));
        }
        if node.elided {
            obj.insert("elided".to_string(), Value::Bool(true));
        }
        if !node.children.is_empty() {
            let children = tree_to_json(&node.children, budget);
            if !children.is_empty() {
                obj.insert("children".to_string(), Value::Array(children));
            }
        }
        out.push(Value::Object(obj));
    }
    out
}

/// 树 → 扁平相对路径列表（`uiData.items`，同一份预算）
fn tree_to_items(nodes: &[TreeNode], prefix: &str, budget: &mut usize, out: &mut Vec<Value>) {
    for node in nodes {
        if *budget == 0 {
            return;
        }
        *budget -= 1;
        let path = if prefix.is_empty() {
            node.name.clone()
        } else {
            format!("{}/{}", prefix, node.name)
        };
        out.push(json!({ "path": path, "isDir": node.is_dir }));
        if !node.children.is_empty() {
            tree_to_items(&node.children, &path, budget, out);
        }
    }
}

pub(crate) struct ListFiles;

/// 列举结果：一棵树 + 全量条目数 + 预算
pub(crate) struct ListFilesData {
    root_path: String,
    tree: Vec<TreeNode>,
    total_items: usize,
}

impl ListFilesData {
    fn truncated(&self) -> bool {
        self.total_items > MAX_ITEMS
    }
}

impl ToolSpec for ListFiles {
    type Data = ListFilesData;

    fn present(data: &ListFilesData) -> Presenter {
        let mut budget = MAX_ITEMS;
        let mut items: Vec<Value> = Vec::new();
        tree_to_items(&data.tree, "", &mut budget, &mut items);

        let mut budget = MAX_ITEMS;
        let nodes = tree_to_json(&data.tree, &mut budget);

        let text = if data.total_items == 0 {
            "(empty directory)".to_string()
        } else {
            let mut budget = MAX_ITEMS;
            let mut lines: Vec<String> = vec![data.root_path.clone()];
            render_tree(&data.tree, "", &mut lines, &mut budget);
            let summary = if data.truncated() {
                format!(
                    "\n\nToo many files; showing only the first {} of {} item(s)",
                    MAX_ITEMS, data.total_items
                )
            } else {
                format!("\n\n{} item(s) total", data.total_items)
            };
            lines.join("\n") + &summary
        };

        Presenter {
            text,
            ui_data: Some(json!({
                "count": items.len(),
                "items": items,
                "rootPath": data.root_path,
                "nodes": nodes,
                "totalItems": data.total_items,
                "maxItems": MAX_ITEMS,
                "truncated": data.truncated(),
            })),
        }
    }
}

impl ToolDigest for ListFiles {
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
            let root = ui_str(ui, "rootPath")?;
            let count = ui_i64(ui, "count").unwrap_or(0);
            if ui_bool(ui, "truncated").unwrap_or(false) {
                let total = ui_i64(ui, "totalItems").unwrap_or(count);
                return Some(format!(
                    "{} ({} items, truncated: {} of {})",
                    root, count, count, total
                ));
            }
            return Some(format!("{} ({} items)", root, count));
        }
        if f.failed {
            return None;
        }
        input_str(f.input, "path").map(str::to_string)
    }
}

pub(crate) async fn list_files_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<ListFiles>(execute(ctx, args).await))
}

async fn execute(ctx: &NativeToolCtx<'_>, args: &Value) -> ToolOutcome<ListFilesData> {
    let dir_path = arg_str(args, "path").unwrap_or_else(|| ".".into());
    let recursive = arg_bool(args, "recursive").unwrap_or(false);
    let include_hidden = arg_bool(args, "includeHidden").unwrap_or(false);
    let max_depth = arg_i64(args, "maxDepth").unwrap_or(5).max(0) as usize;

    let raw_dir = match resolve_safe_path(&dir_path, "r", ctx.security) {
        Ok(p) => p,
        Err(e) => {
            return ToolOutcome::Fail(
                ToolFailure::new("list_failed", e).with_ui(json!({ "path": dir_path })),
            )
        }
    };
    let skip_dirs = ctx.security.skip_dirs.clone();

    let cancel_flag = Arc::new(AtomicBool::new(false));
    let flag = cancel_flag.clone();
    let raw_dir_c = raw_dir.clone();
    let skip_c = skip_dirs.clone();
    let task = tokio::task::spawn_blocking(move || {
        crate::search::list_directory(
            &raw_dir_c,
            recursive,
            include_hidden,
            max_depth,
            &skip_c,
            &flag,
        )
    });

    let entries = tokio::select! {
        _ = ctx.cancel.cancelled() => {
            cancel_flag.store(true, Ordering::SeqCst);
            return ToolOutcome::Fail(ToolFailure::new(
                "cancelled",
                "[Search cancelled] Directory listing was cancelled.",
            ));
        }
        r = task => match r {
            Ok(entries) => entries,
            Err(e) => {
                return ToolOutcome::Fail(ToolFailure::new(
                    "list_failed",
                    format!("Directory listing failed: {}", e),
                ))
            }
        },
    };

    let mut idx = 0;
    let tree = build_tree_rec(&entries, &mut idx, &skip_dirs);
    let total_items = count_nodes(&tree);

    ToolOutcome::Data(ListFilesData {
        root_path: raw_dir,
        tree,
        total_items,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::bridge::AgentBridgeState;
    use crate::agent::cancellation::CancellationToken;
    use crate::agent::event_sink::TestEventSink;
    use crate::agent::native_tools::execute_native_tool;
    use crate::agent::native_tools::test_util::test_security;

    async fn run(dir: &std::path::Path, args: Value) -> (String, Value) {
        let sec = test_security(&dir.to_string_lossy());
        let sink = TestEventSink::new();
        let bridge = AgentBridgeState::default();
        let cancel = CancellationToken::new();
        let ctx = NativeToolCtx {
            session_id: "s_list",
            tool_call_id: "tc_list",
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
        match execute_native_tool(&ctx, "list_files", &args)
            .await
            .expect("list_files 不应返回 Err")
        {
            NativeToolOutcome::Value { content, ui_data } => {
                (content, ui_data.expect("成功应带 uiData"))
            }
            other => panic!("expected Value, got {other:?}"),
        }
    }

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("virlen_list_{}_{}", tag, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn flatten_names(nodes: &[Value], out: &mut Vec<String>) {
        for node in nodes {
            out.push(node["name"].as_str().unwrap_or_default().to_string());
            if let Some(children) = node["children"].as_array() {
                flatten_names(children, out);
            }
        }
    }

    /// `items` / `nodes` / `count` / `totalItems` 必须都从同一棵树数出来
    #[tokio::test]
    async fn items_and_nodes_share_one_tree_and_budget() {
        let dir = tmp_dir("tree");
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        std::fs::write(dir.join("b.txt"), "b").unwrap();
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("sub/c.txt"), "c").unwrap();

        let (text, ui) = run(&dir, json!({ "path": ".", "recursive": true })).await;

        let items = ui["items"].as_array().expect("items 应为数组");
        let mut node_names = Vec::new();
        flatten_names(ui["nodes"].as_array().expect("nodes 应为数组"), &mut node_names);

        assert_eq!(ui["totalItems"], json!(4), "2 文件 + 1 目录 + 1 子文件");
        assert_eq!(ui["count"], json!(4));
        assert_eq!(items.len(), 4);
        assert_eq!(node_names.len(), 4, "nodes 与 items 必须同预算同长度");
        assert_eq!(ui["truncated"], json!(false));
        assert!(text.contains("4 item(s) total"), "text: {text}");
        // 模型侧只用缩进：框线字符（`├` / `└` / `│` / `─`）一个都不能出现
        // （换 ASCII 也一样贵，只能删掉连接符 —— 见 `render_tree` 注释里的实测数据）
        assert!(
            !text.contains(['\u{251c}', '\u{2514}', '\u{2502}', '\u{2500}']),
            "模型侧目录树不应含框线字符: {text}"
        );
        assert!(
            text.contains("sub/\n  c.txt"),
            "子项靠 2 空格缩进表达层级: {text}"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 空目录：文本与 uiData 说同一件事（以前 count/totalItems 各自手写）
    #[tokio::test]
    async fn empty_directory_reports_zero_in_both_projections() {
        let dir = tmp_dir("empty");
        let (text, ui) = run(&dir, json!({ "path": "." })).await;

        assert_eq!(text, "(empty directory)");
        assert_eq!(ui["count"], json!(0));
        assert_eq!(ui["totalItems"], json!(0));
        assert_eq!(ui["truncated"], json!(false));
        assert_eq!(ui["items"].as_array().unwrap().len(), 0);
        assert_eq!(ui["nodes"].as_array().unwrap().len(), 0);

        std::fs::remove_dir_all(&dir).ok();
    }

    /// `skip_dirs` 的省略标记必须同时出现在文本与 `uiData`
    #[tokio::test]
    async fn elided_dir_is_marked_in_text_and_ui() {
        let dir = tmp_dir("elide");
        std::fs::create_dir_all(dir.join("node_modules/pkg")).unwrap();
        std::fs::write(dir.join("node_modules/pkg/index.js"), "x").unwrap();

        let (text, ui) = run(&dir, json!({ "path": "." })).await;

        assert!(text.contains("node_modules/  # elided"), "text: {text}");
        let node = &ui["nodes"].as_array().unwrap()[0];
        assert_eq!(node["name"], json!("node_modules"));
        assert_eq!(node["elided"], json!(true));

        std::fs::remove_dir_all(&dir).ok();
    }
}
