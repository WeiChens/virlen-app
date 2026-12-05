//! Hook 插件清单（manifest）—— 存进 `app_settings` 的 `hooks` 键（一 key 一行 JSON）。
//!
//! 脚本正文**不进配置表**：它在数据目录的 `hooks/<id>.ts`，用户可以手改、可以纳管到 git、
//! 也可以被设置页的编辑器直接保存。配置表里只留「启用哪些、挂在哪些点、超时多久」这类结构事实。
//!
//! **插件 : 挂载点 = 1 : N**：`hooks` 是数组，同一份脚本可同时挂在多个点上，每个点调用它自己的
//! 入口函数（见 [`entry_function`]）。这样「请求前加头 + 工具前审计」不必拆成两个插件、两份脚本。
//! 脚本文件名**只由 `id` 推导**（`<id>.ts`）：早期版本的 `entry` 字段已移除 —— 允许自定义文件名
//! 只会让「清单指向一个用户自己改了名的文件」变成一类无谓的失效面。
//!
//! ⚠️ 键名与前端 `settingStore` 字段同名（`hooks`），Rust 侧不建映射表 —— 与
//! `session_db/settings.rs` 的既有约定一致（避免配置字段漂移）。

use serde::{Deserialize, Serialize};

/// `app_settings` 里的键名
pub const SETTINGS_KEY: &str = "hooks";

/// 挂载点清单。新增挂载点必须在这里显式登记，
/// 否则清单校验会拒绝（避免「写了个不存在的 hook 名，插件永远不生效」的静默失败）。
pub const HOOK_REQUEST_BEFORE: &str = "request.before";
/// 最新一条消息（只给一条，见 [`super::input::message_snapshot`]）
pub const HOOK_MESSAGE_BEFORE: &str = "message.before";
/// 工具执行前（可改参数 / 拦下这次调用）
pub const HOOK_TOOL_BEFORE: &str = "tool.before";
/// 工具执行后（可改结果 / 打标记）
pub const HOOK_TOOL_AFTER: &str = "tool.after";
/// 模型回复后（可改最终文本）
pub const HOOK_RESPONSE_AFTER: &str = "response.after";
/// 一轮对话开始前（可拦截 / 追加系统提示词）
pub const HOOK_SESSION_BEFORE: &str = "session.before";

pub const KNOWN_HOOKS: &[&str] = &[
    HOOK_REQUEST_BEFORE,
    HOOK_MESSAGE_BEFORE,
    HOOK_TOOL_BEFORE,
    HOOK_TOOL_AFTER,
    HOOK_RESPONSE_AFTER,
    HOOK_SESSION_BEFORE,
];

/// 各挂载点的脚本入口函数名。
///
/// ⚠️ 挂载点与入口函数是**成对**的契约：新增挂载点要同时改 [`KNOWN_HOOKS`] 与 [`entry_function`]，
/// 否则脚本里写的函数名和引擎调的名字对不上 —— 表现为「插件配置好好的，一次也不跑」。
pub const ENTRY_ON_REQUEST: &str = "onRequest";
pub const ENTRY_ON_MESSAGE: &str = "onMessage";
pub const ENTRY_ON_TOOL_BEFORE: &str = "onToolBefore";
pub const ENTRY_ON_TOOL_AFTER: &str = "onToolAfter";
pub const ENTRY_ON_RESPONSE: &str = "onResponse";
pub const ENTRY_ON_SESSION: &str = "onSession";

/// 挂载点 → 脚本入口函数名（未登记的点返回 `None`）。
///
/// 同一份脚本可以定义多个入口（`onRequest` / `onToolBefore` …），插件在清单里勾了哪个点，
/// 引擎就只调该点对应的那个函数；勾了但没定义入口 = 该点不生效（不是错误，允许先写一半）。
pub fn entry_function(hook: &str) -> Option<&'static str> {
    match hook {
        HOOK_REQUEST_BEFORE => Some(ENTRY_ON_REQUEST),
        HOOK_MESSAGE_BEFORE => Some(ENTRY_ON_MESSAGE),
        HOOK_TOOL_BEFORE => Some(ENTRY_ON_TOOL_BEFORE),
        HOOK_TOOL_AFTER => Some(ENTRY_ON_TOOL_AFTER),
        HOOK_RESPONSE_AFTER => Some(ENTRY_ON_RESPONSE),
        HOOK_SESSION_BEFORE => Some(ENTRY_ON_SESSION),
        _ => None,
    }
}

