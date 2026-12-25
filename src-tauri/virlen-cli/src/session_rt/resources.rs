//! 装配链 —— 读配置 → 定工作目录 → 组装安全策略与系统提示词
//!
//! 这一段的**顺序即契约**（`resolve_workspace` 的注释里写明了为什么）：
//! 「先读会话记录的工作目录（它是权威），再装配资源」——反过来的话 cwd 会顶掉会话记录，
//! 于是模型在另一个项目里读写文件（真实踩过的 bug）。

use serde::Deserialize;
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use virlen_core::agent::host::HostEnv;
use virlen_core::agent::native_tools::skill_metas;
use virlen_core::agent::prompts::assemble::{compose_system_prompt, PromptParts, SkillMeta};
use virlen_core::agent::tool_defs;
use virlen_core::security::SandboxIgnoreRule;
use virlen_core::agent::types::{
    NativeToolSecurity, ProviderConnection, ToolDefinition,
};

use super::*;

/// 项目规则文件（相对工作目录）—— 与 TS `DEFAULT_PROJECT_RULES_FILE` 同名
const PROJECT_RULES_FILE: &str = "AGENTS.md";
/// 项目规则文件大小上限（与 TS `MAX_PROJECT_RULES_BYTES` 一致：超限**不注入**而非截断）
const MAX_PROJECT_RULES_BYTES: u64 = 64 * 1024;

// ==================== 配置解析（装配） ====================

/// `app_settings.providers` 里一个 Provider 配置（只取 CLI 需要的字段）
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ProviderLite {
    pub(crate) id: String,
    /// Provider 协议类型（openai / anthropic / gemini …）
    #[serde(rename = "type")]
    pub(crate) type_: String,
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) api_key: String,
    #[serde(default)]
    pub(crate) base_url: String,
    #[serde(default)]
    pub(crate) models: Vec<String>,
    #[serde(default = "default_enabled")]
    pub(crate) enabled: bool,
    /// 该 Provider 声明的推理强度档位（`reasoningEffortList`；空 = 不支持这个概念）
    #[serde(default)]
    pub(crate) reasoning_effort_list: Vec<String>,
    /// 该 Provider 的默认推理强度（`reasoningEffort`；空 = 不发送该字段）
    #[serde(default)]
    pub(crate) reasoning_effort: String,
}

pub(crate) fn default_enabled() -> bool {
    true
}

/// `app_settings.defaultSelectModel`
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct DefaultModel {
    provider_config_id: String,
    model_id: String,
}

/// 装配结果：引擎需要的一切（除会话本身）
#[derive(Debug)]
pub(crate) struct Resources {
    pub(crate) provider: ProviderConnection,
    /// 实际使用的模型 id（写进 session.model_id）
    pub(crate) model_id: String,
    /// 当前 Provider 配置里声明的可用模型（`app_settings.providers[].models`）。
    ///
    /// 留给 `chat` 的 `/model <id>`：切换时的校验依据。它与 `resolve_connection`
    /// 校验 `--model` 用的是**同一份数据**，因此「命令行能指定的模型」与「界面里能切到的模型」
    /// 不会分叉。
    pub(crate) models: Vec<String>,
    /// **全部** Provider 的模型分组（`/model` 面板按供应商分组展示、跨供应商切换）
    pub(crate) model_groups: Vec<ModelGroup>,
    /// 当前 Provider 的默认推理强度（空 = 不发）
    pub(crate) reasoning_effort: String,
    /// 当前 Provider 声明的推理强度档位（空 = 不支持，输入块不显示该段）
    pub(crate) reasoning_effort_levels: Vec<String>,
    pub(crate) tool_defs: Vec<ToolDefinition>,
    /// **未经白名单过滤**的完整工具表（切 Agent 时从它重建 —— 在过滤后的表上再过滤
    /// 只会越切越少，放宽白名单就静默失效）
    pub(crate) all_tool_defs: Vec<ToolDefinition>,
    pub(crate) enable_tools: bool,
    pub(crate) security: NativeToolSecurity,
    pub(crate) system_prompt: String,
    /// 环境段是否注入（`app_settings.allowEnvPrompt`）—— 重建提示词时要用
    pub(crate) allow_env: bool,
    /// `--append-system-prompt`（只影响本次运行；重建提示词时同样保留）
    pub(crate) append_system_prompt: Option<String>,
    pub(crate) workspace: String,
    pub(crate) max_tool_rounds: i64,
    pub(crate) max_iterations: i64,
    pub(crate) max_tokens: i64,
}

