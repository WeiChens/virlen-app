//! `chat` 的纯渲染 —— `&UiState` → 一整帧（用 `TestBackend` 可断言，无需真终端）。
//!
//! 两种布局：
//! * **无会话首页**（`st.landing()`：transcript 全空）—— 字标 + 居中输入块 + 提示行 + 右下角版本号，
//!   没有 header / footer（见 `home.rs`）；
//! * **常规全屏**：
//!
//! ```text
//!  会话          |  ▌ virlen  重构 tui 布局             virlen-app | deepseek-chat   ← header
//!                |                                                             ← 空行
//!  ▌ 重构 tui 布局  |  ▌ 用户消息（左侧品牌竖条 + 略亮面板）                      ← transcript
//!    上一个会话    |    助手正文（缩进 3 列，markdown-lite）
//!                |    ⠋ execute_command  cargo test            （工具行）
//!                |                                                             ← 空行
//!                |                                          跳转到底部 ↓  ← 面板**外**的外边距行（非底部才出现，可点）
//!  + 新建会话     |   ▌  输入内容…                                              ← 输入块（左右各留 1 列外边距）
//!                |   ▌  virlen | deepseek-chat | 强度 高            36% · 12.3k
//!                |  ╹▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀
//!                |  ⠋ 思考中 3.2s       / 命令 | PgUp/PgDn/滚轮 翻页   ← footer
//! ```
//!
//! 左侧边栏只在整宽 ≥ [`sidebar::MIN_AREA_WIDTH`] 时出现（窄终端优先保主区）；
//! 会话比可见行多时用**滚轮**翻（指针落在侧边栏上就滚它，否则滚消息区），标题行右侧给出 `起点-终点/总数`。
//!
//! 三条 Windows conhost 的硬约定（真机踩过，改动前先看 `docs/agents/07-pitfalls-cli.md` §11.19–11.21）：
//! 1. **任何一行都不许碰屏幕最后 `RIGHT_MARGIN` 列**：写到最后一格会留下「待换行」，在屏底兑现时
//!    整屏上滚一行，而 ratatui 不知道；
//! 2. **整帧逐格重画**（`CellDiffOption::AlwaysUpdate`）：conhost 在「宽字符被窄字符替换」时不会清掉
//!    第 2 列，diff 会留下半个汉字；
//! 3. **歧义宽度字符**（`·` / `—` / `▀` …）在 CJK 字体下由终端按 2 列推进、ratatui 按 1 列。
//!    搁满宽度的行（header / 输入块元信息 / footer / 消息面板）里最多允许 **1 个**（就是左侧竖条
//!    `▌`），多出来的 1 列正好落在右边那 2 列保留区里；分隔符一律用 ASCII `|`。

pub(crate) mod completion;
pub(crate) mod dialog;
/// 差异块渲染（产品 PD）：`src/diff.rs` 排好版，这里只上色 + 加缩进
pub(crate) mod diff;
pub(crate) mod draw;
/// 键位帮助浮层（产品 PI，`F1`）：数据在 `commands::KEY_HINTS`，这里只排版
pub(crate) mod help;
pub(crate) mod home;
pub(crate) mod markdown;
/// 消息块（用户 / 助手正文 / 思考区）：一条 `OutLine` 长成多行的块
pub(crate) mod message_block;
pub(crate) mod panel;
/// 单行块（提示 / 错误 / 顶部历史提示）
pub(crate) mod plain_block;
pub(crate) mod prompt;
pub(crate) mod rows;
pub(crate) mod sidebar;
/// 帧断言工具（T0 护栏）：一份宽度 / 歧义宽度字符的口径，新块只走它
#[cfg(test)]
pub(crate) mod testkit;
pub(crate) mod text;
/// 工具块（摘要 / 结果 / 展开正文与 diff / 实时输出尾部）
pub(crate) mod tool_block;

use crate::tui::state::{ClickTarget, UiState};
use crate::tui::theme::theme;
use ratatui::buffer::CellDiffOption;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::Span;
use ratatui::widgets::{Paragraph, Wrap};
use ratatui::Frame;

