//! 会话管理（产品 PK）：改名 / 导出 / 删除。
//!
//! 三件事都直接读写库，所以落在 `session_rt`（`app` 只负责「什么时候叫它们」与回显）。
//!
//! ⚠️ 改名必须「先读再改」：`SessionRepo::upsert_session` 是**整行覆盖**，凭空造一个 `Session`
//! 写回去会把工作目录 / 标签 / 参数一起清空（桌面端会看到会话突然换了工作目录）。

use super::*;
use crate::session_rt::message_text;
use serde_json::json;
use std::path::PathBuf;

/// 导出的格式（`/export [md|json] [路径]`）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExportFormat {
    Markdown,
    Json,
}

impl ExportFormat {
    /// 认格式名（大小写不敏感）；不是格式名返回 `None`（调用方据此当成路径）
    pub(crate) fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "md" | "markdown" => Some(Self::Markdown),
            "json" => Some(Self::Json),
            _ => None,
        }
    }

    pub(crate) fn ext(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Json => "json",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Markdown => "markdown",
            Self::Json => "json",
        }
    }
}

/// 改名：先读 → 改标题 → 整行写回
///
/// `title_is_placeholder = false`：用户手动改过名字，之后不能再让 AI 标题覆盖它。
pub(crate) async fn rename_session(
    rt: &mut SessionRuntime,
    title: &str,
) -> Result<String, String> {
    let title = title.trim();
    if title.is_empty() {
        return Err("用法: /rename <新标题>（标题不能为空）".to_string());
    }
    if title.chars().count() > 120 {
        return Err(format!(
            "标题太长（{} 字，最多 120）",
            title.chars().count()
        ));
    }
    let mut session = rt
        .db
        .repo
        .get_session(&rt.session.id)
        .await
        .map_err(|e| format!("读取会话失败: {}", e))?
        .ok_or_else(|| format!("会话不存在: {}", rt.session.id))?;
    session.title = title.to_string();
    session.updated_at = virlen_core::telemetry::now_ms();
    rt.db
        .repo
        .upsert_session(&session)
        .await
        .map_err(|e| format!("标题落库失败: {}", e))?;
    rt.session = session;
    rt.title_is_placeholder = false;
    Ok(format!("→ 会话已重命名: {}", title))
}

/// 导出：读**全量**消息（不是尾部窗口）→ 渲染 → 写文件
///
/// 为什么读库而不是用 `rt.messages`：那是尾部窗口（`chat` 的滚动分页用），导出要的是整段对话。
pub(crate) async fn export_session(
    rt: &SessionRuntime,
    format: ExportFormat,
    path: Option<&str>,
) -> Result<String, String> {
    let messages = rt
        .db
        .repo
        .get_messages(&rt.session.id)
        .await
        .map_err(|e| format!("读取会话消息失败: {}", e))?;
    let text = render_export(&rt.session, &messages, format);
    let path = match path.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => default_export_path(&rt.session, format),
    };
    std::fs::write(&path, text)
        .map_err(|e| format!("写入 {} 失败: {}", path.display(), e))?;
    Ok(format!(
        "→ 已导出到 {}（{} · {} 条消息）",
        path.display(),
        format.label(),
        messages.len()
    ))
}

/// 删除会话（消息与用量由 repo 一并清理）
pub(crate) async fn delete_session(rt: &SessionRuntime, id: &str) -> Result<(), String> {
    rt.db
        .repo
        .delete_session(id)
        .await
        .map_err(|e| format!("删除会话失败: {}", e))
}

/// 默认文件名：`virlen-<id 前 8 位>-<yyyyMMdd-HHmm>.<ext>`（落在当前目录）
fn default_export_path(session: &Session, format: ExportFormat) -> PathBuf {
    let id8: String = session.id.chars().take(8).collect();
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M");
    PathBuf::from(format!("virlen-{id8}-{stamp}.{}", format.ext()))
}

/// 导出正文（**纯函数**：单测直接断言文本，不碰文件系统）
pub(crate) fn render_export(
    session: &Session,
    messages: &[Message],
    format: ExportFormat,
) -> String {
    match format {
        ExportFormat::Markdown => render_markdown(session, messages),
        ExportFormat::Json => render_json(session, messages),
    }
}

