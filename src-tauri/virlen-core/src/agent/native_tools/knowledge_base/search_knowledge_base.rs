//! `search_knowledge_base` 工具（原生）— 语义检索指定知识库，返回上下文文本 + 命中列表。
//!
//! 文本与 `ui_data` 同源：都从 [`SearchHits`]（查询条件 + `ChunkResult` 列表）投影出来。
//! 命中进 `ui_data` 时只留 200 字符片段 —— 正文整段会被永久写进 `messages.ui_data`，
//! 而检索结果动辄上万字（全文仍只在 `text` 里给模型）。

use crate::agent::native_tools::common::{arg_i64, arg_str};
use crate::agent::native_tools::{
    project, NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec,
};
use crate::agent::native_tools::summary::{ToolCallFacts, ToolDigest, input_str, ui_i64, ui_str};
use crate::rag::vector_store::ChunkResult;
use serde_json::{json, Value};

use super::common::{build_search_context, rag_service};

/// `top_k` 缺省值（工具契约的默认返回块数）
const DEFAULT_TOP_K: i64 = 5;
/// `top_k` 上下限：太小等于没检索，太大把上下文塞满
const MIN_TOP_K: i64 = 1;
const MAX_TOP_K: i64 = 20;
/// 界面卡片里的片段预览长度（模型侧拿到的仍是完整片段）
const SNIPPET_CHARS: usize = 200;

/// 「缺少 query」
const MISSING_QUERY_MSG: &str =
    "Missing required parameter: \"query\". Please provide a search query.";
/// 「缺少 knowledge_base_id」
const MISSING_KB_MSG: &str = "Missing required parameter: \"knowledge_base_id\". Use list_knowledge_bases to discover available knowledge bases and their IDs.";

pub(crate) struct SearchKnowledgeBase;

/// 一次检索的完整数据：查询条件 + 命中的块
pub(crate) struct SearchHits {
    query: String,
    kb_id: String,
    top_k: usize,
    results: Vec<ChunkResult>,
}

impl ToolSpec for SearchKnowledgeBase {
    type Data = SearchHits;

    fn present(data: &SearchHits) -> Presenter {
        let items: Vec<Value> = data
            .results
            .iter()
            .map(|r| {
                json!({
                    "id": r.id,
                    "document_name": r.document_name,
                    "document_id": r.document_id,
                    "chunk_index": r.chunk_index,
                    "score": r.score,
                    "snippet": r.content.chars().take(SNIPPET_CHARS).collect::<String>(),
                })
            })
            .collect();

        // 「没检索到」是正常结论而不是失败；两种结果的 `ui_data` 形状一致，空列表界面对称渲染
        let text = if data.results.is_empty() {
            format!(
                "No relevant information found in knowledge base \"{}\" for query: \"{}\".",
                data.kb_id, data.query
            )
        } else {
            build_search_context(&data.results, &data.query, &data.kb_id)
        };

        Presenter {
            text,
            ui_data: Some(json!({
                "query": data.query,
                "knowledge_base_id": data.kb_id,
                "top_k": data.top_k,
                "length": data.results.len(),
                "results": items,
            })),
        }
    }
}

impl ToolDigest for SearchKnowledgeBase {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if f.failed {
            return None;
        }
        if let Some(ui) = f.ui_data {
            let query = ui_str(Some(ui), "query")?;
            let kb = ui_str(Some(ui), "knowledge_base_id").unwrap_or("?");
            let length = ui_i64(Some(ui), "length").unwrap_or(0);
            return Some(format!("\"{}\" in {} ({} hits)", query, kb, length));
        }
        let query = input_str(f.input, "query")?;
        let kb = input_str(f.input, "knowledge_base_id").unwrap_or("?");
        Some(format!("\"{}\" in {}", query, kb))
    }
}

pub(crate) async fn search_knowledge_base_tool(
    _ctx: &NativeToolCtx<'_>,
    args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<SearchKnowledgeBase>(execute(args).await))
}

