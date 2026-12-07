//! 本机模式的设置面：把 `app_settings` 里的引擎键读成一份**有效值快照**，并把界面的改动校验后
//! 写回。
//!
//! 分工：读写库在 `host.rs`（`settings` / `save_settings` 两个命令），这里只有纯函数 ——
//! 默认值 / 夹取区间 / 白名单都能直接钉用例，不必起库。
//!
//! 只覆盖**本宿主真的会读**的键（清单见 `host.rs::IMPORTED_SETTINGS` 的逐条注释）。
//!
//! ⚠️ 下面这些「名字 / 档位」是跨实现契约（同一份值域在 `src/domain/permission/index.ts`、
//! `virlen-core` 的 `classify.rs` / `vision/encode.rs` 里各有一份）。改一边必须同步另一边，
//! 否则界面写进去的值会被引擎当前不认识的值静默忽略。
use serde_json::{Map, Value};

use virlen_core::agent::memory::{prompt as memory_prompt, MEMORY_NORMAL_TOP_K_MAX};
use virlen_core::agent::provider::retry::normalize_retry_count;
use virlen_core::sandbox::paths::{canonicalize_path, expand_user_path};

/// 沙盒模式取值（`core` 认 on / readonly / off，见 `execute/common/runner/mod.rs::sandbox_mode`）
const SANDBOX_MODES: [&str; 3] = ["on", "readonly", "off"];
/// 发图格式（`vision/encode.rs::OutputFormat::from_setting`，认不出来的按 jpeg）
const IMAGE_FORMATS: [&str; 3] = ["jpeg", "png", "webp"];
/// 发图最长边档位（`vision/encode.rs::MAX_DIMENSIONS`：只认这三档，别的会被静默换成 1568）
const IMAGE_DIMENSIONS: [i64; 3] = [1024, 1568, 2048];
/// 权限注册表：`(name, 新用户默认决策)`。
///
/// ⚠️ 与 `src/domain/permission/index.ts::PERMISSIONS` 和 core `classify.rs` 的常量逐字一致；
/// 名字是跨端稳定契约（存进 `permissions` 表的就是它），标签与说明在界面侧（`domain/copy.ts`）。
const PERMISSIONS: [(&str, &str); 7] = [
    ("terminal.normal.execute", "allow"),
    ("terminal.install.execute", "ask"),
    ("terminal.dangerous.execute", "ask"),
    ("script.execute", "ask"),
    ("terminal.background.execute", "ask"),
    ("sandbox.command.execute", "ask"),
    ("sandbox.script.execute", "ask"),
];

/// 单次回复长度（与桌面端 `Select` 的档位同量级，上下放开一点以便手填）
const MAX_TOKENS_RANGE: (i64, i64) = (1024, 1_000_000);
/// 验证轮数（`maxIterations`，引擎默认 5）
const MAX_ITERATIONS_RANGE: (i64, i64) = (1, 50);
/// 工具轮数（`maxToolRounds`，引擎默认 30）
const MAX_TOOL_ROUNDS_RANGE: (i64, i64) = (1, 200);
/// 上下文窗口（`contextWindowTokens`，core 默认 200_000）
const CONTEXT_WINDOW_RANGE: (i64, i64) = (1_000, 10_000_000);
/// 自动压缩阈值：百分比，与桌面端 `domain/usage/context-occupancy.ts` 同一区间
const AUTO_COMPRESS_RANGE: (i64, i64) = (1, 100);
/// 外观三态（`nsh` 的 `setColorScheme` 认这三个值，`system` = 跟随系统）
const THEMES: [&str; 3] = ["system", "light", "dark"];
/// 界面语言（桌面端 `settingsState.language` 同一取值域；本端只有这两门词典）
const LANGUAGES: [&str; 2] = ["zh-CN", "en-US"];
/// 字体大小三档（与桌面端 `theme.scss` 的 `[data-font-size=…]` 三档同值域）
const FONT_SIZES: [&str; 3] = ["small", "medium", "large"];
/// 快捷输入模板：桌面端不限条数，这里给个上界 —— 设置表是一行 JSON，写爆了整表都读不出来
const MAX_QUICK_INPUT_TEMPLATES: usize = 30;
/// 单条模板文本上限（与桌面端输入框 `maxLength` 一致）
const MAX_TEMPLATE_CHARS: usize = 100;
/// 沙盒脱壳规则上限
const MAX_SANDBOX_RULES: usize = 50;
/// 规则匹配类型（与 `src/domain/security/sandbox-ignore-rules.ts::SandboxRuleKind` 逐字一致）
const RULE_KINDS: [&str; 3] = ["text", "regex", "js"];
/// 文本比较方式（同上 `SandboxTextMode`）
const TEXT_MODES: [&str; 3] = ["exact", "prefix", "suffix"];
/// 搜索源上限
const MAX_SEARCH_PROVIDERS: usize = 20;
/// 搜索源类型（与 `src/domain/search/config.ts::SearchProviderType` 逐字一致）
const SEARCH_TYPES: [&str; 3] = ["tavily", "bocha", "deepseek"];

// ==================== 读取（默认值与消费方逐条对齐） ====================

/// `3` / `3.0` / `"3"` 都认：前端存 number，落库再读出可能是浮点或字符串。
fn json_i64(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|n| n.round() as i64))
        .or_else(|| value.as_str().and_then(|s| s.trim().parse::<f64>().ok()).map(|n| n.round() as i64))
}

fn int_of(settings: &Map<String, Value>, key: &str) -> Option<i64> {
    settings.get(key).and_then(json_i64)
}

fn bool_of(settings: &Map<String, Value>, key: &str, fallback: bool) -> bool {
    settings.get(key).and_then(Value::as_bool).unwrap_or(fallback)
}

