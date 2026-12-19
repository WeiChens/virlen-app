//! 工具调用摘要（`ToolDigest`）—— `prune` 压缩模式把每对 tool_call / tool_result 压成一行。
//!
//! 固定格式：`<tool_name>(<status>)[, <detail>]`，`status` 为 `ok` / `error`。
//! 每个工具实现 [`ToolDigest`]（detail 只从落库的 `input` / `content` / `ui_data` / `failed` 推导，
//! 无 I/O、无模型调用）；分派表见 [`DIGEST_SPECS`]，与 `NATIVE_TOOL_NAMES` 一一对应（守卫测试
//! `every_native_tool_has_a_digest`）。不在表里的工具（MCP / 外部 / 未知）与拿不到 `uiData` 的老消息
//! 走 [`generic_detail`] 通用摘要。
//!
//! 截断：非终端工具 detail 折成单行、上限 [`DETAIL_MAX_CHARS`]；终端类（`multiline`）保留换行，
//! 输出正文上限 [`TERMINAL_OUTPUT_MAX_CHARS`]、命令上限 [`TERMINAL_COMMAND_MAX_CHARS`]、整条上限
//! [`TERMINAL_DETAIL_MAX_CHARS`]。超长一律中间省略：`头…(N characters omitted)…尾`
//! （头 ≈ 60%、尾 ≈ 40%）；并写明原长。不设全局预算（只有单条上限）。

use serde_json::Value;

use super::chat::{ListMessages, ReadMessages};
use super::execute::{ExecuteCommand, ExecuteScript};
use super::file::{
    CopyMoveFile, DeleteFile, EditFile, FileInfo, ListFiles, Mkdir, ParseDocument, Present,
    ReadFile, WriteFile,
};
use super::knowledge_base::{
    DeleteKnowledgeBaseDocument, GetKnowledgeBaseDocument, ListKnowledgeBaseDocuments,
    ListKnowledgeBases, SearchKnowledgeBase, WriteToKnowledgeBase,
};
use super::mcp::{ListMcpResources, ReadMcpResource};
use super::memory::{MemoryRecall, MemorySearch, MemoryWrite};
use super::plan::TodoWrite;
use super::search::{SearchFilesByName, SearchTextInFiles};
use super::service::{
    GetBackgroundService, KillBackgroundService, ListBackgroundServices, StartBackgroundService,
};
use super::skill::{ListSkills, ReadSkillSource};
use super::system::{GetCurrentTime, UserChoice};
use super::vision::VisionAnalyze;
use super::web::{WebFetch, WebSearch};

/// 非终端工具单条 detail 的默认上限（字符）
pub const DETAIL_MAX_CHARS: usize = 200;
/// 终端类输出正文的截取上限（字符，保留换行、中间省略）
pub const TERMINAL_OUTPUT_MAX_CHARS: usize = 800;
/// 终端类命令文本的截取上限（字符）
pub const TERMINAL_COMMAND_MAX_CHARS: usize = 160;
/// 终端类整条 detail 的上限（字符）
pub const TERMINAL_DETAIL_MAX_CHARS: usize = 1000;

/// 生成摘要所需的全部事实 —— 只能来自落库消息（无 I/O、无模型调用、不查运行期状态）
pub struct ToolCallFacts<'a> {
    pub name: &'a str,
    /// assistant 侧 `tool_calls[].input` / `tool_use.input`
    pub input: &'a Value,
    /// 落库 tool 消息正文（模型侧原文）；content 数组形态取 `tool_result.content`
    pub content: &'a str,
    /// 落库 ui_data（老消息可能没有）
    pub ui_data: Option<&'a Value>,
    /// `is_error == true`（缺失时按 `ui_data.errorKind` 推断）
    pub failed: bool,
}

/// 每个工具的「调用摘要」—— 返回 detail（不含 `name(status)` 前缀），`None` = 退回通用摘要
pub(crate) trait ToolDigest {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String>;
}

