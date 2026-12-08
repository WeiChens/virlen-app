//! 会话内搜索（产品 PF）—— 查询词、命中表、当前命中、跳转的唯一实现处。
//!
//! 为什么单独一个文件：搜索是**唯一**一个「输入框不动、字符却要进别处」的态，它把按键优先级
//! 又加了一层（面板 > 交互 > 搜索 > 补全 > 输入框）。把它和输入框编辑混在 `state/key.rs` 里，
//! 「搜到一半打出一个字符却进了草稿」这类错误就没有一个地方能被一眼看出来。
//!
//! 三条口径：
//! 1. **不做正则**：正则的错误信息在 TUI 里没有地方能显示，而 90% 的需求是找一个字符串；
//! 2. **命中按内容算**：`hits` 是 transcript 的**下标**，内容一变就整表重算（不缓存屏幕坐标）；
//! 3. **只读滚动模型**：跳转只改 `scroll`（距底部行数），不改 `scroll`/`max_scroll` 的语义
//!    （技术侧 T6 会改滚动，本模块刻意不碰那套口径）。

use super::line::{LineKind, OutLine};
use super::UiState;

/// 搜索态（`active` = 搜索行为打开，键盘归它；`query` 为空时也给 `(0/0)` 提示，不弹错误）
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FindState {
    query: String,
    /// 命中的 transcript 行下标（升序；同一行多次命中只记一次）
    hits: Vec<usize>,
    /// 当前命中在 `hits` 里的下标（`hits` 为空时无意义）
    index: usize,
    active: bool,
}

impl FindState {
    /// 按内容重算命中表（查询词变了 / 内容变了都走这里）
    ///
    /// 放在 `FindState` 而不是 `UiState`：内容组（`transcript.rs`）写行之后要立即重算，
    /// 而那一层拿不到整个状态机 —— 这里只依赖 `lines` 一段，两侧共用同一份实现。
    pub(crate) fn refresh(&mut self, lines: &[OutLine]) {
        self.hits.clear();
        let q = self.query.to_lowercase();
        if q.is_empty() {
            self.index = 0;
            return;
        }
        for (idx, line) in lines.iter().enumerate() {
            if line_matches(line, &q) {
                self.hits.push(idx);
            }
        }
        if self.hits.is_empty() {
            self.index = 0;
        } else if self.index >= self.hits.len() {
            self.index = self.hits.len() - 1;
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.active
    }
    pub(crate) fn query(&self) -> &str {
        &self.query
    }
    /// 命中的行下标（只给用例断言「命中数与顺序」用：界面只读计数与当前命中）
    #[cfg(test)]
    pub(crate) fn hits(&self) -> &[usize] {
        &self.hits
    }
    /// 当前命中的 transcript 下标（没有命中时 `None`）
    pub(crate) fn current(&self) -> Option<usize> {
        self.hits.get(self.index).copied()
    }
    /// 搜索行右侧的计数（`(3/17)`；无命中 `(0/0)`）
    pub(crate) fn counter(&self) -> String {
        if self.hits.is_empty() {
            "(0/0)".to_string()
        } else {
            format!("({}/{})", self.index + 1, self.hits.len())
        }
    }
}

impl UiState {
    // ==================== 只读视图（给 `view` 用） ====================

    /// 搜索行是否开着（`view` 据此显一行并在顶部扣一行高）
    pub(crate) fn find_active(&self) -> bool {
        self.transcript.find.active()
    }

    /// 搜索行里的查询词（原样，不折叠大小写）
    pub(crate) fn find_query(&self) -> &str {
        self.transcript.find.query()
    }

    /// 搜索行的计数（`(3/17)` / `(0/0)`）
    pub(crate) fn find_counter(&self) -> String {
        self.transcript.find.counter()
    }

    /// 命中的行下标（只给用例断言「命中数与顺序」用）
    #[cfg(test)]
    pub(crate) fn find_hits(&self) -> &[usize] {
        self.transcript.find.hits()
    }

    // ==================== 查询 ====================

    /// 打开搜索行（`Ctrl+F` / `/find`）；`query` 为空时只是「待输入」
    pub(crate) fn find_open(&mut self, query: &str) {
        self.transcript.find.active = true;
        self.transcript.find.query = query.to_string();
        self.transcript.find.index = 0;
        self.find_refresh();
        // ⚠️ 高亮是**画进行里**的（`rows::paint_hits`）：不推进版本号，搜索开了也看不见命中
        self.touch();
        self.dirty = true;
        // 有词就直接跳到第一处命中：用户敲 `/find kw` 想要的是「带我去」，不是「打开一个输入框」
        self.find_jump_to_current();
    }

    /// 关闭搜索行：**滚动位置不动**（用户按 Esc 是想继续读，不是想回底部）
    pub(crate) fn find_close(&mut self) {
        self.transcript.find.active = false;
        self.transcript.find.query.clear();
        self.transcript.find.hits.clear();
        self.transcript.find.index = 0;
        // 高亮要立刻从行里消失（同上）
        self.touch();
        self.dirty = true;
    }

