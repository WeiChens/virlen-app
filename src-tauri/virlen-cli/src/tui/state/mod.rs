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
pub(crate) mod panel;

pub(crate) use self::line::*;
pub(crate) use self::panel::{PanelGroup, PanelItem, PanelList, PanelRow, PickerAction};

use crate::session_rt::ModelGroup;
use crate::tui::commands::Slash;
use crate::tui::commands::{self as cmd};
use ratatui::layout::Rect;
use ratatui::text::Line;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet, VecDeque};
use unicode_width::UnicodeWidthChar;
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
}

/// 一个可点区域（**渲染期**由 `view` 登记，点击时反查）
///
/// 为什么要「登记」而不是「点击时重算布局」：坐标是排版的结果（间距 / 折行 / 居中都在渲染期
/// 才知道），在点击处理里重算一遍等于把同一套排版写两处 —— 迟早会对不上，而且对不上时只是
/// 「点了没反应」，从屏幕上看不出任何异常。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClickArea {
    pub(crate) rect: Rect,
    pub(crate) target: ClickTarget,
}

/// 点击能干什么（加一种就加一个分支 + 一个登记点）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ClickTarget {
    /// 输入块元信息行的模型名 → 打开 `/model` 面板（键盘等价物就是敲 `/model`）
    Model,
    /// 输入块元信息行的**推理强度** → 打开强度面板（键盘等价物：暂无独立命令）
    Effort,
    /// 面板里的第 N 个候选 → 高亮到该行并确认（点哪儿就是选哪儿）
    PickerRow(usize),
    /// 面板里的第 N 个**分组头** → 折叠 / 展开
    PickerGroup(usize),
    /// 侧边栏里的第 N 条会话 → 切过去（下标指向 `UiState::sessions`）
    SessionRow(usize),
    /// 侧边栏底部「新建会话」→ 与 `/new` 同一条链
    NewSession,
    /// 输入块**面板外**上方那一行右边的「跳转到底部」→ 回到底部并恢复跟随（滚上去之后的唯一入口）
    JumpToBottom,
}

/// 消息区的鼠标选区（**终端格坐标**，两端都含）
///
/// 为什么存屏幕坐标而不是「第几行第几个字」：选区是**屏幕上**的动作，用户拖的就是格子，
/// 而折行 / markdown 精简 / 工具行图标都只在渲染后才知道。代价是内容一变坐标就失效 ——
/// 所以任何按键与滚动都会把它清掉，而复制读的也是**同一帧**的文本快照（`UiState::screen`），
/// 「选中什么」与「复制到什么」不可能分叉。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Selection {
    anchor: (u16, u16),
    head: (u16, u16),
}

impl Selection {
    /// 规范成「从上到下、从左到右」的两端（反着拖也是同一个选区）
    pub(crate) fn ordered(self) -> ((u16, u16), (u16, u16)) {
        let (a, b) = (self.anchor, self.head);
        if (a.1, a.0) <= (b.1, b.0) {
            (a, b)
        } else {
            (b, a)
        }
    }

    /// 空选区（按下没拖动 = 单击，不该复制任何东西）
    pub(crate) fn is_empty(self) -> bool {
        self.anchor == self.head
    }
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
    /// 写一项设置（`session_rt::settings::save_setting`：落库 → 同步内存快照 / 装配快照）
    ///
    /// `value` 已是定型好的 JSON（面板选中即用）；`/settings <键> <值>` 那条路径的文本解析
    /// 在 `app` 里做（它才知道错误该怎么呈现）。
    SetSetting { key: String, value: Value },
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

/// 会话的推理强度（口语里的「模型强度」）—— 输入块元信息行显示 + 点击切换
///
/// 三层值，优先级从高到低：会话覆盖（`session.params.reasoningEffort`，用户选的）
/// > Provider 默认（`app_settings.providers[].reasoningEffort`）> 没有（不发送该字段）。
///
/// 为什么要把「会话覆盖」与「Provider 默认」分开存：面板要用它们分别标「当前」与「跟随默认」，
/// 而只留一个生效值就分不出「用户主动选了 high」还是「本来默认就是 high」。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Effort {
    current: Option<String>,
    default: String,
    levels: Vec<String>,
}

impl Effort {
    pub(crate) fn new(current: Option<String>, default: String, levels: Vec<String>) -> Self {
        Self {
            current,
            default,
            levels,
        }
    }

    /// 生效值（会话覆盖 > Provider 默认）
    pub(crate) fn effective(&self) -> Option<&str> {
        self.current
            .as_deref()
            .or(Some(self.default.as_str()).filter(|s| !s.is_empty()))
    }

    pub(crate) fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// 该 Provider 声明的档位（空 = 不支持推理强度，面板不开）
    pub(crate) fn levels(&self) -> &[String] {
        &self.levels
    }

    /// Provider 的默认值（可能是空串）
    pub(crate) fn default_value(&self) -> &str {
        &self.default
    }

