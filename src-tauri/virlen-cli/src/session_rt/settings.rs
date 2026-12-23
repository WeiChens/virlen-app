//! `/settings` 的设置项表 —— **只收 CLI 真的会读**的那些 `app_settings` 键（与桌面端同一份）。
//!
//! 为什么单独一层，而不是散在 `tui/app.rs`：
//! 1. TUI 面板与顺序输出模式（`/settings <键> <值>`）读写**同一份**表 —— 两处各写一份必然漂移
//!    （本项目铁律 1 的同类问题）；
//! 2. 「取值域 / 默认值 / 落库后的内存同步」全是纯逻辑，可以脱终端单测。
//!
//! ⚠️ 键名与前端 `SettingsStore` 字段**同名同层**（camelCase），Rust 侧不建映射表 ——
//! 与 `config` 子命令同一条约定（见 `virlen_core::session_db::settings` 文件头）。
//!
//! 为什么「不收」另外几个同类的键（写进面板只会误导用户）：
//! - `providers` / `mcpServers` / `agents` / `searchProviders`：结构化配置，面板放不下，各自有命令
//!   （`virlen-cli provider` / `agent` …）；
//! - `memoryEnabled`：桌面端已固定启用（老版本写过的 false 会被纠正），CLI 侧没有关掉它的语义；
//! - `aiGenerateTitle` / `contextAutoCompress*`：**CLI 不读**（标题与自动压缩的判据在前端 TS 里），
//!   写成什么都不会改变 CLI 行为；
//! - `autoContinueEnabled` / `autoContinueMaxRounds` / `autoContinueStopPrompt`：**会话级**配置
//!   （`Session.auto_continue`，按会话隔离，见 `docs/auto-continue-plan.md`）—— 不在全局设置表里；
//!   CLI 与桌面端共用同一份库，桌面端在会话里开启后 CLI 跑该会话时照常生效。

use serde_json::{Map, Value};

use super::SessionRuntime;

