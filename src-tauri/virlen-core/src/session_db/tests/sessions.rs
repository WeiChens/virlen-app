//! 会话 / 消息读写、分页与用户消息索引的回归测试

use super::{open_tmp, open_tmp_with_path, test_message, test_session};
use crate::agent::types::Message;
use crate::session_db::maintenance::DbMaintenance;
use crate::session_db::repo::SessionRepo;
use serde_json::json;

#[tokio::test]
async fn upsert_and_read_roundtrip() {
    let repo = open_tmp();
    let s = test_session("s1", "title", 100);
    repo.upsert_session(&s).await.unwrap();

    let loaded = repo.get_session("s1").await.unwrap().unwrap();
    assert_eq!(loaded.id, "s1");
    assert_eq!(loaded.title, "title");
    assert_eq!(loaded.model_id, "gpt-4o");
    assert_eq!(loaded.tags, vec!["tag1".to_string()]);
    assert_eq!(loaded.allowed_tools, Some(vec!["read_file".to_string()]));
    assert_eq!(loaded.system_prompt_manually_edited, Some(true));
    assert_eq!(loaded.params.max_tokens, 1000);
}

#[tokio::test]
async fn upsert_is_idempotent() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "v1", 100)).await.unwrap();
    repo.upsert_session(&test_session("s1", "v2", 200)).await.unwrap();
    let loaded = repo.get_session("s1").await.unwrap().unwrap();
    assert_eq!(loaded.title, "v2");
    assert_eq!(loaded.updated_at, 200);
}

/// 归档标记：写入 / 读回 / 覆盖（侧栏「归档」的落库口径）
///
/// 单看 get_session 不够：侧栏列表走 `list_sessions`，两处都得把标记带出来，
/// 否则「归档了但刷新后又变回来」。
#[tokio::test]
async fn archived_flag_roundtrips_and_clears() {
    let repo = open_tmp();
    let mut s = test_session("s1", "title", 100);
    s.archived = true;
    repo.upsert_session(&s).await.unwrap();

    assert!(repo.get_session("s1").await.unwrap().unwrap().archived);
    assert!(
        repo.list_sessions().await.unwrap()[0].archived,
        "列表投影也必须带归档标记"
    );

    // 取消归档（同一行 upsert）→ 库里的标记真的回到 0
    s.archived = false;
    repo.upsert_session(&s).await.unwrap();
    assert!(!repo.get_session("s1").await.unwrap().unwrap().archived);
}

/// 会话级自动继续配置（`sessions.auto_continue` JSON）：写入 / 读回（单查与列表投影）/
/// 改回默认值也要真的清掉（会话隔离的持久化口径，见 `docs/auto-continue-plan.md`）
#[tokio::test]
async fn auto_continue_prefs_roundtrip_and_lists() {
    use crate::agent::types::AutoContinuePrefs;
    let repo = open_tmp();
    let mut s = test_session("s1", "title", 100);
    s.auto_continue = AutoContinuePrefs {
        enabled: true,
        max_rounds: 7,
        stop_prompt: "测试通过即结束".into(),
    };
    repo.upsert_session(&s).await.unwrap();

    let loaded = repo.get_session("s1").await.unwrap().unwrap();
    assert_eq!(loaded.auto_continue, s.auto_continue);
    assert_eq!(
        repo.list_sessions().await.unwrap()[0].auto_continue,
        s.auto_continue,
        "列表投影也必须带会话级自动继续配置"
    );

    // 改回默认（关 / 30 / 空串）→ 同一行 upsert 后库里的值真的变化
    s.auto_continue = AutoContinuePrefs::default();
    repo.upsert_session(&s).await.unwrap();
    let reset = repo.get_session("s1").await.unwrap().unwrap();
    assert!(!reset.auto_continue.enabled);
    assert_eq!(reset.auto_continue.max_rounds, 30);
    assert_eq!(reset.auto_continue.stop_prompt, "");
    assert_eq!(reset.auto_continue, AutoContinuePrefs::default());
}

#[tokio::test]
async fn append_and_get_messages_ordered() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[test_message("m1", "user"), test_message("m2", "assistant")],
    )
    .await
    .unwrap();

    let msgs = repo.get_messages("s1").await.unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].id, "m1");
    assert_eq!(msgs[1].id, "m2");
    // 会话时间不变：落库消息（AI 回复 / 工具结果）不得刷新 updated_at，
    // 它只由前端「用户发送消息」那一次 upsert_session 写入。
    let s = repo.get_session("s1").await.unwrap().unwrap();
    assert_eq!(s.updated_at, 100, "写消息不应刷新会话时间");
}

