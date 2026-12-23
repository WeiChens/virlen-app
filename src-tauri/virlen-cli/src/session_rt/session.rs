//! 会话装载 —— 取/建一条会话，以及它与「工作目录 / Provider / 模型」的对齐
//!
//! 续用时 Provider / 模型的选择顺序：**命令行 > 会话自身 > app_settings 默认**；
//! 标题取 prompt 首行（与桌面端「截取首条用户消息」同口径）。

use serde_json::Value;
use virlen_core::session_db::{get_message_page_filled, SessionDb};
use virlen_core::agent::types::{
    Message, Session, SessionParams,
};

use super::*;

/// 「历史窗口」一页拉多少条**原始**消息（`get_message_page_filled` 的 chunk）。
///
/// 一页条数不是「屏幕上能看到多少」：工具调用密集的会话里几十条也铺不满一屏，
/// 所以真正的下限是 [`HISTORY_MIN_ROWS`]（可见行），由 core 的分页补足反复向更早取到达标。
pub(crate) const HISTORY_PAGE: usize = 30;

/// 首次装载历史时**至少**凑够多少「可见行」（终端一屏普遍 24~40 行）。
///
/// 为什么不是「刚好一屏」：屏幕多高只有渲染期知道，而这里是读库；这个数保证「打开会话就能看到
/// 一整屏内容」，比一屏大一点靠上滚继续回补（`SessionRuntime::load_older_history`）。
pub(crate) const HISTORY_MIN_ROWS: usize = 40;

/// 历史窗口的三个游标（`messages` 本体之外的附带信息）
///
/// 存在的理由：`chat` 只加载「尾部窗口」，`messages.len()` 不再等于会话的消息总数，
/// 也无法表达「之前还有更早的」——这三项才是分页的真状态。
pub(crate) struct HistoryMeta {
    /// 本窗口最旧一条的 rowid（回补更早历史用；`None` = 没有更早的了）
    pub(crate) cursor: Option<i64>,
    /// 窗口之前还有更早的历史
    pub(crate) more: bool,
    /// 会话在库里的消息总条数（展示用：`/status` 的「消息 N」）
    pub(crate) total: usize,
}

impl HistoryMeta {
    /// 全量装载（`run` / 新会话）：内存里就是全部，没有「更早的」
    pub(crate) fn all(total: usize) -> Self {
        Self {
            cursor: None,
            more: false,
            total,
        }
    }
}

/// 只读**尾部一页**历史（`chat` 的续连 / 切会话）—— 与桌面端 `cmd_get_message_page`
/// 同一个实现（[`get_message_page_filled`]），不是第二份分页逻辑。
///
/// 它做两件事，都是 CLI 同样需要的：① 反复向更早取数直到「可见行数 ≥ `HISTORY_MIN_ROWS`」
/// （工具调用密集的会话不会只回几条看不见的东西）；② 页边界对齐到 `role='user'`（轮次起点）——
/// 前插更早的历史时接缝落在轮次中间，读起来就像拦腰截断。
pub(crate) async fn load_tail_page(
    db: &SessionDb,
    session_id: &str,
) -> Result<(Vec<Message>, HistoryMeta), String> {
    let page = get_message_page_filled(
        db.repo.as_ref(),
        session_id,
        HISTORY_PAGE,
        None,
        HISTORY_MIN_ROWS,
        false,
    )
    .await
    .map_err(|e| format!("读取会话消息失败: {}", e))?;
    let total = message_count(db, session_id)
        .await
        .unwrap_or(page.messages.len());
    Ok((
        page.messages,
        HistoryMeta {
            cursor: page.oldest_rowid,
            more: page.has_more,
            total,
        },
    ))
}