    /// 输入块元信息行上的短标签：`高` / `高 (默认)` / `-`
    pub(crate) fn label(&self) -> String {
        match self.effective() {
            Some(v) if self.current.is_some() => crate::session_rt::effort_label(v).to_string(),
            Some(v) => format!("{} (默认)", crate::session_rt::effort_label(v)),
            None => "-".to_string(),
        }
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

/// TUI **本地**选择面板（压缩方式 / 切换会话 / 模型 / 设置 / 推理强度）
///
/// 为什么复用不了 [`Interaction`]：那是**引擎发起**的交互（必须回执 `request_id`），
/// 且它的选择类交互是「行输入序号 / 文本」。压缩方式是 TUI 自己发起的，要的是与授权面板
/// 同款的**显式选择器**（↑↓ + Enter）—— 不经过桥、也不需要回执。
///
/// 列表本体全在 [`PanelList`]（分组 / 折叠 / 过滤 / 高亮），这里只多一个「这个面板是干什么的」。
#[derive(Debug, Clone)]
pub(crate) struct Picker {
    pub(crate) purpose: PickerPurpose,
    pub(crate) list: PanelList,
}

/// 面板用途 —— 它同时是**标题的唯一来源**（加一种用途就只改这里）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PickerPurpose {
    CompressMode,
    /// 切换会话（`/sessions`）
    Sessions,
    /// 切换模型（`/model`）
    Model,
    /// 推理强度（输入块里点「强度」）
    Effort,
    /// 设置清单（`/settings`）
    Settings,
    /// 某一项设置的取值（`/settings` 面板里的第二级；参数是设置键）
    SettingValue(&'static str),
}

impl PickerPurpose {
    /// 面板标题
    ///
    /// 返回 `String`（而不是 `&'static str`）：设置面板的标题要带项名（`设置：沙盒模式`）。
    pub(crate) fn title(self) -> String {
        match self {
            Self::CompressMode => "压缩上下文：选择方式".to_string(),
            Self::Sessions => "切换会话：最近使用".to_string(),
            Self::Model => "切换模型：全部 Provider".to_string(),
            Self::Effort => "推理强度：模型思考档位".to_string(),
            Self::Settings => "设置：与桌面端共享 app_settings".to_string(),
            Self::SettingValue(key) => match crate::session_rt::setting_by_key(key) {
                Some(d) => format!("设置：{}", d.label),
                None => "设置".to_string(),
            },
        }
    }

    /// 取消时的回显（几种面板取消的东西不一样，写错会让人以为「刚才压缩被取消了」）
    pub(crate) fn cancel_line(self) -> &'static str {
        match self {
            Self::CompressMode => "→ 已取消压缩",
            Self::Sessions => "→ 已取消切换会话",
            Self::Model => "→ 已取消切换模型",
            Self::Effort => "→ 已取消切换推理强度",
            Self::Settings => "→ 已关闭设置",
            Self::SettingValue(_) => "→ 已取消修改",
        }
    }

    /// 这个面板接受输入过滤（顶部搜索行）
    pub(crate) fn filterable(self) -> bool {
        matches!(self, Self::Model)
    }
}

impl Picker {
    /// 上下移动（两端停在原地，不回绕）：误触不会直接跳到另一端
    pub(crate) fn moved(&self, delta: isize) -> usize {
        self.list.moved(delta)
    }