/// 画面右侧永远不画的列数（见文件头约定 #1）
pub(crate) const RIGHT_MARGIN: u16 = 2;
/// 正文 / 工具行的缩进（列）
///
/// 放在这里而不是 `rows.rs`：`diff` / `tool_block` / `message_block` / `plain_block` 都要用它，
/// 谁也不应该反过来依赖编排层。
pub(crate) const INDENT: usize = 3;
/// 展开后的正文 / diff 的缩进：与工具结果行 `⎿` 后面的文字对齐（`INDENT + 2`）
pub(crate) const INDENT_BODY: usize = INDENT + 2;
/// 太小就只画一行提示（用户拖窗口时会真的发生，不能 panic）
const MIN_WIDTH: u16 = 8;
const MIN_HEIGHT: u16 = 4;

/// 画一帧
pub(crate) fn render(f: &mut Frame, st: &mut UiState) {
    // 可点区域每帧重算（布局一变旧坐标就作废）—— 必须在任何提前 return 之前清。
    // 侧边栏矩形同理：滚轮靠它分流（指针在侧边栏上 = 翻会话清单），没画就清成 `None`。
    // 消息区矩形同理：鼠标拖选只在它里面成立。
    st.clear_clicks();
    st.set_sidebar_zone(None);
    st.clear_transcript_view();
    let outer = f.area();
    let area = Rect {
        width: outer.width.saturating_sub(RIGHT_MARGIN),
        ..outer
    };
    if area.width < MIN_WIDTH || area.height < MIN_HEIGHT {
        // 极端尺寸：一行提示，别 panic、也别越界
        draw::fill_row(f.buffer_mut(), area.x, area.y, area.width, Style::default());
        draw::text_at(
            f.buffer_mut(),
            area.x,
            area.y,
            area.width,
            "窗口太小",
            Style::default().fg(theme().muted),
        );
        mark_full_repaint(f, outer, area.width);
        return;
    }

    // 无会话首页：整屏只有字标 + 居中输入块 + 提示行（见 `home.rs`）。
    // 交互 / 选择面板理论上不会在首页出现（要有一次回合才会有），但真出现了也不能让它隐形
    // —— 否则按键全被面板吃掉、界面却什么都没有，用户只能 Ctrl+C。
    // 侧边栏在首页也画：那正是「想换一个会话」的时候。
    let content_width = area.width;
    if st.landing() {
        let (side, main) = split_sidebar(area);
        if let Some(side) = side {
            sidebar::render(f, st, side);
        }
        let cursor = home::render(f, st, main);
        // 首页也能呼出帮助（`F1` 在无会话时照样有用：用户正是在这个时候不知道能敲什么）
        if st.help_open() {
            help::render(f, st, main);
        }
        let outcome = dialog::render(f, st, main);
        // 帮助盖着时不显示输入框光标（同上：不许暗示「能一边看帮助一边打字」）
        set_cursor(f, outcome, if st.help_open() { None } else { cursor });
        mark_full_repaint(f, outer, content_width);
        return;
    }

    let (side, area) = split_sidebar(area);
    if let Some(side) = side {
        sidebar::render(f, st, side);
    }

    let prompt_h = prompt::height(st, area.width).min(area.height.saturating_sub(3));
    let chunks = Layout::vertical([
        Constraint::Length(1),        // header
        Constraint::Length(1),        // 空行
        Constraint::Min(1),           // transcript
        Constraint::Length(prompt_h), // 输入块
        Constraint::Length(1),        // footer
    ])
    .split(area);

    // 搜索行（产品 PF）占消息区顶部一行（行高从消息区里扣）：退出搜索就自动还原。
    // 消息区只剩一行时**不占**（否则正文区高度变 0，屏幕上一片空）—— 宁可叠在这里也要看得见内容。
    let find_area = (st.find_active() && chunks[2].height >= 2).then(|| Rect {
        height: 1,
        ..chunks[2]
    });
    let transcript_area = match find_area {
        Some(r) => Rect {
            y: r.y + r.height,
            height: chunks[2].height.saturating_sub(r.height),
            ..chunks[2]
        },
        None => chunks[2],
    };

    // transcript 的可见行数决定 PgUp/PgDn 的步长（状态机不碰终端，由这里下发）
    st.set_view_rows(transcript_area.height);

    render_header(f, st, chunks[0]);
    if let Some(r) = find_area {
        render_find_row(f, st, r);
    }
    render_transcript(f, st, transcript_area);
    let cursor = prompt::render(f, st, chunks[3]);
    render_footer(f, st, chunks[4]);
    // 补全浮层：贴着输入块上沿往上长（只许落在消息区里）。传的是**去掉外边距后**的块矩形，
    // 否则浮层比输入块向左偏一列（看着像没对齐）
    completion::render(f, st, prompt::block_rect(chunks[3]), transcript_area);

    // 浮层最后画（盖在最上面）。授权 / 选择面板是**显式选择**，不显示文本光标（留光标会暗示
    // 「这里可以打字」—— 那正是旧实现「回车即放行」被误触的根源）；`user_choice` 的行输入要光标。
    // 帮助浮层排在授权之前：授权是安全闸门，永远在最上层。
    if st.help_open() {
        help::render(f, st, area);
    }
    let outcome = dialog::render(f, st, area);
    // 帮助盖着时不显示输入框光标（否则看着像能一边看帮助一边打字）
    set_cursor(f, outcome, if st.help_open() { None } else { cursor });
    // ⚠️ 传的是**切分前**的内容宽度：`mark_full_repaint` 拿它当「每行前几列要强制重绘」，
    // 传主区宽度会把侧边栏右边那一整块排除在外（于是那几列靠 diff，宽字符残影就回来了）。
    mark_full_repaint(f, outer, content_width);
}