/// 会话的消息总条数（只数**这一条**会话）
///
/// ⚠️ 不能用 `session_stats()`：那是「所有会话各一行」的批量统计，其中上下文占用那条要全表
/// `json_extract` 扫描 —— 1.4GB / 11 万条的库上实测 **0.77s**，而且全程占着那把单写连接
/// （切会话时别的一切查询都在排队）。它只用来给 `/status` 显示一个数字，不配那个代价。
/// 统计失败不拦住切会话（调用方退回「已加载的条数」）。
async fn message_count(db: &SessionDb, session_id: &str) -> Option<usize> {
    db.repo
        .message_count(session_id)
        .await
        .ok()
        .map(|n| n.max(0) as usize)
}

/// 取会话：`--session` 则续用（读历史消息），否则新建一条。
///
/// 续用时 Provider / 模型的选择顺序：**命令行 > 会话自身 > app_settings 默认**
/// （命令行给了却找不到会报错，见 [`resolve_connection`]）。
///
/// `tail = true`（`chat`）时**只读尾部窗口**并把游标交给调用方（[`HistoryMeta`]）：
/// `chat` 是长驻的，一上来把几千条正文全部反序列化就是「切会话卡几秒」的根因；
/// `run` 必须全量（一次请求要发全部上下文），所以它走 `tail = false`。
pub(crate) async fn load_or_create_session(
    db: &SessionDb,
    resources: &Resources,
    opts: &RunOptions,
    tail: bool,
) -> Result<(Session, Vec<Message>, HistoryMeta), String> {
    let now = virlen_core::telemetry::now_ms();
    let user_message = Message {
        id: uuid::Uuid::new_v4().to_string(),
        role: "user".to_string(),
        content: Value::String(opts.prompt.clone()),
        timestamp: now,
        ..Default::default()
    };

    let Some(session_id) = opts.session_id.as_ref() else {
        // 新会话：标题取 prompt 首行（与桌面端的「截取首条用户消息」同口径）
        let session = new_session(resources, &title_from_prompt(&opts.prompt));
        // 长驻 `chat` 的 prompt 恒为空串：那条空用户消息不能算历史（也不该落库）
        if tail {
            return Ok((session, Vec::new(), HistoryMeta::all(0)));
        }
        return Ok((session, vec![user_message], HistoryMeta::all(1)));
    };

    let Some(mut session) = db
        .repo
        .get_session(session_id)
        .await
        .map_err(|e| format!("读取会话失败: {}", e))?
    else {
        return Err(format!(
            "会话不存在: {}（用 `virlen-cli run` 不带 --session 新建一条）",
            session_id
        ));
    };

    // 命令行显式指定 → 覆盖；否则沿用会话自身的 Provider / 模型
    if let Some(pid) = opts.provider_id.as_ref() {
        session.provider_config_id = pid.clone();
    }
    if let Some(mid) = opts.model_id.as_ref() {
        session.model_id = mid.clone();
    }
    // ⚠️ 会话的工作目录创建时定下、之后不可变（与桌面端 `getWorkspace(session.id)` 同语义）：续用路径一律
    // 不写回 —— 无条件覆盖会让「换个目录续跑」把会话的工作目录改掉。
    if opts.append_system_prompt.is_some() {
        // 追加指令来自本次命令行 → 只影响本次调用（不写回会话的系统提示词）
        session.system_prompt = resources.system_prompt.clone();
    }
    session.params.stream = true;
    session.updated_at = now;

    if tail {
        let (messages, meta) = load_tail_page(db, session_id).await?;
        return Ok((session, messages, meta));
    }

    let history = db
        .repo
        .get_messages(session_id)
        .await
        .map_err(|e| format!("读取会话消息失败: {}", e))?;

    let mut messages = history;
    messages.push(user_message);
    let total = messages.len();
    Ok((session, messages, HistoryMeta::all(total)))
}

/// 会话标题：prompt 首行，最多 60 字符
pub(crate) fn title_from_prompt(prompt: &str) -> String {
    let first = prompt.lines().next().unwrap_or("").trim();
    if first.chars().count() <= 60 {
        return first.to_string();
    }
    first.chars().take(60).collect::<String>() + "…"
}

