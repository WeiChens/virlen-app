//! 浮层组：引擎交互（授权 / 选择）、本地选择面板、排队提问、设置快照、会话清单、推理强度、主题、`F1` 帮助。
//!
//! 为什么单独一组：这些状态有**共同的一条约束** —— 它们开着的时候接管按键（面板 > 交互 > 搜索 >
//! 帮助 > 补全 > 输入框，见 `state/key.rs` 的分派顺序）。把它们的数据与构造入口放在一处，
//! 「新加一个面板」才不会又要在四个文件里各改一处、更不会出现两条面板同时抢按键。
//!
//! ⚠️ 面板标题 / 取消回显的唯一源是 [`PickerPurpose`]：加一种用途只改这里（两边都别另写一份文案）。

use super::*;
use std::collections::VecDeque;

/// `/delete` 的待确认窗口（毫秒）—— 与 Esc 双击同一个手感：5s 内不确认就当没说过
const DELETE_ARM_MS: i64 = 5000;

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
    /// 切换 Agent（`/agent`）
    Agent,
    /// 推理强度（输入块里点「强度」）
    Effort,
    /// 设置清单（`/settings`）
    Settings,
    /// 某一项设置的取值（`/settings` 面板里的第二级；参数是设置键）
    SettingValue(&'static str),
    /// 回合中排队的那几句（`/queue` / 点 footer 的「队列 N」）—— 产品 PG
    Queued,
    /// 配色主题（`/theme`）—— 产品 PI
    Theme,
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
            Self::Agent => "切换 Agent：角色 / 工具白名单 / 技能".to_string(),
            Self::Effort => "推理强度：模型思考档位".to_string(),
            Self::Settings => "设置：与桌面端共享 app_settings".to_string(),
            Self::Queued => "排队中：回车 = 取回输入框并取消队列".to_string(),
            Self::Theme => "配色主题：回车 = 立即应用".to_string(),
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
            Self::Agent => "→ 已取消切换 Agent",
            Self::Effort => "→ 已取消切换推理强度",
            Self::Settings => "→ 已关闭设置",
            Self::SettingValue(_) => "→ 已取消修改",
            Self::Queued => "→ 已关闭队列",
            Self::Theme => "→ 已取消切换主题",
        }
    }

    /// 这个面板接受输入过滤（顶部搜索行）
    ///
    /// 会话面板也开：库里的会话动辄几十条，而一行标签已含「日期 | 标题 | 模型」——
    /// 输入一个词就能收敛到想要的那条（命中口径与模型面板同一个：`PanelList::matches` 看 label）。
    pub(crate) fn filterable(self) -> bool {
        matches!(self, Self::Model | Self::Sessions | Self::Agent)
    }
}

