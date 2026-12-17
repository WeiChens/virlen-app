//! `session_rt` 的集成测试 —— **真实 SQLite + 真实装配链**
//!
//! 只测「胶水」：装配 → 压缩执行链（闸门 / 落库 / 快照 / 报告 / 失败原子性）。
//! 压缩本身的语义（两种模式、口径、渲染、记账口径）在 `virlen_core::agent::compress` 里单测 ——
//! 两边不重复断言同一件事。
//!
//! `ai` 模式的**网络调用**不在这里测（需要一个真 Provider）：它的请求形状与非流式边界
//! 由 core 的 mock provider 单测覆盖。

use super::*;
use serde_json::{json, Map, Value};
use std::path::PathBuf;
use std::sync::Arc;
use virlen_core::agent::cancellation::CancellationToken;
use virlen_core::agent::compress::CompressMode;
use virlen_core::agent::host::HostEnv;
use virlen_core::agent::types::{Message, TokenUsage};
use virlen_core::host::CliHost;
use virlen_core::session_db::open_session_db;

/// 造一个「配置够用」的临时运行时：一个启用的 openai 兼容 Provider + 默认模型，
/// 然后走**生产那条**装配链（`bootstrap_chat`）。
async fn runtime() -> (SessionRuntime, PathBuf) {
    runtime_with(json!([{
        "id": "p1",
        "type": "openai",
        "name": "本地",
        "apiKey": "k",
        "baseUrl": "http://127.0.0.1:1",
        "models": ["m1"],
        "enabled": true
    }]))
    .await
}