#[tokio::test]
async fn message_writes_never_refresh_session_time() {
    // 回归（产品语义）：会话时间 = 用户最后一次发言的时间。
    // AI 回复 / 工具结果 / 迭代反馈的落库都不得改写 updated_at，
    // 只有前端「用户发送消息」那一瞬间的 upsert_session 会写它。
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[
            test_message("m1", "user"),
            test_message("m2", "assistant"),
            test_message("m3", "tool"),
        ],
    )
    .await
    .unwrap();
    repo.append_messages("s1", &[test_message("m4", "assistant")])
        .await
        .unwrap();
    let s = repo.get_session("s1").await.unwrap().unwrap();
    assert_eq!(s.updated_at, 100, "写消息不应刷新会话时间");

    // 只有 upsert_session（用户发言时前端调用）才刷新
    repo.upsert_session(&test_session("s1", "t", 500))
        .await
        .unwrap();
    let s2 = repo.get_session("s1").await.unwrap().unwrap();
    assert_eq!(s2.updated_at, 500);
}

#[tokio::test]
async fn append_messages_idempotent() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages("s1", &[test_message("m1", "user")]).await.unwrap();
    repo.append_messages("s1", &[test_message("m1", "user")]).await.unwrap();
    let msgs = repo.get_messages("s1").await.unwrap();
    assert_eq!(msgs.len(), 1, "重复写入同一 id 应幂等");
}

#[tokio::test]
async fn reappend_keeps_message_order() {
    // 回归：重复写入已存在的“中间消息”不得改变读取顺序（保留原 rowid）
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages("s1", &[test_message("m1", "user")]).await.unwrap();
    repo.append_messages(
        "s1",
        &[test_message("m2", "assistant"), test_message("m3", "tool")],
    )
    .await
    .unwrap();
    repo.append_messages("s1", &[test_message("m1", "user")]).await.unwrap();
    let msgs = repo.get_messages("s1").await.unwrap();
    let ids: Vec<&str> = msgs.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec!["m1", "m2", "m3"], "重复写入同 id 不应把消息挪到末尾");
}

#[tokio::test]
async fn replace_messages_swaps_all() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[test_message("m1", "user"), test_message("m2", "assistant")],
    )
    .await
    .unwrap();
    // 压缩后整体替换为新的消息列表
    repo.replace_messages(
        "s1",
        &[test_message("m9", "user"), test_message("m10", "assistant")],
    )
    .await
    .unwrap();
    let msgs = repo.get_messages("s1").await.unwrap();
    assert_eq!(msgs.len(), 2, "替换后不应残留旧消息");
    assert_eq!(msgs[0].id, "m9");
    assert_eq!(msgs[1].id, "m10");
    // 压缩（整批替换）也不是用户发言 → 会话时间保持原值
    let s = repo.get_session("s1").await.unwrap().unwrap();
    assert_eq!(s.updated_at, 100, "整批替换消息不应刷新会话时间");
}

#[tokio::test]
async fn delete_removes_session_and_messages() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages("s1", &[test_message("m1", "user")]).await.unwrap();
    repo.record_compaction("s1", "m1", "m1", "sum1")
        .await
        .unwrap();
    repo.delete_session("s1").await.unwrap();
    assert!(repo.get_session("s1").await.unwrap().is_none());
    assert!(repo.get_messages("s1").await.unwrap().is_empty());
    // 压缩遮罩记录也跟着会话走：漏了它，删掉的会话还在库里留一份记录
    assert!(repo.list_compactions("s1").await.unwrap().is_empty());
}

/// 造一条 content 很大的消息：页级空闲页要够量才观察得到回收
fn big_message(id: &str, kb: usize) -> Message {
    let mut m = test_message(id, "tool");
    m.content = json!("x".repeat(kb * 1024));
    m
}