/// 一项设置怎么取值
pub(crate) enum SettingKind {
    /// 开关（落库 `true` / `false`）
    Bool,
    /// 枚举（值必须是 `choices` 里的某一个）
    Enum(&'static [SettingChoice]),
    /// 整数：面板给 `presets`，命令行写值按 `min..=max` 校验
    Int {
        min: i64,
        max: i64,
        presets: &'static [SettingChoice],
    },
}

/// 一个候选值：落库的 `value`（`"32000"`）与界面上显示的 `label`（`"32k"`）
///
/// 两者分开是为了「数字用人类单位看、落库仍是纯数字」：`32k` 写进 `app_settings` 会让桌面端
/// 的 `contextWindowTokens`（TS 里是 number）读不动。
pub(crate) struct SettingChoice {
    pub(crate) value: &'static str,
    pub(crate) label: &'static str,
}

/// 候选表里的常量构造（`const` 上下文可用，省得每处重复写结构体名）
const fn choice(value: &'static str, label: &'static str) -> SettingChoice {
    SettingChoice { value, label }
}

/// 键**缺失**时的默认值 —— 与桌面端 `SettingsStore` 的默认值同值，改了要两边一起改
pub(crate) enum SettingDefault {
    Bool(bool),
    Text(&'static str),
    Int(i64),
}

/// 改完什么时候生效
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingScope {
    /// 立刻：状态行 / 压缩闸 / 下一次工具调用就用新值
    Now,
    /// 新建会话才生效：系统提示词在**会话创建时**拍下（与工作目录同一条语义）
    NewSession,
}

impl SettingScope {
    /// 回显 / 面板里的「什么时候生效」
    pub(crate) fn note(self) -> &'static str {
        match self {
            Self::Now => "立即生效",
            Self::NewSession => "新建会话生效",
        }
    }
}

/// 一项设置
pub(crate) struct SettingDef {
    /// `app_settings` 的键名（与前端同名字段，**不要**改大小写写法的风格）
    pub(crate) key: &'static str,
    /// 面板 / 清单里的中文名
    pub(crate) label: &'static str,
    /// 一句话说明（面板底部与 `/settings` 清单里显示）
    pub(crate) desc: &'static str,
    pub(crate) kind: SettingKind,
    pub(crate) default: SettingDefault,
    pub(crate) scope: SettingScope,
}

/// 全部可改项 —— **声明顺序即展示顺序**（面板从上到下、清单从上到下）
pub(crate) const SETTINGS: &[SettingDef] = &[
    SettingDef {
        key: "contextWindowTokens",
        label: "上下文窗口",
        desc: "100% 对应的 token 数（状态行的 ctx 百分比与压缩闸都按它算）",
        kind: SettingKind::Int {
            min: 1024,
            max: 1_000_000,
            presets: &[
                choice("32000", "32k"),
                choice("64000", "64k"),
                choice("128000", "128k"),
                choice("200000", "200k"),
                choice("400000", "400k"),
                choice("1000000", "1M"),
            ],
        },
        default: SettingDefault::Int(200_000),
        scope: SettingScope::Now,
    },
    SettingDef {
        key: "contextThresholdPercent",
        label: "上下文阈值",
        desc: "上下文占用超过该比例时：自动继续开启则先自动压缩再继续本轮，否则立即终止本轮对话（默认 250% = 上下文窗口的 2.5 倍；100% = 上下文窗口）",
        kind: SettingKind::Int {
            min: 1,
            max: 1000,
            presets: &[
                choice("100", "100%"),
                choice("150", "150%"),
                choice("200", "200%"),
                choice("250", "250%"),
                choice("300", "300%"),
                choice("500", "500%"),
            ],
        },
        default: SettingDefault::Int(250),
        scope: SettingScope::Now,
    },
    SettingDef {
        key: "contextCompressMode",
        label: "默认压缩方式",
        desc: "压缩方式面板预选哪一种（ai 摘要会调一次模型；raw 正文压缩零消耗、丢思考；prune 工具剪枝零消耗、保留思考；两者都把工具调用与返回压成一行摘要、正文不删）",
        kind: SettingKind::Enum(&[
            choice("ai", "ai 摘要"),
            choice("raw", "raw 正文压缩"),
            choice("prune", "prune 工具剪枝"),
        ]),
        default: SettingDefault::Text("ai"),
        scope: SettingScope::Now,
    },
    SettingDef {
        key: "sandboxMode",
        label: "沙盒模式",
        desc: "命令与文件写入的沙盒档位（on 写隔离 / readonly 只读 / off 裸跑）",
        kind: SettingKind::Enum(&[
            choice("on", "on 写隔离"),
            choice("readonly", "readonly 只读"),
            choice("off", "off 裸跑"),
        ]),
        default: SettingDefault::Text("on"),
        scope: SettingScope::Now,
    },
    SettingDef {
        key: "maxToolRounds",
        label: "最大工具轮数",
        desc: "一个回合里最多几轮工具调用（防无限循环）",
        kind: SettingKind::Int {
            min: 1,
            max: 500,
            presets: &[
                choice("10", "10"),
                choice("20", "20"),
                choice("30", "30"),
                choice("50", "50"),
                choice("100", "100"),
            ],
        },
        default: SettingDefault::Int(30),
        scope: SettingScope::Now,
    },
    SettingDef {
        key: "maxIterations",
        label: "最大迭代次数",
        desc: "迭代模式（执行 → 验证 → 修复）的最大轮数",
        kind: SettingKind::Int {
            min: 1,
            max: 50,
            presets: &[
                choice("1", "1"),
                choice("3", "3"),
                choice("5", "5"),
                choice("10", "10"),
            ],
        },
        default: SettingDefault::Int(5),
        scope: SettingScope::Now,
    },
    SettingDef {
        key: "maxTokens",
        label: "单次回复上限",
        desc: "每次模型请求的 max_tokens（输出长度上限）",
        kind: SettingKind::Int {
            min: 256,
            max: 1_000_000,
            presets: &[
                choice("4096", "4k"),
                choice("8192", "8k"),
                choice("16384", "16k"),
                choice("32768", "32k"),
                choice("65536", "64k"),
                choice("131072", "128k"),
            ],
        },
        default: SettingDefault::Int(32_768),
        scope: SettingScope::Now,
    },
    SettingDef {
        key: "modelRequestRetryCount",
        label: "请求重试次数",
        desc: "模型请求失败后重试几次（0 = 不重试，每次间隔 4 秒）",
        kind: SettingKind::Int {
            min: 0,
            max: 10,
            presets: &[
                choice("0", "0"),
                choice("1", "1"),
                choice("3", "3"),
                choice("5", "5"),
                choice("10", "10"),
            ],
        },
        default: SettingDefault::Int(3),
        scope: SettingScope::Now,
    },
    SettingDef {
        key: "memoryNormalTopK",
        label: "记忆注入条数",
        desc: "每轮注入的普通记忆条数（永久记忆全量注入，不受它影响）",
        kind: SettingKind::Int {
            min: 1,
            max: 20,
            presets: &[
                choice("1", "1"),
                choice("5", "5"),
                choice("10", "10"),
                choice("20", "20"),
            ],
        },
        default: SettingDefault::Int(20),
        scope: SettingScope::Now,
    },
    SettingDef {
        key: "allowEnvPrompt",
        label: "注入环境信息",
        desc: "系统提示词里带操作系统与工作目录（会话创建时拍下）",
        kind: SettingKind::Bool,
        default: SettingDefault::Bool(true),
        scope: SettingScope::NewSession,
    },
];

impl SettingDef {
    /// 键缺失时的默认值（**定型好的 JSON**）
    fn default_value(&self) -> Value {
        match self.default {
            SettingDefault::Bool(b) => Value::Bool(b),
            SettingDefault::Text(s) => Value::String(s.to_string()),
            SettingDefault::Int(n) => Value::from(n),
        }
    }

