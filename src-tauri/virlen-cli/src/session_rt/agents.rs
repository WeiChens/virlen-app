//! Agent 配置（`app_settings.agents`）的运行时投影 —— 解析 / 工具白名单 / 技能段 / 切换。
//!
//! 桌面端的「Agent」决定三件事：系统提示词的角色段（名字 / 描述 / 身份 / 性格）、工具白名单、
//! 默认启用的技能。CLI 早先**完全不读**它 —— 会话记录里的 `agentId` 被忽略，于是「桌面端里只能
//! 读文件的会话，在 CLI 里能删文件」：同一条会话两套能力集。本模块补齐这三件事。
//!
//! 两处刻意的取舍：
//! * **不跟 `defaultParams`**：切 Agent 顺手改温度会让同一段对话的输出风格突变，而用户根本看不出
//!   是哪一步改的（模型同理，要换请 `/model`）；
//! * **`allowTools` 三态照抄桌面端**（`src/domain/tools/allowed.ts` 是唯一口径）：
//!   缺字段 = 不限制（全部工具）、`[]` = 一个都不给、`[names]` = 只给名单里的。

use serde_json::{Map, Value};

use virlen_core::agent::native_tools::skill_metas;
use virlen_core::agent::types::ToolDefinition;

use crate::list::render::brief;
use crate::settings_edit::{field_str, field_strs};

use super::*;

/// 默认 Agent 的 id（与前端 `DEFAULT_AGENT_ID`、`agent` 子命令逐字一致）
pub(crate) const DEFAULT_AGENT_ID: &str = "__default__";

/// `app_settings.agents` 里的一项（只取运行时用得上的字段）
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AgentProfile {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: String,
    pub(crate) identity: String,
    pub(crate) personality: String,
    /// 相对工作目录的规则文件：`None` = 字段缺失（老 Agent）→ 用默认 `AGENTS.md`；
    /// `Some("")` = 显式不注入。与桌面端 `resolveProjectRulesFile` 三态逐字一致。
    pub(crate) project_rules_file: Option<String>,
    /// 工具白名单：`None` = 不限制；`Some([])` = 一个都不给
    pub(crate) allow_tools: Option<Vec<String>>,
    /// 默认启用的技能名（空 = 不注入技能段）
    pub(crate) skills: Vec<String>,
}

impl AgentProfile {
    /// 展示名（名字为空时用 id —— 手工写的配置可能只给 id）
    pub(crate) fn display_name(&self) -> &str {
        if self.name.trim().is_empty() {
            self.id.as_str()
        } else {
            self.name.as_str()
        }
    }

    /// 面板里的一行（`名字 · 描述` —— 描述太长会挤掉名字）
    pub(crate) fn summary(&self) -> String {
        let name = self.display_name();
        let desc = self.description.trim();
        if desc.is_empty() {
            name.to_string()
        } else {
            format!("{} · {}", name, brief(desc, 40))
        }
    }
}

/// 从配置里解析全部 Agent。
///
/// 认不出的项**跳过而不报错**：`agents` 是桌面端与 CLI 共写的数组，里面可能有我们不认识的形状
/// （未来字段 / 手工编辑出错），把整张表打掉会让「切 Agent」这个功能在最需要它的时候消失。
pub(crate) fn agents_from_settings(settings: &Map<String, Value>) -> Vec<AgentProfile> {
    let Some(Value::Array(items)) = settings.get("agents") else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|v| {
            let id = field_str(v, "id");
            if id.is_empty() {
                return None;
            }
            let allow_tools = match v.get("allowTools") {
                Some(Value::Array(_)) => Some(field_strs(v, "allowTools")),
                // 缺字段 = 不限制（老数据 / 默认 Agent 的构造口径）
                _ => None,
            };
            Some(AgentProfile {
                id,
                name: field_str(v, "name"),
                description: field_str(v, "description"),
                identity: field_str(v, "identity"),
                personality: field_str(v, "personality"),
                project_rules_file: match v.get("projectRulesFile") {
                    // 显式字符串（含空串 = 不注入）；不是字符串的老数据当「缺字段」
                    Some(Value::String(s)) => Some(s.trim().to_string()),
                    _ => None,
                },
                allow_tools,
                skills: field_strs(v, "skills"),
            })
        })
        .collect()
}

/// 按 id 找 Agent（找不到 = `None`：调用方决定是「报错」还是「退回不限制」）
pub(crate) fn find_agent(settings: &Map<String, Value>, id: &str) -> Option<AgentProfile> {
    agents_from_settings(settings).into_iter().find(|a| a.id == id)
}

/// 全部 Agent 的 id（报错时列候选）
pub(crate) fn agent_id_list(settings: &Map<String, Value>) -> String {
    let ids: Vec<String> = agents_from_settings(settings)
        .into_iter()
        .map(|a| a.id)
        .collect();
    if ids.is_empty() {
        "无（app_settings.agents 为空，用 `virlen-cli agent add` 创建）".to_string()
    } else {
        ids.join(", ")
    }
}

