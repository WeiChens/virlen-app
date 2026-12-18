//! knowledge_base — 知识库分类（分类 id: knowledge_base），6 个工具：`search_knowledge_base` /
//! `list_knowledge_bases` / `list_knowledge_base_documents` / `get_knowledge_base_document` /
//! `delete_knowledge_base_document` / `write_to_knowledge_base`。
//! `common.rs` 为 `rag_service`（RAG 入口）与 `build_search_context`（结果 → 上下文文本）。
//!
//! 6 个工具都走 presenter：先算出结构化数据（库列表 / 文档列表 / 命中块…），再由 `ToolSpec::present`
//! 同时投影出给模型的 `text` 与给界面的 `ui_data`；参数缺失与 RAG 失败一律进 `Error` 通道
//! （`errorKind` = `invalid_argument` / `rag_unavailable` / `list_failed` / `search_failed` …）。

mod common;
mod delete_knowledge_base_document;
mod get_knowledge_base_document;
mod list_knowledge_base_documents;
mod list_knowledge_bases;
mod search_knowledge_base;
mod write_to_knowledge_base;

pub(crate) use delete_knowledge_base_document::delete_knowledge_base_document_tool;
pub(crate) use delete_knowledge_base_document::DeleteKnowledgeBaseDocument;
pub(crate) use get_knowledge_base_document::get_knowledge_base_document_tool;
pub(crate) use get_knowledge_base_document::GetKnowledgeBaseDocument;
pub(crate) use list_knowledge_base_documents::list_knowledge_base_documents_tool;
pub(crate) use list_knowledge_base_documents::ListKnowledgeBaseDocuments;
pub(crate) use list_knowledge_bases::list_knowledge_bases_tool;
pub(crate) use list_knowledge_bases::ListKnowledgeBases;
pub(crate) use search_knowledge_base::search_knowledge_base_tool;
pub(crate) use search_knowledge_base::SearchKnowledgeBase;
pub(crate) use write_to_knowledge_base::write_to_knowledge_base_tool;
pub(crate) use write_to_knowledge_base::WriteToKnowledgeBase;
