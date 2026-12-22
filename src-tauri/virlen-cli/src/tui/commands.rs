//! 斜杠命令 —— 只做解析（纯函数，可单测），执行在 `mod.rs`（那里才拿得到会话与引擎：`/new` 要重算
//! 工作目录与安全策略、`/status` 要读会话运行时，都需异步与库访问）。
//!
//! 另一半是**补全**（`/` 之后弹出候选浮层）：候选表 + 触发判定 + 过滤也全是纯函数，
//! 状态机（`state`）只负责「高亮哪一个 / 要不要收起来」，视图只负责画。

use virlen_core::agent::compress::CompressMode;

/// `/export` 的格式（定义在 `session_rt::manage`，这里转出：`Slash` 的参数类型要用它）
pub(crate) use crate::session_rt::ExportFormat;

/// 已识别的斜杠命令
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Slash {
    Help,
    /// 退出（与 Ctrl+C / Ctrl+D 同一条退出路径）
    Exit,
    /// 会话 / 模型 / 工作目录 / 用量 / 已知缺口
    Status,
    /// 新建一条会话（旧会话留在库里，桌面端可继续）
    New,
    /// 浏览 / 切换会话（`/sessions [<id>]`）
    Sessions(SessionArg),
    /// 压缩上下文（`/compress [ai|raw]`）
    Compress(CompressArg),
    /// 查看 / 切换当前会话的模型（`/model [<id>]`）
    Model(ModelArg),
    /// 查看 / 切换 Agent（`/agent [<id>]`）—— 角色段 / 工具白名单 / 技能
    Agent(AgentArg),
    /// 工作目录（`/cd [<目录>]`、`/cd -n <目录>`）
    Cd(WorkspaceArg),
    /// 推理强度（`/effort [<档位>]`）—— 与输入块元信息行里点「强度」同一份数据
    Effort(EffortArg),
    /// 思考区显示开关（`/think on|off`）—— 纯界面开关，不落库、不碰推理强度
    Thinking(ThinkArg),
    /// 会话内搜索（`/find [<关键字>]`）
    Find(String),
    /// 用量账本（`/usage [all]`）—— 只读 `usage_ledger`，与桌面端「用量统计」同一份
    Usage(UsageArg),
    /// 设置（`/settings` 面板 / `/settings <键> <值>` 直写）—— 与桌面端同一份 `app_settings`
    Settings(SettingsArg),
    /// 配色主题（`/theme` 列表 / `/theme <名称>` 切换）—— 产品 PI；主题表见 `theme.rs`
    Theme(ThemeArg),
    /// 复制到剪贴板（`/copy [last|id|all]`，走 OSC52，不依赖任何剪贴板库）
    Copy(CopyArg),
    /// 排队项（`/queue`）：回合中排队的那几句能看到、能删（产品 PG）
    Queue,
    /// 重发上一条用户消息（`/retry`，产品 PH）
    Retry,
    /// 把上一条用户消息取回输入框（`/edit`，产品 PH；`Ctrl+E` 同义）
    Edit,
    /// 提示音开关（`/bell on|off`，产品 PJ；不落库，跨进程默认开）
    Bell(BellArg),
    /// 会话改名（`/rename <新标题>`，产品 PK；写库，桌面端同步可见）
    Rename(String),
    /// 导出当前会话（`/export [md|json] [路径]`，产品 PK）
    Export(ExportArg),
    /// 删除当前会话（`/delete`；两段式确认，真正的删除在 `app` 侧）
    Delete(DeleteArg),
    /// 未识别的命令：**不能**当普通消息发给模型（用户以为自己敲的是命令）
    Unknown(String),
}

/// 命令「归谁处理」（contract-v3，见 `docs/cli-tui-tech-plan.md` §4.3）
///
/// 为什么要有这一层：同一条命令在 TUI 与 `--no-tui` 里各写一遍行为，就是「两边不一致」的根源
/// （`/status` 的字段、`/usage` 的时间窗都曾各写一份）。分类是纯函数，加命令时 [`Slash::route`]
/// 的 `match` 没有通配分支 —— 编译器会逼着作者当场归类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SlashRoute {
    /// 纯文本报告：文本由 `tui::report` 生成**一份**，TUI 折成一条消息行、plain 直接打印
    Report,
    /// 界面自己的事（开面板 / 进搜索态 / 回填输入框 / 写剪贴板）：状态机本地处理，plain 给可读替代
    Ui,
    /// 交给异步侧（引擎 / 库）：产生 `Action`。需要读库拿候选的 `/model` `/sessions` `/settings`
    /// 也归这里 —— 状态机单靠按键流拿不到候选，它们的「本地化」止步于「app 把候选事件推回来」。
    Act,
}

impl Slash {
    /// 这条命令归谁处理 —— 无通配分支（加变体不归类就编译失败）
    pub(crate) fn route(&self) -> SlashRoute {
        match self {
            // 纯文本：两种模式的内容必须一致
            Self::Help | Self::Status | Self::Usage(_) | Self::Unknown(_) => SlashRoute::Report,
            // 界面自己的事（不需要异步侧配合）
            Self::Thinking(_) | Self::Find(_) | Self::Copy(_) | Self::Queue | Self::Retry | Self::Edit
            | Self::Bell(_) | Self::Delete(_) => SlashRoute::Ui,
            // 子变体先于「通体」分枝：`/compress` 不带参数 = 开面板，`/effort` 不带参数 = 同
            Self::Compress(CompressArg::Ask) => SlashRoute::Ui,
            Self::Effort(EffortArg::List) => SlashRoute::Ui,
            // `/theme` 不带参数 = 开主题面板（列清单也是面板）；带参数要真的换主题 → 交 `app`
            Self::Theme(ThemeArg::List) => SlashRoute::Ui,
            // 其余：跑引擎 / 改会话 / 读库拿候选
            Self::Compress(_) | Self::Effort(_) | Self::Model(_) | Self::Agent(_) | Self::Sessions(_)
            | Self::Cd(_) | Self::Settings(_) | Self::New | Self::Exit | Self::Theme(_)
            | Self::Rename(_) | Self::Export(_) => SlashRoute::Act,
        }
    }

    /// 命令名（不带 `/`）——“本模式不支持 /xxx”这类回显靠它，不靠 `Debug`
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Help => "help",
            Self::Exit => "exit",
            Self::Status => "status",
            Self::New => "new",
            Self::Sessions(_) => "sessions",
            Self::Compress(_) => "compress",
            Self::Model(_) => "model",
            Self::Agent(_) => "agent",
            Self::Cd(_) => "cd",
            Self::Effort(_) => "effort",
            Self::Thinking(_) => "think",
            Self::Find(_) => "find",
            Self::Usage(_) => "usage",
            Self::Settings(_) => "settings",
            Self::Theme(_) => "theme",
            Self::Copy(_) => "copy",
            Self::Queue => "queue",
            Self::Retry => "retry",
            Self::Edit => "edit",
            Self::Bell(_) => "bell",
            Self::Rename(_) => "rename",
            Self::Export(_) => "export",
            Self::Delete(_) => "delete",
            Self::Unknown(_) => "?",
        }
    }
}

/// `/model` 的参数
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ModelArg {
    /// 不带参数 → 列出当前模型与可选模型（`session_rt::models_text`）
    List,
    /// 指定模型 id → 切换（校验与落库在 `session_rt::switch_model`，这里只解析）
    Set(String),
}

/// `/agent` 的参数
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AgentArg {
    /// 不带参数：TUI 弹面板；顺序输出模式打印清单
    Pick,
    /// 指定 Agent id → 直接切（角色 / 工具白名单 / 技能跟着换，见 `session_rt::agents`）
    Set(String),
}

/// `/cd` 的参数
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WorkspaceArg {
    /// 不带参数：回显当前工作目录（以及 `/cd -n` 待生效的那个）
    Show,
    /// 切换**当前会话**的工作目录（写回会话，桌面端也看到）
    Set(String),
    /// 只给**下一条新建会话**用（当前会话不动；空串 = 少了参数）
    NextSession(String),
}

/// `/effort` 的参数
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EffortArg {
    /// 不带参数：TUI 弹强度面板；顺序输出模式打印当前值与可选档位
    List,
    /// 指定档位（必须是 Provider 声明的档位；校验在 `session_rt::set_effort`）
    Set(String),
    /// `default` / `auto`：清掉会话覆盖，跟随 Provider 默认
    Default,
}

/// `/think` 的参数（与 `/effort` 的别名共用这个命令名，见 [`parse_slash`]）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThinkArg {
    /// `on`：显示思考区（默认）
    Show,
    /// `off`：整屏不画思考行（内容仍留着，切回即显）
    Hide,
}

/// `/bell` 的参数（产品 PJ）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BellArg {
    /// 不带参数：只回显当前状态（不猜用户想开还是想关）
    Show,
    On,
    Off,
}

/// `/export` 的参数（产品 PK）
///
/// 格式与路径都可省：`/export` = markdown + 默认文件名，`/export json` = 换格式，
/// `/export md out/记录.md` = 指定路径；只给一个不是格式名的词就把它当路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ExportArg {
    Default,
    Format(ExportFormat),
    Path { format: ExportFormat, path: String },
}

/// `/delete` 的参数（产品 PK）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeleteArg {
    /// 不带参数：先提示风险并「上膛」（5s 内再输一次即真删）
    Ask,
    /// `confirm`：直接删（用户把确认串完整输了一遍）
    Confirm,
}

/// `/sessions` 的参数
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SessionArg {
    /// 不带参数：TUI 弹出选择面板、顺序输出模式打印最近一页清单
    Pick,
    /// 指定会话 id：直接切过去（id 可从清单里复制，与 `chat --session` 同一个值）
    Switch(String),
}

