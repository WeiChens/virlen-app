//! **通用列表面板**（数据模型）—— 分组 / 折叠 / 过滤 / 高亮 / 可见窗口。
//!
//! 六个本地选择面板（压缩方式 / 会话 / 模型 / 设置清单 / 设置取值 / 推理强度）共用这一份模型，
//! 于是「加一种面板」= 填一次数据 + 加一个 [`PickerPurpose`](super::PickerPurpose)，
//! 而「加一种交互能力（搜索、分组、折叠）」只改这一处 —— 这正是把它抽出来的全部理由：
//! 之前每加一个面板都要在 `state` / `view` 各抄一遍「选项列表 + 高亮下标 + 逐行点击」。
//!
//! 三个字段的口径：
//! * `groups` 为空 = 不分组的普通面板（行为与旧版逐字一致）；
//! * `query` 非空时**忽略折叠**（搜索是「我要找它」，折叠是「先别看」—— 搜索若也被折叠挡住，
//!   用户会觉得搜索坏了）；
//! * 光标可以停在**分组头**上（[`Sel::Group`]）：模型面板默认只展开当前 Provider，
//!   光标若只能落在候选上，其余分组就永远折着（←/→ 只作用于光标所在的组）；
//! * 光标永远落在**可见行**上（每次改折叠 / 过滤后调 [`PanelList::normalize`] 自愈）。
//!
//! 渲染侧在 `view/panel.rs`：它按 [`PanelList::rows`] 画分组头与候选行，并把**每一行**的
//! 点击语义（选项 / 分组头 / 不可点）交回给 `dialog` 去登记坐标。

/// 一个分组头（供应商 / 「当前」标记由调用方在 `label` / `current` 里表达）
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PanelGroup {
    pub(crate) label: String,
    /// 是不是「当前」那一组（当前 Provider）—— 分组头右侧标 `| 当前`
    pub(crate) current: bool,
}

/// 一条候选
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PanelItem {
    pub(crate) label: String,
    /// 所属分组在 [`PanelList::groups`] 里的下标（不分组时为 0，不会被读）
    pub(crate) group: usize,
    pub(crate) action: PickerAction,
}

/// 候选被选中后要做什么（面板关闭时由 `picker_confirm` 翻译成 [`Action`](super::Action)）
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum PickerAction {
    Compress(virlen_core::agent::compress::CompressMode),
    /// 切到这条会话（id 是 `sessions.id`，与 `chat --session` 同一个值）
    SwitchSession(String),
    /// 切到这个模型（`provider_id` + `model`：跨供应商切换必须两个都给）
    SwitchModel {
        provider_id: String,
        model: String,
    },
    /// 打开「修改这一项设置」的取值面板（不写库）
    EditSetting(&'static str),
    /// 把这一项写成这个值
    SetSetting {
        key: &'static str,
        value: serde_json::Value,
    },
    /// 设置会话级推理强度（`None` = 清掉覆盖，跟随 Provider 默认）
    SetEffort(Option<String>),
    /// 取消第 `index` 条排队输入（产品 PG）：文本**回填输入框**，不静默丢掉
    CancelQueued(usize),
    /// 切到这个配色主题（产品 PI；名字由 `theme.rs` 校验）
    SetTheme(String),
    /// 切到这个 Agent（角色段 / 工具白名单 / 技能由 `app` 重建并落库）
    SwitchAgent(String),
}

/// 渲染出来的一行（分组头与候选交错）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PanelRow {
    /// 分组头（`PanelList::groups` 的下标）—— 点击 = 折叠 / 展开
    Group(usize),
    /// 候选（`PanelList::items` 的下标）—— 点击 = 选中并确认
    Item(usize),
}

/// 光标停靠的目标
///
/// 分组头也是停靠点。模型面板默认只展开当前 Provider，若光标只能在候选之间走，
/// 其余分组就永远折着（←/→ 只作用于光标所在的组）—— 键盘路径就断了，只剩鼠标能点开。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sel {
    Item(usize),
    Group(usize),
}

/// 列表面板的状态
#[derive(Debug, Clone)]
pub(crate) struct PanelList {
    groups: Vec<PanelGroup>,
    items: Vec<PanelItem>,
    /// 每个分组是否折叠（与 `groups` 对齐；不分组时为空）
    collapsed: Vec<bool>,
    /// 过滤词（空 = 不过滤）
    query: String,
    /// 是否接受输入过滤（目前只有模型面板开着）
    filterable: bool,
    /// 光标停在哪一行（候选或分组头）
    sel: Sel,
}