impl Picker {
    /// 当前高亮项（光标在分组头上 / 不可见时 `None`，见 [`PanelList::selected`]）
    pub(crate) fn selected(&self) -> Option<&PanelItem> {
        self.list.selected()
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

/// `/agent` 面板的一条候选
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgentChoice {
    pub(crate) id: String,
    /// 面板里的一行（`名字 · 描述`；当前那个带 `（当前）`）
    pub(crate) label: String,
    /// 是不是当前 Agent（面板初始高亮它）
    pub(crate) current: bool,
}

/// 交互 / 面板 / 队列 / 设置快照 / 会话清单 / 强度 / 主题 / 帮助
#[derive(Debug)]
pub(crate) struct OverlayState {
    /// 当前交互 + 排队等着的（同一时刻可能来多个）
    pub(crate) interaction: Option<Interaction>,
    pub(crate) queue: VecDeque<Interaction>,
    /// 本地选择面板（TUI 自己发起的，与引擎交互无关）
    pub(crate) picker: Option<Picker>,
    /// 排队等发送的提问（上一回合还在跑时按 Enter 的那几句）
    ///
    /// 与 opencode 的 queued prompts 同口径：回合结束后由 TUI 线程逐条取出，
    /// 走与普通提问**同一条** `start_turn`。只排普通提问：斜杠命令仍然被拦住
    /// （切会话 / 压缩会重建上下文，不能跟正在跑的回合交错）。
    pub(crate) queued: Vec<String>,
    /// 配置快照（`/settings` 面板用；`app` 从 `app_settings` 读好经 `UiEvent::Settings` 下发）
    ///
    /// 只存「库里有什么」：缺的键 = 用默认值（显示成「默认」），不在这里补一份默认值表
    /// （唯一源在 `session_rt::settings::SETTINGS`）。
    pub(crate) settings: Map<String, Value>,
    /// 侧边栏的会话清单（`app` 读库后经 `UiEvent::SessionList` 下发；下标即点击目标）
    pub(crate) sessions: Vec<SessionChoice>,
    /// 当前会话的推理强度（会话覆盖 / Provider 默认 / 档位）
    pub(crate) effort: Effort,
    /// 设置里的默认压缩方式（`app_settings.contextCompressMode`；由主循环启动时下发）
    pub(crate) default_compress_mode: Option<CompressMode>,
    /// 可选主题名（`app` 从 `theme.rs` 读好下发；`/theme` 面板的候选）
    pub(crate) theme_names: Vec<String>,
    /// 当前主题名（同上）
    pub(crate) theme_current: String,
    /// `F1` 帮助浮层是否打开（只读模态：Esc / F1 / Enter 关，其余键吞掉）
    pub(crate) help: bool,
    /// `/bell on|off`：回合结束 / 需要授权时是否响铃（进程级开关，**不落库**；跨进程默认开）
    pub(crate) notice_bell: bool,
    /// 待响的声数（状态机置位 → TUI 线程 `term::bell`；与 `pending_clip` 同一形态）
    pub(crate) pending_bell: u8,
    /// `/delete` 的「已上膛」时刻（产品 PK）：5s 内再输一次 `/delete` 才真删
    pub(crate) delete_armed_ms: Option<i64>,
}

impl OverlayState {
    pub(crate) fn new() -> Self {
        Self {
            interaction: None,
            queue: VecDeque::new(),
            picker: None,
            queued: Vec::new(),
            settings: Map::new(),
            sessions: Vec::new(),
            effort: Effort::default(),
            default_compress_mode: None,
            theme_names: Vec::new(),
            theme_current: String::new(),
            help: false,
            notice_bell: true,
            pending_bell: 0,
            delete_armed_ms: None,
        }
    }
}

// ==================== 跨组门面（调用点零改动） ====================

impl UiState {
    /// `F1` 帮助浮层是否打开（`view/help.rs` 只读它）
    pub(crate) fn help_open(&self) -> bool {
        self.overlays.help
    }

    // ==================== 注意力提示（PJ） ====================

    /// 提示音是否开着（`/bell` 读它回显）
    pub(crate) fn bell_enabled(&self) -> bool {
        self.overlays.notice_bell
    }

    /// 开 / 关提示音（`/bell on|off`；不落库，跨进程默认开）
    pub(crate) fn set_bell(&mut self, on: bool) {
        self.overlays.notice_bell = on;
    }

    /// 取走待响的声数（TUI 线程写 `\x07`；状态机不碰 IO）
    pub(crate) fn take_bell(&mut self) -> Option<u8> {
        let n = self.overlays.pending_bell;
        self.overlays.pending_bell = 0;
        (n > 0).then_some(n)
    }

    /// 置「要响铃」：`notice_bell` 关着时什么也不做；取**较大**的那次（授权优先于收尾）
    pub(crate) fn ring(&mut self, n: u8) {
        if self.overlays.notice_bell {
            self.overlays.pending_bell = self.overlays.pending_bell.max(n);
        }
    }

    // ==================== 删除确认（PK） ====================

    /// `/delete` 是否已在待确认窗口内（5s，与 Esc 双击同一个手感）
    pub(crate) fn delete_armed(&self) -> bool {
        self.overlays
            .delete_armed_ms
            .is_some_and(|t| virlen_core::telemetry::now_ms() - t <= DELETE_ARM_MS)
    }

    /// 上膛（第一次 `/delete`）：只置位，不写库
    pub(crate) fn arm_delete(&mut self) {
        self.overlays.delete_armed_ms = Some(virlen_core::telemetry::now_ms());
    }

    /// 解除上膛（确认 / 取消 / 过期）
    pub(crate) fn clear_delete_arm(&mut self) {
        self.overlays.delete_armed_ms = None;
    }

    /// 当前本地选择面板（无则 `None`）
    pub(crate) fn picker(&self) -> Option<&Picker> {
        self.overlays.picker.as_ref()
    }

    /// 侧边栏的会话清单（点击目标的下标就是这里的下标）
    pub(crate) fn sessions(&self) -> &[SessionChoice] {
        &self.overlays.sessions
    }

    /// 当前会话的推理强度（输入块元信息行 / 强度面板读它）
    pub(crate) fn effort(&self) -> &Effort {
        &self.overlays.effort
    }

    /// 排队等发送的条数（footer 上显示「队列 N」）
    pub(crate) fn queued_len(&self) -> usize {
        self.overlays.queued.len()
    }

    /// 当前待应答交互（授权面板 / 选择面板读它）
    pub(crate) fn interaction(&self) -> Option<&Interaction> {
        self.overlays.interaction.as_ref()
    }

    /// 浮层组本身（contract-v2 承诺的访问器：产品侧写面板 / 交互时用它）
    #[allow(dead_code)] // 契约留给产品侧；当前无调用点
    pub(crate) fn overlays_mut(&mut self) -> &mut OverlayState {
        &mut self.overlays
    }

    /// 出队一条排队提问（回合结束后由 TUI 线程调用）
    ///
    /// 返回 `Some(Action::Submit)` 时状态机自己已经切回「运行中」；`busy()` 时不取
    /// （压缩中间的排队要等压缩结束）。
    pub(crate) fn take_next_queued(&mut self) -> Option<Action> {
        if self.busy() || self.overlays.queued.is_empty() {
            return None;
        }
        let text = self.overlays.queued.remove(0);
        Some(self.start_turn(text))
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
        self.overlays.picker = Some(Picker {
            purpose: PickerPurpose::Sessions,
            // 可搜索（项目 F）：标签已含「日期 | 标题 | 模型」，输入即筛
            list: PanelList::flat(items, index).filterable(PickerPurpose::Sessions.filterable()),
        });
    }

    /// 打开「切换 Agent」选择面板（`/agent` 不带参数）—— 唯一的构造入口
    ///
    /// 初始高亮当前 Agent。面板可搜索：Agent 一多（每个供应商一套）时输入名字比按 ↓ 快。
    pub(crate) fn open_agent_picker(&mut self, choices: Vec<AgentChoice>) {
        if choices.is_empty() {
            // 空面板只能按 Esc，不如说清楚为什么（候选来自 app_settings.agents）
            self.push(OutLine::new(
                LineKind::Notice,
                "没有可选的 Agent（app_settings.agents 为空）：用 `virlen-cli agent add` 创建"
                    .to_string(),
            ));
            return;
        }
        let index = choices.iter().position(|c| c.current).unwrap_or(0);
        let items = choices
            .into_iter()
            .map(|c| PanelItem {
                label: c.label,
                group: 0,
                action: PickerAction::SwitchAgent(c.id),
            })
            .collect();
        self.overlays.picker = Some(Picker {
            purpose: PickerPurpose::Agent,
            list: PanelList::flat(items, index).filterable(PickerPurpose::Agent.filterable()),
        });
    }

    /// 打开「切换模型」选择面板（`/model` 不带参数）—— 唯一的构造入口
    ///
    /// 候选来自 `Resources::model_groups`（**全部 Provider**，`app` 下发），与 `--provider/--model` 的校验同一份数据 ——「命令行能指定的」与「界面里能切到的」不会分叉。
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
        self.overlays.picker = Some(Picker {
            purpose: PickerPurpose::Model,
            list,
        });
    }

    /// 打开「推理强度」面板（点输入块元信息行里的「强度」）—— 唯一的构造入口
    ///
    /// 第一项永远是「默认（跟随 Provider）」：它对应**清掉**会话覆盖（`None`）。
    /// 档位为空时不开空面板，改成说一句「去 provider 配」——与 `/settings` 的空候选同一条口径。
    pub(crate) fn open_effort_picker(&mut self) {
        let levels = self.overlays.effort.levels().to_vec();
        if levels.is_empty() {
            self.push(OutLine::new(
                LineKind::Notice,
                "当前 Provider 没有声明推理强度档位：用 `virlen-cli provider edit` 补上 reasoningEffortList"
                    .to_string(),
            ));
            return;
        }
        let default = self.overlays.effort.default_value().to_string();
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
        let current = self.overlays.effort.current().map(str::to_string);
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
        self.overlays.picker = Some(Picker {
            purpose: PickerPurpose::Effort,
            list: PanelList::flat(items, index),
        });
    }

    /// 打开「压缩方式」选择面板（`/compress` 不带参数时）—— 唯一的构造入口
    ///
    /// 初始高亮 = 设置里的默认方式（与桌面端右键菜单标「默认」同口径）；
    /// 设置里没配时高亮第一项（`[CompressMode::ALL]` 的顺序即展示顺序）。
    pub(crate) fn open_compress_picker(&mut self) {
        let default = self.overlays.default_compress_mode;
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
        self.overlays.picker = Some(Picker {
            purpose: PickerPurpose::CompressMode,
            list: PanelList::flat(items, index),
        });
    }

    /// 打开「排队项」面板（`/queue` 或点 footer 的「队列 N」）—— 唯一的构造入口
    ///
    /// 候选就是 `queued` 里的那几句（顺序 = 发送顺序）；每行带序号与前 60 字预览。
    /// 空队列不弹空白面板（只能按 Esc 的界面等于没反应），改成说一句。
    pub(crate) fn open_queue_picker(&mut self) {
        if self.overlays.queued.is_empty() {
            self.push(OutLine::new(
                LineKind::Notice,
                "（没有排队中的输入：回合进行中按回车才会排队）",
            ));
            return;
        }
        let items = self
            .overlays
            .queued
            .iter()
            .enumerate()
            .map(|(i, text)| PanelItem {
                label: format!("{}. {}", i + 1, preview(text, 60)),
                group: 0,
                action: PickerAction::CancelQueued(i),
            })
            .collect();
        self.overlays.picker = Some(Picker {
            purpose: PickerPurpose::Queued,
            list: PanelList::flat(items, 0),
        });
    }

    /// 打开「配色主题」面板（`/theme` 不带参数）—— 唯一的构造入口
    ///
    /// 候选来自 `app` 下发的 `UiEvent::Themes`（内置三套 + 外置 palette）：状态机不读文件、
    /// 也不自己问 `theme.rs` 要名字（那会在状态机里做一次 OnceLock 初始化 / 文件 IO）。
    pub(crate) fn open_theme_picker(&mut self) {
        if self.overlays.theme_names.is_empty() {
            self.push(OutLine::new(
                LineKind::Notice,
                "（还没读到主题表：内置有 dark / light / mono；外置 palette 放 `<数据根>/cli-theme.json`）",
            ));
            return;
        }
        let mut index = 0;
        let mut items = Vec::with_capacity(self.overlays.theme_names.len());
        for name in &self.overlays.theme_names {
            let current = name == &self.overlays.theme_current;
            if current {
                index = items.len();
            }
            items.push(PanelItem {
                label: if current {
                    format!("{name}（当前）")
                } else {
                    name.clone()
                },
                group: 0,
                action: PickerAction::SetTheme(name.clone()),
            });
        }
        self.overlays.picker = Some(Picker {
            purpose: PickerPurpose::Theme,
            list: PanelList::flat(items, index),
        });
    }

    /// 打开「设置清单」面板（`/settings` 不带参数时）—— 唯一的构造入口
    ///
    /// `values` = `app_settings` 快照（缺键 = 默认）；`focus` = 高亮哪一行（改完一项后重开面板时
    /// 停在刚改的那行，而不是跳回第一行）。
    pub(crate) fn open_settings_picker(&mut self, values: Map<String, Value>, focus: Option<&str>) {
        self.overlays.settings = values;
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
                label: d.row_text(self.overlays.settings.get(d.key)),
                group: 0,
                action: PickerAction::EditSetting(d.key),
            })
            .collect();
        self.overlays.picker = Some(Picker {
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
        let current = def.effective(self.overlays.settings.get(def.key));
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
        self.overlays.picker = Some(Picker {
            purpose: PickerPurpose::SettingValue(def.key),
            list: PanelList::flat(items, index),
        });
    }

    /// 移动选择（面板不在时什么也不做）
    ///
    /// 走的是**渲染行**：分组头也是停靠点。否则整组折叠后（模型面板默认只展开当前 Provider）
    /// 键盘永远进不了其它分组，只有鼠标点得开。
    pub(crate) fn picker_move(&mut self, delta: isize) {
        if let Some(p) = self.overlays.picker.as_mut() {
            p.list.move_cursor(delta);
        }
    }

    /// 把光标直接放到第 `index` 条候选（鼠标点行用；不可见 / 越界就不动）
    pub(crate) fn picker_select(&mut self, index: usize) {
        if let Some(p) = self.overlays.picker.as_mut() {
            p.list.select_item(index);
        }
    }

    /// 光标跳到首 / 末行（Home / End；长清单里「回到最新」与「跳到最旧」）
    pub(crate) fn picker_jump(&mut self, last: bool) {
        if let Some(p) = self.overlays.picker.as_mut() {
            p.list.select_edge(last);
        }
    }

    /// 折叠 / 展开第 `group` 个分组（鼠标点分组头）：光标跟着停在头上，接着用键盘就能操作
    pub(crate) fn picker_toggle_group(&mut self, group: usize) {
        if let Some(p) = self.overlays.picker.as_mut() {
            p.list.toggle_group(group);
            p.list.select_group(group);
        }
    }

    /// 搜索框输入（只有 `filterable` 的面板会真的动）
    pub(crate) fn picker_type(&mut self, c: char) {
        if let Some(p) = self.overlays.picker.as_mut() {
            p.list.push_query(c);
        }
    }

    /// 搜索框删除
    pub(crate) fn picker_backspace(&mut self) {
        if let Some(p) = self.overlays.picker.as_mut() {
            p.list.pop_query();
        }
    }

    /// 折叠 / 展开当前分组（← / →）
    pub(crate) fn picker_collapse_current(&mut self, expand: bool) {
        if let Some(p) = self.overlays.picker.as_mut() {
            if expand {
                p.list.expand_selected_group();
            } else {
                p.list.collapse_selected_group();
            }
        }
    }

    /// 关掉面板（Esc / Ctrl+C）：不产生任何动作
    pub(crate) fn close_picker(&mut self) {
        self.overlays.picker = None;
    }

    /// 确认当前高亮项 → 动作（面板随即关闭，回显选择结果）
    ///
    /// 光标停在**分组头**上时回车 = 折叠 / 展开（与鼠标点分组头同一语义），不产生动作。
    pub(crate) fn picker_confirm(&mut self) -> Option<Action> {
        if let Some(g) = self.overlays.picker.as_ref()?.list.on_group_header() {
            self.picker_toggle_group(g);
            return None;
        }
        let action = self.overlays.picker.as_ref()?.selected()?.action.clone();
        self.overlays.picker = None;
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
            // 取消排队：纯状态机动作（把文本放回输入框），不产生异步动作
            PickerAction::CancelQueued(index) => {
                self.cancel_queued(index);
                return None;
            }
            // 切主题：真正换主题的是 `app`（进程级全局开关），这里只把意倦传出去
            PickerAction::SetTheme(name) => Action::SetTheme(name),
            // 切 Agent：与 `/agent <id>` 同一条执行链（重建工具表 / 提示词 / 落库都在 `app`）
            PickerAction::SwitchAgent(id) => Action::SwitchAgent(id),
        })
    }
}

/// 一句话预览（回显 / 面板用）：超过 `max` 字符截断并加 ASCII 省略号
///
/// 用 ASCII `...` 而不是 `…`：后者是歧义宽度字符（CJK 字体下终端按 2 列推进）
pub(crate) fn preview(text: &str, max: usize) -> String {
    let mut out: String = text.chars().take(max).collect();
    if text.chars().count() > max {
        out.push_str("...");
    }
    out
}
