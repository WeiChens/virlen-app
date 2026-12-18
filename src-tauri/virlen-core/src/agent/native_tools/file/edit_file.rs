//! `edit_file` 工具（原生）— 基于 `edits` 的精确替换（含 expected_hash 冲突检测）。
//! `edits` 正常是数组；只改一项时也接受单个编辑对象（`{ old_string, new_string }`）。
//!
//! 文本里有「N block(s) / M replacement(s) / K lines in file」，`uiData` 因此也带
//! `blockCount` / `replacedCount` / `lineCount`：界面不必去解析那句话，也不用自己再统计一遍。

use crate::agent::native_tools::common::{arg_str, resolve_safe_path};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, input_str, path_failure, ui_i64, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use crate::file_ops;
use serde_json::{json, Value};

pub(crate) struct EditFile;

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
pub(crate) struct EditFileData {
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
                "File edited: {}\n  - Edits: {} block(s) ({} replacement(s) total)\n  - {} lines in file\n  - hash10: {}",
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

/// `virlen-cli/src/diff.rs::count_lines` 同口径：按 `\n` 切行，末尾空行不算一行
fn digest_line_count(s: &str) -> usize {
    let s = s.trim_end_matches('\n');
    if s.is_empty() {
        0
    } else {
        s.split('\n').count()
    }
}

fn digest_diff_counts(ui: Option<&Value>) -> (usize, usize) {
    let Some(edits) = ui.and_then(|u| u.get("edits")).and_then(Value::as_array) else {
        return (0, 0);
    };
    let added = edits
        .iter()
        .map(|e| digest_line_count(e.get("newString").and_then(Value::as_str).unwrap_or("")))
        .sum();
    let removed = edits
        .iter()
        .map(|e| digest_line_count(e.get("oldString").and_then(Value::as_str).unwrap_or("")))
        .sum();
    (added, removed)
}

impl ToolDigest for EditFile {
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
            let blocks = ui_i64(ui, "blockCount").unwrap_or(0);
            let replaced = ui_i64(ui, "replacedCount").unwrap_or(0);
            let (added, removed) = digest_diff_counts(ui);
            return Some(format!(
                "{} ({} blocks, {} replacements, +{}/-{})",
                path, blocks, replaced, added, removed
            ));
        }
        if f.failed {
            return None;
        }
        input_str(f.input, "path").map(str::to_string)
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

    // 归一 `edits`：正常是数组；只改一项时允许直接传单个编辑对象（省一层方括号）
    let single_holder: Vec<Value>;
    let edits_arr: &[Value] = match args.get("edits") {
        Some(Value::Array(arr)) => {
            if arr.is_empty() {
                return ToolOutcome::Fail(ToolFailure::new(
                    "invalid_argument",
                    "\"edits\" must be a non-empty array",
                ));
            }
            arr.as_slice()
        }
        Some(v @ Value::Object(_)) => {
            single_holder = vec![v.clone()];
            single_holder.as_slice()
        }
        Some(_) => {
            return ToolOutcome::Fail(ToolFailure::new(
                "invalid_argument",
                "\"edits\" must be an array of edit objects, or a single edit object",
            ))
        }
        None => {
            return ToolOutcome::Fail(ToolFailure::new(
                "invalid_argument",
                "Missing required parameter: \"edits\" (array, or a single edit object)",
            ))
        }
    };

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::bridge::AgentBridgeState;
    use crate::agent::cancellation::CancellationToken;
    use crate::agent::event_sink::TestEventSink;
    use crate::agent::native_tools::execute_native_tool;
    use crate::agent::native_tools::test_util::test_security_bare;

