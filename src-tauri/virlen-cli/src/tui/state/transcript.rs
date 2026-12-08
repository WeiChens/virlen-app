//! 对话内容组：`transcript` 的**唯一**读写点 + 它的行缓存。
//!
//! 为什么单独一组：`transcript` 是「按 id 记账」（`assistant_blocks` / `tool_rows` / `thinking_blocks`
//! 存的是**绝对下标**）与「渲染缓存」两件事的共同宿主 —— 任何一次 `push` / 前插 / 裁剪都必须同时
//! 修正三张下标表，把它们与其它状态混在一起写，迟早出现「只改了一半」的错行 bug。
//!
//! 内容模型是**累积**的（全屏 alt-screen 没有终端原生滚动区，滚动由 `scroll` 自己算）。
//! 顺序输出模式（`plain`）不读这里 —— 它自己打印。

use super::*;
use ratatui::text::Line;
use std::collections::{HashMap, HashSet};

/// transcript 保留的最大逻辑行数（超出从**头部**丢，见 [`TranscriptState::trim`]）
///
/// 全屏模式下没有终端原生滚动区，内容全在内存里：长会话（尤其反复 `execute_command`）必须有个
/// 上限，否则越用越卡。3000 行已经远超「一次会话回看」的实际需要。
pub(crate) const TRANSCRIPT_MAX_LINES: usize = 3000;

/// 工具实时输出在内存里保留的最大字符数（超出丢头部）
pub(crate) const TOOL_TAIL_MAX: usize = 4000;

/// 本次进程的对话内容 + 按 id 记的位置表 + 行缓存
#[derive(Debug)]
pub(crate) struct TranscriptState {
    /// 本次进程的完整对话内容（累积，不固化、不丢）
    pub(crate) lines: Vec<OutLine>,
    /// 各条助手消息的正文块在 `lines` 里的下标（key = `messageId`）
    ///
    /// 必须按 id 认块，不能用「当前正在追加的那一块」：一次工具调用的两个事件是交错到达的（工具行先到、
    /// 收尾帧后到），只记「当前块」会把收尾帧当成新消息再插一块 → 正文整段重复，而且下一轮的增量会接着写
    /// 进那一块（看着像「工具输出来到了下一轮回复后面」，见 `docs/agents/06-pitfalls-toolchain.md`）。
    pub(crate) assistant_blocks: HashMap<String, usize>,
    /// 工具行在 `lines` 里的下标（key = tool_call id）—— 结束时**原地**改状态图标
    pub(crate) tool_rows: HashMap<String, usize>,
    /// 已经打过「工具开始行」的 tool_call id（同一次调用会来两帧，必须去重）
    pub(crate) started_tools: HashSet<String>,
    /// 工具实时输出尾部（只留尾部：长命令的输出可以无限长，不能全留在内存里）
    pub(crate) tool_tail: String,
    /// 各条消息的思考**行**在 `lines` 里的下标（key = `messageId`）
    ///
    /// 与 `assistant_blocks` 同一条「按 id 各记各的账」口径：思考与正文的增量是**交错**到达的，
    /// 只有分开记账才不会把思考写进正文里（正文里那个 `▸ 思考（N 字）` 行就是这条记录指向的）。
    pub(crate) thinking_blocks: HashMap<String, usize>,
    /// 是否显示思考区（`Ctrl+T` / `/think off`）：`false` = 整屏不画思考行（内容仍留着，切回即显）
    pub(crate) show_thinking: bool,
    /// 会话内搜索（产品 PF）：搜索行 / 命中表 / 当前命中
    ///
    /// 放在内容组是因为命中表的元素就是 `lines` 的下标：切会话 / 裁剪时必须与内容一起失效。
    pub(crate) find: FindState,
    /// 内容的**版本号**（每来一个事件就推进）—— 渲染缓存靠它失效，见 [`RowsCache`]
    pub(crate) rev: u64,
    /// 行缓存（宽度 / 版本 / spinner 帧任一变化才重排）
    pub(crate) rows: Option<RowsCache>,
    /// 「是否存在运行中的工具行」的**派生缓存**（key = `rev`）
    ///
    /// 每帧要用它决定 spinner 帧要不要参与失效；直接 `lines.iter().any(kind == Tool)` 是
    /// O(行数)（3000 行每帧扫一遍）。不手工增减计数：那种计数器漏一处就是 spinner 永远不动 /
    /// 永远在动 —— 派生值跟着 `rev` 走，内容不变就命中缓存，内容一变就重算。
    pub(crate) running_tool: Option<(u64, bool)>,
    /// 真正重排过多少次（只被回归用例的访问器读；发布构建里只写不读，不占任何东西）
    pub(crate) rows_builds: u64,
}