/// 分派表的一项
pub(crate) struct DigestSpec {
    pub name: &'static str,
    pub f: fn(&ToolCallFacts<'_>) -> Option<String>,
    pub max_chars: usize,
    /// `true` = 终端类（保留换行，不折成一行）
    pub multiline: bool,
}

/// 39 个原生工具的分派表（与 `NATIVE_TOOL_NAMES` 同集合，守卫测试锁死）
const DIGEST_SPECS: &[DigestSpec] = &[
    // file（10）
    DigestSpec { name: "read_file", f: ReadFile::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "write_file", f: WriteFile::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "edit_file", f: EditFile::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "delete_file", f: DeleteFile::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "copy_move_file", f: CopyMoveFile::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "list_files", f: ListFiles::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "file_info", f: FileInfo::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "mkdir", f: Mkdir::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "parse_document", f: ParseDocument::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "present", f: Present::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    // search（2）
    DigestSpec { name: "search_files_by_name", f: SearchFilesByName::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "search_text_in_files", f: SearchTextInFiles::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    // execute（2）
    DigestSpec { name: "execute_command", f: ExecuteCommand::digest, max_chars: TERMINAL_DETAIL_MAX_CHARS, multiline: true },
    DigestSpec { name: "execute_script", f: ExecuteScript::digest, max_chars: TERMINAL_DETAIL_MAX_CHARS, multiline: true },
    // knowledge_base（6）
    DigestSpec { name: "search_knowledge_base", f: SearchKnowledgeBase::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "list_knowledge_bases", f: ListKnowledgeBases::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "list_knowledge_base_documents", f: ListKnowledgeBaseDocuments::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "get_knowledge_base_document", f: GetKnowledgeBaseDocument::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "write_to_knowledge_base", f: WriteToKnowledgeBase::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "delete_knowledge_base_document", f: DeleteKnowledgeBaseDocument::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    // plan / system / chat / skill / vision
    DigestSpec { name: "todo_write", f: TodoWrite::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "user_choice", f: UserChoice::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "list_messages", f: ListMessages::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "read_messages", f: ReadMessages::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "list_skills", f: ListSkills::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "read_skill_source", f: ReadSkillSource::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "get_current_time", f: GetCurrentTime::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "vision_analyze", f: VisionAnalyze::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    // web / memory
    DigestSpec { name: "web_fetch", f: WebFetch::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "web_search", f: WebSearch::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "memory_search", f: MemorySearch::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "memory_recall", f: MemoryRecall::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "memory_write", f: MemoryWrite::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    // service（4）
    DigestSpec { name: "start_background_service", f: StartBackgroundService::digest, max_chars: TERMINAL_DETAIL_MAX_CHARS, multiline: true },
    DigestSpec { name: "get_background_service", f: GetBackgroundService::digest, max_chars: TERMINAL_DETAIL_MAX_CHARS, multiline: true },
    DigestSpec { name: "kill_background_service", f: KillBackgroundService::digest, max_chars: TERMINAL_DETAIL_MAX_CHARS, multiline: true },
    DigestSpec { name: "list_background_services", f: ListBackgroundServices::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    // mcp（2）
    DigestSpec { name: "list_mcp_resources", f: ListMcpResources::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
    DigestSpec { name: "read_mcp_resource", f: ReadMcpResource::digest, max_chars: DETAIL_MAX_CHARS, multiline: false },
];

fn spec_for(name: &str) -> Option<&'static DigestSpec> {
    DIGEST_SPECS.iter().find(|s| s.name == name)
}

/// 唯一出口：`<name>(<status>)[, <detail>]`（分派 + 通用兜底 + 单条 cap + 单行化；终端类保留换行）
pub fn digest(f: &ToolCallFacts<'_>) -> String {
    let status = if f.failed { "error" } else { "ok" };
    let spec = spec_for(f.name);
    let raw = spec
        .and_then(|s| (s.f)(f))
        .or_else(|| generic_detail(f));
    let detail = match raw {
        Some(d) => {
            let multiline = spec.map(|s| s.multiline).unwrap_or(false);
            let normalized = if multiline {
                d.replace("\r\n", "\n")
                    .replace('\r', "\n")
                    .trim()
                    .to_string()
            } else {
                one_line(&d)
            };
            if normalized.is_empty() {
                String::new()
            } else {
                let max = spec.map(|s| s.max_chars).unwrap_or(DETAIL_MAX_CHARS);
                clip_middle(&normalized, max, multiline).trim().to_string()
            }
        }
        None => String::new(),
    };
    if detail.is_empty() {
        format!("{}({})", f.name, status)
    } else {
        format!("{}({}), {}", f.name, status, detail)
    }
}

/// 通用摘要（MCP / 外部工具 / 未知 / 无 uiData）：
/// - ok → `<content 首行 ≤120 字符> (+N chars)`
/// - error → `<errorKind>: <content 首行 ≤100 字符>`
fn generic_detail(f: &ToolCallFacts<'_>) -> Option<String> {
    let content = f.content.trim();
    if content.is_empty() {
        return error_kind(f).map(str::to_string);
    }
    let first = first_line(content);
    if f.failed {
        let head = clip_head(first, 100);
        return Some(match error_kind(f) {
            Some(kind) => format!("{}: {}", kind, head),
            None => head,
        });
    }
    let total = content.chars().count();
    // ⚠️ 保留字数按**被截前的首行**算：`clip_head` 截断时会多带一个 `…`，
    // 拿它的长度当分母会把省略字数少算 1（恰好 121 字符时甚至完全不显示 `(+N chars)`）
    let kept = first.chars().count().min(120);
    let head = clip_head(first, 120);
    if total > kept {
        Some(format!("{} (+{} chars)", head, total - kept))
    } else {
        Some(head)
    }
}

// ==================== 取值辅助 ====================

pub(crate) fn ui_str<'a>(ui: Option<&'a Value>, key: &str) -> Option<&'a str> {
    ui.and_then(|u| u.get(key)).and_then(Value::as_str)
}

pub(crate) fn ui_i64(ui: Option<&Value>, key: &str) -> Option<i64> {
    ui.and_then(|u| u.get(key)).and_then(Value::as_i64)
}

pub(crate) fn ui_bool(ui: Option<&Value>, key: &str) -> Option<bool> {
    ui.and_then(|u| u.get(key)).and_then(Value::as_bool)
}

pub(crate) fn ui_arr<'a>(ui: Option<&'a Value>, key: &str) -> &'a [Value] {
    ui.and_then(|u| u.get(key))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

pub(crate) fn input_str<'a>(input: &'a Value, key: &str) -> Option<&'a str> {
    input.get(key).and_then(Value::as_str)
}

pub(crate) fn input_i64(input: &Value, key: &str) -> Option<i64> {
    input.get(key).and_then(Value::as_i64)
}

/// 输入里的路径参数：`paths` 数组优先，否则单个 `path`
pub(crate) fn input_paths(input: &Value) -> Vec<String> {
    let mut out: Vec<String> = input
        .get("paths")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    if out.is_empty() {
        if let Some(p) = input_str(input, "path") {
            let p = p.trim();
            if !p.is_empty() {
                out.push(p.to_string());
            }
        }
    }
    out
}

pub(crate) fn error_kind<'a>(f: &ToolCallFacts<'a>) -> Option<&'a str> {
    ui_str(f.ui_data, "errorKind")
}

