//! 视口组：滚动模型（`scroll` = 距底部行数）、上滑回补、可点区域、消息区选区与复制、屏幕快照。
//!
//! 为什么单独一组：这些都是**渲染的产物或副产物** —— 滚动上界只有渲染期才知道（`max_scroll`）、
//! 可点区域是渲染时登记的、选区存的是屏幕格子坐标。它们必须能被一句「渲染期的事不置 dirty」
//! 统一约束，混在业务状态里就没人能保证这一点（每帧申请下一帧 = 空转 CPU）。
//!
//! ⚠️ `scroll` 的语义是「距**底部**几行」（0 = 跟随底部），不是「距顶部」。改语义会同时打断
//! 「新内容自动可见」与「前插历史不动视口」两条已验证的行为，见 `docs/agents/07-pitfalls-cli.md`。

use super::*;
use ratatui::layout::Rect;
use unicode_width::UnicodeWidthChar;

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
    /// 消息区里那条工具摘要行 → 展开 / 折叠该块（产品 PA；`usize` = transcript 下标）
    ToolBlock(usize),
    /// 消息区里那行 `▸ 思考（N 字）` → 展开 / 折叠该块（产品 PE；`usize` = transcript 下标）
    Thinking(usize),
    /// footer 里的「队列 N」→ 打开排队项面板（产品 PG；键盘等价物是 `/queue`）
    QueueBadge,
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

/// 复制结果 —— IO 完成后由 `app` 回灌（状态机排队时**不知道**成败，所以回显不能猜）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CopyOutcome {
    /// 系统剪贴板（Windows 原生 `CF_UNICODETEXT`）
    ///
    /// 非 Windows 平台没有构造点（`clipboard::copy` 只走 OSC52），但文案表与状态机
    /// 仍要按同一份三档枚举匹配 —— 所以这里**保留**变体，只关掉那一侧的 dead_code 警告。
    #[cfg_attr(not(windows), allow(dead_code))]
    Native,
    /// 已写出 OSC52（终端不支持时静默无效 —— 这也是它必须与 `Native` 分开报的原因）
    Osc52,
    /// 两条都失败
    Failed(String),
}

/// 一次复制请求（状态机只排队，真正写系统剪贴板在 TUI 线程）
#[derive(Debug, Clone)]
pub(crate) struct ClipRequest {
    /// 要写的文本（已按 `CLIPBOARD_MAX_CHARS` 截断）
    pub(crate) text: String,
    /// 原文长度（截断时回显要说明差多少）
    pub(crate) total: usize,
    /// 回显去哪里
    pub(crate) report: CopyReport,
}

/// 复制回显的去处：两种入口的观感不同 —— 拖选是一闪而过的提示，`/copy` 是命令输出
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CopyReport {
    /// 拖选 / `Ctrl+C`：footer 一行（下一次按键就清）
    Footer,
    /// `/copy`：消息区一行（带「复制了什么」的标签）
    Notice(cmd::CopyArg),
}

/// 滚动 / 回补 / 侧边栏 / 点击 / 选区 / 屏幕快照
#[derive(Debug)]
pub(crate) struct ViewportState {
    /// 距内容底部的滚动行数：0 = 跟随底部（新内容自动可见）
    pub(crate) scroll: u16,
    /// 上一帧算出的可滚动上界（= 内容行数 - 可见行数）—— **只有 `view` 知道**
    ///
    /// 状态机靠它判「已经滑到最顶上了」（`scroll >= max_scroll`）—— 那是「该回补更早历史」的信号。
    pub(crate) max_scroll: u16,
    /// transcript 区域的可见行数（PgUp/PgDn 的步长；由渲染前的 `set_view_rows` 下发）
    pub(crate) view_rows: u16,
    /// transcript 顶部之前还有更早的历史没加载
    pub(crate) history_more: bool,
    /// 已经发过一次「加载更早」的请求、结果还没回来（防止滚轮连击发一堆）
    pub(crate) history_loading: bool,
    /// 「该回补一页更早了」—— 由滚轮 / 渲染补屏置位，TUI 线程取走后发
    /// [`Action::LoadOlderHistory`]（见 [`UiState::take_history_request`]）
    pub(crate) history_wanted: bool,
    /// 侧边栏会话清单的滚动起点（`0` = 从最新的开始；单位 = 条）
    ///
    /// 上界由 `view` 每帧钳（`clamp_sessions_scroll`）：只有渲染时才知道侧边栏多高、
    /// 能放几条 —— 状态机不猜容量，与消息区滚动的 `scroll` / `max_scroll` 同一口径。
    pub(crate) sessions_scroll: u16,
    /// 上一帧侧边栏的矩形（滚轮分流用：指针在不在侧边栏上）
    ///
    /// 与可点区域同理：区域是**渲染的产物**（宽终端才画、高度由布局定），
    /// 状态机只能拿到渲染期登记的那份，不能自己算。
    pub(crate) sidebar: Option<Rect>,
    /// 本帧登记的可点区域（`view` 渲染时先清后填，点击时反查；见 [`ClickArea`]）
    pub(crate) clicks: Vec<ClickArea>,
    /// 消息区的鼠标选区（`None` = 没有选区）
    pub(crate) sel: Option<Selection>,
    /// 上一帧消息区的矩形（选区的坐标系；没画消息区时是 `None`）
    pub(crate) zone: Option<Rect>,
    /// 上一帧消息区的**逐行纯文本**（复制就从这里裁 —— 与屏幕上看到的完全同一份）
    pub(crate) screen: Vec<String>,
    /// footer 上的「已复制 N 字符」（下一次按键就清掉）
    pub(crate) copy_notice: Option<String>,
    /// 待写的剪贴板请求 —— 状态机不碰 IO，由 TUI 线程取走后写出去
    pub(crate) pending_clip: Option<ClipRequest>,
}