    /// 当前高亮项（不可见时 `None`，见 [`PanelList::selected`]）
    pub(crate) fn selected(&self) -> Option<&PanelItem> {
        self.list.selected()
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
    /// 面板里的完整一行（`标题 | 时间 | 模型 | 当前`）
    pub(crate) label: String,
    /// 侧边栏用的短标题（只有标题：26 列放不下时间 / 模型）
    pub(crate) title: String,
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
    /// 配置快照（`/settings` 面板用；`app` 从 `app_settings` 读好经 `UiEvent::Settings` 下发）
    ///
    /// 只存「库里有什么」：缺的键 = 用默认值（显示成「默认」），不在这里补一份默认值表
    /// （唯一源在 `session_rt::settings::SETTINGS`）。
    settings: Map<String, Value>,
    /// 侧边栏的会话清单（`app` 读库后经 `UiEvent::SessionList` 下发；下标即点击目标）
    sessions: Vec<SessionChoice>,
    /// 侧边栏会话清单的滚动起点（`0` = 从最新的开始；单位 = 条）
    ///
    /// 上界由 `view` 每帧钳（`clamp_sessions_scroll`）：只有渲染时才知道侧边栏多高、
    /// 能放几条 —— 状态机不猜容量，与消息区滚动的 `scroll` / `max_scroll` 同一口径。
    sessions_scroll: u16,
    /// 上一帧侧边栏的矩形（滚轮分流用：指针在不在侧边栏上）
    ///
    /// 与可点区域同理：区域是**渲染的产物**（宽终端才画、高度由布局定），
    /// 状态机只能拿到渲染期登记的那份，不能自己算。
    sidebar: Option<Rect>,
    /// 当前会话的推理强度（会话覆盖 / Provider 默认 / 档位）
    effort: Effort,

    /// transcript 的**内容版本**（每来一个事件就推进）—— 渲染缓存靠它失效，见 [`RowsCache`]
    rev: u64,
    /// transcript 行缓存（宽度 / 版本 / spinner 帧任一变化才重排）
    rows: Option<RowsCache>,
    /// 真正重排过多少次（只被回归用例的访问器读；发布构建里只写不读，不占任何东西）
    rows_builds: u64,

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
    /// 上一帧算出的可滚动上界（= 内容行数 - 可见行数）—— **只有 `view` 知道**
    ///
    /// 状态机靠它判「已经滑到最顶上了」（`scroll >= max_scroll`）—— 那是「该回补更早历史」的信号。
    max_scroll: u16,
    /// transcript 顶部之前还有更早的历史没加载
    history_more: bool,
    /// 已经发过一次「加载更早」的请求、结果还没回来（防止滚轮连击发一堆）
    history_loading: bool,
    /// 「该回补一页更早了」—— 由滚轮 / 渲染补屏置位，TUI 线程取走后发
    /// [`Action::LoadOlderHistory`]（见 [`Self::take_history_request`]）
    history_wanted: bool,
    /// 本帧登记的可点区域（`view` 渲染时先清后填，点击时反查；见 [`ClickArea`]）
    clicks: Vec<ClickArea>,
    /// 消息区的鼠标选区（`None` = 没有选区）
    sel: Option<Selection>,
    /// 上一帧消息区的矩形（选区的坐标系；没画消息区时是 `None`）
    zone: Option<Rect>,
    /// 上一帧消息区的**逐行纯文本**（复制就从这里裁 —— 与屏幕上看到的完全同一份）
    screen: Vec<String>,
    /// footer 上的「已复制 N 字符」（下一次按键就清掉）
    copy_notice: Option<String>,
    /// 斜杠命令补全浮层
    completion: CompletionState,
    /// transcript 区域的可见行数（PgUp/PgDn 的步长；由渲染前的 `set_view_rows` 下发）
    view_rows: u16,
    pub status: Status,
}

/// transcript 的**渲染缓存**（每帧重排整段对话是「滚动卡顿」的真因）
///
/// 为什么要缓存：`rows::build` 会把每条助手消息重新跑一遍 markdown 解析、把每个用户块重新折行；
/// 再加上 `Paragraph` 自己还要把全部行折行两遍（一次 `line_count` 找总高、一次 `render` 从顶部
/// 数到滚动位置）。这些开销都是 **O(整段 transcript)**，与「屏幕上看得到几行」无关 ——
/// transcript 上限是 3000 条 `OutLine`，一帧就是几十毫秒级，滚轮每格都重绘一次，手感就是卡。
///
/// 缓存后：内容/宽度不变时（纯滚动、纯 spinner 帧）一帧只算 **O(可见行)**；
/// 内容变了才重排一次（构建 + [`rows::measure`] 的每行高度）。
///
/// 失效口径（三项都要对得上）：
/// * `width`：折行只在该宽度下成立；
/// * `rev`：transcript 的内容版本（[`UiState::touch`] 推进）；
/// * `spin`：只当**存在运行中的工具行**时才参与（工具行的 spinner 图标按帧号转）。
#[derive(Debug)]
pub(crate) struct RowsCache {
    width: u16,
    rev: u64,
    spin: u64,
    /// 逻辑行（未折行；`Paragraph` 的 `Wrap` 负责折）
    pub(crate) lines: Vec<Line<'static>>,
    /// 每行折行后高度的前缀和：`prefix[i]` = 前 i 行的视觉行数合计（`len == lines.len() + 1`）
    prefix: Vec<u32>,
}

impl RowsCache {
    /// 整段内容的视觉行数（折行后）
    pub(crate) fn total(&self) -> u16 {
        let total = self.prefix.last().copied().unwrap_or(0);
        u16::try_from(total).unwrap_or(u16::MAX)
    }

    /// 从「距顶部第 `offset` 个视觉行」开始、能铺满 `height` 行的那一小段
    ///
    /// 返回 `(切片, 切片内还要跳过的行数)`：把切片交给 `Paragraph` 时只需再往下滚几行，
    /// 折行只发生在被切成头尾的那两行上 —— 这就是「一帧只算可见部分」的全部机制。
    pub(crate) fn slice(&self, offset: u16, height: u16) -> (&[Line<'static>], u16) {
        if self.lines.is_empty() {
            return (&[], 0);
        }
        let offset = u32::from(offset);
        // 定位「覆盖第 offset 行」的逻辑行（正好落在边界上就从它开始）
        let start = match self.prefix.binary_search(&offset) {
            Ok(i) => i.min(self.lines.len() - 1),
            Err(i) => i.saturating_sub(1),
        };
        let inner = offset.saturating_sub(self.prefix[start]);
        // 结尾再多带一行，避免最后一行只露出一半时留白
        let want = offset.saturating_add(u32::from(height.max(1))).saturating_add(1);
        let end = match self.prefix.binary_search(&want) {
            Ok(i) => (i + 1).min(self.lines.len()),
            Err(i) => i.min(self.lines.len()),
        };
        let end = end.max(start + 1).min(self.lines.len());
        (
            &self.lines[start..end],
            u16::try_from(inner).unwrap_or(u16::MAX),
        )
    }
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
            settings: Map::new(),
            sessions: Vec::new(),
            sessions_scroll: 0,
            sidebar: None,
            effort: Effort::default(),
            rev: 0,
            rows: None,
            rows_builds: 0,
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
            max_scroll: 0,
            history_more: false,
            history_loading: false,
            history_wanted: false,
            clicks: Vec::new(),
            sel: None,
            zone: None,
            screen: Vec::new(),
            copy_notice: None,
            completion: CompletionState::default(),
            view_rows: 20,
            status: Status::default(),
        }
    }

    // ==================== 只读视图（给 view / mod 用） ====================

    pub(crate) fn transcript(&self) -> &[OutLine] {
        &self.transcript
    }