/// 界面用的挂载点信息。
///
/// ⚠️ 「点 → 入口函数」只在这里定义一次：前端不维护第二份映射（否则新增挂载点时两边必漏一边）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HookPointInfo {
    pub hook: &'static str,
    pub entry: &'static str,
}

/// 全部可用挂载点（没有入口函数的点不下发：那等于告诉用户一个必然不生效的选项）
pub fn known_hooks() -> Vec<HookPointInfo> {
    KNOWN_HOOKS
        .iter()
        .copied()
        .filter_map(|hook| entry_function(hook).map(|entry| HookPointInfo { hook, entry }))
        .collect()
}

/// 反序列化 `hooks`：兼容旧清单的 `"hook": "request.before"`（单值）与新形状（数组）。
///
/// 旧配置不需要迁移脚本：读进来就是新形状，下一次保存由 `save_manifests` 写成数组。
fn deserialize_hooks<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Raw {
        One(String),
        Many(Vec<String>),
    }
    Ok(match Option::<Raw>::deserialize(deserializer)? {
        None => Vec::new(),
        Some(Raw::One(hook)) => vec![hook],
        Some(Raw::Many(list)) => list,
    })
}

pub const DEFAULT_TIMEOUT_MS: u64 = 200;
pub const MIN_TIMEOUT_MS: u64 = 10;
/// 上限 2s：插件串在每一次 LLM 请求前面，再长就是拖慢对话而不是「处理请求」。
pub const MAX_TIMEOUT_MS: u64 = 2_000;

/// 插件自身出错（抛异常 / 超时 / 超内存 / 返回值非法）时的策略。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum HookErrorPolicy {
    /// 记录并放行 —— 增益型插件（注入 header、改 UA）出错不该锁死对话
    #[default]
    Continue,
    /// 阻断请求并如实报错 —— 安全型插件（关键字屏蔽、脱敏）宁可停下，也不能静默失效
    Block,
}

/// 一个插件（一份清单 + 一个脚本文件）
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HookManifest {
    /// 稳定标识，同时是脚本文件名（`<id>.ts`）。只允许 `[A-Za-z0-9_-]`：它是路径的一段。
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// 一句话介绍：**只给列表页看**，引擎不读它，也不参与校验。
    ///
    /// 放在清单里而不是脚本注释里，是因为列表要显示它：读脚本正文意味着列表页
    /// 得为每条插件拉一次文件（几十个插件就是几十次 IO），而这条文案恰恰是用户
    /// 在「要不要启用它」时最想看到的东西。
    #[serde(default)]
    pub description: String,
    /// 默认关闭：新插件不自动挂到每一次请求上（用户必须显式打开）
    #[serde(default)]
    pub enabled: bool,
    /// 挂载点（至少一个），取值见 [`KNOWN_HOOKS`]。
    ///
    /// `alias = "hook"` + [`deserialize_hooks`] 一并兼容早期单值清单；序列化只写数组。
    #[serde(default, alias = "hook", deserialize_with = "deserialize_hooks")]
    pub hooks: Vec<String>,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub on_error: HookErrorPolicy,
}

fn default_timeout_ms() -> u64 {
    DEFAULT_TIMEOUT_MS
}

impl HookManifest {
    /// 展示名（name 为空时退回 id）
    pub fn display_name(&self) -> &str {
        if self.name.is_empty() {
            &self.id
        } else {
            &self.name
        }
    }