/// `/usage` 的统计范围
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum UsageArg {
    /// 不带参数：只看**当前会话**（最常问的是「这一轮花了多少」）
    Session,
    /// `all`：全部会话（按天分桶，看总体趋势）
    All,
    /// 认不出的参数：不静默退回默认范围（用户以为自己看的是全部，实际只有一条会话）
    Invalid(String),
}

/// `/settings` 的参数
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SettingsArg {
    /// 不带参数：TUI 弹设置面板；顺序输出模式打印清单
    List,
    /// `/settings <键> <值>`：直接写入（键与值都由 `session_rt::settings` 统一校验）
    Set { key: String, value: String },
    /// 只给了键：不能静默当成「列清单」（用户以为自己改了）
    MissingValue(String),
}

/// `/theme` 的参数（产品 PI）
#[derive(Debug, Clone, PartialEq, Eq)]
#[derive(Default)]
pub(crate) enum ThemeArg {
    /// 不带参数：TUI 弹主题面板；顺序输出模式打印清单
    #[default]
    List,
    /// 指定主题名（大小写不敏感；不认识的名字由 `app` 报错并列出候选）
    Set(String),
}

/// `/copy` 复制的对象
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CopyArg {
    /// 不带参数：最后一条助手回复正文（最常复制的东西）
    Last,
    /// 当前会话 id（要拿去续连 / 贴给别人）
    Id,
    /// 本进程看到的整段对话（含工具行摘要）
    All,
}

impl CopyArg {
    /// 复制成功的回显里那句「复制了什么」
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Last => "最后一条回复",
            Self::Id => "会话 id",
            Self::All => "本次对话全文",
        }
    }
}

/// `/compress` 的参数
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CompressArg {
    /// 不带参数 → 弹出选择面板（用户显式选三种方式之一）
    Ask,
    /// 直接指定方式
    Mode(CompressMode),
    /// 认不出的方式名
    Invalid(String),
}

// ==================== 补全（`/` 浮层） ====================

/// 一条斜杠命令的补全候选
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Completion {
    /// 命令名（不含前导 `/`）
    pub(crate) name: &'static str,
    /// 别名：只参与匹配、不展示（敲 `/q` 也能补全出 `/exit`）
    pub(crate) aliases: &'static [&'static str],
    /// 一句话说明（浮层右侧的暗色文本）
    pub(crate) desc: &'static str,
}

/// 候选表 —— **声明顺序即展示顺序**（字母序：不带查询词时用户是扫菜单，不是看源码顺序）
///
/// ⚠️ 说明文本里不要出现 `·` / `…` 这类**歧义宽度**字符（见 `view/mod.rs` 约定 #3：浮层行里的
/// 歧义宽度字符会让整行右移 1 列）。
pub(crate) const COMPLETIONS: &[Completion] = &[
    Completion {
        name: "agent",
        aliases: &["agents"],
        desc: "切换 Agent（角色 / 工具白名单 / 技能）",
    },
    Completion {
        name: "bell",
        aliases: &[],
        desc: "提示音开关（回合结束 / 需要授权时）",
    },
    Completion {
        name: "cd",
        aliases: &["workspace", "ws"],
        desc: "切换工作目录（-n = 只给新建会话）",
    },
    Completion {
        name: "compress",
        aliases: &["compact"],
        desc: "压缩上下文（ai 摘要 / raw / prune）",
    },
    Completion {
        name: "copy",
        aliases: &["cp"],
        desc: "复制：最后回复 / 会话id / 全文",
    },
    Completion {
        name: "delete",
        aliases: &["rm"],
        desc: "删除当前会话（两段式确认）",
    },
    Completion {
        name: "edit",
        aliases: &[],
        desc: "把上一条消息取回输入框（Ctrl+E）",
    },
    Completion {
        name: "exit",
        aliases: &["quit", "q"],
        desc: "退出会话",
    },
    Completion {
        name: "export",
        aliases: &["save"],
        desc: "导出当前会话（md / json）",
    },
    Completion {
        name: "help",
        aliases: &["h", "?"],
        desc: "显示命令帮助",
    },
    Completion {
        name: "effort",
        aliases: &["reasoning", "think"],
        desc: "查看 / 切换推理强度（模型思考档位）",
    },
    Completion {
        name: "find",
        aliases: &["search"],
        desc: "会话内搜索关键字（Ctrl+F）",
    },
    Completion {
        name: "model",
        aliases: &[],
        desc: "查看 / 切换当前会话的模型",
    },
    Completion {
        name: "new",
        aliases: &[],
        desc: "新建会话（当前会话留在库里）",
    },
    Completion {
        name: "queue",
        aliases: &["queued"],
        desc: "查看 / 取消排队中的输入",
    },
    Completion {
        name: "rename",
        aliases: &["title"],
        desc: "重命名当前会话",
    },
    Completion {
        name: "retry",
        aliases: &["again"],
        desc: "重发上一条消息",
    },
    Completion {
        name: "sessions",
        aliases: &["session", "resume"],
        desc: "切换到其他会话（最近使用）",
    },
    Completion {
        name: "settings",
        aliases: &["setting"],
        desc: "查看 / 修改与桌面端共享的配置",
    },
    Completion {
        name: "status",
        aliases: &["s"],
        desc: "会话 / 模型 / 工作目录 / 上下文占用",
    },
    Completion {
        name: "theme",
        aliases: &["color", "colors"],
        desc: "切换配色主题（dark / light / mono）",
    },
    Completion {
        name: "think",
        aliases: &[],
        desc: "显示 / 隐藏思考区（on|off；Ctrl+T）",
    },
    Completion {
        name: "usage",
        aliases: &["cost"],
        desc: "用量账本（本会话 / 全部会话）",
    },
];

/// 斜杠命令的触发位置 → (`/` 的**字符**下标, `/` 与光标之间的查询词)。
///
/// 语义对齐 opencode（`packages/tui/src/prompt/display.ts::slashTriggerIndex`）：
/// * 从光标往前找最近的 `/`；
/// * 它必须是**行首或空白之后** —— `E:/code/a` 里的 `/` 是路径，不该弹命令菜单；
/// * 它到光标之间**不能有空白**（`/compress ai` 已经在写参数了，浮层该收起来），
///   也不能有第二个 `/`。
///
/// 返回 `None` = 没触发（普通提问里出现 `/` 是常事：路径、除法、网址）。
pub(crate) fn slash_trigger(input: &str, cursor: usize) -> Option<(usize, &str)> {
    trigger(input, cursor, '/')
}

/// 文件引用的触发位置（`@`）—— 与 `/` 同一套规则（行首或空白之后、中间不能有空白）。
///
/// `@` 多一条例外：查询词里**允许** `/`（用户在写路径：`@src-tauri/virlen`）。
pub(crate) fn mention_trigger(input: &str, cursor: usize) -> Option<(usize, &str)> {
    trigger(input, cursor, '@')
}

/// 两种触发器的公共实现：`mark` 是行首或空白之后的那个指示符
fn trigger(input: &str, cursor: usize, mark: char) -> Option<(usize, &str)> {
    let chars: Vec<char> = input.chars().collect();
    let cur = cursor.min(chars.len());
    let mut i = cur;
    while i > 0 {
        i -= 1;
        let ch = chars[i];
        if ch == mark {
            if i > 0 && !chars[i - 1].is_whitespace() {
                continue;
            }
            let start = char_byte(input, i);
            let end = char_byte(input, cur);
            let query = input.get(start + 1..end).unwrap_or("");
            if query.chars().any(char::is_whitespace) {
                return None;
            }
            // 命令名里不能再出现 `/`（那是参数了）；文件路径里当然可以
            if mark == '/' && query.contains('/') {
                return None;
            }
            return Some((i, query));
        }
        if ch.is_whitespace() {
            return None;
        }
    }
    None
}

/// 字符下标 → 字节下标（越界返回 `len`）
fn char_byte(s: &str, char_idx: usize) -> usize {
    s.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(s.len())
}

/// 按查询词过滤 + 排序候选（前缀 > 别名前缀 > 子串 > 子序列）；空查询 = 全表
pub(crate) fn complete(query: &str) -> Vec<&'static Completion> {
    let q = query.to_ascii_lowercase();
    let mut scored: Vec<(u8, usize, &'static Completion)> = COMPLETIONS
        .iter()
        .enumerate()
        .filter_map(|(i, c)| rank(c, &q).map(|r| (r, i, c)))
        .collect();
    // 同分保持声明顺序（`sort_by_key` 已稳定，这里再多带一个下标兜底）
    scored.sort_by_key(|(r, i, _)| (*r, *i));
    scored.into_iter().map(|(_, _, c)| c).collect()
}

/// 单个候选的匹配档位（`None` = 不匹配）
fn rank(c: &Completion, q: &str) -> Option<u8> {
    if q.is_empty() {
        return Some(0);
    }
    if c.name.starts_with(q) {
        return Some(0);
    }
    if c.aliases.iter().any(|a| a.starts_with(q)) {
        return Some(1);
    }
    if c.name.contains(q) || c.aliases.iter().any(|a| a.contains(q)) {
        return Some(2);
    }
    // 子序列也算：`/cmp` → `compress`（只当兜底，不抢前缀的位）
    if subsequence(c.name, q) {
        return Some(3);
    }
    None
}

/// `q` 的字符是否**按顺序**出现在 `s` 里
fn subsequence(s: &str, q: &str) -> bool {
    let mut it = s.chars();
    q.chars().all(|want| it.any(|c| c == want))
}

/// 输入是否**恰好**是一条已知命令（`/help` / `/q`）—— 决定回车是「补全」还是「执行」。
///
/// 没有这条判定，用户敲完整命令再回车就会变成「把 `/help ` 补全到输入框里」，永远发不出去。
pub(crate) fn is_exact_command(name: &str) -> bool {
    COMPLETIONS.iter().any(|c| {
        c.name.eq_ignore_ascii_case(name) || c.aliases.iter().any(|a| a.eq_ignore_ascii_case(name))
    })
}