/// 一个 Provider 及其模型（`/model` 面板的一级）
///
/// 与桌面端的「切换模型」面板同口径：先按供应商分组，再列该家的模型 ——
/// 模型 id 在各家之间会重名，只有 `(provider_id, model)` 才能确定到底是哪一个。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModelGroup {
    pub(crate) provider_id: String,
    /// 展示名（`name`，空则用 id）
    pub(crate) label: String,
    pub(crate) models: Vec<String>,
    /// 是不是当前 Provider
    pub(crate) current: bool,
}

impl Resources {
    /// 按当前 workspace / 工具表 / Agent 重新组装系统提示词。
    ///
    /// 三处需要它：切 Agent（角色段 / 技能段变了）、切工作目录（环境段与项目规则变了）、
    /// 装配时的首次拼装。项目规则是**现读**的 —— 换了目录就该注入新目录的 `AGENTS.md`，
    /// 只改环境段里那一行会让模型按旧项目的约定干活。
    pub(crate) fn rebuild_system_prompt(&mut self, agent: Option<&AgentProfile>) {
        // MCP 说明书与工具表**同一口径**：只给「本次真的下发了该服务器工具」的服务器
        let mut servers: Vec<String> = self
            .tool_defs
            .iter()
            .filter_map(|def| virlen_core::mcp::route(&def.name).map(|r| r.server))
            .collect();
        servers.sort();
        servers.dedup();
        // 技能对每个 Agent 全局可见（不按 Agent 过滤）
        let skills = self
            .security
            .skills_dir
            .as_deref()
            .map(skill_metas)
            .unwrap_or_default();
        // 项目规则文件名三态（与桌面端 `resolveProjectRulesFile` 同口径）：
        // 没有 Agent / 字段缺失 → 默认 `AGENTS.md`；显式空串 → 不注入。
        let rules_file = match agent.map(|a| a.project_rules_file.as_deref()) {
            Some(Some(explicit)) => explicit,
            _ => PROJECT_RULES_FILE,
        };
        self.system_prompt = compose_prompt(
            Path::new(&self.workspace),
            agent,
            rules_file,
            self.allow_env,
            self.append_system_prompt.as_deref(),
            Some(&servers),
            &skills,
        );
    }

    /// 应用 Agent：工具白名单 + 角色段 / 技能段（`None` = 不限制工具、不注入角色）
    ///
    /// ⚠️ 工具表必须从 `all_tool_defs` 重新过滤，不能在 `tool_defs` 上再过滤 ——
    /// 那样「从限制严的 Agent 切到宽松的」会静默失效（只能越切越少）。
    pub(crate) fn apply_agent(&mut self, agent: Option<&AgentProfile>) {
        if self.enable_tools {
            let allow = agent.and_then(|a| a.allow_tools.as_deref());
            self.tool_defs = filter_tool_defs(self.all_tool_defs.clone(), allow);
        }
        self.rebuild_system_prompt(agent);
    }
}

/// 推理强度档位的中文短标签（输入块元信息行 / 强度面板共用）
///
/// 未知档位原样返回：`provider_catalog.json` 以后加了新档位也不会变成空白。
pub(crate) fn effort_label(v: &str) -> &str {
    match v {
        "none" => "无",
        "off" => "关",
        "minimal" => "极简",
        "low" => "低",
        "medium" => "中",
        "high" => "高",
        "xhigh" => "极高",
        "max" => "最大",
        other => other,
    }
}