/// 首行（trim 后）
pub(crate) fn first_line(s: &str) -> &str {
    s.trim().lines().next().unwrap_or("").trim()
}

/// 折成单行（空白折叠成一个空格）
pub(crate) fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn take_head(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn take_tail(s: &str, n: usize) -> String {
    let len = s.chars().count();
    s.chars().skip(len.saturating_sub(n)).collect()
}

/// 截头部：超过 `max` 个字符则保留前 `max` 个并加 `…`
pub(crate) fn clip_head(s: &str, max: usize) -> String {
    let len = s.chars().count();
    if len <= max {
        s.to_string()
    } else {
        format!("{}…", take_head(s, max))
    }
}

/// 中间省略：保留头 ≈ 60% / 尾 ≈ 40%，总长（含省略标记）不超过 `max`。
///
/// `multiline = true` 且正文含换行时，省略标记独占一行（终端输出保留换行）。
pub(crate) fn clip_middle(text: &str, max: usize, multiline: bool) -> String {
    let len = text.chars().count();
    if len <= max {
        return text.to_string();
    }
    let use_break = multiline && text.contains('\n');
    let mut keep = max.min(len);
    let mut marker = String::new();
    for _ in 0..4 {
        let omitted = len.saturating_sub(keep);
        marker = if use_break {
            format!("\n…({} characters omitted)…\n", omitted)
        } else {
            format!("…({} characters omitted)…", omitted)
        };
        let next_keep = max.saturating_sub(marker.chars().count()).min(len);
        if next_keep == keep {
            break;
        }
        keep = next_keep;
    }
    if keep == 0 {
        return take_head(&marker, max);
    }
    let head = ((keep as f64 * 0.6).round() as usize).min(keep);
    let tail = keep - head;
    format!("{}{}{}", take_head(text, head), marker, take_tail(text, tail))
}

/// `{path} — {kind}: {message}`（失败摘要的通用形态；空字段自动省略）
pub(crate) fn path_failure(f: &ToolCallFacts<'_>, path: &str, kind: &str) -> String {
    let msg = first_line(f.content);
    if path.is_empty() {
        if msg.is_empty() {
            kind.to_string()
        } else {
            format!("{}: {}", kind, msg)
        }
    } else if msg.is_empty() {
        format!("{} — {}", path, kind)
    } else {
        format!("{} — {}: {}", path, kind, msg)
    }
}

/// 相对路径：能从 `root` 前缀里剥出来就用相对形式（摘要里更短更好读）
pub(crate) fn rel_path(path: &str, root: &str) -> String {
    let p = path.replace('\\', "/");
    let r = root.replace('\\', "/");
    let r = r.trim_end_matches('/');
    if !r.is_empty() {
        if let Some(rest) = p.strip_prefix(r) {
            // 必须是完整的路径边界（`C:/w` 不能剥离 `C:/w2/a.ts`）
            if let Some(rest) = rest.strip_prefix('/') {
                if !rest.is_empty() {
                    return rest.to_string();
                }
            }
        }
    }
    p
}

// ==================== 终端类公共 ====================

/// 合并 stdout / stderr 为输出文本，返回 `(原长字符数, 文本)`；ui 不含输出字段 → `None`
pub(crate) fn terminal_output(ui: Option<&Value>) -> Option<(usize, String)> {
    let ui = ui?;
    if ui.get("stdout").is_none() && ui.get("stderr").is_none() {
        return None;
    }
    let stdout = ui_str(Some(ui), "stdout").unwrap_or("");
    let stderr = ui_str(Some(ui), "stderr").unwrap_or("");
    let mut out = String::new();
    if !stdout.is_empty() {
        out.push_str(stdout);
    }
    if !stderr.is_empty() {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str("[stderr]\n");
        out.push_str(stderr);
    }
    let out = out.trim_end().to_string();
    let total = out.chars().count();
    Some((total, out))
}

/// 终端退出短语：`exit N` / `timeout after Ns` / `cancelled` / `denied` / errorKind
pub(crate) fn terminal_phrase(f: &ToolCallFacts<'_>, ui: Option<&Value>, default_timeout: i64) -> String {
    if let Some(ui) = ui {
        if let Some(wr) = ui_str(Some(ui), "waitReason") {
            return match wr {
                "timeout" => {
                    let secs = input_i64(f.input, "timeout")
                        .filter(|n| *n >= 0)
                        .unwrap_or(default_timeout);
                    format!("timeout after {}s", secs)
                }
                "cancelled" => "cancelled".to_string(),
                _ => match ui_i64(Some(ui), "exitCode") {
                    Some(code) => format!("exit {}", code),
                    None => "exit unknown".to_string(),
                },
            };
        }
        if let Some(kind) = error_kind(f) {
            return match kind {
                "permission_denied" | "denied" => "denied".to_string(),
                "cancelled" => "cancelled".to_string(),
                other => other.to_string(),
            };
        }
        if let Some(code) = ui_i64(Some(ui), "exitCode") {
            return format!("exit {}", code);
        }
    }
    if f.failed {
        "failed".to_string()
    } else {
        "ok".to_string()
    }
}

/// 摘录预算 = 整条上限 − 头部长度（头部先占位，剩下的才给输出摘录）。
///
/// ⚠️ 必须先扣头部：内层已按预算截过一次，若整条再超 [`TERMINAL_DETAIL_MAX_CHARS`]，
/// 外层 [`digest`] 的 `clip_middle` 会**二次**截断 —— 出现两个 `…(N characters omitted)…`
/// 标记，甚至切进内层标记或命令头（`execute_script` 两个 160 字符字段 + 800 字符摘录就会触发）。
fn excerpt_budget(prefix_chars: usize) -> usize {
    TERMINAL_DETAIL_MAX_CHARS
        .saturating_sub(prefix_chars)
        .min(TERMINAL_OUTPUT_MAX_CHARS)
}

/// 终端类 detail：`{head} ({phrase}), {total} chars:\n{excerpt}`（无输出时省略输出段）
pub(crate) fn format_terminal(head: String, phrase: String, output: Option<(usize, String)>) -> String {
    match output {
        Some((total, text)) if total > 0 => {
            let prefix = format!("{} ({}), {} chars:\n", head, phrase, total);
            let budget = excerpt_budget(prefix.chars().count());
            format!("{}{}", prefix, clip_middle(&text, budget, true))
        }
        Some(_) => format!("{} ({}), 0 chars", head, phrase),
        None => format!("{} ({})", head, phrase),
    }
}

/// 在已有 head 后追加输出摘录（后台服务用）：`{head}, {total} chars:\n{excerpt}`
///（摘录预算同 [`format_terminal`]，从整条上限里扣掉 head 长度）
pub(crate) fn with_terminal_output(head: String, ui: Option<&Value>) -> String {
    match terminal_output(ui) {
        Some((total, text)) if total > 0 => {
            let prefix = format!("{}, {} chars:\n", head, total);
            let budget = excerpt_budget(prefix.chars().count());
            format!("{}{}", prefix, clip_middle(&text, budget, true))
        }
        _ => head,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn facts<'a>(name: &'a str, input: &'a Value, content: &'a str, ui: Option<&'a Value>) -> ToolCallFacts<'a> {
        ToolCallFacts {
            name,
            input,
            content,
            ui_data: ui,
            failed: false,
        }
    }

    /// 分派表 key 集合 == `NATIVE_TOOL_NAMES`（多一个少一个都红）
    #[test]
    fn every_native_tool_has_a_digest() {
        let mut spec_names: Vec<&str> = DIGEST_SPECS.iter().map(|s| s.name).collect();
        spec_names.sort_unstable();
        let mut native: Vec<&str> = super::super::NATIVE_TOOL_NAMES.to_vec();
        native.sort_unstable();
        assert_eq!(spec_names, native, "摘要分派表与 NATIVE_TOOL_NAMES 必须一一对应");
        // 不能有重复项（重复会让集合比较漏掉「少一个 + 多一个重复」）
        let mut unique = spec_names.clone();
        unique.dedup();
        assert_eq!(unique.len(), spec_names.len(), "分派表有重复工具名");
    }

    /// 39 个工具在空事实下都不得 panic；detail 单行且 ≤ cap；失败态也一样
    #[test]
    fn digests_survive_empty_facts() {
        let empty_input = json!({});
        for name in super::super::NATIVE_TOOL_NAMES {
            let spec = spec_for(name).expect("每个原生工具都要有摘要规格");
            for failed in [false, true] {
                let f = ToolCallFacts {
                    name,
                    input: &empty_input,
                    content: "",
                    ui_data: None,
                    failed,
                };
                let line = digest(&f);
                assert!(line.starts_with(&format!("{}({})", name, if failed { "error" } else { "ok" })), "{line}");
                assert!(!line.contains('\n'), "非终端空事实不得出现换行: {line}");
                let detail = line
                    .split_once(", ")
                    .map(|(_, d)| d.to_string())
                    .unwrap_or_default();
                assert!(
                    detail.chars().count() <= spec.max_chars,
                    "{name} detail 超上限: {} > {}",
                    detail.chars().count(),
                    spec.max_chars
                );
            }
        }
    }

    #[test]
    fn generic_summary_ok_and_error() {
        let input = json!({});
        let ok = facts("mcp__srv__tool", &input, "first line\nsecond line\nthird", None);
        assert_eq!(digest(&ok), "mcp__srv__tool(ok), first line (+18 chars)");

        let ui = json!({ "errorKind": "boom" });
        let err = ToolCallFacts {
            name: "mcp__srv__tool",
            input: &input,
            content: "something failed\nmore",
            ui_data: Some(&ui),
            failed: true,
        };
        assert_eq!(digest(&err), "mcp__srv__tool(error), boom: something failed");
    }

    #[test]
    fn clip_middle_keeps_total_within_cap_and_marker() {
        let long = "a".repeat(500);
        let out = clip_middle(&long, DETAIL_MAX_CHARS, false);
        assert!(out.chars().count() <= DETAIL_MAX_CHARS, "len={}", out.chars().count());
        assert!(out.contains("characters omitted"), "{out}");
        assert!(out.starts_with('a') && out.ends_with('a'));
    }

    #[test]
    fn clip_middle_multiline_keeps_newlines() {
        let text = format!("HEAD\n{}TAIL", "x\n".repeat(600));
        let out = clip_middle(&text, TERMINAL_OUTPUT_MAX_CHARS, true);
        assert!(out.chars().count() <= TERMINAL_OUTPUT_MAX_CHARS, "len={}", out.chars().count());
        assert!(out.contains("\n…("), "marker 独占一行: {out}");
        assert!(out.starts_with("HEAD\n"));
        assert!(out.ends_with("TAIL"));
    }

    #[test]
    fn rel_path_strips_root_prefix() {
        assert_eq!(rel_path("C:/w/src/a.ts", "C:/w"), "src/a.ts");
        assert_eq!(rel_path("C:/w/src/a.ts", "C:/w/"), "src/a.ts");
        assert_eq!(rel_path("C:/w2/a.ts", "C:/w"), "C:/w2/a.ts");
        assert_eq!(rel_path("C:/other/a.ts", "C:/w"), "C:/other/a.ts");
        assert_eq!(rel_path("C:\\w\\src\\a.ts", "C:/w"), "src/a.ts");
    }

    /// `(+N chars)` 的 N 按被截前的首行算：`…` 占位的那 1 个字符不能把省略数吃成 0
    #[test]
    fn generic_summary_counts_omitted_chars_excluding_ellipsis() {
        let input = json!({});
        // 恰好 121 字符的单行：保留 120 + `…`，省略的是 1 字符
        let content = "a".repeat(121);
        let line = digest(&facts("mcp__srv__tool", &input, &content, None));
        assert_eq!(
            line,
            format!("mcp__srv__tool(ok), {}… (+1 chars)", "a".repeat(120))
        );
        // 多行：总数按整段 content 算（含换行），首行保留 120
        let multi = format!("{}\n12345", "b".repeat(120));
        let line = digest(&facts("mcp__srv__tool", &input, &multi, None));
        assert!(line.ends_with("(+6 chars)"), "{line}");
        // 不超 120 字符：不加 `(+N chars)`
        let short = "c".repeat(120);
        let line = digest(&facts("mcp__srv__tool", &input, &short, None));
        assert!(!line.contains("chars)"), "{line}");
    }

    /// 终端类整条 ≤ `TERMINAL_DETAIL_MAX_CHARS`，且只能有一个 `…(N characters omitted)…` 标记
    /// （头部先占预算，否则外层 `digest` 会再截一次 → 双标记 / 切进命令头）
    #[test]
    fn terminal_detail_truncates_once_within_total_cap() {
        let input = json!({ "file_path": "p".repeat(300), "command": "c".repeat(300) });
        let ui = json!({
            "stdout": "x".repeat(5000),
            "stderr": "",
            "exitCode": 0,
            "waitReason": "exit",
        });
        let line = digest(&facts("execute_script", &input, "", Some(&ui)));
        let detail = line.split_once(", ").map(|(_, d)| d.to_string()).unwrap_or_default();
        assert!(
            detail.chars().count() <= TERMINAL_DETAIL_MAX_CHARS,
            "len={}",
            detail.chars().count()
        );
        assert_eq!(detail.matches("characters omitted").count(), 1, "{detail}");
        assert!(detail.starts_with("`pppp"), "命令头不能被切: {detail}");
        // 输出原长仍如实写在头部
        assert!(detail.contains(", 5000 chars:\n"), "{detail}");
    }

    /// 后台服务的摘录同样只截一次（`with_terminal_output` 也扣掉 head 预算）
    #[test]
    fn service_digest_keeps_single_omission_marker() {
        let ui = json!({
            "id": "svc_1",
            "status": "running",
            "stdout": "y\n".repeat(3000),
            "stderr": "",
        });
        let line = digest(&facts(
            "get_background_service",
            &json!({ "id": "svc_1" }),
            "",
            Some(&ui),
        ));
        let detail = line.split_once(", ").map(|(_, d)| d.to_string()).unwrap_or_default();
        assert!(
            detail.chars().count() <= TERMINAL_DETAIL_MAX_CHARS,
            "len={}",
            detail.chars().count()
        );
        assert_eq!(detail.matches("characters omitted").count(), 1, "{detail}");
        assert!(detail.starts_with("svc_1 running"), "{detail}");
    }

    /// `list_mcp_resources` 的 server 先 trim 再查（与执行侧 `arg_string` 同口径）
    #[test]
    fn list_mcp_resources_digest_trims_server_name() {
        let input = json!({ "server": "  fs  " });
        let ui = json!({
            "servers": [{ "server": "fs", "resources": [{ "uri": "a" }, { "uri": "b" }] }]
        });
        let line = digest(&facts("list_mcp_resources", &input, "", Some(&ui)));
        assert_eq!(line, "list_mcp_resources(ok), fs: 2 resources");
    }

    /// `read_file` 老消息入参兜底：天文数字的行号范围不得溢出（debug 下会 panic）
    #[test]
    fn read_file_digest_range_saturates_on_extreme_input() {
        let input = json!({ "path": "a.ts", "start_line": i64::MAX, "max_lines": 2000 });
        let line = digest(&facts("read_file", &input, "", None));
        assert!(line.starts_with("read_file(ok), a.ts ("), "{line}");
    }
}