/// 光标落点：浮层里的行输入 > 输入框；浮层开着且不收字符时**不显示**光标
fn set_cursor(f: &mut Frame, outcome: dialog::Outcome, prompt_cursor: Option<Position>) {
    match (outcome.cursor, outcome.open) {
        (Some(pos), _) => f.set_cursor_position(pos),
        (None, false) => {
            if let Some(pos) = prompt_cursor {
                f.set_cursor_position(pos);
            }
        }
        (None, true) => {}
    }
}

/// 把可用区域切成「侧边栏 + 主区」；窄终端不画侧边栏（只有主区）
///
/// 侧边栏与主区分开算而不是用 `Layout`：主区的每一列都要被消息区 / 输入块 / 浮层共用
/// 同一套坐标，两个 `Rect` 比一个 `Vec<Rect>` 更难算错。
fn split_sidebar(area: Rect) -> (Option<Rect>, Rect) {
    if !sidebar::visible(area.width) {
        return (None, area);
    }
    let side = Rect {
        width: sidebar::WIDTH,
        ..area
    };
    let main = Rect {
        x: area.x + sidebar::WIDTH,
        width: area.width - sidebar::WIDTH,
        ..area
    };
    (Some(side), main)
}

/// header：品牌 + 会话标题（左）／工作目录 · 模型 · 上下文占用（右）
fn render_header(f: &mut Frame, st: &UiState, area: Rect) {
    let t = theme();
    let title = {
        let title = st.status.title.trim();
        if title.is_empty() {
            "新会话".to_string()
        } else {
            // 标题过长时截断（右边还要放工作目录 / 模型 / 占用）
            text::truncate(title, usize::from(area.width.saturating_sub(20)))
        }
    };
    let left = vec![
        Span::styled(
            "▌ ",
            Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "virlen",
            Style::default().fg(t.accent).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("  {title}"), Style::default().fg(t.text)),
    ];
    let mut right: Vec<Span<'static>> = Vec::new();
    // ⚠️ 分隔符用 ASCII `|`：`·` / `—` 是「歧义宽度」字符，CJK 字体下终端按 2 列推进而 ratatui
    //    按 1 列 —— 这一行是**撑满宽度**的，算错就会写到右侧保留列（见文件头约定 #1）
    let ws = st.status.workspace_short();
    if !ws.is_empty() {
        right.push(Span::styled(ws, Style::default().fg(t.muted)));
    }
    if !st.status.model.is_empty() {
        if !right.is_empty() {
            right.push(Span::styled(" | ", t.faint_style()));
        }
        right.push(Span::styled(
            st.status.model.clone(),
            Style::default().fg(t.muted),
        ));
    }
    if let Some(pct) = st.status.context_percent() {
        if !right.is_empty() {
            right.push(Span::styled(" | ", t.faint_style()));
        }
        // 上下文快满时变色警示（>=90% 红 + 粗体，>=70% 黄）。
        // 阈值**只影响颜色**，不参与任何闸门判断 —— 真正的压缩闸门是 core 的
        // `COMPRESS_MIN_RATIO = 0.4`，两者别混（否则改颜色会以为是改了策略）。
        let style = if pct >= 90 {
            Style::default().fg(t.error).add_modifier(Modifier::BOLD)
        } else if pct >= 70 {
            Style::default().fg(t.warning)
        } else {
            Style::default().fg(t.faint)
        };
        right.push(Span::styled(format!("ctx {pct}%"), style));
    }
    let buf = f.buffer_mut();
    draw::fill_row(buf, area.x, area.y, area.width, Style::default());
    draw::spans_at(
        buf,
        area.x,
        area.y,
        area.width,
        &draw::justify(left, right, area.width),
    );
}