impl TranscriptState {
    pub(crate) fn new() -> Self {
        Self {
            lines: Vec::new(),
            assistant_blocks: HashMap::new(),
            tool_rows: HashMap::new(),
            started_tools: HashSet::new(),
            tool_tail: String::new(),
            thinking_blocks: HashMap::new(),
            show_thinking: true,
            find: FindState::default(),
            rev: 0,
            rows: None,
            running_tool: None,
            rows_builds: 0,
        }
    }

    /// 内容变了：推进版本号让行缓存失效
    ///
    /// ⚠️ **每一个内容写入点都必须调**（`push` / `insert_at` / `prepend` / `clear` 已经自带）：
    /// 行缓存只按 `rev` 失效，漏一处的症状不是「少画一行」，而是「新内容压根不上屏」——
    /// 曾经只靠 `apply` 入口那一处 touch，于是按键路径写进来的行（提交的用户消息、`/copy` 的
    /// 回显、`Ctrl+C` 清空草稿的提示）要等下一个引擎事件才出现。
    ///
    /// 而 `tick` / 滚动 / 改输入框不能调，否则缓存永远不会命中。
    pub(crate) fn touch(&mut self) {
        self.rev = self.rev.wrapping_add(1);
    }

    /// 命中表按当前内容重算（内容写完就调；搜索没开也安全）
    pub(crate) fn refresh_find(&mut self) {
        self.find.refresh(&self.lines);
    }

    /// 有没有**运行中**的工具行（`LineKind::Tool`；完成的行会原地翻成 `ToolOk`/`ToolFail`）
    ///
    /// 结果按 `rev` 缓存 —— 每帧都问，而缓存命中时只是两次整数比较。
    pub(crate) fn has_running_tool(&mut self) -> bool {
        if let Some((rev, v)) = self.running_tool {
            if rev == self.rev {
                return v;
            }
        }
        let v = self.lines.iter().any(|l| l.kind == LineKind::Tool);
        self.running_tool = Some((self.rev, v));
        v
    }

    /// 追加一行（并做超限裁剪；搜索开着时命中表跟着重算）
    pub(crate) fn push(&mut self, line: OutLine) {
        self.lines.push(line);
        self.trim();
        self.touch();
        if self.find.active() {
            self.refresh_find();
        }
    }

    /// 在 `index` 处插入一行（并把按 id 记的**绝对下标**整体右移）
    ///
    /// 为什么不能一律 `push`：思考行必须落在它那条消息的正文之前，而正文可能先到
    /// （思考与正文的增量交错到达）—— 直接追加会让思考跑到回复下面，读起来像两个回合。
    pub(crate) fn insert_at(&mut self, index: usize, line: OutLine) {
        let index = index.min(self.lines.len());
        self.shift_from(index, 1);
        self.lines.insert(index, line);
        self.trim();
        self.touch();
        if self.find.active() {
            self.refresh_find();
        }
    }