impl ViewportState {
    pub(crate) fn new() -> Self {
        Self {
            scroll: 0,
            max_scroll: 0,
            view_rows: 20,
            history_more: false,
            history_loading: false,
            history_wanted: false,
            sessions_scroll: 0,
            sidebar: None,
            clicks: Vec::new(),
            sel: None,
            zone: None,
            screen: Vec::new(),
            copy_notice: None,
            pending_clip: None,
        }
    }
}

// ==================== 滚动 ====================

impl UiState {
    /// 距底部的滚动行数（0 = 跟随底部）
    pub(crate) fn scroll(&self) -> u16 {
        self.viewport.scroll
    }

    /// 上一帧算出的可滚动上界（`VIRLEN_CLI_TUI_STATS` 诊断用）
    pub(crate) fn max_scroll(&self) -> u16 {
        self.viewport.max_scroll
    }

    /// transcript 区域的可见行数（诊断用）
    pub(crate) fn view_rows(&self) -> u16 {
        self.viewport.view_rows
    }

    /// 是否仍跟随底部（新内容到来时视图会自动可见）
    pub(crate) fn following(&self) -> bool {
        self.viewport.scroll == 0
    }

    /// transcript 区域可见行数（渲染前由 `app` 下发）
    pub(crate) fn set_view_rows(&mut self, rows: u16) {
        self.viewport.view_rows = rows.max(1);
    }

    /// 侧边栏会话清单的滚动起点（0 = 从最新的开始）
    pub(crate) fn sessions_scroll(&self) -> u16 {
        self.viewport.sessions_scroll
    }

    /// 上一帧侧边栏的矩形（没画侧边栏时 `None`）
    pub(crate) fn sidebar_zone(&self) -> Option<Rect> {
        self.viewport.sidebar
    }

    /// 视口组本身（contract-v2 承诺的访问器：产品侧写「滚动 / 选区」时用它）
    #[allow(dead_code)] // 契约留给产品侧；当前只有用例在用
    pub(crate) fn viewport_mut(&mut self) -> &mut ViewportState {
        &mut self.viewport
    }

    /// 向上滚（`delta > 0` = 看更早的内容，`delta < 0` = 回到底部）
    pub(crate) fn scroll_by(&mut self, delta: i32) {
        // 内容跟着走了，屏幕坐标上的选区就失效了
        self.clear_selection();
        self.viewport.scroll = clamp_u16(i32::from(self.viewport.scroll).saturating_add(delta));
        self.dirty = true;
        // 已经滑到最顶上还要继续往上 → 该回补更早的历史了（`max_scroll` 由渲染期下发）
        if delta > 0 && self.viewport.scroll >= self.viewport.max_scroll {
            self.need_history();
        }
    }

    /// 一整页（PgUp / PgDn）
    pub(crate) fn scroll_page(&mut self, up: bool) {
        let step = i32::from(self.viewport.view_rows.saturating_sub(1).max(1));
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
        self.viewport.max_scroll = max_scroll;
        if self.viewport.scroll > max_scroll {
            self.viewport.scroll = max_scroll;
        }
    }

    /// 回到底部（跟随新内容）
    pub(crate) fn scroll_to_bottom(&mut self) {
        self.viewport.scroll = 0;
        // 内容动了，屏幕坐标就对不上了（选区也跟着失效）
        self.clear_selection();
        self.dirty = true;
    }

