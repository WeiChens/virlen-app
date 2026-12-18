//! `list_knowledge_base_documents` 工具（原生）— 列出知识库内全部文档（ID/类型/分块数/状态）。
//!
//! 文本与 `ui_data` 同源：都从 [`DocList`] 投影。补掉的旧缺陷：状态为 `error` 的文档，
//! 失败原因（`DocumentInfo::error`）两处都没说 —— 界面只看到「错误」两个字，无从知道为什么。

use crate::agent::native_tools::common::arg_str;
use crate::agent::native_tools::{
    project, NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec,
};
use crate::agent::native_tools::summary::{ToolCallFacts, ToolDigest, ui_i64};
use serde_json::{json, Value};

use super::common::rag_service;

/// 「缺少 knowledge_base_id」
const MISSING_KB_MSG: &str = "Missing required parameter: \"knowledge_base_id\". Use list_knowledge_bases to discover available knowledge bases.";

pub(crate) struct ListKnowledgeBaseDocuments;

/// 一个文档在结果里的全部字段
struct DocEntry {
    id: String,
    file_name: String,
    file_type: String,
    chunk_count: usize,
    status: String,
    /// 索引失败原因（`status == "error"` 时有值）
    error: Option<String>,
}

pub(crate) struct DocList {
    kb_id: String,
    documents: Vec<DocEntry>,
}

impl ToolSpec for ListKnowledgeBaseDocuments {
    type Data = DocList;

    fn present(data: &DocList) -> Presenter {
        let ui_docs: Vec<Value> = data
            .documents
            .iter()
            .map(|d| {
                json!({
                    "id": d.id,
                    "file_name": d.file_name,
                    "file_type": d.file_type,
                    "chunk_count": d.chunk_count,
                    "status": d.status,
                    "error": d.error,
                })
            })
            .collect();

        if data.documents.is_empty() {
            return Presenter {
                text: format!("No documents found in knowledge base \"{}\". Use write_to_knowledge_base to create new content, or upload documents through the UI.", data.kb_id),
                ui_data: Some(json!({
                    "length": 0,
                    "knowledge_base_id": data.kb_id,
                    "documents": [],
                })),
            };
        }

        let mut lines = vec![
            format!(
                "Documents in knowledge base \"{}\" ({} total):",
                data.kb_id,
                data.documents.len()
            ),
            String::new(),
        ];
        for (i, d) in data.documents.iter().enumerate() {
            lines.push(format!("[{}] {}", i + 1, d.file_name));
            lines.push(format!("    Document ID: {}", d.id));
            lines.push(format!("    Type: {}", d.file_type));
            lines.push(format!("    Chunks: {}", d.chunk_count));
            lines.push(format!("    Status: {}", d.status));
            lines.push(String::new());
        }

        lines.push("---".to_string());
        lines.push("Use search_knowledge_base to search within this knowledge base.".to_string());
        lines.push("Use delete_knowledge_base_document with a Document ID to remove it.".to_string());

        Presenter {
            text: lines.join("\n"),
            ui_data: Some(json!({
                "length": data.documents.len(),
                "knowledge_base_id": data.kb_id,
                "documents": ui_docs,
            })),
        }
    }
}

impl ToolDigest for ListKnowledgeBaseDocuments {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if f.failed {
            return None;
        }
        let ui = f.ui_data?;
        let length = ui_i64(Some(ui), "length").unwrap_or(0);
        Some(format!("{} docs", length))
    }
}

pub(crate) async fn list_knowledge_base_documents_tool(
    _ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<ListKnowledgeBaseDocuments>(execute(args).await))
}