    /// 默认值的文本形式（喂给 [`Self::parse`] / 比较用）
    ///
    /// 只在单测里用：生产代码走 [`Self::default_value`]（已是定型好的 JSON），不经过文本。
    #[cfg(test)]
    fn default_text(&self) -> String {
        match self.default {
            SettingDefault::Bool(b) => if b { "true" } else { "false" }.to_string(),
            SettingDefault::Text(s) => s.to_string(),
            SettingDefault::Int(n) => n.to_string(),
        }
    }

    /// 库里那条值 → **合法的规范值**（脏值 / 越界 / 类型不对都退回默认）
    ///
    /// 为什么不让脏值直接显示：桌面端可能写进一个 CLI 认不出的值（比如手改过库），
    /// 那时「显示它」会让状态行与压缩闸按一个不存在的档位算，不如按默认值算并标「默认」。
    pub(crate) fn effective(&self, raw: Option<&Value>) -> Value {
        let Some(raw) = raw else {
            return self.default_value();
        };
        match &self.kind {
            SettingKind::Bool => raw
                .as_bool()
                .map(Value::Bool)
                .unwrap_or_else(|| self.default_value()),
            SettingKind::Enum(_) => raw
                .as_str()
                .and_then(|s| self.canonical(s))
                .map(Value::String)
                .unwrap_or_else(|| self.default_value()),
            SettingKind::Int { min, max, .. } => {
                let n = raw
                    .as_i64()
                    .or_else(|| raw.as_str().and_then(parse_int));
                match n {
                    Some(n) if n >= *min && n <= *max => Value::from(n),
                    _ => self.default_value(),
                }
            }
        }
    }