    /// 侧边栏会话清单滚动（`delta > 0` = 往更早的会话看）
    ///
    /// 一格 **2 条**（消息区是 3 行）：清单条目短、但一条就是一个会话，一格 1 条在大列表里太磨人，
    /// 3 条又容易错过想找的那条。
    pub(crate) fn scroll_sessions(&mut self, delta: i32) {
        self.viewport.sessions_scroll =
            clamp_u16(i32::from(self.viewport.sessions_scroll).saturating_add(delta));
        self.dirty = true;
    }

    /// 把会话清单的滚动起点收敛到真上界（`len - 可见条数`，由 `view` 算）。
    ///
    /// 与 `clamp_scroll` 同理：会话被切走 / 终端变高后旧起点会变成「滚过头」，
    /// 不收敛的话往回滚前几次屏幕不动。⚠️ **不置 dirty**（渲染期自愈）。
    pub(crate) fn clamp_sessions_scroll(&mut self, max_start: u16) {
        if self.viewport.sessions_scroll > max_start {
            self.viewport.sessions_scroll = max_start;
        }
    }

    // ==================== 上滑回补更早历史 ====================

    /// transcript 顶部之前还有更早的历史没加载（顶部提示行与「正在加载」态都读它）
    pub(crate) fn history_more(&self) -> bool {
        self.viewport.history_more
    }

    /// 正在等更早历史的结果（TUI 线程已发请求、`HistoryPrepended` 还没回来）
    pub(crate) fn history_loading(&self) -> bool {
        self.viewport.history_loading
    }

    /// 标记「该回补一页更早的历史」（渲染补屏 / 滑到顶时调）
    ///
    /// 同时受三个约束：没有更早的了 / 已经有一页在路上 / 已经攒了一个待发请求 —— 三者任一都不重复发。
    /// **不置 dirty**：置了就是每帧申请下一帧（加载中的 spinning）。
    pub(crate) fn need_history(&mut self) {
        if self.viewport.history_more
            && !self.viewport.history_loading
            && !self.viewport.history_wanted
        {
            self.viewport.history_wanted = true;
        }
    }

    /// TUI 线程取「回补更早历史」的待发请求（取到就进入「加载中」，`HistoryPrepended` 回来才解除）
    pub(crate) fn take_history_request(&mut self) -> Option<Action> {
        if !self.viewport.history_wanted {
            return None;
        }
        self.viewport.history_wanted = false;
        self.viewport.history_loading = true;
        // 顶部提示行会从「上滚加载」变成「正在加载」—— 行缓存靠 `rev` 失效，
        // 这里改动的是**渲染内容**（不是纯滚动状态），所以必须推进版本号
        self.touch();
        Some(Action::LoadOlderHistory)
    }

    // ==================== 可点区域（鼠标点击） ====================

    /// 渲染期：登记本帧侧边栏的矩形（`view::render` 开头清 `None`，`sidebar::render` 填）
    ///
    /// **不置 dirty**：与 `clear_clicks` 同理，这是渲染期的事。
    pub(crate) fn set_sidebar_zone(&mut self, rect: Option<Rect>) {
        self.viewport.sidebar = rect;
    }

    /// 渲染期：清空上一帧的可点区域（`view::render` 开头调一次）
    ///
    /// **不置 dirty**：这是渲染期的事，置 dirty 等于每帧都申请下一帧。
    pub(crate) fn clear_clicks(&mut self) {
        self.viewport.clicks.clear();
    }

    /// 渲染期：登记一个可点区域（后登记者优先 —— 与「后画的东西在上面」一致）
    pub(crate) fn add_click(&mut self, rect: Rect, target: ClickTarget) {
        if rect.width == 0 || rect.height == 0 {
            return;
        }
        self.viewport.clicks.push(ClickArea { rect, target });
    }

    /// 点击落在哪个目标上（终端格坐标；没有就 `None`）
    pub(crate) fn click_at(&self, column: u16, row: u16) -> Option<ClickTarget> {
        self.viewport
            .clicks
            .iter()
            .rev()
            .find(|a| {
                let r = a.rect;
                column >= r.x && column < r.right() && row >= r.y && row < r.bottom()
            })
            .map(|a| a.target)
    }

    // ==================== 消息区选区（鼠标拖动复制） ====================

    /// 渲染期：清空上一帧的消息区（`view::render` 开头调一次）
    ///
    /// **不置 dirty**：与 `clear_clicks` 同理，这是渲染期的事。
    pub(crate) fn clear_transcript_view(&mut self) {
        self.viewport.zone = None;
        self.viewport.screen.clear();
    }

