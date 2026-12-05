//! `chat` 的纯状态机 —— 按键与引擎事件进，UI 状态与待执行动作出。
//!
//! 无 I/O（可测路径不能出现真终端，也不能依赖 bin）：`view` 读它画帧、`mod` 取它的动作驱动引擎、
//! `term` 才碰终端。约定：引擎事件的语义解释只在这里做一次，`view` / `mod` 不再各自解释。
//!
//! 内容模型是**累积**的：`transcript` 保留本次进程里说过的全部内容（全屏 alt-screen 没有终端原生
//! 滚动区，滚动由 `scroll` 自己算）。顺序输出模式（`plain`）不读这里 —— 它自己打印。

pub(crate) mod event;
pub(crate) mod key;
pub(crate) mod line;

pub(crate) use self::line::*;

use crate::tui::commands::Slash;
use crate::tui::commands::{self as cmd};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use virlen_core::agent::compress::{CompressMode, CONTEXT_WINDOW_TOKENS};

/// 归一化按键（`input.rs` 把 crossterm 的 `KeyEvent` 映射到这里 → 本模块可在无终端下单测）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Key {
    Char(char),
    /// 提交（Enter）
    Enter,
    /// 换行（Shift+Enter / Alt+Enter）—— 输入框是多行的
    Newline,
    /// Tab：采纳补全浮层里高亮的命令（浮层没开时什么也不做）
    Tab,
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    Up,
    Down,
    PageUp,
    PageDown,
    Esc,
    CtrlC,
    CtrlD,
}

/// 引擎 / 宿主 → UI 的事件（`mod.rs` 的事件出口把引擎事件映射成它）
#[derive(Debug, Clone)]
pub(crate) enum UiEvent {
    /// 正文增量（`assistant_message_updated.patch.contentDelta`，唯一被打印的正文来源）
    ///
    /// `stream_event` 里也有同一份 delta —— 两者都取会出现双份正文；这里取带 `messageId`
    /// 的那一条（多一个 id 才能把「工具行插在同一条消息的正文之后」认对，见 `assistant_blocks`）。
    TextDelta { message_id: String, delta: String },
    /// 助手消息全量内容（`assistant_message_updated.patch.content`）——
    /// 用来**纠正**增量可能出现的偏差（收尾帧一定带它）
    AssistantContent { message_id: String, content: String },
    /// 工具开始
    ToolStart {
        id: String,
        name: String,
        detail: String,
    },
    /// 工具实时输出（`agent:tool-output`）
    ToolOutput { chunk: String },
    /// 工具结束
    ToolDone {
        ok: bool,
        chars: usize,
        preview: String,
    },
    /// token 用量累计（**本进程累计**：用户一共花了多少 token）
    Usage { total: i64 },
    /// 当前上下文占用 token
    ///
    /// 与 `Usage` 不是一回事：那个是「花了多少」，这个是「当前上下文有多大」（状态行的百分比用它）；
    /// `None` = 本会话还没有用量数据（不显示百分比，而不是显示 0%）。口径见
    /// `virlen_core::agent::compress::context_tokens`。
    ContextUsage { tokens: Option<i64> },
    /// 正在压缩上下文（AI 摘要要一次模型调用，可能持续数秒）
    Compressing(bool),
    /// 设置里的默认压缩方式（选择面板据此标注「默认」并决定初始高亮）
    DefaultCompressMode(CompressMode),
    /// 100% 对应的上下文窗口（`app_settings.contextWindowTokens`；主循环启动时下发）。
    ContextWindowTokens(i64),
    /// 需要用户应答的交互（命令授权 / 选择）
    Interaction {
        request_id: String,
        kind: String,
        data: Value,
    },
    /// 提示文本（斜杠命令输出、迭代进度等）
    Notice(String),
    /// 续连时的历史预览（`chat --session <id>` 命中已有会话 → 先把最近几条消息显示出来）
    History(Vec<OutLine>),
    /// 错误提示（不一定是致命错误）
    Error(String),
    /// 一次回合结束
    RunFinished {
        ok: bool,
        error: Option<String>,
        elapsed_ms: i64,
    },
    /// 切了会话（新建 / 跳转）
    SessionChanged {
        session_id: String,
        title: String,
        model: String,
        workspace: String,
        messages: usize,
    },
    /// `/sessions` 的候选清单（`app` 从库里读好后下发：纯状态机不碰库，才能无终端单测）
    SessionChoices(Vec<SessionChoice>),
    /// `/model` 的候选清单（`app` 从 `Resources::models` 读好后下发；`current` = 当前模型）
    ModelChoices { models: Vec<String>, current: String },
    /// 工程文件索引（`@` 文件补全用；`app` 启动时扫好下发 —— 扫描是 I/O，不在状态机里）
    FileIndex(Vec<String>),
    /// 已切到另一个会话：**整块换掉** transcript（旧内容属于上一个会话，留着会读串），
    /// 新的内容是新会话的历史预览
    SessionOpened { history: Vec<OutLine> },
    /// 退出（主循环要求 UI 线程收摊）
    Shutdown,
}

