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
//! * `index` 永远指向**可见项**（每次改折叠 / 过滤后调 [`PanelList::normalize`] 自愈）。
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
}

/// 渲染出来的一行（分组头与候选交错）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PanelRow {
    /// 分组头（`PanelList::groups` 的下标）—— 点击 = 折叠 / 展开
    Group(usize),
    /// 候选（`PanelList::items` 的下标）—— 点击 = 选中并确认
    Item(usize),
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
    /// 高亮项在 `items` 里的下标
    index: usize,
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
            index,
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
            index,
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
    pub(crate) fn index(&self) -> usize {
        self.index
    }
    /// 当前高亮项 —— **不可见时返回 `None`**
    ///
    /// 为什么不返回「下标对应项」：全部分组折叠时它会指向一条屏幕上看不见的候选，
    /// 回车就切到了「没看见的东西」。返回 `None` 让回车变成无操作（与 `picker_confirm`
    /// 的 `?` 串起来）。
    pub(crate) fn selected(&self) -> Option<&PanelItem> {
        if !self.item_visible(self.index) {
            return None;
        }
        self.items.get(self.index)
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
    /// 当前高亮项所在的分组（不分组 / 没有候选时 `None`）
    ///
    /// 读的是**原始下标**而不是 `selected()`：整组折叠后 `selected()` 已经变 `None` 了，
    /// 而「把刚才折起来的那组再展开」正需要这个分组号。
    pub(crate) fn group_of_selected(&self) -> Option<usize> {
        if self.groups.is_empty() {
            return None;
        }
        self.items.get(self.index).map(|it| it.group)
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

    /// 高亮项落在 [`Self::rows`] 的第几行（用于把窗口滚到它那里）
    pub(crate) fn selected_row(&self) -> Option<usize> {
        self.rows()
            .iter()
            .position(|r| *r == PanelRow::Item(self.index))
    }

    /// 把高亮放到第 `index` 项（越界 / 不可见都不动 —— 旧坐标可能指向已折叠的行）
    pub(crate) fn select(&mut self, index: usize) {
        if self.item_visible(index) {
            self.index = index;
        }
    }

    /// 在**可见项**之间上下移动（返回新的高亮下标；两端停在原地，不回绕）
    pub(crate) fn moved(&self, delta: isize) -> usize {
        let visible = self.visible();
        if visible.is_empty() {
            return self.index;
        }
        let cur = visible
            .iter()
            .position(|i| *i == self.index)
            .unwrap_or(0) as isize;
        let next = (cur + delta).clamp(0, visible.len() as isize - 1) as usize;
        visible[next]
    }

    /// 高亮自愈：指向的项被折叠 / 过滤掉时，挪到第一条可见项
    ///
    /// 不做这件事的后果是 `selected()` 悄悄返回一条**看不见**的候选：回车会切到屏幕外的东西。
    pub(crate) fn normalize(&mut self) {
        if self.items.is_empty() {
            self.index = 0;
            return;
        }
        // 下标先收进范围（裁剪 / 重建后可能越界）
        if self.index >= self.items.len() {
            self.index = 0;
        }
        if self.item_visible(self.index) {
            return;
        }
        if let Some(first) = self.visible().first() {
            self.index = *first;
        }
        // 没有任何可见项（整组折叠）：保留下标，`selected()` 会给出 `None`
    }

    /// 折叠 / 展开一个分组
    pub(crate) fn toggle_group(&mut self, group: usize) {
        if let Some(c) = self.collapsed.get_mut(group) {
            *c = !*c;
        }
        self.normalize();
    }

    /// 折起来（键盘 →：把当前分组收起，高亮留在组内/移到可见项）
    pub(crate) fn collapse_selected_group(&mut self) {
        if let Some(g) = self.group_of_selected() {
            if !self.is_collapsed(g) {
                self.toggle_group(g);
            }
        }
    }

    /// 展开（键盘 ← / →）。展开不动高亮，折叠才可能把高亮挤走。
    pub(crate) fn expand_selected_group(&mut self) {
        if let Some(g) = self.group_of_selected() {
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
        let list = PanelList::flat(vec![item("a", 0), item("b", 0)], 0);
        assert_eq!(list.rows(), vec![PanelRow::Item(0), PanelRow::Item(1)]);
        assert_eq!(list.moved(-1), 0, "顶端停住");
        assert_eq!(list.moved(5), 1, "底端停住");
        assert!(!list.has_groups());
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
        // 高亮停在「甲」里；往下走不到折叠组里的 c
        assert_eq!(list.moved(1), 1);
        assert_eq!(list.moved(9), 1, "折叠组里的候选不可达");
        // 展开后又能走到
        list.toggle_group(1);
        assert_eq!(list.moved(9), 2);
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
        assert_eq!(list.index(), 0, "高亮自愈到唯一命中项");
        list.pop_query();
        list.pop_query();
        list.pop_query();
        list.pop_query();
        assert_eq!(list.query(), "");
        assert_eq!(list.rows().len(), 3, "清空过滤后回到折叠视图");
    }

    /// 高亮指向被折叠掉的项时：`selected()` 给 `None`（回车变无操作），下标留在范围内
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
        assert_eq!(list.index(), 1, "下标不越界也不乱跳");
    }
}