    /// 渲染期：登记本帧消息区的矩形 + 逐行文本快照
    ///
    /// 文本快照每帧都拓（不是「有选区才拓」）：拖动与抬起可能落在**同一个**事件批次里
    /// （中间一帧都没画），只按需拓就会「拉得很快 → 什么都没复制到」。
    /// **不置 dirty**：渲染期的事，置 dirty 等于每帧都申请下一帧。
    pub(crate) fn set_transcript_view(&mut self, zone: Rect, rows: Vec<String>) {
        self.viewport.zone = Some(zone);
        self.viewport.screen = rows;
    }

    /// 当前选区（已规范成「起点、终点」，两端都含）—— 空选区（单击）返回 `None`
    pub(crate) fn selection(&self) -> Option<((u16, u16), (u16, u16))> {
        let sel = self.viewport.sel?;
        if sel.is_empty() {
            return None;
        }
        Some(sel.ordered())
    }

    /// footer 上的「已复制 N 字符」（下一次按键清掉）
    pub(crate) fn copy_notice(&self) -> Option<&str> {
        self.viewport.copy_notice.as_deref()
    }

    /// 取走待写的剪贴板请求（TUI 线程写完系统剪贴板 / OSC52 后回灌 [`UiEvent::CopyResult`]）
    pub(crate) fn take_clipboard(&mut self) -> Option<ClipRequest> {
        self.viewport.pending_clip.take()
    }

