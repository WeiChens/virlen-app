//! `list_knowledge_bases` 工具（原生）— 列出全部知识库（含文档数/分块数与部分文档标题）。
//!
//! 文本与 `ui_data` 同源：都从 [`KbList`] 投影。补掉的两处旧缺陷：
//! 1. `ui_data` 缺 `chunkCount` 与文档标题 —— 文本里写着「Chunks: N」和标题清单，界面看不到；
//! 2. 读某个库的文档列表失败时被 `unwrap_or_default()` 吞成「这个库没有文档」，
//!    于是 `Documents: 5` 与空标题列表并存且无从解释 —— 现在带 `titles_error` 说出来。

use crate::agent::native_tools::{
    project, NativeToolCtx, NativeToolOutcome, Presenter, ToolFailure, ToolOutcome, ToolSpec,
};
use crate::agent::native_tools::summary::{ToolCallFacts, ToolDigest, ui_i64};
use serde_json::{json, Value};

use super::common::rag_service;

/// 每个库在文本与 `ui_data` 里各列多少个文档标题（两处同一预算，避免一边多一边少）
const MAX_TITLES_PER_KB: usize = 20;

pub(crate) struct ListKnowledgeBases;

/// 一个知识库在结果里的全部字段
struct KbEntry {
    id: String,
    name: String,
    description: String,
    /// 文档总数（可能多于 `titles.len()`）
    document_count: usize,
    chunk_count: usize,
    /// 前 [`MAX_TITLES_PER_KB`] 个文档标题
    titles: Vec<String>,
    /// 读文档列表失败的原因（`None` = 读成功；失败时 `titles` 为空）
    titles_error: Option<String>,
}

pub(crate) struct KbList {
    knowledge_bases: Vec<KbEntry>,
}

impl ToolSpec for ListKnowledgeBases {
    type Data = KbList;

    fn present(data: &KbList) -> Presenter {
        if data.knowledge_bases.is_empty() {
            return Presenter {
                text: "No knowledge bases found. Create a knowledge base first and upload documents to it, or use write_to_knowledge_base to create new content.".to_string(),
                ui_data: Some(json!({ "length": 0, "knowledgeBases": [] })),
            };
        }

        let mut lines = vec![
            format!(
                "Available Knowledge Bases ({} total):",
                data.knowledge_bases.len()
            ),
            String::new(),
        ];
        let mut ui_kbs: Vec<Value> = Vec::with_capacity(data.knowledge_bases.len());

        for (i, kb) in data.knowledge_bases.iter().enumerate() {
            lines.push(format!("[{}] {}", i + 1, kb.name));
            lines.push(format!("    ID: {}", kb.id));
            lines.push(format!(
                "    Description: {}",
                if kb.description.is_empty() {
                    "No description".to_string()
                } else {
                    kb.description.clone()
                }
            ));
            lines.push(format!("    Documents: {}", kb.document_count));
            lines.push(format!("    Chunks: {}", kb.chunk_count));
            if !kb.titles.is_empty() {
                lines.push(format!(
                    "    Document titles (showing {} of {}):",
                    kb.titles.len(),
                    kb.document_count
                ));
                for (idx, title) in kb.titles.iter().enumerate() {
                    lines.push(format!("      {}. {}", idx + 1, title));
                }
            }
            lines.push(String::new());

            ui_kbs.push(json!({
                "id": kb.id,
                "name": kb.name,
                "description": kb.description,
                "documentCount": kb.document_count,
                // 文本里的这两个数与标题清单，界面同样要有
                "chunkCount": kb.chunk_count,
                "documentTitles": kb.titles,
                "titlesError": kb.titles_error,
            }));
        }

        lines.push("---".to_string());
        lines.push("Use list_knowledge_base_documents with the knowledge_base_id to see all documents and their IDs.".to_string());
        lines.push("Use search_knowledge_base with the knowledge_base_id to search within a specific knowledge base.".to_string());
        lines.push("Use write_to_knowledge_base with the knowledge_base_id to save new content.".to_string());

        Presenter {
            text: lines.join("\n"),
            ui_data: Some(json!({
                "length": data.knowledge_bases.len(),
                "knowledgeBases": ui_kbs,
            })),
        }
    }
}

impl ToolDigest for ListKnowledgeBases {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> {
        if f.failed {
            return None;
        }
        let ui = f.ui_data?;
        let length = ui_i64(Some(ui), "length").unwrap_or(0);
        Some(format!("{} bases", length))
    }
}