/// transcript：内容按滚动偏移贴底渲染
///
/// 顺带把 `scroll` 收敛到真实上界（[`UiState::clamp_scroll`]）：这里是 `max_scroll` 的**唯一**
/// 知情人。不收敛的话，滚轮一次 spin（十几格连击）冲过顶后 `scroll` 会大于内容高度，而下面
/// 只是「钳住显示」——于是往回滚好几格屏幕不动，用户会认定滚轮坏了。
fn render_transcript(f: &mut Frame, st: &mut UiState, area: Rect) {
    // 行与折行高度都是缓存好的（`RowsCache`）：纯滚动帧一行 markdown 都不会重新解析，
    // 只把「屏幕上那几十行」的切片交给 `Paragraph`（旧写法每帧重排整段对话，滚动就卡）。
    let total = st.transcript_rows(area.width).total();
    let max_scroll = total.saturating_sub(area.height);
    st.clamp_scroll(max_scroll);
    // 内容还铺不满一屏（终端很高、窗口刚打开、或消息都很短）→ 主动回补更早的，
    // 不能让用户对着一半空白去猜「是不是没加载完」。
    if total < area.height {
        st.need_history();
    }
    let offset = max_scroll.saturating_sub(st.scroll());
    let Some(cache) = st.rows_cache() else {
        return;
    };
    let (lines, skip) = cache.slice(offset, area.height);
    // 可点击的工具摘要行：视觉行号到这一步才算得出来（折行的结果），所以登记放在渲染层
    let marks = cache.mark_clicks();
    let para = Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .scroll((skip, 0));
    f.render_widget(&para, area);
    let top = u32::from(offset);
    for (row_top, _, target) in marks {
        let Some(dy) = row_top.checked_sub(top).and_then(|d| u16::try_from(d).ok()) else {
            continue; // 滚出可见区（上半部分）或编不过来（极端高终端）
        };
        if dy >= area.height {
            continue;
        }
        st.add_click(Rect::new(area.x, area.y + dy, area.width, 1), target);
    }

    // 选区高亮 + 逐行文本快照（鼠标拖动复制，见 `state::UiState::selected_text`）
    paint_selection(f, st, area);
    // 快照**每帧都抓**：拖动与抬起可能落在同一个事件批次里（中间不画帧），
    // 只在「有选区时」才抓就会出现「拉得很快 → 什么都没复制到」。
    let rows = draw::row_texts(f.buffer_mut(), area);
    st.set_transcript_view(area, rows);
}