    /// 左键按下：落在消息区里 = 选区起点；否则清掉旧选区
    pub(crate) fn begin_selection(&mut self, column: u16, row: u16) {
        let Some(zone) = self.viewport.zone else {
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
        self.viewport.sel = Some(Selection { anchor: p, head: p });
        self.dirty = true;
    }

    /// 拖动：把终点挪到指针处（拖出消息区就贴到边上，不会选到输入框里去）
    pub(crate) fn extend_selection(&mut self, column: u16, row: u16) {
        let (Some(sel), Some(zone)) = (self.viewport.sel, self.viewport.zone) else {
            return;
        };
        let head = (
            column.clamp(zone.x, zone.right().saturating_sub(1)),
            row.clamp(zone.y, zone.bottom().saturating_sub(1)),
        );
        if sel.head == head {
            return;
        }
        self.viewport.sel = Some(Selection { head, ..sel });
        self.dirty = true;
    }

    /// 松开左键：有非空选区就排队复制（opencode 的 copy-on-release）；选区留着（下一次按键才清）
    ///
    /// ⚠️ 这里**不写**「已复制」：状态机不知道系统剪贴板能不能写（conhost 就不支持 OSC52），
    /// 回显由 [`UiEvent::CopyResult`] 在 IO 完成后落定。
    pub(crate) fn finish_selection(&mut self) {
        if self.viewport.sel.is_none_or(Selection::is_empty) {
            return;
        }
        let Some(text) = self.selected_text() else {
            return;
        };
        let chars = text.chars().count();
        self.viewport.pending_clip = Some(ClipRequest {
            text,
            total: chars,
            report: CopyReport::Footer,
        });
        self.dirty = true;
    }

    /// 清掉选区（内容 / 滚动 / 打字一变，屏幕坐标就失效了）
    pub(crate) fn clear_selection(&mut self) {
        if self.viewport.sel.take().is_some() {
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
        let zone = self.viewport.zone?;
        let mut out: Vec<String> = Vec::new();
        for y in y0..=y1 {
            let idx = usize::from(y.saturating_sub(zone.y));
            let Some(row) = self.viewport.screen.get(idx) else {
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

    /// `/copy`：把要复制的文本放进待写队列（真正写剪贴板在 TUI 线程）
    ///
    /// 为什么不在状态机里直接写终端：状态机要能在无终端下单测；而写 stdout 会与 TUI 线程抢同一个句柄
    /// （画帧与写入交错）。回显同理不能在这里写 —— 排队时还不知道成败（见 [`UiEvent::CopyResult`]）。
    pub(crate) fn copy_to_clipboard(&mut self, kind: cmd::CopyArg) {
        let text = match kind {
            cmd::CopyArg::Id => self.status.session_id.clone(),
            cmd::CopyArg::Last => self
                .transcript
                .lines
                .iter()
                .rev()
                .find(|l| l.kind == LineKind::Assistant)
                .map(|l| l.text.clone())
                .unwrap_or_default(),
            cmd::CopyArg::All => self.transcript.text(),
        };
        if text.trim().is_empty() {
            self.push(OutLine::new(
                LineKind::Notice,
                format!("没有可复制的内容（{}）", kind.label()),
            ));
            return;
        }
        // OSC52 是把整段文本塞进一条转义序列：长会话的 `/copy all` 可达几百 KB，个别终端会截断、
        // 卡住甚至把剩下的字符吐到屏幕上。超限就**截断并说明**（宁少不多，且用户看得见）。
        let total = text.chars().count();
        let text = if total > CLIPBOARD_MAX_CHARS {
            text.chars().take(CLIPBOARD_MAX_CHARS).collect::<String>()
        } else {
            text
        };
        self.viewport.pending_clip = Some(ClipRequest {
            text,
            total,
            report: CopyReport::Notice(kind),
        });
        self.dirty = true;
    }

    /// 复制结果回灌：按排队时的去向落一条回显（成败由 IO 完成方告诉，不猜）
    pub(crate) fn apply_copy_result(
        &mut self,
        chars: usize,
        total: usize,
        outcome: CopyOutcome,
        report: CopyReport,
    ) {
        let text = copy_notice_text(
            match report {
                CopyReport::Notice(arg) => Some(arg.label()),
                CopyReport::Footer => None,
            },
            chars,
            total,
            &outcome,
        );
        match report {
            CopyReport::Footer => self.viewport.copy_notice = Some(text),
            // `/copy` 是命令：回显进消息区（失败走错误行：失败就是失败）
            CopyReport::Notice(_) => {
                let kind = if matches!(outcome, CopyOutcome::Failed(_)) {
                    LineKind::Error
                } else {
                    LineKind::Notice
                };
                self.push(OutLine::new(kind, format!("→ {text}")));
            }
        }
        self.dirty = true;
    }
}

/// 复制结果的三档文案（纯函数，便于单测）
///
/// 为什么要分 `Native` / `Osc52`：`OSC52` 是「叫终端自己写」——terminal 不支持时**没有任何反馈**，
/// 所以它只敢说「已发送」。conhost 恰好就不支持，旧实现却一律报「已复制」。
pub(crate) fn copy_notice_text(
    label: Option<&str>,
    chars: usize,
    total: usize,
    outcome: &CopyOutcome,
) -> String {
    let count = if total > chars {
        format!("{chars} 字符，原文 {total} 字符已截断")
    } else {
        format!("{chars} 字符")
    };
    match outcome {
        CopyOutcome::Native => match label {
            Some(l) => format!("已复制{l}（{count}）"),
            None => format!("已复制 {count}"),
        },
        CopyOutcome::Osc52 => match label {
            Some(l) => format!("已发送 OSC52：{l}（{count}，终端不支持时不生效）"),
            None => format!("已发送 OSC52（{count}，终端不支持时不生效）"),
        },
        CopyOutcome::Failed(why) => format!("复制失败：{}", clip_chars(why, 30)),
    }
}

/// 按**字符**截断并补 `...`（错误原文可能很长：footer / 提示行都只有一行）
fn clip_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max).collect();
    out.push_str("...");
    out
}

/// `/copy` 一次最多写进剪贴板的**字符**数
///
/// OSC52 的载荷是 base64 后的一条转义序列：终端对它有长度上限（xterm 默认 128 KB 量级），
/// 超了会被截断或直接卡住 —— 而「复制了半句话」比「说明白只复制了前半段」更坑。
/// 100 KB 字符（中文 ≈ 300 KB base64）足够覆盖一屏会话的手抄需求。
const CLIPBOARD_MAX_CHARS: usize = 100_000;

/// `i32` 滚动量 → `u16` 的**饱和**夹取（滚动 / 侧边栏清单共用）
///
/// 直接 `as u16` 在超出上界时会绕回 0（表现：往上冲过头后突然回到底部）——
/// 这里把两处换算收成一份，将来提高上限也不会静默饱和成别的值。
fn clamp_u16(v: i32) -> u16 {
    u16::try_from(v.clamp(0, i32::from(u16::MAX))).unwrap_or(u16::MAX)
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
mod tests {
    use super::clamp_u16;

    /// 滚动量换算的边界：负值不能绕成 65535，超上界不能绕回 0
    #[test]
    fn clamp_u16_saturates_on_both_ends() {
        assert_eq!(clamp_u16(-1), 0);
        assert_eq!(clamp_u16(0), 0);
        assert_eq!(clamp_u16(7), 7);
        assert_eq!(clamp_u16(70_000), u16::MAX);
        assert_eq!(clamp_u16(i32::MAX), u16::MAX);
    }
}