/// 新建一条会话元数据（**唯一一处** `Session` 字面量）。
///
/// `bootstrap`（一次性 `run`）与 `activate(None)`（`chat` 里的 `/new`）都走它，
/// 免得两处各写一份、日后只改了其中一份。
///
/// `title` 允许为空：TUI 里新会话还没有首条用户消息，标题在第一次提交时
/// 由 [`SessionRuntime::turn_messages`] 补齐（与桌面端「截取首条用户消息」同口径）。
pub(crate) fn new_session(resources: &Resources, title: &str) -> Session {
    let now = virlen_core::telemetry::now_ms();
    Session {
        id: uuid::Uuid::new_v4().to_string(),
        title: title.to_string(),
        messages: Vec::new(),
        provider_config_id: resources.provider.provider_id.clone(),
        model_id: resources.model_id.clone(),
        system_prompt: resources.system_prompt.clone(),
        params: SessionParams {
            temperature: 0.7,
            top_p: 1.0,
            max_tokens: resources.max_tokens,
            stream: true,
            reasoning_effort: None,
        },
        created_at: now,
        updated_at: now,
        pinned: false,
        archived: false,
        tags: Vec::new(),
        workspace: Some(resources.workspace.clone()),
        agent_id: None,
        allowed_tools: None,
        skills: None,
        system_prompt_manually_edited: None,
        auto_continue: Default::default(),
    }
}

// ==================== 模型清单与切换（`/model`） ====================

/// `/model` 不带参数时的清单文本：当前模型 + 可用模型（当前那个打 `*`）。
///
/// 候选来自 `Resources::models`（= `app_settings.providers[].models`）—— 与
/// `--model` 的校验同一份数据，因此「命令行能指定的」与「界面里能切到的」不会分叉。
pub(crate) fn models_text(rt: &SessionRuntime) -> String {
    let mut s = format!(
        "当前模型: {} · Provider {}（{}）\n可用模型:",
        rt.resources.model_id,
        rt.resources.provider.provider_id,
        rt.resources.provider.provider_type
    );
    if rt.resources.models.is_empty() {
        s.push_str(" （无 —— 用 `virlen-cli provider edit` 补模型后重启会话）");
        return s;
    }
    for m in &rt.resources.models {
        s.push_str(&format!(
            "\n  {} {}",
            if *m == rt.resources.model_id { "*" } else { " " },
            m
        ));
    }
    s.push_str("\n切换: /model <模型id>");
    s
}

/// `/effort` 不带参数时的清单文本：当前值 + 该 Provider 声明的档位。
///
/// 与 TUI 的强度面板同一份数据（`resources.reasoning_effort_levels`）——
/// 「界面里能选的」与「命令行能写的」不会分叉。
pub(crate) fn effort_text(rt: &SessionRuntime) -> String {
    let mut s = String::new();
    match rt.session.params.reasoning_effort.as_deref() {
        Some(v) => s.push_str(&format!("推理强度: {}（会话覆盖）\n", v)),
        None if !rt.resources.reasoning_effort.is_empty() => s.push_str(&format!(
            "推理强度: {}（Provider 默认）\n",
            rt.resources.reasoning_effort
        )),
        None => s.push_str("推理强度: 未设置（不发送 reasoning_effort）\n"),
    }
    if rt.resources.reasoning_effort_levels.is_empty() {
        s.push_str("可选档位: 无（用 `virlen-cli provider edit` 补 reasoningEffortList）");
    } else {
        s.push_str(&format!(
            "可选档位: {}\n切换: /effort <档位>（恢复默认: /effort default）",
            rt.resources.reasoning_effort_levels.join(", ")
        ));
    }
    s
}