fn render_markdown(session: &Session, messages: &[Message]) -> String {
    let mut out = String::new();
    let title = session.title.trim();
    out.push_str(&format!(
        "# {}\n\n",
        if title.is_empty() { UNTITLED } else { title }
    ));
    out.push_str(&format!("- 会话: {}\n", session.id));
    out.push_str(&format!("- 模型: {}\n", session.model_id));
    if let Some(w) = session.workspace.as_deref().filter(|w| !w.trim().is_empty()) {
        out.push_str(&format!("- 工作目录: {}\n", w));
    }
    out.push('\n');
    for m in messages {
        let text = message_text(&m.content);
        let text = text.trim_end();
        match m.role.as_str() {
            "user" => {
                if !text.trim().is_empty() {
                    out.push_str(&format!("## 你\n\n{}\n\n", text));
                }
            }
            "assistant" => {
                if !text.trim().is_empty() {
                    out.push_str(&format!("## AI\n\n{}\n\n", text));
                }
                for call in m.tool_calls.as_deref().unwrap_or(&[]) {
                    out.push_str(&format!("- 调用工具 `{}`\n", call.name));
                }
                if m.tool_calls.as_deref().is_some_and(|c| !c.is_empty()) {
                    out.push('\n');
                }
            }
            "tool" => {
                if !text.trim().is_empty() {
                    // 工具输出可能很长：原样放代码块（读者按需折叠/搜索）
                    let tag = if m.is_error.unwrap_or(false) {
                        "text (失败)"
                    } else {
                        "text"
                    };
                    out.push_str(&format!("```{}\n{}\n```\n\n", tag, text));
                }
            }
            "summary" => {
                if !text.trim().is_empty() {
                    out.push_str(&format!("## 上下文摘要\n\n{}\n\n", text));
                }
            }
            // 图片占位不是给人读的消息（与 `history.rs` 同口径）
            "vision_image" => {}
            other => {
                if !text.trim().is_empty() {
                    out.push_str(&format!("## {}\n\n{}\n\n", other, text));
                }
            }
        }
    }
    out
}

fn render_json(session: &Session, messages: &[Message]) -> String {
    let value = json!({
        "format": "virlen-cli-chat-export",
        "schemaVersion": 1,
        "exportedAt": virlen_core::telemetry::now_ms(),
        "session": session,
        // 原样导出（含 `uiData` / 工具调用），便于脚本二次处理
        "messages": messages,
    });
    // 会话里有中文与用户输入：`to_string_pretty` 失败只可能是类型问题（这里结构固定），兜底给空对象
    serde_json::to_string_pretty(&value).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        serde_json::from_value(json!({
            "id": "abcdef12-3456-7890-abcd-ef1234567890",
            "title": "重构 TUI 布局",
            "providerConfigId": "p1",
            "modelId": "deepseek-chat",
            "systemPrompt": "",
            "params": { "temperature": 0.7, "topP": 1.0, "maxTokens": 4096, "stream": true },
            "createdAt": 1_700_000_000_000i64,
            "updatedAt": 1_700_000_000_000i64,
            "pinned": false,
            "workspace": "E:/code/demo"
        }))
        .expect("Session 反序列化")
    }

    fn msg(role: &str, text: &str) -> Message {
        Message {
            role: role.to_string(),
            content: serde_json::Value::String(text.to_string()),
            ..Default::default()
        }
    }

    /// markdown 导出：三段正文都在，工具调用压成一行，标题与元信息在头部
    #[test]
    fn markdown_export_keeps_roles_and_tools() {
        let s = session();
        let messages = vec![
            msg("user", "帮我改一下 TUI"),
            msg("assistant", "好的"),
            msg("tool", "diff --git a/x b/x"),
        ];
        let text = render_export(&s, &messages, ExportFormat::Markdown);
        assert!(text.starts_with("# 重构 TUI 布局"), "{text}");
        assert!(text.contains("## 你"), "{text}");
        assert!(text.contains("帮我改一下 TUI"), "{text}");
        assert!(text.contains("## AI"), "{text}");
        assert!(text.contains("```"), "工具输出要放代码块: {text}");
        assert!(text.contains("E:/code/demo"), "工作目录在头部: {text}");
    }

    /// json 导出：结构固定（format / schemaVersion / session / messages）
    #[test]
    fn json_export_has_a_stable_envelope() {
        let s = session();
        let text = render_export(&s, &[msg("user", "hi")], ExportFormat::Json);
        let v: serde_json::Value = serde_json::from_str(&text).expect("必须是合法 JSON");
        assert_eq!(v["format"], "virlen-cli-chat-export");
        assert_eq!(v["schemaVersion"], 1);
        assert_eq!(v["session"]["id"], s.id);
        assert_eq!(v["messages"][0]["role"], "user");
    }

    /// 默认文件名带会话 id 前 8 位与格式后缀（`/export` 不带路径时用它）
    #[test]
    fn default_export_path_is_identifiable() {
        let s = session();
        let p = default_export_path(&s, ExportFormat::Markdown);
        let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
        assert!(name.starts_with("virlen-abcdef12-"), "{name}");
        assert!(name.ends_with(".md"), "{name}");
        let p = default_export_path(&s, ExportFormat::Json);
        assert!(p.to_string_lossy().ends_with(".json"));
    }
}