    /// 展示文案（面板的「当前值」、清单、写入回显）：`200k` / `开` / `ai 摘要`
    pub(crate) fn display(&self, raw: Option<&Value>) -> String {
        let v = self.effective(raw);
        match &self.kind {
            SettingKind::Bool => {
                if v.as_bool().unwrap_or(false) {
                    "开".to_string()
                } else {
                    "关".to_string()
                }
            }
            SettingKind::Enum(choices) => label_of(&v, choices),
            SettingKind::Int { presets, .. } => label_of(&v, presets),
        }
    }

    /// 面板里的一整行：`上下文窗口 = 200k（默认）`
    ///
    /// 「（默认）」= 库里**没有**这条键（而不是「等于默认值」）：两者对排查有意义
    /// （后者说明有人显式写过）。
    pub(crate) fn row_text(&self, raw: Option<&Value>) -> String {
        format!(
            "{} = {}{}",
            self.label,
            self.display(raw),
            if raw.is_none() { "（默认）" } else { "" }
        )
    }

    /// 面板里的候选（值是**落库文本**，选中后交给 [`Self::parse`] 定型）
    pub(crate) fn choices(&self) -> Vec<(String, String)> {
        match &self.kind {
            SettingKind::Bool => vec![
                ("true".to_string(), "开".to_string()),
                ("false".to_string(), "关".to_string()),
            ],
            SettingKind::Enum(choices) | SettingKind::Int { presets: choices, .. } => choices
                .iter()
                .map(|c| (c.value.to_string(), c.label.to_string()))
                .collect(),
        }
    }

    /// 把用户输入的文本定型成要落库的 JSON（**校验的唯一入口**）
    ///
    /// 认不出的值一律报错，绝不静默退回默认：写配置是「用户显式表达」，猜错等于把设置写歪
    /// （`/usage`、`/compress` 的既有取舍同源）。
    pub(crate) fn parse(&self, text: &str) -> Result<Value, String> {
        let t = text.trim();
        if t.is_empty() {
            return Err(format!("`{}` 需要一个取值", self.label));
        }
        match &self.kind {
            SettingKind::Bool => match t.to_ascii_lowercase().as_str() {
                "true" | "on" | "1" | "yes" | "y" | "开" | "是" => Ok(Value::Bool(true)),
                "false" | "off" | "0" | "no" | "n" | "关" | "否" => Ok(Value::Bool(false)),
                _ => Err(format!("`{}` 只接受 开 / 关（true / false）", self.label)),
            },
            SettingKind::Enum(choices) => self
                .canonical(t)
                .map(Value::String)
                .ok_or_else(|| format!("`{}` 的取值: {}", self.label, label_list(choices))),
            SettingKind::Int { min, max, presets } => {
                // 预设的 label（`32k`）与 value（`32000`）都认：用户往往是从面板/清单里抄过来的
                let from_preset = presets
                    .iter()
                    .find(|c| c.value.eq_ignore_ascii_case(t) || c.label.eq_ignore_ascii_case(t))
                    .and_then(|c| parse_int(c.value));
                let Some(n) = from_preset.or_else(|| parse_int(t)) else {
                    return Err(format!("`{}` 需要一个整数（{min}..={max}）", self.label));
                };
                if n < *min || n > *max {
                    return Err(format!(
                        "`{}` 的取值必须在 {min}..={max}（收到 {n}）",
                        self.label
                    ));
                }
                Ok(Value::from(n))
            }
        }
    }