/// 回归：删会话必须把它占的盘空间还回去，不能等用户去设置里点「立即整理」。
///
/// 两条路：首次大删除 → 一次性切 `auto_vacuum=INCREMENTAL`（VACUUM）+ 增量回收 + WAL 截断；
/// 之后的小删除 → 只走增量回收（不再 VACUUM），空闲页当场归零。
///
/// `VACUUM` 需要 SQLite 临时目录可写：本机跑 `cargo test` 时把 `TEMP` 指到工作区（同
/// `maintenance::tests` 的注记）。
#[tokio::test]
async fn delete_reclaims_freed_space() {
    let (repo, db) = open_tmp_with_path();
    let m = DbMaintenance::new(db, repo.conn.clone());
    repo.upsert_session(&test_session("s1", "t", 100))
        .await
        .unwrap();
    let msgs: Vec<Message> = (0..2000)
        .map(|i| big_message(&format!("m{}", i), 4))
        .collect();
    repo.append_messages("s1", &msgs).await.unwrap();
    // 先把 WAL 并回主库：否则「删除前的大小」还停在旧值上
    m.checkpoint_truncate().await.unwrap();
    let before = m.stats().unwrap();

    repo.delete_session("s1").await.unwrap();

    let after = m.stats().unwrap();
    assert_eq!(after.message_count, 0);
    assert_eq!(
        after.auto_vacuum, 2,
        "首次大删除后库应切到 INCREMENTAL（之后每次删除都不必再 VACUUM）"
    );
    assert_eq!(after.freelist_pages, 0, "删除后不应留下空闲页");
    assert!(
        after.page_bytes < before.page_bytes,
        "删除应真的回收页: {:?} -> {:?}",
        before.page_bytes,
        after.page_bytes
    );
    assert_eq!(after.wal_bytes, 0, "删除后 -wal 应被截为零");

    // 已切到 INCREMENTAL：再删一个小会话也不必 VACUUM，空闲页照样当场归还
    repo.upsert_session(&test_session("s2", "t", 100))
        .await
        .unwrap();
    repo.append_messages("s2", &[big_message("n1", 16)])
        .await
        .unwrap();
    m.checkpoint_truncate().await.unwrap();
    repo.delete_session("s2").await.unwrap();
    let small = m.stats().unwrap();
    assert_eq!(small.freelist_pages, 0, "小删除也要归还空闲页");
    assert_eq!(small.auto_vacuum, 2);
}

#[tokio::test]
async fn append_after_delete_is_skipped_and_purge_reclaims_orphans() {
    // 回归：删除会话与进行中的 run 是天然竞态 —— 会话行（连同消息）已删、引擎仍在落库，
    // 不拦就会写入 session_id 指向不存在会话的孤儿消息：查询查不到（检索是 JOIN sessions）、
    // 清理逻辑也不碰，只会让数据库文件只增不减。
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();

    // 会话存活 → 引擎落库照常写入
    assert!(repo
        .append_messages_if_alive("s1", &[test_message("m1", "user")])
        .await
        .unwrap());

    // 用户删除会话 → 后续引擎落库必须整体跳过（不写任何行）
    repo.delete_session("s1").await.unwrap();
    assert!(!repo
        .append_messages_if_alive("s1", &[test_message("m2", "assistant")])
        .await
        .unwrap());
    assert!(repo.get_messages("s1").await.unwrap().is_empty());

    // 历史遗留的孤儿行（旧版本：删会话时引擎还在跑）由启动兜底清理回收。
    // 直接用不校验存活的 append_messages 造出孤儿，模拟旧数据。
    repo.append_messages("ghost", &[test_message("m3", "assistant")])
        .await
        .unwrap();
    assert_eq!(repo.purge_orphan_messages().await.unwrap(), 1);
    assert!(repo.get_messages("ghost").await.unwrap().is_empty());
    // 幂等：再跑一次无行可删
    assert_eq!(repo.purge_orphan_messages().await.unwrap(), 0);
}

#[tokio::test]
async fn truncate_removes_target_and_after() {
    // 回归：前端删除用户消息时，DB 必须同步删除该消息及其之后的全部消息，
    // 否则重启后已删除消息会从 SQLite「复活」。
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    let msgs: Vec<Message> = (1..=5)
        .map(|i| test_message(&format!("m{}", i), "user"))
        .collect();
    repo.append_messages("s1", &msgs).await.unwrap();

    repo.truncate_messages_from("s1", "m3").await.unwrap();

    let ids: Vec<String> = repo
        .get_messages("s1")
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, vec!["m1", "m2"], "应删除目标及其之后的消息");
    // 删除消息不是用户发言 → 会话时间不变
    assert_eq!(
        repo.get_session("s1").await.unwrap().unwrap().updated_at,
        100,
        "删除消息不应刷新会话时间"
    );
}