impl PanelList {
    /// 不分组的面板（压缩方式 / 会话 / 设置 …：行为与旧版逐字一致）
    pub(crate) fn flat(items: Vec<PanelItem>, index: usize) -> Self {
        Self {
            groups: Vec::new(),
            collapsed: Vec::new(),
            items,
            query: String::new(),
            filterable: false,
            sel: Sel::Item(index),
        }
    }

    /// 分组的面板（模型：按 Provider 分组）
    pub(crate) fn grouped(groups: Vec<PanelGroup>, items: Vec<PanelItem>, index: usize) -> Self {
        let collapsed = vec![false; groups.len()];
        Self {
            groups,
            collapsed,
            items,
            query: String::new(),
            filterable: false,
            sel: Sel::Item(index),
        }
    }

    /// 允许输入过滤（模型面板）
    pub(crate) fn filterable(mut self, on: bool) -> Self {
        self.filterable = on;
        self
    }

    /// 只展开 `keep` 那一组（其余折叠）。`keep = None` = 全部展开。
    ///
    /// 模型面板默认只展开当前 Provider：Provider 一多，全展开就是几十行，
    /// 用户还得先滚一遍才能看到自己那一档。
    pub(crate) fn collapse_all_but(&mut self, keep: Option<usize>) {
        for (g, c) in self.collapsed.iter_mut().enumerate() {
            *c = Some(g) != keep;
        }
        self.normalize();
    }

    pub(crate) fn groups(&self) -> &[PanelGroup] {
        &self.groups
    }
    /// 候选（只给测试用：视图走 `item` / `index`，不需要抱整片列表）
    #[cfg(test)]
    pub(crate) fn items(&self) -> &[PanelItem] {
        &self.items
    }
    pub(crate) fn has_groups(&self) -> bool {
        !self.groups.is_empty()
    }
    pub(crate) fn is_filterable(&self) -> bool {
        self.filterable
    }
    pub(crate) fn query(&self) -> &str {
        &self.query
    }
    /// 光标下的候选下标（停在分组头上时 `None`）—— 视图走 `cursor()`，这个只剩用例在用
    #[cfg(test)]
    pub(crate) fn index(&self) -> Option<usize> {
        match self.cursor()? {
            PanelRow::Item(i) => Some(i),
            PanelRow::Group(_) => None,
        }
    }
    /// 光标落点 —— **只会落在可见行上**，一行都看不见时 `None`
    ///
    /// `sel` 过期时按三条自愈：① 搜索中 → 第一条命中的候选（用户是在找它，停在分组头上还得再按一次 ↓）；
    /// ② 候选被折叠掉 → 自己那一组的分组头（位置留在原处，按 → / Enter 就展开）；③ 目标整组不命中 → 第一行。
    pub(crate) fn cursor(&self) -> Option<PanelRow> {
        let rows = self.rows();
        let want = self.sel_row();
        if rows.contains(&want) {
            return Some(want);
        }
        if self.filtering() {
            if let Some(i) = first_item_row(&rows) {
                return Some(PanelRow::Item(i));
            }
        } else if let Sel::Item(i) = self.sel {
            if let Some(it) = self.items.get(i) {
                let g = PanelRow::Group(it.group);
                if rows.contains(&g) {
                    return Some(g);
                }
            }
        }
        rows.first().copied()
    }
    /// 光标是不是停在分组头上（`Some(分组)` → 回车 = 折叠 / 展开）
    pub(crate) fn on_group_header(&self) -> Option<usize> {
        match self.cursor()? {
            PanelRow::Group(g) => Some(g),
            PanelRow::Item(_) => None,
        }
    }
    /// 当前高亮项 —— **光标在分组头上、或一行可见的都没有时 `None`**
    ///
    /// 不返回「下标对应项」的原因：折叠后它会指向一条屏幕上看不见的候选，
    /// 回车就切到了「没看见的东西」。`None` 让回车变成无操作（与 `picker_confirm`
    /// 的 `?` 串起来）。
    pub(crate) fn selected(&self) -> Option<&PanelItem> {
        match self.cursor()? {
            PanelRow::Item(i) => self.items.get(i),
            PanelRow::Group(_) => None,
        }
    }
    pub(crate) fn item(&self, index: usize) -> Option<&PanelItem> {
        self.items.get(index)
    }
    pub(crate) fn is_collapsed(&self, group: usize) -> bool {
        self.collapsed.get(group).copied().unwrap_or(false)
    }
    /// 分组里有几条候选（不听过滤与折叠 —— 分组头要显示的是「这一组一共几个」）
    pub(crate) fn group_total(&self, group: usize) -> usize {
        self.items.iter().filter(|it| it.group == group).count()
    }
    /// 光标所在的分组（头 = 它自己；候选 = 所属组）
    ///
    /// 折叠 / 展开用这个而不是 `selected()`：整组折叠后光标停在分组头上，`selected()` 已是 `None`。
    pub(crate) fn cursor_group(&self) -> Option<usize> {
        match self.cursor()? {
            PanelRow::Group(g) => Some(g),
            PanelRow::Item(i) => self.items.get(i).map(|it| it.group),
        }
    }

