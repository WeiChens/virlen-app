//! `delete_knowledge_base_document` 工具（原生）— 永久删除知识库文档及其全部分块。
//!
//! 结果形状简单（删了哪个库的哪个文档），但仍走同一套投影：失败时两条校验与 RAG/删除错误
//! 都进 `Error` 通道，界面能按 `errorKind` 本地化，而不是贴一句英文。

use crate::agent::native_tools::common::arg_str;
use crate::agent::native_tools::{
    project, NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec,
};
use crate::agent::native_tools::summary::{ToolCallFacts, ToolDigest, ui_str};
use serde_json::{json, Value};

use super::common::rag_service;

/// 「缺少 knowledge_base_id」
const MISSING_KB_MSG: &str = "Missing required parameter: \"knowledge_base_id\". Use list_knowledge_bases to discover available knowledge bases.";
/// 「缺少 document_id」
const MISSING_DOC_MSG: &str = "Missing required parameter: \"document_id\". Use search_knowledge_base to find document IDs within a knowledge base.";

pub(crate) struct DeleteKnowledgeBaseDocument;

/// 删除的定位：哪个库里的哪个文档
pub(crate) struct DocumentRef {
    kb_id: String,
    doc_id: String,
}

impl ToolSpec for DeleteKnowledgeBaseDocument {
    type Data = DocumentRef;

    fn present(data: &DocumentRef) -> Presenter {
        Presenter {
            text: format!(
                "Successfully deleted document \"{}\" from knowledge base (ID: {}). The document and all its chunks have been permanently removed.",
                data.doc_id, data.kb_id
            ),
            ui_data: Some(json!({
                "document_id": data.doc_id,
                "knowledge_base_id": data.kb_id,
                "deleted": true,
            })),
        }
    }
}

impl ToolDigest for DeleteKnowledgeBaseDocument {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if f.failed {
            return None;
        }
        let ui = f.ui_data?;
        let id = ui_str(Some(ui), "document_id")?;
        Some(format!("deleted {}", id))
    }
}

pub(crate) async fn delete_knowledge_base_document_tool(
    _ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<DeleteKnowledgeBaseDocument>(execute(args).await))
}

async fn execute(args: &Value) -> ToolOutcome<DocumentRef> {
    let kb_id = arg_str(args, "knowledge_base_id").unwrap_or_default();
    if kb_id.is_empty() {
        return ToolOutcome::Fail(ToolFailure::new("invalid_argument", MISSING_KB_MSG));
    }
    let doc_id = arg_str(args, "document_id").unwrap_or_default();
    if doc_id.is_empty() {
        return ToolOutcome::Fail(
            ToolFailure::new("invalid_argument", MISSING_DOC_MSG)
                .with_ui(json!({ "knowledge_base_id": kb_id })),
        );
    }

    let service = match rag_service() {
        Ok(s) => s,
        Err(e) => return ToolOutcome::Fail(ToolFailure::new("rag_unavailable", e)),
    };

    let kb_id_c = kb_id.clone();
    let doc_id_c = doc_id.clone();
    let removed =
        tokio::task::spawn_blocking(move || service.remove_document(&kb_id_c, &doc_id_c)).await;
    match removed {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            return ToolOutcome::Fail(
                ToolFailure::new(
                    "delete_failed",
                    format!("Error deleting document from knowledge base: {}", e),
                )
                .with_ui(json!({ "document_id": doc_id, "knowledge_base_id": kb_id })),
            )
        }
        Err(e) => {
            return ToolOutcome::Fail(
                ToolFailure::new("delete_failed", format!("Task join error: {}", e))
                    .with_ui(json!({ "document_id": doc_id, "knowledge_base_id": kb_id })),
            )
        }
    }

    ToolOutcome::Data(DocumentRef { kb_id, doc_id })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::bridge::AgentBridgeState;
    use crate::agent::cancellation::CancellationToken;
    use crate::agent::event_sink::TestEventSink;
    use crate::agent::native_tools::test_util::test_security;
    use crate::agent::native_tools::{noop_memory, noop_repo, noop_settings};

    async fn run(args: Value) -> NativeToolOutcome {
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
        delete_knowledge_base_document_tool(&ctx, &args)
            .await
            .expect("不应返回 Err")
    }

    /// 两个参数都缺 → 先报 `knowledge_base_id`（顺序与原实现一致）
    #[tokio::test]
    async fn missing_kb_id_is_a_failure() {
        match run(json!({})).await {
            NativeToolOutcome::Error { content, .. } => assert_eq!(content, MISSING_KB_MSG),
            other => panic!("期望 Error，得到 {:?}", other),
        }
    }

    #[tokio::test]
    async fn missing_document_id_is_a_failure() {
        match run(json!({ "knowledge_base_id": "kb1" })).await {
            NativeToolOutcome::Error { content, ui_data } => {
                assert_eq!(content, MISSING_DOC_MSG);
                assert_eq!(ui_data.unwrap()["errorKind"], json!("invalid_argument"));
            }
            other => panic!("期望 Error，得到 {:?}", other),
        }
    }

    /// 成功侧：文本说「删了」，`ui_data` 也要能说明同一件事
    #[test]
    fn success_carries_the_same_facts() {
        let presenter = DeleteKnowledgeBaseDocument::present(&DocumentRef {
            kb_id: "kb".into(),
            doc_id: "doc".into(),
        });
        assert!(presenter.text.contains("Successfully deleted"));
        let ui = presenter.ui_data.expect("应有 uiData");
        assert_eq!(ui["document_id"], json!("doc"));
        assert_eq!(ui["knowledge_base_id"], json!("kb"));
        assert_eq!(ui["deleted"], json!(true));
    }
}
