//! 输入框组：多行输入、光标、历史、撤销栈、`/` 与 `@` 补全浮层、工程文件索引。
//!
//! 为什么单独一组：这些字段的**唯一写入者**是输入相关的按键与提交路径 —— 与滚动 / 面板无关。
//! 把它们与别的东西混在一个结构里，会出现「提交后只清了 `input` 没清 `cursor`」这类错位
//! （光标停在空气里，下一句从头输入时定位错），而那种 bug 从屏幕上很难一眼认出来。
//!
//! 按键的具体编辑动作（插入 / 退格 / 按词移动 / 撤销点）在 `state/key.rs`：那里是按键语义的
//! 唯一实现处，本模块只放**数据**与「谁都能用」的整块操作（清空 / 记历史 / 补全 / 起回合）。

use super::*;

/// 输入框的一个撤销点（整串 + 光标位置）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Snapshot {
    pub(crate) input: String,
    pub(crate) cursor: usize,
}

/// 连续键入合并窗口（毫秒）：间隔小于它就并成一步撤销
pub(crate) const UNDO_MERGE_MS: i64 = 800;
/// 撤销 / 重做栈的上限（步）
pub(crate) const UNDO_MAX: usize = 50;
/// kill ring 的上限（条）
///
/// 10 条够用且不占地：它只靠 `Ctrl+Y` 反复按（没有 yank-pop），越深越难取。
pub(crate) const KILL_RING_MAX: usize = 10;