/// 选中的格子涂高亮（**只改底色，字符一个都不动** —— 复制走的是同一帧的文本快照）
///
/// 用底色而不是反显：消息面板本身有底色（`raised`），反显会把面板色与正文色对调，
/// 看上去像一段乱码；`mono` 主题没有颜色可用，才退回反显。
fn paint_selection(f: &mut Frame, st: &UiState, area: Rect) {
    let Some(((x0, y0), (x1, y1))) = st.selection() else {
        return;
    };
    let t = theme();
    let bottom = area.bottom().saturating_sub(1);
    let right = area.right().saturating_sub(1);
    let buf = f.buffer_mut();
    for y in y0..=y1.min(bottom) {
        if y < area.y {
            continue;
        }
        let from = if y == y0 { x0.max(area.x) } else { area.x };
        let to = if y == y1 { x1.min(right) } else { right };
        for x in from..=to {
            let cell = &mut buf[(x, y)];
            if t.fills {
                cell.set_bg(t.selection);
            } else {
                cell.modifier.insert(Modifier::REVERSED);
            }
        }
    }
}

/// 搜索行（产品 PF）：`⌕ 关键字  (3/17)` —— 占消息区顶部一行，退出搜索即消失
///
/// 不用框 / 底面：它只在搜索期间出现，一行文字已经足够说明「现在在找什么、一共几处」。
fn render_find_row(f: &mut Frame, st: &UiState, area: Rect) {
    let t = theme();
    let left = vec![
        Span::styled(" ⌕ ", Style::default().fg(t.accent)),
        Span::styled(st.find_query().to_string(), Style::default().fg(t.text)),
        Span::styled(format!("  {}", st.find_counter()), t.faint_style()),
    ];
    let right = vec![Span::styled(
        "Enter 下一条 | Esc 退出",
        t.faint_style(),
    )];
    let buf = f.buffer_mut();
    draw::fill_row(buf, area.x, area.y, area.width, Style::default());
    draw::spans_at(
        buf,
        area.x,
        area.y,
        area.width,
        &draw::justify(left, right, area.width),
    );
}