    fn sel_row(&self) -> PanelRow {
        match self.sel {
            Sel::Item(i) => PanelRow::Item(i),
            Sel::Group(g) => PanelRow::Group(g),
        }
    }

    /// 过滤是否生效
    fn filtering(&self) -> bool {
        !self.query.trim().is_empty()
    }

    /// 命中过滤词（分组名命中 = 整组算命中：搜 `deepseek` 该列出它名下全部模型）
    fn matches(&self, index: usize) -> bool {
        if !self.filtering() {
            return true;
        }
        let Some(item) = self.items.get(index) else {
            return false;
        };
        let q = self.query.trim().to_lowercase();
        if item.label.to_lowercase().contains(&q) {
            return true;
        }
        group_label(self, item.group)
            .map(|g| g.to_lowercase().contains(&q))
            .unwrap_or(false)
    }

    /// 这一项此刻是不是可见（过滤 + 折叠）
    pub(crate) fn item_visible(&self, index: usize) -> bool {
        if !self.matches(index) {
            return false;
        }
        if self.filtering() {
            // 搜索时不认折叠：否则「搜到了却看不见」
            return true;
        }
        let Some(item) = self.items.get(index) else {
            return false;
        };
        !self.is_collapsed(item.group)
    }

    /// 可见候选的下标（按列表顺序）
    pub(crate) fn visible(&self) -> Vec<usize> {
        (0..self.items.len())
            .filter(|i| self.item_visible(*i))
            .collect()
    }

    /// 渲染用的行序列（分组头 + 可见候选）
    pub(crate) fn rows(&self) -> Vec<PanelRow> {
        if self.groups.is_empty() {
            return self
                .visible()
                .into_iter()
                .map(PanelRow::Item)
                .collect();
        }
        let mut rows = Vec::new();
        for g in 0..self.groups.len() {
            // 这一组有没有「命中过滤」的候选（折叠不算：折叠了也要露出分组头）
            let matched = (0..self.items.len())
                .any(|i| self.items[i].group == g && self.matches(i));
            if !matched {
                continue;
            }
            rows.push(PanelRow::Group(g));
            if self.is_collapsed(g) && !self.filtering() {
                continue;
            }
            for i in 0..self.items.len() {
                if self.items[i].group == g && self.item_visible(i) {
                    rows.push(PanelRow::Item(i));
                }
            }
        }
        rows
    }

    /// 光标所在行落在 [`Self::rows`] 的第几行（用于把窗口滚到它那里）
    pub(crate) fn selected_row(&self) -> Option<usize> {
        let want = self.cursor()?;
        self.rows().iter().position(|r| *r == want)
    }

    /// 鼠标点候选（越界 / 不可见都不动 —— 旧坐标可能指向已折叠的行）
    pub(crate) fn select_item(&mut self, index: usize) {
        if self.item_visible(index) {
            self.sel = Sel::Item(index);
        }
    }

    /// 鼠标点分组头：光标跟着落过去（点完再按 ↑↓ 从这里继续走）
    pub(crate) fn select_group(&mut self, group: usize) {
        if self.groups.get(group).is_some() {
            self.sel = Sel::Group(group);
        }
    }