/// 解析本次运行的工作目录 —— **会话记录优先**。
///
/// 为什么不能直接用 cwd：会话的工作目录在**创建时**定下，之后不再变化（与桌面端同语义，
/// 见 `services/rust-engine.ts::resolveSecurityConfig` → `securityService.getWorkspace(session.id)`）。
/// 它同时决定三件关键的事：
/// 1. 工具的 cwd 与沙箱的**可写根**；
/// 2. 系统提示词里的「工作目录」与环境信息；
/// 3. 项目规则文件（`AGENTS.md`）从哪个目录注入。
///
/// 曾经的真实 bug：续跑时这里取了 cwd，于是模型在**另一个项目**里读文件 / 写文件，
/// 而且该值还被写回会话（桌面端看到的工作目录也跟着变）。因此：
/// - 记录非空 → 它是唯一答案；`--workspace` 与之不同则**直接报错**（要换目录请新建会话）；
/// - 记录为空（桌面端建会话时未选目录）→ 按桌面端同一条链回退：
///   `--workspace` → 设置里的 `defaultWorkspace`（`getWorkspace` 的兵底）→ cwd；
///   这种情况**不写回会话**，所以会话记录仍保持「无工作目录」。
pub(crate) fn resolve_workspace(
    cmd: &RunOptions,
    cwd: &Path,
    session_workspace: Option<&str>,
    default_workspace: Option<&str>,
) -> Result<String, String> {
    let recorded = session_workspace
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    // 记录值**原样使用**（不再 canonicalize）：目录后来被删掉也不该拦住续跑
    // （工具会给出可读错误）—— 创建时存进会话的已是 canonical 形式。
    let asked = match cmd
        .workspace
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(raw) => Some(canonicalize_workspace(raw, cwd)?),
        None => None,
    };

    match (recorded, asked) {
        (Some(recorded), None) => Ok(recorded),
        (Some(recorded), Some(asked)) if same_path(&asked, &recorded) => Ok(recorded),
        (Some(recorded), Some(asked)) => Err(format!(
            "会话的工作目录不可变更：该会话创建于「{}」，而 --workspace 指定的是「{}」（会话的工作目录在创建时定下、之后不再改变；要换目录请不带 --session 新建会话）",
            recorded, asked
        )),
        (None, Some(asked)) => Ok(asked),
        // 记录为空：按桌面端 `securityService.getWorkspace()` 同一条链回退
        // （`--workspace` → 设置里的 `defaultWorkspace` → cwd）
        (None, None) => Ok(default_workspace
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| cwd.to_string_lossy().to_string())),
    }
}

/// `--workspace` 规范化：相对路径按 `cwd` 解析，并**提前** canonicalize
/// （写错目录时立刻报错，而不是等第一次工具调用才暴露）。
pub(crate) fn canonicalize_workspace(raw: &str, cwd: &Path) -> Result<String, String> {
    let p = PathBuf::from(raw);
    let abs = if p.is_absolute() { p } else { cwd.join(p) };
    let canon =
        dunce::canonicalize(&abs).map_err(|e| format!("工作目录不可用 ({}): {}", abs.display(), e))?;
    Ok(canon.to_string_lossy().to_string())
}

/// 两个路径是否指向同一目录：先按文件系统真身比较（`canonicalize`），失败（目录已不存在等）再退回字符串
/// 比较 —— 忽略结尾分隔符，Windows 下大小写不敏感。
///
/// 为何必须 canonicalize：两侧的来源不同（`asked` 来自命令行、`recorded` 来自会话记录）。同一个目
/// 录常有两种写法，且都不是用户写错：macOS 的 `/var/...` vs `/private/var/...`（符号链接）、Windows 的
/// 8.3 短名 vs 长名（`C:\Users\RUNNER~1\...`）。只比字符串会把它们判成「换目录」→ 续跑被无辜拦下。
///
/// 只用 canonicalize 做相等判定；返回值仍用记录原样（见 [`resolve_workspace`]）。
pub(crate) fn same_path(a: &str, b: &str) -> bool {
    /// canonicalize 成功则用真身，失败（如目录已被删除）则退回原字符串
    fn canon_or_self(p: &str) -> String {
        dunce::canonicalize(p)
            .map(|c| c.to_string_lossy().to_string())
            .unwrap_or_else(|_| p.to_string())
    }
    fn norm(p: &str) -> String {
        let t = p.trim_end_matches(['/', '\\']);
        if cfg!(windows) {
            t.to_lowercase()
        } else {
            t.to_string()
        }
    }
    norm(&canon_or_self(a)) == norm(&canon_or_self(b))
}