    /// 本帧要画的 transcript 行（必要时重排并缓存）—— `view` 每帧调一次
    ///
    /// 三件事：① 判断缓存是否过期（宽度 / 内容版本 / spinner 帧）；② 过期才重排（`rows::build`
    /// + 每行折行高度）；③ 把缓存借出去。纯滚动帧走到这里只是做几次比较。
    pub(crate) fn transcript_rows(&mut self, width: u16) -> &RowsCache {
        // 工具行的 spinner 图标按帧号转：**只有存在运行中的工具行时**帧号才应该参与失效
        // （否则空闲时每 100ms 就白重排一次整段对话）
        let spin = if self
            .transcript
            .iter()
            .any(|l| l.kind == LineKind::Tool)
        {
            self.frame
        } else {
            0
        };
        let stale = match self.rows.as_ref() {
            Some(c) => c.width != width || c.rev != self.rev || c.spin != spin,
            None => true,
        };
        if stale {
            let lines = crate::tui::view::rows::build(self, width);
            let prefix = crate::tui::view::rows::measure(&lines, width);
            self.rows = Some(RowsCache {
                width,
                rev: self.rev,
                spin,
                lines,
                prefix,
            });
            self.rows_builds += 1;
        }
        self.rows.as_ref().expect("上面刚填好")
    }

    /// 已经构建好的行缓存（`transcript_rows` 之后必然有；没画过一帧时是 `None`）
    pub(crate) fn rows_cache(&self) -> Option<&RowsCache> {
        self.rows.as_ref()
    }

    /// 真正重排过多少次（仅测试；见字段上的说明）
    #[cfg(test)]
    pub(crate) fn rows_builds(&self) -> u64 {
        self.rows_builds
    }