async fn execute(args: &Value) -> ToolOutcome<DocList> {
    let kb_id = arg_str(args, "knowledge_base_id").unwrap_or_default();
    if kb_id.is_empty() {
        return ToolOutcome::Fail(ToolFailure::new("invalid_argument", MISSING_KB_MSG));
    }

    let service = match rag_service() {
        Ok(s) => s,
        Err(e) => return ToolOutcome::Fail(ToolFailure::new("rag_unavailable", e)),
    };

    let kb_id_c = kb_id.clone();
    let listed = tokio::task::spawn_blocking(move || service.list_documents(&kb_id_c)).await;
    let docs = match listed {
        Ok(Ok(docs)) => docs,
        Ok(Err(e)) => {
            return ToolOutcome::Fail(
                ToolFailure::new("list_failed", format!("Error listing documents: {}", e))
                    .with_ui(json!({ "knowledge_base_id": kb_id })),
            )
        }
        Err(e) => {
            return ToolOutcome::Fail(
                ToolFailure::new("list_failed", format!("Task join error: {}", e))
                    .with_ui(json!({ "knowledge_base_id": kb_id })),
            )
        }
    };

    ToolOutcome::Data(DocList {
        kb_id,
        documents: docs
            .into_iter()
            .map(|d| DocEntry {
                id: d.id,
                file_name: d.file_name,
                file_type: d.file_type,
                chunk_count: d.chunk_count,
                status: d.status,
                error: d.error,
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::bridge::AgentBridgeState;
    use crate::agent::cancellation::CancellationToken;
    use crate::agent::event_sink::TestEventSink;
    use crate::agent::native_tools::test_util::test_security;
    use crate::agent::native_tools::{noop_memory, noop_repo, noop_settings};

    fn doc(name: &str, status: &str, error: Option<&str>) -> DocEntry {
        DocEntry {
            id: format!("doc_{}", name),
            file_name: name.to_string(),
            file_type: "md".to_string(),
            chunk_count: 4,
            status: status.to_string(),
            error: error.map(|e| e.to_string()),
        }
    }

    /// 索引失败的文档：原因必须出现在 `ui_data` 里（界面否则只剩「错误」两个字）
    #[test]
    fn error_reason_reaches_the_ui() {
        let presenter = ListKnowledgeBaseDocuments::present(&DocList {
            kb_id: "kb".into(),
            documents: vec![doc("a.md", "ready", None), doc("b.md", "error", Some("boom"))],
        });
        let ui = presenter.ui_data.expect("应有 uiData");
        assert_eq!(ui["length"], json!(2));
        assert_eq!(ui["documents"][0]["error"], Value::Null);
        assert_eq!(ui["documents"][1]["error"], json!("boom"));
        assert_eq!(ui["documents"][1]["status"], json!("error"));
    }

    /// 空结果与有结果形状一致（`documents` 恒为数组）
    #[test]
    fn empty_list_keeps_the_array_field() {
        let presenter = ListKnowledgeBaseDocuments::present(&DocList {
            kb_id: "kb".into(),
            documents: Vec::new(),
        });
        let ui = presenter.ui_data.expect("应有 uiData");
        assert_eq!(ui["documents"], json!([]));
        assert_eq!(ui["knowledge_base_id"], json!("kb"));
    }

    /// 缺参数 → 失败通道（原来是一条 Content 为英文提示的「成功」）
    #[tokio::test]
    async fn missing_kb_id_is_a_failure() {
        let sec = test_security("C:/tmp");
        let sink = TestEventSink::new();
        let bridge = AgentBridgeState::default();
        let cancel = CancellationToken::new();
        let ctx = NativeToolCtx {
            session_id: "s1",
            tool_call_id: "tc_kb",
            cancel: &cancel,
            sink: &sink,
            bridge: &bridge,
            security: &sec,
            repo: noop_repo(),
            memory: noop_memory(),
            skills: None,
            host: crate::host::default_host().as_ref(),
            settings: noop_settings(),
        };
        match list_knowledge_base_documents_tool(&ctx, &json!({}))
            .await
            .expect("不应返回 Err")
        {
            NativeToolOutcome::Error { content, ui_data } => {
                assert_eq!(content, MISSING_KB_MSG);
                assert_eq!(ui_data.unwrap()["errorKind"], json!("invalid_argument"));
            }
            other => panic!("期望 Error，得到 {:?}", other),
        }
    }
}