    /// 枚举项 / 预设的**规范 value**（大小写、label 都归一）
    fn canonical(&self, text: &str) -> Option<String> {
        let kind = &self.kind;
        let choices: &[SettingChoice] = match kind {
            SettingKind::Enum(c) => c,
            SettingKind::Int { presets, .. } => presets,
            SettingKind::Bool => return None,
        };
        choices
            .iter()
            .find(|c| c.value.eq_ignore_ascii_case(text) || c.label.eq_ignore_ascii_case(text))
            .map(|c| c.value.to_string())
    }
}

/// 一个值在候选表里的**显示名**（对不上时回落成值本身：用户可能直接写了个非预设数字）
fn label_of(v: &Value, choices: &[SettingChoice]) -> String {
    let text = match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    choices
        .iter()
        .find(|c| c.value.eq_ignore_ascii_case(&text) || c.label.eq_ignore_ascii_case(&text))
        .map(|c| c.label.to_string())
        .unwrap_or(text)
}

/// 解析一个整数：容忍 `32_000` / `32,000`（用户从文档里抄的写法）
fn parse_int(s: &str) -> Option<i64> {
    let t = s.trim().replace(['_', ',', ' '], "");
    if t.is_empty() {
        return None;
    }
    t.parse::<i64>().ok()
}

fn label_list(choices: &[SettingChoice]) -> String {
    choices
        .iter()
        .map(|c| c.value)
        .collect::<Vec<_>>()
        .join(" / ")
}

/// 全部键名（错误信息里的「可用」清单）
pub(crate) fn keys_text() -> String {
    SETTINGS
        .iter()
        .map(|d| d.key)
        .collect::<Vec<_>>()
        .join(" / ")
}

/// 按键名查找（大小写不敏感）—— 用户可能敲 `contextwindowtokens`
pub(crate) fn setting_by_key(key: &str) -> Option<&'static SettingDef> {
    let k = key.trim();
    if k.is_empty() {
        return None;
    }
    SETTINGS.iter().find(|d| d.key.eq_ignore_ascii_case(k))
}

/// `/settings` 的清单（顺序输出模式直接打印；TUI 用同一份定义画面板）
///
/// 入参是**配置快照**（`rt.settings`）而不是运行时：这个函数只做排版，能直接单测。
pub(crate) fn settings_text(settings: &Map<String, Value>) -> String {
    let w = SETTINGS.iter().map(|d| d.key.len()).max().unwrap_or(0);
    let mut out = String::from("设置（app_settings，与桌面端同一份）:\n");
    for d in SETTINGS {
        out.push_str(&format!(
            "  {key:<w$}  {row}\n      {desc}（{note}）\n",
            key = d.key,
            row = d.row_text(settings.get(d.key)),
            desc = d.desc,
            note = d.scope.note(),
            w = w
        ));
    }
    out.push_str("写入: /settings <键> <值>（或 `virlen-cli config set <键> <值>`）\n");
    out.push_str("      TUI 里不带参数会弹出设置面板（↑↓ 选 · Enter 改 · Esc 关闭）");
    out
}

// ==================== 写入 ====================

/// 写入一项设置（`key` 是用户敲的键名）并**就地应用**到当前运行时。
///
/// 返回可直接展示的中文句子（含生效时机）；`Err` 同样是可直接展示的句子
/// （未知键 → 列出可用键；值不合法 → 列出取值域）。
pub(crate) async fn apply_setting(
    rt: &mut SessionRuntime,
    key: &str,
    value: &str,
) -> Result<String, String> {
    let def = setting_by_key(key)
        .ok_or_else(|| format!("未知设置项: {}（可用: {}）", key.trim(), keys_text()))?;
    let v = def.parse(value)?;
    save_setting(rt, def, v).await
}

/// 同上，但值已经是定型好的 JSON（TUI 面板里选中即用，不再走文本解析）
pub(crate) async fn save_setting(
    rt: &mut SessionRuntime,
    def: &SettingDef,
    value: Value,
) -> Result<String, String> {
    let mut entries = Map::new();
    entries.insert(def.key.to_string(), value.clone());
    rt.db
        .settings
        .upsert(entries)
        .await
        .map_err(|e| format!("写入配置失败: {}", e))?;
    // 内存快照必须同步：`/status`、压缩闸、状态行百分比都读 `rt.settings`，
    // 只写库会让**这次会话**里的一切还按旧值算（用户会以为没生效）。
    rt.settings.insert(def.key.to_string(), value.clone());
    apply_in_memory(rt, def, &value);
    Ok(format!(
        "✔ 已写入 {} = {}（app_settings.{}，{}）",
        def.label,
        def.display(Some(&value)),
        def.key,
        def.scope.note()
    ))
}