/// 组装引擎入参（纯逻辑 + 读项目规则文件）。
///
/// `cwd` 用于解析相对 `--workspace` 与缺省工作目录（调用方传 `std::env::current_dir()`）；
/// `session_workspace` 是「续用会话时该会话记录的工作目录」——**它优先于 cwd**（见 [`resolve_workspace`]）。
pub(crate) fn build_resources(
    settings: &Map<String, Value>,
    // 「忽略沙盒命令」规则：由调用方经 `security::load_sandbox_ignore_rules` 读好后传入
    // （键名 / 解析 / 失败降级只有那一份实现）
    sandbox_ignore_rules: Vec<SandboxIgnoreRule>,
    cmd: &RunOptions,
    cwd: &Path,
    // 续用会话（`--session`）时该会话记录的**工作目录**；`None` = 新建会话 / 记录为空
    session_workspace: Option<&str>,
) -> Result<Resources, String> {
    let providers: Vec<ProviderLite> = providers_from_settings(settings);

    let default_model: DefaultModel = settings
        .get("defaultSelectModel")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let fallback = if default_model.provider_config_id.is_empty() || default_model.model_id.is_empty()
    {
        None
    } else {
        Some((
            default_model.provider_config_id.as_str(),
            default_model.model_id.as_str(),
        ))
    };

    let (provider, model_id) = resolve_connection(
        &providers,
        cmd.provider_id.as_deref(),
        cmd.model_id.as_deref(),
        fallback,
    )?;

    // 可用模型清单：从**被选中的那个 Provider** 上取（`resolve_connection` 只回连接信息，
    // 模型数组还在 `ProviderLite` 里）。取不到（配置在两次查询之间被改）时为空 —— `/model`
    // 会据此报「没有可选模型」，而不是崩在这里。
    let models = providers
        .iter()
        .find(|p| p.id == provider.provider_id)
        .map(|p| p.models.clone())
        .unwrap_or_default();
    let model_groups = build_model_groups(&providers, &provider.provider_id);
    let (reasoning_effort, reasoning_effort_levels) =
        effort_of(&providers, &provider.provider_id);

    // 工作目录：**续用会话时以会话记录为准**，否则 `--workspace` / 默认工作目录 / cwd
    // （见 `resolve_workspace`）
    let workspace = resolve_workspace(
        cmd,
        cwd,
        session_workspace,
        settings.get("defaultWorkspace").and_then(Value::as_str),
    )?;

    let permissions: BTreeMap<String, String> = settings
        .get("permissions")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default();

    let security = NativeToolSecurity {
        workspace: workspace.clone(),
        // 旧单一审批模式：CLI 不传（空串 → 走 permissions 表 → 缺失项回退注册表默认值）
        approval_mode: String::new(),
        // ⚠️ skipDirs / blacklist / whitelist 在桌面端存 localStorage，CLI 读不到 → 空。路径安全
        // 仍由「工作目录 + 沙盒 + 权限三态」兜底（见文件头「已知限制」）。
        skip_dirs: Vec::new(),
        blacklist: Vec::new(),
        whitelist: Vec::new(),
        skills_dir: None,
        sandbox_mode: settings
            .get("sandboxMode")
            .and_then(Value::as_str)
            .unwrap_or("on")
            .to_string(),
        permissions,
        // 「忽略沙盒命令」规则：权威源就在 `app_settings`（与桌面端同一份），
        // 判定完全在 Rust 侧（`virlen_core::security`），因此 CLI 天然可用。
        sandbox_ignore_rules,
    };

    let enable_tools = !cmd.no_tools;
    // ⚠️ 两份工具表：`all_tool_defs` = 未过滤的全集（切 Agent 时从它重建），
    // `tool_defs` = 本次下发的视图（`apply_session_agent` 按白名单过滤后的结果）。
    let all_tool_defs = if enable_tools {
        let mut defs = tool_defs::list_tool_definitions();
        // MCP 工具是**运行期动态定义**（不在 definitions.json 里）：管理器已在
        // `SessionRuntime::bootstrap` 里启动并等过，这里读的是已发布快照。
        // 不放进 `list_tool_definitions()`：那会打破「39 个工具」的契约断言。
        if !cmd.no_mcp {
            defs.extend(virlen_core::mcp::definitions());
        }
        defs
    } else {
        Vec::new()
    };
    // 首次装配先全量下发；会话的 Agent 在装配链的最后一步（`apply_session_agent`）才过滤，
    // 因为那一刻才拿得到会话记录里的 `agentId`。
    let tool_defs = all_tool_defs.clone();

    let allow_env = settings
        .get("allowEnvPrompt")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    // MCP 说明书与工具**同一口径**：只给「本次真的下发了该服务器工具」的服务器。
    // 工具名已不带 `mcp__` 前缀 → 归属只能问 MCP 路由表。
    let mcp_servers = mcp_server_names(&all_tool_defs);
    // 装配阶段还没有会话 → 没有 Agent：先按「无 Agent」拼一份，`apply_session_agent` 会重建
    let system_prompt = compose_prompt(
        Path::new(&workspace),
        None,
        PROJECT_RULES_FILE,
        allow_env,
        cmd.append_system_prompt.as_deref(),
        Some(&mcp_servers),
        &[],
    );

    Ok(Resources {
        provider,
        model_id,
        models,
        model_groups,
        reasoning_effort,
        reasoning_effort_levels,
        tool_defs,
        all_tool_defs,
        enable_tools,
        security,
        system_prompt,
        allow_env,
        append_system_prompt: cmd.append_system_prompt.clone(),
        workspace,
        max_tool_rounds: cmd
            .max_rounds
            .or_else(|| settings.get("maxToolRounds").and_then(Value::as_i64))
            .unwrap_or(30),
        max_iterations: settings
            .get("maxIterations")
            .and_then(Value::as_i64)
            .unwrap_or(5),
        max_tokens: settings
            .get("maxTokens")
            .and_then(Value::as_i64)
            .unwrap_or(32768),
    })
}

