//! `mkdir` 工具（原生）— 创建目录，支持 `path` 或 `paths`、recursive 开关；已存在的计入 existed。
//!
//! 三种结局（created / existed / errors）在文本与 `uiData` 里是同一份数据的三次读取，
//! 全部失败走 `Error` 通道。

use crate::agent::native_tools::common::{arg_bool, arg_str, resolve_safe_path};
use crate::agent::native_tools::summary::{
    ToolCallFacts, ToolDigest, input_paths, ui_arr, ui_str,
};
use crate::agent::native_tools::{
    NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec, project,
};
use serde_json::{json, Value};

pub(crate) struct Mkdir;

/// 建目录结果：新建 / 已存在 / 失败原因
pub(crate) struct MkdirData {
    created: Vec<String>,
    existed: Vec<String>,
    errors: Vec<String>,
}

fn render_list(items: &[String]) -> String {
    items
        .iter()
        .map(|p| format!("  - {}", p))
        .collect::<Vec<_>>()
        .join("\n")
}

impl MkdirData {
    fn render_text(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if !self.created.is_empty() {
            if self.created.len() == 1 {
                parts.push(format!("Directory created: {}", self.created[0]));
            } else {
                parts.push(format!(
                    "Created {} directories:\n{}",
                    self.created.len(),
                    render_list(&self.created)
                ));
            }
        }
        if !self.existed.is_empty() {
            if self.existed.len() == 1 {
                parts.push(format!("Directory already exists: {}", self.existed[0]));
            } else {
                parts.push(format!(
                    "{} directories already exist:\n{}",
                    self.existed.len(),
                    render_list(&self.existed)
                ));
            }
        }
        if !self.errors.is_empty() {
            parts.push(format!(
                "Failed to create {} directories:\n{}",
                self.errors.len(),
                render_list(&self.errors)
            ));
        }
        parts.join("\n")
    }
}

impl ToolSpec for Mkdir {
    type Data = MkdirData;

    fn present(data: &MkdirData) -> Presenter {
        Presenter {
            text: data.render_text(),
            ui_data: Some(json!({
                "created": data.created,
                "existed": data.existed,
                "errors": data.errors,
            })),
        }
    }
}

impl ToolDigest for Mkdir {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if let Some(ui) = f.ui_data {
            let ui = Some(ui);
            let created: Vec<&str> = ui_arr(ui, "created").iter().filter_map(Value::as_str).collect();
            let existed: Vec<&str> = ui_arr(ui, "existed").iter().filter_map(Value::as_str).collect();
            let errors: Vec<&str> = ui_arr(ui, "errors").iter().filter_map(Value::as_str).collect();
            let mut parts: Vec<String> = Vec::new();
            if !created.is_empty() {
                parts.push(format!("created: {}", created.join(", ")));
            }
            if !existed.is_empty() {
                parts.push(format!("existed: {}", existed.join(", ")));
            }
            if !errors.is_empty() {
                if parts.is_empty() && f.failed {
                    if let Some(kind) = ui_str(ui, "errorKind") {
                        return Some(format!("{}: {}", kind, errors.join("; ")));
                    }
                }
                parts.push(format!("failed: {}", errors.join("; ")));
            }
            if !parts.is_empty() {
                return Some(parts.join("; "));
            }
            return None;
        }
        if f.failed {
            return None;
        }
        let paths = input_paths(f.input);
        if paths.is_empty() {
            None
        } else {
            Some(format!("created: {}", paths.join(", ")))
        }
    }
}

pub(crate) async fn mkdir_tool(
    ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<Mkdir>(execute(ctx, args).await))
}

async fn execute(ctx: &NativeToolCtx<'_>, args: &Value) -> ToolOutcome<MkdirData> {
    let recursive = arg_bool(args, "recursive").unwrap_or(true);

    // 兼容单个 path 与多个 paths
    let mut raw_paths: Vec<String> = Vec::new();
    if let Some(arr) = args.get("paths").and_then(|v| v.as_array()) {
        for v in arr {
            if let Some(s) = v.as_str() {
                let s = s.trim();
                if !s.is_empty() {
                    raw_paths.push(s.to_string());
                }
            }
        }
    }
    if raw_paths.is_empty() {
        if let Some(p) = arg_str(args, "path") {
            let p = p.trim();
            if !p.is_empty() {
                raw_paths.push(p.to_string());
            }
        }
    }

    if raw_paths.is_empty() {
        return ToolOutcome::Fail(ToolFailure::new(
            "invalid_argument",
            "provide either the \"path\" or the \"paths\" parameter",
        ));
    }

    let mut created: Vec<String> = Vec::new();
    let mut existed: Vec<String> = Vec::new();
    let mut errors: Vec<String> = Vec::new();

    for raw in &raw_paths {
        let full_path = match resolve_safe_path(raw, "w", ctx.security) {
            Ok(p) => p,
            Err(e) => return ToolOutcome::Fail(ToolFailure::new("mkdir_failed", e).with_ui(json!({ "path": raw }))),
        };
        let path = std::path::Path::new(&full_path);

        if path.exists() {
            existed.push(full_path);
            continue;
        }

        let result = if recursive {
            std::fs::create_dir_all(path)
        } else {
            std::fs::create_dir(path)
        };

        match result {
            Ok(()) => created.push(full_path),
            Err(e) => errors.push(format!("{} — {}", full_path, e)),
        }
    }

    let data = MkdirData {
        created,
        existed,
        errors,
    };
    // 一个都没建成（也没有本来就在的）→ 工具级失败
    if data.created.is_empty() && data.existed.is_empty() {
        return ToolOutcome::Fail(
            ToolFailure::new("mkdir_failed", data.render_text())
                .with_ui(json!({ "errors": data.errors })),
        );
    }
    ToolOutcome::Data(data)
}