/// 切换当前会话使用的模型（`/model <id>` 与面板选中共用）：**校验 → 改内存 → 落库**。
///
/// 校验与 `--provider` / `--model` 同一条口径（[`resolve_connection`]）：给了却没配就报错，
/// 绝不静默换一个 —— 「以为在用 A 模型、实际跑 B 模型」是最难排查的一类问题。
///
/// `provider_id` 必须给：模型名在各家之间会重名，而且面板支持**跨供应商切换** ——
/// 跳家时连 `provider` 连接（apiKey / baseUrl / 协议）一起重建，否则就是「用甲家的钥匙开乙家的门」。
///
/// 落库走 `upsert_session`（先落库再交给界面，与引擎「先落库再 emit」同一条约定）：
/// 用户切完模型直接退出时，下次 `--session` 续跑必须看到的是新模型。
pub(crate) async fn switch_model(
    rt: &mut SessionRuntime,
    provider_id: &str,
    model: &str,
) -> Result<String, String> {
    let model = model.trim();
    let provider_id = provider_id.trim();
    if provider_id.is_empty() {
        return Err("Provider id 不能为空".to_string());
    }
    if model.is_empty() {
        return Err("模型 id 不能为空".to_string());
    }
    let same_provider = provider_id == rt.resources.provider.provider_id;
    if same_provider && !rt.resources.models.iter().any(|m| m == model) {
        return Err(format!(
            "Provider `{}` 未配置模型 `{}`（可用: {}；要新增请用 `virlen-cli provider edit`）",
            provider_id,
            model,
            if rt.resources.models.is_empty() {
                "无".to_string()
            } else {
                rt.resources.models.join(", ")
            }
        ));
    }
    if same_provider && rt.resources.model_id == model {
        return Ok(format!("模型未变（仍是 {}）", model));
    }
    let previous_model = rt.resources.model_id.clone();
    let previous = format!("{}/{}", rt.resources.provider.provider_id, previous_model);

    // 跨 Provider：重建连接 + 该家的模型清单 / 推理强度档位（与装配同一份解析逻辑）
    if !same_provider {
        let providers = providers_from_settings(&rt.settings);
        let (conn, resolved) = resolve_connection(&providers, Some(provider_id), Some(model), None)?;
        rt.resources.models = providers
            .iter()
            .find(|p| p.id == provider_id)
            .map(|p| p.models.clone())
            .unwrap_or_default();
        rt.resources.model_groups = build_model_groups(&providers, provider_id);
        let (d, l) = effort_of(&providers, provider_id);
        rt.resources.reasoning_effort = d;
        rt.resources.reasoning_effort_levels = l;
        rt.resources.provider = conn;
        debug_assert_eq!(resolved, model);
    }

    rt.resources.model_id = model.to_string();
    rt.session.provider_config_id = provider_id.to_string();
    rt.session.model_id = model.to_string();
    // 跳家后旧的会话级强度可能不在新家声明的档位里 → 清掉并如实告知（不是静默保留一个发不出去的值）
    let mut cleared = false;
    if let Some(cur) = rt.session.params.reasoning_effort.clone() {
        if !rt.resources.reasoning_effort_levels.contains(&cur) {
            rt.session.params.reasoning_effort = None;
            cleared = true;
        }
    }
    // 会话时间 = 用户最后一次动作的时间（与桌面端切模型同语义）
    rt.session.updated_at = virlen_core::telemetry::now_ms();
    rt.db
        .repo
        .upsert_session(&rt.session)
        .await
        .map_err(|e| format!("模型已切换为 {}，但落库失败: {}", model, e))?;
    let mut msg = if same_provider {
        // 同家内切换只说模型名：带 `provider/` 前缀反而让最常见的那条路径变得难读
        format!("模型已切换: {} → {}", previous_model, model)
    } else {
        format!("已切到 Provider {} 的模型 {}（原 {}）", provider_id, model, previous)
    };
    if cleared {
        msg.push_str("（推理强度已重置，旧档位不在新 Provider 的档位表里）");
    }
    Ok(msg)
}

