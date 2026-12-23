//! `chat` 的纯状态机 —— 按键与引擎事件进，UI 状态与待执行动作出。
//!
//! 无 I/O（可测路径不能出现真终端，也不能依赖 bin）：`view` 读它画帧、`mod` 取它的动作驱动引擎、
//! `term` 才碰终端。约定：引擎事件的语义解释只在这里做一次，`view` / `mod` 不再各自解释。
//!
//! **一个状态机 + 四个状态组**：本文件只放类型（按键 / 事件 / 动作 / `Status`）、[`UiState`] 的
//! **组合形态**与跨组编排（忙闸、帧号、退出）。四组各自在自己的文件里：
//! * [`transcript`]：内容与它的渲染缓存（唯一的内容写入点 + 按 id 记账的下标表）；
//! * [`editor`]：输入框 / 历史 / 撤销栈 / 补全；
//! * [`viewport`]：滚动（距底部行数）、上滑回补、可点区域、选区与复制；
//! * [`overlays`]：交互 / 面板 / 排队 / 设置快照 / 主题 / `F1` 帮助。
//!
//! 分组的硬约束只有一条：**`view` / `app` 只经访问器读写**（`st.transcript()` / `st.viewport_mut()`…）。
//! 直接碰字段会让「字段搬家」退化成手工重构，也会让「渲染期不置 dirty」这类约定没人能保证。
//!
//! 内容模型是**累积**的：`transcript.lines` 保留本次进程里说过的全部内容（全屏 alt-screen 没有终端原生
//! 滚动区，滚动由 `viewport.scroll` 自己算）。顺序输出模式（`plain`）不读这里 —— 它自己打印。

pub(crate) mod editor;
pub(crate) mod event;
/// 会话内搜索（产品 PF）：命中表 / 跳转都在这里，不碰滚动模型之外的任何东西
pub(crate) mod find;
pub(crate) mod key;
pub(crate) mod line;
/// 浮层组（交互 / 面板 / 队列 / 主题 / 帮助）
pub(crate) mod overlays;
pub(crate) mod panel;
/// 思考折叠区（产品 PE）：只改「显示 / 折叠」这几个位
pub(crate) mod thinking;
pub(crate) mod viewport;
/// 工具块展开（产品 PA）：只改「折叠 / 展开」这一个位，不动其它状态
pub(crate) mod tool_block;
/// 对话内容组（transcript 的行 / 记账表 / 行缓存 / 搜索命中）—— 搬迁自本文件，行为逐字不变
pub(crate) mod transcript;

pub(crate) use self::editor::{
    CompletionItem, EditorState, Snapshot, KILL_RING_MAX, UNDO_MAX, UNDO_MERGE_MS,
};
pub(crate) use self::find::FindState;

pub(crate) use self::line::*;
#[allow(unused_imports)]
pub(crate) use self::overlays::{
    preview, AgentChoice, ConfirmChoice, Effort, Interaction, OverlayState, Picker, PickerPurpose,
    SessionChoice,
};
pub(crate) use self::panel::{PanelGroup, PanelItem, PanelList, PanelRow, PickerAction};
// 子模块与用例都经 `use super::*` 取用；非测试构建里可能无人引用（不报 unused）
#[allow(unused_imports)]
pub(crate) use self::transcript::{RowsCache, TranscriptState, TOOL_TAIL_MAX, TRANSCRIPT_MAX_LINES};
#[allow(unused_imports)]
pub(crate) use self::viewport::{
    ClickArea, ClickTarget, ClipRequest, CopyOutcome, CopyReport, Selection, ViewportState,
};
// 复制回显的文案：产品代码里由 `viewport::apply_copy_result` 直接调（同模块），
// 这里只给用例与将来的其它回灌入口用
#[allow(unused_imports)]
pub(crate) use self::viewport::copy_notice_text;

use crate::session_rt::ModelGroup;
use crate::tui::commands::Slash;
use crate::tui::commands::{self as cmd};
// 子模块经 `use super::*` 取用（`json!` / `Map` 主要由 `overlays.rs` 的交互载荷用到）
#[allow(unused_imports)]
use serde_json::{json, Map, Value};
use unicode_width::UnicodeWidthStr;
use virlen_core::agent::compress::{CompressMode, CONTEXT_WINDOW_TOKENS};