/// 把 `app_settings.providers` 解析成 ProviderLite 列表（解析失败 = 空表：与旧行为同口径）
///
/// 单独抽出来的理由：`build_resources`、切模型（跳 Provider）、续用时的「对齐会话」
/// 都需要这一份解析 —— 抄三份就会在一处忘掉 `enabled` / `reasoningEffortList` 这类字段。
pub(crate) fn providers_from_settings(settings: &Map<String, Value>) -> Vec<ProviderLite> {
    settings
        .get("providers")
        .and_then(|v| serde_json::from_value(v.clone()).ok())
        .unwrap_or_default()
}

/// 把 Provider 列表按「可切换的模型分组」整理（`/model` 面板的数据）
///
/// 只收**启用且有模型**的 Provider：面板里出现一个没有模型的组，用户点进去只会看到空白；
/// 而禁用的 Provider 切过去也发不出请求（`resolve_connection` 也会拒）。
pub(crate) fn build_model_groups(providers: &[ProviderLite], current: &str) -> Vec<ModelGroup> {
    providers
        .iter()
        .filter(|p| p.enabled && !p.models.is_empty())
        .map(|p| ModelGroup {
            provider_id: p.id.clone(),
            label: if p.name.trim().is_empty() {
                p.id.clone()
            } else {
                p.name.clone()
            },
            models: p.models.clone(),
            current: p.id == current,
        })
        .collect()
}

/// 某个 Provider 的（默认强度, 可选档位）
pub(crate) fn effort_of(providers: &[ProviderLite], provider_id: &str) -> (String, Vec<String>) {
    providers
        .iter()
        .find(|p| p.id == provider_id)
        .map(|p| {
            (
                p.reasoning_effort.trim().to_string(),
                p.reasoning_effort_list.clone(),
            )
        })
        .unwrap_or_default()
}