/// UI → 异步侧（引擎 / 库）
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Action {
    /// 普通提问
    Submit(String),
    /// 斜杠命令
    Slash(Slash),
    /// 压缩上下文（方式已在 UI 侧选定：面板选择或 `/compress ai|raw`）
    Compress(CompressMode),
    /// 交互应答（`bridge::handle_user_interaction_response` 的原样载荷）
    Reply { request_id: String, payload: Value },
    /// 切换到另一个会话（`SessionRuntime::activate(Some(id))`）
    SwitchSession(String),
    /// 切换模型（`session_rt::switch_model`：校验 → 改内存 → 落库）
    SwitchModel(String),
    /// 取消当前回合（`AgentEngine::cancel`）
    Cancel,
    /// 退出
    Quit,
    /// TUI 线程自己坏了（连续绘制失败）→ 主循环切「顺序输出模式」
    ///
    /// 它不是「UI 动作」，借这条通道只是省一个 select 分支；语义上属于 TUI 线程的退出报告。
    Degrade(String),
}

/// 顶部 header / 底部 footer 的数据（`/status` 与它们共用同一份）
#[derive(Debug, Clone)]
pub(crate) struct Status {
    pub session_id: String,
    pub title: String,
    pub model: String,
    pub workspace: String,
    pub messages: usize,
    /// 本进程累计 token（引擎只给单轮 `usage`；这里做加法，拿不到就保持 None）
    pub tokens: Option<i64>,
    /// 当前上下文占用 token（`None` = 本会话还没有用量数据）
    ///
    /// 与 `tokens` 是两个口径：`tokens` 是花掉的总量，这个是**此刻上下文有多大**。
    pub context_tokens: Option<i64>,
    /// 100% 对应的上下文窗口（`app_settings.contextWindowTokens`；由主循环启动时下发）。
    pub context_window_tokens: i64,
}

impl Default for Status {
    fn default() -> Self {
        Self {
            session_id: String::new(),
            title: String::new(),
            model: String::new(),
            workspace: String::new(),
            messages: 0,
            tokens: None,
            context_tokens: None,
            context_window_tokens: CONTEXT_WINDOW_TOKENS,
        }
    }
}

impl Status {
    /// 工作目录的短名（只取最后一段）—— header 一行放不下全路径
    pub(crate) fn workspace_short(&self) -> String {
        let t = self.workspace.trim_end_matches(['/', '\\']);
        let cut = t.rsplit(['/', '\\']).next().unwrap_or("");
        if cut.is_empty() {
            t.to_string()
        } else {
            cut.to_string()
        }
    }

    /// 上下文占用百分比（没有用量数据时为 `None` —— 不显示 0%，那会让人以为上下文是空的）
    pub(crate) fn context_percent(&self) -> Option<u32> {
        self.context_tokens.map(|used| {
            virlen_core::agent::compress::context_percent(used, self.context_window_tokens)
        })
    }
}

/// 授权面板的**显式选择项**（`confirm_command_native` 专用）。
///
/// ⚠️ 默认必须是 [`ConfirmChoice::Deny`]：授权是这次工具调用的唯一人工闸门 —— 用户此刻完全可能正在输入框
/// 里打字（交互期间按键全部落到交互上），若「什么都不按 + 回车」＝放行，误触一次 Enter 就等于批准了一条
/// 危险命令（与 `run/ask.rs` 的 fail-closed 口径同源）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConfirmChoice {
    Deny,
    Allow,
}

impl ConfirmChoice {
    /// ← / ↑：选「拒绝」（两项之间的端点，停在原地）
    pub(crate) fn left(self) -> Self {
        Self::Deny
    }

    /// → / ↓：选「允许」
    pub(crate) fn right(self) -> Self {
        Self::Allow
    }

    /// 面板上的选项文案
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Deny => "拒绝",
            Self::Allow => "允许",
        }
    }
}

/// 一次待应答的交互
#[derive(Debug, Clone)]
pub(crate) struct Interaction {
    pub request_id: String,
    pub kind: String,
    pub data: Value,
    /// 用户正在输入的回答（`user_choice` 等行输入类交互使用）
    pub input: String,
    /// 授权面板的显式选择（仅 `confirm_*` 使用；**默认拒绝**）
    pub(crate) confirm: ConfirmChoice,
}

impl Interaction {
    /// 新建一次待应答交互（**唯一**的构造入口 —— 显式选择的默认值只在这里定一次）
    pub(crate) fn new(request_id: String, kind: String, data: Value) -> Self {
        Self {
            request_id,
            kind,
            data,
            input: String::new(),
            confirm: ConfirmChoice::Deny,
        }
    }

