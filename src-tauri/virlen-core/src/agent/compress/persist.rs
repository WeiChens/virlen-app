//! 压缩结果的落库（GUI 命令 / CLI 会话运行时共用的一份实现）。
//!
//! 与 [`super::compress`] 分开的原因：`compress` 保持无 I/O（单测直接跑），
//! 而「写回数据库」要拿 `SessionRepo`、要按调用方的落库顺序来 —— 两件事各自一个入口。

use crate::agent::types::Message;
use crate::session_db::SessionRepo;

/// 把压缩产物写回数据库：**整批替换**为「原历史 + summary」，并写遮罩记录（`compactions`）。
///
/// 为什么是整批替换而不是只追加 summary：界面内存里的历史可能刚被「悬空 tool_calls 修复」
/// 改写过（补占位 / 去重 / 归位），整批替换保证库与界面上看到的那一份完全一致。
/// 被压缩的旧消息**仍留在库里**（它们本就在 `messages` 里）—— 模型上下文靠
/// `agent::context::apply_compaction_masks` 丢弃被遮罩区间，模型侧查询工具还要靠旧消息
/// 检索「已压缩区间」。
///
/// ⚠️ `messages` 必须是**库里原样**的历史（图片仍是 `attachment://<sha256>.<ext>` 引用）：
/// 不能把 `AttachmentStore::resolve_messages` 还原成 base64 data URL 的那一份传进来 ——
/// 那会把几 MB 的图写进历史行。
///
/// 遮罩写失败不算落库失败（返回 `Ok`）：下次请求会回退到旧的「最后一条 summary」位置切片，
/// 与改造前同一条口径。
pub async fn persist_result(
    repo: &dyn SessionRepo,
    session_id: &str,
    messages: &[Message],
    summary: &Message,
) -> Result<(), String> {
    let mut next = Vec::with_capacity(messages.len() + 1);
    next.extend_from_slice(messages);
    next.push(summary.clone());
    repo.replace_messages(session_id, &next)
        .await
        .map_err(|e| format!("压缩结果落库失败: {}", e))?;

    let slice = super::compress_slice(messages);
    if let (Some(first), Some(last)) = (slice.first(), slice.last()) {
        if let Err(e) = repo
            .record_compaction(session_id, &first.id, &last.id, &summary.id)
            .await
        {
            eprintln!("[session_db] 写入压缩记录失败（按旧规则切片）: {}", e);
        }
    }
    Ok(())
}
