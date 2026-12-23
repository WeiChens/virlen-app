//! `SqliteSessionRepo`：会话持久化的 rusqlite 实现
//!
//! WAL + Mutex 单写连接 + spawn_blocking：写路径全部在阻塞线程里跑，不占用 tokio 工作线程。
//! 会话 / 消息 / 检索的 trait 实现集中在此；消息查询与用量账本的具体实现分别见
//! `message_query.rs` 与 `usage.rs`，本文件只做转发。

use crate::agent::context::CompactionMask;
use crate::agent::types::{Message, Session};
use crate::attachment::AttachmentStore;
use crate::session_db::maintenance::{reclaim_after_delete, WAL_SIZE_LIMIT};
use crate::session_db::message_query;
use crate::session_db::repo::SessionRepo;
use crate::session_db::row::{
    content_text_preview, message_from_row, message_from_row_with_id, message_insert_params,
    row_err, session_from_row, session_insert_params,
};
use crate::session_db::schema::{
    backfill_text_plain, init_schema, FTS_TRIGGERS_DDL, SCHEMA_VERSION, SEARCH_INDEX_DDL,
};
use crate::session_db::types::{
    MessagePage, MessageSearchPage, MessageTimelinePage, MessageWindow, SearchCursor, SessionStat,
    TailRepair, UserMessageRef,
};
use crate::session_db::usage::{
    self, backfill_usage_ledger, repair_usage_ledger_model, UsageEntry, UsageQuery,
    UsageRecordPage, UsageStats,
};
use async_trait::async_trait;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub struct SqliteSessionRepo {
    pub(crate) conn: Arc<Mutex<Connection>>,
    /// 图片附件仓库（`<数据目录>/attachments`）：**所有落库路径在写前把内联 base64 外置**，
    /// 库里因此不再堆积图片字节（见 `crate::attachment` 模块头）。
    attachments: AttachmentStore,
    /// 历史数据迁移（回填 `text_plain` + 重建 FTS）是否已完成。
    /// 未完成时 `search_messages` 回退到旧的 `LIKE content` 路径，保证检索依然正确（略慢）。
    migration_done: Arc<AtomicBool>,
}