#[tokio::test]
async fn truncate_missing_message_is_noop() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[test_message("m1", "user"), test_message("m2", "assistant")],
    )
    .await
    .unwrap();

    // 目标不存在：子查询为 NULL → 不应误删任何行
    repo.truncate_messages_from("s1", "nope").await.unwrap();

    assert_eq!(repo.get_messages("s1").await.unwrap().len(), 2);
}

#[tokio::test]
async fn truncate_does_not_touch_other_sessions() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.upsert_session(&test_session("s2", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[test_message("a1", "user"), test_message("a2", "assistant")],
    )
    .await
    .unwrap();
    repo.append_messages(
        "s2",
        &[test_message("b1", "user"), test_message("b2", "assistant")],
    )
    .await
    .unwrap();

    repo.truncate_messages_from("s1", "a1").await.unwrap();

    assert!(repo.get_messages("s1").await.unwrap().is_empty());
    let other: Vec<String> = repo
        .get_messages("s2")
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(other, vec!["b1", "b2"], "不应影响其它会话");
}

#[tokio::test]
async fn replace_from_rewrites_suffix_and_keeps_prefix() {
    // 回归（B 方案）：发送/修复时内存里只有「连续后缀窗口」，回写修复结果不得抹掉更早的历史。
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    let msgs: Vec<Message> = (1..=5)
        .map(|i| test_message(&format!("m{}", i), "user"))
        .collect();
    repo.append_messages("s1", &msgs).await.unwrap();

    // 从 m3 起替换：前缀 m1/m2 原样保留，后缀换成 m3b/m4b
    repo.replace_messages_from(
        "s1",
        "m3",
        &[
            test_message("m3b", "assistant"),
            test_message("m4b", "tool"),
        ],
    )
    .await
    .unwrap();

    let ids: Vec<String> = repo
        .get_messages("s1")
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, vec!["m1", "m2", "m3b", "m4b"], "只替换后缀，保留更早历史");
    // 修复回写不是用户发言 → 会话时间不变
    assert_eq!(
        repo.get_session("s1").await.unwrap().unwrap().updated_at,
        100,
        "后缀替换不应刷新会话时间"
    );
}

#[tokio::test]
async fn replace_from_first_message_equals_full_replace() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[test_message("m1", "user"), test_message("m2", "assistant")],
    )
    .await
    .unwrap();
    repo.replace_messages_from("s1", "m1", &[test_message("only", "user")])
        .await
        .unwrap();
    let ids: Vec<String> = repo
        .get_messages("s1")
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, vec!["only"], "从第一条起替换 = 全量替换");
}

#[tokio::test]
async fn replace_from_missing_message_is_noop() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[test_message("m1", "user"), test_message("m2", "assistant")],
    )
    .await
    .unwrap();
    // 目标不存在：不删除任何行、也不写入
    repo.replace_messages_from("s1", "nope", &[test_message("x", "user")])
        .await
        .unwrap();
    let ids: Vec<String> = repo
        .get_messages("s1")
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, vec!["m1", "m2"]);
}

#[tokio::test]
async fn list_sessions_sorted_desc() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("a", "A", 100)).await.unwrap();
    repo.upsert_session(&test_session("b", "B", 300)).await.unwrap();
    repo.upsert_session(&test_session("c", "C", 200)).await.unwrap();
    let list = repo.list_sessions().await.unwrap();
    let ids: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids, vec!["b", "c", "a"]);
}

#[tokio::test]
async fn page_returns_tail_window_in_order() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    let msgs: Vec<Message> = (1..=10)
        .map(|i| test_message(&format!("m{}", i), "user"))
        .collect();
    repo.append_messages("s1", &msgs).await.unwrap();

    // 尾部窗口：最后 4 条（且为升序）
    let p1 = repo.get_message_page("s1", 4, None).await.unwrap();
    let ids1: Vec<&str> = p1.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids1, vec!["m7", "m8", "m9", "m10"]);
    assert!(p1.has_more);
    let cursor1 = p1.oldest_rowid.expect("尾部页应有 oldest_rowid");

    // 向上回补：再取 4 条
    let p2 = repo.get_message_page("s1", 4, Some(cursor1)).await.unwrap();
    let ids2: Vec<&str> = p2.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids2, vec!["m3", "m4", "m5", "m6"]);
    assert!(p2.has_more);
    let cursor2 = p2.oldest_rowid.unwrap();

    // 最后一页：只剩 2 条，无更多
    let p3 = repo.get_message_page("s1", 4, Some(cursor2)).await.unwrap();
    let ids3: Vec<&str> = p3.messages.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids3, vec!["m1", "m2"]);
    assert!(!p3.has_more);
}