/// 解析 Provider 连接与模型。
///
/// - `want_id` / `want_model`：命令行**显式**指定 —— 找不到就报错（绝不静默换一个：
///   用户以为在用 A 模型、实际跑 B 模型，是最难排查的一类问题）。
/// - `fallback`：`app_settings.defaultSelectModel`（缺省来源）。
pub(crate) fn resolve_connection(
    providers: &[ProviderLite],
    want_id: Option<&str>,
    want_model: Option<&str>,
    fallback: Option<(&str, &str)>,
) -> Result<(ProviderConnection, String), String> {
    if providers.is_empty() {
        return Err(
            "未配置任何 Provider（app_settings.providers 为空）：请先在桌面端配置，或使用 `virlen-cli config set providers [...]`"
                .to_string(),
        );
    }

    let pick = |id: &str| providers.iter().find(|p| p.id == id);
    let provider: &ProviderLite = match want_id {
        Some(id) => pick(id).ok_or_else(|| {
            format!(
                "指定的 Provider 不存在: {}（可用: {}）",
                id,
                provider_id_list(providers)
            )
        })?,
        None => {
            let from_default = fallback.and_then(|(pid, _)| pick(pid)).filter(|p| p.enabled);
            from_default
                .or_else(|| providers.iter().find(|p| p.enabled))
                .ok_or_else(|| "没有启用的 Provider（app_settings.providers 全部 enabled=false）".to_string())?
        }
    };

    // 未原生化的协议（Gemini 等）走 `BridgedProvider` —— 需要前端 JS 宿主，CLI 没有。
    // 提前失败，避免运行期卡在桥等待。
    // ⚠️ 这份名单必须与 `provider::create_native_provider` 的 match 同步（唯一源）：
    // 漏一个原生协议（例如 responses）就会被当成桥接协议拒掉，功能直接不可用。
    if !matches!(provider.type_.as_str(), "openai" | "anthropic" | "responses") {
        return Err(format!(
            "CLI 暂不支持 Provider 类型 `{}`（{}）：该协议需要前端 JS 桥（BridgedProvider），请改用 openai / openai responses / anthropic",
            provider.type_,
            if provider.name.is_empty() { provider.id.as_str() } else { provider.name.as_str() }
        ));
    }
    if provider.api_key.trim().is_empty() {
        return Err(format!("Provider `{}` 缺少 apiKey", provider.id));
    }
    if provider.base_url.trim().is_empty() {
        return Err(format!("Provider `{}` 缺少 baseUrl", provider.id));
    }

    let model = match want_model {
        Some(m) => {
            if !provider.models.iter().any(|x| x == m) {
                return Err(format!(
                    "Provider `{}` 未配置模型 `{}`（可用: {}）",
                    provider.id,
                    m,
                    if provider.models.is_empty() {
                        "无".to_string()
                    } else {
                        provider.models.join(", ")
                    }
                ));
            }
            m.to_string()
        }
        None => {
            let from_default = fallback
                .map(|(_, mid)| mid)
                .filter(|mid| provider.models.iter().any(|x| x == mid));
            from_default
                .map(String::from)
                .or_else(|| provider.models.first().cloned())
                .ok_or_else(|| {
                    format!("Provider `{}` 没有可用模型（models 为空）", provider.id)
                })?
        }
    };

    Ok((
        ProviderConnection {
            provider_type: provider.type_.clone(),
            provider_id: provider.id.clone(),
            api_key: provider.api_key.clone(),
            base_url: provider.base_url.clone(),
            // 供应商展示名：供 hook 插件识别「这是哪家」（Rust 侧 ProviderFacts）
            provider_name: provider.name.clone(),
        },
        model,
    ))
}

pub(crate) fn provider_id_list(providers: &[ProviderLite]) -> String {
    providers
        .iter()
        .map(|p| p.id.clone())
        .collect::<Vec<_>>()
        .join(", ")
}