/// 工具白名单过滤 —— 三态语义与 `src/domain/tools/allowed.ts` **逐字一致**（改这里必须两边一起改）
///
/// 顺序仍以契约顺序为准（白名单不参与排序）：模型看到的工具表必须与桌面端完全相同，
/// 否则提示词缓存与「轨迹里说发了 N 个工具」都会对不上。
pub(crate) fn filter_tool_defs(
    defs: Vec<ToolDefinition>,
    allow: Option<&[String]>,
) -> Vec<ToolDefinition> {
    match allow {
        None => defs,
        Some([]) => Vec::new(),
        Some(names) => defs
            .into_iter()
            .filter(|d| names.iter().any(|n| n == &d.name))
            .collect(),
    }
}

/// 该 Agent 启用的技能元信息（`name` / `description`），供提示词的「Enabled Skills」段。
///
/// 扫盘与解析是 core 的那一份（`native_tools::skill_metas`，与 `list_skills` 工具同源）——
/// 注入的描述与模型调工具看到的必须一致。
pub(crate) fn enabled_skills(
    agent: Option<&AgentProfile>,
    skills_dir: Option<&str>,
) -> Vec<(String, String)> {
    let Some(agent) = agent else {
        return Vec::new();
    };
    if agent.skills.is_empty() {
        return Vec::new();
    }
    let Some(dir) = skills_dir else {
        return Vec::new();
    };
    skill_metas(dir)
        .into_iter()
        .filter(|(name, _)| agent.skills.iter().any(|s| s == name))
        .collect()
}

/// 把会话的 Agent 换成 `id`：改会话字段 → 落库 → 重建工具表与提示词。
///
/// 顺序是刻意的：**先落库再改内存资源**。反过来一旦落库失败，内存里已经是新 Agent 的工具表与
/// 提示词，而库里还是旧的 —— 下一次 `/new` 或重启就悄悄换回另一套能力集。
pub(crate) async fn switch_agent(rt: &mut SessionRuntime, id: &str) -> Result<String, String> {
    let id = id.trim();
    if id.is_empty() {
        return Err("Agent id 不能为空".to_string());
    }
    let agent = find_agent(&rt.settings, id).ok_or_else(|| {
        format!(
            "Agent 不存在: {}（可用: {}）",
            id,
            agent_id_list(&rt.settings)
        )
    })?;

    let previous_id = rt.session.agent_id.clone();
    let previous_tools = rt.session.allowed_tools.clone();
    let previous_skills = rt.session.skills.clone();
    let previous_updated = rt.session.updated_at;

    rt.session.agent_id = Some(agent.id.clone());
    rt.session.allowed_tools = agent.allow_tools.clone();
    rt.session.skills = Some(agent.skills.clone());
    rt.session.updated_at = virlen_core::telemetry::now_ms();

    if let Err(e) = rt.db.repo.upsert_session(&rt.session).await {
        rt.session.agent_id = previous_id;
        rt.session.allowed_tools = previous_tools;
        rt.session.skills = previous_skills;
        rt.session.updated_at = previous_updated;
        return Err(format!("Agent 已切换，但落库失败（已回滚内存）: {}", e));
    }

    rt.resources.apply_agent(Some(&agent));

    let tools = if rt.resources.enable_tools {
        format!("{} 个工具", rt.resources.tool_defs.len())
    } else {
        "工具已关闭（--no-tools）".to_string()
    };
    let skills = if agent.skills.is_empty() {
        "无技能".to_string()
    } else {
        format!("{} 个技能", agent.skills.len())
    };
    Ok(format!(
        "Agent 已切换: {}（{}，{}）",
        agent.summary(),
        tools,
        skills
    ))
}

/// 进入会话时的最后一步：把**会话记录里的 Agent** 应用到装配好的资源上。
///
/// 两个来源：
/// 1. 会话有 `agent_id` → 用它（桌面端建会话时一定写了这一项；被删的 Agent 退回「不限制」，
///    与桌面端 `agentStore.getAgent` 取不到时的行为一致）；
/// 2. 会话还没有 `agent_id`（新建）→ 用默认 Agent，与桌面端
///    `createSession(agent ?? getDefaultAgent())` 同口径，并把它**写进会话字段**，
///    之后切走 / 切回都按记录走。
///
/// ⚠️ 只在装配 / 切会话 / 切 Agent 时调用：`resources.tool_defs` 是**过滤后**的视图，
/// 反复在它上面过滤不会出错（子集仍是子集），但「放宽白名单」必须从 `all_tool_defs` 重建，
/// 那件事在 `Resources::apply_agent` 里。
pub(crate) fn apply_session_agent(rt: &mut SessionRuntime) {
    let agent = match rt.session.agent_id.as_deref() {
        Some(id) => find_agent(&rt.settings, id),
        None if rt.opts.session_id.is_none() => find_agent(&rt.settings, DEFAULT_AGENT_ID),
        None => None,
    };
    if let Some(a) = &agent {
        if rt.session.agent_id.is_none() {
            rt.session.agent_id = Some(a.id.clone());
            rt.session.allowed_tools = a.allow_tools.clone();
            rt.session.skills = Some(a.skills.clone());
        }
    }
    rt.resources.apply_agent(agent.as_ref());
}

/// 当前生效的 Agent（`/status` 用；会话没有 Agent 时为 `None`）
pub(crate) fn current_agent(rt: &SessionRuntime) -> Option<AgentProfile> {
    rt.session
        .agent_id
        .as_deref()
        .and_then(|id| find_agent(&rt.settings, id))
}