    /// ↑/↓：在**渲染行**之间移动（分组头也是停靠点；两端停在原地，不回绕）
    pub(crate) fn move_cursor(&mut self, delta: isize) {
        let rows = self.rows();
        if rows.is_empty() {
            return;
        }
        let cur = self
            .cursor()
            .and_then(|w| rows.iter().position(|r| *r == w))
            .unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, rows.len() as isize - 1) as usize;
        self.sel = match rows[next] {
            PanelRow::Item(i) => Sel::Item(i),
            PanelRow::Group(g) => Sel::Group(g),
        };
    }

    /// 光标跳到首 / 末行（Home / End）
    ///
    /// 与 ↑/↓ 同一套口径：目标是**渲染行**（分组头也是停靠点）。
    pub(crate) fn select_edge(&mut self, last: bool) {
        let rows = self.rows();
        let Some(row) = (if last { rows.last() } else { rows.first() }).copied() else {
            return;
        };
        self.sel = match row {
            PanelRow::Item(i) => Sel::Item(i),
            PanelRow::Group(g) => Sel::Group(g),
        };
    }

    /// 光标自愈：把 `sel` 落回 [`Self::cursor`] 指出的可见行
    ///
    /// 折叠 / 过滤换了行集合，`sel` 可能指向一行已经不在屏幕上的候选 —— 写回去，
    /// 回车才不会作用到看不见的东西。
    pub(crate) fn normalize(&mut self) {
        if self.items.is_empty() {
            self.sel = Sel::Item(0);
            return;
        }
        if let Some(row) = self.cursor() {
            self.sel = match row {
                PanelRow::Item(i) => Sel::Item(i),
                PanelRow::Group(g) => Sel::Group(g),
            };
        }
    }

    /// 折叠 / 展开一个分组
    pub(crate) fn toggle_group(&mut self, group: usize) {
        if let Some(c) = self.collapsed.get_mut(group) {
            *c = !*c;
        }
        self.normalize();
    }

    /// ←：收起光标所在的分组（光标停在分组头上，再按 → / Enter 就展开）
    pub(crate) fn collapse_selected_group(&mut self) {
        if let Some(g) = self.cursor_group() {
            if !self.is_collapsed(g) {
                self.toggle_group(g);
            }
        }
    }

    /// →：展开光标所在的分组（展开不动光标 —— 它在头上，按 ↓ 进组）
    pub(crate) fn expand_selected_group(&mut self) {
        if let Some(g) = self.cursor_group() {
            if self.is_collapsed(g) {
                self.toggle_group(g);
            }
        }
    }

    /// 过滤词加一个字符
    pub(crate) fn push_query(&mut self, c: char) {
        if !self.filterable {
            return;
        }
        self.query.push(c);
        self.normalize();
        // 搜索是「我要找它」：光标本来停在分组头上时直接落到第一条命中的候选
        // （否则还得再按一次 ↓ 才能回车选中）
        if self.filtering() && matches!(self.sel, Sel::Group(_)) {
            if let Some(i) = first_item_row(&self.rows()) {
                self.sel = Sel::Item(i);
            }
        }
    }

    /// 过滤词删一个字符
    pub(crate) fn pop_query(&mut self) {
        if !self.filterable {
            return;
        }
        self.query.pop();
        self.normalize();
    }
}

/// 分组名（分组为空时 `None` —— 不分组的面板没有「组名」可命中）
fn group_label(list: &PanelList, group: usize) -> Option<&str> {
    list.groups.get(group).map(|g| g.label.as_str())
}