/// 归一化按键（`input.rs` 把 crossterm 的 `KeyEvent` 映射到这里 → 本模块可在无终端下单测）
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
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
    /// 滚轮向上（看更早的内容）—— 消息区一格 3 行（见 `key::WHEEL_STEP`），侧边栏一格一条。
    ///
    /// 带坐标是为了让**同一个**滚轮按指针位置分流：落在侧边栏上 = 翻会话清单，否则 = 翻消息区。
    WheelUp(u16, u16),
    /// 滚轮向下（往底部方向）
    WheelDown(u16, u16),
    /// 左键点击（终端格坐标，0 起）—— 在「上一帧登记的可点区域」里反查，见 [`ClickTarget`]；
    /// 没命中任何可点区域且落在消息区里 = **选区的起点**
    Click(u16, u16),
    /// 按住左键拖动到（终端格坐标）—— 拖动中会把选区终点挪过去
    Drag(u16, u16),
    /// 松开左键：有非空选区就**复制进系统剪贴板**（与 opencode 的 copy-on-release 同口径）
    Release(u16, u16),
    Esc,
    CtrlC,
    CtrlD,
    /// `Ctrl+O`：展开 / 折叠**最近一个**工具块（产品 PA；鼠标点摘要行同义）
    ToggleToolBlock,
    /// `Ctrl+T`：全局展开 / 折叠思考区（产品 PE；`/think off` 等价于「完全不显示」）
    ToggleThinking,
    /// `Ctrl+F`：打开会话内搜索（产品 PF）；搜索态下的字符 / 回车 / ↑↓ 另有语义
    Find,
    /// `Ctrl+E`：把上一条用户消息取回输入框（产品 PH；`/edit` 同义）
    EditLast,
    /// `F1`：键位帮助浮层（产品 PI；打开期间是只读模态，见 `state/key.rs`）
    Help,
    // ---- 输入框编辑增强（产品 PB）：全部只在输入框里生效 ----
    Undo,
    Redo,
    WordLeft,
    WordRight,
    WordDeleteBackward,
    WordDeleteForward,
    KillToStart,
    KillToEnd,
    /// `Ctrl+Y`：粘回刚删掉的那一段（kill ring 最近一条）
    Yank,
    DocStart,
    DocEnd,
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
    /// 思考增量（`assistant_message_updated.patch.reasoningDelta`，流式帧）
    ///
    /// 与 `TextDelta` **相互独立**：两个字段各自到达、各自按 `messageId` 记账，不能共用一个「当前块」
    /// （否则思考与正文会串到同一段文字里）。W0 先把管道打通，PE 才画它。
    ReasoningDelta { message_id: String, delta: String },
    /// 思考全量（`assistant_message_updated.patch.reasoningContent`，收尾帧用它纠正增量偏差）
    ReasoningContent { message_id: String, content: String },
    /// 工具开始
    ToolStart {
        id: String,
        name: String,
        detail: String,
    },
    /// 工具实时输出（`agent:tool-output`）
    ToolOutput { chunk: String },
    /// 模型**正在生成工具参数**（`llm_round` 的 `tool_progress`，已按 `TOOL_PROGRESS_INTERVAL_MS` 节流）
    ///
    /// 与 [`Self::ToolOutput`] 不是一回事：这个只有「名字 + 已累积字符数」（没有参数内容），
    /// 那个是「工具已经在跑、正在吐输出」。桌面端用它显示「正在写入 · 1.2k 字符」。
    ToolProgress { name: String, chars: u64 },
    /// 引擎「请求失败、即将重试」（`llm_round::emit_retrying`）
    ///
    /// ⚠️ **它不是失败**：不写 `Status`、不点错误条，界面只显「在重试」。任何**其它**事件到达都
    /// 说明这次重试已经过去了 → 清空（与桌面端 `event-handler.ts` 逐字对齐）。
    Retrying {
        attempt: u32,
        max: u32,
        delay_ms: u64,
        /// 引擎给的错误原文（可能含换行）—— 只进状态，不进 footer
        error: String,
    },
    /// 工具结束
    ///
    /// `body` = 结果全文（**未截断**）：截断与清洗只在 [`OutLine::with_body`] 一处做
    /// （否则「截断过没有」要在两个地方各记一次，迟早会不一致）。
    /// `ui` = 引擎落的 `uiData` 原样（`edit_file` 的 `edits` 差异块从这里解，见 [`crate::diff`]）。
    ToolDone {
        ok: bool,
        chars: usize,
        preview: String,
        body: String,
        ui: Option<Value>,
        /// 这次工具跑了几毫秒（引擎在 `tool_result_created.message.elapsedMs` 里给；
        /// 断点恢复 / 事件乱序时是 `None` —— 那时不显示，而不是显示 `0.0s`）
        ms: Option<u64>,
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
    /// 引擎倒计时到点已自动应答（AI 裁决 / 兜底）：收掉对应的待答面板
    ///
    /// 对应 `agent:user-interaction-auto-answered`（Rust `bridge.rs`）：此时回执已由引擎
    /// 自己交给工具，TUI 再回一条只会落到空槽位（幂等忽略）。
    InteractionAutoAnswered { request_id: String },
    /// 提示文本（斜杠命令输出、迭代进度等）
    Notice(String),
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
    /// `/model` 的候选清单（`app` 从 `Resources::model_groups` 读好后下发；`current` = 当前模型）
    ///
    /// 按 **Provider 分组**下发：面板要做「跨供应商切换」，只给当前 Provider 的模型是不够的。
    ModelChoices {
        groups: Vec<ModelGroup>,
        current: String,
    },
    /// `/agent` 的候选清单（`app` 从 `app_settings.agents` 读好后下发；`current` = 当前 Agent）
    AgentChoices(Vec<AgentChoice>),
    /// 会话的推理强度（会话级覆盖 / Provider 默认 / 该 Provider 声明的档位）
    ///
    /// 三个值一起下发：输入块要显示「生效值」，面板要能列出全部档位并标出当前那一档。
    ReasoningEffort {
        current: Option<String>,
        default: String,
        levels: Vec<String>,
    },
    /// 侧边栏的会话清单（`app` 读库后下发；只用于侧边栏，不弹面板）
    SessionList(Vec<SessionChoice>),
    /// `/settings` 的配置快照（`app` 从 `app_settings` 读好后下发）
    ///
    /// `values` = 键 → 库里的 JSON（**缺的键就是「默认」**，面板据此标注）；`focus` = 改完之后
    /// 重新打开面板时要高亮的那一行（否则每次改完都跳回第一行）。
    Settings {
        values: Map<String, Value>,
        focus: Option<String>,
    },
    /// 工程文件索引（`@` 文件补全用；`app` 启动时扫好下发 —— 扫描是 I/O，不在状态机里）
    FileIndex(Vec<String>),
    /// 可选主题清单（`app` 读主题表后下发：内置三套 + 外置 palette）
    ///
    /// 状态机不碰 IO：`theme.rs` 才是主题表的唯一源，这里只拿名字开面板。
    Themes { names: Vec<String>, current: String },
    /// 已切到另一个会话：**整块换掉** transcript（旧内容属于上一个会话，留着会读串），
    /// 新的内容是新会话的历史窗口
    ///
    /// `has_more` = 这个窗口之前还有更早的历史（上滑 / 渲染补屏时继续回补，见
    /// [`Action::LoadOlderHistory`]）。
    SessionOpened {
        history: Vec<OutLine>,
        has_more: bool,
    },
    /// 向上回补的一页**更早的**历史：插到 transcript **顶部**（不是末尾）
    HistoryPrepended { lines: Vec<OutLine>, more: bool },
    /// 复制结果 —— **由 IO 完成方回灌**（`app` 写完系统剪贴板 / OSC52 之后）
    ///
    /// 为什么必须回灌：状态机排队时根本不知道成败，而「先写好一句『已复制』」正是旧实现
    /// 谎报成功的根源（conhost 不实现 OSC52，拖选复制静默无效却说已复制）。
    CopyResult {
        /// 实际写进去的字符数
        chars: usize,
        /// 原文长度（被上限截断时才看得出差多少）
        total: usize,
        outcome: CopyOutcome,
        /// 回显去哪（排队时就已经定了：拖选 → footer，`/copy` → 消息区）
        report: CopyReport,
    },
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
    /// 向上回补一页更早的历史（`SessionRuntime::load_older_history`：分页读库 → `HistoryPrepended`）
    ///
    /// 它由 UI 侧在「用户已经滑到顶部」或「内容还铺不满一屏」时发出（见
    /// `state::UiState::{request_history, take_history_request}`），不由命令触发。
    LoadOlderHistory,
    /// 切换模型（`session_rt::switch_model`：校验 → 改内存 → 落库）
    ///
    /// 必须带 `provider_id`：模型名在各家之间会重名（`gpt-4o` / `claude-*`），只给模型名
    /// 无法表达「切到另一家的同名模型」。
    SwitchModel { provider_id: String, model: String },
    /// 设置会话级推理强度（`None` = 清掉覆盖，跟随 Provider 默认）
    SetEffort(Option<String>),
    /// 切换 Agent（`session_rt::agents::switch_agent`：工具白名单 / 角色段 / 技能段 → 落库）
    SwitchAgent(String),
    /// 写一项设置（`session_rt::settings::save_setting`：落库 → 同步内存快照 / 装配快照）
    ///
    /// `value` 已是定型好的 JSON（面板选中即用）；`/settings <键> <值>` 那条路径的文本解析
    /// 在 `app` 里做（它才知道错误该怎么呈现）。
    SetSetting { key: String, value: Value },
    /// 切换配色主题（`theme::set_theme`：进程级开关，不落库；成功由 `app` 回显并重推主题表）
    SetTheme(String),
    /// 删除当前会话（`/delete` 两段式确认后的那一步；落库在 `app`，删完回首页）
    DeleteSession,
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

/// 重试状态（项目 A）：引擎「请求失败、即将重试」期间的那点信息
#[derive(Debug, Clone)]
pub(crate) struct RetryState {
    pub(crate) attempt: u32,
    pub(crate) max: u32,
    /// 这一轮等待的**绝对**截止时刻（`now_ms() + delayMs`）：重绘节拍抖动不会累积误差
    pub(crate) deadline_ms: i64,
    /// 引擎给的错误原文（可能含换行）—— 只进状态，不进 footer
    pub(crate) error: String,
}

impl RetryState {
    /// 还剩多久（已经过了就是 0：引擎应马上发下一帧，这里只是不让它变成负数）
    pub(crate) fn remaining_ms(&self, now_ms: i64) -> i64 {
        (self.deadline_ms - now_ms).max(0)
    }
}

/// 模型正在生成工具参数（项目 B）：只有名字与已累积的字符数（引擎不给参数内容）
#[derive(Debug, Clone)]
pub(crate) struct ToolProgress {
    pub(crate) name: String,
    pub(crate) chars: u64,
}

/// UI 状态
#[derive(Debug)]
pub(crate) struct UiState {
    /// 内容组（`lines` + 三张按 id 记的下标表 + 行缓存 + 搜索命中）
    transcript: TranscriptState,

    /// 输入框组（内容 / 光标 / 历史 / 撤销栈 / 补全 / 文件索引）
    editor: EditorState,
    /// 视口组（滚动 / 回补 / 侧边栏 / 点击区域 / 选区 / 屏幕快照 / 剪贴板）
    viewport: ViewportState,
    /// 浮层组（交互 / 面板 / 排队 / 设置快照 / 会话清单 / 强度 / 主题 / 帮助）
    overlays: OverlayState,

    running: bool,
    /// 「Esc 已经按过一次，等第二次确认」的时刻（产品 PC）；`None` = 不在待确认态
    interrupt_armed_ms: Option<i64>,
    /// 正在压缩上下文（与「回合进行中」互斥；两者都算「忙」，见 [`Self::busy`]）
    compressing: bool,
    /// 重试状态（项目 A）：只有 `Retrying` 事件点亮它，任何其它事件到达即清空
    retrying: Option<RetryState>,
    /// 模型正在累积工具参数（项目 B）：`ToolStart` / `ToolDone` / `RunFinished` / 开始压缩时清空
    tool_progress: Option<ToolProgress>,
    /// 本回合开始时间（footer 显示已用时；回合结束后清空）
    turn_started_ms: Option<i64>,
    frame: u64,
    dirty: bool,
    /// 待写进终端标题的文本（PJ：状态机不碰终端，TUI 线程取走写 OSC 0）
    pending_title: Option<String>,
    pub should_quit: bool,
    pub status: Status,
}

/// Esc 待确认窗口（毫秒）：超过这个时间再按 Esc 算「第一次」
const INTERRUPT_ARM_MS: i64 = 5000;

impl Default for UiState {
    fn default() -> Self {
        Self::new()
    }
}

impl UiState {
    pub(crate) fn new() -> Self {
        Self {
            transcript: TranscriptState::new(),
            editor: EditorState::new(),
            viewport: ViewportState::new(),
            overlays: OverlayState::new(),
            running: false,
            interrupt_armed_ms: None,
            compressing: false,
            retrying: None,
            tool_progress: None,
            turn_started_ms: None,
            frame: 0,
            dirty: true,
            pending_title: None,
            should_quit: false,
            status: Status::default(),
        }
    }

    // ==================== 只读视图（给 view / mod 用） ====================

    /// 「Esc 已按过一次，等第二次确认取消回合」（产品 PC）
    ///
    /// 过窗即失效 —— 不靠 `tick` 清理也能得出正确结论（`tick` 只负责让 footer 不再显示提示）。
    pub(crate) fn interrupt_armed(&self) -> bool {
        self.interrupt_armed_ms
            .is_some_and(|t| virlen_core::telemetry::now_ms() - t <= INTERRUPT_ARM_MS)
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
    /// 本回合已用时（未在跑时为 `None`）
    pub(crate) fn elapsed_ms(&self) -> Option<i64> {
        self.turn_started_ms
            .map(|t| (virlen_core::telemetry::now_ms() - t).max(0))
    }
    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }

    // ==================== 过程态：重试 / 参数累积（项目 A / B） ====================

    /// 重试速标文案（`budget` = 可用的显示列数；不够就逐级降级，仍不够则不画）
    pub(crate) fn retry_text(&self, budget: u16) -> Option<String> {
        let r = self.retrying.as_ref()?;
        retry_label(r.attempt, r.max, r.remaining_ms(virlen_core::telemetry::now_ms()), budget)
    }

    /// 工具参数累积的文案（与重试同理，按宽度预算降级）
    pub(crate) fn progress_text(&self, budget: u16) -> Option<String> {
        let p = self.tool_progress.as_ref()?;
        progress_label(&p.name, p.chars, budget)
    }

    /// 重试中的错误原文（`/status` 等诊断出口用；footer 不放 —— 它可能带换行）
    #[allow(dead_code)] // 状态已经存着，展示面留给下一轮的诊断命令
    pub(crate) fn retry_error(&self) -> Option<&str> {
        self.retrying.as_ref().map(|r| r.error.as_str())
    }

    // ==================== 窗口标题（PJ） ====================

    /// 取走「要写进窗口标题」的文本（TUI 线程用 `term::set_title` 写出）
    pub(crate) fn take_title(&mut self) -> Option<String> {
        self.pending_title.take()
    }

    /// 标题底座：`virlen · <会话标题>`（启动 / 切会话时用）
    pub(crate) fn base_title(&self) -> String {
        let t = self.status.title.trim();
        let name = if t.is_empty() { "新会话" } else { t };
        format!("virlen · {}", preview(name, 40))
    }

    /// 置「要改窗口标题」（下一次 TUI 线程取走即写）
    pub(crate) fn show_title(&mut self, title: impl Into<String>) {
        self.pending_title = Some(title.into());
    }
    pub(crate) fn tool_tail(&self) -> &str {
        &self.transcript.tool_tail
    }
    pub(crate) fn clear_dirty(&mut self) {
        self.dirty = false;
    }
    pub(crate) fn is_dirty(&self) -> bool {
        self.dirty
    }

    // ==================== 回合时钟（spinner / 已用时） ====================

    /// spinner / 计时用：只在有回合在跑时推进帧号
    ///
    /// 不置 `dirty`：重绘的「时机」由调用方按 `100ms` 节流决定（这里置 dirty 会变成
    /// 「每轮都画」= 无节制重绘）。
    pub(crate) fn tick(&mut self) {
        // 「再按一次 Esc」的提示过了窗口就得收起来 —— 不靠按键触发（用户可能就一直不动了）
        if self.interrupt_armed_ms.is_some() && !self.interrupt_armed() {
            self.interrupt_armed_ms = None;
            self.dirty = true;
        }
        if self.busy() {
            self.frame = self.frame.wrapping_add(1);
        }
    }
}

// ==================== 展示口径（多处共用，只许一份） ====================

/// 计数的人类可读形态：`<1000` 原样，否则 `1.2k`
///
/// 单一源：工具结果行（`ok · 1.2k 字符`）与 footer 的「正在写入（1.2k 字符）」必须是同一口径，
/// 否则同一个数在两行会显示成两个样子。
pub(crate) fn count(n: u64) -> String {
    if n < 1000 {
        n.to_string()
    } else {
        format!("{:.1}k", n as f64 / 1000.0)
    }
}

/// 一段耗时的短形态（工具行 detail 用）——最长 6 列：`0.4s` / `12s` / `1m02s` / `3h07m`
///
/// 为什么不写「4200ms」：工具行右侧还要放字符数与差异统计，detail 一宽就折行。
pub(crate) fn elapsed_text(ms: u64) -> String {
    if ms < 10_000 {
        // 10 秒以内给一位小数（`4.2s`）：多工具回合里差别就在几百毫秒，
        // 但整秒时不写「1.0s」（多一位没信息量的字）
        if ms.is_multiple_of(1000) {
            format!("{}s", ms / 1000)
        } else {
            format!("{:.1}s", ms as f64 / 1000.0)
        }
    } else if ms < 60_000 {
        format!("{}s", ms / 1000)
    } else if ms < 3_600_000 {
        let s = ms / 1000;
        format!("{}m{:02}s", s / 60, s % 60)
    } else {
        let m = ms / 60_000;
        format!("{}h{:02}m", m / 60, m % 60)
    }
}

/// 文本在给定列数内放得下吗（CJK 按 2 列算）
fn fits_in(s: &str, budget: u16) -> bool {
    UnicodeWidthStr::width(s) <= usize::from(budget)
}

/// 重试横幅的三级宽度降级（纯函数）：全形 → 短形 → 不画
///
/// 为何不截断：footer 这一行是**撑满宽度**的，截断会把「（3s 后）」砍成半个括号 ——
/// 而全角括号正是为了在撑满行里宽度确定（见 `view/mod.rs` 约定 #3）。
/// 剩余时间**向上取整到秒**：还剩 0.3s 时显示「1s 后」比「0s 后」诚实。
pub(crate) fn retry_label(attempt: u32, max: u32, remaining_ms: i64, budget: u16) -> Option<String> {
    let full = if remaining_ms > 0 {
        format!(
            "正在重试 {attempt}/{max}（{}s 后）",
            (remaining_ms + 999) / 1000
        )
    } else {
        format!("正在重试 {attempt}/{max}")
    };
    if fits_in(&full, budget) {
        return Some(full);
    }
    let short = format!("重试 {attempt}/{max}");
    fits_in(&short, budget).then_some(short)
}

/// 工具参数累积的两级降级：`正在写入 edit_file（1.2k 字符）` → `edit_file 1.2k`
pub(crate) fn progress_label(name: &str, chars: u64, budget: u16) -> Option<String> {
    let full = format!("正在写入 {name}（{} 字符）", count(chars));
    if fits_in(&full, budget) {
        return Some(full);
    }
    let short = format!("{name} {}", count(chars));
    fits_in(&short, budget).then_some(short)
}

#[cfg(test)]
mod tests;