/// 工具表里出现的 MCP 服务器名（去重、排序）
///
/// 说明书与工具**同一口径**：只给真的下发了它工具的服务器，否则就是教模型用一批它看不到的工具。
pub(crate) fn mcp_server_names(defs: &[ToolDefinition]) -> Vec<String> {
    let mut names: Vec<String> = defs
        .iter()
        .filter_map(|def| virlen_core::mcp::route(&def.name).map(|route| route.server))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// 组装系统提示词（**唯一实现**）。
///
/// 顺序与分隔符由 `prompts/assemble.rs` 固定（与 TS `compose-prompt.ts` 逐字节对齐，有 golden 守）：
/// **基础规范 → 环境 → 项目规则 → 记忆 → 角色 / 身份 / 性格 → 技能 → MCP 说明书 → 追加指令**。
///
/// `rules_file`：Agent 指定的项目规则文件名（默认 `AGENTS.md`）。
/// `skills`：全部已安装技能元信息（空 = 不注入技能段）。
/// `mcp_servers`：本次**真的下发了工具**的 MCP 服务器名（`None` = 不过滤）。
///
/// ⚠️ 已知差异（`prompts/assemble.rs` 文件头也写了）：CLI 把项目规则**原文**塞进
/// `PromptParts::project_rules`，没有过 `build_project_rules_prompt` 的包装（桌面端会包装）。
/// 改这里等于改所有 CLI 会话的提示词首段，要单独评估（会影响 prompt cache）。
pub(crate) fn compose_prompt(
    workspace: &Path,
    agent: Option<&AgentProfile>,
    rules_file: &str,
    allow_env: bool,
    extra: Option<&str>,
    mcp_servers: Option<&[String]>,
    skills: &[(String, String)],
) -> String {
    let env_prompt = if allow_env {
        Some(format!(
            "# Current Environment\n- OS: {} ({})\n- Current working directory: {}",
            std::env::consts::OS,
            std::env::consts::ARCH,
            workspace.display()
        ))
    } else {
        None
    };

    let project_rules = read_project_rules_file(workspace, rules_file);
    // MCP 服务器说明书：CLI 的宿主在进会话前已经 `attach` 好了管理器（`--no-mcp` 时是 Noop），
    // 这里同步取「已就绪且本次真有工具下发」的服务器说明书，绝不等待连接。
    let mcp_instructions = virlen_core::mcp::instructions(mcp_servers);
    let skill_metas: Vec<SkillMeta> = skills
        .iter()
        .map(|(name, description)| SkillMeta {
            name,
            description,
        })
        .collect();
    let mut prompt = compose_system_prompt(&PromptParts {
        env_prompt: env_prompt.as_deref(),
        project_rules: project_rules.as_deref(),
        agent_name: agent.map(|a| a.name.as_str()).unwrap_or(""),
        agent_description: agent.map(|a| a.description.as_str()).unwrap_or(""),
        identity: agent.map(|a| a.identity.as_str()).filter(|s| !s.is_empty()),
        personality: agent.map(|a| a.personality.as_str()).filter(|s| !s.is_empty()),
        skills: &skill_metas,
        mcp_instructions: mcp_instructions.as_deref(),
        ..Default::default()
    });

    if let Some(extra) = extra {
        if !extra.trim().is_empty() {
            prompt.push_str("\n\n");
            prompt.push_str(extra.trim());
        }
    }
    prompt
}

/// 按文件名读项目规则（Agent 的 `projectRulesFile`；空 = 不注入）
pub(crate) fn read_project_rules_file(workspace: &Path, file_name: &str) -> Option<String> {
    let name = file_name.trim();
    if name.is_empty() {
        return None;
    }
    let path = workspace.join(name);
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() || meta.len() > MAX_PROJECT_RULES_BYTES {
        return None;
    }
    std::fs::read_to_string(&path).ok()
}

/// 技能目录：`<data_dir>/skills`（存在才返回）。
///
/// 前端 `skillStore` 的规则是「技能目录固定为 Tauri `appDataDir/skills`」，而 CLI 的
/// `HostEnv::data_dir()` 与 Tauri `appDataDir()` 指向同一目录 —— 因此 CLI 可以自行推导，不需要前端
/// 下发 `NativeToolSecurity.skills_dir`。
/// 不推导的后果是静默的：`list_skills` / `read_skill_source` 会按「无技能」返回，模型会以为这个环境
/// 没有技能。目录不存在时保持 `None`（与桌面端首次启动、尚无技能时的行为一致）。
pub(crate) fn existing_skills_dir(host: &Arc<dyn HostEnv>) -> Option<String> {
    let dir = host.data_dir().join("skills");
    dir.is_dir().then(|| dir.to_string_lossy().to_string())
}