/// 行序列里第一条**候选**（跳过分组头）
fn first_item_row(rows: &[PanelRow]) -> Option<usize> {
    rows.iter().find_map(|r| match r {
        PanelRow::Item(i) => Some(*i),
        PanelRow::Group(_) => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(label: &str, group: usize) -> PanelItem {
        PanelItem {
            label: label.to_string(),
            group,
            action: PickerAction::SwitchModel {
                provider_id: "p".into(),
                model: label.into(),
            },
        }
    }

    /// 不分组：行为与旧版一致（顺序 = 数据顺序，移动两端停住）
    #[test]
    fn flat_list_behaves_like_a_plain_list() {
        let mut list = PanelList::flat(vec![item("a", 0), item("b", 0)], 0);
        assert_eq!(list.rows(), vec![PanelRow::Item(0), PanelRow::Item(1)]);
        list.move_cursor(-1);
        assert_eq!(list.index(), Some(0), "顶端停住");
        list.move_cursor(5);
        assert_eq!(list.index(), Some(1), "底端停住");
        assert!(!list.has_groups());
        assert_eq!(list.on_group_header(), None, "不分组的面板没有分组头可停");
    }

    /// 分组：折叠的组只剩分组头；移动只在可见项之间走
    #[test]
    fn collapsed_groups_hide_their_items_and_movement_skips_them() {
        let mut list = PanelList::grouped(
            vec![
                PanelGroup {
                    label: "甲".into(),
                    current: true,
                },
                PanelGroup {
                    label: "乙".into(),
                    current: false,
                },
            ],
            vec![item("a", 0), item("b", 0), item("c", 1)],
            0,
        );
        assert_eq!(
            list.rows(),
            vec![
                PanelRow::Group(0),
                PanelRow::Item(0),
                PanelRow::Item(1),
                PanelRow::Group(1),
                PanelRow::Item(2),
            ]
        );
        list.collapse_all_but(Some(0));
        assert_eq!(
            list.rows(),
            vec![PanelRow::Group(0), PanelRow::Item(0), PanelRow::Item(1), PanelRow::Group(1)]
        );
        // 高亮停在「甲」里；折叠组的候选走不到，但它的**分组头**停得进去
        list.move_cursor(1);
        assert_eq!(list.index(), Some(1), "甲组的第二项");
        list.move_cursor(1);
        assert_eq!(
            list.cursor(),
            Some(PanelRow::Group(1)),
            "折叠组只剩分组头 —— 键盘必须能停在它上面"
        );
        assert_eq!(list.index(), None, "停在分组头上时没有选中项");
        assert_eq!(list.on_group_header(), Some(1));
        // 在头上 → / Enter 就能展开
        list.expand_selected_group();
        assert_eq!(list.rows().len(), 5);
        list.move_cursor(1);
        assert_eq!(list.index(), Some(2), "展开后 c 可达");
        // 再折回去：光标从组内挤回分组头
        list.collapse_selected_group();
        assert_eq!(list.cursor(), Some(PanelRow::Group(1)));
    }

    /// 鼠标点分组头后键盘从那一行继续走（同一个光标，不另开一份）
    #[test]
    fn clicking_a_header_parks_the_cursor_there() {
        let mut list = PanelList::grouped(
            vec![
                PanelGroup {
                    label: "甲".into(),
                    current: false,
                },
                PanelGroup {
                    label: "乙".into(),
                    current: false,
                },
            ],
            vec![item("a", 0), item("b", 1)],
            0,
        );
        list.select_group(1);
        assert_eq!(list.cursor(), Some(PanelRow::Group(1)));
        list.move_cursor(-1);
        assert_eq!(list.index(), Some(0), "↑ 从分组头走到上一组的最后一项");
        list.select_item(9);
        assert_eq!(list.index(), Some(0), "越界 / 不可见的坐标不改光标");
    }

    /// 过滤：忽略折叠（搜到的必须看得见），分组名命中算整组命中
    #[test]
    fn filtering_ignores_collapse_and_matches_group_names() {
        let mut list = PanelList::grouped(
            vec![
                PanelGroup {
                    label: "deepseek".into(),
                    current: false,
                },
                PanelGroup {
                    label: "qwen".into(),
                    current: true,
                },
            ],
            vec![item("chat", 0), item("plus", 1)],
            0,
        )
        .filterable(true);
        list.collapse_all_but(Some(1));
        // 折叠了 deepseek，但搜组名仍然命中
        for c in "deep".chars() {
            list.push_query(c);
        }
        assert_eq!(list.rows(), vec![PanelRow::Group(0), PanelRow::Item(0)]);
        assert_eq!(list.index(), Some(0), "高亮自愈到唯一命中项");
        list.pop_query();
        list.pop_query();
        list.pop_query();
        list.pop_query();
        assert_eq!(list.query(), "");
        assert_eq!(list.rows().len(), 3, "清空过滤后回到折叠视图");
    }

    /// 整组折叠：光标停在分组头上 —— 回车是折叠 / 展开，绝不会选中看不见的候选
    #[test]
    fn a_fully_collapsed_list_selects_nothing() {
        let mut list = PanelList::grouped(
            vec![PanelGroup {
                label: "g".into(),
                current: false,
            }],
            vec![item("a", 0), item("b", 0)],
            1,
        );
        list.toggle_group(0);
        assert!(list.selected().is_none(), "看不见的候选不能被选中");
        assert_eq!(list.cursor(), Some(PanelRow::Group(0)), "光标回到分组头");
        assert_eq!(list.on_group_header(), Some(0));
        // 再展开：光标还在头上，按 ↓ 才进组
        list.toggle_group(0);
        assert_eq!(list.cursor(), Some(PanelRow::Group(0)));
        list.move_cursor(1);
        assert_eq!(list.index(), Some(0));
    }
}
