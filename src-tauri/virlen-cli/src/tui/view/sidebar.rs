//! 左侧会话侧边栏（对齐 opencode 的 sidebar）：会话清单 + 底部「新建会话」。
//!
//! ```text
//!  会话   3-12/24       |
//!                       |
//!  ▌ 重构 tui 布局      |
//!    上一个会话         |
//!    ...                |
//!  + 新建会话           |
//! ```
//!
//! 四条约束：
//! 1. **宽度不够就不画**（[`MIN_AREA_WIDTH`]）：80 列终端再切 27 列给侧边栏，消息区只剩 53 列，
//!    代码块与工具行会折得看不出结构 —— 宁可不显示。判定只看整宽，不看高度（高度不够时
//!    靠滚动看剩下的会话）。
//! 2. **分隔用 ASCII `|`**：`│` 是歧义宽度字符（CJK 字体下终端按 2 列推进、ratatui 按 1 列），
//!    在**每一行**都出现一次的话，整个主区会被往右推（见 `view/mod.rs` 约定 #3）。
//! 3. 侧边栏**自己不读库**：清单由 `app` 经 `UiEvent::SessionList` 下发，下标即点击目标
//!    （`ClickTarget::SessionRow`），与「渲染期登记、点击时反查」同一套机制。
//! 4. **放不下就滚动**（不是静默截断）：起点是状态机的 `sessions_scroll`（滚轮改），
//!    上界由这里钳住（只有渲染期才知道侧边栏能放几行）；标题行右侧给出 `起点-终点/总数`。
//!    之前那句「... 还有 N 条」是**死路**：看见了也翻不到 —— 滚轮落地后就没有存在的意义了。

use crate::tui::state::{ClickTarget, UiState};
use crate::tui::theme::theme;
use crate::tui::view::draw::{self, fill_row, text_at};
use crate::tui::view::text;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::Frame;

/// 侧边栏总宽（含最右侧的分隔列）
pub(crate) const WIDTH: u16 = 27;
/// 整宽低于此值就不显示侧边栏（主区至少还剩 ~62 列）
pub(crate) const MIN_AREA_WIDTH: u16 = 89;

/// 这份宽度下要不要画侧边栏
pub(crate) fn visible(area_width: u16) -> bool {
    area_width >= MIN_AREA_WIDTH
}

/// 画侧边栏（`area` 已是侧边栏自己那一块）
pub(crate) fn render(f: &mut Frame, st: &mut UiState, area: Rect) {
    let t = theme();
    // 滚轮分流要知道「上一帧侧边栏在哪」—— 先登记，再考虑早退（早退时也留着，
    // 那说明这一帧确实画过侧边栏的位置）
    st.set_sidebar_zone(Some(area));
    if area.width < 3 || area.height < 3 {
        return;
    }
    let buf = f.buffer_mut();
    for y in area.y..area.bottom() {
        fill_row(buf, area.x, y, area.width, Style::default());
    }
    // 分隔列（最右一列，全高）
    let sep_x = area.right().saturating_sub(1);
    for y in area.y..area.bottom() {
        text_at(buf, sep_x, y, 1, "|", t.faint_style());
    }
    // 标题
    text_at(
        buf,
        area.x + 1,
        area.y,
        area.width.saturating_sub(3),
        "会话",
        Style::default()
            .fg(t.accent)
            .add_modifier(Modifier::BOLD),
    );
    // 先算「窗口」再拷：**只拷可见那几行**。早先是先把整张清单拷成 `Vec<(title, current)>`，
    // 再按 `capacity` 切——会话一多（现在不再截断）就是每帧几百次字符串分配。
    let total = st.sessions().len();
    // 行宽：左侧留 1 列竖条位，右侧留 1 列空白（不要贴到分隔列上）
    let row_w = area.width.saturating_sub(3);
    let top = area.y.saturating_add(2);
    // 底部两行留给「新建会话」：最后一行是它，上面一行留白
    let bottom = area.bottom().saturating_sub(2);
    let capacity = bottom.saturating_sub(top) as usize;
    // 上界只有这里知道（要减去可见行数）→ 每帧自愈一次，别让起点停在「滚过头」的位置
    let max_start = total.saturating_sub(capacity);
    st.clamp_sessions_scroll(max_start.min(usize::from(u16::MAX)) as u16);
    let start = usize::from(st.sessions_scroll()).min(max_start);
    let shown = total.saturating_sub(start).min(capacity);
    let sessions: Vec<(String, bool)> = st
        .sessions()
        .iter()
        .skip(start)
        .take(shown)
        .map(|s| (s.title.clone(), s.current))
        .collect();
    // 标题行右侧：`起点-终点/总数`（放不下时整块不画 —— 不能挤掉标题）
    if total > capacity && shown > 0 {
        let counter = format!("{}-{}/{}", start + 1, start + shown, total);
        let cw = draw::disp_width(&counter);
        let room = area.width.saturating_sub(2); // 左 pad 1 + 分隔列 1
        if cw + 1 < room {
            // 与分隔列之间留 1 列空隙（贴着画会看成 `30|`）
            let x = area.right().saturating_sub(2 + cw);
            text_at(buf, x, area.y, cw, &counter, t.faint_style());
        }
    }
    if total == 0 {
        text_at(
            buf,
            area.x + 1,
            top,
            row_w,
            "（还没有会话）",
            t.faint_style(),
        );
    }
    // 已经是可见那几行（不拷整张表）→ 直接按序画
    for (i, (title, current)) in sessions.iter().enumerate() {
        let y = top + i as u16;
        // 当前会话：品牌竖条 + 正文色 + 加粗；其余压暗。竖条位始终占 1 列，
        // 让所有标题左缘对齐（否则当前项会比其他项右移一格）
        if *current {
            text_at(buf, area.x, y, 1, "▌", Style::default().fg(t.accent));
        }
        text_at(
            buf,
            area.x + 1,
            y,
            row_w,
            &text::truncate(title, usize::from(row_w)),
            if *current {
                Style::default()
                    .fg(t.text)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(t.faint)
            },
        );
        // 点击目标用**清单里的真实下标**（滚动后屏幕第 1 行不再等于第 0 条）
        st.add_click(
            Rect::new(area.x, y, area.width.saturating_sub(1), 1),
            ClickTarget::SessionRow(start + i),
        );
    }
    // 底部动作行：新建会话（与 `/new` 同一条链）
    let new_y = area.bottom().saturating_sub(1);
    let label = "+ 新建会话";
    text_at(
        buf,
        area.x + 1,
        new_y,
        row_w,
        label,
        Style::default().fg(t.muted),
    );
    st.add_click(
        Rect::new(area.x, new_y, area.width.saturating_sub(1), 1),
        ClickTarget::NewSession,
    );
}