    /// 敲一个字符进查询词（搜索态下输入框内容**不动**）
    pub(crate) fn find_push(&mut self, c: char) {
        self.transcript.find.query.push(c);
        self.transcript.find.index = 0;
        self.find_refresh();
        self.touch();
        self.dirty = true;
        self.find_jump_to_current();
    }

    /// 退格删查询词（删空 = 清命中表，但仍留在搜索态）
    pub(crate) fn find_backspace(&mut self) -> bool {
        if self.transcript.find.query.pop().is_none() {
            return false;
        }
        self.transcript.find.index = 0;
        self.find_refresh();
        self.touch();
        self.dirty = true;
        true
    }

    /// 按内容重算命中表（查询词变了 / 内容变了都走这里）
    pub(crate) fn find_refresh(&mut self) {
        self.transcript.refresh_find();
    }

    // ==================== 跳转 ====================

    /// 下一个命中（`↓` / `Enter`），到末尾回到第一个
    pub(crate) fn find_next(&mut self) {
        if self.transcript.find.hits.is_empty() {
            return;
        }
        self.transcript.find.index = (self.transcript.find.index + 1) % self.transcript.find.hits.len();
        // 当前命中的**位置变了**（高亮要跟着走）
        self.touch();
        self.dirty = true;
        self.find_jump_to_current();
    }

    /// 上一个命中（`↑` / `Shift+Enter`），到开头回到最后一个
    pub(crate) fn find_prev(&mut self) {
        if self.transcript.find.hits.is_empty() {
            return;
        }
        let n = self.transcript.find.hits.len();
        self.transcript.find.index = (self.transcript.find.index + n - 1) % n;
        self.touch();
        self.dirty = true;
        self.find_jump_to_current();
    }

    /// 把当前命中滚进视口
    ///
    /// `scroll` 是「距底部几行」，所以要用**视觉行**换算：`scroll = total - visual`。
    /// 视觉行只有行缓存算得出来（折行的结果）—— 缓存还没建过（首帧之前）就先不动，
    /// 下一次跳转自然会到位，不必在这里自己估一遍行数。
    fn find_jump_to_current(&mut self) {
        let Some(idx) = self.transcript.find.current() else {
            return;
        };
        let Some(cache) = self.transcript.rows.as_ref() else {
            return;
        };
        let Some(visual) = cache.visual_line(idx) else {
            return;
        };
        let total = u32::from(cache.total());
        self.viewport.scroll = u16::try_from(total.saturating_sub(visual)).unwrap_or(u16::MAX);
    }

    /// 这一行在搜索里的高亮标记：`None` = 没命中 / 没在搜索；`Some(true)` = 当前命中
    pub(crate) fn find_mark(&self, index: usize) -> Option<bool> {
        if !self.transcript.find.active {
            return None;
        }
        if self.transcript.find.current() == Some(index) {
            return Some(true);
        }
        self.transcript.find.hits.contains(&index).then_some(false)
    }

    // ==================== 按键（搜索态是「输入框之上、补全之下」的一层） ====================

    /// 搜索态下的按键；返回 `true` = 这个键被搜索消费了
    ///
    /// 只认「打字 / 退格 / ↑↓ / Enter / Esc」：其余（Tab、Ctrl+O 等）落到下面原有的分支，
    /// 于是搜索开着时 `Ctrl+O` 仍能展开工具块 —— 搜索不该把界面冻住。
    pub(crate) fn key_for_find(&mut self, key: super::Key) -> bool {
        use super::Key;
        match key {
            Key::Char(c) if !c.is_control() => {
                self.find_push(c);
                true
            }
            Key::Newline => {
                // Shift+Enter 在搜索里 = 上一个命中（与「↑」同义）
                self.find_prev();
                true
            }
            Key::Backspace => {
                self.find_backspace();
                true
            }
            Key::Enter => {
                self.find_next();
                true
            }
            Key::Up => {
                self.find_prev();
                true
            }
            Key::Down => {
                self.find_next();
                true
            }
            Key::Esc => {
                self.find_close();
                true
            }
            _ => false,
        }
    }
}

/// 一行是否命中（`text` / `detail` / 正文 / 差异块都算 —— 用户找的是「屏幕上能看见的字」）
///
/// 大小写不敏感：TUI 里没法挑「区分大小写」，而找 `ExecuteCommand` 时用户真正在意的
/// 是「哪个工具被调了」。
fn line_matches(line: &super::line::OutLine, lower_query: &str) -> bool {
    // 思考行折叠时正文不可见：只有展开态才把 body 算进命中
    let body = if line.kind == LineKind::Thinking && line.collapsed {
        ""
    } else {
        &line.body
    };
    let hit = |s: &str| s.to_lowercase().contains(lower_query);
    hit(&line.text)
        || hit(&line.detail)
        || hit(body)
        || line.blocks.iter().any(|b| {
            hit(&b.path) || hit(&b.old_string) || hit(&b.new_string)
        })
}