// ==================== 文件补全（`@` 浮层） ====================

/// 文件候选最多给几条（再多也看不过来；浮层本身也只画得下七行）
pub(crate) const FILE_MATCH_MAX: usize = 8;

/// 按查询词过滤工程文件（`files` 是相对工作目录、以 `/` 分隔的路径，由 `app` 启动时扫好下发）。
///
/// 分档（与命令补全同一套思路，但匹配的是**文件名**优先）：
/// 0. 文件名前缀（`@app` → `.../app.rs`）—— 敲的通常是文件名；
/// 1. 文件名子串；
/// 2. 路径子串（`@virlen-cli/tui`）；
/// 3. 文件名子序列（`@apts` → `app.ts`）—— 只当兜底。
///
/// 同档内**短路径优先**：用户敲 `@app` 时更可能是 `src/app.rs` 而不是 `a/b/c/d/app.rs`。
pub(crate) fn match_files<'a>(files: &'a [String], query: &str) -> Vec<&'a String> {
    let q = query.trim().replace('\\', "/").to_ascii_lowercase();
    let mut scored: Vec<(u8, usize, &'a String)> = files
        .iter()
        .filter_map(|p| {
            let lower = p.to_ascii_lowercase();
            let name = lower.rsplit('/').next().unwrap_or(&lower);
            // 空查询与「文件名前缀」同档（都是最值得先看到的几条）
            let rank = if q.is_empty() || name.starts_with(&q) {
                0
            } else if name.contains(&q) {
                1
            } else if lower.contains(&q) {
                2
            } else if subsequence(name, &q) {
                3
            } else {
                return None;
            };
            Some((rank, p.chars().count(), p))
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(b.2)));
    scored
        .into_iter()
        .take(FILE_MATCH_MAX)
        .map(|(_, _, p)| p)
        .collect()
}

/// 斜杠后面那一段是不是**命令名**（字母 / 数字 / `-` / `_` / `?`）
///
/// ⚠️ 带 `/` `\` `.` `:` 的一律当正文：`/etc/hosts 是什么` / `/a/b.rs 解释一下` 是用户想**问**的
/// 内容，不是想执行的命令。以前一律按命令处理 —— 于是这类提问被回一句「未知命令」吞掉，用户
/// 根本问不出去。单独的 `/` 仍算命令（提示用法比把一句 `/` 发给模型好）。
fn is_command_name(name: &str) -> bool {
    name.is_empty()
        || name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '?'))
}

/// 解析一行输入；不是斜杠命令返回 `None`（= 普通提问）
pub(crate) fn parse_slash(input: &str) -> Option<Slash> {
    let t = input.trim();
    let rest = t.strip_prefix('/')?;
    // `/ help`（斜杠后有空格）也按命令处理；空命令名按未知处理
    // `split_whitespace` 已经跳过首尾空白，不必再 `trim()`
    let mut words = rest.split_whitespace();
    let name = words.next().unwrap_or("");
    // 不像命令名的（路径 / 文件 / URL）是正文，交给模型
    if !is_command_name(name) {
        return None;
    }
    let arg = words.next().unwrap_or("");
    Some(match name.to_ascii_lowercase().as_str() {
        "help" | "h" | "?" => Slash::Help,
        "exit" | "quit" | "q" => Slash::Exit,
        "status" | "s" => Slash::Status,
        "new" => Slash::New,
        // `/sessions`（清单 / 面板）/ `/sessions <id>`（直接切）
        "sessions" | "session" | "resume" => Slash::Sessions(parse_session_arg(arg)),
        // `/compress`（弹面板）/ `/compress ai|raw|prune`（直接指定）
        "compress" | "compact" => Slash::Compress(parse_compress_arg(arg)),
        // `/model`（TUI 弹面板 / 顺序模式列清单）/ `/model <id>`（切换）
        "model" => Slash::Model(parse_model_arg(arg)),
        // Agent：`/agent`（面板 / 清单）/ `/agent <id>`（直接切）
        "agent" | "agents" => Slash::Agent(parse_agent_arg(arg)),
        // 工作目录：`/cd <目录>`（改当前会话）/ `/cd -n <目录>`（只管下一条新建会话）
        "cd" | "workspace" | "ws" => Slash::Cd(parse_workspace_arg(rest)),
        // 推理强度：`/effort`（面板）/ `/effort high`（直接设）/ `/effort default`（跟随 Provider）
        // `/think on|off` 是**思考区显示开关**（产品 PE）—— 与推理强度共用一个命令名：
        // 以前 `/think high` 就是设强度，现在只有 `on|off` 才被当成显示开关，其余仍归强度
        // （两个意思都是「思考」，用户不会为此去背两个命令）。
        "effort" | "reasoning" => Slash::Effort(parse_effort_arg(arg)),
        "think" | "thinking" => match parse_think_arg(arg) {
            Some(t) => Slash::Thinking(t),
            None => Slash::Effort(parse_effort_arg(arg)),
        },
        // 会话内搜索：`/find`（打开搜索行）/ `/find <关键字>`（直接跳第一处命中）
        "find" | "search" => Slash::Find(rest.split_whitespace().skip(1).collect::<Vec<_>>().join(" ")),
        // 用量账本：`/usage`（本会话）/ `/usage all`（全部会话）
        "usage" | "cost" => Slash::Usage(parse_usage_arg(arg)),
        // 设置：`/settings`（面板 / 清单）/ `/settings <键> <值>`（直写）
        "settings" | "setting" => Slash::Settings(parse_settings_arg(arg, &words.collect::<Vec<_>>())),
        // 配色主题：`/theme`（面板 / 清单）/ `/theme <名称>`（直接切）
        "theme" | "color" | "colors" => Slash::Theme(parse_theme_arg(arg)),
        // 复制到剪贴板：`/copy`（最后回复）/ `/copy id` / `/copy all`
        "copy" | "cp" => Slash::Copy(parse_copy_arg(arg)),
        // 排队项（产品 PG）：回合中排队的那几句能看到、能删
        "queue" | "queued" => Slash::Queue,
        // 消息级操作（产品 PH）：重发上一条 / 取回上一条改完再发
        "retry" | "again" => Slash::Retry,
        "edit" => Slash::Edit,
        // 提示音开关（产品 PJ）：回合结束 / 需要授权时要不要响
        "bell" => Slash::Bell(parse_bell_arg(arg)),
        // 会话管理（产品 PK）：改名 / 导出 / 删除（标题与路径允许带空格）
        "rename" | "title" => Slash::Rename(
            rest.split_whitespace().skip(1).collect::<Vec<_>>().join(" "),
        ),
        "export" | "save" => {
            let words: Vec<&str> = rest.split_whitespace().skip(1).collect();
            Slash::Export(parse_export_arg(&words))
        }
        "delete" | "rm" => Slash::Delete(parse_delete_arg(arg)),
        other => Slash::Unknown(other.to_string()),
    })
}

/// 解析 `/sessions` 的第二个词：空 = 清单 / 面板（不猜一个会话去切）
fn parse_session_arg(arg: &str) -> SessionArg {
    let t = arg.trim();
    if t.is_empty() {
        SessionArg::Pick
    } else {
        SessionArg::Switch(t.to_string())
    }
}

/// 解析 `/compress` 的第二个词
///
/// ⚠️ 认不出的方式名不能静默退化成默认方式：压缩会改写上下文，用户以为压的是 A、实际压的是 B 不可接受 ——
/// 必须回显「你的输入没被采纳」。
fn parse_compress_arg(arg: &str) -> CompressArg {
    if arg.is_empty() {
        return CompressArg::Ask;
    }
    match CompressMode::parse(arg) {
        Some(m) => CompressArg::Mode(m),
        None => CompressArg::Invalid(arg.to_string()),
    }
}

/// 解析 `/agent` 的第二个词：空 = 弹面板（TUI）/ 列清单
fn parse_agent_arg(arg: &str) -> AgentArg {
    let t = arg.trim();
    if t.is_empty() {
        AgentArg::Pick
    } else {
        AgentArg::Set(t.to_string())
    }
}

/// 解析 `/cd` 的参数（`rest` = 命令名之后的整串：目录可能带空格，所以按剩余词重新拼）
///
/// `-n` / `--new` 是开关，只能放在最前面：`/cd -n ../other`。
fn parse_workspace_arg(rest: &str) -> WorkspaceArg {
    let words: Vec<&str> = rest.split_whitespace().skip(1).collect();
    let Some(first) = words.first().copied() else {
        return WorkspaceArg::Show;
    };
    if matches!(first, "-n" | "--new") {
        return WorkspaceArg::NextSession(words[1..].join(" "));
    }
    WorkspaceArg::Set(words.join(" "))
}

/// 解析 `/model` 的第二个词：空 = 弹面板（TUI）/ 列清单（顺序输出模式）
fn parse_model_arg(arg: &str) -> ModelArg {
    let t = arg.trim();
    if t.is_empty() {
        ModelArg::List
    } else {
        ModelArg::Set(t.to_string())
    }
}

/// 解析 `/think` 的第二个词：`on|off|true|false|1|0` = 显示开关；其余（`high` / `default`）= 推理强度
fn parse_think_arg(arg: &str) -> Option<ThinkArg> {
    match arg.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "1" | "show" => Some(ThinkArg::Show),
        "off" | "false" | "0" | "hide" => Some(ThinkArg::Hide),
        _ => None,
    }
}

/// 解析 `/bell` 的第二个词：空 = 只回显；`on|off` = 开 / 关
///
/// 认不出的词**不猜**：带错参数就当「只回显」会把「我想关掉」变成「没关掉」，
/// 用户下次还得再试一次（回显里会写清当前状态）。
fn parse_bell_arg(arg: &str) -> BellArg {
    match arg.trim().to_ascii_lowercase().as_str() {
        "on" | "true" | "1" => BellArg::On,
        "off" | "false" | "0" => BellArg::Off,
        _ => BellArg::Show,
    }
}