/// 设置会话级推理强度（`None` = 清掉覆盖，跟随 Provider 默认）。
///
/// 只校验「在 Provider 声明的档位里」：不在表里的值发出去只会被端点拒（或默默忽略），
/// 而且桌面端的强度控件也只列那几档 —— 两边能选的值必须一致。
pub(crate) async fn set_effort(
    rt: &mut SessionRuntime,
    value: Option<String>,
) -> Result<String, String> {
    if let Some(v) = &value {
        if !rt.resources.reasoning_effort_levels.iter().any(|x| x == v) {
            return Err(format!(
                "Provider `{}` 未声明推理强度 `{}`（可用: {}）",
                rt.resources.provider.provider_id,
                v,
                if rt.resources.reasoning_effort_levels.is_empty() {
                    "无（用 `virlen-cli provider edit` 补 reasoningEffortList）".to_string()
                } else {
                    rt.resources.reasoning_effort_levels.join(", ")
                }
            ));
        }
    }
    if rt.session.params.reasoning_effort == value {
        return Ok("推理强度未变".to_string());
    }
    rt.session.params.reasoning_effort = value.clone();
    rt.session.updated_at = virlen_core::telemetry::now_ms();
    rt.db
        .repo
        .upsert_session(&rt.session)
        .await
        .map_err(|e| format!("推理强度已改，但落库失败: {}", e))?;
    Ok(match value {
        Some(v) => format!("推理强度已设为 {} ({})", effort_label(&v), v),
        None => match rt.resources.reasoning_effort.as_str() {
            "" => "推理强度已恢复为未设置（不发 reasoning_effort）".to_string(),
            d => format!("推理强度已恢复跟随 Provider 默认（{}）", effort_label(d)),
        },
    })
}

/// 让 `resources` 与会话记录的 Provider / 模型 **对齐**（续用 / 切换会话的必经一步）。
///
/// 为什么必须对齐：`resources` 是按「命令行 > app_settings 默认」选出来的，而会话记录里的
/// `provider_config_id` / `model_id` 才是这条会话的权威值 —— 不对齐时引擎会拿 A 家的连接
/// 发 B 家的模型名（请求直接失败），界面上也会显示错的模型。
///
/// 失败（该会话的 Provider 被删 / 模型被移除）返回 `Err` 让调用方决定：切会话时直接拒绝
/// （不要把界面切过去），续用时告警并沿用默认。
pub(crate) fn align_resources(
    settings: &Map<String, Value>,
    resources: &mut Resources,
    session: &Session,
) -> Result<(), String> {
    if session.provider_config_id.is_empty() || session.model_id.is_empty() {
        return Ok(());
    }
    if session.provider_config_id == resources.provider.provider_id
        && session.model_id == resources.model_id
    {
        return Ok(());
    }
    let providers = providers_from_settings(settings);
    let (conn, model) = resolve_connection(
        &providers,
        Some(&session.provider_config_id),
        Some(&session.model_id),
        None,
    )?;
    resources.models = providers
        .iter()
        .find(|p| p.id == session.provider_config_id)
        .map(|p| p.models.clone())
        .unwrap_or_default();
    resources.model_groups = build_model_groups(&providers, &session.provider_config_id);
    let (d, l) = effort_of(&providers, &session.provider_config_id);
    resources.reasoning_effort = d;
    resources.reasoning_effort_levels = l;
    resources.provider = conn;
    resources.model_id = model;
    Ok(())
}

/// 消息内容 → 纯文本（string 或 text block 数组；与引擎侧同一口径）。
///
/// 它**不属于 TUI**（原住在 `tui/sink.rs`）：`session show` 要看消息正文，
/// 而反过来让命令层依赖界面层是错的，所以搬到「与界面无关」的这里。
pub(crate) fn message_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|b| {
                if b.get("type").and_then(Value::as_str) == Some("text") {
                    b.get("text").and_then(Value::as_str).map(String::from)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}