/// 让「已经装配好的运行时」立刻看到新值。
///
/// `resources` 是装配期拍下的快照（每回合 `send_options` 从它取 `security` / `max_*`），
/// 所以改设置必须同步过来 —— 否则 `sandboxMode` / `maxTokens` 要等 `/new` 才变，
/// 用户看到「已写入」却毫无变化（最坏的情况：以为沙盒关了，实际上还开着）。
fn apply_in_memory(rt: &mut SessionRuntime, def: &SettingDef, value: &Value) {
    match def.key {
        "sandboxMode" => {
            if let Some(s) = value.as_str() {
                rt.resources.security.sandbox_mode = s.to_string();
            }
        }
        "maxToolRounds" => {
            if let Some(n) = value.as_i64() {
                rt.resources.max_tool_rounds = n;
            }
        }
        "maxIterations" => {
            if let Some(n) = value.as_i64() {
                rt.resources.max_iterations = n;
            }
        }
        "maxTokens" => {
            if let Some(n) = value.as_i64() {
                rt.resources.max_tokens = n;
            }
        }
        // 其余三项不需要动 resources：
        // - `contextWindowTokens` / `contextCompressMode` / `modelRequestRetryCount` /
        //   `memoryNormalTopK`：消费方每回合**现读** `rt.settings`（上面已同步）；
        // - `allowEnvPrompt`：系统提示词在会话创建时拍下 → 新建会话生效（回显里写明了）。
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 表的自洽约束：键唯一、默认值合法、面板候选里**一定**包含默认值
    ///
    /// 最后一条最要紧：默认值不在候选里，面板打开时就没有任何一行是高亮的（用户会以为
    /// 「当前是别的值」），而且「改回默认」这条路就断了。
    #[test]
    fn every_setting_is_self_consistent() {
        let mut seen = std::collections::HashSet::new();
        for d in SETTINGS {
            assert!(seen.insert(d.key), "键重复: {}", d.key);
            let text = d.default_text();
            let parsed = d
                .parse(&text)
                .unwrap_or_else(|e| panic!("{} 的默认值不合法: {e}", d.key));
            assert_eq!(parsed, d.default_value(), "{} 的默认值口径不一致", d.key);
            let in_choices = d.choices().iter().any(|(v, _)| v == &text);
            assert!(in_choices, "{} 的默认值不在面板候选里", d.key);
            // 区间外的值必须被拒（不能让用户写进一个运行期会被忽略的值）
            if let SettingKind::Int { min, .. } = d.kind {
                assert!(d.parse(&(min - 1).to_string()).is_err(), "{} 未校验下界", d.key);
            }
            // 面板候选不能有重复值（否则高亮会跳到第一条）
            let mut values = std::collections::HashSet::new();
            for (v, _) in d.choices() {
                assert!(values.insert(v.clone()), "{} 的候选重复: {v}", d.key);
            }
            assert!(!d.label.is_empty() && !d.desc.is_empty());
            assert!(d.key.is_ascii(), "键名必须 ASCII: {}", d.key);
        }
    }

    #[test]
    fn lookup_is_case_insensitive_and_ignores_space() {
        assert_eq!(
            setting_by_key("contextwindowtokens").map(|d| d.key),
            Some("contextWindowTokens")
        );
        assert_eq!(setting_by_key("  sandboxMode  ").map(|d| d.key), Some("sandboxMode"));
        assert!(setting_by_key("").is_none());
        assert!(setting_by_key("nope").is_none());
        // 错误信息要给出可用键（用户照着改）
        assert!(keys_text().contains("sandboxMode"));
    }

    /// 展示：键缺失标「默认」；脏值 / 越界退回默认；显式写了就不标默认
    #[test]
    fn display_falls_back_to_the_default_only_when_needed() {
        let w = setting_by_key("contextWindowTokens").unwrap();
        assert_eq!(w.display(None), "200k", "没写过 → 默认值");
        assert!(w.row_text(None).ends_with("（默认）"));
        assert_eq!(w.display(Some(&Value::from(128_000))), "128k");
        assert!(!w.row_text(Some(&Value::from(128_000))).contains("默认"));
        // 越界 / 类型不对 → 按默认算（否则状态行会按不存在的档位算百分比）
        assert_eq!(w.display(Some(&Value::from(0))), "200k");
        assert_eq!(w.display(Some(&Value::String("x".into()))), "200k");
        // 非预设的合法值：原样显示（用户可能是从命令行写进去的）
        assert_eq!(w.display(Some(&Value::from(123_456))), "123456");

        let b = setting_by_key("allowEnvPrompt").unwrap();
        assert_eq!(b.display(None), "开");
        assert_eq!(b.display(Some(&Value::Bool(false))), "关");
    }

    /// 取值解析：布尔的各种写法、枚举的 value / label、整数带单位
    #[test]
    fn parse_accepts_the_forms_users_actually_type() {
        let b = setting_by_key("allowEnvPrompt").unwrap();
        for t in ["on", "TRUE", "1", "开"] {
            assert_eq!(b.parse(t).unwrap(), Value::Bool(true), "{t}");
        }
        for t in ["off", "FALSE", "0", "关"] {
            assert_eq!(b.parse(t).unwrap(), Value::Bool(false), "{t}");
        }
        assert!(b.parse("maybe").is_err());

        let s = setting_by_key("sandboxMode").unwrap();
        assert_eq!(s.parse("OFF").unwrap(), Value::String("off".into()));
        // label 也认（面板里显示的是 `on 写隔离`）
        assert_eq!(s.parse("on 写隔离").unwrap(), Value::String("on".into()));
        let e = s.parse("nope").unwrap_err();
        assert!(e.contains("on / readonly / off"), "要给出取值域: {e}");

        let w = setting_by_key("contextWindowTokens").unwrap();
        assert_eq!(w.parse("128k").unwrap(), Value::from(128_000));
        assert_eq!(w.parse("200_000").unwrap(), Value::from(200_000));
        assert!(w.parse("9999999").unwrap_err().contains("1024..=1000000"));
        assert!(w.parse("abc").unwrap_err().contains("整数"));
    }

    #[test]
    fn scope_notes_are_distinct() {
        assert_eq!(SettingScope::Now.note(), "立即生效");
        assert_eq!(SettingScope::NewSession.note(), "新建会话生效");
        // `allowEnvPrompt` 是唯一「新建会话才生效」的项（系统提示词在创建时拍下）
        let late: Vec<&str> = SETTINGS
            .iter()
            .filter(|d| d.scope == SettingScope::NewSession)
            .map(|d| d.key)
            .collect();
        assert_eq!(late, vec!["allowEnvPrompt"]);
    }
    /// 清单文本：每个键、每个当前值、以及「怎么写」都要在里面
    #[test]
    fn settings_text_lists_keys_values_and_how_to_write() {
        let mut settings = Map::new();
        settings.insert("sandboxMode".to_string(), Value::String("off".into()));
        let text = settings_text(&settings);
        for d in SETTINGS {
            assert!(text.contains(d.key), "清单缺少 {}", d.key);
        }
        // 显式写过的项显示成它的 label，没写过的项标「默认」
        assert!(text.contains("off 裸跑"), "{text}");
        assert!(!text.contains("on 写隔离（默认）"), "已写入的不该标默认: {text}");
        assert!(text.contains("200k（默认）"), "没写过的要标默认: {text}");
        assert!(text.contains("/settings <键> <值>"), "{text}");
    }
}