    fn str_field(&self, k: &str) -> String {
        self.data
            .get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    /// 授权类交互（`title/desc/hint/risk` 全部由 Rust 侧下发，这里只展示）
    ///
    /// `confirm_mcp_call` 与命令审批同一种样式：都是「风险 + 内容 + 允许/拒绝」，
    /// 只是内容从命令正文变成工具参数。
    pub(crate) fn is_confirm(&self) -> bool {
        self.kind == "confirm_command_native" || self.kind == "confirm_mcp_call"
    }

    pub(crate) fn question(&self) -> String {
        if self.is_confirm() {
            self.str_field("title")
        } else {
            self.str_field("question")
        }
    }

    pub(crate) fn desc(&self) -> String {
        self.str_field("desc")
    }

    pub(crate) fn hint(&self) -> String {
        self.str_field("hint")
    }

    pub(crate) fn risk(&self) -> String {
        self.str_field("risk")
    }

    pub(crate) fn multi(&self) -> bool {
        self.data
            .get("multi")
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }

    pub(crate) fn options(&self) -> Vec<String> {
        self.data
            .get("options")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .map(|v| match v {
                        Value::String(s) => s.clone(),
                        other => other.to_string(),
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// 由当前状态生成桥协议载荷（**每种交互类型都必须给出应答**，否则引擎会一直等回执）
    ///
    /// 授权（`confirm`）：看**显式选择** `self.confirm`，与输入框里的文字无关
    /// —— 用户此刻可能正在打下一句消息，那些字符不得被当作用户对授权的表态。
    /// 选择（`user_choice` 等）：解析复用 `run.rs::resolve_choice` —— 与 `virlen-cli run`
    /// 同一份语义（序号 / 选项文本 / 大小写 / 多选逗号 / 非选项文本按自定义回复）。
    pub(crate) fn answer(&self) -> Value {
        if self.is_confirm() {
            return match self.confirm {
                // 与桌面端弹窗同一条路径（`Rust 侧 parse_approval` 认 `approved` 文本）
                ConfirmChoice::Allow => json!({ "__kind": "value", "value": "approved" }),
                // ⚠️ 拒绝走 `cancelled`：与 Esc / 非 TTY 同一条路径 —— `execute_command` 收到
                // `Cancelled` 时命令一行都没跑（不是「跑了但报失败」）
                ConfirmChoice::Deny => json!({ "__kind": "cancelled" }),
            };
        }
        if self.kind == "user_choice" {
            return match crate::run::resolve_choice(
                self.input.trim(),
                &self.options(),
                self.multi(),
            ) {
                Some(v) => json!({ "__kind": "value", "value": v }),
                None => json!({ "__kind": "cancelled" }),
            };
        }
        // 未知类型也要答（见 `run.rs` 文件头：不回就等于把引擎挂死）
        json!({ "__kind": "cancelled" })
    }

    /// 面板上回显的**结果行**（交互关闭前把用户的表态写进 transcript）。
    ///
    /// 判定依据是**实际发出的载荷**而不是内部状态：这样「界面上写了什么」与
    /// 「引擎收到了什么」不可能分叉。
    pub(crate) fn answer_line(&self, payload: &Value) -> String {
        if self.is_confirm() {
            return match payload.get("__kind").and_then(Value::as_str) {
                Some("value") => "✔ 已允许".to_string(),
                _ => "✘ 已拒绝".to_string(),
            };
        }
        format!(
            "→ {}",
            payload
                .get("value")
                .and_then(Value::as_str)
                .unwrap_or("（取消）")
        )
    }
}

/// TUI **本地**选择面板（压缩方式 / 切换会话）
///
/// 为什么复用不了 [`Interaction`]：那是**引擎发起**的交互（必须回执 `request_id`），
/// 且它的选择类交互是「行输入序号 / 文本」。压缩方式是 TUI 自己发起的，要的是与授权面板
/// 同款的**显式选择器**（↑↓ + Enter）—— 不经过桥、也不需要回执。
#[derive(Debug, Clone)]
pub(crate) struct Picker {
    pub(crate) purpose: PickerPurpose,
    pub(crate) options: Vec<PickerOption>,
    /// 当前高亮项
    pub(crate) index: usize,
}

/// 面板用途 —— 它同时是**标题的唯一来源**（加一种用途就只改这里）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickerPurpose {
    CompressMode,
    /// 切换会话（`/sessions`）
    Sessions,
    /// 切换模型（`/model`）
    Model,
}

impl PickerPurpose {
    /// 面板标题
    pub(crate) fn title(self) -> &'static str {
        match self {
            Self::CompressMode => "压缩上下文：选择方式",
            Self::Sessions => "切换会话：最近使用",
            Self::Model => "切换模型：当前 Provider",
        }
    }

    /// 取消时的回显（几种面板取消的东西不一样，写错会让人以为「刚才压缩被取消了」）
    pub(crate) fn cancel_line(self) -> &'static str {
        match self {
            Self::CompressMode => "→ 已取消压缩",
            Self::Sessions => "→ 已取消切换会话",
            Self::Model => "→ 已取消切换模型",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PickerOption {
    pub(crate) label: String,
    pub(crate) action: PickerAction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PickerAction {
    Compress(CompressMode),
    /// 切到这条会话（id 是 `sessions.id`，与 `chat --session` 同一个值）
    SwitchSession(String),
    /// 切到这个模型（id 与 `--model` 同一个值）
    SwitchModel(String),
}

impl Picker {
    /// 上下移动（两端停在原地，不回绕）：误触不会直接跳到另一端
    pub(crate) fn moved(&self, delta: isize) -> usize {
        if self.options.is_empty() {
            return 0;
        }
        let last = self.options.len() - 1;
        let next = self.index as isize + delta;
        next.clamp(0, last as isize) as usize
    }

    pub(crate) fn selected(&self) -> Option<&PickerOption> {
        self.options.get(self.index)
    }
}

/// transcript 保留的最大逻辑行数（超出从**头部**丢，见 [`UiState::trim`]）
///
/// 全屏模式下没有终端原生滚动区，内容全在内存里：长会话（尤其反复 `execute_command`）必须有个
/// 上限，否则越用越卡。3000 行已经远超「一次会话回看」的实际需要。
const TRANSCRIPT_MAX_LINES: usize = 3000;

/// 斜杠命令补全浮层的状态（候选本身由 `commands` 推导，这里只记「选中哪个」与「用户是不是关掉了」）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct CompletionState {
    /// 高亮项下标（候选集变小后越界 → 按 0 处理，不留在空气里）
    index: usize,
    /// 用户按 Esc 关掉后**不要自动再弹**（输入一变就复位）——
    /// 否则浮层永远盖在输入框上方，想关都关不掉。
    dismissed: bool,
}

/// 补全浮层的一项：`/` 命令 或 `@` 文件（两种触发互斥，所以一张浮层只会有一种）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CompletionItem {
    /// 斜杠命令（候选表是编译期常量，不复制）
    Command(&'static cmd::Completion),
    /// 工程文件（相对工作目录、`/` 分隔）
    File(String),
}

impl CompletionItem {
    /// 补进输入框的文本（**不带**末尾空格：调用方统一加）
    pub(crate) fn insert_text(&self) -> String {
        match self {
            Self::Command(c) => format!("/{}", c.name),
            Self::File(p) => format!("@{}", p),
        }
    }
}

/// `/sessions` 面板的一条候选
///
/// `label` 的排版在 `history::session_summary`（与顺序输出模式的清单同一份），
/// 这里只承载文本与 id：状态机不读库、也不做时间格式化。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionChoice {
    pub(crate) id: String,
    pub(crate) label: String,
    /// 是不是当前会话（面板初始高亮它，免得用户「切到自己」还以为什么都没发生）
    pub(crate) current: bool,
}

/// UI 状态
#[derive(Debug)]
pub(crate) struct UiState {
    /// 本次进程的完整对话内容（累积，不固化、不丢）
    transcript: Vec<OutLine>,
    /// 各条助手消息的正文块在 `transcript` 里的下标（key = `messageId`）
    ///
    /// 必须按 id 认块，不能用「当前正在追加的那一块」：一次工具调用的两个事件是交错到达的（工具行先到、
    /// 收尾帧后到），只记「当前块」会把收尾帧当成新消息再插一块 → 正文整段重复，而且下一轮的增量会接着写
    /// 进那一块（看着像「工具输出来到了下一轮回复后面」，见 `docs/agents/06-pitfalls-toolchain.md`）。
    assistant_blocks: HashMap<String, usize>,
    /// 工具行在 `transcript` 里的下标（key = tool_call id）—— 结束时**原地**改状态图标
    tool_rows: HashMap<String, usize>,
    /// 已经打过「工具开始行」的 tool_call id（同一次调用会来两帧，必须去重）
    started_tools: HashSet<String>,
    /// 工具实时输出尾部（只留尾部：长命令的输出可以无限长，不能全留在内存里）
    tool_tail: String,

    /// 输入框内容（**可以含 `\n`**：多行输入）
    input: String,
    /// 光标在 `input` 里的**字符**下标（不是字节）
    cursor: usize,
    history: Vec<String>,
    /// 正在浏览历史时的下标；`None` = 不在浏览
    history_pos: Option<usize>,
    /// 进入历史浏览前的草稿（↓ 回到末尾时恢复）
    draft: String,
    /// 排队等发送的提问（上一回合还在跑时按 Enter 的那几句）
    ///
    /// 与 opencode 的 queued prompts 同口径：回合结束后由 TUI 线程逐条取出，
    /// 走与普通提问**同一条** `start_turn`。只排普通提问：斜杠命令仍然被拦住
    /// （切会话 / 压缩会重建上下文，不能跟正在跑的回合交错）。
    queued: Vec<String>,
    /// 待写的剪贴板文本（OSC52）—— 状态机不碰 IO，由 TUI 线程取走后写出
    pending_clip: Option<String>,
    /// 工程文件索引（`@` 补全候选；`app` 启动时扫描后下发，状态机不读盘）
    files: Vec<String>,

    running: bool,
    /// 正在压缩上下文（与「回合进行中」互斥；两者都算「忙」，见 [`Self::busy`]）
    compressing: bool,
    /// 本回合开始时间（footer 显示已用时；回合结束后清空）
    turn_started_ms: Option<i64>,
    frame: u64,
    dirty: bool,
    pub should_quit: bool,
    /// 当前交互 + 排队等着的（同一时刻可能来多个）
    interaction: Option<Interaction>,
    queue: VecDeque<Interaction>,
    /// 本地选择面板（TUI 自己发起的，与引擎交互无关）
    picker: Option<Picker>,
    /// 设置里的默认压缩方式（`app_settings.contextCompressMode`；由主循环启动时下发）
    default_compress_mode: Option<CompressMode>,
    /// 距内容底部的滚动行数：0 = 跟随底部（新内容自动可见）
    scroll: u16,
    /// 斜杠命令补全浮层
    completion: CompletionState,
    /// transcript 区域的可见行数（PgUp/PgDn 的步长；由渲染前的 `set_view_rows` 下发）
    view_rows: u16,
    pub status: Status,
}

/// 工具实时输出在内存里保留的最大字符数（超出丢头部）
const TOOL_TAIL_MAX: usize = 4000;

impl Default for UiState {
    fn default() -> Self {
        Self::new()
    }
}

impl UiState {
    pub(crate) fn new() -> Self {
        Self {
            transcript: Vec::new(),
            assistant_blocks: HashMap::new(),
            tool_rows: HashMap::new(),
            started_tools: HashSet::new(),
            tool_tail: String::new(),
            input: String::new(),
            cursor: 0,
            history: Vec::new(),
            history_pos: None,
            draft: String::new(),
            queued: Vec::new(),
            pending_clip: None,
            files: Vec::new(),
            running: false,
            compressing: false,
            turn_started_ms: None,
            frame: 0,
            dirty: true,
            should_quit: false,
            interaction: None,
            queue: VecDeque::new(),
            picker: None,
            default_compress_mode: None,
            scroll: 0,
            completion: CompletionState::default(),
            view_rows: 20,
            status: Status::default(),
        }
    }

    // ==================== 只读视图（给 view / mod 用） ====================

    pub(crate) fn transcript(&self) -> &[OutLine] {
        &self.transcript
    }
    pub(crate) fn input(&self) -> &str {
        &self.input
    }
    pub(crate) fn cursor(&self) -> usize {
        self.cursor
    }
    pub(crate) fn running(&self) -> bool {
        self.running
    }
    /// 是否「忙」：回合在跑**或**正在压缩上下文。
    ///
    /// 两者都必须拦住新输入：压缩会替换上下文，与正在进行的一回合并行会让消息列表错乱
    /// （与 `submit_input` 的理由相同）。
    pub(crate) fn busy(&self) -> bool {
        self.running || self.compressing
    }
    pub(crate) fn compressing(&self) -> bool {
        self.compressing
    }
    /// 当前本地选择面板（无则 `None`）
    pub(crate) fn picker(&self) -> Option<&Picker> {
        self.picker.as_ref()
    }
    /// 排队等发送的条数（footer 上显示「队列 N」）
    pub(crate) fn queued_len(&self) -> usize {
        self.queued.len()
    }
    /// 取走待写的剪贴板文本（TUI 线程用 OSC52 写出；状态机本身不碰 IO）
    pub(crate) fn take_clipboard(&mut self) -> Option<String> {
        self.pending_clip.take()
    }
    /// 启动时把磁盘上的输入历史灌进来（`prompt_history::load` 的结果）
    ///
    /// 放在 `history` 这个既有字段里，↑↓ 的口径一条都不用改；历史浏览位置回到末端。
    pub(crate) fn seed_history(&mut self, hist: Vec<String>) {
        if hist.is_empty() {
            return;
        }
        self.history = hist;
        self.history_pos = None;
        self.draft.clear();
    }
    /// 本回合已用时（未在跑时为 `None`）
    pub(crate) fn elapsed_ms(&self) -> Option<i64> {
        self.turn_started_ms
            .map(|t| (virlen_core::telemetry::now_ms() - t).max(0))
    }
    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }
    pub(crate) fn tool_tail(&self) -> &str {
        &self.tool_tail
    }
    pub(crate) fn interaction(&self) -> Option<&Interaction> {
        self.interaction.as_ref()
    }
    pub(crate) fn clear_dirty(&mut self) {
        self.dirty = false;
    }
    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty
    }
    /// 距底部的滚动行数（0 = 跟随底部）
    pub(crate) fn scroll(&self) -> u16 {
        self.scroll
    }
    /// 是否仍跟随底部（新内容到来时视图会自动可见）
    pub(crate) fn following(&self) -> bool {
        self.scroll == 0
    }
    /// transcript 区域可见行数（渲染前由 `app` 下发）
    pub(crate) fn set_view_rows(&mut self, rows: u16) {
        self.view_rows = rows.max(1);
    }

    /// 是不是「无会话」首页：transcript 全空 → 整屏只画字标 + 居中输入块。
    ///
    /// 判定只认**内容**：第一句话（或第一条提示 / 错误 / 历史预览）一进来就切回常规布局 ——
    /// 首页看不见消息区，留着内容不画就等于把它吐了。
    pub(crate) fn landing(&self) -> bool {
        self.transcript.is_empty()
    }

    // ==================== 补全浮层（`/` 命令 与 `@` 文件） ====================

    /// 当前输入触发的补全候选（空 = 浮层不显示）
    ///
    /// 两种触发**互斥**：`/` 出命令、`@` 出文件（一张浮层只会有一种，排版也就不会互相干扰）。
    /// 交互 / 选择面板开着时一律不弹：那两个面板接管按键，浮层弹出来只会遮挡。
    pub(crate) fn completion_items(&self) -> Vec<CompletionItem> {
        if self.completion.dismissed || self.interaction.is_some() || self.picker.is_some() {
            return Vec::new();
        }
        if let Some((_, query)) = cmd::slash_trigger(&self.input, self.cursor) {
            return cmd::complete(query)
                .into_iter()
                .map(CompletionItem::Command)
                .collect();
        }
        if let Some((_, query)) = cmd::mention_trigger(&self.input, self.cursor) {
            // 文件索引还没下来（启动扫描中 / 扫描失败）：不弹空浮层
            if self.files.is_empty() {
                return Vec::new();
            }
            return cmd::match_files(&self.files, query)
                .into_iter()
                .cloned()
                .map(CompletionItem::File)
                .collect();
        }
        Vec::new()
    }

    /// 浮层是否显示
    pub(crate) fn completion_open(&self) -> bool {
        !self.completion_items().is_empty()
    }

    /// 当前高亮下标（越界收敛到 0）
    pub(crate) fn completion_index(&self, len: usize) -> usize {
        if len == 0 {
            0
        } else {
            self.completion.index.min(len - 1)
        }
    }

    /// 在候选里移动（两端停在原地，与其它选择面板一致：误触不会跳到另一端）
    pub(crate) fn completion_move(&mut self, delta: isize) {
        let len = self.completion_items().len();
        if len == 0 {
            return;
        }
        let cur = self.completion_index(len) as isize;
        let next = (cur + delta).clamp(0, len as isize - 1);
        self.completion.index = next as usize;
        self.dirty = true;
    }

    /// 收起浮层（Esc）：**不动输入内容**，只把高亮复位
    pub(crate) fn completion_close(&mut self) {
        self.completion = CompletionState {
            index: 0,
            dismissed: true,
        };
        self.dirty = true;
    }

    /// 输入变了：高亮回到第一项，"关掉" 状态解除（用户又在打字了）
    pub(crate) fn completion_reset(&mut self) {
        self.completion = CompletionState::default();
    }

    /// 采纳高亮项：把触发符到光标那段换成 `/命令 ` / `@路径 `（末尾留一个空格）。
    ///
    /// 返回是否真的改了输入（没触发 / 没候选时返回 `false`，调用方据此决定回车还交不交）。
    pub(crate) fn completion_accept(&mut self) -> bool {
        let Some((at, _)) = cmd::slash_trigger(&self.input, self.cursor)
            .or_else(|| cmd::mention_trigger(&self.input, self.cursor))
        else {
            return false;
        };
        let items = self.completion_items();
        let Some(item) = items.get(self.completion_index(items.len())) else {
            return false;
        };
        let text = format!("{} ", item.insert_text());
        let from = self.byte_at(at);
        let to = self.byte_at(self.cursor);
        if from > to {
            return false;
        }
        self.input.replace_range(from..to, &text);
        self.cursor = at + text.chars().count();
        self.completion_reset();
        self.dirty = true;
        true
    }

    /// 输入是不是**恰好**一条已知命令（`/help`）—— 决定回车是「采纳补全」还是「执行」
    pub(crate) fn completion_command_is_exact(&self) -> bool {
        match cmd::slash_trigger(&self.input, self.cursor) {
            // 光标、名字都在末尾 / 全词匹配才算（`/help` 是，`/hel` 不是）
            Some((at, query)) => {
                cmd::is_exact_command(query)
                    && self.cursor == self.input.chars().count()
                    && at + 1 + query.chars().count() == self.cursor
            }
            None => false,
        }
    }

    /// 向上滚（`delta > 0` = 看更早的内容，`delta < 0` = 回到底部）
    pub(crate) fn scroll_by(&mut self, delta: i32) {
        let next = i32::from(self.scroll).saturating_add(delta);
        self.scroll = next.clamp(0, i32::from(u16::MAX)) as u16;
        self.dirty = true;
    }

    /// 一整页（PgUp / PgDn）
    pub(crate) fn scroll_page(&mut self, up: bool) {
        let step = i32::from(self.view_rows.saturating_sub(1).max(1));
        self.scroll_by(if up { step } else { -step });
    }

    /// 回到底部（跟随新内容）
    pub(crate) fn scroll_to_bottom(&mut self) {
        self.scroll = 0;
        self.dirty = true;
    }

    // ==================== 输入框 / 回合 / 剪贴板 ====================

    /// 清空输入框（`Ctrl+C` 的第一义、提交后复位共用）
    ///
    /// 光标、历史浏览位置、草稿、补全浮层一起复位 —— 只清 `input` 而留着 `cursor`
    /// 会让光标停在「空气中」（下一句从头输入时定位错位）。
    fn clear_input(&mut self) {
        self.input.clear();
        self.cursor = 0;
        self.history_pos = None;
        self.draft.clear();
        self.completion_reset();
        self.dirty = true;
    }

    /// 记进输入历史（相邻重复不入栈 —— 连按回车不该把历史刷满）
    fn remember(&mut self, text: &str) {
        if self.history.last().map(String::as_str) != Some(text) {
            self.history.push(text.to_string());
        }
    }

    /// 启动一个回合：**唯一**入口（普通提问与队列出队共用）
    ///
    /// 回显用户消息（引擎不会为「用户消息」发事件）+ 切到「运行中」。
    fn start_turn(&mut self, text: String) -> Action {
        self.push(OutLine::new(LineKind::User, text.clone()));
        self.running = true;
        self.turn_started_ms = Some(virlen_core::telemetry::now_ms());
        self.tool_tail.clear();
        self.scroll_to_bottom();
        Action::Submit(text)
    }

    /// 出队一条排队提问（回合结束后由 TUI 线程调用）
    ///
    /// 返回 `Some(Action::Submit)` 时状态机自己已经切回「运行中」；`busy()` 时不取
    /// （压缩中间的排队要等压缩结束）。
    pub(crate) fn take_next_queued(&mut self) -> Option<Action> {
        if self.busy() || self.queued.is_empty() {
            return None;
        }
        let text = self.queued.remove(0);
        Some(self.start_turn(text))
    }

    /// `/copy`：把要复制的文本放进待写队列（OSC52 由 TUI 线程写出）
    ///
    /// 为什么不在状态机里直接写终端：状态机要能在无终端下单测；而写 stdout 会与 TUI 线程
    /// 抢同一个句柄（画帧与写入交错）。
    fn copy_to_clipboard(&mut self, kind: cmd::CopyArg) {
        let text = match kind {
            cmd::CopyArg::Id => self.status.session_id.clone(),
            cmd::CopyArg::Last => self
                .transcript
                .iter()
                .rev()
                .find(|l| l.kind == LineKind::Assistant)
                .map(|l| l.text.clone())
                .unwrap_or_default(),
            cmd::CopyArg::All => self.transcript_text(),
        };
        if text.trim().is_empty() {
            self.push(OutLine::new(
                LineKind::Notice,
                format!("没有可复制的内容（{}）", kind.label()),
            ));
            return;
        }
        let chars = text.chars().count();
        self.pending_clip = Some(text);
        self.push(OutLine::new(
            LineKind::Notice,
            format!("→ 已复制{}（{} 字符）", kind.label(), chars),
        ));
    }

    /// 整段对话的纯文本（`/copy all`）：用户 / 助手正文原样，工具压成一行摘要
    fn transcript_text(&self) -> String {
        let mut out = String::new();
        for l in &self.transcript {
            match l.kind {
                LineKind::User => out.push_str(&format!("## 你\n{}\n\n", l.text)),
                LineKind::Assistant => out.push_str(&format!("## AI\n{}\n\n", l.text)),
                kind @ (LineKind::Tool | LineKind::ToolOk | LineKind::ToolFail) => {
                    out.push_str(&format!(
                        "- [{}] {}",
                        kind.tool_icon().unwrap_or("  ").trim(),
                        l.text
                    ));
                    if !l.detail.is_empty() {
                        out.push_str(&format!(" {}", l.detail));
                    }
                    out.push('\n');
                }
                LineKind::ToolOutput => {
                    if !l.text.is_empty() {
                        out.push_str(&format!("  ⎿ {}\n", l.text));
                    }
                }
                _ => out.push_str(&format!("{}\n", l.text)),
            }
        }
        out
    }

    /// spinner / 计时用：只在有回合在跑时推进帧号
    ///
    /// 不置 `dirty`：重绘的「时机」由调用方按 `100ms` 节流决定（这里置 dirty 会变成
    /// 「每轮都画」= 无节制重绘）。
    pub(crate) fn tick(&mut self) {
        if self.busy() {
            self.frame = self.frame.wrapping_add(1);
        }
    }

    // ==================== transcript 写入 ====================

    /// 追加一行（并做超限裁剪）
    fn push(&mut self, line: OutLine) {
        self.transcript.push(line);
        self.trim();
    }

    /// 尾部裁剪：超出行数上限时从头部丢，并把按 id 记的下标整体左移
    ///
    /// 下标是**绝对位置**（`transcript` 的索引），丢头部会让它们全部错位 —— 不修正的话
    /// 后续的「原地更新工具行 / 追加正文块」会写错行（症状：正文长到别的消息里、工具图标不翻）。
    fn trim(&mut self) {
        if self.transcript.len() <= TRANSCRIPT_MAX_LINES {
            return;
        }
        let drop = self.transcript.len() - TRANSCRIPT_MAX_LINES;
        self.transcript.drain(..drop);
        for map in [&mut self.assistant_blocks, &mut self.tool_rows] {
            map.retain(|_, i| *i >= drop);
            for i in map.values_mut() {
                *i -= drop;
            }
        }
    }

    /// transcript 整块换掉（切会话）：只留新会话的历史预览
    ///
    /// 旧内容属于上一个会话，留着会让两段对话真的读串（而且用户无法分辨哪句是哪段）。
    /// 按 id 记的那两张下标表也一并清空 —— 它们指向旧 transcript 的**绝对位置**。
    fn reset_transcript(&mut self, lines: Vec<OutLine>) {
        self.transcript.clear();
        self.assistant_blocks.clear();
        self.tool_rows.clear();
        self.started_tools.clear();
        self.tool_tail.clear();
        self.scroll = 0;
        for l in lines {
            self.push(l);
        }
    }

    // ==================== 本地选择面板 ====================

    /// 打开「切换会话」选择面板（`/sessions` 不带参数时）—— 唯一的构造入口
    ///
    /// 初始高亮当前会话（列表里没有它就高亮第一条 = 最近使用的那条）。
    pub(crate) fn open_session_picker(&mut self, choices: Vec<SessionChoice>) {
        let index = choices.iter().position(|c| c.current).unwrap_or(0);
        let options = choices
            .into_iter()
            .map(|c| PickerOption {
                label: c.label,
                action: PickerAction::SwitchSession(c.id),
            })
            .collect();
        self.picker = Some(Picker {
            purpose: PickerPurpose::Sessions,
            options,
            index,
        });
    }

    /// 打开「切换模型」选择面板（`/model` 不带参数时）—— 唯一的构造入口
    ///
    /// 候选来自 `Resources::models`（`app` 下发），与 `--model` 的校验同一份数据 ——
    /// 「命令行能指定的」与「界面里能切到的」不会分叉。初始高亮当前模型。
    pub(crate) fn open_model_picker(&mut self, models: Vec<String>, current: &str) {
        let index = models.iter().position(|m| m == current).unwrap_or(0);
        let options = models
            .into_iter()
            .map(|m| PickerOption {
                label: if m == current {
                    format!("{m}（当前）")
                } else {
                    m.clone()
                },
                action: PickerAction::SwitchModel(m),
            })
            .collect();
        self.picker = Some(Picker {
            purpose: PickerPurpose::Model,
            options,
            index,
        });
    }

    /// 打开「压缩方式」选择面板（`/compress` 不带参数时）—— 唯一的构造入口
    ///
    /// 初始高亮 = 设置里的默认方式（与桌面端右键菜单标「默认」同口径）；
    /// 设置里没配时高亮第一项（`[CompressMode::ALL]` 的顺序即展示顺序）。
    pub(crate) fn open_compress_picker(&mut self) {
        let default = self.default_compress_mode;
        let options = CompressMode::ALL
            .iter()
            .map(|m| PickerOption {
                label: if Some(*m) == default {
                    format!("{}（默认）", m.label())
                } else {
                    m.label().to_string()
                },
                action: PickerAction::Compress(*m),
            })
            .collect();
        self.picker = Some(Picker {
            purpose: PickerPurpose::CompressMode,
            options,
            index: default
                .and_then(|d| CompressMode::ALL.iter().position(|m| *m == d))
                .unwrap_or(0),
        });
    }

    /// 移动选择（返回是否真的移动了；面板不在时什么也不做）
    pub(crate) fn picker_move(&mut self, delta: isize) {
        if let Some(p) = self.picker.as_ref() {
            let next = p.moved(delta);
            if let Some(p) = self.picker.as_mut() {
                p.index = next;
            }
        }
    }

    /// 关掉面板（Esc / Ctrl+C）：不产生任何动作
    pub(crate) fn close_picker(&mut self) {
        self.picker = None;
    }

    /// 确认当前高亮项 → 动作（面板随即关闭，回显选择结果）
    pub(crate) fn picker_confirm(&mut self) -> Option<Action> {
        let action = self.picker.as_ref()?.selected()?.action.clone();
        self.picker = None;
        Some(match action {
            // 压缩：先把选择写进 transcript（本回合没有其它内容会盖掉它）
            PickerAction::Compress(m) => {
                self.push(OutLine::new(
                    LineKind::Notice,
                    format!("→ 压缩方式: {}", m.label()),
                ));
                Action::Compress(m)
            }
            // 切会话：结果由 `app` 回一条提示 —— 切换成功后 transcript 会被整块换掉，
            // 这里写的行会白写；切换失败时 `app` 会推一条错误。
            PickerAction::SwitchSession(id) => Action::SwitchSession(id),
            // 切模型：与 `/model <id>` 同一条执行链，回显交给 `app`（它才知道校验结果）
            PickerAction::SwitchModel(id) => Action::SwitchModel(id),
        })
    }
}

#[cfg(test)]
mod tests;