async fn execute(args: &Value) -> ToolOutcome<SearchHits> {
    // 参数缺失是工具级失败（原来伪装成「成功 + 一句英文」→ `ui_data: None`，界面无从本地化）
    let query = arg_str(args, "query").unwrap_or_default();
    if query.trim().is_empty() {
        return ToolOutcome::Fail(ToolFailure::new("invalid_argument", MISSING_QUERY_MSG));
    }
    let kb_id = arg_str(args, "knowledge_base_id").unwrap_or_default();
    if kb_id.is_empty() {
        return ToolOutcome::Fail(
            ToolFailure::new("invalid_argument", MISSING_KB_MSG)
                .with_ui(json!({ "query": query })),
        );
    }
    let top_k = arg_i64(args, "top_k")
        .unwrap_or(DEFAULT_TOP_K)
        .clamp(MIN_TOP_K, MAX_TOP_K) as usize;

    // 服务未初始化（CLI 未走初始化 / 桌面端启动失败）→ 失败带 `errorKind`，界面按码本地化
    let service = match rag_service() {
        Ok(s) => s,
        Err(e) => return ToolOutcome::Fail(ToolFailure::new("rag_unavailable", e)),
    };

    let kb_id_c = kb_id.clone();
    let query_c = query.trim().to_string();
    let searched =
        tokio::task::spawn_blocking(move || service.query(&kb_id_c, &query_c, top_k)).await;
    let results = match searched {
        Ok(Ok(results)) => results,
        Ok(Err(e)) => {
            return ToolOutcome::Fail(
                ToolFailure::new(
                    "search_failed",
                    format!("Error searching knowledge base: {}", e),
                )
                .with_ui(json!({ "query": query, "knowledge_base_id": kb_id })),
            )
        }
        Err(e) => {
            return ToolOutcome::Fail(
                ToolFailure::new("search_failed", format!("Task join error: {}", e))
                    .with_ui(json!({ "query": query, "knowledge_base_id": kb_id })),
            )
        }
    };

    ToolOutcome::Data(SearchHits {
        query,
        kb_id,
        top_k,
        results,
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

    /// 参数校验在触碰 RAG 服务之前完成 —— 这里不需要初始化知识库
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
        search_knowledge_base_tool(&ctx, &args)
            .await
            .expect("不应返回 Err")
    }

    /// 缺 `query` → 失败（文本不变，只是不再伪装成绿卡）
    #[tokio::test]
    async fn missing_query_is_a_failure() {
        match run(json!({})).await {
            NativeToolOutcome::Error { content, ui_data } => {
                assert_eq!(content, MISSING_QUERY_MSG);
                assert_eq!(ui_data.unwrap()["errorKind"], json!("invalid_argument"));
            }
            other => panic!("期望 Error，得到 {:?}", other),
        }
    }

    /// 缺 `knowledge_base_id` → 失败，且带上已解析出的 query（界面能回显「搜什么失败了」）
    #[tokio::test]
    async fn missing_knowledge_base_id_keeps_query() {
        match run(json!({ "query": "rust" })).await {
            NativeToolOutcome::Error { content, ui_data } => {
                assert_eq!(content, MISSING_KB_MSG);
                let ui = ui_data.expect("失败应带 uiData");
                assert_eq!(ui["errorKind"], json!("invalid_argument"));
                assert_eq!(ui["query"], json!("rust"));
            }
            other => panic!("期望 Error，得到 {:?}", other),
        }
    }

    /// 空结果与有结果共用同一套 `ui_data` 字段（`results` 恒为数组）
    #[test]
    fn empty_hits_still_carry_the_same_shape() {
        let presenter = SearchKnowledgeBase::present(&SearchHits {
            query: "q".into(),
            kb_id: "kb".into(),
            top_k: 5,
            results: Vec::new(),
        });
        assert!(presenter.text.contains("No relevant information found"));
        let ui = presenter.ui_data.expect("空结果也要有 uiData");
        assert_eq!(ui["length"], json!(0));
        assert_eq!(ui["results"], json!([]));
        assert_eq!(ui["knowledge_base_id"], json!("kb"));
    }
}