pub(crate) async fn list_knowledge_bases_tool(
    _ctx: &NativeToolCtx<'_>,
    _args: &Value,
) -> Result<NativeToolOutcome, String> {
    Ok(project::<ListKnowledgeBases>(execute().await))
}

async fn execute() -> ToolOutcome<KbList> {
    let service = match rag_service() {
        Ok(s) => s,
        Err(e) => return ToolOutcome::Fail(ToolFailure::new("rag_unavailable", e)),
    };

    // 一次阻塞任务里把「库列表 + 每个库的前 N 个标题」全取出来：
    // 原实现逐个库在 async 上下文直调 `list_documents`（阻塞 IO 压在运行时线程上），
    // 失败还被 `unwrap_or_default()` 吞掉。
    let gathered = tokio::task::spawn_blocking(move || {
        let kbs = service
            .list_knowledge_bases()
            .map_err(|e| format!("Error listing knowledge bases: {}", e))?;
        Ok::<Vec<KbEntry>, String>(
            kbs.into_iter()
                .map(|kb| {
                    let (titles, titles_error) = match service.list_documents(&kb.id) {
                        Ok(docs) => (
                            docs.into_iter()
                                .take(MAX_TITLES_PER_KB)
                                .map(|d| d.file_name)
                                .collect::<Vec<_>>(),
                            None,
                        ),
                        Err(e) => (Vec::new(), Some(e)),
                    };
                    KbEntry {
                        id: kb.id,
                        name: kb.name,
                        description: kb.description,
                        document_count: kb.document_count,
                        chunk_count: kb.chunk_count,
                        titles,
                        titles_error,
                    }
                })
                .collect(),
        )
    })
    .await;

    match gathered {
        Ok(Ok(entries)) => ToolOutcome::Data(KbList {
            knowledge_bases: entries,
        }),
        Ok(Err(e)) => ToolOutcome::Fail(ToolFailure::new("list_failed", e)),
        Err(e) => ToolOutcome::Fail(ToolFailure::new(
            "list_failed",
            format!("Task join error: {}", e),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str) -> KbEntry {
        KbEntry {
            id: format!("kb_{}", name),
            name: name.to_string(),
            description: String::new(),
            document_count: 3,
            chunk_count: 12,
            titles: vec!["a.md".to_string()],
            titles_error: None,
        }
    }

    /// 文本里的 `Chunks` / 标题清单必须同时出现在 `ui_data` 里（这是本次补掉的缺陷）
    #[test]
    fn text_and_ui_share_the_same_facts() {
        let presenter = ListKnowledgeBases::present(&KbList {
            knowledge_bases: vec![entry("docs")],
        });
        assert!(presenter.text.contains("Chunks: 12"), "{}", presenter.text);
        assert!(presenter.text.contains("1. a.md"), "{}", presenter.text);

        let ui = presenter.ui_data.expect("应有 uiData");
        assert_eq!(ui["length"], json!(1));
        assert_eq!(ui["knowledgeBases"][0]["chunkCount"], json!(12));
        assert_eq!(ui["knowledgeBases"][0]["documentTitles"], json!(["a.md"]));
        assert_eq!(ui["knowledgeBases"][0]["titlesError"], Value::Null);
    }

    /// 空列表也要给出 `knowledgeBases: []`（原实现只回 `{ length: 0 }`，前端拿不到数组）
    #[test]
    fn empty_list_keeps_the_array_field() {
        let presenter = ListKnowledgeBases::present(&KbList {
            knowledge_bases: Vec::new(),
        });
        let ui = presenter.ui_data.expect("应有 uiData");
        assert_eq!(ui["knowledgeBases"], json!([]));
    }

    /// 读标题失败要如实带出来，而不是静默变成「没有文档」
    #[test]
    fn titles_error_is_reported() {
        let mut kb = entry("broken");
        kb.titles.clear();
        kb.titles_error = Some("io error".to_string());
        let presenter = ListKnowledgeBases::present(&KbList {
            knowledge_bases: vec![kb],
        });
        assert!(!presenter.text.contains("Document titles"));
        let ui = presenter.ui_data.expect("应有 uiData");
        assert_eq!(ui["knowledgeBases"][0]["titlesError"], json!("io error"));
        assert_eq!(ui["knowledgeBases"][0]["documentTitles"], json!([]));
    }
}