fn text_of<'a>(settings: &'a Map<String, Value>, key: &str) -> &'a str {
    settings.get(key).and_then(Value::as_str).map(str::trim).unwrap_or("")
}

/// 单次回复长度（`run_turn` 的 `max_tokens` 覆盖值）：缺失 / 非法 → 8192。
pub(crate) fn max_tokens_of(settings: &Map<String, Value>) -> i64 {
    int_of(settings, "maxTokens").unwrap_or(8192)
}

/// 验证轮数上限：缺失 / 非法 → 5。
pub(crate) fn max_iterations_of(settings: &Map<String, Value>) -> i64 {
    int_of(settings, "maxIterations").unwrap_or(5)
}

/// 工具调用轮数上限：缺失 / 非法 → 30。
pub(crate) fn max_tool_rounds_of(settings: &Map<String, Value>) -> i64 {
    int_of(settings, "maxToolRounds").unwrap_or(30)
}

/// 记忆开关（缺键 → 开，与 core `enabled_from_settings` 同口径）
fn memory_enabled_of(settings: &Map<String, Value>) -> bool {
    bool_of(settings, "memoryEnabled", true)
}

/// 沙盒脱壳规则的「有效条数」（只数 `enabled: true` 的：界面上那行说的是「现在生效几条」）
fn sandbox_rule_count(settings: &Map<String, Value>) -> usize {
    settings
        .get("sandboxIgnoreRules")
        .and_then(Value::as_array)
        .map(|rules| {
            rules
                .iter()
                .filter(|rule| rule.get("enabled").and_then(Value::as_bool) == Some(true))
                .count()
        })
        .unwrap_or(0)
}

/// 搜索源状态：`(启用条数, 默认源是否可用, 默认源名字)`。
///
/// 判据与 core `load_search_provider` 一致：只有 `enabled: true` 的那条算数，
/// `defaultSearchProviderId` 指向它才算「能用」。
fn search_status(settings: &Map<String, Value>) -> (usize, bool, String) {
    let rules = settings
        .get("searchProviders")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let enabled = rules
        .iter()
        .filter(|cfg| cfg.get("enabled").and_then(Value::as_bool) == Some(true))
        .count();
    let default_id = text_of(settings, "defaultSearchProviderId");
    let picked = rules.iter().find(|cfg| {
        !default_id.is_empty()
            && cfg.get("id").and_then(Value::as_str) == Some(default_id)
            && cfg.get("enabled").and_then(Value::as_bool) == Some(true)
    });
    let name = picked
        .map(|cfg| {
            cfg.get("name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                // 没名字就退到类型（与 `catalog_of` 的取名口径一致）
                .or_else(|| cfg.get("type").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_default()
        })
        .unwrap_or_default();
    (enabled, picked.is_some(), name)
}

/// 一条权限的**有效决策**（表里的值 → 注册表默认值）。
fn permission_decision(settings: &Map<String, Value>, name: &str, fallback: &str) -> String {
    settings
        .get("permissions")
        .and_then(Value::as_object)
        .and_then(|map| map.get(name))
        .and_then(Value::as_str)
        .filter(|value| is_decision(value))
        .unwrap_or(fallback)
        .to_owned()
}

fn is_decision(value: &str) -> bool {
    matches!(value, "allow" | "ask" | "deny")
}

/// 主题：认不出来的一律跟随系统（引擎侧没有其它可选值）
fn theme_of(settings: &Map<String, Value>) -> &'static str {
    match text_of(settings, "theme") {
        "light" => "light",
        "dark" => "dark",
        _ => "system",
    }
}

/// 界面语言：认不出来的一律中文（没有词典的语言等于没选）
fn language_of(settings: &Map<String, Value>) -> &'static str {
    match text_of(settings, "language") {
        "en-US" => "en-US",
        _ => "zh-CN",
    }
}

/// 字体大小：认不出来的一律中档（= 桌面端不带 `data-font-size` 的档）
fn font_size_of(settings: &Map<String, Value>) -> &'static str {
    match text_of(settings, "fontSize") {
        "small" => "small",
        "large" => "large",
        _ => "medium",
    }
}

/// 主题色的规范化：`#rgb` / `#rrggbb`（`#` 可省）→ `#rrggbb` 小写；空串 = 恢复默认色。
///
/// ⚠️ 与桌面端 `src/ui/theme/accentPalette.ts::normalizeHex` 逐字一致（那边是唯一源）：
/// 两边对同一个输入给出不同写法的话，切换端时同一个颜色会被当成两个值。
fn normalize_accent(raw: &str) -> Option<String> {
    let text = raw.trim().trim_start_matches('#').to_ascii_lowercase();
    if text.is_empty() {
        return None;
    }
    if !text.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match text.len() {
        3 => {
            let mut out = String::from("#");
            for c in text.chars() {
                out.push(c);
                out.push(c);
            }
            Some(out)
        }
        6 => Some(format!("#{text}")),
        _ => None,
    }
}

/// 主题色（**有效值**）：非法 / 缺键 → 空串（界面按默认色画，不拿一个不认识的色去算）
fn accent_color_of(settings: &Map<String, Value>) -> String {
    normalize_accent(text_of(settings, "accentColor")).unwrap_or_default()
}