    /// 尾部裁剪：超出行数上限时从头部丢，并把按 id 记的下标整体左移
    ///
    /// 下标是**绝对位置**（`lines` 的索引），丢头部会让它们全部错位 —— 不修正的话
    /// 后续的「原地更新工具行 / 追加正文块」会写错行（症状：正文长到别的消息里、工具图标不翻）。
    ///
    /// ⚠️ 被钉住的（`pinned`，用户主动加载的历史）不裁：刚上滑读出来的内容不该在下一次
    /// `push` 时就消失。全是 pinned 时**停止增长**（记日志），不 panic、也不误删。
    pub(crate) fn trim(&mut self) {
        if self.lines.len() <= TRANSCRIPT_MAX_LINES {
            return;
        }
        // ① pinned 自身也有上限：超了按 FIFO 取消最老的（防 OOM；最新加载的那批优先保留）
        let pinned = self.lines.iter().filter(|l| l.pinned).count();
        if pinned > TRANSCRIPT_MAX_LINES {
            let mut left = pinned - TRANSCRIPT_MAX_LINES;
            for line in self.lines.iter_mut() {
                if left == 0 {
                    break;
                }
                if line.pinned {
                    line.pinned = false;
                    left -= 1;
                }
            }
            crate::tui::term::log(&format!(
                "transcript 钉住的行超过上限（{pinned}），已按 FIFO 取消 {} 行",
                pinned - TRANSCRIPT_MAX_LINES
            ));
        }
        // ② 从最老的**未钉住**行开始丢，直到回到上限
        let lines = std::mem::take(&mut self.lines);
        let n = lines.len();
        let mut drop = vec![false; n];
        let mut left = n - TRANSCRIPT_MAX_LINES;
        for (i, line) in lines.iter().enumerate() {
            if left == 0 {
                break;
            }
            // 绝不动**最新那一行**：它就是刚写进来的内容，丢了等于「发了消息却看不见」
            if i + 1 == n {
                break;
            }
            if !line.pinned {
                drop[i] = true;
                left -= 1;
            }
        }
        if left > 0 {
            // 全是 pinned：不丢（宁可不增长，也不删用户要看的东西）
            self.lines = lines;
            crate::tui::term::log(&format!(
                "transcript 已达 {n} 行且全部被钉住，暂停裁剪（下次 push 再试）"
            ));
            return;
        }
        let mut shift = vec![0usize; n + 1];
        let mut keep = Vec::with_capacity(TRANSCRIPT_MAX_LINES);
        for (i, line) in lines.into_iter().enumerate() {
            shift[i + 1] = shift[i] + usize::from(drop[i]);
            if !drop[i] {
                keep.push(line);
            }
        }
        self.lines = keep;
        // 下标表一次平移：被删的条目丢掉，其余减去「它前面被删了几行」
        for map in self.maps_mut() {
            map.retain(|_, i| *i < n && !drop[*i]);
            for i in map.values_mut() {
                *i -= shift[*i];
            }
        }
    }

    /// 一页更早的历史插到**顶部**（上滑回补）。
    ///
    /// 两件事必须一起做：
    /// 1. 按 id 记的三张下标表**整体右移** —— 它们是 `lines` 的绝对位置，前插会让它们全部错位
    ///    （症状：流式正文写进历史里、工具图标翻错行）；
    /// 2. **不能 trim**：这段是用户主动要看的，刚加载就被裁掉等于白读（超越上限时交给下一次 `push`）。
    pub(crate) fn prepend(&mut self, lines: Vec<OutLine>) {
        let n = lines.len();
        if n == 0 {
            return;
        }
        self.shift_from(0, n);
        self.lines.splice(0..0, lines);
        self.touch();
    }

    /// 整块换掉（切会话）：内容、记账表、工具尾部、搜索命中一起丢
    ///
    /// 旧内容属于上一个会话，留着会让两段对话真的读串（而且用户无法分辨哪句是哪段）。
    /// 按 id 记的那些下标表也一并清空 —— 它们指向旧内容的**绝对位置**。
    pub(crate) fn clear(&mut self) {
        self.lines.clear();
        self.assistant_blocks.clear();
        self.tool_rows.clear();
        self.started_tools.clear();
        self.tool_tail.clear();
        // 思考是按 `messageId` 记的：旧会话的条目跟着一起丢（否则切回来会拼错文字）
        self.thinking_blocks.clear();
        // 搜索命中的是旧会话的行：留着就会「搜到一段已经不在屏幕上的文字」
        self.find = FindState::default();
        self.touch();
    }