/// 解析 `/export` 的参数（词表：命令名已由调用方剥掉）
///
/// 第一个词是已知格式名才算格式；否则整串当**路径**（用户可能直接 `/export 我的对话.md`）。
fn parse_export_arg(words: &[&str]) -> ExportArg {
    let Some(first) = words.first().copied() else {
        return ExportArg::Default;
    };
    match ExportFormat::parse(first) {
        Some(format) => {
            let path = words[1..].join(" ");
            if path.trim().is_empty() {
                ExportArg::Format(format)
            } else {
                ExportArg::Path { format, path }
            }
        }
        None => ExportArg::Path {
            format: ExportFormat::Markdown,
            path: words.join(" "),
        },
    }
}

/// 解析 `/delete` 的第二个词：只有 `confirm` 算确认（其余一律当「上膛」请求）
fn parse_delete_arg(arg: &str) -> DeleteArg {
    if arg.trim().eq_ignore_ascii_case("confirm") {
        DeleteArg::Confirm
    } else {
        DeleteArg::Ask
    }
}

/// 解析 `/effort` 的第二个词：空 = 面板；`default` / `auto` = 清掉覆盖；其余当成档位名
///
/// 档位名**不在这里校验**：合法档位是「当前 Provider 声明了哪些」，只有拿着运行时才知道。
fn parse_effort_arg(arg: &str) -> EffortArg {
    match arg.trim().to_ascii_lowercase().as_str() {
        "" => EffortArg::List,
        "default" | "auto" | "跟随" => EffortArg::Default,
        other => EffortArg::Set(other.to_string()),
    }
}

/// 解析 `/usage` 的第二个词：空 = 本会话；`all` = 全部会话
///
/// 认不出的词**不静默退回默认范围**：「按本会话」与「全部会话」差得远，猜错会让用户拿错数。
fn parse_usage_arg(arg: &str) -> UsageArg {
    match arg.trim().to_ascii_lowercase().as_str() {
        "" | "session" | "s" => UsageArg::Session,
        "all" | "a" | "global" => UsageArg::All,
        other => UsageArg::Invalid(other.to_string()),
    }
}

/// 解析 `/copy` 的第二个词：空 / `last` = 最后一条回复；`id` = 会话 id；`all` = 全文
///
/// 认不出的词退化成「最后一条回复」：复制**不改变任何状态**，回显里会写清复制了什么。
fn parse_copy_arg(arg: &str) -> CopyArg {
    match arg.trim().to_ascii_lowercase().as_str() {
        "id" => CopyArg::Id,
        "all" | "a" => CopyArg::All,
        _ => CopyArg::Last,
    }
}

/// 解析 `/theme` 的第二个词：空 / `list` = 面板（或清单）；其余 = 主题名（合法性只能由 `theme.rs` 判）
///
/// `list` 也算「列清单」：用户手边的习惯写法（与 `/model` `/sessions` 不带参数等价），
/// 而主题名里带 `list` 的概率为零。
fn parse_theme_arg(arg: &str) -> ThemeArg {
    let t = arg.trim();
    if t.is_empty() || matches!(t.to_ascii_lowercase().as_str(), "list" | "ls") {
        ThemeArg::List
    } else {
        ThemeArg::Set(t.to_string())
    }
}

/// 解析 `/settings`：空 = 清单 / 面板；只给键 = 用法错误；键 + 值 = 直接写
///
/// 值允许带空格（合并回去）：`/settings sandboxMode on 写隔离` 里的 `on 写隔离` 是**面板上的显示名**，
/// `session_rt::settings::SettingDef::parse` 也认它 —— 否则用户从面板里抄过来的字反而写不进去。
fn parse_settings_arg(key: &str, rest: &[&str]) -> SettingsArg {
    let key = key.trim();
    if key.is_empty() {
        return SettingsArg::List;
    }
    if rest.is_empty() {
        return SettingsArg::MissingValue(key.to_string());
    }
    SettingsArg::Set {
        key: key.to_string(),
        value: rest.join(" "),
    }
}

/// 帮助浮层（`F1`）的一行键位 —— 与产品方案 §4「键位总表」同源
///
/// ⚠️ 键名列一律 ASCII：`↑↓←→` 是**歧义宽度**字符（CJK 字体下终端按 2 列推进、ratatui 按 1 列），
/// 在需要对齐的列里会把整行推歪（见 `view/mod.rs` 约定 #3）。
pub(crate) struct KeyHint {
    /// 分组名（连续的同一分组 = 一段；`view/help.rs` 按声明顺序画分组头）
    pub(crate) section: &'static str,
    /// 键位（左列，ASCII）
    pub(crate) keys: &'static str,
    /// 一句话说明
    pub(crate) desc: &'static str,
}

/// 帮助浮层的内容（`F1`）—— 四组：对话 / 输入 / 面板 / 鼠标
pub(crate) const KEY_HINTS: &[KeyHint] = &[
    KeyHint {
        section: "对话",
        keys: "Enter",
        desc: "提交（回合中 = 排队，结束后自动发）",
    },
    KeyHint {
        section: "对话",
        keys: "Shift+Enter",
        desc: "换行（输入框是多行的；粘贴多行同一条路）",
    },
    KeyHint {
        section: "对话",
        keys: "Esc Esc",
        desc: "取消当前回合（5s 内按两次）",
    },
    KeyHint {
        section: "对话",
        keys: "Ctrl+O",
        desc: "展开 / 折叠最近一个工具块（点摘要行也可）",
    },
    KeyHint {
        section: "对话",
        keys: "Ctrl+T",
        desc: "显示 / 隐藏思考区（/think on|off）",
    },
    KeyHint {
        section: "对话",
        keys: "Ctrl+F",
        desc: "会话内搜索（/find）",
    },
    KeyHint {
        section: "对话",
        keys: "Ctrl+E",
        desc: "取回上一条消息改完再发（/edit）",
    },
    KeyHint {
        section: "对话",
        keys: "F1",
        desc: "打开 / 关闭本帮助浮层",
    },
    KeyHint {
        section: "对话",
        keys: "PgUp / PgDn",
        desc: "翻消息区；清到顶继续往上 = 加载更早的历史",
    },
    KeyHint {
        section: "输入",
        keys: "Up / Down",
        desc: "翻输入历史（跨进程保留）",
    },
    KeyHint {
        section: "输入",
        keys: "Ctrl+Z",
        desc: "撤销（Ctrl+Shift+Z = 重做）",
    },
    KeyHint {
        section: "输入",
        keys: "Ctrl+Y",
        desc: "粘回刚删掉的那段（Ctrl+K / Ctrl+U）",
    },
    KeyHint {
        section: "输入",
        keys: "Ctrl+Left/Right",
        desc: "按词移动光标",
    },
    KeyHint {
        section: "输入",
        keys: "Ctrl+Backspace",
        desc: "按词删除（Ctrl+Delete = 往后删）",
    },
    KeyHint {
        section: "输入",
        keys: "Ctrl+K / Ctrl+U",
        desc: "删到行尾 / 行首",
    },
    KeyHint {
        section: "输入",
        keys: "Ctrl+Home/End",
        desc: "跳到文档首 / 尾",
    },
    KeyHint {
        section: "输入",
        keys: "Tab",
        desc: "采纳补全（`/` 命令 / `@` 文件）",
    },
    KeyHint {
        section: "输入",
        keys: "Ctrl+C",
        desc: "有选区 = 复制；有草稿 = 清空；空闲 = 退出",
    },
    KeyHint {
        section: "输入",
        keys: "Ctrl+D",
        desc: "退出",
    },
    KeyHint {
        section: "面板",
        keys: "Up / Down",
        desc: "在候选之间移动（跳过折叠的组）",
    },
    KeyHint {
        section: "面板",
        keys: "Left / Right",
        desc: "模型面板：折叠 / 展开当前分组",
    },
    KeyHint {
        section: "面板",
        keys: "Enter",
        desc: "确认高亮项（/queue = 取回输入框）",
    },
    KeyHint {
        section: "面板",
        keys: "Esc / Ctrl+C",
        desc: "关闭面板（设置第二级 = 退回清单）",
    },
    KeyHint {
        section: "鼠标",
        keys: "拖动消息区",
        desc: "选中一段，松开即复制到剪贴板（OSC52）",
    },
    KeyHint {
        section: "鼠标",
        keys: "点工具摘要行",
        desc: "展开 / 折叠该块",
    },
    KeyHint {
        section: "鼠标",
        keys: "点 footer 队列 N",
        desc: "打开排队项面板",
    },
    KeyHint {
        section: "鼠标",
        keys: "点侧边栏标题",
        desc: "切到那条会话（底部 + = 新建会话）",
    },
    KeyHint {
        section: "鼠标",
        keys: "Shift + 拖动",
        desc: "用终端自己的选区（程序占着鼠标时）",
    },
];