/// footer：左边状态（spinner + 重试 / 参数累积 / 已用时 + 队列 / 复制结果），右边键位提示
///
/// 左区文案按**宽度预算**逐级降级（见 [`UiState::retry_text`] / [`UiState::progress_text`]）：
/// 这一行是撑满宽度的，截断会把全角括号砍成半个（约定 #3），而 `justify` 在放不下时会把
/// 右边整块丢掉 —— 键位提示就白写了。只存在一个可点区域：「队列 N」（产品 PG）。
fn render_footer(f: &mut Frame, st: &mut UiState, area: Rect) {
    let t = theme();
    // 先把右边算出来：左区能占多少列取决于它
    let mut right: Vec<Span<'static>> = Vec::new();
    if st.interrupt_armed() {
        // 回合进行中按过一次 Esc：把「再按一次才真的取消」说在明处（warning 色）
        right.push(Span::styled(
            "再按一次 Esc 取消回合",
            Style::default().fg(t.warning),
        ));
    } else if !st.following() {
        // 只剩「离底部多远」这个信息：回到底部不再绑键位，靠输入块面板**外**上方那一行右边的
        // 可点「跳转到底部」（见 `view/prompt.rs`）—— 屏幕上看得见的东西就不用背键位。
        right.push(Span::styled(
            format!("↑ {} 行", st.scroll()),
            Style::default().fg(t.warning),
        ));
    } else if st.running() {
        right.push(Span::styled("Esc 取消", t.dim()));
        right.push(Span::styled(" | ", t.faint_style()));
        right.push(Span::styled("/ 命令 | Ctrl+C 退出", t.faint_style()));
    } else if st.busy() {
        right.push(Span::styled("请稍候 | Ctrl+C 退出", t.faint_style()));
    } else {
        // 「Enter 发送」/「Shift+Enter 换行」这类人人皆知的键位不再占 footer：省下来的位置
        // 留给真正需要被记住的东西（命令、翻页、退出）。
        right.push(Span::styled(
            "/ 命令 | PgUp/PgDn/滚轮 翻页 | Ctrl+C 退出",
            t.faint_style(),
        ));
    }
    let right_w: u16 = right.iter().map(|s| draw::disp_width(&s.content)).sum();

    let mut left: Vec<Span<'static>> = Vec::new();
    let mut queue_at: Option<(u16, u16)> = None;
    if st.busy() {
        let spinner = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧"][(st.frame() as usize) % 8];
        left.push(Span::styled(
            format!(" {spinner} "),
            Style::default().fg(t.accent),
        ));
        // 左区预算：整宽 - 右边键位 - spinner(3 列) - 1 列间隔
        let budget = area.width.saturating_sub(right_w).saturating_sub(3 + 1);
        if st.compressing() {
            left.push(Span::styled(
                "正在压缩上下文".to_string(),
                Style::default().fg(t.text),
            ));
        } else if let Some(txt) = st.retry_text(budget) {
            // 重试期间**替换**「思考中 Ns」：本回合已用时此刻不再是用户关心的信息
            left.push(Span::styled(txt, Style::default().fg(t.warning)));
        } else {
            let thinking = match st.elapsed_ms() {
                Some(ms) => format!("思考中 {:.1}s", ms as f64 / 1000.0),
                None => "思考中".to_string(),
            };
            let used = draw::disp_width(&thinking);
            left.push(Span::styled(thinking, Style::default().fg(t.text)));
            // 参数累积**追加**在后面（重试期间不会出现：那时模型还没开始写参数）
            if let Some(p) = st
                .progress_text(budget.saturating_sub(used).saturating_sub(3))
            {
                left.push(Span::styled(format!(" | {p}"), Style::default().fg(t.muted)));
            }
        }
    } else {
        left.push(Span::styled(" 就绪", Style::default().fg(t.faint)));
    }
    let used: u16 = left.iter().map(|s| draw::disp_width(&s.content)).sum();
    // 排队中的提问（回合进行中按的回车不会丢）—— 用警告色：用户需要知道“还有几句没发”，
    // 而且这一块可以点开取消（产品 PG）
    if st.queued_len() > 0 {
        let text = format!(" | 队列 {}（点此取消）", st.queued_len());
        let w = draw::disp_width(&text);
        // 只记「真画得下」的情形（否则点不到它）
        if used.saturating_add(w) <= area.width {
            queue_at = Some((used, w));
        }
        left.push(Span::styled(text, Style::default().fg(t.warning)));
    }
    // 拖选复制的结果（由 `UiEvent::CopyResult` 回灌：成败已定，不再猜）
    if let Some(note) = st.copy_notice() {
        // 失败用 error 色：复制不成功就是没成功，不能用「看起来正常」的颜色
        let style = if note.starts_with("复制失败") {
            Style::default().fg(t.error)
        } else {
            Style::default().fg(t.success)
        };
        left.push(Span::styled(format!(" | {note}"), style));
    }

    let buf = f.buffer_mut();
    draw::fill_row(buf, area.x, area.y, area.width, Style::default());
    draw::spans_at(
        buf,
        area.x,
        area.y,
        area.width,
        &draw::justify(left, right, area.width),
    );
    // 「队列 N」登记为可点：点它 = `/queue`（与键盘入口同一条链）
    if let Some((col, w)) = queue_at {
        st.add_click(
            Rect::new(area.x.saturating_add(col), area.y, w, 1),
            ClickTarget::QueueBadge,
        );
    }
}

/// 整帧标 `AlwaysUpdate`（见文件头约定 #2）：只标内容宽度内，右侧保留列一个格子都不碰
fn mark_full_repaint(f: &mut Frame, outer: Rect, keep: u16) {
    let row_w = usize::from(outer.width);
    let keep = usize::from(keep);
    if row_w == 0 {
        return;
    }
    for (i, cell) in f.buffer_mut().content.iter_mut().enumerate() {
        if keep == 0 || i % row_w < keep {
            cell.set_diff_option(CellDiffOption::AlwaysUpdate);
        }
    }
}

#[cfg(test)]
mod tests;