#[tokio::test]
async fn page_marks_no_more_when_session_smaller_than_limit() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[test_message("m1", "user"), test_message("m2", "assistant")],
    )
    .await
    .unwrap();
    let p = repo.get_message_page("s1", 60, None).await.unwrap();
    assert_eq!(p.messages.len(), 2);
    assert!(!p.has_more, "消息数少于 limit 时不应标记 has_more");
}

#[tokio::test]
async fn page_is_empty_for_missing_session() {
    let repo = open_tmp();
    let p = repo.get_message_page("nope", 60, None).await.unwrap();
    assert!(p.messages.is_empty());
    assert!(!p.has_more);
    assert!(p.oldest_rowid.is_none());
}

#[tokio::test]
async fn user_message_refs_only_returns_user_messages_in_order() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    let mut assistant = test_message("m2", "assistant");
    assistant.content = json!("assistant reply");
    // 带图片块 + 文本块的 user 消息：摘要应只取 text 块
    let mut with_image = test_message("m3", "user");
    with_image.content = json!([
        { "type": "image_url", "image_url": { "url": "data:image/png;base64,AAAA" } },
        { "type": "text", "text": "看看这张图" }
    ]);
    repo.append_messages(
        "s1",
        &[
            test_message("m1", "user"),
            assistant,
            with_image,
            test_message("m4", "tool"),
        ],
    )
    .await
    .unwrap();

    let refs = repo.get_user_message_refs("s1").await.unwrap();
    let ids: Vec<&str> = refs.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, vec!["m1", "m3"], "只返回 user 消息且保持插入顺序");
    assert_eq!(refs[0].preview, "hello");
    assert_eq!(refs[1].preview, "看看这张图");
}

#[tokio::test]
async fn user_message_refs_truncates_preview_to_420_chars() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    let mut long = test_message("m1", "user");
    long.content = json!("字".repeat(600));
    repo.append_messages("s1", &[long]).await.unwrap();

    let refs = repo.get_user_message_refs("s1").await.unwrap();
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0].preview.chars().count(), 420);
}

#[tokio::test]
async fn context_messages_start_at_last_summary() {
    // 回归：断点恢复等「以库为权威回读上下文」只需最后一个 summary 及其之后的消息
    //（请求组装会丢掉更早的历史），不必把已被压缩的旧历史读进内存。
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[
            test_message("m1", "user"),
            test_message("m2", "assistant"),
            test_message("sum1", "summary"),
            test_message("m3", "user"),
            test_message("m4", "assistant"),
        ],
    )
    .await
    .unwrap();

    let ids: Vec<String> = repo
        .get_context_messages("s1")
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, vec!["sum1", "m3", "m4"], "上下文应从最后一条 summary 起");
}

#[tokio::test]
async fn context_messages_use_latest_summary() {
    // 多次压缩：只从**最后**一条 summary 起（更早的 summary 及其之前的消息都已进过上下文）
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[
            test_message("m1", "user"),
            test_message("sum1", "summary"),
            test_message("m2", "user"),
            test_message("sum2", "summary"),
            test_message("m3", "user"),
        ],
    )
    .await
    .unwrap();

    let ids: Vec<String> = repo
        .get_context_messages("s1")
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, vec!["sum2", "m3"]);
}

#[tokio::test]
async fn context_messages_without_summary_return_all() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[test_message("m1", "user"), test_message("m2", "assistant")],
    )
    .await
    .unwrap();
    let ids: Vec<String> = repo
        .get_context_messages("s1")
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, vec!["m1", "m2"], "无 summary 时应返回全部消息");
}

#[tokio::test]
async fn context_messages_empty_for_missing_session() {
    let repo = open_tmp();
    assert!(repo.get_context_messages("nope").await.unwrap().is_empty());
}