/// `/help` 的文本（也在 `chat --help` 里给出提示用）
pub(crate) fn help_text() -> String {
    "\
可用命令:
  /help            显示本帮助
  /status          显示会话 / 模型 / 工作目录 / 上下文占用 / 用量，以及与桌面端的已知能力差异
  /new             新建会话（当前会话留在库里，可在桌面端继续）
  /sessions [会话id]  列出最近的会话并切换（不带参数则弹出选择面板）
  /model [模型id]  查看 / 切换当前会话的模型（TUI 里不带参数弹出模型面板：全部 Provider 分组）
                   面板顶部可直接输入筛选；点分组头（或 ←/→）折叠 / 展开；跨供应商切换会连连接一起换
  /agent [agentid] 查看 / 切换当前会话的 Agent（TUI 里不带参数弹出面板：角色段 / 工具白名单 / 技能一起换）
                   工具白名单为空的 Agent = 不给任何工具；换 Agent 不动模型与温度
  /cd [目录]       查看 / 切换当前会话的工作目录（写回会话；安全策略 / 系统提示词 / 文件索引跟着重建）
                   /cd -n <目录> = 只给下一条新建会话用（当前会话不动）
  /effort [档位]   查看 / 切换推理强度（TUI 里也可直接点输入块元信息行的「强度」）
  /think on|off    显示 / 隐藏思考区（纯界面开关，不落库；`/think high` 仍等于切换推理强度）
  /find [关键字]   会话内搜索（不区分大小写；↑↓ / Enter 在上一条 / 下一条之间跳，Esc 退出）
  /compress [ai|raw|prune]  压缩上下文（不带参数则弹出模式选择面板）
  /usage [all]     用量账本（默认只看本会话；带 all = 全部会话最近 14 天按天）
  /copy [last|id|all]  复制到系统剪贴板（最后回复 / 会话id / 本次对话全文）
  /retry           重发上一条用户消息（不清空现有对话）
  /edit            把上一条用户消息取回输入框（同 Ctrl+E；旧消息保留并标「已编辑」）
  /queue           查看 / 取消回合中排队的那几句（也可点 footer 的「队列 N」）
  /bell on|off     提示音开关（回合结束 / 需要授权时）；不带参数只回显当前状态
  /rename <标题>   重命名当前会话（写库；桌面端同步可见）
  /export [md|json] [路径]  导出当前会话（默认 markdown，文件名带会话 id 与时间）
  /delete          删除当前会话（两段式：先提示，再输 /delete confirm 才真删）
  /settings [键 值]  查看 / 修改与桌面端共享的配置（不带参数在 TUI 里弹出设置面板）
  /theme [名称]    配色主题：不带参数（或 `/theme list`）弹出主题面板（内置 dark / light / mono + 外置 palette）
  /exit            退出（同 Ctrl+C / Ctrl+D）

设置（`/settings`；键名 = 桌面端 `SettingsStore` 的同名字段，写的是同一份 app_settings）:
  不带参数            TUI 弹出设置面板（↑↓ 选 · Enter 改 · Esc 关闭），每项都显示当前值与默认值
  /settings <键> <值>  直接写入（值不合法会报错并列出取值域，绝不静默写歪）
  可改项: contextWindowTokens（上下文窗口）· contextThresholdPercent（上下文阈值）·
          contextCompressMode（默认压缩方式）·
          sandboxMode（沙盒模式）· maxToolRounds · maxIterations · maxTokens ·
          modelRequestRetryCount · memoryNormalTopK · allowEnvPrompt
  生效时机: 除 allowEnvPrompt（系统提示词在会话创建时拍下 → 新建会话生效）外都是**立即生效**
  ⚠️ 改完写的是桌面端那份配置：桌面端下次读设置时也会看到这些值（反之亦然）

上下文与压缩:
  状态行里的百分比 = 当前上下文占用 / 上下文窗口（100% 对应多少，在桌面端设置里修改；口径与桌面端 token 环一致）
  ai  = AI 摘要：一次模型调用，把历史总结成很短的一段（最省 token，但慢、要花钱）
  raw = 正文压缩：本地渲染，毫秒级零消耗；正文一字不删，只丢思考过程；工具调用与返回压成每工具一行摘要（`名称(ok|error), 要点`）
  prune = 工具剪枝：本地渲染，毫秒级零消耗；把工具调用与返回压成每工具一行摘要（`名称(ok|error), 要点`），保留用户消息、思考与正文
  占用 < 40% 时不做（与桌面端同一条闸）——上下文充裕时压缩只会白花钱

按键:
  Enter            提交输入（补全浮层开着且命令没敲全时 = 采纳高亮项）
                   上一个回合还没结束时 = **排队**（回合结束后自动发下一条）
  Shift+Enter      换行（输入框是多行的；粘贴多行文本也走同一条路）
  Tab              采纳补全浮层里高亮的项（命令或文件）
  Esc              关闭补全浮层 / 取消当前回合；有交互提示时 = 拒绝 / 取消；有选区时 = 取消选区
  ↑ / ↓            浏览输入历史（跨进程保留；补全浮层开着时 = 在候选里移动）
                   滚轮  = 翻消息区（一格 3 行；指针在侧边栏上则翻会话清单，一格 2 条）
                   PgUp / PgDn  = 翻消息区（一整页）
                   滑到最顶上继续往上 = 加载更早的历史（顶部会有一行提示）
                   翻上去之后 = 回到底部靠鼠标点输入块**上方**那一行右边的「跳转到底部」（Esc 不管这个）
  Ctrl+C           回合进行中 = 取消；有选区 = **复制选区**；输入框有字 = 清空输入；都没了 = 退出
  Ctrl+D           退出
  Ctrl+O           展开 / 折叠最近一个工具块（点那行摘要也可；展开后 `edit_file` 显示 diff）
  Ctrl+T           显示 / 隐藏思考区（同 `/think on|off`；点 `▸ 思考（N 字）` 那一行只展单块）
  Ctrl+F           会话内搜索（同 `/find`）
  Ctrl+E           把上一条用户消息取回输入框（同 `/edit`：改完回车 = 重发，旧消息保留并标「已编辑」）
  F1               键位帮助浮层（按 Esc / F1 / Enter 关闭；同一条表也在下面的「按键」一节）
  /retry           重发上一条用户消息（回合进行中会被拒：先等它跑完）

鼠标:
  在消息区拖动       选中一段并高亮；**松开即复制到系统剪贴板**（与 /copy 同一条 OSC52 通道）
                     复制的是屏幕上看到的样子（markdown 已精简、已折行），不是你输的原文
                     Esc 取消选区；有选区时 Ctrl+C 也是复制；下一次按键 / 滚轮都会让选区失效
  ⚠️ 鼠标被程序占着（滚轮 / 点击 / 选区都要它），终端自己的拖选不生效；
     真要用终端原生选区请按住 Shift 拖（Windows Terminal / conhost 都支持）

输入框里的两种补全（浮层都在输入框上方）:
  `/`  命令补全（下文）；`@`  文件补全（插相对路径，模型会自己去读）

选择面板（`/compress` / `/sessions` / `/model` / `/effort` / `/settings` / `/queue` / `/theme` 弹出）:
  ↑ / ↓            在选项之间移动（分组面板里跳过折叠的组）
  ← / →            分组面板（模型）：收起 / 展开当前分组；其余面板里等同 ↑ / ↓
  直接敲字符        仅模型面板：顶部搜索框（可删；搜索时忽略折叠）
  Enter            确认当前高亮项（压缩 / 切换会话 / 切换模型 / 强度 / 修改设置）
  Esc / Ctrl+C     取消（什么也不做）；设置面板里 = 关闭，第二级里 = 退回清单
  也可直接用鼠标：点候选行 = 选中并确认；点分组头 = 折叠 / 展开

侧边栏（终端宽度 ≥ 89 列时左侧常驻）:
  直接点会话标题     切换到那条会话（与 `/sessions <id>` 同一条链）
  滚轮               会话比可见行多时翻清单（一格 2 条；指针在侧边栏上才滚它）
  标题行右侧         显示 `起点-终点/总数`，例如 `3-12/24`
  + 新建会话         等同 `/new`
  窄终端自动隐藏（主区优先）

授权面板（命令需要授权时弹出）:
  ← / →（或 ↑ / ↓）  在「拒绝」与「允许」之间移动，**默认「拒绝」**
  Enter            确认当前选项（不移动就回车 = 拒绝）
  Esc / Ctrl+C     等同「拒绝」

  ⚠️ 面板开着时普通字符（含 y / n）一律不参与授权 ——
     避免「正在打字时误触回车 = 直接放行」这类误操作。

命令补全（在输入框里敲 `/` 就弹出，浮层在输入框上方）:
  直接敲               按前缀 / 别名 / 子序列过滤（`/cmp` 也能找到 `/compress`）
  ↑ / ↓                在候选里移动
  Tab（或 Enter）      采纳高亮项 —— 补成 `/命令 `，接着敲参数
  Esc                  关掉浮层（输入框内容不动）

文件补全（在输入框里敲 `@` 就弹出；插的是相对工作目录的路径）:
  直接敲               按路径 / 文件名模糊过滤（`@tui` 能命中 `src-tauri/virlen-cli/src/tui/app.rs`）
  Tab（或 Enter）      采纳高亮项 —— 补成 `@路径 `（不自动发问，你可以继续写要求）
  ⚠️ 只索引工作目录下的文本文件（跳过 .git / node_modules / target 等目录，最多 2 万个）
"
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_known_commands() {
        assert_eq!(parse_slash("/help"), Some(Slash::Help));
        assert_eq!(parse_slash("  /HELP "), Some(Slash::Help));
        assert_eq!(parse_slash("/h"), Some(Slash::Help));
        assert_eq!(parse_slash("/?"), Some(Slash::Help));
        assert_eq!(parse_slash("/exit"), Some(Slash::Exit));
        assert_eq!(parse_slash("/quit"), Some(Slash::Exit));
        assert_eq!(parse_slash("/status"), Some(Slash::Status));
        assert_eq!(parse_slash("/new"), Some(Slash::New));
        assert_eq!(
            parse_slash("/sessions"),
            Some(Slash::Sessions(SessionArg::Pick))
        );
        assert_eq!(
            parse_slash("/session"),
            Some(Slash::Sessions(SessionArg::Pick))
        );
        assert_eq!(
            parse_slash("/resume"),
            Some(Slash::Sessions(SessionArg::Pick))
        );
        // 斜杠后有空格 / 带参数
        assert_eq!(parse_slash("/ status"), Some(Slash::Status));
        assert_eq!(parse_slash("/new 随便写点"), Some(Slash::New));
    }

    #[test]
    fn non_slash_input_is_a_prompt() {
        assert_eq!(parse_slash(""), None);
        assert_eq!(parse_slash("你好"), None);
        assert_eq!(parse_slash("帮我看看 E:/a/b 目录"), None);
    }

    #[test]
    fn parses_compress_with_and_without_mode() {
        // 不带参数 → 面板（让用户显式选）；带参数 → 直接指定
        assert_eq!(
            parse_slash("/compress"),
            Some(Slash::Compress(CompressArg::Ask))
        );
        assert_eq!(
            parse_slash("/compress ai"),
            Some(Slash::Compress(CompressArg::Mode(CompressMode::Ai)))
        );
        assert_eq!(
            parse_slash("/compress RAW"),
            Some(Slash::Compress(CompressArg::Mode(CompressMode::Raw)))
        );
        assert_eq!(
            parse_slash("/compress   raw  "),
            Some(Slash::Compress(CompressArg::Mode(CompressMode::Raw)))
        );
        // 认不出的方式名**绝不**静默退化成默认
        assert_eq!(
            parse_slash("/compress 全文"),
            Some(Slash::Compress(CompressArg::Invalid("全文".into())))
        );
    }

    /// 用户以为自己敲的是命令 —— 必须给出可读反馈，绝不能当提问发给模型
    #[test]
    fn unknown_slash_is_reported_not_sent() {
        assert_eq!(parse_slash("/nope"), Some(Slash::Unknown("nope".into())));
        assert_eq!(parse_slash("/"), Some(Slash::Unknown(String::new())));
    }

    /// 以 `/` 开头的**正文**不是命令：路径 / 文件 / URL 都要能问出去（以前被当未知命令吞掉）
    #[test]
    fn path_like_input_is_a_prompt_not_a_command() {
        assert_eq!(parse_slash("/etc/hosts 是什么意思"), None);
        assert_eq!(parse_slash("/a/b.rs 解释一下"), None);
        assert_eq!(parse_slash("/\\server\\share 有权限吗"), None);
        assert_eq!(parse_slash("/v1.2 的日志"), None);
        assert_eq!(parse_slash("/C:/logs/app.log 报什么错"), None);
        // 字母数字的命令名照旧（拼错的命令仍然要报错，而不是发给模型）
        assert_eq!(parse_slash("/hlep"), Some(Slash::Unknown("hlep".into())));
    }

    #[test]
    fn help_lists_every_command() {
        let h = help_text();
        for c in [
            "/help",
            "/status",
            "/new",
            "/sessions",
            "/compress",
            "/exit",
            "/model",
            "/usage",
            "/copy",
            "/settings",
            "/find",
            "/think",
            "/queue",
            "/retry",
            "/edit",
            "/theme",
            "/agent",
            "/cd",
        ] {
            assert!(h.contains(c), "帮助里缺少 {c}");
        }
        // 面板键位与三种模式都必须写在帮助里（用户不看源码也知道怎么用）
        for s in ["AI 摘要", "正文压缩", "工具剪枝", "Enter", "Esc", "切换会话"] {
            assert!(h.contains(s), "帮助里缺少 {s}");
        }
        // 本轮新增行为的说明不能漏（否则用户以为 Ctrl+C 只会退出 / 以为忙时输入被丢了）
        for s in ["清空输入", "排队", "@", "剪贴板"] {
            assert!(h.contains(s), "帮助里缺少 {s}");
        }
        // `/settings`：可改项的键名、生效时机、与桌面端同一份 —— 三件事都得写
        for s in ["contextWindowTokens", "sandboxMode", "立即生效", "新建会话生效", "app_settings"] {
            assert!(h.contains(s), "帮助里缺少 {s}");
        }
    }

    /// `/agent` / `/cd`：不带参数 = 面板 / 回显；带参数 = 直接切（目录可带空格；`-n` 只给新建会话）
    #[test]
    fn parses_agent_and_workspace_commands() {
        assert_eq!(parse_slash("/agent"), Some(Slash::Agent(AgentArg::Pick)));
        assert_eq!(
            parse_slash("/agent a1"),
            Some(Slash::Agent(AgentArg::Set("a1".into())))
        );
        // 别名（用户会随手敲复数）
        assert_eq!(
            parse_slash("/agents __default__"),
            Some(Slash::Agent(AgentArg::Set("__default__".into())))
        );

        assert_eq!(parse_slash("/cd"), Some(Slash::Cd(WorkspaceArg::Show)));
        assert_eq!(
            parse_slash("/cd .."),
            Some(Slash::Cd(WorkspaceArg::Set("..".into())))
        );
        // 目录可带空格（整串都是路径）
        assert_eq!(
            parse_slash("/cd D:/my code/app"),
            Some(Slash::Cd(WorkspaceArg::Set("D:/my code/app".into())))
        );
        assert_eq!(
            parse_slash("/cd -n ../other"),
            Some(Slash::Cd(WorkspaceArg::NextSession("../other".into())))
        );
        assert_eq!(
            parse_slash("/workspace README"),
            Some(Slash::Cd(WorkspaceArg::Set("README".into()))),
            "别名与主名同一路径（合法性由 app 验）"
        );
    }

    /// `/sessions`：不带参数 = 清单 / 面板；带参数 = 直接切（空 id 不得静默退化成「面板」之外的东西）
    #[test]
    fn parses_sessions_command() {
        assert_eq!(
            parse_slash("/sessions"),
            Some(Slash::Sessions(SessionArg::Pick))
        );
        assert_eq!(
            parse_slash("/sessions   "),
            Some(Slash::Sessions(SessionArg::Pick))
        );
        assert_eq!(
            parse_slash("/sessions 1f2e3d4c"),
            Some(Slash::Sessions(SessionArg::Switch("1f2e3d4c".into())))
        );
        // 命令名大小写不敏感，参数（会话 id）原样保留
        assert_eq!(
            parse_slash("/SESSIONS 1F2E"),
            Some(Slash::Sessions(SessionArg::Switch("1F2E".into())))
        );
    }

    /// `/model`：不带参数 = 列清单；带参数 = 切换（空值绝不静默退化成别的模型）
    #[test]
    fn parses_model_command() {
        assert_eq!(parse_slash("/model"), Some(Slash::Model(ModelArg::List)));
        assert_eq!(parse_slash("/model   "), Some(Slash::Model(ModelArg::List)));
        assert_eq!(
            parse_slash("/model deepseek-v4"),
            Some(Slash::Model(ModelArg::Set("deepseek-v4".into())))
        );
        // 大小写按命令名归一（命令名不敏感，参数原样保留）
        assert_eq!(
            parse_slash("/MODEL GPT-4o"),
            Some(Slash::Model(ModelArg::Set("GPT-4o".into())))
        );
    }

    /// `/effort`：不带参数 = 面板；`default` = 消掉会话覆盖；其余当档位名
    ///
    /// 档位**不在这里校验**（合法值是「当前 Provider 声明了哪些」，只有拿着运行时才知），
    /// 但命令名本身不区分大小写、参数一律小写归一 —— `HIGH` 与 `high` 是同一档。
    #[test]
    fn parses_effort_command() {
        assert_eq!(parse_slash("/effort"), Some(Slash::Effort(EffortArg::List)));
        assert_eq!(
            parse_slash("/effort   "),
            Some(Slash::Effort(EffortArg::List))
        );
        assert_eq!(
            parse_slash("/effort high"),
            Some(Slash::Effort(EffortArg::Set("high".into())))
        );
        assert_eq!(
            parse_slash("/EFFORT HIGH"),
            Some(Slash::Effort(EffortArg::Set("high".into())))
        );
        assert_eq!(
            parse_slash("/effort default"),
            Some(Slash::Effort(EffortArg::Default))
        );
        // 别名（`/think` / `/reasoning`）与模型命令不撞
        assert_eq!(
            parse_slash("/think low"),
            Some(Slash::Effort(EffortArg::Set("low".into())))
        );
        // `/think on|off` 是**思考区显示开关**（产品 PE），不是推理强度
        assert_eq!(parse_slash("/think on"), Some(Slash::Thinking(ThinkArg::Show)));
        assert_eq!(parse_slash("/think OFF"), Some(Slash::Thinking(ThinkArg::Hide)));
        assert_eq!(parse_slash("/thinking 0"), Some(Slash::Thinking(ThinkArg::Hide)));
    }

    /// `/find`：不带参数 = 打开搜索行；带参数（可含空格）= 直接搜那一串
    #[test]
    fn parses_find_command() {
        assert_eq!(parse_slash("/find"), Some(Slash::Find(String::new())));
        assert_eq!(parse_slash("/find kw"), Some(Slash::Find("kw".into())));
        assert_eq!(
            parse_slash("/FIND  代码 审查 "),
            Some(Slash::Find("代码 审查".into()))
        );
        assert_eq!(parse_slash("/search kw"), Some(Slash::Find("kw".into())));
    }

    /// `/usage`：不带参数 = 本会话；`all` = 全部；认不出的词不静默退回默认范围
    #[test]
    fn parses_usage_command() {
        assert_eq!(parse_slash("/usage"), Some(Slash::Usage(UsageArg::Session)));
        assert_eq!(
            parse_slash("/usage   "),
            Some(Slash::Usage(UsageArg::Session))
        );
        assert_eq!(parse_slash("/usage all"), Some(Slash::Usage(UsageArg::All)));
        assert_eq!(parse_slash("/cost ALL"), Some(Slash::Usage(UsageArg::All)));
        assert_eq!(
            parse_slash("/usage 全部"),
            Some(Slash::Usage(UsageArg::Invalid("全部".into())))
        );
    }

    /// `/settings`：空 = 清单 / 面板；只给键 = 用法错误；键 + 值（含带空格的显示名）= 直写
    #[test]
    fn parses_settings_command() {
        assert_eq!(parse_slash("/settings"), Some(Slash::Settings(SettingsArg::List)));
        assert_eq!(
            parse_slash("/settings   "),
            Some(Slash::Settings(SettingsArg::List))
        );
        assert_eq!(
            parse_slash("/settings sandboxMode off"),
            Some(Slash::Settings(SettingsArg::Set {
                key: "sandboxMode".into(),
                value: "off".into()
            }))
        );
        // 值里的空格要保留（面板上显示的是 `on 写隔离`，用户可能原样抄过来）
        assert_eq!(
            parse_slash("/settings  sandboxMode  on 写隔离 "),
            Some(Slash::Settings(SettingsArg::Set {
                key: "sandboxMode".into(),
                value: "on 写隔离".into()
            }))
        );
        // 只给键：不能静默当成「列清单」（用户以为自己改了）
        assert_eq!(
            parse_slash("/settings sandboxMode"),
            Some(Slash::Settings(SettingsArg::MissingValue("sandboxMode".into())))
        );
    }

    /// `/copy`：空 / last / id / all；认不出的退化成「最后回复」（复制不改状态，但回显会写清）
    #[test]
    fn parses_copy_command() {
        assert_eq!(parse_slash("/copy"), Some(Slash::Copy(CopyArg::Last)));
        assert_eq!(parse_slash("/copy last"), Some(Slash::Copy(CopyArg::Last)));
        assert_eq!(parse_slash("/copy ID"), Some(Slash::Copy(CopyArg::Id)));
        assert_eq!(parse_slash("/copy all"), Some(Slash::Copy(CopyArg::All)));
        assert_eq!(parse_slash("/cp a"), Some(Slash::Copy(CopyArg::All)));
        assert_eq!(parse_slash("/copy xyz"), Some(Slash::Copy(CopyArg::Last)));
        // 回显文案不能弄反（「复制了会话 id」跟「复制了全文」是两回事）
        assert_eq!(CopyArg::Id.label(), "会话 id");
    }

    // ==================== 补全 ====================

    fn names(items: &[&'static Completion]) -> Vec<String> {
        items.iter().map(|c| c.name.to_string()).collect()
    }

    /// 行首的 `/` 就是命令触发器；路径里的 `/` 不是
    #[test]
    fn slash_trigger_only_at_a_word_start() {
        assert_eq!(slash_trigger("/", 1), Some((0, "")));
        assert_eq!(slash_trigger("/hel", 4), Some((0, "hel")));
        assert_eq!(slash_trigger("  /st", 5), Some((2, "st")));
        // 路径 / 除法 / 网址：`/` 前面不是空白 → 不是命令
        assert_eq!(slash_trigger("E:/code/a", 9), None);
        assert_eq!(slash_trigger("1/2", 3), None);
        assert_eq!(slash_trigger("https://a.b", 11), None);
        // 没有 `/`，或光标在 `/` 前面
        assert_eq!(slash_trigger("hello", 5), None);
        assert_eq!(slash_trigger("/help", 0), None);
    }

    /// 参数阶段（`/compress ai`）浮层必须收起来：那已经不是命令名了
    #[test]
    fn slash_trigger_stops_at_arguments() {
        assert_eq!(slash_trigger("/compress ", 10), None);
        assert_eq!(slash_trigger("/compress ai", 12), None);
        // 多行输入里逐行看：第二行的 `/` 也是行首
        assert_eq!(slash_trigger("你好\n/ne", 6), Some((3, "ne")));
    }

    /// 空查询 = 全表（菜单）；过滤按前缀 → 别名 → 子串 → 子序列
    #[test]
    fn completion_filters_by_prefix_alias_and_fuzzy() {
        assert_eq!(
            names(&complete("")),
            vec![
                "agent",
                "bell",
                "cd",
                "compress",
                "copy",
                "delete",
                "edit",
                "exit",
                "export",
                "help",
                "effort",
                "find",
                "model",
                "new",
                "queue",
                "rename",
                "retry",
                "sessions",
                "settings",
                "status",
                "theme",
                "think",
                "usage"
            ]
        );
        assert_eq!(names(&complete("he")), vec!["help", "theme"], "`theme` 里含 `he`（子串档）");
        // 别名也能命中（`q` 是 `/exit` 的别名）；但 `/queue` 的名字前缀更优先
        assert_eq!(names(&complete("q")), vec!["queue", "exit"]);
        // 子串：`pact` 只在 `compact` 里
        assert_eq!(names(&complete("pact")), vec!["compress"]);
        // 子序列：`cmp` → compress（当兜底，不抢前缀的位）
        assert_eq!(names(&complete("cmp")), vec!["compress"]);
        // 匹配不上就没有候选（浮层不显示，回车当普通输入）
        assert!(complete("zzz").is_empty());
        // 大小写不敏感（用户敲的是 `/HELP`）
        assert_eq!(names(&complete("HELP")), vec!["help"]);
    }

    /// 前缀命中排在子序列命中前面（`/s` 先 `sessions` / `settings` / `status` 再 `compress`）
    #[test]
    fn prefix_matches_come_first() {
        let got = names(&complete("s"));
        // 三条都是前缀命中（按声明顺序排在前面）；`compress` / `usage` 只是子序列兜底
        assert_eq!(
            &got[..3],
            &["sessions", "settings", "status"],
            "{got:?}"
        );
        assert!(got.contains(&"compress".to_string()), "{got:?}");
    }

    /// 回车只在「命令没敲全」时用于补全；敲全了就是要执行
    #[test]
    fn exact_command_is_detected() {
        for n in ["help", "HELP", "q", "compact", "status", "s"] {
            assert!(is_exact_command(n), "{n} 应该算完整命令");
        }
        for n in ["", "he", "help ", "nope"] {
            assert!(!is_exact_command(n), "{n} 不该算完整命令");
        }
    }

    /// 候选表自身的约束：命令名 ASCII、说明里没有歧义宽度字符（浮层行会被推歪 1 列）
    #[test]
    fn completion_descriptions_are_safe_for_terminal_width() {
        use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
        for c in COMPLETIONS {
            assert!(
                c.name.is_ascii() && !c.name.is_empty(),
                "命令名必须是 ASCII: {}",
                c.name
            );
            let amb = c
                .desc
                .chars()
                .filter(|ch| UnicodeWidthChar::width_cjk(*ch) != UnicodeWidthChar::width(*ch))
                .count();
            assert_eq!(amb, 0, "{} 的说明里有 {amb} 个歧义宽度字符", c.name);
            // 说明别长到把浮层撑满整屏（会挤掉命令名）
            assert!(
                UnicodeWidthStr::width(c.desc) <= 40,
                "{} 的说明太长",
                c.name
            );
        }
    }

    // ==================== 文件补全（`@`） ====================

    fn files() -> Vec<String> {
        vec![
            "src-tauri/virlen-cli/src/tui/app.rs".to_string(),
            "src-tauri/virlen-cli/src/tui/view/appearance.rs".to_string(),
            "src-tauri/virlen-cli/src/main.rs".to_string(),
            "docs/agents/07-pitfalls-cli.md".to_string(),
            "package.json".to_string(),
        ]
    }

    /// `@` 也是「行首或空白之后」才算引用；邮箱 / 装饰符不算
    #[test]
    fn mention_trigger_only_at_a_word_start() {
        assert_eq!(mention_trigger("@", 1), Some((0, "")));
        assert_eq!(mention_trigger("看看 @app", 6), Some((3, "ap")));
        assert_eq!(mention_trigger("@src-tauri/tu", 13), Some((0, "src-tauri/tu")));
        // 前面不是空白 → 不是引用（邮件地址 / 装饰符）
        assert_eq!(mention_trigger("a@b.com", 7), None);
        // 光标前已经有空白 → 引用已结束（那是正文了）
        assert_eq!(mention_trigger("@app 然后", 7), None);
        // 没有 `@`
        assert_eq!(mention_trigger("hello", 5), None);
    }

    /// 文件名前缀 > 文件名子串 > 路径子串 > 子序列；同档短路径优先
    #[test]
    fn file_matching_prefers_the_file_name() {
        let files = files();
        let got: Vec<&str> = match_files(&files, "app")
            .into_iter()
            .map(String::as_str)
            .collect();
        // 两个都是文件名前缀命中（app.rs / appearance.rs），短的在前
        assert_eq!(
            got,
            vec![
                "src-tauri/virlen-cli/src/tui/app.rs",
                "src-tauri/virlen-cli/src/tui/view/appearance.rs",
            ]
        );
        // 带目录的查询走「路径子串」
        let got = match_files(&files, "view/appearance");
        assert_eq!(got[0], "src-tauri/virlen-cli/src/tui/view/appearance.rs");
        // 大小写 / 反斜杠都不影响（Windows 用户会敲反斜杠）
        let got = match_files(&files, "src-tauri\\VIRLEN-CLI\\src\\tui\\app");
        assert_eq!(got[0], "src-tauri/virlen-cli/src/tui/app.rs", "{got:?}");
        // 匹配不上就没有候选
        assert!(match_files(&files, "zzzz").is_empty());
        // 空查询 = 给前几条（短的优先）
        let got = match_files(&files, "");
        assert_eq!(got.len(), files.len().min(FILE_MATCH_MAX));
        assert_eq!(*got[0], "package.json", "短路径先出场");
    }

    // ==================== 命令三分类（contract-v3） ====================

    /// 每个变体各一份样本（新增变体后不补样本 → `route()` 的 `match` 先报编译错，
    /// 而漏填这一表 → `every_variant_is_sampled` 报红）
    fn samples() -> Vec<Slash> {
        vec![
            Slash::Help,
            Slash::Exit,
            Slash::Status,
            Slash::New,
            Slash::Sessions(SessionArg::Pick),
            Slash::Sessions(SessionArg::Switch("id".into())),
            Slash::Compress(CompressArg::Ask),
            Slash::Compress(CompressArg::Invalid("x".into())),
            Slash::Compress(CompressArg::Mode(CompressMode::Ai)),
            Slash::Model(ModelArg::List),
            Slash::Model(ModelArg::Set("m".into())),
            Slash::Agent(AgentArg::Pick),
            Slash::Agent(AgentArg::Set("a".into())),
            Slash::Cd(WorkspaceArg::Show),
            Slash::Cd(WorkspaceArg::Set("..".into())),
            Slash::Cd(WorkspaceArg::NextSession("../x".into())),
            Slash::Effort(EffortArg::List),
            Slash::Effort(EffortArg::Set("high".into())),
            Slash::Effort(EffortArg::Default),
            Slash::Thinking(ThinkArg::Show),
            Slash::Find(String::new()),
            Slash::Usage(UsageArg::Session),
            Slash::Settings(SettingsArg::List),
            Slash::Settings(SettingsArg::Set {
                key: "k".into(),
                value: "v".into(),
            }),
            Slash::Copy(CopyArg::Last),
            Slash::Queue,
            Slash::Retry,
            Slash::Edit,
            Slash::Bell(BellArg::Show),
            Slash::Rename("新标题".into()),
            Slash::Export(ExportArg::Default),
            Slash::Delete(DeleteArg::Ask),
            Slash::Theme(ThemeArg::List),
            Slash::Theme(ThemeArg::Set("light".into())),
            Slash::Unknown("nope".into()),
        ]
    }

    /// 归类本身：Report 类只能靠文本表达，Ui 类不开异步侧，其余都是 Act
    #[test]
    fn routes_follow_the_contract() {
        let r = |c: &Slash| c.route();
        for c in [Slash::Help, Slash::Status, Slash::Usage(UsageArg::All), Slash::Unknown("x".into())] {
            assert_eq!(r(&c), SlashRoute::Report, "{c:?} 应该是纯文本报告");
        }
        for c in [
            Slash::Compress(CompressArg::Ask),
            Slash::Effort(EffortArg::List),
            Slash::Thinking(ThinkArg::Show),
            Slash::Find(String::new()),
            Slash::Copy(CopyArg::All),
            Slash::Queue,
            Slash::Retry,
            Slash::Edit,
            Slash::Theme(ThemeArg::List),
            Slash::Bell(BellArg::On),
            Slash::Delete(DeleteArg::Confirm),
        ] {
            assert_eq!(r(&c), SlashRoute::Ui, "{c:?} 应该由界面自己处理");
        }
        for c in [
            Slash::Compress(CompressArg::Mode(CompressMode::Raw)),
            Slash::Compress(CompressArg::Invalid("x".into())),
            Slash::Effort(EffortArg::Set("high".into())),
            Slash::Effort(EffortArg::Default),
            Slash::Model(ModelArg::List),
            Slash::Sessions(SessionArg::Pick),
            Slash::Agent(AgentArg::Set("a".into())),
            Slash::Cd(WorkspaceArg::Show),
            Slash::Cd(WorkspaceArg::Set("..".into())),
            Slash::Settings(SettingsArg::List),
            Slash::New,
            Slash::Exit,
            Slash::Theme(ThemeArg::Set("light".into())),
            Slash::Rename("新标题".into()),
            Slash::Export(ExportArg::Format(ExportFormat::Json)),
        ] {
            assert_eq!(r(&c), SlashRoute::Act, "{c:?} 要交给异步侧");
        }
    }

    /// 会话管理（产品 PK）与提示音（产品 PJ）的命令行形态
    #[test]
    fn parses_session_management_and_bell() {
        assert_eq!(parse_slash("/bell"), Some(Slash::Bell(BellArg::Show)));
        assert_eq!(parse_slash("/bell off"), Some(Slash::Bell(BellArg::Off)));
        assert_eq!(parse_slash("/bell ON"), Some(Slash::Bell(BellArg::On)));
        // 标题允许带空格（整串都是标题）
        assert_eq!(
            parse_slash("/rename 重构 TUI 布局"),
            Some(Slash::Rename("重构 TUI 布局".into()))
        );
        assert_eq!(parse_slash("/rename"), Some(Slash::Rename(String::new())));
        assert_eq!(parse_slash("/export"), Some(Slash::Export(ExportArg::Default)));
        assert_eq!(
            parse_slash("/export json"),
            Some(Slash::Export(ExportArg::Format(ExportFormat::Json)))
        );
        assert_eq!(
            parse_slash("/export md out/a.md"),
            Some(Slash::Export(ExportArg::Path {
                format: ExportFormat::Markdown,
                path: "out/a.md".into()
            }))
        );
        // 不是格式名 → 整串当路径（用户直接写文件名是常见写法）
        assert_eq!(
            parse_slash("/export 我的对话.md"),
            Some(Slash::Export(ExportArg::Path {
                format: ExportFormat::Markdown,
                path: "我的对话.md".into()
            }))
        );
        assert_eq!(parse_slash("/delete"), Some(Slash::Delete(DeleteArg::Ask)));
        assert_eq!(
            parse_slash("/delete confirm"),
            Some(Slash::Delete(DeleteArg::Confirm))
        );
    }

    /// `/theme`：不带参数 = 面板；带参数 = 主题名（合法性由 `theme.rs` 判，这里不猜）
    #[test]
    fn parses_theme_command() {
        assert_eq!(parse_slash("/theme"), Some(Slash::Theme(ThemeArg::List)));
        assert_eq!(parse_slash("/theme   "), Some(Slash::Theme(ThemeArg::List)));
        // `list` 也是「列清单」（用户习惯写法；主题名里带 list 的概率为零）
        assert_eq!(parse_slash("/theme list"), Some(Slash::Theme(ThemeArg::List)));
        assert_eq!(parse_slash("/theme LS"), Some(Slash::Theme(ThemeArg::List)));
        assert_eq!(
            parse_slash("/theme light"),
            Some(Slash::Theme(ThemeArg::Set("light".into())))
        );
        // 别名（`/color`）；命令名大小写不敏感，参数原样保留（错的名字要原样回显给用户）
        assert_eq!(
            parse_slash("/COLOR My-Dark"),
            Some(Slash::Theme(ThemeArg::Set("My-Dark".into())))
        );
    }

    /// 帮助浮层的键位表：分组连续、键名列 ASCII、行宽能装进浮层
    #[test]
    fn key_hints_are_safe_to_render() {
        use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
        // 四组、顺序固定（声明顺序即展示顺序，组名一变就是漏了整组）
        let mut sections: Vec<&str> = Vec::new();
        for h in KEY_HINTS {
            assert!(!h.desc.is_empty() && !h.keys.is_empty());
            // 键位列要对齐：中文（宽字符）两边都算 2 列没问题，**歧义宽度字符**才会把行推歪
            let key_amb = h
                .keys
                .chars()
                .filter(|c| UnicodeWidthChar::width_cjk(*c) != UnicodeWidthChar::width(*c))
                .count();
            assert_eq!(key_amb, 0, "{} 的键名列里有歧义宽度字符", h.keys);
            // 同一分组的行必须**连着**（不然浮层里会出现两个同名分组头）
            if sections.last() != Some(&h.section) {
                assert!(
                    !sections.contains(&h.section),
                    "分组 {} 不连续",
                    h.section
                );
                sections.push(h.section);
            }
            // `view/help.rs` 的键位列宽 18、浮层内宽 64：行越宽就会在浮层里折行
            let amb = h
                .desc
                .chars()
                .filter(|c| UnicodeWidthChar::width_cjk(*c) != UnicodeWidthChar::width(*c))
                .count();
            assert_eq!(amb, 0, "{} 的说明里有歧义宽度字符", h.keys);
            let width = 2 + 18 + UnicodeWidthStr::width(h.desc);
            assert!(width <= 62, "{} 那一行太宽（{width}）", h.keys);
        }
        assert_eq!(sections, vec!["对话", "输入", "面板", "鼠标"]);
        // 本轮新增的键位一定要写进浮层（用户就是靠它找到这些键）
        for k in ["Ctrl+O", "Ctrl+T", "Ctrl+F", "Ctrl+E", "F1"] {
            assert!(
                KEY_HINTS.iter().any(|h| h.keys.contains(k)),
                "帮助浮层里缺少 {k}"
            );
        }
    }

    /// 样本表不能漏变体：`name()` 必须能把每条命令的叫法说对（提示文案靠它，不靠 `Debug`）
    #[test]
    fn every_variant_has_a_name() {
        for c in samples() {
            let n = c.name();
            assert!(!n.is_empty(), "{c:?} 没有命令名");
            // 除了 `Unknown`（名字未知），每条命令名都得到补全表里出现
            if !matches!(c, Slash::Unknown(_)) {
                assert!(
                    COMPLETIONS.iter().any(|x| x.name == n),
                    "{c:?} 的名字 {n} 不在补全表里"
                );
            }
        }
    }

    /// `/queue` `/retry` `/edit` 的解析（与帮助 / 补全表保持同名）
    #[test]
    fn parses_queue_retry_and_edit() {
        assert_eq!(parse_slash("/queue"), Some(Slash::Queue));
        assert_eq!(parse_slash("/queued"), Some(Slash::Queue));
        assert_eq!(parse_slash("/retry"), Some(Slash::Retry));
        assert_eq!(parse_slash("/again "), Some(Slash::Retry));
        assert_eq!(parse_slash("/edit"), Some(Slash::Edit));
        // 参数不被静默忽略：这三条都不带参数，多写的词归命令自己忽略
        assert_eq!(parse_slash("/queue 1"), Some(Slash::Queue));
    }
}
