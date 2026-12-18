//! `get_knowledge_base_document` 工具（原生）— 取指定文档的完整正文。
//!
//! 正文**只进 `text`**（模型需要全文，也会被工具输出预算处理）；`ui_data` 只留定位与长度 ——
//! 整篇文档落进 `messages.ui_data` 会长期驻留在会话库里。

use crate::agent::native_tools::common::arg_str;
use crate::agent::native_tools::{
    project, NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec,
};
use crate::agent::native_tools::summary::{ToolCallFacts, ToolDigest, input_str, ui_i64, ui_str};
use serde_json::{json, Value};

use super::common::rag_service;

/// 「缺少 knowledge_base_id」
const MISSING_KB_MSG: &str = "Missing required parameter: \"knowledge_base_id\". Use list_knowledge_bases to discover available knowledge bases.";
/// 「缺少 document_id」
const MISSING_DOC_MSG: &str = "Missing required parameter: \"document_id\". Use list_knowledge_base_documents to find document IDs.";

pub(crate) struct GetKnowledgeBaseDocument;

pub(crate) struct DocumentBody {
    kb_id: String,
    doc_id: String,
    content: String,
}

impl ToolSpec for GetKnowledgeBaseDocument {
    type Data = DocumentBody;

    fn present(data: &DocumentBody) -> Presenter {
        Presenter {
            text: format!(
                "Full content of document \"{}\" from knowledge base (ID: {}):\n\n---\n{}\n---",
                data.doc_id, data.kb_id, data.content
            ),
            ui_data: Some(json!({
                "document_id": data.doc_id,
                "knowledge_base_id": data.kb_id,
                // 正文不进 uiData，但界面得知道它有多长（原来只回两个 ID）
                "content_chars": data.content.chars().count(),
            })),
        }
    }
}

impl ToolDigest for GetKnowledgeBaseDocument {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if f.failed {
            return None;
        }
        if let Some(ui) = f.ui_data {
            let id = ui_str(Some(ui), "document_id")?;
            let chars = ui_i64(Some(ui), "content_chars").unwrap_or(0);
            return Some(format!("doc {} ({} chars)", id, chars));
        }
        let id = input_str(f.input, "document_id")?;
        Some(format!("doc {}", id))
    }
}

pub(crate) async fn get_knowledge_base_document_tool(
    _ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<GetKnowledgeBaseDocument>(execute(args).await))
}

async fn execute(args: &Value) -> ToolOutcome<DocumentBody> {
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
    let fetched = tokio::task::spawn_blocking(move || {
        service.get_document_content(&kb_id_c, &doc_id_c)
    })
    .await;
    let content = match fetched {
        Ok(Ok(content)) => content,
        Ok(Err(e)) => {
            return ToolOutcome::Fail(
                ToolFailure::new("read_failed", format!("Error retrieving document: {}", e))
                    .with_ui(json!({ "document_id": doc_id, "knowledge_base_id": kb_id })),
            )
        }
        Err(e) => {
            return ToolOutcome::Fail(
                ToolFailure::new("read_failed", format!("Task join error: {}", e))
                    .with_ui(json!({ "document_id": doc_id, "knowledge_base_id": kb_id })),
            )
        }
    };

    ToolOutcome::Data(DocumentBody {
        kb_id,
        doc_id,
        content,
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
        get_knowledge_base_document_tool(&ctx, &args)
            .await
            .expect("不应返回 Err")
    }

    #[tokio::test]
    async fn missing_kb_id_is_a_failure() {
        match run(json!({})).await {
            NativeToolOutcome::Error { content, .. } => assert_eq!(content, MISSING_KB_MSG),
            other => panic!("期望 Error，得到 {:?}", other),
        }
    }

    /// 缺 `document_id`：已解析出的 `knowledge_base_id` 要留在失败侧（界面能回显上下文）
    #[tokio::test]
    async fn missing_document_id_keeps_kb_id() {
        match run(json!({ "knowledge_base_id": "kb1" })).await {
            NativeToolOutcome::Error { content, ui_data } => {
                assert_eq!(content, MISSING_DOC_MSG);
                let ui = ui_data.expect("失败应带 uiData");
                assert_eq!(ui["errorKind"], json!("invalid_argument"));
                assert_eq!(ui["knowledge_base_id"], json!("kb1"));
            }
            other => panic!("期望 Error，得到 {:?}", other),
        }
    }

    /// 正文只在 `text` 里，`ui_data` 带长度（原来两个 ID 之外什么都没有）
    #[test]
    fn body_stays_in_text_but_length_is_structured() {
        let presenter = GetKnowledgeBaseDocument::present(&DocumentBody {
            kb_id: "kb".into(),
            doc_id: "doc".into(),
            content: "hello".into(),
        });
        assert!(presenter.text.contains("hello"));
        let ui = presenter.ui_data.expect("应有 uiData");
        assert_eq!(ui["content_chars"], json!(5));
        assert!(ui.get("content").is_none());
    }
}