    async fn run(dir: &std::path::Path, args: Value) -> NativeToolOutcome {
        let sec = test_security_bare(&dir.to_string_lossy());
        let sink = TestEventSink::new();
        let bridge = AgentBridgeState::default();
        let cancel = CancellationToken::new();
        let ctx = NativeToolCtx {
            session_id: "s_edit",
            tool_call_id: "tc_edit",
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
        execute_native_tool(&ctx, "edit_file", &args)
            .await
            .expect("edit_file 不应返回 Err")
    }

    fn tmp_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("virlen_edit_{}_{}", tag, uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn hash_of(path: &std::path::Path) -> String {
        file_ops::read_file(&path.to_string_lossy())
            .unwrap()
            .hash10
    }

    fn value_of(outcome: NativeToolOutcome) -> (String, Value) {
        match outcome {
            NativeToolOutcome::Value { content, ui_data } => {
                (content, ui_data.expect("成功应带 uiData"))
            }
            other => panic!("expected Value, got {other:?}"),
        }
    }

    fn error_of(outcome: NativeToolOutcome) -> (String, Value) {
        match outcome {
            NativeToolOutcome::Error { content, ui_data } => {
                (content, ui_data.expect("失败应带 uiData"))
            }
            other => panic!("expected Error, got {other:?}"),
        }
    }

    /// 只改一项时允许直接传单个编辑对象（不包数组）
    #[tokio::test]
    async fn single_edit_object_is_accepted() {
        let dir = tmp_dir("single");
        let file = dir.join("a.txt");
        std::fs::write(&file, "hello world\nsecond line\n").unwrap();
        let hash = hash_of(&file);

        let (text, ui) = value_of(
            run(
                &dir,
                json!({
                    "path": file.to_string_lossy(),
                    "expected_hash": hash,
                    "edits": { "old_string": "hello", "new_string": "hi" }
                }),
            )
            .await,
        );

        assert!(text.contains("Edits: 1 block(s) (1 replacement(s) total)"), "text: {text}");
        assert_eq!(ui["blockCount"], json!(1));
        assert_eq!(ui["replacedCount"], json!(1));
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "hi world\nsecond line\n"
        );

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 原有的 `edits` 数组形式不变
    #[tokio::test]
    async fn edits_array_still_works() {
        let dir = tmp_dir("array");
        let file = dir.join("b.txt");
        std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
        let hash = hash_of(&file);

        let (_, ui) = value_of(
            run(
                &dir,
                json!({
                    "path": file.to_string_lossy(),
                    "expected_hash": hash,
                    "edits": [
                        { "old_string": "one", "new_string": "1" },
                        { "old_string": "three", "new_string": "3" }
                    ]
                }),
            )
            .await,
        );

        assert_eq!(ui["blockCount"], json!(2));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "1\ntwo\n3\n");

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 非法类型 / 空数组 / 缺失：都是无效参数
    #[tokio::test]
    async fn invalid_edits_are_rejected() {
        let dir = tmp_dir("invalid");
        let file = dir.join("c.txt");
        std::fs::write(&file, "body").unwrap();
        let hash = hash_of(&file);
        let path = file.to_string_lossy().to_string();

        let (content, ui) = error_of(
            run(
                &dir,
                json!({ "path": path, "expected_hash": hash, "edits": "oops" }),
            )
            .await,
        );
        assert_eq!(ui["errorKind"], json!("invalid_argument"));
        assert!(content.contains("must be an array of edit objects"), "content: {content}");

        let (_, ui) = error_of(
            run(
                &dir,
                json!({ "path": path, "expected_hash": hash, "edits": [] }),
            )
            .await,
        );
        assert_eq!(ui["errorKind"], json!("invalid_argument"));

        let (_, ui) = error_of(
            run(&dir, json!({ "path": path, "expected_hash": hash })).await,
        );
        assert_eq!(ui["errorKind"], json!("invalid_argument"));

        std::fs::remove_dir_all(&dir).ok();
    }

    /// 单个对象里 `old_string` 缺失/空也走同一条校验（编号 #1）
    #[tokio::test]
    async fn single_edit_object_still_requires_old_string() {
        let dir = tmp_dir("single_empty");
        let file = dir.join("d.txt");
        std::fs::write(&file, "body").unwrap();
        let hash = hash_of(&file);

        let (content, ui) = error_of(
            run(
                &dir,
                json!({
                    "path": file.to_string_lossy(),
                    "expected_hash": hash,
                    "edits": { "old_string": "", "new_string": "x" }
                }),
            )
            .await,
        );

        assert_eq!(ui["errorKind"], json!("invalid_argument"));
        assert!(content.contains("Edit #1: old_string is required"), "content: {content}");

        std::fs::remove_dir_all(&dir).ok();
    }
}