/// 同上，但用指定的 providers（多 Provider / 推理强度档位的用例用它）
async fn runtime_with(providers: Value) -> (SessionRuntime, PathBuf) {
    let dir = std::env::temp_dir().join(format!("virlen_cli_srt_{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    let host: Arc<dyn HostEnv> = Arc::new(CliHost::new(vec![], dir.clone()));
    {
        let db = open_session_db(host.as_ref(), &|fut| {
            tokio::spawn(fut);
        })
        .unwrap();
        let mut entries = Map::new();
        entries.insert("providers".into(), providers.clone());
        let first = providers
            .as_array()
            .and_then(|a| a.first())
            .cloned()
            .unwrap_or(Value::Null);
        let pid = first.get("id").and_then(Value::as_str).unwrap_or("p1");
        let mid = first
            .get("models")
            .and_then(Value::as_array)
            .and_then(|m| m.first())
            .and_then(Value::as_str)
            .unwrap_or("m1");
        entries.insert(
            "defaultSelectModel".into(),
            json!({ "providerConfigId": pid, "modelId": mid }),
        );
        db.settings.upsert(entries).await.unwrap();
    }
    let rt = SessionRuntime::bootstrap_chat(&host, RunOptions::default())
        .await
        .expect("装配应成功（配置齐全）");
    (rt, dir)
}

fn msg(id: &str, role: &str, text: &str) -> Message {
    Message {
        id: id.into(),
        role: role.into(),
        content: Value::String(text.into()),
        timestamp: 10,
        ..Default::default()
    }
}

fn with_usage(mut m: Message, total: i64) -> Message {
    m.usage = Some(TokenUsage {
        prompt_tokens: total - 10,
        completion_tokens: 10,
        total_tokens: total,
        cached_tokens: None,
        cache_write_tokens: None,
    });
    m
}

/// `/model` 的两条语义：清单要标出当前模型；切换要**校验 + 落库 + 幂等**
#[tokio::test]
async fn switch_model_validates_persists_and_is_idempotent() {
    let (mut rt, dir) = runtime().await;

    // 清单：当前模型打 `*`，并标明 Provider
    let text = models_text(&rt);
    assert!(text.contains("当前模型: m1"), "{text}");
    assert!(text.contains("* m1"), "当前项要标星: {text}");

    // 校验：不在 Provider 的 models 里 → 报错，且内存里也不变
    let err = switch_model(&mut rt, "p1", "ghost").await.unwrap_err();
    assert!(err.contains("未配置模型"), "{err}");
    assert_eq!(rt.resources.model_id, "m1");
    assert_eq!(rt.session.model_id, "m1");

    // 空 id 也算用法错误（不能默默不动）
    assert!(switch_model(&mut rt, "p1", "   ")
        .await
        .unwrap_err()
        .contains("不能为空"));

    // 补上第二个模型（`resources.models` 就是 Provider 那份清单）→ 切换 + 落库
    rt.resources.models.push("m2".to_string());
    let ok = switch_model(&mut rt, "p1", "m2")
        .await
        .expect("已配的模型应能切");
    assert!(ok.contains("m1 → m2"), "{ok}");
    assert_eq!(rt.session.model_id, "m2");

    let db = open_session_db(rt.host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .unwrap();
    let stored = db
        .repo
        .get_session(&rt.session.id)
        .await
        .unwrap()
        .expect("切模型时会把会话落库");
    assert_eq!(stored.model_id, "m2", "必须是库里那份也变了");

    // 幂等：同一个模型再来一次 → 明确说「未变」（不重复写库、也不报错）
    let same = switch_model(&mut rt, "p1", "m2").await.unwrap();
    assert!(same.contains("模型未变"), "{same}");

    std::fs::remove_dir_all(&dir).ok();
}

/// 正文压缩：闸门 → 压缩 → **落库** → 快照/占用刷新 → 再压被闸门拦下
#[tokio::test]
async fn raw_compress_appends_summary_and_refreshes_snapshot() {
    let (mut rt, dir) = runtime().await;
    let sid = rt.session.id.clone();
    rt.db
        .repo
        .append_messages(
            &sid,
            &[
                msg("u1", "user", "第一个问题"),
                msg("a1", "assistant", "第一个回答"),
                // 90k / 200k = 45% → 过 40% 闸门
                with_usage(msg("a2", "assistant", "第二个回答"), 90_000),
            ],
        )
        .await
        .unwrap();

    // 模拟「以尾部窗口启的会话」：留一个旧 rowid 游标（整批替换会重写 rowid，必须作废）
    rt.history_cursor = Some(1);
    rt.history_more = true;

    let report = compress_session(&mut rt, CompressMode::Raw, &no_cancel())
        .await
        .expect("有历史且占用够高 → 应压缩成功");
    assert_eq!(report.mode, CompressMode::Raw);
    assert_eq!(report.before, Some(90_000));
    assert!(report.after < 90_000, "压缩后占用必须变小");
    assert_eq!(report.message_count, 4, "原 3 条 + 1 条 summary");
    assert!(report.llm.is_none(), "正文压缩没有模型调用（不记账）");
    assert!(
        report_line(&report, virlen_core::agent::compress::CONTEXT_WINDOW_TOKENS)
            .contains("正文压缩"),
        "结果行要写明方式"
    );

    // 落库：旧消息留在库里 + 末尾一条 summary（`persist_result` 整批替换，与 GUI 同一条实现）
    let stored = rt.db.repo.get_messages(&sid).await.unwrap();
    assert_eq!(stored.len(), 4);
    let last = stored.last().unwrap();
    assert_eq!(last.role, "summary");
    assert_eq!(last.ui_data.as_ref().unwrap()["compressMode"], json!("raw"));
    assert_eq!(
        last.ui_data.as_ref().unwrap()["contextTokens"],
        json!(report.after)
    );
    assert!(
        last.content.as_str().unwrap().contains("第一个问题"),
        "正文压缩的产物必须自包含（模型只看到 summary）"
    );
    // 遮罩也由 persist_result 写（区间与压缩算法同源）
    let masks = rt.db.repo.list_compactions(&sid).await.unwrap();
    assert_eq!(masks.len(), 1, "与 GUI 同一份落库实现会写压缩遮罩");
    assert_eq!(masks[0].summary_message_id, last.id);
    assert_eq!(masks[0].end_message_id, "a2");

    // 快照 + 占用口径：summary 的 contextTokens **优先于**它自己那条的 usage
    assert_eq!(rt.messages.len(), 4);
    assert!(rt.messages.last().unwrap().role == "summary");
    assert_eq!(current_context_tokens(&rt).await, Some(report.after));
    // rowid 已被整批替换重写 → 旧游标作废；快照已是全量历史 → 没有更早的页可补
    assert!(rt.history_cursor.is_none(), "旧 rowid 游标必须清掉");
    assert!(!rt.history_more);
    assert_eq!(rt.messages_total, 4, "状态行条数要跟上");

    // 再压一次：此时占用已很低 → 被 40% 闸门拦下（是 Skipped，不是 Failed）
    match compress_session(&mut rt, CompressMode::Raw, &no_cancel()).await {
        Err(CompressError::Skipped(m)) => assert!(m.contains("很充裕"), "实际: {m}"),
        other => panic!("应被闸门拦下，实际: {other:?}"),
    }

    std::fs::remove_dir_all(&dir).ok();
}

/// 只有 1 条消息：过了闸门但压缩本身无事可做 → 真失败，且**不得留下任何 summary**
/// （要么压了、要么没压；半成品落库会让下一轮请求看到一条空摘要）
#[tokio::test]
async fn compress_failure_leaves_no_partial_summary() {
    let (mut rt, dir) = runtime().await;
    let sid = rt.session.id.clone();
    rt.db
        .repo
        .append_messages(&sid, &[with_usage(msg("a1", "assistant", "唯一一条"), 90_000)])
        .await
        .unwrap();

    match compress_session(&mut rt, CompressMode::Raw, &no_cancel()).await {
        Err(CompressError::Failed(m)) => assert!(m.contains("至少需要 2 条"), "实际: {m}"),
        other => panic!("应为 Failed，实际: {other:?}"),
    }
    assert_eq!(
        rt.db.repo.get_messages(&sid).await.unwrap().len(),
        1,
        "失败不得写入半成品"
    );
    assert_eq!(rt.messages.len(), 0, "快照也不该被改动");

    std::fs::remove_dir_all(&dir).ok();
}

/// 闸门对「没有用量数据」的会话同样生效，并且**说清原因**（不是一句「压缩失败」）
#[tokio::test]
async fn compress_without_usage_data_is_skipped_with_a_reason() {
    let (mut rt, dir) = runtime().await;
    let sid = rt.session.id.clone();
    rt.db
        .repo
        .append_messages(&sid, &[msg("u1", "user", "还没有回答"), msg("u2", "user", "新的提问")])
        .await
        .unwrap();

    match compress_session(&mut rt, CompressMode::Raw, &no_cancel()).await {
        Err(CompressError::Skipped(m)) => {
            assert!(m.contains("用量数据"), "要指明「为什么不能判断」: {m}")
        }
        other => panic!("应为 Skipped，实际: {other:?}"),
    }

    std::fs::remove_dir_all(&dir).ok();
}

/// `ai` 模式的最小可达失败：协议不支持（桥接类 Provider）必须在**装配期**报错，
/// 而不是发出去挂死（headless 没有 JS 宿主）
#[tokio::test]
async fn ai_mode_rejects_bridged_provider_before_calling() {
    let (mut rt, dir) = runtime().await;
    let sid = rt.session.id.clone();
    rt.db
        .repo
        .append_messages(
            &sid,
            &[
                with_usage(msg("u1", "user", "一"), 90_000),
                msg("u2", "user", "二"),
            ],
        )
        .await
        .unwrap();
    // 把会话的 Provider 换成 gemini（桥接协议）
    rt.resources.provider.provider_type = "gemini".to_string();

    match compress_session(&mut rt, CompressMode::Ai, &no_cancel()).await {
        Err(CompressError::Failed(m)) => {
            assert!(m.contains("headless") || m.contains("JS 桥"), "实际: {m}")
        }
        other => panic!("应为 Failed（装配期拒绝），实际: {other:?}"),
    }
    assert_eq!(rt.db.repo.get_messages(&sid).await.unwrap().len(), 2);

    std::fs::remove_dir_all(&dir).ok();
}

/// `resolve_connection` 是 CLI 启动前的**唯一协议闸门**：原生协议必须放行、桥接协议必须提前报错。
///
/// ⚠️ 这份名单与 `provider::create_native_provider` 的 match 是同一份事实（见 `resources.rs` 注释）：
/// 曾经漏了 `responses` —— 它明明是原生 HTTP 实现，却被当成桥接协议拒掉，CLI 直接不可用。
#[test]
fn resolve_connection_accepts_native_protocols_and_rejects_bridged() {
    let lite = |type_: &str| -> ProviderLite {
        serde_json::from_value(json!({
            "id": format!("p_{}", type_),
            "type": type_,
            "name": type_,
            "apiKey": "k",
            "baseUrl": "https://example.com/v1",
            "models": ["m1"],
        }))
        .unwrap()
    };

    for type_ in ["openai", "anthropic", "responses"] {
        let providers = vec![lite(type_)];
        let (conn, model) = resolve_connection(&providers, None, None, None)
            .unwrap_or_else(|e| panic!("`{type_}` 是原生协议，不该被拒：{e}"));
        assert_eq!(conn.provider_type, type_);
        assert_eq!(model, "m1");
    }

    let bridged = vec![lite("gemini")];
    let err = resolve_connection(&bridged, None, None, None).expect_err("gemini 需要 JS 桥");
    assert!(err.contains("JS 桥"), "实际: {err}");
}

// ==================== 跨 Provider 切模型 / 推理强度 ====================

fn two_providers() -> Value {
    json!([
        {
            "id": "p1",
            "type": "openai",
            "name": "本地",
            "apiKey": "k",
            "baseUrl": "http://127.0.0.1:1",
            "models": ["m1", "m2"],
            "reasoningEffortList": ["low", "high"],
            "reasoningEffort": "low",
            "enabled": true
        },
        {
            "id": "p2",
            "type": "openai",
            "name": "远端",
            "apiKey": "k2",
            "baseUrl": "http://127.0.0.1:2",
            "models": ["x1"],
            "enabled": true
        }
    ])
}

/// 跳 Provider 不只是换个模型名：连接（apiKey / baseUrl）、模型清单、强度档位、
/// 「当前分组」标记、落库的 provider_config_id 全得跟着换 —— 少一步就是「拿甲家的钥匙开乙家的门」。
#[tokio::test]
async fn switching_provider_rebuilds_the_connection_and_clears_a_stale_effort() {
    let (mut rt, dir) = runtime_with(two_providers()).await;
    assert_eq!(rt.resources.reasoning_effort, "low");
    assert_eq!(rt.resources.reasoning_effort_levels, vec!["low", "high"]);
    assert_eq!(rt.resources.model_groups.len(), 2, "两家都要进面板");
    assert!(rt.resources.model_groups[0].current);

    // 先设一个会话级强度
    set_effort(&mut rt, Some("high".into())).await.unwrap();
    assert_eq!(rt.session.params.reasoning_effort.as_deref(), Some("high"));
    // 发请求时带的就是它
    assert_eq!(
        rt.send_options(Vec::new()).reasoning_effort.as_deref(),
        Some("high")
    );

    // 切到 p2（它没声明档位）→ 连接重建 + 旧档位被清掉并如实告知
    let msg = switch_model(&mut rt, "p2", "x1").await.unwrap();
    assert!(msg.contains("p2"), "{msg}");
    assert!(msg.contains("推理强度已重置"), "{msg}");
    assert_eq!(rt.resources.provider.provider_id, "p2");
    assert_eq!(rt.resources.provider.api_key, "k2", "连接要换成 p2 的");
    assert_eq!(rt.session.provider_config_id, "p2");
    assert!(rt.session.params.reasoning_effort.is_none());
    assert!(rt.resources.reasoning_effort_levels.is_empty());
    assert!(
        rt.resources
            .model_groups
            .iter()
            .any(|g| g.current && g.provider_id == "p2"),
        "面板的「当前」标记要跟着走"
    );

    // 落库的是新 Provider + 新模型（续跑时才对得上）
    let db = open_session_db(rt.host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .unwrap();
    let stored = db.repo.get_session(&rt.session.id).await.unwrap().unwrap();
    assert_eq!(stored.provider_config_id, "p2");
    assert_eq!(stored.model_id, "x1");
    std::fs::remove_dir_all(&dir).ok();
}

/// 强度只接受该 Provider 声明过的档位（否则端点会拒或默默忽略）；`None` = 跟随默认
#[tokio::test]
async fn set_effort_validates_against_the_provider_levels() {
    let (mut rt, dir) = runtime_with(two_providers()).await;
    let err = set_effort(&mut rt, Some("max".into())).await.unwrap_err();
    assert!(err.contains("未声明推理强度"), "{err}");

    assert!(set_effort(&mut rt, Some("high".into()))
        .await
        .unwrap()
        .contains("高"));
    let db = open_session_db(rt.host.as_ref(), &|fut| {
        tokio::spawn(fut);
    })
    .unwrap();
    let stored = db.repo.get_session(&rt.session.id).await.unwrap().unwrap();
    assert_eq!(stored.params.reasoning_effort.as_deref(), Some("high"));

    // 恢复默认 → 会话覆盖清掉，发请求时用 Provider 的 low
    assert!(set_effort(&mut rt, None).await.unwrap().contains("跟随"));
    assert!(rt.session.params.reasoning_effort.is_none());
    assert_eq!(
        rt.send_options(Vec::new()).reasoning_effort.as_deref(),
        Some("low")
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// 切会话只读**尾部窗口**（不再一次性把几千条读进内存），向上回补能一路走到头且不重不漏
///
/// 这是「打开大会话卡几秒」的正回：`get_messages` 会把每条正文都反序列化，而屏幕只看得到末尾几十行。
#[tokio::test]
async fn activate_loads_a_tail_window_then_pages_backwards() {
    let (mut rt, dir) = runtime().await;
    let sid = rt.session.id.clone();
    // 120 条 = 60 轮（user/assistant 交替），远超一页
    let many: Vec<Message> = (0..120)
        .map(|i| {
            let role = if i % 2 == 0 { "user" } else { "assistant" };
            msg(&format!("m{i}"), role, &format!("第 {i} 条"))
        })
        .collect();
    rt.db.repo.append_messages(&sid, &many).await.unwrap();
    // `chat` 的新会话在首次提交前不入库（这里要能 `activate` 回去，先自己落一条）
    rt.db.repo.upsert_session(&rt.session).await.unwrap();

    rt.activate(Some(&sid)).await.unwrap();
    assert_eq!(rt.messages_total, 120, "总数仍要对（展示用）");
    assert!(
        rt.messages.len() < 120,
        "只读尾部窗口，实际读了 {} 条",
        rt.messages.len()
    );
    assert_eq!(rt.messages.last().unwrap().id, "m119", "窗口取的是最新那条");
    assert!(rt.history_more, "窗口之前还有更早的");

    // 一路回补：拼起来必须正好是 120 条、顺序正确
    let mut seen = rt.messages.clone();
    let mut pages = 0;
    while rt.history_more {
        let older = rt.load_older_history().await.unwrap();
        assert!(!older.is_empty(), "说还有 more 就不能给空页");
        seen.splice(0..0, older);
        pages += 1;
        assert!(pages < 20, "回补页数失控");
    }
    assert_eq!(seen.len(), 120, "不重不漏");
    assert_eq!(seen[0].id, "m0", "最早那条也回来了");
    assert_eq!(seen[119].id, "m119");
    // 到底之后再要 → 空页（不能倒死循环）
    assert!(rt.load_older_history().await.unwrap().is_empty());
    std::fs::remove_dir_all(&dir).ok();
}

/// 压缩的取消令牌：这些用例不测取消路径（那条在 `tui` 侧按“用户按键 → 令牌”分开覆盖）
fn no_cancel() -> CancellationToken {
    CancellationToken::new()
}
// ==================== Agent（`/agent`） ====================

fn agents_json() -> Value {
    json!([
        {
            "id": "a-readonly",
            "name": "只读助手",
            "description": "只能看文件",
            "identity": "你是只读助手",
            "personality": "",
            "projectRulesFile": "",
            "allowTools": ["read_file", "file_info"],
            "skills": []
        },
        {
            "id": "a-all",
            "name": "全能",
            "description": "",
            // 缺 `allowTools` = 不限制（与桌面端三态同口径）
            "skills": []
        }
    ])
}

/// 切 Agent：工具白名单 / 角色段 / 落库三件事一起生效；切回宽松的要从全集重建
#[tokio::test]
async fn switching_agent_applies_the_whitelist_prompt_and_persists() {
    let (mut rt, dir) = runtime().await;
    rt.db.repo.upsert_session(&rt.session).await.unwrap();
    rt.settings.insert("agents".into(), agents_json());
    let all_tools = rt.resources.tool_defs.len();
    assert!(all_tools > 2, "默认应全量下发（实际 {all_tools}）");

    let msg = switch_agent(&mut rt, "a-readonly").await.unwrap();
    assert!(msg.contains("只读助手"), "回显要说清切到了谁: {msg}");
    assert_eq!(
        rt.resources
            .tool_defs
            .iter()
            .map(|d| d.name.as_str())
            .collect::<Vec<_>>(),
        vec!["read_file", "file_info"],
        "白名单外的一律不给（顺序仍按契约）"
    );
    assert!(rt.resources.system_prompt.contains("# Role"), "角色段要注入");
    assert!(rt.resources.system_prompt.contains("只读助手"));
    assert!(
        rt.resources.system_prompt.contains("你是只读助手"),
        "身份段要注入"
    );
    assert_eq!(rt.session.agent_id.as_deref(), Some("a-readonly"));
    let stored = rt.db.repo.get_session(&rt.session.id).await.unwrap().unwrap();
    assert_eq!(stored.agent_id.as_deref(), Some("a-readonly"), "先落库");
    assert_eq!(stored.allowed_tools.as_deref().map(|v| v.len()), Some(2));

    // ⚠️ 切回不限制的 Agent：必须从 all_tool_defs 重建（在已过滤的表上再过滤就只能越切越少）
    switch_agent(&mut rt, "a-all").await.unwrap();
    assert_eq!(rt.resources.tool_defs.len(), all_tools, "白名单放宽要真的放宽");
    assert!(
        !rt.resources.system_prompt.contains("只读助手"),
        "上一个 Agent 的角色段必须消失（提示词是重建，不是追加）"
    );
    assert!(rt.resources.system_prompt.contains("全能"));
    std::fs::remove_dir_all(&dir).ok();
}

/// 不存在的 Agent 不能静默退回不限制（用户以为自己切了）
#[tokio::test]
async fn switching_to_a_missing_agent_is_an_error() {
    let (mut rt, dir) = runtime().await;
    rt.settings.insert("agents".into(), agents_json());
    let err = switch_agent(&mut rt, "nope").await.unwrap_err();
    assert!(err.contains("Agent 不存在"), "{err}");
    assert!(err.contains("a-readonly"), "报错要列可用 id: {err}");
    assert_eq!(rt.session.agent_id, None, "失败不得改会话");
    std::fs::remove_dir_all(&dir).ok();
}

/// 新建会话默认套用 `__default__`（与桌面端 `createSession(agent ?? getDefaultAgent())` 同口径）
#[tokio::test]
async fn a_new_session_takes_the_default_agent() {
    let (mut rt, dir) = runtime().await;
    rt.settings.insert(
        "agents".into(),
        json!([{
            "id": DEFAULT_AGENT_ID,
            "name": "默认助手",
            "description": "内置",
            "allowTools": ["read_file"]
        }]),
    );
    apply_session_agent(&mut rt);

    assert_eq!(rt.session.agent_id.as_deref(), Some(DEFAULT_AGENT_ID));
    assert_eq!(
        rt.resources
            .tool_defs
            .iter()
            .map(|d| d.name.as_str())
            .collect::<Vec<_>>(),
        vec!["read_file"]
    );
    assert!(rt.resources.system_prompt.contains("默认助手"));
    std::fs::remove_dir_all(&dir).ok();
}

/// 工具白名单三态（与 `src/domain/tools/allowed.ts` 逐字一致）
#[test]
fn tool_allow_list_has_three_states() {
    let defs = || {
        virlen_core::agent::tool_defs::list_tool_definitions()
            .into_iter()
            .take(3)
            .collect::<Vec<_>>()
    };
    let names = |v: Vec<virlen_core::agent::types::ToolDefinition>| {
        v.into_iter().map(|d| d.name).collect::<Vec<_>>()
    };

    let all = names(defs());
    assert_eq!(names(filter_tool_defs(defs(), None)), all, "缺字段 = 不限制");
    assert!(
        filter_tool_defs(defs(), Some(&[])).is_empty(),
        "空数组 = 一个都不给"
    );
    let one = filter_tool_defs(defs(), Some(&[all[1].clone()]));
    assert_eq!(names(one), vec![all[1].clone()], "只给名单里的");
}