    /// transcript 内容变了：推进版本号让行缓存失效
    ///
    /// 只在**内容写入点**调（事件处理入口与写入方法）—— `tick` / 滚动 / 改输入框都不能调，
    /// 否则缓存就永远不会命中。
    fn touch(&mut self) {
        self.rev = self.rev.wrapping_add(1);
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
    /// 侧边栏的会话清单（点击目标的下标就是这里的下标）
    pub(crate) fn sessions(&self) -> &[SessionChoice] {
        &self.sessions
    }
    /// 侧边栏会话清单的滚动起点（0 = 从最新的开始）
    pub(crate) fn sessions_scroll(&self) -> u16 {
        self.sessions_scroll
    }
    /// 上一帧侧边栏的矩形（没画侧边栏时 `None`）
    pub(crate) fn sidebar_zone(&self) -> Option<Rect> {
        self.sidebar
    }
    /// 当前会话的推理强度（输入块元信息行 / 强度面板读它）
    pub(crate) fn effort(&self) -> &Effort {
        &self.effort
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
    /// transcript 顶部之前还有更早的历史没加载（顶部提示行与「正在加载」态都读它）
    pub(crate) fn history_more(&self) -> bool {
        self.history_more
    }
    /// 正在等更早历史的结果（TUI 线程已发请求、`HistoryPrepended` 还没回来）
    pub(crate) fn history_loading(&self) -> bool {
        self.history_loading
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
        // 内容跟着走了，屏幕坐标上的选区就失效了
        self.clear_selection();
        let next = i32::from(self.scroll).saturating_add(delta);
        self.scroll = next.clamp(0, i32::from(u16::MAX)) as u16;
        self.dirty = true;
        // 已经滑到最顶上还要继续往上 → 该回补更早的历史了（`max_scroll` 由渲染期下发）
        if delta > 0 && self.scroll >= self.max_scroll {
            self.need_history();
        }
    }

    /// 一整页（PgUp / PgDn）
    pub(crate) fn scroll_page(&mut self, up: bool) {
        let step = i32::from(self.view_rows.saturating_sub(1).max(1));
        self.scroll_by(if up { step } else { -step });
    }

    /// 把 `scroll` 收敛到「当前内容的真实上界」（`max_scroll` 由 `view` 按换行后的行数算出）。
    ///
    /// 不收敛会留下一个很难自查的现象：往上冲过头后 `scroll` 大于内容高度，而 `view` 只是把它钳住
    /// 显示 —— 于是往回滚的前 N 次「毫无反应」，用户会认定滚轮坏了。滚轮的连击（一次 spin 十几格）
    /// 让这件事从「理论上」变成「随便就能触发」，所以每帧自愈一次。
    ///
    /// 顺手把上界记下来：`scroll >= max_scroll` 就是「已经在顶上」（回补更早历史的触发条件之一）。
    ///
    /// ⚠️ **不置 dirty**：这是渲染期的自愈，置 dirty 等于每帧都申请下一帧（空转掉 CPU）。
    pub(crate) fn clamp_scroll(&mut self, max_scroll: u16) {
        self.max_scroll = max_scroll;
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
    }

    /// 标记「该回补一页更早的历史」（渲染补屏 / 滑到顶时调）
    ///
    /// 同时受三个约束：没有更早的了 / 已经有一页在路上 / 已经攒了一个待发请求 —— 三者任一都不重复发。
    /// **不置 dirty**：置了就是每帧申请下一帧（加载中的 spinning）。
    pub(crate) fn need_history(&mut self) {
        if self.history_more && !self.history_loading && !self.history_wanted {
            self.history_wanted = true;
        }
    }

    /// TUI 线程取「回补更早历史」的待发请求（取到就进入「加载中」，`HistoryPrepended` 回来才解除）
    pub(crate) fn take_history_request(&mut self) -> Option<Action> {
        if !self.history_wanted {
            return None;
        }
        self.history_wanted = false;
        self.history_loading = true;
        // 顶部提示行会从「上滚加载」变成「正在加载」—— 行缓存靠 `rev` 失效，
        // 这里改动的是**渲染内容**（不是纯滚动状态），所以必须推进版本号
        self.touch();
        Some(Action::LoadOlderHistory)
    }

    /// 侧边栏会话清单滚动（`delta > 0` = 往更早的会话看）
    ///
    /// 一格 **2 条**（消息区是 3 行）：清单条目短、但一条就是一个会话，一格 1 条在大列表里太磨人，
    /// 3 条又容易错过想找的那条。
    pub(crate) fn scroll_sessions(&mut self, delta: i32) {
        let next = i32::from(self.sessions_scroll).saturating_add(delta);
        self.sessions_scroll = next.clamp(0, i32::from(u16::MAX)) as u16;
        self.dirty = true;
    }

    /// 把会话清单的滚动起点收敛到真上界（`len - 可见条数`，由 `view` 算）。
    ///
    /// 与 `clamp_scroll` 同理：会话被切走 / 终端变高后旧起点会变成「滚过头」，
    /// 不收敛的话往回滚前几次屏幕不动。⚠️ **不置 dirty**（渲染期自愈）。
    pub(crate) fn clamp_sessions_scroll(&mut self, max_start: u16) {
        if self.sessions_scroll > max_start {
            self.sessions_scroll = max_start;
        }
    }

    /// 渲染期：登记本帧侧边栏的矩形（`view::render` 开头清 `None`，`sidebar::render` 填）
    ///
    /// **不置 dirty**：与 `clear_clicks` 同理，这是渲染期的事。
    pub(crate) fn set_sidebar_zone(&mut self, rect: Option<Rect>) {
        self.sidebar = rect;
    }

    // ==================== 可点区域（鼠标点击） ====================

    /// 渲染期：清空上一帧的可点区域（`view::render` 开头调一次）
    ///
    /// **不置 dirty**：这是渲染期的事，置 dirty 等于每帧都申请下一帧。
    pub(crate) fn clear_clicks(&mut self) {
        self.clicks.clear();
    }

    /// 渲染期：登记一个可点区域（后登记者优先 —— 与「后画的东西在上面」一致）
    pub(crate) fn add_click(&mut self, rect: Rect, target: ClickTarget) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        self.clicks.push(ClickArea { rect, target });
    }

    /// 点击落在哪个目标上（终端格坐标；没有就 `None`）
    pub(crate) fn click_at(&self, column: u16, row: u16) -> Option<ClickTarget> {
        self.clicks
            .iter()
            .rev()
            .find(|a| {
                let r = a.rect;
                column >= r.x && column < r.right() && row >= r.y && row < r.bottom()
            })
            .map(|a| a.target)
    }

    /// 回到底部（跟随新内容）
    pub(crate) fn scroll_to_bottom(&mut self) {
        self.scroll = 0;
        // 内容动了，屏幕坐标就对不上了（选区也跟着失效）
        self.clear_selection();
        self.dirty = true;
    }

    // ==================== 消息区选区（鼠标拖动复制） ====================

    /// 渲染期：清空上一帧的消息区（`view::render` 开头调一次）
    ///
    /// **不置 dirty**：与 `clear_clicks` 同理，这是渲染期的事。
    pub(crate) fn clear_transcript_view(&mut self) {
        self.zone = None;
        self.screen.clear();
    }

    /// 渲染期：登记本帧消息区的矩形 + 逐行文本快照
    ///
    /// 文本快照每帧都拓（不是「有选区才拓」）：拖动与抬起可能落在**同一个**事件批次里
    /// （中间一帧都没画），只按需拓就会「拉得很快 → 什么都没复制到」。
    /// **不置 dirty**：渲染期的事，置 dirty 等于每帧都申请下一帧。
    pub(crate) fn set_transcript_view(&mut self, zone: Rect, rows: Vec<String>) {
        self.zone = Some(zone);
        self.screen = rows;
    }

    /// 当前选区（已规范成「起点、终点」，两端都含）—— 空选区（单击）返回 `None`
    pub(crate) fn selection(&self) -> Option<((u16, u16), (u16, u16))> {
        let sel = self.sel?;
        if sel.is_empty() {
            return None;
        }
        Some(sel.ordered())
    }

    /// footer 上的「已复制 N 字符」（下一次按键清掉）
    pub(crate) fn copy_notice(&self) -> Option<&str> {
        self.copy_notice.as_deref()
    }

    /// 左键按下：落在消息区里 = 选区起点；否则清掉旧选区
    fn begin_selection(&mut self, column: u16, row: u16) {
        let Some(zone) = self.zone else {
            self.clear_selection();
            return;
        };
        let inside = column >= zone.x
            && column < zone.right()
            && row >= zone.y
            && row < zone.bottom();
        if !inside {
            self.clear_selection();
            return;
        }
        let p = (column, row);
        self.sel = Some(Selection { anchor: p, head: p });
        self.dirty = true;
    }

    /// 拖动：把终点挪到指针处（拖出消息区就贴到边上，不会选到输入框里去）
    fn extend_selection(&mut self, column: u16, row: u16) {
        let (Some(sel), Some(zone)) = (self.sel, self.zone) else {
            return;
        };
        let head = (
            column.clamp(zone.x, zone.right().saturating_sub(1)),
            row.clamp(zone.y, zone.bottom().saturating_sub(1)),
        );
        if sel.head == head {
            return;
        }
        self.sel = Some(Selection { head, ..sel });
        self.dirty = true;
    }

    /// 松开左键：有非空选区就复制（opencode 的 copy-on-release）；选区留着（下一次按键才清）
    fn finish_selection(&mut self) {
        if self.sel.is_none_or(Selection::is_empty) {
            return;
        }
        let Some(text) = self.selected_text() else {
            return;
        };
        self.copy_notice = Some(format!("已复制 {} 字符", text.chars().count()));
        self.pending_clip = Some(text);
        self.dirty = true;
    }

    /// 清掉选区（内容 / 滚动 / 打字一变，屏幕坐标就失效了）
    fn clear_selection(&mut self) {
        if self.sel.take().is_some() {
            self.dirty = true;
        }
    }

    /// 选区里的文本（从上一帧的**屏幕快照**里裁）
    ///
    /// 为什么不从 `transcript` 拼：屏幕上看到的是折行、markdown 精简、工具行图标之后的**结果**，
    /// 而用户拖的就是那块格子；从数据模型拼会与眼前不一致（例如 `**粗体**` 在屏幕上是粗体，
    /// 在模型里带星号）。
    fn selected_text(&self) -> Option<String> {
        let ((x0, y0), (x1, y1)) = self.selection()?;
        let zone = self.zone?;
        let mut out: Vec<String> = Vec::new();
        for y in y0..=y1 {
            let idx = usize::from(y.saturating_sub(zone.y));
            let Some(row) = self.screen.get(idx) else {
                // 快照比选区短（刚切了会话 / 刚画到一半）——宁可不复制，也不猜内容
                return None;
            };
            let from = if y == y0 {
                x0.saturating_sub(zone.x)
            } else {
                // 中间那些行从**行首**读起（只按起始列裁会把每行都切掉开头）
                0
            };
            let to = if y == y1 {
                x1.saturating_sub(zone.x)
            } else {
                zone.width.saturating_sub(1)
            };
            let line = slice_columns(row, from, to);
            out.push(strip_block_bar(line.trim_end()).to_string());
        }
        // 首尾的空白行不算内容（拖到块与块之间的空行、或短文本右侧的空白区上很常见）
        while out.last().is_some_and(|l| l.trim().is_empty()) {
            out.pop();
        }
        while out.first().is_some_and(|l| l.trim().is_empty()) {
            out.remove(0);
        }
        let text = out.join("\n");
        (!text.trim().is_empty()).then_some(text)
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

    /// transcript 整块换掉（切会话）：只留新会话的历史窗口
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

    /// 一页更早的历史插到**顶部**（上滑回补）。
    ///
    /// 两件事必须一起做：
    /// 1. 按 id 记的两张下标表**整体右移** —— 它们是 transcript 的绝对位置，前插会让它们全部错位
    ///    （症状：流式正文写进历史里、工具图标翻错行）；
    /// 2. **不能 trim**：这段是用户主动要看的，刚加载就被裁掉等于白读（超越上限时交给下一次 `push`）。
    ///
    /// 视图不需要额外锚定：`scroll` 是「距底部的行数」，前插只让内容变高，可见区域自然停在原处。
    fn prepend_transcript(&mut self, lines: Vec<OutLine>) {
        let n = lines.len();
        if n == 0 {
            return;
        }
        for map in [&mut self.assistant_blocks, &mut self.tool_rows] {
            for i in map.values_mut() {
                *i += n;
            }
        }
        self.transcript.splice(0..0, lines);
        self.dirty = true;
    }

    // ==================== 本地选择面板 ====================

    /// 打开「切换会话」选择面板（`/sessions` 不带参数时）—— 唯一的构造入口
    ///
    /// 初始高亮当前会话（列表里没有它就高亮第一条 = 最近使用的那条）。
    pub(crate) fn open_session_picker(&mut self, choices: Vec<SessionChoice>) {
        let index = choices.iter().position(|c| c.current).unwrap_or(0);
        let items = choices
            .into_iter()
            .map(|c| PanelItem {
                label: c.label,
                group: 0,
                action: PickerAction::SwitchSession(c.id),
            })
            .collect();
        self.picker = Some(Picker {
            purpose: PickerPurpose::Sessions,
            list: PanelList::flat(items, index),
        });
    }

    /// 打开「切换模型」选择面板（`/model` 不带参数）—— 唯一的构造入口
    ///
    /// 候选来自 `Resources::model_groups`（**全部 Provider**，`app` 下发），与 `--provider/--model`
    /// 的校验同一份数据 ——「命令行能指定的」与「界面里能切到的」不会分叉。
    ///
    /// 两处默认行为是刻意的：
    /// * **只展开当前 Provider 那一组**（Provider 一多，全展开就是几十行，得先滚一遍才能看到自己那档）；
    /// * 顶部带搜索：输入即筛（**搜索时忽略折叠**，否则「搜到了却看不见」）。
    pub(crate) fn open_model_picker(&mut self, groups: Vec<ModelGroup>, current: &str) {
        let mut labels = Vec::new();
        let mut items = Vec::new();
        for g in &groups {
            let gi = labels.len();
            labels.push(PanelGroup {
                label: if g.label.trim().is_empty() {
                    g.provider_id.clone()
                } else {
                    g.label.clone()
                },
                current: g.current,
            });
            for m in &g.models {
                items.push(PanelItem {
                    label: if g.current && m == current {
                        format!("{m}（当前）")
                    } else {
                        m.clone()
                    },
                    group: gi,
                    action: PickerAction::SwitchModel {
                        provider_id: g.provider_id.clone(),
                        model: m.clone(),
                    },
                });
            }
        }
        if items.is_empty() {
            // 空面板会让用户只能按 Esc，不如说清楚为什么（与 `/model` 的清单文本同一口径）
            self.push(OutLine::new(
                LineKind::Notice,
                "没有可选模型（app_settings.providers 里没配置 models）：用 `virlen-cli provider edit` 补上"
                    .to_string(),
            ));
            return;
        }
        let index = items
            .iter()
            .position(|it| matches!(&it.action, PickerAction::SwitchModel { provider_id, model }
                if model == current && groups.iter().any(|g| g.current && &g.provider_id == provider_id)))
            .unwrap_or(0);
        // 只展开「当前模型所在的那一组」；找不到当前组时全部展开（否则面板一打开是空的）
        let keep = items.get(index).map(|it| it.group);
        let mut list = PanelList::grouped(labels, items, index);
        if keep.is_some() {
            list.collapse_all_but(keep);
        }
        let list = list.filterable(PickerPurpose::Model.filterable());
        self.picker = Some(Picker {
            purpose: PickerPurpose::Model,
            list,
        });
    }

    /// 打开「推理强度」面板（点输入块元信息行里的「强度」）—— 唯一的构造入口
    ///
    /// 第一项永远是「默认（跟随 Provider）」：它对应**清掉**会话覆盖（`None`）。
    /// 档位为空时不开空面板，改成说一句「去 provider 配」——与 `/settings` 的空候选同一条口径。
    pub(crate) fn open_effort_picker(&mut self) {
        let levels = self.effort.levels().to_vec();
        if levels.is_empty() {
            self.push(OutLine::new(
                LineKind::Notice,
                "当前 Provider 没有声明推理强度档位：用 `virlen-cli provider edit` 补上 reasoningEffortList"
                    .to_string(),
            ));
            return;
        }
        let default = self.effort.default_value().to_string();
        let mut items = vec![PanelItem {
            label: if default.is_empty() {
                "默认（跟随 Provider）".to_string()
            } else {
                // 默认值用**原始档位名**（`medium`）而不是中文标签：用户后面可能用
                // `provider edit` / 配置文件手改这一项，能直接对上
                format!("默认（跟随 Provider: {}）", default)
            },
            group: 0,
            action: PickerAction::SetEffort(None),
        }];
        let current = self.effort.current().map(str::to_string);
        let mut index = 0;
        for lv in &levels {
            if current.as_deref() == Some(lv.as_str()) {
                index = items.len();
                items.push(PanelItem {
                    label: format!(
                        "{} ({})（当前）",
                        crate::session_rt::effort_label(lv),
                        lv
                    ),
                    group: 0,
                    action: PickerAction::SetEffort(Some(lv.clone())),
                });
            } else {
                items.push(PanelItem {
                    label: format!("{} ({})", crate::session_rt::effort_label(lv), lv),
                    group: 0,
                    action: PickerAction::SetEffort(Some(lv.clone())),
                });
            }
        }
        self.picker = Some(Picker {
            purpose: PickerPurpose::Effort,
            list: PanelList::flat(items, index),
        });
    }

    /// 打开「压缩方式」选择面板（`/compress` 不带参数时）—— 唯一的构造入口
    ///
    /// 初始高亮 = 设置里的默认方式（与桌面端右键菜单标「默认」同口径）；
    /// 设置里没配时高亮第一项（`[CompressMode::ALL]` 的顺序即展示顺序）。
    pub(crate) fn open_compress_picker(&mut self) {
        let default = self.default_compress_mode;
        let items = CompressMode::ALL
            .iter()
            .map(|m| PanelItem {
                label: if Some(*m) == default {
                    format!("{}（默认）", m.label())
                } else {
                    m.label().to_string()
                },
                group: 0,
                action: PickerAction::Compress(*m),
            })
            .collect();
        let index = default
            .and_then(|d| CompressMode::ALL.iter().position(|m| *m == d))
            .unwrap_or(0);
        self.picker = Some(Picker {
            purpose: PickerPurpose::CompressMode,
            list: PanelList::flat(items, index),
        });
    }

    /// 打开「设置清单」面板（`/settings` 不带参数时）—— 唯一的构造入口
    ///
    /// `values` = `app_settings` 快照（缺键 = 默认）；`focus` = 高亮哪一行（改完一项后重开面板时
    /// 停在刚改的那行，而不是跳回第一行）。
    pub(crate) fn open_settings_picker(&mut self, values: Map<String, Value>, focus: Option<&str>) {
        self.settings = values;
        self.reopen_settings_picker(focus);
    }

    /// 用**已有的快照**重开设置面板（第二级面板 Esc 退回 / 改完刷新）
    pub(crate) fn reopen_settings_picker(&mut self, focus: Option<&str>) {
        let index = focus
            .and_then(|k| {
                crate::session_rt::SETTINGS
                    .iter()
                    .position(|d| d.key == k)
            })
            .unwrap_or(0);
        let items = crate::session_rt::SETTINGS
            .iter()
            .map(|d| PanelItem {
                label: d.row_text(self.settings.get(d.key)),
                group: 0,
                action: PickerAction::EditSetting(d.key),
            })
            .collect();
        self.picker = Some(Picker {
            purpose: PickerPurpose::Settings,
            list: PanelList::flat(items, index),
        });
    }

    /// 打开某一项设置的取值面板（第二级）—— 初始高亮**当前生效值**
    ///
    /// 候选来自 `session_rt::settings`（唯一源）：Bool 是开/关，枚举是该键的合法档位，
    /// 数字是预设档位（想写任意值就用 `/settings <键> <值>`，那里走区间校验）。
    pub(crate) fn open_setting_value_picker(&mut self, key: &'static str) {
        let Some(def) = crate::session_rt::setting_by_key(key) else {
            return;
        };
        let current = def.effective(self.settings.get(def.key));
        let mut items = Vec::new();
        let mut index = 0;
        for (text, label) in def.choices() {
            let Ok(value) = def.parse(&text) else { continue };
            if value == current {
                // 用户要看的正是「现在是哪个」—— 标在候选项上，一进面板就能对上
                index = items.len();
                items.push(PanelItem {
                    label: format!("{label}（当前）"),
                    group: 0,
                    action: PickerAction::SetSetting { key: def.key, value },
                });
            } else {
                items.push(PanelItem {
                    label,
                    group: 0,
                    action: PickerAction::SetSetting { key: def.key, value },
                });
            }
        }
        if items.is_empty() {
            // 表自身有问题才会走到这里（`every_setting_is_self_consistent` 钉住了）——
            // 别弹一个空白面板让用户只能按 Esc
            self.push(OutLine::new(
                LineKind::Notice,
                format!("`{}` 没有可选的取值（用 /settings {} <值> 直接写）", def.label, def.key),
            ));
            return;
        }
        self.picker = Some(Picker {
            purpose: PickerPurpose::SettingValue(def.key),
            list: PanelList::flat(items, index),
        });
    }

    /// 移动选择（面板不在时什么也不做）
    pub(crate) fn picker_move(&mut self, delta: isize) {
        if let Some(p) = self.picker.as_ref() {
            let next = p.moved(delta);
            if let Some(p) = self.picker.as_mut() {
                p.list.select(next);
            }
        }
    }

    /// 把高亮直接放到第 `index` 项（鼠标点行用；不可见 / 越界就不动）
    pub(crate) fn picker_select(&mut self, index: usize) {
        if let Some(p) = self.picker.as_mut() {
            p.list.select(index);
        }
    }

    /// 折叠 / 展开第 `group` 个分组（鼠标点分组头）
    pub(crate) fn picker_toggle_group(&mut self, group: usize) {
        if let Some(p) = self.picker.as_mut() {
            p.list.toggle_group(group);
        }
    }

    /// 搜索框输入（只有 `filterable` 的面板会真的动）
    pub(crate) fn picker_type(&mut self, c: char) {
        if let Some(p) = self.picker.as_mut() {
            p.list.push_query(c);
        }
    }

    /// 搜索框删除
    pub(crate) fn picker_backspace(&mut self) {
        if let Some(p) = self.picker.as_mut() {
            p.list.pop_query();
        }
    }

    /// 折叠 / 展开当前分组（← / →）
    pub(crate) fn picker_collapse_current(&mut self, expand: bool) {
        if let Some(p) = self.picker.as_mut() {
            if expand {
                p.list.expand_selected_group();
            } else {
                p.list.collapse_selected_group();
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
            PickerAction::SwitchModel { provider_id, model } => Action::SwitchModel { provider_id, model },
            // 推理强度：落库由 `app` 做（状态机不碰库）
            PickerAction::SetEffort(v) => Action::SetEffort(v),
            // 设置：第一级只「展开」第二级，本身不写库（写库结果由 `app` 回显并重开面板）
            PickerAction::EditSetting(key) => {
                self.open_setting_value_picker(key);
                return None;
            }
            PickerAction::SetSetting { key, value } => Action::SetSetting {
                key: key.to_string(),
                value,
            },
        })
    }
}

/// 按**显示列**（从 0 起，两端都含）裁一段文本：中文占 2 列，宽字符不会被劈开
///
/// 选区是格子坐标，字符串是字符序列 —— 两者之间必须有一次「按宽度走」的换算。
fn slice_columns(row: &str, from: u16, to: u16) -> String {
    let mut out = String::new();
    let mut col = 0u16;
    for ch in row.chars() {
        let w = UnicodeWidthChar::width(ch).unwrap_or(0);
        if col >= from && col <= to {
            out.push(ch);
        }
        col = col.saturating_add(u16::try_from(w).unwrap_or(0));
    }
    out
}

/// 去掉用户消息块左侧的品牌竖条（`▌  你好` → `你好`）
///
/// 只剥「竖条 + 紧跟的空格」：复制整段用户消息时每行都带一根竖条完全是噪音；
/// 其它缩进（助手正文的 3 列、代码块的缩进）是内容的一部分，一行都不能动。
fn strip_block_bar(line: &str) -> &str {
    match line.strip_prefix('▌') {
        Some(rest) => rest.trim_start_matches(' '),
        None => line,
    }
}

#[cfg(test)]
mod tests;
