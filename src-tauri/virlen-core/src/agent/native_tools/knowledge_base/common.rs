//! knowledge_base — 知识库分类公共函数（分类 id: knowledge_base），供本分类 6 个工具复用。

/// 取全局 RAG 服务。
///
/// 失败时调用方一律映射成 `rag_unavailable` 失败（`errorKind` 供界面本地化）—— 原先是裸 `Err`，
/// 经 `tool_executor` 包成 `error: …` 后 `ui_data` 整份丢掉。
///
/// 注：这里只读已经初始化的服务（`get_service`）；宿主启动时没初始化（当前 CLI 就没初始化）
/// → 知识库工具在这里失败，文案是「请重启应用」。是否改成 `ensure_service(ctx.host.data_dir())`
/// 懒初始化属于行为变更（会顺带拉起嵌入模型），待单独决定。
pub(super) fn rag_service() -> Result<&'static crate::rag::rag_service::RagService, String> {
    crate::rag::get_service()
}

/// 检索结果 → 供模型阅读的上下文文本（含文档 ID，便于后续 delete/edit）
pub(super) fn build_search_context(
    results: &[crate::rag::vector_store::ChunkResult],
    query: &str,
    kb_id: &str,
) -> String {
    let mut lines = vec![
        format!("Search results from knowledge base \"{}\" for query: \"{}\"", kb_id, query),
        String::new(),
    ];
    for (i, r) in results.iter().enumerate() {
        lines.push(format!("[{}] Document: {}", i + 1, r.document_name));
        lines.push(format!("    Document ID: {}", r.document_id));
        lines.push(format!("    Similarity: {:.1}%", r.score * 100.0));
        lines.push(format!("    Content: {}", r.content));
        lines.push(String::new());
    }
    lines.push("---".to_string());
    lines.push("To delete or edit a document, use its Document ID above.".to_string());
    lines.join("\n")
}