    /// 清单校验 —— 清单来自用户配置，**任何一条不合规就整体跳过该插件**（不猜意图）。
    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty() || self.id.len() > 64 {
            return Err("插件 id 必须是 1–64 个字符".to_string());
        }
        if !self
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(format!(
                "插件 id \"{}\" 只能包含字母 / 数字 / - / _（它同时是脚本文件名）",
                self.id
            ));
        }
        if self.hooks.is_empty() {
            return Err(format!("插件 \"{}\" 至少需要一个挂载点", self.id));
        }
        if let Some(unknown) = self
            .hooks
            .iter()
            .find(|hook| !KNOWN_HOOKS.contains(&hook.as_str()))
        {
            return Err(format!(
                "插件 \"{}\" 的挂载点 \"{}\" 不存在（可用: {}）",
                self.id,
                unknown,
                KNOWN_HOOKS.join(" / ")
            ));
        }
        // 入口函数必须登记：勾了点但引擎不知道该调什么，就是「插件在列表里、永远不生效」
        if let Some(missing) = self
            .hooks
            .iter()
            .find(|hook| entry_function(hook).is_none())
        {
            return Err(format!(
                "插件 \"{}\" 的挂载点 \"{}\" 没有对应的脚本入口函数",
                self.id, missing
            ));
        }
        if self.timeout_ms < MIN_TIMEOUT_MS || self.timeout_ms > MAX_TIMEOUT_MS {
            return Err(format!(
                "插件 \"{}\" 的超时必须落在 {}–{} ms",
                self.id, MIN_TIMEOUT_MS, MAX_TIMEOUT_MS
            ));
        }
        Ok(())
    }

    /// 脚本文件名：**只由 id 推导**（`<id>.ts`），不提供自定义入口 —— 一个插件一个脚本文件。
    ///
    /// ⚠️ 从 `.js` 改成 `.ts`：脚本现在按 TypeScript 编译（见 `hooks/ts.rs`：剥掉类型再交给 QuickJS）。
    ///    旧文件仍能读到（[`HookManifest::legacy_script_file`]），但**保存只会写 `.ts`**。
    pub fn script_file(&self) -> String {
        format!("{}.ts", self.id)
    }

    /// 旧版脚本文件名（`.js`）：只用于**读**兼容，不用于写。
    ///
    /// 为什么保留：升级前写好的插件不能因为它叫 `.js` 就静默失效。两个文件都在时以 `.ts` 为准
    /// （见 `registry::read_script`），用户在编辑器里一保存就自然转成 `.ts`。
    pub fn legacy_script_file(&self) -> String {
        format!("{}.js", self.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(id: &str) -> HookManifest {
        HookManifest {
            id: id.to_string(),
            name: String::new(),
            description: String::new(),
            enabled: true,
            hooks: vec![HOOK_REQUEST_BEFORE.to_string()],
            timeout_ms: DEFAULT_TIMEOUT_MS,
            on_error: HookErrorPolicy::Continue,
        }
    }

    #[test]
    fn valid_manifest_passes() {
        assert!(manifest("add-header").validate().is_ok());
    }

    /// id 同时是文件名 → 必须挡住路径穿越（`../` 能读到数据目录外的任意文件）
    #[test]
    fn path_traversal_in_id_is_rejected() {
        for bad in ["../evil", "a/b", "a\\b", "..", "a b", "插件"] {
            assert!(manifest(bad).validate().is_err(), "应拒绝 id: {bad}");
        }
    }

    #[test]
    fn unknown_hook_point_is_rejected() {
        let mut m = manifest("x");
        m.hooks = vec!["tool.during".to_string()];
        assert!(m.validate().is_err(), "未登记的挂载点必须拒绝");
        // 多挂载点里混进一个未登记的点，整条清单仍然不合法（不做「能跑几个跑几个」）
        m.hooks = vec![HOOK_REQUEST_BEFORE.to_string(), "tool.during".to_string()];
        assert!(m.validate().is_err());
    }

    /// 一个插件可以挂多个点：同一份脚本、同一条清单，各自调自己的入口函数
    #[test]
    fn multiple_hooks_are_accepted() {
        let mut m = manifest("x");
        // 全部登记点一起挂也必须合法（这是「一个插件管请求头 + 工具审计」的真实形状）
        m.hooks = KNOWN_HOOKS.iter().map(|h| h.to_string()).collect();
        assert!(m.validate().is_ok());
        // 重复登记同样稳定（registry 用 contains 判定，不受重复影响）
        m.hooks = vec![HOOK_REQUEST_BEFORE.to_string(), HOOK_REQUEST_BEFORE.to_string()];
        assert!(m.validate().is_ok());
        assert_eq!(m.script_file(), "x.ts");
        assert_eq!(m.legacy_script_file(), "x.js", "旧文件名仍要能算出来（只用于读）");
    }

    #[test]
    fn empty_hooks_is_rejected() {
        let mut m = manifest("x");
        m.hooks = Vec::new();
        assert!(m.validate().is_err(), "没有挂载点的插件永远不生效，必须在保存那一刻就拦住");
    }

    /// 每个登记的挂载点都必须有入口函数（漏登记 = 插件静默不生效），且**函数名不能重复**
    /// （同一个函数名挂在两个点上，插件就分不出自己被谁调用了）
    #[test]
    fn every_known_hook_has_a_distinct_entry_function() {
        let mut seen = std::collections::HashSet::new();
        for hook in KNOWN_HOOKS {
            let entry = entry_function(hook);
            assert!(entry.is_some(), "挂载点 {hook} 缺少入口函数");
            assert!(seen.insert(entry.unwrap()), "入口函数名重复: {entry:?}");
        }
        assert_eq!(entry_function(HOOK_REQUEST_BEFORE), Some(ENTRY_ON_REQUEST));
        assert_eq!(entry_function(HOOK_TOOL_BEFORE), Some(ENTRY_ON_TOOL_BEFORE));
        assert_eq!(entry_function("tool.during"), None);
    }

    #[test]
    fn timeout_bounds_are_enforced() {
        let mut m = manifest("x");
        m.timeout_ms = MIN_TIMEOUT_MS - 1;
        assert!(m.validate().is_err());
        m.timeout_ms = MAX_TIMEOUT_MS + 1;
        assert!(m.validate().is_err());
        m.timeout_ms = MIN_TIMEOUT_MS;
        assert!(m.validate().is_ok());
        m.timeout_ms = MAX_TIMEOUT_MS;
        assert!(m.validate().is_ok());
    }

    /// 默认值口径：老清单不带这些字段时，插件是「关闭 + 200ms + 出错放行」
    #[test]
    fn defaults_are_conservative() {
        let m: HookManifest =
            serde_json::from_str(r#"{"id":"x","hook":"request.before"}"#).expect("应能解析最小清单");
        assert!(!m.enabled, "缺省必须是关闭");
        assert_eq!(m.timeout_ms, DEFAULT_TIMEOUT_MS);
        assert_eq!(m.on_error, HookErrorPolicy::Continue);
        assert_eq!(m.script_file(), "x.ts");
        assert_eq!(m.display_name(), "x");
        assert_eq!(m.description, "", "老清单没有介绍字段，缺省是空串而不是解析失败");
    }

    /// 介绍是纯展示字段：写进清单、读得回来，且**不参与校验**（再长也不该让插件失效）
    #[test]
    fn description_round_trips_and_is_not_validated() {
        let mut m = manifest("x");
        m.description = "给请求加上组织标识".to_string();
        assert!(m.validate().is_ok());
        let text = serde_json::to_string(&m).expect("应能序列化");
        assert!(text.contains("\"description\""), "实际写出: {text}");
        let back: HookManifest = serde_json::from_str(&text).expect("应能读回");
        assert_eq!(back.description, "给请求加上组织标识");
    }

    /// 旧清单的 `hook: "request.before"`（单值）必须能直接读成 `hooks`（数组），
    /// 否则升级后所有插件都会「配置解析失败 → 整体消失」
    #[test]
    fn legacy_single_hook_is_migrated_on_read() {
        let m: HookManifest =
            serde_json::from_str(r#"{"id":"x","hook":"request.before","enabled":true}"#)
                .expect("旧清单应能解析");
        assert_eq!(m.hooks, vec![HOOK_REQUEST_BEFORE.to_string()]);
        assert!(m.validate().is_ok());
        // 写出去只留新形状（旧字段不复活）
        let text = serde_json::to_string(&m).expect("应能序列化");
        assert!(text.contains("\"hooks\":[\"request.before\"]"), "实际写出: {text}");
        assert!(!text.contains("\"hook\":"), "旧字段不能被写回: {text}");
        assert!(!text.contains("entry"), "entry 字段已移除: {text}");
    }

    /// 新形状（数组）照常读；`entry` 已被移除，遗留值一律忽略（脚本名恒为 `<id>.ts`）
    #[test]
    fn array_hooks_are_read_and_entry_is_ignored() {
        let m: HookManifest = serde_json::from_str(
            r#"{"id":"x","hooks":["request.before"],"entry":"custom.js"}"#,
        )
        .expect("应能解析");
        assert_eq!(m.hooks, vec![HOOK_REQUEST_BEFORE.to_string()]);
        assert_eq!(m.script_file(), "x.ts", "文件名只由 id 推导（新版是 .ts）");
    }
}