/// 快捷输入模板（只取能用的）：有文本就算，`id` 缺了按位置补一个稳定的。
///
/// 桌面端写的是 `{ id, text }`；历史数据 / 手改过的表里可能缺 `id`，界面拿它当列表 key，
/// 所以必须**总有值**（不能返回 `undefined` 让界面自己编）。
fn quick_input_templates(settings: &Map<String, Value>) -> Vec<Value> {
    settings
        .get("quickInputTemplates")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .enumerate()
                .filter_map(|(index, item)| {
                    let text = item.get("text").and_then(Value::as_str).map(str::trim)?;
                    if text.is_empty() {
                        return None;
                    }
                    let id = item
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|id| !id.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("legacy-{}", index));
                    Some(serde_json::json!({ "id": id, "text": text }))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 一条规则的完整形状（缺字段按默认值补）：界面要能直接编辑，缺字段的半条规则画不出来。
fn sandbox_rule(item: &Value) -> Value {
    let kind = match item.get("kind").and_then(Value::as_str) {
        Some(kind) if RULE_KINDS.contains(&kind) => kind,
        _ => "text",
    };
    serde_json::json!({
        "id": item.get("id").and_then(Value::as_str).unwrap_or(""),
        "name": item.get("name").and_then(Value::as_str).unwrap_or(""),
        "enabled": item.get("enabled").and_then(Value::as_bool).unwrap_or(false),
        "kind": kind,
        "textMode": match item.get("textMode").and_then(Value::as_str) {
            Some(mode) if TEXT_MODES.contains(&mode) => mode,
            _ => "exact",
        },
        "pattern": item.get("pattern").and_then(Value::as_str).unwrap_or(""),
        "caseSensitive": item.get("caseSensitive").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn sandbox_rules(settings: &Map<String, Value>) -> Vec<Value> {
    settings
        .get("sandboxIgnoreRules")
        .and_then(Value::as_array)
        .map(|items| items.iter().map(sandbox_rule).collect())
        .unwrap_or_default()
}

/// 密钥尾巴：只在够长时给末四位（短密钥给尾巴等于把整把送出去）
fn key_hint(key: &str) -> String {
    let key = key.trim();
    if key.chars().count() <= 8 {
        return String::new();
    }
    key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect()
}

/// 搜索源清单（**永不回传密钥**）：界面拿 `hasKey` 判断“要不要重填”，拿 `keyHint` 认哪一把。
fn search_providers_public(settings: &Map<String, Value>) -> Vec<Value> {
    settings
        .get("searchProviders")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    let api_key = item.get("apiKey").and_then(Value::as_str).unwrap_or("");
                    serde_json::json!({
                        "id": item.get("id").and_then(Value::as_str).unwrap_or(""),
                        "name": item.get("name").and_then(Value::as_str).unwrap_or(""),
                        "type": item.get("type").and_then(Value::as_str).unwrap_or(""),
                        "enabled": item.get("enabled").and_then(Value::as_bool).unwrap_or(false),
                        "baseUrl": item.get("baseUrl").and_then(Value::as_str).unwrap_or(""),
                        "hasKey": !api_key.trim().is_empty(),
                        "keyHint": key_hint(api_key),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 界面要的那份快照（**有效值**：缺键时给的就是引擎真会用的那个数）。
///
/// 数据根 / 共库 / 运行中三个字段由 `host.rs` 补进来 —— 它们不在设置表里。
pub(crate) fn snapshot(settings: &Map<String, Value>) -> Value {
    let permissions: Vec<Value> = PERMISSIONS
        .iter()
        .map(|(name, fallback)| {
            serde_json::json!({
                "name": name,
                "decision": permission_decision(settings, name, fallback),
                "default": fallback,
            })
        })
        .collect();
    let (search_enabled, search_ready, search_name) = search_status(settings);

    serde_json::json!({
        "sandboxMode": match text_of(settings, "sandboxMode") {
            "off" => "off",
            "readonly" | "ro" => "readonly",
            _ => "on",
        },
        "allowEnvPrompt": bool_of(settings, "allowEnvPrompt", true),
        "permissions": permissions,
        "maxTokens": max_tokens_of(settings),
        "maxIterations": max_iterations_of(settings),
        "maxToolRounds": max_tool_rounds_of(settings),
        "contextWindowTokens": virlen_core::agent::compress::window_tokens_from_settings(settings),
        "modelRequestRetryCount": virlen_core::agent::provider::retry::retry_count_from_map(settings),
        "defaultWorkspace": text_of(settings, "defaultWorkspace"),
        "imageMaxDimension": int_of(settings, "imageMaxDimension")
            .filter(|value| IMAGE_DIMENSIONS.contains(value))
            .unwrap_or(1568),
        "imageConvertFormat": match text_of(settings, "imageConvertFormat") {
            "png" => "png",
            "webp" => "webp",
            _ => "jpeg",
        },
        "imageVisionAnalyzeOptimize": bool_of(settings, "imageVisionAnalyzeOptimize", true),
        "memoryEnabled": memory_enabled_of(settings),
        "memoryNormalTopK": memory_prompt::top_k_from_settings(settings),
        "memoryRedistillEnabled":
            virlen_core::agent::memory::redistill::redistill_enabled_from_settings(settings),
        "theme": theme_of(settings),
        "language": language_of(settings),
        "accentColor": accent_color_of(settings),
        "fontSize": font_size_of(settings),
        "hideToolCallThink": bool_of(settings, "hideToolCallThink", true),
        "contextAutoCompress": bool_of(settings, "contextAutoCompress", false),
        "contextAutoCompressThreshold": int_of(settings, "contextAutoCompressThreshold")
            .unwrap_or(AUTO_COMPRESS_RANGE.1)
            .clamp(AUTO_COMPRESS_RANGE.0, AUTO_COMPRESS_RANGE.1),
        "notifyOnComplete": bool_of(settings, "notifyOnComplete", true),
        "quickInputTemplates": quick_input_templates(settings),
        "defaultSearchProviderId": text_of(settings, "defaultSearchProviderId"),
        "sandboxRuleCount": sandbox_rule_count(settings),
        "sandboxIgnoreRules": sandbox_rules(settings),
        "searchProviderCount": search_enabled,
        "searchProviderReady": search_ready,
        "searchProviderName": search_name,
        "searchProviders": search_providers_public(settings),
    })
}

// ==================== 写入（白名单 + 夹取，错就整次拒绝） ====================

/// 工作目录的归一与校验：展开 `~` / `%USERPROFILE%` → 必须是绝对路径 → 必须存在且是目录
/// → canonical 化（去尾分隔符、取真身）。空串 = 不设置（引擎退回用户主目录）。
///
/// 展开与 canonicalize 只走 core 那一份（`sandbox::paths`）：两边各写一份的话，黑名单 /
/// 沙盒判据会在某些写法下静默不一致。
pub(crate) fn normalize_workspace(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    let path = std::path::PathBuf::from(expand_user_path(trimmed));
    if !path.is_absolute() {
        return Err(format!(
            "请填绝对路径（例如 E:\\code\\proj）：{}",
            path.display()
        ));
    }
    if !path.is_dir() {
        return Err(format!("目录不存在或不是文件夹：{}", path.display()));
    }
    Ok(canonicalize_path(&path).to_string_lossy().into_owned())
}

fn enum_of(raw: &Value, allowed: &[&str], label: &str) -> Result<String, String> {
    let value = raw
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{}的取值不对", label))?;
    if !allowed.contains(&value) {
        return Err(format!(
            "{}只能是 {}，收到 {}",
            label,
            allowed.join(" / "),
            value
        ));
    }
    Ok(value.to_owned())
}

fn bool_of_patch(raw: &Value, label: &str) -> Result<bool, String> {
    raw.as_bool()
        .ok_or_else(|| format!("{}必须是开 / 关", label))
}

fn int_of_patch(raw: &Value, label: &str) -> Result<i64, String> {
    json_i64(raw).ok_or_else(|| format!("{}必须是数字", label))
}

fn clamped(raw: &Value, label: &str, (min, max): (i64, i64)) -> Result<i64, String> {
    Ok(int_of_patch(raw, label)?.clamp(min, max))
}

/// 权限表：只认注册表里的 name，值只认三态。返回**合并后**的整份表 ——
/// 引擎读的是「表里有就按表、没有就按默认」，缺项不需要补，但整份回写能防住「只写了半张表」的中间态。
fn permissions_of(raw: &Value) -> Result<Value, String> {
    let map = raw
        .as_object()
        .ok_or_else(|| "权限必须是一个「名字 → 决策」的对象".to_owned())?;
    let mut out = Map::new();
    for (name, value) in map {
        if !PERMISSIONS.iter().any(|(known, _)| known == name) {
            return Err(format!("未知权限：{}", name));
        }
        let decision = value
            .as_str()
            .filter(|value| is_decision(value))
            .ok_or_else(|| format!("权限 {} 只能是 allow / ask / deny", name))?;
        out.insert(name.clone(), Value::String(decision.to_owned()));
    }
    Ok(Value::Object(out))
}

/// 一个必填短文本字段（去空白后不能为空，且有长度上界）。
fn text_field(item: &Value, key: &str, max: usize, label: &str) -> Result<String, String> {
    let value = item
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{}不能为空", label))?;
    if value.chars().count() > max {
        return Err(format!("{}太长（最多 {} 字）", label, max));
    }
    Ok(value.to_owned())
}

/// 一个可选短文本字段（缺字段 = 空串，超长拒绝）。
fn optional_text(item: &Value, key: &str, max: usize) -> Result<String, String> {
    let value = item.get(key).and_then(Value::as_str).unwrap_or("").trim();
    if value.chars().count() > max {
        return Err(format!("{}太长（最多 {} 字）", key, max));
    }
    Ok(value.to_owned())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

/// 快捷输入模板的校验：只存 `{ id, text }`，空文本直接丢掉（界面上那一行就是废的）。
fn quick_input_templates_patch(raw: &Value) -> Result<Value, String> {
    let items = raw
        .as_array()
        .ok_or_else(|| "快捷输入必须是一个列表".to_owned())?;
    if items.len() > MAX_QUICK_INPUT_TEMPLATES {
        return Err(format!("快捷输入最多 {} 条", MAX_QUICK_INPUT_TEMPLATES));
    }
    let mut out = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let text = item.get("text").and_then(Value::as_str).unwrap_or("").trim();
        if text.chars().count() > MAX_TEMPLATE_CHARS {
            return Err(format!("快捷输入文本最多 {} 字", MAX_TEMPLATE_CHARS));
        }
        if text.is_empty() {
            continue;
        }
        let id = item
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty() && id.chars().count() <= 64)
            .map(str::to_owned)
            .unwrap_or_else(|| format!("t{}", index));
        out.push(serde_json::json!({ "id": id, "text": text }));
    }
    Ok(Value::Array(out))
}

/// 沙盒脱壳规则的校验：`id` 唯一（界面靠它增删改），`kind` / `textMode` 只认白名单。
///
/// 不在这里跑 JS / 正则（那是引擎执行时的事，见 `domain/security/sandbox-ignore-rules`）：
/// 写不进库的规则比一条写错的正则更难查。
fn sandbox_rules_patch(raw: &Value) -> Result<Value, String> {
    let items = raw
        .as_array()
        .ok_or_else(|| "脱壳规则必须是一个列表".to_owned())?;
    if items.len() > MAX_SANDBOX_RULES {
        return Err(format!("脱壳规则最多 {} 条", MAX_SANDBOX_RULES));
    }
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let id = text_field(item, "id", 64, "规则 ID")?;
        if !seen.insert(id.clone()) {
            return Err(format!("规则 ID 重复：{}", id));
        }
        let pattern = optional_text(item, "pattern", 4_000)?;
        out.push(serde_json::json!({
            "id": id,
            "name": optional_text(item, "name", 100)?,
            "enabled": bool_of_patch(item.get("enabled").unwrap_or(&Value::Bool(false)), "规则启用")?,
            "kind": enum_of(item.get("kind").unwrap_or(&Value::Null), &RULE_KINDS, "规则类型")?,
            "textMode": enum_of(item.get("textMode").unwrap_or(&Value::Null), &TEXT_MODES, "文本比较方式")?,
            "pattern": pattern,
            "caseSensitive": bool_of_patch(
                item.get("caseSensitive").unwrap_or(&Value::Bool(false)),
                "区分大小写"
            )?,
        }));
    }
    Ok(Value::Array(out))
}

/// 搜索源的校验：**密钥不回流** —— 没带的 `apiKey` 表示“保持原密钥”，由
/// [`merge_search_providers`] 从旧值里补。
fn search_providers_patch(raw: &Value) -> Result<Value, String> {
    let items = raw
        .as_array()
        .ok_or_else(|| "搜索源必须是一个列表".to_owned())?;
    if items.len() > MAX_SEARCH_PROVIDERS {
        return Err(format!("搜索源最多 {} 个", MAX_SEARCH_PROVIDERS));
    }
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let id = text_field(item, "id", 64, "搜索源 ID")?;
        if !seen.insert(id.clone()) {
            return Err(format!("搜索源 ID 重复：{}", id));
        }
        let mut entry = serde_json::json!({
            "id": id,
            "name": optional_text(item, "name", 100)?,
            "type": enum_of(item.get("type").unwrap_or(&Value::Null), &SEARCH_TYPES, "搜索源类型")?,
            "baseUrl": optional_text(item, "baseUrl", 500)?,
            "enabled": bool_of_patch(item.get("enabled").unwrap_or(&Value::Bool(false)), "搜索源启用")?,
        });
        if let Some(key) = item.get("apiKey") {
            let key = key
                .as_str()
                .ok_or_else(|| "搜索源密钥必须是字符串".to_owned())?;
            if key.chars().count() > 400 {
                return Err("搜索源密钥太长".to_owned());
            }
            entry["apiKey"] = Value::String(key.trim().to_owned());
        }
        out.push(entry);
    }
    Ok(Value::Array(out))
}

/// 把这一版的搜索源与库里那一版合并：只带 `id` 的项把旧密钥 / 创建时间接过来。
///
/// 为什么在写入前合并、而不让界面回传密钥：快照里**永远不带密钥**（安全红线），
/// 界面编辑时手里就只有 `hasKey`。把“没带 = 不改”做成唯一语义，界面就不会因为漏填而把密钥洗掉。
pub(crate) fn merge_search_providers(incoming: &Value, existing: &Map<String, Value>) -> Value {
    let Some(items) = incoming.as_array() else {
        return incoming.clone();
    };
    let now = now_ms();
    let previous: Vec<&Value> = existing
        .get("searchProviders")
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .unwrap_or_default();
    let merged: Vec<Value> = items
        .iter()
        .map(|item| {
            let id = item.get("id").and_then(Value::as_str).unwrap_or("");
            let old = previous
                .iter()
                .find(|old| old.get("id").and_then(Value::as_str) == Some(id));
            let mut entry = item.as_object().cloned().unwrap_or_default();
            if !entry.contains_key("apiKey") {
                let key = old
                    .and_then(|old| old.get("apiKey"))
                    .cloned()
                    .unwrap_or_else(|| Value::String(String::new()));
                entry.insert("apiKey".into(), key);
            }
            let created = old
                .and_then(|old| old.get("createdAt"))
                .cloned()
                .or_else(|| entry.get("createdAt").cloned())
                .unwrap_or_else(|| Value::from(now));
            entry.insert("createdAt".into(), created);
            entry.insert("updatedAt".into(), Value::from(now));
            Value::Object(entry)
        })
        .collect();
    Value::Array(merged)
}

/// 把界面的一次改动校验成「要写库的键」。只回**传入的键**（不整份覆盖：别处的改动不能被顶掉）。
///
/// 错就整次拒绝（不是写一半）：设置页是一屏多字段，半份生效比不生效更难查。
pub(crate) fn apply_patch(patch: &str) -> Result<Map<String, Value>, String> {
    let value: Value = serde_json::from_str(patch).map_err(|e| format!("设置无法解析：{}", e))?;
    let object = value
        .as_object()
        .ok_or_else(|| "设置必须是一个对象".to_owned())?;
    let mut out = Map::new();
    for (key, raw) in object {
        let entry = match key.as_str() {
            "sandboxMode" => Value::String(enum_of(raw, &SANDBOX_MODES, "沙盒模式")?),
            "allowEnvPrompt" => Value::Bool(bool_of_patch(raw, "环境信息注入")?),
            "permissions" => permissions_of(raw)?,
            "maxTokens" => Value::from(clamped(raw, "单次回复长度", MAX_TOKENS_RANGE)?),
            "maxIterations" => Value::from(clamped(raw, "验证轮数", MAX_ITERATIONS_RANGE)?),
            "maxToolRounds" => Value::from(clamped(raw, "工具轮数", MAX_TOOL_ROUNDS_RANGE)?),
            "contextWindowTokens" => Value::from(clamped(raw, "上下文窗口", CONTEXT_WINDOW_RANGE)?),
            "modelRequestRetryCount" => {
                Value::from(normalize_retry_count(int_of_patch(raw, "重试次数")?))
            }
            "defaultWorkspace" => {
                let raw = raw
                    .as_str()
                    .ok_or_else(|| "默认工作目录必须是字符串".to_owned())?;
                Value::String(normalize_workspace(raw)?)
            }
            "imageMaxDimension" => {
                let dimension = int_of_patch(raw, "图片最长边")?;
                if !IMAGE_DIMENSIONS.contains(&dimension) {
                    return Err(format!(
                        "图片最长边只能是 {}，收到 {}",
                        IMAGE_DIMENSIONS
                            .iter()
                            .map(|value| value.to_string())
                            .collect::<Vec<_>>()
                            .join(" / "),
                        dimension
                    ));
                }
                Value::from(dimension)
            }
            "imageConvertFormat" => Value::String(enum_of(raw, &IMAGE_FORMATS, "图片格式")?),
            "imageVisionAnalyzeOptimize" => Value::Bool(bool_of_patch(raw, "图片内容提取")?),
            "memoryEnabled" => Value::Bool(bool_of_patch(raw, "记忆")?),
            "memoryNormalTopK" => Value::from(
                int_of_patch(raw, "记忆条数")?.clamp(1, MEMORY_NORMAL_TOP_K_MAX as i64),
            ),
            "memoryRedistillEnabled" => Value::Bool(bool_of_patch(raw, "记忆再蒸馏")?),
            "theme" => Value::String(enum_of(raw, &THEMES, "主题")?),
            "language" => Value::String(enum_of(raw, &LANGUAGES, "界面语言")?),
            "fontSize" => Value::String(enum_of(raw, &FONT_SIZES, "字体大小")?),
            "accentColor" => {
                let raw = raw
                    .as_str()
                    .ok_or_else(|| "主题色必须是字符串".to_owned())?;
                // 空串 = 恢复默认；其余必须能规范化，否则界面下次读到的是空串（静默变回默认色）
                if raw.trim().is_empty() {
                    Value::String(String::new())
                } else {
                    Value::String(normalize_accent(raw).ok_or_else(|| {
                        format!("主题色要写成 #RRGGBB，收到 {}", raw.trim())
                    })?)
                }
            }
            "hideToolCallThink" => Value::Bool(bool_of_patch(raw, "隐藏思考过程")?),
            "contextAutoCompress" => Value::Bool(bool_of_patch(raw, "自动压缩")?),
            "contextAutoCompressThreshold" => {
                Value::from(clamped(raw, "自动压缩阈值", AUTO_COMPRESS_RANGE)?)
            }
            "notifyOnComplete" => Value::Bool(bool_of_patch(raw, "完成通知")?),
            "quickInputTemplates" => quick_input_templates_patch(raw)?,
            "sandboxIgnoreRules" => sandbox_rules_patch(raw)?,
            "searchProviders" => search_providers_patch(raw)?,
            "defaultSearchProviderId" => {
                let raw = raw
                    .as_str()
                    .ok_or_else(|| "默认搜索源必须是字符串".to_owned())?;
                if raw.chars().count() > 64 {
                    return Err("默认搜索源 ID 太长".to_owned());
                }
                Value::String(raw.trim().to_owned())
            }
            other => return Err(format!("未知设置项：{}", other)),
        };
        out.insert(key.clone(), entry);
    }
    if out.is_empty() {
        return Err("没有要保存的设置".to_owned());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(raw: &str) -> Map<String, Value> {
        serde_json::from_str(raw).unwrap()
    }

    /// 快照给的是**有效值**（缺键时就是引擎真会用的数），且权限表按注册表补齐
    #[test]
    fn snapshot_reports_effective_values_and_defaults_permissions() {
        let snapshot = snapshot(&Map::new());
        assert_eq!(snapshot["sandboxMode"], Value::String("on".into()));
        assert_eq!(snapshot["maxTokens"], Value::from(8192));
        assert_eq!(snapshot["maxIterations"], Value::from(5));
        assert_eq!(snapshot["maxToolRounds"], Value::from(30));
        assert_eq!(snapshot["contextWindowTokens"], Value::from(200_000));
        assert_eq!(snapshot["modelRequestRetryCount"], Value::from(3));
        assert_eq!(snapshot["imageMaxDimension"], Value::from(1568));
        assert_eq!(snapshot["imageConvertFormat"], Value::String("jpeg".into()));
        assert_eq!(snapshot["memoryNormalTopK"], Value::from(20));
        assert_eq!(snapshot["memoryEnabled"], Value::Bool(true));
        assert_eq!(snapshot["allowEnvPrompt"], Value::Bool(true));

        let permissions = snapshot["permissions"].as_array().unwrap();
        assert_eq!(permissions.len(), PERMISSIONS.len());
        let normal = permissions
            .iter()
            .find(|item| item["name"] == "terminal.normal.execute")
            .unwrap();
        assert_eq!(normal["decision"], Value::String("allow".into()));
    }

    /// 表里写了什么就报什么（有效值，不是默认值），非法值退回默认 —— 界面不该显示一个引擎
    /// 不会执行的值
    #[test]
    fn snapshot_reflects_stored_values_and_ignores_junk() {
        let settings = map(
            r#"{"sandboxMode":"off","maxTokens":32768,"permissions":{"script.execute":"deny"},
                "imageMaxDimension":1280,"imageConvertFormat":"gif","modelRequestRetryCount":99,
                "memoryNormalTopK":0}"#,
        );
        let snapshot = snapshot(&settings);
        assert_eq!(snapshot["sandboxMode"], Value::String("off".into()));
        assert_eq!(snapshot["maxTokens"], Value::from(32768));
        assert_eq!(snapshot["imageMaxDimension"], Value::from(1568), "非法档位退回默认");
        assert_eq!(snapshot["imageConvertFormat"], Value::String("jpeg".into()));
        assert_eq!(snapshot["modelRequestRetryCount"], Value::from(10), "夹到上限");
        assert_eq!(snapshot["memoryNormalTopK"], Value::from(1), "0 钳到 1");
        let script = snapshot["permissions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["name"] == "script.execute")
            .unwrap();
        assert_eq!(script["decision"], Value::String("deny".into()));
    }

    /// 搜索源与沙盒规则只报状态：没配就是「用不了」，配了但没启用也一样
    #[test]
    fn snapshot_reports_search_and_rule_status() {
        let settings = map(
            r#"{"searchProviders":[{"id":"s1","name":"Tavily","enabled":true},
                                  {"id":"s2","name":"Bocha","enabled":false}],
                "defaultSearchProviderId":"s2",
                "sandboxIgnoreRules":[{"enabled":true},{"enabled":false}]}"#,
        );
        let snapshot = snapshot(&settings);
        assert_eq!(snapshot["searchProviderCount"], Value::from(1));
        assert_eq!(snapshot["searchProviderReady"], Value::Bool(false), "默认源被停用");
        assert_eq!(snapshot["sandboxRuleCount"], Value::from(1), "只数启用的");
    }

    /// 只写传入的键；数值夹取；枚举错就整次拒绝
    #[test]
    fn patch_writes_only_given_keys_and_clamps_numbers() {
        let patch = apply_patch(r#"{"maxTokens":99999999,"memoryNormalTopK":999}"#).unwrap();
        assert_eq!(patch.len(), 2);
        assert_eq!(patch["maxTokens"], Value::from(1_000_000));
        assert_eq!(patch["memoryNormalTopK"], Value::from(20));

        let err = apply_patch(r#"{"sandboxMode":"sometimes"}"#).unwrap_err();
        assert!(err.contains("沙盒模式"), "{err}");
        let err = apply_patch(r#"{"nope":1}"#).unwrap_err();
        assert!(err.contains("未知设置项"), "{err}");
        let err = apply_patch("{}").unwrap_err();
        assert!(err.contains("没有要保存"), "{err}");
        let err = apply_patch(r#"{"permissions":{"terminal.normal.execute":"maybe"}}"#).unwrap_err();
        assert!(err.contains("allow / ask / deny"), "{err}");
        let err = apply_patch(r#"{"permissions":{"unknown.perm":"allow"}}"#).unwrap_err();
        assert!(err.contains("未知权限"), "{err}");
        let err = apply_patch(r#"{"imageMaxDimension":1280}"#).unwrap_err();
        assert!(err.contains("图片最长边"), "{err}");
    }

    /// 工作目录：空串 = 不设置；相对路径 / 不存在的目录都拒绝（写进去只会让每轮工具都失败）
    #[test]
    fn workspace_patch_normalizes_or_rejects() {
        let patch = apply_patch(r#"{"defaultWorkspace":"  "}"#).unwrap();
        assert_eq!(patch["defaultWorkspace"], Value::String(String::new()));

        let err = apply_patch(r#"{"defaultWorkspace":"relative/path"}"#).unwrap_err();
        assert!(err.contains("绝对路径"), "{err}");

        let missing = std::env::temp_dir().join(format!("virlen-missing-{}", uuid::Uuid::new_v4()));
        let err = apply_patch(&format!(
            r#"{{"defaultWorkspace":{}}}"#,
            serde_json::to_string(&missing.to_string_lossy()).unwrap()
        ))
        .unwrap_err();
        assert!(err.contains("不存在"), "{err}");

        let existing = std::env::temp_dir();
        let patch = apply_patch(&format!(
            r#"{{"defaultWorkspace":{}}}"#,
            serde_json::to_string(&existing.to_string_lossy()).unwrap()
        ))
        .unwrap();
        assert!(!patch["defaultWorkspace"].as_str().unwrap().is_empty());
    }

    /// 重试次数与 core 共用一份夹取（0 真的表示「不重试」）
    #[test]
    fn retry_count_uses_core_normalizer() {
        let patch = apply_patch(r#"{"modelRequestRetryCount":0}"#).unwrap();
        assert_eq!(patch["modelRequestRetryCount"], Value::from(0));
        let patch = apply_patch(r#"{"modelRequestRetryCount":-5}"#).unwrap();
        assert_eq!(patch["modelRequestRetryCount"], Value::from(0));
    }

    /// 新增的界面项（外观 / 聊天 / 快捷输入）：缺键时给的就是默认值
    #[test]
    fn snapshot_reports_ui_defaults() {
        let snapshot = snapshot(&Map::new());
        assert_eq!(snapshot["theme"], Value::String("system".into()));
        assert_eq!(snapshot["language"], Value::String("zh-CN".into()));
        assert_eq!(snapshot["accentColor"], Value::String(String::new()));
        assert_eq!(snapshot["fontSize"], Value::String("medium".into()));
        assert_eq!(snapshot["hideToolCallThink"], Value::Bool(true));
        assert_eq!(snapshot["contextAutoCompress"], Value::Bool(false));
        assert_eq!(snapshot["contextAutoCompressThreshold"], Value::from(100));
        assert_eq!(snapshot["notifyOnComplete"], Value::Bool(true));
        assert_eq!(snapshot["quickInputTemplates"], Value::Array(Vec::new()));
        assert_eq!(snapshot["sandboxIgnoreRules"], Value::Array(Vec::new()));
        assert_eq!(snapshot["searchProviders"], Value::Array(Vec::new()));
    }

    /// 搜索源的密钥永不回传：只报 `hasKey` + 末四位；短密钥连尾巴也不给
    #[test]
    fn search_snapshot_never_returns_the_key() {
        let settings = map(
            r#"{"searchProviders":[{"id":"s1","name":"Tavily","type":"tavily",
                 "apiKey":"sk-abcdef123456","enabled":true},
                {"id":"s2","name":"Bocha","type":"bocha","apiKey":"short","enabled":true}]}"#,
        );
        let snapshot = snapshot(&settings);
        let text = snapshot.to_string();
        assert!(!text.contains("sk-abcdef123456"), "密钥不得出现在快照里");
        let items = snapshot["searchProviders"].as_array().unwrap();
        assert_eq!(items[0]["hasKey"], Value::Bool(true));
        assert_eq!(items[0]["keyHint"], Value::String("3456".into()));
        assert_eq!(items[1]["keyHint"], Value::String(String::new()), "短密钥不给尾巴");
    }

    /// 快捷输入：空文本丢掉、缺 id 按位置补；规则 / 搜索源的 id 必须唯一
    #[test]
    fn new_patch_fields_are_validated() {
        let patch = apply_patch(
            r#"{"quickInputTemplates":[{"text":"  "},{"id":"a","text":"看新闻"},{"text":"继续"}]}"#,
        )
        .unwrap();
        let items = patch["quickInputTemplates"].as_array().unwrap();
        assert_eq!(items.len(), 2, "空文本那条被丢掉");
        assert_eq!(items[0]["id"], Value::String("a".into()));
        assert_eq!(items[1]["id"], Value::String("t2".into()), "缺 id 按原位置补");

        let err = apply_patch(r#"{"theme":"blue"}"#).unwrap_err();
        assert!(err.contains("主题"), "{err}");
        let patch = apply_patch(r#"{"contextAutoCompressThreshold":0}"#).unwrap();
        assert_eq!(patch["contextAutoCompressThreshold"], Value::from(1), "夹到 1");
        let err = apply_patch(
            r#"{"sandboxIgnoreRules":[
                {"id":"r1","kind":"text","textMode":"exact","pattern":"ls"},
                {"id":"r1","kind":"text","textMode":"exact","pattern":"pwd"}]}"#,
        )
        .unwrap_err();
        assert!(err.contains("规则 ID 重复"), "{err}");
        let err = apply_patch(
            r#"{"sandboxIgnoreRules":[{"id":"r1","kind":"glob","textMode":"exact"}]}"#,
        )
        .unwrap_err();
        assert!(err.contains("规则类型"), "{err}");

        let err = apply_patch(
            r#"{"searchProviders":[{"id":"s1","type":"tavily"},{"id":"s1","type":"bocha"}]}"#,
        )
        .unwrap_err();
        assert!(err.contains("搜索源 ID 重复"), "{err}");
        let patch = apply_patch(
            r#"{"searchProviders":[{"id":"s1","name":"Tavily","type":"tavily","enabled":true}]}"#,
        )
        .unwrap();
        assert!(
            patch["searchProviders"][0].get("apiKey").is_none(),
            "未带密钥时不能凭空写一个空串（那样会把旧密钥洗掉）"
        );
    }

    /// 外观三键：语言 / 字号只认白名单，主题色统一规范化成 `#rrggbb` 小写；读侧对非法值退回默认
    #[test]
    fn appearance_keys_round_trip() {
        let patch = apply_patch(
            r##"{"language":"en-US","fontSize":"large","accentColor":"#C2410C"}"##,
        )
        .unwrap();
        assert_eq!(patch["language"], Value::String("en-US".into()));
        assert_eq!(patch["fontSize"], Value::String("large".into()));
        assert_eq!(patch["accentColor"], Value::String("#c2410c".into()));

        let patch = apply_patch(r#"{"accentColor":"4f4"}"#).unwrap();
        assert_eq!(patch["accentColor"], Value::String("#44ff44".into()), "#rgb 展开、# 可省");

        let patch = apply_patch(r#"{"accentColor":"  "}"#).unwrap();
        assert_eq!(patch["accentColor"], Value::String(String::new()), "空串 = 恢复默认");

        let err = apply_patch(r##"{"accentColor":"#12345"}"##).unwrap_err();
        assert!(err.contains("主题色"), "{err}");
        let err = apply_patch(r#"{"language":"ja-JP"}"#).unwrap_err();
        assert!(err.contains("界面语言"), "{err}");
        let err = apply_patch(r#"{"fontSize":"huge"}"#).unwrap_err();
        assert!(err.contains("字体大小"), "{err}");

        // 读侧：库里存了非法值 → 按默认上报（界面不该显示一个引擎不会用的值）
        let settings = map(r#"{"language":"ja-JP","fontSize":"huge","accentColor":"nope"}"#);
        let snapshot = snapshot(&settings);
        assert_eq!(snapshot["language"], Value::String("zh-CN".into()));
        assert_eq!(snapshot["fontSize"], Value::String("medium".into()));
        assert_eq!(snapshot["accentColor"], Value::String(String::new()));
    }

    /// 合并：没带密钥 → 接上旧的；显式空串 → 清掉；创建时间保留
    #[test]
    fn merge_search_providers_keeps_the_stored_key() {
        let existing = map(
            r#"{"searchProviders":[{"id":"s1","apiKey":"sk-old","createdAt":7}]}"#,
        );
        let incoming = serde_json::json!([
            {"id":"s1","name":"Tavily","type":"tavily","baseUrl":"","enabled":true},
            {"id":"s2","name":"新","type":"bocha","baseUrl":"","enabled":true}
        ]);
        let merged = merge_search_providers(&incoming, &existing);
        let items = merged.as_array().unwrap();
        assert_eq!(items[0]["apiKey"], Value::String("sk-old".into()));
        assert_eq!(items[0]["createdAt"], Value::from(7));
        assert_eq!(items[1]["apiKey"], Value::String(String::new()));
        assert!(items[1]["createdAt"].as_i64().unwrap() > 0);

        let cleared = serde_json::json!([{"id":"s1","type":"tavily","apiKey":""}]);
        let merged = merge_search_providers(&cleared, &existing);
        assert_eq!(merged[0]["apiKey"], Value::String(String::new()), "显式空串 = 清掉");
    }
}