    /// 整段对话的纯文本（`/copy all`）：用户 / 助手正文原样，工具压成一行摘要
    pub(crate) fn text(&self) -> String {
        let mut out = String::new();
        for l in &self.lines {
            match l.kind {
                LineKind::User | LineKind::UserEdited => {
                    out.push_str(&format!("## 你\n{}\n\n", l.text))
                }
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

    /// 三张「按 id 记绝对下标」的表：任何整体位移都必须**同进同退**
    ///
    /// ⚠️ 唯一源：新增第四张下标表时必须加进这个列表，否则前插 / 裁剪之后它会静默错位。
    fn maps_mut(
        &mut self,
    ) -> [&mut HashMap<String, usize>; 3] {
        [
            &mut self.assistant_blocks,
            &mut self.tool_rows,
            &mut self.thinking_blocks,
        ]
    }

    /// 把 `>= index` 的下标整体右移 `by` 行（前插 / 中间插入共用）
    fn shift_from(&mut self, index: usize, by: usize) {
        for map in self.maps_mut() {
            for i in map.values_mut() {
                if *i >= index {
                    *i += by;
                }
            }
        }
    }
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
/// * `rev`：内容的版本（[`TranscriptState::touch`] 推进）；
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
    /// 可点击的行：`(逻辑行下标, 点击目标)` —— `rows::build_marked` 上报，
    /// 渲染期再换算成屏幕矩形去登记（状态机不自己算排版）
    marks: Vec<(usize, ClickTarget)>,
    /// `line_start[t]` = 第 t 条 transcript 行的首个逻辑行（搜索跳转用；与 `marks` 同一次构建产出）
    line_start: Vec<u32>,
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

    /// 本帧可点的行：`(首个视觉行, 视觉行数, 点击目标)`
    ///
    /// 视觉行号是折行的结果，只有这里才算得出来；状态机只负责报「哪条逻辑行可点」。
    pub(crate) fn mark_clicks(&self) -> Vec<(u32, u32, ClickTarget)> {
        self.marks
            .iter()
            .filter_map(|(logical, target)| {
                let top = *self.prefix.get(*logical)?;
                let end = self.prefix.get(*logical + 1).copied().unwrap_or(top);
                Some((top, end.saturating_sub(top).max(1), *target))
            })
            .collect()
    }

    /// 逻辑行 → 它的**首个视觉行**下标（0 起；越界给 `None`）
    ///
    /// 搜索跳转用：`scroll` 是「距底部几行」，要拿视觉行才换算得出
    /// （`scroll = total - visual`）。注意入参是 transcript 下标，不是逻辑行 —— 一条
    /// transcript 行可能出好几行（多行正文 / 用户块的内边距），两者不是一回事。
    pub(crate) fn visual_line(&self, transcript_index: usize) -> Option<u32> {
        let logical = *self.line_start.get(transcript_index)? as usize;
        self.prefix.get(logical).copied()
    }
}

// ==================== 跨组门面（调用点零改动） ====================

impl UiState {
    /// 只读内容（`view` / `/copy` / 测试读它）
    pub(crate) fn transcript(&self) -> &[OutLine] {
        &self.transcript.lines
    }

    /// 内容变了：推进版本号（见 [`TranscriptState::touch`]）
    ///
    /// 顺手清掉选区（T6）：选区存的是**屏幕坐标**，内容一变它就指向别的文字了。
    /// 唯一落点在这里 —— `TranscriptState::touch` 拿不到视口，散在各写入点必漏。
    pub(crate) fn touch(&mut self) {
        self.transcript.touch();
        self.viewport.sel = None;
    }

    /// 追加一行（唯一内容写入入口之一；另一个是 [`Self::insert_at`]）
    pub(crate) fn push(&mut self, line: OutLine) {
        self.transcript.push(line);
    }

    /// 在 `index` 处插入一行（思考行要落在正文之前）
    pub(crate) fn insert_at(&mut self, index: usize, line: OutLine) {
        self.transcript.insert_at(index, line);
    }

    /// transcript 整块换掉（切会话）+ 回到跟随底部
    pub(crate) fn reset_transcript(&mut self, lines: Vec<OutLine>) {
        self.transcript.clear();
        self.viewport.scroll = 0;
        for l in lines {
            self.push(l);
        }
    }

    /// 一页更早的历史插到顶部（上滑回补）
    pub(crate) fn prepend_transcript(&mut self, lines: Vec<OutLine>) {
        self.transcript.prepend(lines);
        // 命中表存的是 `lines` 下标：前插会让它们整体错位
        if self.transcript.find.active() {
            self.find_refresh();
        }
        self.dirty = true;
    }

    /// 本帧要画的 transcript 行（必要时重排并缓存）—— `view` 每帧调一次
    ///
    /// 三件事：① 判断缓存是否过期（宽度 / 内容版本 / spinner 帧）；② 过期才重排（`rows::build`
    /// + 每行折行高度）；③ 把缓存借出去。纯滚动帧走到这里只是做几次比较。
    pub(crate) fn transcript_rows(&mut self, width: u16) -> &RowsCache {
        // 工具行的 spinner 图标按帧号转：**只有存在运行中的工具行时**帧号才应该参与失效
        // （否则空闲时每 100ms 就白重排一次整段对话）
        let running = self.transcript.has_running_tool();
        let spin = if running { self.frame } else { 0 };
        let stale = match self.transcript.rows.as_ref() {
            Some(c) => c.width != width || c.rev != self.transcript.rev || c.spin != spin,
            None => true,
        };
        if stale {
            let built = crate::tui::view::rows::build_marked(self, width);
            let prefix = crate::tui::view::rows::measure(&built.lines, width);
            self.transcript.rows = Some(RowsCache {
                width,
                rev: self.transcript.rev,
                spin,
                lines: built.lines,
                prefix,
                marks: built.marks,
                line_start: built.line_start,
            });
            self.transcript.rows_builds += 1;
        }
        // 上面要么命中缓存、要么刚填好 —— 这里只为「理论上不可能」留一个空缓存，
        // 不写 `expect`（`tui/` 非测试代码的 panic 路径由 T0 的源码扫描钉死）
        let (rev, rows) = (self.transcript.rev, &mut self.transcript.rows);
        rows.get_or_insert_with(|| RowsCache {
            width,
            rev,
            spin,
            lines: Vec::new(),
            prefix: vec![0],
            marks: Vec::new(),
            line_start: Vec::new(),
        })
    }

    /// 已经构建好的行缓存（`transcript_rows` 之后必然有；没画过一帧时是 `None`）
    pub(crate) fn rows_cache(&self) -> Option<&RowsCache> {
        self.transcript.rows.as_ref()
    }

    /// 真正重排过多少次（用例断言「纯滚动不重排」；`VIRLEN_CLI_TUI_STATS` 也读它）
    pub(crate) fn rows_builds(&self) -> u64 {
        self.transcript.rows_builds
    }

    /// 某条消息已收到的思考字数（仅测试：证「思考与正文各记各的账」）
    #[cfg(test)]
    pub(crate) fn thinking_len(&self, msg_id: &str) -> usize {
        self.transcript
            .thinking_blocks
            .get(msg_id)
            .and_then(|i| self.transcript.lines.get(*i))
            .map(|l| l.body.chars().count())
            .unwrap_or(0)
    }

    /// 是否显示思考区（`Ctrl+T` / `/think off`）
    pub(crate) fn show_thinking(&self) -> bool {
        self.transcript.show_thinking
    }

    /// 是不是「无会话」首页：transcript 全空 → 整屏只画字标 + 居中输入块。
    ///
    /// 判定只认**内容**：第一句话（或第一条提示 / 错误 / 历史预览）一进来就切回常规布局 ——
    /// 首页看不见消息区，留着内容不画就等于把它吐了。
    pub(crate) fn landing(&self) -> bool {
        self.transcript.lines.is_empty()
    }
}