/// 斜杠命令补全浮层的状态（候选本身由 `commands` 推导，这里只记「选中哪个」与「用户是不是关掉了」）
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct CompletionState {
    /// 高亮项下标（候选集变小后越界 → 按 0 处理，不留在空气里）
    pub(crate) index: usize,
    /// 用户按 Esc 关掉后**不要自动再弹**（输入一变就复位）——
    /// 否则浮层永远盖在输入框上方，想关都关不掉。
    pub(crate) dismissed: bool,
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

/// 输入框 + 历史 + 撤销栈 + 补全
#[derive(Debug)]
pub(crate) struct EditorState {
    /// 输入框内容（**可以含 `\n`**：多行输入）
    pub(crate) input: String,
    /// 光标在 `input` 里的**字符**下标（不是字节）
    pub(crate) cursor: usize,
    pub(crate) history: Vec<String>,
    /// 正在浏览历史时的下标；`None` = 不在浏览
    pub(crate) history_pos: Option<usize>,
    /// 进入历史浏览前的草稿（↓ 回到末尾时恢复）
    pub(crate) draft: String,

    /// 撤销栈（每步存「整串 + 光标」：输入框最多几千字符，比 diff 补丁简单且不会错）
    pub(crate) undo: Vec<Snapshot>,
    /// 重做栈（任何新的编辑都会清空它）
    pub(crate) redo: Vec<Snapshot>,
    /// 上一次编辑属于「同一段连续键入」—— 决定下一个字符要不要再压一个撤销点
    ///
    /// 为什么合并：不合并的话一次 `Ctrl+Z` 只退一个字，等于没有撤销。合并的两个断点：键入间隔超过
    /// [`UNDO_MERGE_MS`]，或刚敲的是一个分隔符（空白 / 标点）—— 后者让「逐词退回」也是确定的，
    /// 不靠时钟（单测才能断言）。
    pub(crate) typing_run: bool,
    /// 上一次编辑的时间（ms，见 [`UNDO_MERGE_MS`]）
    pub(crate) last_edit_ms: i64,

    /// kill ring：最近删掉的几句（`Ctrl+Y` 粘回；上限 [`KILL_RING_MAX`]）
    ///
    /// 为什要它：`Ctrl+K` / `Ctrl+U` 删掉的内容以前**就没了**（只能 `Ctrl+Z` 退回去，
    /// 而那会连后面的编辑一起退）。readline / emacs 的 kill ring 就是为这个场景存在的。
    pub(crate) kill_ring: Vec<String>,
    /// 上一次动作是 kill 且中间没有任何其它编辑 —— 决定下一次 kill 要不要**合并**成一条
    ///
    /// 与撤销栈的 `typing_run` 同一手法：靠「上一个动作」，不靠时钟（单测才能断言）。
    pub(crate) kill_run: bool,

    /// 斜杠命令补全浮层
    pub(crate) completion: CompletionState,
    /// 工程文件索引（`@` 补全候选；`app` 启动时扫描后下发，状态机不读盘）
    pub(crate) files: Vec<String>,
}

impl EditorState {
    pub(crate) fn new() -> Self {
        Self {
            input: String::new(),
            cursor: 0,
            history: Vec::new(),
            history_pos: None,
            draft: String::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            typing_run: false,
            last_edit_ms: 0,
            kill_ring: Vec::new(),
            kill_run: false,
            completion: CompletionState::default(),
            files: Vec::new(),
        }
    }
}

// ==================== 跨组门面（调用点零改动） ====================

impl UiState {
    pub(crate) fn input(&self) -> &str {
        &self.editor.input
    }

    pub(crate) fn cursor(&self) -> usize {
        self.editor.cursor
    }

    /// 启动时把磁盘上的输入历史灌进来（`prompt_history::load` 的结果）
    ///
    /// 放在 `history` 这个既有字段里，↑↓ 的口径一条都不用改；历史浏览位置回到末端。
    pub(crate) fn seed_history(&mut self, hist: Vec<String>) {
        if hist.is_empty() {
            return;
        }
        self.editor.history = hist;
        self.editor.history_pos = None;
        self.editor.draft.clear();
    }

    // ==================== 补全浮层（`/` 命令 与 `@` 文件） ====================

    /// 当前输入触发的补全候选（空 = 浮层不显示）
    ///
    /// 两种触发**互斥**：`/` 出命令、`@` 出文件（一张浮层只会有一种，排版也就不会互相干扰）。
    /// 交互 / 选择面板开着时一律不弹：那两个面板接管按键，浮层弹出来只会遮挡。
    pub(crate) fn completion_items(&self) -> Vec<CompletionItem> {
        if self.editor.completion.dismissed || self.overlays.interaction.is_some() || self.overlays.picker.is_some() {
            return Vec::new();
        }
        if let Some((_, query)) = cmd::slash_trigger(&self.editor.input, self.editor.cursor) {
            return cmd::complete(query)
                .into_iter()
                .map(CompletionItem::Command)
                .collect();
        }
        if let Some((_, query)) = cmd::mention_trigger(&self.editor.input, self.editor.cursor) {
            // 文件索引还没下来（启动扫描中 / 扫描失败）：不弹空浮层
            if self.editor.files.is_empty() {
                return Vec::new();
            }
            return cmd::match_files(&self.editor.files, query)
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
            self.editor.completion.index.min(len - 1)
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
        self.editor.completion.index = next as usize;
        self.dirty = true;
    }

    /// 收起浮层（Esc）：**不动输入内容**，只把高亮复位
    pub(crate) fn completion_close(&mut self) {
        self.editor.completion = CompletionState {
            index: 0,
            dismissed: true,
        };
        self.dirty = true;
    }

    /// 输入变了：高亮回到第一项，"关掉" 状态解除（用户又在打字了）
    pub(crate) fn completion_reset(&mut self) {
        self.editor.completion = CompletionState::default();
    }

    /// 采纳高亮项：把触发符到光标那段换成 `/命令 ` / `@路径 `（末尾留一个空格）。
    ///
    /// 返回是否真的改了输入（没触发 / 没候选时返回 `false`，调用方据此决定回车还交不交）。
    pub(crate) fn completion_accept(&mut self) -> bool {
        let Some((at, _)) = cmd::slash_trigger(&self.editor.input, self.editor.cursor)
            .or_else(|| cmd::mention_trigger(&self.editor.input, self.editor.cursor))
        else {
            return false;
        };
        let items = self.completion_items();
        let Some(item) = items.get(self.completion_index(items.len())) else {
            return false;
        };
        let text = format!("{} ", item.insert_text());
        let from = self.byte_at(at);
        let to = self.byte_at(self.editor.cursor);
        if from > to {
            return false;
        }
        self.editor.input.replace_range(from..to, &text);
        self.editor.cursor = at + text.chars().count();
        self.completion_reset();
        self.dirty = true;
        true
    }

    /// 输入是不是**恰好**一条已知命令（`/help`）—— 决定回车是「采纳补全」还是「执行」
    pub(crate) fn completion_command_is_exact(&self) -> bool {
        match cmd::slash_trigger(&self.editor.input, self.editor.cursor) {
            // 光标、名字都在末尾 / 全词匹配才算（`/help` 是，`/hel` 不是）
            Some((at, query)) => {
                cmd::is_exact_command(query)
                    && self.editor.cursor == self.editor.input.chars().count()
                    && at + 1 + query.chars().count() == self.editor.cursor
            }
            None => false,
        }
    }

    // ==================== 输入框 / 回合 ====================

    /// 清空输入框（`Ctrl+C` 的第一义、提交后复位共用）
    ///
    /// 光标、历史浏览位置、草稿、补全浮层一起复位 —— 只清 `input` 而留着 `cursor`
    /// 会让光标停在「空气中」（下一句从头输入时定位错位）。
    pub(crate) fn clear_input(&mut self) {
        self.editor.input.clear();
        self.editor.cursor = 0;
        self.editor.history_pos = None;
        self.editor.draft.clear();
        self.completion_reset();
        // 提交 / 清空后不能还留着上一句的撤销栈：否则 `Ctrl+Z` 会把已经发出去的内容拽回输入框
        self.editor.undo.clear();
        self.editor.redo.clear();
        self.editor.typing_run = false;
        // kill ring **不**清：刚删掉的那段就是用户接下来最可能粘的东西
        self.editor.kill_run = false;
        self.dirty = true;
    }

    /// 记进输入历史（相邻重复不入栈 —— 连按回车不该把历史刷满）
    pub(crate) fn remember(&mut self, text: &str) {
        if self.editor.history.last().map(String::as_str) != Some(text) {
            self.editor.history.push(text.to_string());
        }
    }

    /// 启动一个回合：**唯一**入口（普通提问与队列出队共用）
    ///
    /// 回显用户消息（引擎不会为「用户消息」发事件）+ 切到「运行中」。
    pub(crate) fn start_turn(&mut self, text: String) -> Action {
        self.push(OutLine::new(LineKind::User, text.clone()));
        self.running = true;
        self.turn_started_ms = Some(virlen_core::telemetry::now_ms());
        // 注意力提示（PJ）：切到别的窗口时也能看出“正在跑”
        self.show_title("virlen · 思考中");
        self.transcript.tool_tail.clear();
        self.scroll_to_bottom();
        Action::Submit(text)
    }
}