impl SqliteSessionRepo {
    /// 打开（或创建）数据库并初始化表结构（**不做耗时迁移**）：快速 schema 初始化（建表 /
    /// 补列 / 建 FTS 表 / 空库建索引）同步完成，大批量回填与索引重建交给后台 `migrate()`，
    /// 避免超大库首次启动卡住。
    pub fn open(db_path: &std::path::Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("创建数据目录失败: {}", e))?;
        }
        let conn = Connection::open(db_path).map_err(|e| format!("打开 SQLite 失败: {}", e))?;
        // WAL：读不阻塞写，适合「JS 只读 + Rust 写」并发场景
        let _ = conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;");
        // WAL 文件封顶（见 `maintenance::WAL_SIZE_LIMIT`）：不设上限时 `-wal` 会一直保持
        // 历史高水位（实测 99 MB），而它只是「还没并进主库的页」，本不该长期占盘。
        let _ = conn.pragma_update(None, "journal_size_limit", WAL_SIZE_LIMIT);
        // ── 读放大三项（大库上的纯收益，失败一律忽略：老 SQLite / 特殊文件系统不支持时
        //    只是没这层优化，不能因此打不开库）──
        // 1. page cache 32MB：分页、检索、统计都吃它（默认 2MB，1.4GB 的库上几乎每次都回盘）
        let _ = conn.pragma_update(None, "cache_size", -32_000);
        // 2. 只读 mmap 256MB：顺序扫（题材式分页 / FTS）少一次内存→内核拷贝；
        //    32 位平台不适用（地址空间不够），只在 64 位开
        #[cfg(target_pointer_width = "64")]
        let _ = conn.pragma_update(None, "mmap_size", 268_435_456i64);
        // 3. 临时表 / 排序用内存（`ORDER BY` + FTS 的 transient 索引）；2 = MEMORY
        let _ = conn.pragma_update(None, "temp_store", 2);
        let migration_done = init_schema(&conn)?;
        // 附件目录与库同级（`<data_dir>/attachments`）：库被搬走 / 备份时图片跟着走
        let attachments = AttachmentStore::new(db_path.parent().unwrap_or_else(|| std::path::Path::new(".")));
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
            attachments,
            migration_done: Arc::new(AtomicBool::new(migration_done)),
        })
    }

    /// 后台迁移是否已完成（未完成时检索回退到旧的 `LIKE content` 路径）
    pub fn migration_done(&self) -> bool {
        self.migration_done.load(Ordering::Acquire)
    }

    /// 执行历史数据迁移：回填 `text_plain` 并重建 FTS 索引（幂等、可重入），由 `init_session_db`
    /// 后台调用。耗时回填按批进行、批间释放连接锁；「建索引 + 重建 FTS + 建触发器 + 落版本号」
    /// 在同一把锁内原子完成，避免新写入漏建索引。
    pub async fn migrate(&self) -> Result<(), String> {
        if self.migration_done() {
            return Ok(());
        }
        let conn = self.conn.clone();
        let done = self.migration_done.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            backfill_text_plain(&conn)?;
            // v1 → v2：从 messages.usage 回填历史用量（幂等；否则老用户升级后统计从 0 开始）
            backfill_usage_ledger(&conn)?;
            // v2 → v3：修补历史流水的 model（回填早于本修补的用户，历史用量费用会是 0）
            repair_usage_ledger_model(&conn)?;
            {
                let c = conn.lock().unwrap();
                c.execute_batch(SEARCH_INDEX_DDL)
                    .map_err(|e| format!("初始化检索索引失败: {}", e))?;
                c.execute("INSERT INTO messages_fts(messages_fts) VALUES('rebuild')", [])
                    .map_err(|e| format!("重建 FTS 索引失败: {}", e))?;
                c.execute_batch(FTS_TRIGGERS_DDL)
                    .map_err(|e| format!("初始化 FTS 触发器失败: {}", e))?;
                c.pragma_update(None, "user_version", SCHEMA_VERSION)
                    .map_err(|e| format!("更新 schema 版本失败: {}", e))?;
            }
            done.store(true, Ordering::Release);
            Ok(())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }
    /// 历史消息里的内联图片外置（P0-1 回填）：把老库里还躺着 base64 的消息换成
    /// `attachment://` 引用。幂等、分批（批间释放连接锁），无待处理数据时只多一次查询。
    ///
    /// 返回实际改造的行数。
    pub async fn backfill_attachments(&self) -> Result<usize, String> {
        let conn = self.conn.clone();
        let store = self.attachments.clone();
        tokio::task::spawn_blocking(move || {
            crate::session_db::schema::backfill_attachments(&conn, &store)
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    /// 启动兜底：把**最近活跃会话**的尾部崩溃残留收口一遍（返回改动过的会话数）。
    ///
    /// 为什么不只依赖「打开会话时修复」：拿到会话的路径有多条（点击 / 托盘 / 手机 /
    /// 启动恢复），任何一条没走到，半截回复就会一直停在 `pending`。启动时统一扫一遍是
    /// 唯一不依赖前端时序的收口点（UI 侧还有一道展示兜底，见 `message-bubble`）。
    ///
    /// 只扫最近 `STARTUP_REPAIR_SESSIONS` 个会话：崩溃只可能发生在「刚才在用的那个」，
    /// 而每个会话的代价只是一条按 `session_id` 索引的尾部查询（20 行）。
    pub async fn repair_recent_tails(&self) -> Result<usize, String> {
        let ids: Vec<String> = {
            let conn = self.conn.clone();
            tokio::task::spawn_blocking(move || -> Result<Vec<String>, String> {
                let conn = conn.lock().unwrap();
                let mut stmt = conn
                    .prepare("SELECT id FROM sessions ORDER BY updated_at DESC LIMIT ?1")
                    .map_err(|e| format!("准备会话列表查询失败: {}", e))?;
                let rows = stmt
                    .query_map(params![STARTUP_REPAIR_SESSIONS as i64], |row| {
                        row.get::<_, String>(0)
                    })
                    .map_err(|e| e.to_string())?;
                rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
            })
            .await
            .map_err(|e| format!("DB task join error: {}", e))??
        };
        let mut changed = 0;
        for id in ids {
            match self.repair_tail(&id).await {
                Ok(report) if report.changed() => changed += 1,
                Ok(_) => {}
                // 单个会话失败不该拖住其它会话（下次打开它时会再试一次）
                Err(e) => eprintln!("[session_db] 启动修复会话 {} 失败: {}", id, e),
            }
        }
        Ok(changed)
    }
}

// ==================== SessionRepo 实现 ====================

#[async_trait]
impl SessionRepo for SqliteSessionRepo {
    async fn upsert_session(&self, session: &Session) -> Result<(), String> {
        let conn = self.conn.clone();
        let session = session.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let conn = conn.lock().unwrap();
            let params = session_insert_params(&session)?;
            conn.execute(
                r#"
INSERT INTO sessions (
  id, title, provider_config_id, model_id, system_prompt, params,
  created_at, updated_at, pinned, tags, workspace, agent_id,
  allowed_tools, skills, system_prompt_manually_edited, archived, auto_continue
) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17)
ON CONFLICT(id) DO UPDATE SET
  title=excluded.title,
  provider_config_id=excluded.provider_config_id,
  model_id=excluded.model_id,
  system_prompt=excluded.system_prompt,
  params=excluded.params,
  updated_at=excluded.updated_at,
  pinned=excluded.pinned,
  tags=excluded.tags,
  workspace=excluded.workspace,
  agent_id=excluded.agent_id,
  allowed_tools=excluded.allowed_tools,
  skills=excluded.skills,
  system_prompt_manually_edited=excluded.system_prompt_manually_edited,
  archived=excluded.archived,
  auto_continue=excluded.auto_continue
"#,
                rusqlite::params_from_iter(params.iter().map(|p| p.as_ref())),
            )
            .map_err(|e| format!("写入会话失败: {}", e))?;
            Ok(())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    async fn append_messages(
        &self,
        session_id: &str,
        messages: &[Message],
    ) -> Result<(), String> {
        self.append_messages_inner(session_id, messages, false)
            .await
            .map(|_| ())
    }

    async fn append_messages_if_alive(
        &self,
        session_id: &str,
        messages: &[Message],
    ) -> Result<bool, String> {
        self.append_messages_inner(session_id, messages, true).await
    }

    async fn replace_messages(
        &self,
        session_id: &str,
        messages: &[Message],
    ) -> Result<(), String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        let mut messages = messages.to_vec();
        let attachments = self.attachments.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            // 写前外置图片：库里只留 `attachment://` 引用（见 `crate::attachment`）
            attachments.externalize_messages(&mut messages);
            let conn = conn.lock().unwrap();
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| format!("开启事务失败: {}", e))?;
            tx.execute(
                "DELETE FROM messages WHERE session_id=?1",
                params![session_id],
            )
            .map_err(|e| format!("清空消息失败: {}", e))?;
            {
                let mut stmt = tx
                    .prepare(
                        r#"
INSERT INTO messages (
  id, session_id, role, content, tool_calls, reasoning_content, tool_call_id,
  is_error, elapsed_ms, reasoning_elapsed_ms, ui_data, timestamp, streaming,
  model, usage, image_vision_analyze_optimize, image_vision_analyze_result, text_plain
) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)
"#,
                    )
                    .map_err(|e| format!("准备消息写入失败: {}", e))?;
                for m in &messages {
                    write_message(&tx, &mut stmt, &session_id, m)?;
                }
            }
            // 整体替换可能把某条 summary 一并换掉（删消息 / 清空会话都走这里）→ 它的遮罩跟着走
            prune_compactions_without_summary(&tx, &session_id)?;
            tx.commit().map_err(|e| format!("提交事务失败: {}", e))?;
            Ok(())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    async fn truncate_messages_from(
        &self,
        session_id: &str,
        message_id: &str,
    ) -> Result<(), String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        let message_id = message_id.to_string();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let conn = conn.lock().unwrap();
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| format!("开启事务失败: {}", e))?;
            // 删除目标消息及其之后（rowid >= 目标）的全部消息。
            // 目标不存在时子查询为 NULL → 条件不成立 → 不删除任何行（安全幂等）。
            tx.execute(
                "DELETE FROM messages \
                 WHERE session_id=?1 \
                   AND rowid >= (SELECT rowid FROM messages WHERE id=?2 AND session_id=?1)",
                params![session_id, message_id],
            )
            .map_err(|e| format!("删除消息失败: {}", e))?;
            // 被截掉的尾巴里可能正躺着一条 summary（界面上右键删除）→ 指向它的遮罩必须同步清掉，
            // 否则下次重建上下文会按「没有替身的遮罩」把一整段历史移走
            prune_compactions_without_summary(&tx, &session_id)?;
            tx.commit().map_err(|e| format!("提交事务失败: {}", e))?;
            Ok(())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    async fn replace_messages_from(
        &self,
        session_id: &str,
        from_message_id: &str,
        messages: &[Message],
    ) -> Result<(), String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        let from_message_id = from_message_id.to_string();
        let mut messages = messages.to_vec();
        let attachments = self.attachments.clone();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            // 写前外置图片：库里只留 `attachment://` 引用（见 `crate::attachment`）
            attachments.externalize_messages(&mut messages);
            let conn = conn.lock().unwrap();
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| format!("开启事务失败: {}", e))?;
            // 删除「目标消息及其之后」的后缀；目标不存在 → 子查询为 NULL → 不删任何行
            //（与 `truncate_messages_from` 同一条安全约定），此时也不写入任何内容。
            let deleted = tx
                .execute(
                    "DELETE FROM messages \
                     WHERE session_id=?1 \
                       AND rowid >= (SELECT rowid FROM messages WHERE id=?2 AND session_id=?1)",
                    params![session_id, from_message_id],
                )
                .map_err(|e| format!("删除消息后缀失败: {}", e))?;
            // 目标不存在（删了 0 行）→ 不写入，避免把消息追加到错误位置
            if deleted == 0 {
                tx.commit().map_err(|e| format!("提交事务失败: {}", e))?;
                return Ok(());
            }
            {
                let mut stmt = tx
                    .prepare(
                        r#"
INSERT INTO messages (
  id, session_id, role, content, tool_calls, reasoning_content, tool_call_id,
  is_error, elapsed_ms, reasoning_elapsed_ms, ui_data, timestamp, streaming,
  model, usage, image_vision_analyze_optimize, image_vision_analyze_result, text_plain
) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)
"#,
                    )
                    .map_err(|e| format!("准备消息写入失败: {}", e))?;
                for m in &messages {
                    write_message(&tx, &mut stmt, &session_id, m)?;
                }
            }
            // 后缀替换同理：被换掉的 summary 不能让它的遮罩继续生效
            prune_compactions_without_summary(&tx, &session_id)?;
            tx.commit().map_err(|e| format!("提交事务失败: {}", e))?;
            Ok(())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    async fn list_sessions(&self) -> Result<Vec<Session>, String> {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || -> Result<Vec<Session>, String> {
            let conn = conn.lock().unwrap();
            let mut stmt = conn
                .prepare("SELECT * FROM sessions ORDER BY updated_at DESC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |row| session_from_row(row).map_err(row_err))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    /// 批量统计：消息条数（`GROUP BY`）+ 上下文占用（每会话最新一条带用量的消息）。不逐会话
    /// `get_messages`（大库会把每个会话的全部正文读进内存）；占用口径交给
    /// [`crate::agent::compress::context_tokens`]，这里只挑候选行。
    async fn session_stats(&self) -> Result<Vec<SessionStat>, String> {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || -> Result<Vec<SessionStat>, String> {
            let conn = conn.lock().unwrap();

            // ① 消息条数
            let mut counts: HashMap<String, i64> = HashMap::new();
            {
                let mut stmt = conn
                    .prepare("SELECT session_id, COUNT(*) FROM messages GROUP BY session_id")
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([], |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                    })
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    let (id, n) = r.map_err(|e| e.to_string())?;
                    counts.insert(id, n);
                }
            }

            // ② 上下文占用：谓词 = TS `findContextTokens` 会 return 的两个条件（usage 有值 /
            //    contextTokens > 0），按会话取 rowid 最大行；口径交给 Rust 同一份实现，SQL 不重复。
            let mut ctx: HashMap<String, i64> = HashMap::new();
            {
                let mut stmt = conn
                    .prepare(
                        "SELECT session_id AS stat_session_id, * FROM messages \
                         WHERE rowid IN ( \
                             SELECT MAX(rowid) FROM messages \
                             WHERE usage IS NOT NULL \
                                OR json_extract(ui_data, '$.contextTokens') > 0 \
                             GROUP BY session_id \
                         )",
                    )
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map([], |row| {
                        let id: String = row.get("stat_session_id")?;
                        let m = message_from_row(row).map_err(row_err)?;
                        Ok((id, m))
                    })
                    .map_err(|e| e.to_string())?;
                for r in rows {
                    let (id, m) = r.map_err(|e| e.to_string())?;
                    if let Some(v) =
                        crate::agent::compress::context_tokens(std::slice::from_ref(&m))
                    {
                        ctx.insert(id, v);
                    }
                }
            }

            let mut ids: Vec<String> = counts.keys().chain(ctx.keys()).cloned().collect();
            ids.sort();
            ids.dedup();
            Ok(ids
                .into_iter()
                .map(|session_id| SessionStat {
                    messages: counts.get(&session_id).copied().unwrap_or(0),
                    context_tokens: ctx.get(&session_id).copied(),
                    session_id,
                })
                .collect())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    /// 单会话消息计数：走 `idx_messages_session` 覆盖索引（只读索引条目，不碰正文页）。
    ///
    /// 为什么不用 `session_stats()`：那是全库聚合（含一次全表 `json_extract` 扫描），
    /// 而这里只要一个数字。实测 1.4GB 库 / 11 万条消息：0.77s vs 0.000s。
    async fn message_count(&self, session_id: &str) -> Result<i64, String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        tokio::task::spawn_blocking(move || -> Result<i64, String> {
            let conn = conn.lock().unwrap();
            let mut stmt = conn
                .prepare("SELECT COUNT(*) FROM messages WHERE session_id=?1")
                .map_err(|e| format!("准备消息计数查询失败: {}", e))?;
            stmt.query_row(params![session_id], |row| row.get::<_, i64>(0))
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    async fn get_session(&self, session_id: &str) -> Result<Option<Session>, String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        tokio::task::spawn_blocking(move || -> Result<Option<Session>, String> {
            let conn = conn.lock().unwrap();
            let mut stmt = conn
                .prepare("SELECT * FROM sessions WHERE id=?1")
                .map_err(|e| e.to_string())?;
            let mut rows = stmt
                .query_map(params![session_id], |row| {
                    session_from_row(row).map_err(row_err)
                })
                .map_err(|e| e.to_string())?;
            rows.next().transpose().map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    async fn get_messages(&self, session_id: &str) -> Result<Vec<Message>, String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        tokio::task::spawn_blocking(move || -> Result<Vec<Message>, String> {
            let conn = conn.lock().unwrap();
            let mut stmt = conn
                .prepare("SELECT * FROM messages WHERE session_id=?1 ORDER BY rowid ASC")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![session_id], |row| {
                    message_from_row(row).map_err(row_err)
                })
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    async fn get_context_messages(&self, session_id: &str) -> Result<Vec<Message>, String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        let attachments = self.attachments.clone();
        tokio::task::spawn_blocking(move || -> Result<Vec<Message>, String> {
            let conn = conn.lock().unwrap();
            // 只读「最旧的那条 summary 及其之后」：请求组装本就丢掉 summary 之前的消息，读进内存是
            // 纯浪费（大历史下是恢复慢的主因之一）。无 summary / 无记录 → `rowid >= 0` 恒真 = 取全部。
            // 旧消息仍留库供 `list_messages` / `read_messages` 检索，本查询不删行。
            //
            // ⚠️ 起点必须是 `summary_message_id`，**不能**是 `end_message_id`（被遮罩区间的末条）：
            // 末条本身落在区间内部，从它起读会把「区间末条」当成窗口第一条——那条消息的区间起点
            // 已不在窗口里，`apply_compaction_masks` 会整条记录丢弃（端点缺失），于是
            //   · 单次压缩：残活靠 provider「最后一条 summary」切片兜住（侥幸正确）；
            //   · **两次以上压缩：后一条 mask 生效后上下文里再无 summary 角色**，窗口首条
            //     （无前置 user 的 assistant）会原样发给模型 —— Anthropic 直接 400
            //     （first message must use the user role）。
            // 从 summary 起读则最省内存且自洽：压缩区间全部由 summary 代表，其后即尾巴。
            let mut stmt = conn
                .prepare(
                    "SELECT * FROM messages WHERE session_id=?1 \
                     AND rowid >= IFNULL((SELECT MIN(m.rowid) FROM messages m \
                                          JOIN compactions c ON m.id = c.summary_message_id \
                                          WHERE c.session_id=?1), \
                                         IFNULL((SELECT MAX(rowid) FROM messages \
                                                 WHERE session_id=?1 AND role='summary'), 0)) \
                     ORDER BY rowid ASC",
                )
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![session_id], |row| {
                    message_from_row(row).map_err(row_err)
                })
                .map_err(|e| e.to_string())?;
            let mut messages = rows
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            // 这份结果**唯一的用途是交给模型**：把 `attachment://` 还原成 data URL
            //（库里只存引用，见 `crate::attachment`）。文件已丢失的图降级成文本提示。
            attachments.resolve_messages(&mut messages);
            Ok(messages)
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    async fn get_message_page(
        &self,
        session_id: &str,
        limit: usize,
        before_rowid: Option<i64>,
    ) -> Result<MessagePage, String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        let limit = limit.max(1);
        tokio::task::spawn_blocking(move || -> Result<MessagePage, String> {
            let conn = conn.lock().unwrap();
            // 多取 1 条用于判断「是否还有更早的消息」
            let probe = (limit + 1) as i64;
            let mut rows_buf: Vec<(i64, Message)> = Vec::new();
            match before_rowid {
                Some(before) => {
                    let mut stmt = conn
                        .prepare(
                            "SELECT rowid AS message_rowid, * FROM messages \
                             WHERE session_id=?1 AND rowid < ?2 ORDER BY rowid DESC LIMIT ?3",
                        )
                        .map_err(|e| format!("准备分页查询失败: {}", e))?;
                    let rows = stmt
                        .query_map(params![session_id, before, probe], |row| {
                            message_from_row_with_id(row).map_err(row_err)
                        })
                        .map_err(|e| e.to_string())?;
                    for r in rows {
                        rows_buf.push(r.map_err(|e| e.to_string())?);
                    }
                }
                None => {
                    let mut stmt = conn
                        .prepare(
                            "SELECT rowid AS message_rowid, * FROM messages \
                             WHERE session_id=?1 ORDER BY rowid DESC LIMIT ?2",
                        )
                        .map_err(|e| format!("准备分页查询失败: {}", e))?;
                    let rows = stmt
                        .query_map(params![session_id, probe], |row| {
                            message_from_row_with_id(row).map_err(row_err)
                        })
                        .map_err(|e| e.to_string())?;
                    for r in rows {
                        rows_buf.push(r.map_err(|e| e.to_string())?);
                    }
                }
            }
            let has_more = rows_buf.len() > limit;
            if has_more {
                rows_buf.truncate(limit);
            }
            // 崩溃残留的空壳不展示：引擎每轮会先落一条 `pending` 占位，若进程在首字前退出，
            // 库里就剩一条“什么都没产出”的 assistant 行 —— 界面上只会是一个空气泡。
            // 下一次发送时 `repair_tail` 会把它删掉；这里只是**不展示**，不碰数据。
            rows_buf.retain(|(_, message)| {
                !(is_pending_placeholder(message) && !has_visible_content(message))
            });
            // 查询为 rowid DESC（新→旧），反转为升序（旧→新）
            rows_buf.reverse();
            let oldest_rowid = rows_buf.first().map(|(rid, _)| *rid);
            Ok(MessagePage {
                messages: rows_buf.into_iter().map(|(_, m)| m).collect(),
                has_more,
                oldest_rowid,
            })
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    async fn get_user_message_refs(
        &self,
        session_id: &str,
    ) -> Result<Vec<UserMessageRef>, String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        tokio::task::spawn_blocking(move || -> Result<Vec<UserMessageRef>, String> {
            let conn = conn.lock().unwrap();
            let mut stmt = conn
                .prepare(
                    "SELECT id, content FROM messages \
                     WHERE session_id=?1 AND role='user' ORDER BY rowid ASC",
                )
                .map_err(|e| format!("准备用户消息索引查询失败: {}", e))?;
            let rows = stmt
                .query_map(params![session_id], |row| {
                    let id: String = row.get("id")?;
                    let content_json: String = row.get("content")?;
                    let content: serde_json::Value = serde_json::from_str(&content_json)
                        .map_err(|e| row_err(format!("反序列化消息内容失败: {}", e)))?;
                    Ok(UserMessageRef {
                        id,
                        preview: content_text_preview(&content, 420),
                    })
                })
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }


    // ==== 消息查询（query messages 工具）：实现见 message_query.rs ====

    async fn get_message_window(
        &self,
        session_id: &str,
        anchor_id: Option<&str>,
        anchor_seq: Option<i64>,
        before: usize,
        after: usize,
    ) -> Result<MessageWindow, String> {
        message_query::get_message_window(
            self.conn.clone(),
            session_id,
            anchor_id,
            anchor_seq,
            before,
            after,
        )
        .await
    }

    async fn get_message_timeline(
        &self,
        session_id: &str,
        keyword: Option<&str>,
        before_seq: Option<i64>,
        limit: usize,
    ) -> Result<MessageTimelinePage, String> {
        message_query::get_message_timeline(
            self.conn.clone(),
            session_id,
            keyword,
            before_seq,
            limit,
        )
        .await
    }

    async fn search_messages(
        &self,
        query: &str,
        session_id: Option<&str>,
        role: Option<&str>,
        limit: usize,
        cursor: Option<SearchCursor>,
    ) -> Result<MessageSearchPage, String> {
        // 迁移未完成时检索回退到旧的 content 路径（见 message_query::search_messages）
        message_query::search_messages(
            self.conn.clone(),
            self.migration_done.load(Ordering::Acquire),
            query,
            session_id,
            role,
            limit,
            cursor,
        )
        .await
    }

    /// 尾部崩溃修复（契约见 `SessionRepo::repair_tail`）。
    ///
    /// 全部动作在一个事务里，且**无异常时一行不写** —— 正常会话的每次请求只是多一次
    /// “读尾部 20 行”的查询（`session_id` 有索引）。
    async fn repair_tail(&self, session_id: &str) -> Result<TailRepair, String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        tokio::task::spawn_blocking(move || -> Result<TailRepair, String> {
            let conn = conn.lock().unwrap();
            // ① 尾部窗口（崩溃痕迹只可能在最后几条里）
            let tail: Vec<Message> = {
                let mut stmt = conn
                    .prepare(
                        "SELECT * FROM messages WHERE session_id=?1 \
                         ORDER BY rowid DESC LIMIT ?2",
                    )
                    .map_err(|e| format!("准备尾部查询失败: {}", e))?;
                let rows = stmt
                    .query_map(params![session_id, TAIL_REPAIR_WINDOW as i64], |row| {
                        message_from_row(row).map_err(row_err)
                    })
                    .map_err(|e| e.to_string())?;
                let mut out = rows
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|e| e.to_string())?;
                out.reverse(); // 升序（旧 → 新）
                out
            };
            if tail.is_empty() {
                return Ok(TailRepair::default());
            }
            let mut report = TailRepair::default();
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| format!("开启事务失败: {}", e))?;

            // ② 未定稿的 assistant
            for message in &tail {
                if message.streaming != Some(true) {
                    continue;
                }
                if is_pending_placeholder(message) {
                    if !has_visible_content(message) {
                        // 一个字都没产出（崩在首字之前）：留着只会给下次请求添一条空 assistant
                        tx.execute(
                            "DELETE FROM messages WHERE id=?1 AND session_id=?2",
                            params![message.id, session_id],
                        )
                        .map_err(|e| format!("删除未定稿占位失败: {}", e))?;
                        report.dropped += 1;
                    } else {
                        // 定稿时把 `text_plain` 一并补齐：流式节流落库**不写**这一列
                        //（写它就会触发 `messages_fts_au` 重建整段 trigram，见
                        // `persist_streaming_text`），崩在途中的这半截正文因此还没进索引。
                        // 这里只重建一次，代价与正文长度同阶。
                        tx.execute(
                            "UPDATE messages SET streaming=0, ui_data=?3, text_plain=?4 \
                             WHERE id=?1 AND session_id=?2",
                            params![
                                message.id,
                                session_id,
                                json!({ "interrupted": true }).to_string(),
                                crate::session_db::row::content_plain_text(&message.content),
                            ],
                        )
                        .map_err(|e| format!("标记中断回复失败: {}", e))?;
                        report.finalized += 1;
                    }
                } else {
                    // 旧版本定稿时漏清 `streaming`（纯文本回复走的就是这条）：
                    // 内容本身是完整的，只清标记，绝不能当“中断”
                    tx.execute(
                        "UPDATE messages SET streaming=0 WHERE id=?1 AND session_id=?2",
                        params![message.id, session_id],
                    )
                    .map_err(|e| format!("清除遗留 streaming 标记失败: {}", e))?;
                    report.finalized += 1;
                }
            }

            // ③ 悬空 tool_calls（补「程序中断」占位，否则下次请求必 400）
            let last_assistant = tail.iter().rposition(|m| {
                m.role == "assistant" && m.tool_calls.as_ref().is_some_and(|tcs| !tcs.is_empty())
            });
            if let Some(index) = last_assistant {
                // 只有“其后全是 tool 消息”时才在这里补：否则占位会排到用户消息之后，宁可不补
                if tail[index + 1..].iter().all(|m| m.role == "tool") {
                    let answered: HashSet<&str> = tail[index + 1..]
                        .iter()
                        .filter_map(|m| m.tool_call_id.as_deref())
                        .collect();
                    let missing: Vec<String> = tail[index]
                        .tool_calls
                        .as_ref()
                        .map(|tcs| {
                            tcs.iter()
                                .map(|tc| tc.id.clone())
                                .filter(|id| !id.is_empty() && !answered.contains(id.as_str()))
                                .collect()
                        })
                        .unwrap_or_default();
                    if !missing.is_empty() {
                        let mut stmt = tx
                            .prepare(MESSAGE_INSERT_SQL)
                            .map_err(|e| format!("准备占位写入失败: {}", e))?;
                        for call_id in missing {
                            write_message(
                                &tx,
                                &mut stmt,
                                &session_id,
                                &interrupted_tool_result(&call_id),
                            )?;
                            report.tool_results += 1;
                        }
                    }
                }
            }

            tx.commit().map_err(|e| format!("提交修复事务失败: {}", e))?;
            Ok(report)
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    /// 流式正文增量落库（契约见 `SessionRepo::persist_streaming_text`）。
    ///
    /// 只改 `content` / `reasoning_content` 两列：行已由轮次开头的占位写路径插好，
    /// 这里不走整行 upsert（不 externalize、不动 ui_data / streaming / tool_calls）。
    ///
    /// ⚠️ **刻意不写 `text_plain`**：这一列一改就会触发 `messages_fts_au`，把整段正文的
    /// trigram 全删重建 —— 节流窗口是 700ms、每次写的又是「当前全量」，长回复因此是近似
    /// 平方级的索引写入，还会把流式循环卡在这条同步 UPDATE 上。半截正文的检索由两个结算点
    /// 补齐：崩在中途 → `repair_tail`；正常结束 → 整行 upsert（`append_messages`）。
    ///
    /// 同步 + 拿连接锁：持锁时间就是一条主键 UPDATE，流式回调无法 await，故刻意如此。
    fn persist_streaming_text(&self, session_id: &str, message: &Message) {
        let conn = match self.conn.try_lock() {
            Ok(c) => c,
            // 其它写路径 panic 过也不能让流式输出跟着挂：取回 poisoned guard 继续用。
            Err(std::sync::TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            // 连接正被别的写路径占着（VACUUM / 大批量写入）：这一次直接跳过 ——
            // 宁可少落一帧正文，也不能把流式循环卡在锁上；下一个节流点会补上。
            Err(std::sync::TryLockError::WouldBlock) => return,
        };
        let content = match serde_json::to_string(&message.content) {
            Ok(s) => s,
            Err(_) => return,
        };
        if let Err(e) = conn.execute(
            "UPDATE messages SET content=?3, reasoning_content=?4 \
             WHERE id=?1 AND session_id=?2",
            params![
                message.id,
                session_id,
                content,
                message.reasoning_content.as_deref(),
            ],
        ) {
            eprintln!("[session_db] 流式正文落库失败（下次节流再试）: {}", e);
        }
    }

    /// 记录一次上下文压缩（契约见 `SessionRepo::record_compaction`）
    async fn record_compaction(
        &self,
        session_id: &str,
        start_message_id: &str,
        end_message_id: &str,
        summary_message_id: &str,
    ) -> Result<(), String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        let start_message_id = start_message_id.to_string();
        let end_message_id = end_message_id.to_string();
        let summary_message_id = summary_message_id.to_string();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let conn = conn.lock().unwrap();
            // id 由 summary 的 id 推出 → 天然幂等（重复压缩同一区间不会写多条）
            conn.execute(
                "INSERT INTO compactions \
                 (id, session_id, start_message_id, end_message_id, summary_message_id, created_at) \
                 VALUES (?1,?2,?3,?4,?5,?6) ON CONFLICT(id) DO NOTHING",
                params![
                    format!("c-{}", summary_message_id),
                    session_id,
                    start_message_id,
                    end_message_id,
                    summary_message_id,
                    crate::agent::llm_round::now_ms(),
                ],
            )
            .map_err(|e| format!("写入压缩记录失败: {}", e))?;
            Ok(())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    /// 读取压缩记录（契约见 `SessionRepo::list_compactions`）
    async fn list_compactions(&self, session_id: &str) -> Result<Vec<CompactionMask>, String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        tokio::task::spawn_blocking(move || -> Result<Vec<CompactionMask>, String> {
            let conn = conn.lock().unwrap();
            let mut stmt = conn
                .prepare(
                    "SELECT start_message_id, end_message_id, summary_message_id \
                     FROM compactions WHERE session_id=?1 ORDER BY created_at ASC, id ASC",
                )
                .map_err(|e| format!("准备压缩记录查询失败: {}", e))?;
            let rows = stmt
                .query_map(params![session_id], |row| {
                    Ok(CompactionMask {
                        start_message_id: row.get(0)?,
                        end_message_id: row.get(1)?,
                        summary_message_id: row.get(2)?,
                    })
                })
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    async fn delete_session(&self, session_id: &str) -> Result<(), String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        tokio::task::spawn_blocking(move || -> Result<(), String> {
            let conn = conn.lock().unwrap();
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| format!("开启事务失败: {}", e))?;
            tx.execute(
                "DELETE FROM messages WHERE session_id=?1",
                params![session_id],
            )
            .map_err(|e| format!("删除消息失败: {}", e))?;
            // 压缩遮罩记录也跟着会话走：漏了这一行，删掉的会话还在库里留一份
            // 「哪些消息被压过」的记录，既搜不到也清不掉
            tx.execute(
                "DELETE FROM compactions WHERE session_id=?1",
                params![session_id],
            )
            .map_err(|e| format!("删除压缩记录失败: {}", e))?;
            tx.execute("DELETE FROM sessions WHERE id=?1", params![session_id])
                .map_err(|e| format!("删除会话失败: {}", e))?;
            // ⚠️ 刻意不删 usage_ledger 里该会话的流水：用量是「已发生过的消费」的事实记录，删会话
            // 只删对话内容。明细里 JOIN 不到标题时显示「已删除会话」，总量不缩水。
            tx.commit().map_err(|e| format!("提交事务失败: {}", e))?;
            // 事务提交后回收它占的盘空间（VACUUM 不能在事务内跑，且回收失败不能把删除判失败）：
            // 否则 `auto_vacuum=0` 的库「删了会话、文件一个字节不缩」，用户只能去点「立即整理」。
            let report = reclaim_after_delete(&conn);
            if report.vacuumed || report.incremental {
                crate::telemetry::track(
                    "db.delete.reclaim",
                    json!({
                        "freedPages": report.freed_pages,
                        "vacuumed": report.vacuumed,
                        "incremental": report.incremental,
                        "autoVacuum": report.auto_vacuum,
                    }),
                );
            }
            Ok(())
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    async fn purge_orphan_messages(&self) -> Result<usize, String> {
        let conn = self.conn.clone();
        tokio::task::spawn_blocking(move || -> Result<usize, String> {
            let conn = conn.lock().unwrap();
            // 反连接删除：两侧列均 NOT NULL，无 `NOT IN` 遇 NULL 的陷阱；删除触发 FTS 的 AD
            // 触发器，索引不残留。
            let removed = conn
                .execute(
                    "DELETE FROM messages \
                     WHERE session_id NOT IN (SELECT id FROM sessions)",
                    [],
                )
                .map_err(|e| format!("清理孤儿消息失败: {}", e))?;
            Ok(removed)
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }

    // ===== 用量账本（token 统计）：实现见 usage.rs =====

    async fn append_usage(&self, entries: &[UsageEntry]) -> Result<(), String> {
        usage::append(self.conn.clone(), entries).await
    }

    async fn usage_stats(&self, query: &UsageQuery) -> Result<UsageStats, String> {
        usage::stats(self.conn.clone(), query).await
    }

    async fn usage_records(&self, query: &UsageQuery) -> Result<UsageRecordPage, String> {
        usage::records(self.conn.clone(), query).await
    }

    async fn clear_usage(&self) -> Result<i64, String> {
        usage::clear(self.conn.clone()).await
    }
}

impl SqliteSessionRepo {
    /// `append_messages` / `append_messages_if_alive` 的共用实现，差别只在 `require_alive`：
    /// 为 `true` 时会话不存在则不写任何行、返回 `Ok(false)`（引擎落库专用）。
    async fn append_messages_inner(
        &self,
        session_id: &str,
        messages: &[Message],
        require_alive: bool,
    ) -> Result<bool, String> {
        let conn = self.conn.clone();
        let session_id = session_id.to_string();
        let mut messages = messages.to_vec();
        let attachments = self.attachments.clone();
        tokio::task::spawn_blocking(move || -> Result<bool, String> {
            // 写前外置图片：库里只留 `attachment://` 引用（见 `crate::attachment`）
            attachments.externalize_messages(&mut messages);
            let conn = conn.lock().unwrap();
            let tx = conn
                .unchecked_transaction()
                .map_err(|e| format!("开启事务失败: {}", e))?;
            // 存活校验必须与写入同锁同事务：否则「校验通过 → 会话被删 → 写入」的窗口会漏出孤儿消息。
            if require_alive {
                let alive: i64 = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)",
                        params![session_id],
                        |row| row.get(0),
                    )
                    .map_err(|e| format!("校验会话是否存在失败: {}", e))?;
                if alive == 0 {
                    // 会话已删：不写任何行（事务未提交，drop 即回滚），否则留下查不到也清不掉的
                    // 孤儿消息（库文件只增不减）。
                    return Ok(false);
                }
            }
            {
                let mut stmt = tx
                    .prepare(
                        r#"
INSERT INTO messages (
  id, session_id, role, content, tool_calls, reasoning_content, tool_call_id,
  is_error, elapsed_ms, reasoning_elapsed_ms, ui_data, timestamp, streaming,
  model, usage, image_vision_analyze_optimize, image_vision_analyze_result, text_plain
) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)
ON CONFLICT(id) DO UPDATE SET
  role=excluded.role,
  content=excluded.content,
  tool_calls=excluded.tool_calls,
  reasoning_content=excluded.reasoning_content,
  tool_call_id=excluded.tool_call_id,
  is_error=excluded.is_error,
  elapsed_ms=excluded.elapsed_ms,
  reasoning_elapsed_ms=excluded.reasoning_elapsed_ms,
  ui_data=excluded.ui_data,
  timestamp=excluded.timestamp,
  streaming=excluded.streaming,
  model=excluded.model,
  usage=excluded.usage,
  image_vision_analyze_optimize=excluded.image_vision_analyze_optimize,
  image_vision_analyze_result=excluded.image_vision_analyze_result,
  text_plain=excluded.text_plain
"#,
                    )
                    .map_err(|e| format!("准备消息写入失败: {}", e))?;
                for m in &messages {
                    write_message(&tx, &mut stmt, &session_id, m)?;
                }
            }
            tx.commit().map_err(|e| format!("提交事务失败: {}", e))?;
            Ok(true)
        })
        .await
        .map_err(|e| format!("DB task join error: {}", e))?
    }
}

/// 写消息的 INSERT 语句（18 列）。`repair_tail` 补占位时复用；其余三处写路径内联了同一份 SQL。
const MESSAGE_INSERT_SQL: &str = r#"
INSERT INTO messages (
  id, session_id, role, content, tool_calls, reasoning_content, tool_call_id,
  is_error, elapsed_ms, reasoning_elapsed_ms, ui_data, timestamp, streaming,
  model, usage, image_vision_analyze_optimize, image_vision_analyze_result, text_plain
) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18)
"#;

/// 崩溃修复的扫描窗口：只看最后 N 条（崩溃痕迹不可能出现在中间）
const TAIL_REPAIR_WINDOW: usize = 20;

/// 启动时统一修复的会话上限（按 `updated_at` 取最近的 N 个）
const STARTUP_REPAIR_SESSIONS: usize = 50;

/// 清掉「替身已不存在」的压缩遮罩 —— 只按 `summary_message_id` 判存亡。
///
/// 为什么必须清：遮罩（`compactions`）的语义是「这段历史已被 `summary_message_id` 那条 summary
/// 取代」。用户在界面上右键删掉那条 summary 后，库里就只剩一条**没有替身的遮罩**：
/// `apply_compaction_masks` 会照它把区间移走，于是那一段历史凭空消失（既不进上下文、也没人代表）；
/// `get_context_messages` 取窗口起点用的也是 summary 的 rowid。消息删了、遮罩还在 = 记着一笔
/// 已经不存在的账。
///
/// ⚠️ 只看 `summary_message_id`，**不**看 `start/end_message_id`：压缩落库是「先记遮罩、再整体
/// 替换消息」两步（GUI `cmd_compress_context` / CLI `compress_session`），区间端点本来就是这次压缩
/// 要吃掉的消息 —— 它们不在库里是**正常现象**，拿它判失效会把刚记下的遮罩一起删掉。
fn prune_compactions_without_summary(
    conn: &Connection,
    session_id: &str,
) -> Result<usize, String> {
    conn.execute(
        // `messages.id` NOT NULL → 子查询不会返回 NULL，`NOT IN` 没有「遇 NULL 全不命中」的陷阱
        "DELETE FROM compactions \
         WHERE session_id=?1 \
           AND summary_message_id NOT IN (SELECT id FROM messages WHERE session_id=?1)",
        params![session_id],
    )
    .map_err(|e| format!("清理失效压缩记录失败: {}", e))
}

/// 是不是引擎在轮次开始落下的「未定稿占位」（`ui_data.pending = true`）
fn is_pending_placeholder(message: &Message) -> bool {
    message
        .ui_data
        .as_ref()
        .and_then(|ui| ui.get("pending"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// 消息是否有模型可读的内容（正文非空白，或声明了工具调用）
///
/// 只有“什么都没有”的未定稿行会被删除：空 assistant 消息会让上游直接 400。
fn has_visible_content(message: &Message) -> bool {
    let has_text = match &message.content {
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(blocks) => blocks.iter().any(|block| {
            block
                .get("text")
                .and_then(Value::as_str)
                .is_some_and(|text| !text.trim().is_empty())
        }),
        _ => false,
    };
    has_text
        || message
            .tool_calls
            .as_ref()
            .is_some_and(|calls| !calls.is_empty())
}

/// 「程序中断」工具结果（崩溃修复用）
///
/// ⚠️ 文案与 `agent::message_protocol::INTERRUPTED_TOOL_RESULT` / 前端
/// `src/services/message-repair.ts` 逐字一致（铁律 1），id 也与请求层占位同一套命名。
fn interrupted_tool_result(call_id: &str) -> Message {
    Message {
        id: format!("repair-{}", call_id),
        role: "tool".to_string(),
        content: Value::String(crate::agent::message_protocol::INTERRUPTED_TOOL_RESULT.to_string()),
        tool_call_id: Some(call_id.to_string()),
        is_error: Some(true),
        timestamp: crate::agent::llm_round::now_ms(),
        ui_data: Some(json!({ "interrupted": true })),
        ..Default::default()
    }
}

/// 写入单条消息；**同一 `tool_call_id` 的 tool 返回在库里只允许一条**。
///
/// ⚠️ 为什么必须堵在写入侧：同一条 `assistant(tool_calls)` 的 tool 返回可能被写两次 —— 前端补的
/// 「程序中断」占位先落库、引擎随后才落真实结果，两者 **id 不同**，`ON CONFLICT(id)` 的 upsert
/// 拦不住 → 同一 `tool_call_id` 两条 tool 消息 → 下次请求必 400
/// （`Messages with role 'tool' must be a response to a preceding message with 'tool_calls'`，见 §11.50）。
///
/// 后写覆盖先写（真实结果晚于占位，语义正确），且**保留原行的 id / rowid**：前端事件路径
/// （`messages.ts::addSessionMessage`）按 toolCallId 覆盖时同样保留既有 id，两边口径一致；
/// 被重写的消息也不会因此被挪到列表末尾（与 `reappend_keeps_message_order` 同一条约定）。
///
/// `text_plain` 也在覆盖列内，`messages_fts_au` 触发器会把 FTS 索引一并同步。
fn write_message(
    tx: &rusqlite::Transaction<'_>,
    stmt: &mut rusqlite::Statement<'_>,
    session_id: &str,
    message: &Message,
) -> Result<(), String> {
    if message.role == "tool" {
        if let Some(tcid) = message.tool_call_id.as_deref().filter(|s| !s.is_empty()) {
            let params = message_insert_params(session_id, message)?;
            // 覆盖列 = insert 的全部可变列（id / session_id / tool_call_id 是身份，不动）
            let mut vals: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(16);
            for i in [3usize, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17] {
                vals.push(params[i].as_ref());
            }
            let sid = session_id.to_string();
            let tcid = tcid.to_string();
            vals.push(&sid);
            vals.push(&tcid);
            let overwritten = tx
                .execute(
                    "UPDATE messages SET \
                       content=?1, tool_calls=?2, reasoning_content=?3, is_error=?4, \
                       elapsed_ms=?5, reasoning_elapsed_ms=?6, ui_data=?7, timestamp=?8, \
                       streaming=?9, model=?10, usage=?11, \
                       image_vision_analyze_optimize=?12, image_vision_analyze_result=?13, \
                       text_plain=?14 \
                     WHERE session_id=?15 AND role='tool' AND tool_call_id=?16",
                    rusqlite::params_from_iter(vals.iter().copied()),
                )
                .map_err(|e| format!("覆盖消息失败: {}", e))?;
            if overwritten > 0 {
                return Ok(());
            }
        }
    }
    let params = message_insert_params(session_id, message)?;
    stmt.execute(rusqlite::params_from_iter(params.iter().map(|p| p.as_ref())))
        .map_err(|e| format!("写入消息失败: {}", e))?;
    Ok(())
}