#[tokio::test]
async fn context_messages_isolated_per_session() {
    // summary 是「按会话」的：s2 的 summary 不应改变 s1 的上下文边界
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.upsert_session(&test_session("s2", "t", 100)).await.unwrap();
    repo.append_messages("s2", &[test_message("x1", "summary")])
        .await
        .unwrap();
    repo.append_messages(
        "s1",
        &[test_message("m1", "user"), test_message("m2", "assistant")],
    )
    .await
    .unwrap();
    let ids: Vec<String> = repo
        .get_context_messages("s1")
        .await
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    assert_eq!(ids, vec!["m1", "m2"], "其它会话的 summary 不影响本会话");
}

/// §11.50：同一 `tool_call_id` 的 tool 返回在库里只允许一条 —— 后写的真实结果覆盖先落的「程序中断」占位。
///
/// 两者 **id 不同**（占位由前端生成、真实结果由引擎生成），只靠 `ON CONFLICT(id)` 的 upsert 拦不住；
/// 库里留下两条同 id 的 tool 消息后，下次请求必被服务端 400 拒绝
/// （`Messages with role 'tool' must be a response to a preceding message with 'tool_calls'`）。
#[tokio::test]
async fn same_tool_call_id_overwrites_instead_of_duplicating() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages("s1", &[test_message("m1", "user")]).await.unwrap();

    // 前端补的「程序中断」占位先落库
    let mut placeholder = test_message("ph1", "tool");
    placeholder.tool_call_id = Some("call_c1".into());
    placeholder.content = json!("程序中断");
    placeholder.is_error = Some(true);
    repo.append_messages("s1", &[placeholder]).await.unwrap();

    // 引擎随后才落真实结果（id 与占位不同）
    let mut real = test_message("real1", "tool");
    real.tool_call_id = Some("call_c1".into());
    real.content = json!("Command cancelled by the user");
    repo.append_messages("s1", &[real]).await.unwrap();

    let msgs = repo.get_messages("s1").await.unwrap();
    let ids: Vec<&str> = msgs.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec!["m1", "ph1"], "同 tool_call_id 只留一行，且不被挪到末尾");
    assert_eq!(
        msgs[1].content,
        json!("Command cancelled by the user"),
        "后写的真实结果覆盖占位"
    );
    assert_eq!(
        msgs[1].is_error, None,
        "整行被覆盖：占位原先的 is_error=true 不应残留"
    );
}

/// 不同 `tool_call_id` 的返回照常各占一行（覆盖逻辑不得误伤）
#[tokio::test]
async fn distinct_tool_call_ids_are_appended() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    let mut t1 = test_message("t1", "tool");
    t1.tool_call_id = Some("call_a".into());
    let mut t2 = test_message("t2", "tool");
    t2.tool_call_id = Some("call_b".into());
    repo.append_messages("s1", &[t1, t2]).await.unwrap();

    let msgs = repo.get_messages("s1").await.unwrap();
    assert_eq!(msgs.len(), 2);
    assert_eq!(msgs[0].tool_call_id.as_deref(), Some("call_a"));
    assert_eq!(msgs[1].tool_call_id.as_deref(), Some("call_b"));
}

/// 同一批写入里含同 id 的两条 tool 返回（前端回写窗口 / 整表替换）→ 只落一行，后写的胜出
#[tokio::test]
async fn replace_messages_from_keeps_single_result_per_call() {
    let repo = open_tmp();
    repo.upsert_session(&test_session("s1", "t", 100)).await.unwrap();
    repo.append_messages(
        "s1",
        &[test_message("m1", "user"), test_message("m2", "assistant")],
    )
    .await
    .unwrap();

    let mut placeholder = test_message("ph1", "tool");
    placeholder.tool_call_id = Some("call_c1".into());
    placeholder.content = json!("程序中断");
    let mut real = test_message("real1", "tool");
    real.tool_call_id = Some("call_c1".into());
    real.content = json!("真实结果");
    repo.replace_messages_from("s1", "m2", &[test_message("m2", "assistant"), placeholder, real])
        .await
        .unwrap();

    let msgs = repo.get_messages("s1").await.unwrap();
    let ids: Vec<&str> = msgs.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec!["m1", "m2", "ph1"], "同 id 的两条 tool 返回只落一行");
    assert_eq!(msgs[2].content, json!("真实结果"));
}
