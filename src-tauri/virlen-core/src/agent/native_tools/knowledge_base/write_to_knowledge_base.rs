//! `write_to_knowledge_base` 工具（原生）— 写入文本内容到知识库（自动分块 + 索引）。
//!
//! 三个参数缺一不可，缺了是**工具级失败**（原来伪装成「成功 + 一句英文提示」且 `ui_data: None`，
//! 界面无从本地化，也拿不到任何已解析出的上下文）。

use crate::agent::native_tools::common::arg_str;
use crate::agent::native_tools::{
    project, NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec,
};
use crate::agent::native_tools::summary::{ToolCallFacts, ToolDigest, ui_i64, ui_str};
use serde_json::{json, Value};

use super::common::rag_service;

/// 「缺少 knowledge_base_id」
const MISSING_KB_MSG: &str = "Missing required parameter: \"knowledge_base_id\". Use list_knowledge_bases to discover available knowledge bases.";
/// 「缺少 document_name」
const MISSING_NAME_MSG: &str = "Missing required parameter: \"document_name\". Please provide a descriptive name for the document.";
/// 「缺少 content」
const MISSING_CONTENT_MSG: &str =
    "Missing required parameter: \"content\". Please provide the text content to save.";

pub(crate) struct WriteToKnowledgeBase;

/// 写入结果：落到了哪个库的哪个文档、切了多少块
pub(crate) struct WriteResult {
    kb_id: String,
    doc_id: String,
    doc_name: String,
    chunk_count: usize,
}

impl ToolSpec for WriteToKnowledgeBase {
    type Data = WriteResult;

    fn present(data: &WriteResult) -> Presenter {
        Presenter {
            text: format!(
                "Successfully saved \"{}\" to knowledge base (ID: {}). Document ID: {}. The content has been chunked into {} segments and is now available for semantic search.",
                data.doc_name, data.kb_id, data.doc_id, data.chunk_count
            ),
            ui_data: Some(json!({
                "document_id": data.doc_id,
                "document_name": data.doc_name,
                "knowledge_base_id": data.kb_id,
                "chunk_count": data.chunk_count,
            })),
        }
    }
}

impl ToolDigest for WriteToKnowledgeBase {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if f.failed {
            return None;
        }
        let ui = f.ui_data?;
        let name = ui_str(Some(ui), "document_name")?;
        let chunks = ui_i64(Some(ui), "chunk_count").unwrap_or(0);
        Some(format!("written {} ({} chunks)", name, chunks))
    }
}

pub(crate) async fn write_to_knowledge_base_tool(
    _ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<WriteToKnowledgeBase>(execute(args).await))
}

async fn execute(args: &Value) -> ToolOutcome<WriteResult> {
    let kb_id = arg_str(args, "knowledge_base_id").unwrap_or_default();
    if kb_id.is_empty() {
        return ToolOutcome::Fail(ToolFailure::new("invalid_argument", MISSING_KB_MSG));
    }
    let doc_name = arg_str(args, "document_name").unwrap_or_default();
    if doc_name.trim().is_empty() {
        return ToolOutcome::Fail(
            ToolFailure::new("invalid_argument", MISSING_NAME_MSG)
                .with_ui(json!({ "knowledge_base_id": kb_id })),
        );
    }
    let content = arg_str(args, "content").unwrap_or_default();
    if content.trim().is_empty() {
        return ToolOutcome::Fail(
            ToolFailure::new("invalid_argument", MISSING_CONTENT_MSG).with_ui(json!({
                "knowledge_base_id": kb_id,
                "document_name": doc_name,
            })),
        );
    }

    let service = match rag_service() {
        Ok(s) => s,
        Err(e) => return ToolOutcome::Fail(ToolFailure::new("rag_unavailable", e)),
    };

    let kb_id_c = kb_id.clone();
    let doc_name_c = doc_name.trim().to_string();
    let content_c = content.trim().to_string();
    let written = tokio::task::spawn_blocking(move || {
        service.add_text_document(&kb_id_c, &doc_name_c, &content_c)
    })
    .await;
    let doc = match written {
        Ok(Ok(doc)) => doc,
        Ok(Err(e)) => {
            return ToolOutcome::Fail(
                ToolFailure::new("write_failed", format!("Error writing to knowledge base: {}", e))
                    .with_ui(json!({
                        "knowledge_base_id": kb_id,
                        "document_name": doc_name.trim(),
                    })),
            )
        }
        Err(e) => {
            return ToolOutcome::Fail(
                ToolFailure::new("write_failed", format!("Task join error: {}", e)).with_ui(
                    json!({ "knowledge_base_id": kb_id, "document_name": doc_name.trim() }),
                ),
            )
        }
    };

    ToolOutcome::Data(WriteResult {
        kb_id,
        doc_id: doc.id,
        doc_name: doc.file_name,
        chunk_count: doc.chunk_count,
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
        write_to_knowledge_base_tool(&ctx, &args)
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

    /// 参数校验顺序：`knowledge_base_id` → `document_name` → `content`
    #[tokio::test]
    async fn missing_document_name_is_a_failure() {
        match run(json!({ "knowledge_base_id": "kb1", "content": "x" })).await {
            NativeToolOutcome::Error { content, ui_data } => {
                assert_eq!(content, MISSING_NAME_MSG);
                let ui = ui_data.expect("失败应带 uiData");
                assert_eq!(ui["errorKind"], json!("invalid_argument"));
                assert_eq!(ui["knowledge_base_id"], json!("kb1"));
            }
            other => panic!("期望 Error，得到 {:?}", other),
        }
    }

    /// 空白内容等同于缺参数（`trim()` 后为空），失败侧保留已解析出的库与文档名
    #[tokio::test]
    async fn blank_content_is_a_failure_keeping_context() {
        match run(json!({
            "knowledge_base_id": "kb1",
            "document_name": "notes.md",
            "content": "   \n ",
        }))
        .await
        {
            NativeToolOutcome::Error { content, ui_data } => {
                assert_eq!(content, MISSING_CONTENT_MSG);
                let ui = ui_data.expect("失败应带 uiData");
                assert_eq!(ui["knowledge_base_id"], json!("kb1"));
                assert_eq!(ui["document_name"], json!("notes.md"));
            }
            other => panic!("期望 Error，得到 {:?}", other),
        }
    }

    /// 成功侧：文本里的四个事实（文档名 / 库 / 文档 ID / 分块数）界面同样拿得到
    #[test]
    fn success_carries_the_same_facts() {
        let presenter = WriteToKnowledgeBase::present(&WriteResult {
            kb_id: "kb".into(),
            doc_id: "doc".into(),
            doc_name: "notes.md".into(),
            chunk_count: 3,
        });
        assert!(presenter.text.contains("chunked into 3 segments"));
        let ui = presenter.ui_data.expect("应有 uiData");
        assert_eq!(ui["document_name"], json!("notes.md"));
        assert_eq!(ui["chunk_count"], json!(3));
        assert_eq!(ui["document_id"], json!("doc"));
    }
}
