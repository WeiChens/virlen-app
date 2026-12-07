# 17 · 设置抽屉

> **批**：B6 · **落点**：`nsh/src/screens/host/settings-sheet.tsx`（609 行）、`nsh/src/ui/drawer.tsx`、`nsh/src/ui/nav-tabs.tsx`、
> **`nsh/src/ui/settings-form.tsx`（新）**、**`nsh/src/ui/segmented.tsx`（新）**、**`nsh/src/ui/toggle.tsx`（新）**、
> `settings-*.tsx` 四个列表型分组
>
> 桌面端的设置面板有 **17 组**；nsh 端有 **12 组**（`nsh/DESIGN.md` §7 偏差 21 已记）。
>
> **状态：2026-12 已落地**（B6；B8 补左列 `Scroll`）。骨架按 `general-settings.scss` 重做了一遍：左列 180 + `sidebar` 底 +
> 导航外距 8 + 每项 `10 12` / 圆角 8 / `margin-bottom 5` / **图标 18 + `gap 8`** / 选中 `accent-strong` 填实 +
> 主色字 600 + 图标同色；内容内距 **24**、分组标题 **16/600/行高 40 + 底边 + 吸顶**、行 `padding: 12 0` + 底边、
> 行标题 **14/500** / 说明 12；新增三个控件：`SettingSection` / `SettingRow`（骨架）、`Segmented`（分段控件）、
> `Toggle`（44×24 真开关，底座 `Switch`）。
> 三处偏差：**保存条常显**（桌面端即时生效、没有这条，见 §5 第 1 条）、**没有 `Select` 下拉**（枚举都 ≤4 档，
> 分段控件更省一次点击）、**分组标题吸顶的真窗口观感未验**（无显示后端）。
>
> **B16（2026-10）：通用组补齐了「语言 / 主题色 / 字体大小」三项**（桌面端「通用」页那一套的其余项），
> 「界面缩放」仍是 C 类（`nsh` 没有全局缩放通道，见 §5 第 3 条）。落点：`screens/host/settings-appearance.tsx`（新）、
> `theme/{accent,apply,base-theme}.ts`（新）、`domain/{hex-color,copy,copy-en}.ts`、`ui/tokens.ts`（三档字号）。

---

## 1. 桌面端真值

出处：`src/ui/pages/Settings/`（17 个 tsx + 若干 scss）、`settings-view.scss`、
`general-settings.scss`（650 行，所有设置页共用骨架）。

### 1.1 抽屉

```
.settings-overlay {
  position: fixed; inset: 0; z-index: 99;
  background: rgba(0,0,0,.3);            /* ← 30% 黑 */
  animation: fadeIn .15s ease;
  &.closing { animation: fadeOut .15s ease forwards; }
}

.settings-panel {
  position: absolute; top: 30px; right: 0; bottom: 0;   /* ← 顶让出标题栏 */
  width: min(680px, 100%);
  background: var(--bg-primary);
  border-left: 1px solid var(--border-color);
  display: flex;
  z-index: 100;
  box-shadow: -4px 0 20px rgba(0,0,0,.08);              /* ← 带方向的阴影 */
  animation: slideIn .2s ease;
  &.closing { animation: slideOut .2s ease forwards; }
}
```

| 项 | 真值 | nsh 端 |
|---|---|---|
| 遮罩 | `rgba(0,0,0,.3)`，淡入 **0.15s** | `bg-black/30` ✅（值对） |
| 顶偏移 | **30**（让出标题栏） | `topInset={TITLE_BAR_HEIGHT}` ✅ |
| 宽度 | `min(680px, 100%)` | 680（固定）⚠️ 本端最小窗宽 1000，永远放得下 |
| 左描边 | 1px `border-color` | `borderLeftWidth: 1` ✅ |
| **阴影** | `-4px 0 20px rgba(0,0,0,.08)`（向左投） | `shadowDrawer()` ✅（B1 已加，暗色档加深） |
| 入场 | 从右滑入 120px + 淡入，**0.2s ease** | `Sheet` 自带 ✅ |
| 出场 | 反向 0.2s | `Sheet` 自带 ✅ |

### 1.2 左列分组导航

```
.settings-sidebar {
  width: 180px;                          /* ← 180 */
  border-right: 1px solid var(--border-color);
  background: var(--sidebar-bg);          /* #f9fafb / #242432 */
  display: flex; flex-direction: column;
  overflow: hidden;

  .settings-sidebar-header {
    display: flex; align-items: center; justify-content: space-between;
    padding: 16px;
    border-bottom: 1px solid var(--border-color);
    h3 { font-size: var(--font-size-lg); /* 15 */ font-weight: 600; }
    .close-btn { width: 28; height: 28; border-radius: 6px; 悬停 hover-bg;
                 svg { width: 16; height: 16; } }
  }

  .settings-nav {
    flex: 1; min-height: 0; overflow-y: auto;
    padding: 8px;
    .nav-item {
      width: 100%;
      display: flex; align-items: center; gap: 8px;
      padding: 10px 12px;                 /* ← 10 12 */
      border-radius: 8px;
      margin-bottom: 5px;
      background: transparent;
      color: var(--text-primary);
      font-size: var(--font-size-md);     /* 13 */
      transition: background .15s;
      --nav-item-color: var(--text-primary);

      svg { width: 18px; height: 18px; }   /* ← 图标 18 */

      &:hover { background: var(--hover-bg); }
      &.active {
        background: var(--active-bg);
        color: var(--accent-color);
        --nav-item-color: var(--accent-color);   /* 图标跟着变主色 */
        font-weight: 600;
      }
    }
  }
}
```

| 项 | 真值 | nsh 端 |
|---|---|---|
| 左列宽 | **180** | 180 ✅ |
| 左列底 | `sidebar-bg`（`#f9fafb` / `#242432`） | `bg-sidebar` ✅（同一组值，B6 从 `secondary` 改过来） |
| 头部 | `padding: 16` + 底边 + 标题 15/600 + 关闭键 **28×28**（图标 16） | 标题 **15**/600（`font('lg')`）+ 关闭键 28 ✅（B6 从 16 改过来） |
| 导航外距 | `padding: 8` | `Tabs` 的 `padding: 8` ✅（B6 从 4 改过来） |
| 每项 | `padding: 10 12` / 圆角 **8** / `margin-bottom: 5` / 字号 **13** / **图标 18 + gap 8** | `10 12` / 圆角 8 / `margin-bottom 5` / 13 / 图标 18 + `gap 8` ✅ |
| 悬停 | `hover-bg` | `accent` ✅（同值） |
| 选中 | 底 `active-bg` + 字主色 + **600** + **图标也变主色** | 指示器 `accent-strong`（= `--active-bg` 同一组值）+ 主色字 600 + 图标主色 ✅ |
| 选中块怎么来 | 每个 `nav-item` 自己带背景 | `Tabs` 的原生指示器弹簧（视觉同构，机制不同） |

✅ **选中态已从「挖空」改成「填实」**（B6）：指示器底色取 `accent-strong`（亮 `#e8e8ed` / 暗 `#45475a`，
与桌面端 `--active-bg` 同值），悬停仍取 `accent` —— 「悬停浅一档、选中深一档」与桌面端同构。
深色档的关键就是这一处（左列 `#242432` 上的选中块比底更亮）。

### 1.3 内容区骨架

```
.settings-content { flex: 1; overflow-y: auto; min-width: 0; }

/* 所有设置页共用（general / chat / code-display） */
.general-settings {
  padding: 24px;                       /* ← 24 */
  display: flex; flex-direction: column;

  .section { margin-bottom: 12px; display: flex; flex-direction: column; overflow: hidden; }

  .section-title {
    font-size: var(--font-size-xl);     /* 16 */
    font-weight: 600;
    line-height: 40px;                  /* ← 行高 40 */
    margin: 0 0 6px;
    padding-top: 5px;
    border-bottom: 1px solid var(--border-color);
    position: sticky; top: 0;           /* ← 吸顶 */
    background: var(--bg-primary);
  }

  .section-desc {
    font-size: var(--font-size-sm);     /* 12 */
    color: var(--text-secondary);
    line-height: 1.6;
    margin: 2px 0 16px;
    b { color: var(--accent-color); }
  }

  .setting-row {
    display: flex; align-items: center; justify-content: space-between;
    padding: 12px 0;                    /* ← 上下 12 */
    border-bottom: 1px solid #f0f0f0;
    &:last-child { border-bottom: none; }

    .setting-label {
      display: flex; flex-direction: column;
      .label-text { font-size: var(--font-size-base); /* 14 */ font-weight: 500; }
      .label-desc { font-size: var(--font-size-sm); /* 12 */ color: var(--text-secondary);
                    margin-top: 2px; white-space: pre-wrap; margin-right: 10px; }
    }
    .setting-control { flex-shrink: 0; }
  }
}
```

| 项 | 真值 | nsh 端 |
|---|---|---|
| 内容内距 | **24** | `SETTINGS_PADDING = 24` ✅ |
| 分组（section） | 下距 12 | 12 ✅ |
| 分组标题 | **16 / 600 / 行高 40** + 底边 1px + **吸顶** | `font('xl')` / 600 / `lineHeight 40` + `paddingTop 5` + 底边 + `position: 'sticky'` ✅ |
| 分组说明 | 12 / 次要色 / 行高 1.6 / `margin: 2 0 16` | 同值 ✅ |
| 设置行 | `padding: 12 0` + 底边 1px（最后一个无） | 同值 ✅（`divider={false}` 表达末行） |
| 行标题 | **14 / 500** | `font('base')` / 500 ✅ |
| 行说明 | **12 / 次要色 / `margin-top: 2`** | 同值 ✅ |

上一版这里是一张「待查」表（nsh 各分组用 `Card` 拼行，卡套卡）。
B6 抽了 `ui/settings-form.tsx`（`SettingSection` / `SettingRow`），12 个分组全改成这一套骨架，
卡套卡全部拿掉 —— 改一次全站跟着变。

### 1.4 分段控件（`segmented-control`）

```
.segmented-control {
  display: flex;
  background: var(--input-bg);
  border-radius: 8px;
  padding: 3px;

  .segment {
    padding: 6px 14px;
    border-radius: 6px;
    background: transparent;
    font-size: var(--font-size-md);    /* 13 */
    color: var(--text-secondary);
    transition: all .15s;
    &:hover { color: var(--text-primary); }
    &.active {
      background: var(--control-active-bg);   /* ← 亮 #fff / 暗 #45475a */
      color: var(--text-primary);
      font-weight: 500;
      box-shadow: 0 1px 3px rgba(0,0,0,.08);
    }
  }
  &.approval-mode .segment { padding: 6px 10px; font-size: var(--font-size-sm); }  /* 四段紧凑 */
}
```

| 项 | 真值 |
|---|---|
| 轨道 | `input` 底 + 圆角 8 + 内距 3 |
| 段 | `padding: 6 14` + 圆角 **6** + 字号 **13** |
| 选中 | `control-active-bg` 底 + 主文字色 + **500** + `box-shadow: 0 1px 3px` |
| 四段时 | `padding: 6 10` + 字号 **12** |

⚠️ **`--control-active-bg` 是亮暗**方向相反**的两档**（亮 `#fff`，暗 `#45475a`）。

✅ **已落地**：`ui/segmented.tsx`（底座 `Tabs`：弹簧、键盘、tablist 语义全是原生的）。
实现与本节真值一一对应：轨道 `bg-input` + `padding 3` + 圆角 8；段 `padding 6 14` + 圆角 6 + 13pt；
紧凑档 `6 10` + 12pt（**≥4 段自动切紧凑**）；选中块 `control-active` 底 + `SHADOW_SEGMENT`（`0 1px 3px rgba(0,0,0,.08)`）。
上一版担心「指示器做不出凸起的阴影」——实测 `indicatorStyle` 吃 `boxShadow`，所以冲击动画保留了。

### 1.5 其它控件

| 控件 | 关键真值 | nsh 端 |
|---|---|---|
| **Toggle** | 44×24，滑块 20，内距 2，开启 `accent`，关闭 `--toggle-off-bg`（`#ccc` / `#585b70`），`.2s` | `ui/toggle.tsx` ✅（底座 `nsh/base` 的 `Switch`；新 token `toggle-off`；`transitionProperty` + 200ms） |
| **Toggle（sm）** | 32×18，滑块 14 | 未做（本端没有紧凑开关的消费方） |
| **Select** | 高 **2.6em**（≈34px @13），圆角 8，`input` 底，1px 描边，聚焦主色 + 光晕；下拉面板圆角 8 + `0 8px 24px`；选中项主色 + 主色薄底 | **不做**（见 §3.5）：本端枚举项都 ≤4 档，用分段控件 |
| **Slider** | — | 无消费方（设置里没有滑杆项） |
| **输入框** | `padding: 7 10`，圆角 6，`input` 底，聚焦主色 + 光晕 | `TextField`（36 高 / `RADIUS` / `bg-input`）；本端没有光晕（`boxShadow` 在 `Input` 上不支持，见小差异 10） |
| **数值输入（带单位）** | 内距 `0 10`，输入区宽 64，右对齐，`tabular-nums` | `NumberField`：宽 120 的 `TextField`（无单位段） |
| **保存条** | 见下 | 见 §5 第 1 条（本端特有） |

### 1.6 保存条

nsh 端有一个「改动计数 + 保存」的底条。桌面端**没有**这种条 ——
桌面端的设置是**即时生效**（每个控件变了就写）。

→ 见 §5 第 1 条。

---

## 2. NSH 端现状与差距

`settings-sheet.tsx`（B6 后的形状）：

```tsx
<Drawer testID="host-settings-drawer" open={…} title={copy.hostSettingsTitle} topInset={TITLE_BAR_HEIGHT}>
  <View style={{ flexDirection: 'row', flex: 1 }}>
    {/* 左列：180 宽 + sidebar 底 + 右边 1px；内距 8 在 NavTabs 里 */}
    <View class="bg-sidebar" style={{ width: 180, borderRightWidth: 1, borderRightColor: color('border') }}>
      <NavTabs testID="host-settings-nav" items={GROUPS} value={props.group} onChange={…} />
    </View>
    <SettingsBody store={store} group={props.group} />
  </View>
</Drawer>
```

一条设置行（12 个分组共用这一套）：

```tsx
<SettingSection title={…} desc={…} testID="host-settings-chat">
  <SettingRow label={copy.hostAutoCompress} desc={copy.hostAutoCompressHint}>
    <Toggle testID="host-settings-auto-compress" checked={…} onChange={…} />
  </SettingRow>
</SettingSection>
```

| # | 项 | 桌面端 | NSH 端 | 状态 |
|---|---|---|---|---|
| 1 | 抽屉阴影 | `-4px 0 20px rgba(0,0,0,.08)` | `shadowDrawer()`（暗色档 `-4px 0 24px rgba(0,0,0,.45)`） | ✅ B1 |
| 2 | 抽屉顶偏移 | 30 | 30 | ✅ |
| 3 | 抽屉宽度 | `min(680, 100%)` | 680 固定 | ⚠️ 本端最小窗宽 1000，680 永远放得下 → **不改** |
| 4 | 左列宽 | 180 | 180 | ✅ |
| 5 | 左列底 | `sidebar-bg` | `bg-sidebar`（同一组值） | ✅ B6（从 `secondary` 改过来） |
| 6 | 左列头部 | `padding: 16` + 底边 + 标题 15/600 | 标题 **15**/600（关闭键 28） | ✅ B6（从 16 改过来） |
| 7 | 导航外距 | `padding: 8` | `padding: 8` | ✅ B6（从 4 改过来） |
| 8 | **导航图标** | 每项 18×18 + `gap: 8` | 图标 18 + `gap 8`（12 组各一枚） | ✅ B6 |
| 9 | 导航项内距 | `10 12` + `margin-bottom 5` | `10 12` + `margin-bottom 5` | ✅ B6 |
| 10 | 导航项字号 | 13 | 13 | ✅ |
| 11 | 导航选中 | 底 `active-bg` + 主色 + 600 + 图标主色 | 指示器 `accent-strong`（= `--active-bg`）+ 主色字 600 + 图标主色 | ✅ B6（从「挖空」改「填实」） |
| 12 | 内容内距 | **24** | 24 | ✅ B6 |
| 13 | 分组标题 | 16/600/行高 40 + 底边 + **吸顶** | 同值（`position: 'sticky'`） | ✅ B6（吸顶的真窗口观感未验） |
| 14 | 设置行 | `padding: 12 0` + 底边（末行无） | 同值（`divider={false}` 标末行） | ✅ B6 |
| 15 | 行标题 / 说明 | 14/500 + 12/次要 | 14/500 + 12/次要色 | ✅ B6 |
| 16 | 分段控件 | 轨道 8 / 段 6 / 内距 3 / 13px / 选中 `control-active` | `ui/segmented.tsx`（同值 + `SHADOW_SEGMENT`） | ✅ B6 |
| 17 | Toggle | 44×24 / 滑块 20 / `toggle-off` | `ui/toggle.tsx`（底座 `Switch`，同值） | ✅ B6 |
| 18 | Select | 2.6em / 圆角 8 | 无（枚举项用分段控件） | ⚠️ 不做，见 §3.5 |
| 19 | 保存条 | **无**（即时生效） | 有「改动计数 + 保存」（常显） | ⚠️ 保留，见 §5 第 1 条 |
| 20 | 17 组 vs 12 组 | 17 | 12 | ⚠️ 能力域缺口，见 §5 第 2 条 |

---

## 3. 落地方案

### 3.1 左列头部标题字号

| | 桌面端 | NSH 端（`Drawer`） |
|---|---|---|
| 抽屉标题 | `--font-size-lg` = **15** / 600 | ~~**16** / 600~~ → **15** / 600 ✅ |

✅ 已改：`Drawer` 的标题改读 `font('lg')`。这一处会影响所有抽屉（目前只有设置这一个）。
⚠️ 标题也用于「屏幕阅读器的对话框名字」，改字号不影响它。

### 3.2 导航选中态：两种机制的取舍（已改为填实）

| | 桌面端 | NSH 端（改前） | NSH 端（现在） |
|---|---|---|---|
| 机制 | 每项自己带 `active` 背景 | `Tabs` 的原生指示器（弹簧滑过去） | 同左（机制不同，视觉同构） |
| 底色 | `active-bg`（`#e8e8ed` / `#45475a`） | `background`（`#fff` / `#1e1e2e`，**挖空**） | `accent-strong`（= `active-bg` 同一组值，**填实**） |
| 字色 | 主色 + 600 | 主色 | 主色 + **600** |
| 图标 | 变主色 | （无图标） | 主色（`color(selected ? 'primary' : 'foreground')`） |

为什么定这一档：深色下差别明显 —— 桌面端左列 `#242432`、选中 `#45475a`（**更亮**）；
挖空方案反而只有 `#1e1e2e`（几乎看不出选中）。填实后两边同构：悬停 `accent`（浅一档）、
选中 `accent-strong`（深一档）。

### 3.3 分段控件（★ 新控件，已落地）

**现状**：原先是所有「几选一」都用 `Button variant="secondary"/"ghost"` 拼一排（按钮之间是**缝**），
桌面端用的是 `segmented-control`（一条轨道 + 一块凸起的选中块）—— 这是设置页「看起来像另一个 App」的主因之一。

**落地**：`ui/segmented.tsx`（底座 `Tabs`，弹簧平移不经过 JS）：

```tsx
export interface SegmentedProps {
  items: readonly { value: string; label: string }[]
  /** 当前值。**传取值函数**：在父组件里先读成值，切换时会把整块重插。 */
  value: () => string
  onChange: (value: string) => void
  /** 段数 ≥ 4 时自动切紧凑档（桌面端 .approval-mode）。 */
  compact?: boolean
  testID?: string
}
```

| 项 | 值 |
|---|---|
| 轨道 | `bg-input` + `borderRadius: RADIUS_MD`(8) + `padding: 3` |
| 段 | `borderRadius: RADIUS_SM`(6) + `padding: 6 14` + 字号 `md`(13) |
| 紧凑档 | `padding: 6 10` + 字号 `sm`(12) |
| 选中块 | 底 `control-active`（已有 token）+ `boxShadow: SHADOW_SEGMENT` |
| 未选字色 | `muted-foreground`，悬停 → `foreground`（`group-hover:`，不跑 JS） |
| 选中字色 | `foreground` + **500** |

替换掉的分段：外观主题（3 段）、沙箱模式（3 段）、图片格式（3 段）、图片尺寸（3 段）、
七条权限三态（各 3 段）、规则匹配方式 / 比较方式、搜索源类型（3 段）。

用例钉住「它真的是一条轨道」：三段宽之和 = 轨道宽 - 6（两侧内距），且轨道高 = 段高 + 6。

### 3.4 Toggle（已落地）

桌面端 `Toggle`：44×24，滑块 20，内距 2，0.2s 过渡。

**先查的结果**：`nsh/base` **有 `Switch`**（`checked` / `onChange` / `trackClass`+`trackStyle` / `thumbClass`+`thumbStyle`，
键盘 Space / Return 与屏幕阅读器的 switch 语义都是框架给的）。所以走「包一层」而不是自拼：

```tsx
// nsh/src/ui/toggle.tsx
<Switch
  checked={props.checked}
  onChange={(event) => props.onChange(event.checked)}
  trackStyle={{ width: 44, height: 24, borderRadius: 12, padding: 2,
    backgroundColor: props.checked ? color('primary') : color('toggle-off'),
    transitionProperty: 'background-color', transitionDuration: 200 }}
  thumbStyle={{ width: 20, height: 20, borderRadius: 10,
    backgroundColor: color('primary-foreground'),
    transform: [{ translateX: props.checked ? 20 : 0 }],
    transitionProperty: 'transform', transitionDuration: 200 }}
/>
```

两处实现口径：
- 滑块永远白圆：用 `primary-foreground`（两种主题下都是 `#fff`），不写十六进制；
- 轨道关闭色是新 token **`toggle-off`**（亮 `#ccc` / 暗 `#585b70`，与桌面端 `--toggle-off-bg` 同值）。

替换掉的开关：隐藏思考 / 自动压缩 / 完成通知 / 允许环境提示 / 图片优化 / 记忆 / 重新蒸馏 /
规则区分大小写 / 规则启用 / 搜索源启用。

⚠️ 用例改了一处选择器：`host-settings-auto-compress-on` → `host-settings-auto-compress`（真开关没有两颗按钮）。

### 3.5 Select（不做）

桌面端 `custom-select`：高 2.6em、圆角 8、`input` 底、聚焦主色 + 光晕、下拉面板带阴影。

`nsh/base` 确实**有 `Select`**（`SelectItem` / `searchable` / `renderItem` / `placeholder`……），能包一层。
但本端**没有消费方**：设置里的枚举项全部 ≤4 档（主题 3 / 沙箱 3 / 格式 3 / 尺寸 3 / 权限 3 / 规则类型 3 / 搜索类型 3），
分段控件更省一次点击，也不吃浮层层级（U7 那条未知项就少踩一次）。

→ **不做**，记进 [19 G](19-unreachable.md) 的替代形态里。将来真出现「≥6 档且标签长」的枚举时再封 `ui/select.tsx`。

### 3.6 内容区：抽一个 `SettingRow` / `Section`（已落地）

nsh 端的设置各组原先**各写各的表单行**，而且是「卡片套卡片」（外卡分组、内卡一行）。
桌面端是共用的 `.section` + `.setting-row`。

**落地**：`ui/settings-form.tsx`：

```tsx
/** 设置分组：标题（吸顶）+ 说明 + 内容。 */
export function SettingSection(props: { title: string; desc?: string; aside?: JSX.Element; testID?: string; children?: JSX.Element | JSX.Element[] })
/** 设置行：左侧「标题 + 说明」，右侧控件（`stack` 时控件在下）。 */
export function SettingRow(props: { label: string; desc?: string; divider?: boolean; stack?: boolean; testID?: string; children?: JSX.Element })
```

两条实现取舍：
- **末行无底边**用 `divider={false}` 表达：nsh 没有 `:last-child`，让调用方标一下比在容器里数子节点可靠
  （子节点可能是条件渲染出来的）；
- `stack` 给宽控件（多行输入、路径、整行按钮组）：标签在上、控件在下（桌面端的 `.setting-row` 只管横排，
  那几个宽控件在桌面端也是另写一行的）。

这样 12 组的表单骨架**只有一处答案**，改一次全站跟着变（符合 `nsh/DESIGN.md` §3 的纪律）。
改完的四个列表型分组（快捷输入 / 脱壳规则 / 搜索源 / 存储）也一并从「卡片套卡片」改成 `.section` + `.setting-row`。

---

## 4. 施工步骤（全部完成）

1. ✅ **先抽 `SettingSection` / `SettingRow`**（§3.6），四个列表型分组 + 主表单全部改成用它；
2. ✅ 改 `Drawer`（标题 15；阴影 B1 已有）；
3. ✅ 改 `NavTabs`（内距 8 + 项内距 `10 12` + `margin-bottom 5` + **图标 18** + 指示器底色 `accent-strong`）；
4. ✅ 加 `Segmented`（§3.3），替换所有「一排按钮选一个」；
5. ✅ 加 `Toggle`（§3.4），替换所有开关式设置；
6. ✅ 逐组核对内容区（§1.3 的规格）；
7. ❌ **每改一组拍一张截图**：开发沙箱无显示后端，一条也没拍（见 §6 末尾的验证缺口）。

---

## 5. 不做的项与理由

### 第 1 条 · 保存条（nsh 的「改动计数 + 保存」）

桌面端**即时生效**（每个控件变就写）。

nsh 端是「草稿 + 底部保存条」，理由是 `settings-sheet.tsx` 文件头写的：
> 「只提交改动过的键（`commitOf` 比较草稿与快照）：共库时另一个进程随时可能在改同一张表。」

**这是一个真实的技术约束**（引擎 `apply_patch` 只接受变化键）。

→ **保留保存条**，并且**做成常显**（不是「有改动才出现」）：

- 位置：抽屉底部固定（不随内容滚）；
- 外观：`padding: 12 16` + 顶边 1px + 右侧主按钮「保存」+ 左侧「N 项未保存 / 没有改动」；
- 为什么常显：它是「这份表单的改动还没落库」的**唯一提示**；藏起来时人分不清「已经存了」与「没改过」，
  而桌面端那种「即时生效」的感知在本端没有等价物。

用例钉的也是这个：改一项 → 出现「有 1 项改动未保存」；保存后 → 「没有改动」。
自带保存的五个分组（模型服务 / 快捷输入 / 存储 / 关于 / 搜索源）不叠这条 —— 摆着只会让人以为还得再点一下。

### 第 2 条 · 少 5 个设置分组

| 桌面端有 | nsh 端 | 原因 |
|---|---|---|
| 代码显示 | 无 | 无 Monaco |
| 浏览器 | 无 | 无内嵌 webview |
| Agent 管理 | 无 | `HostEngine` 没有方法 |
| 技能 | 无 | 同上 |
| MCP | 无 | 同上 |
| Hook 插件 | 无 | 同上 |
| 知识库 | 无 | 同上 |

→ `nsh/DESIGN.md` §7 偏差 21 已详述。→ [19](19-unreachable.md)。

### 第 3 条 · 界面缩放（字体大小 B16 已补）

桌面端「通用 → 字体大小（小 / 中 / 大）」与「界面缩放」（webview `setZoom`，文字 / 图标 / 间距一起变）。

- **字体大小**：**B16 已做** —— 三档表逐项照 `theme.scss` 的 `[data-font-size]` 三组（不是乘系数：
  `2xl` 以上两档都跳 2）；`font(tier)` 在**渲染期**读全局 signal，换档即时重排（`ui/tokens.ts`）。
  代价：页面里不能再写裸 px —— B16 把 51 处 `fontSize: 12` 之类归到了 `font('sm')` 一类档位
  （`button.tsx` 的 `SIZE` 与 `markdown.ts` 的 `CODE_SIZE` 原本模块级求值，也改成了函数内取）。
- **界面缩放**：仍**没有**通道 —— `nsh` 8.1 只有 `setColorScheme` / `setTheme` / `setLocale` /
  `setSnapToWindowMargin`，没有全局 zoom / density（`windowState().scaleFactor` 是显示器 DPI）。
  桌面端那条是 webview `setZoom`，本端没有等价物。**宁可空着，不摆一个点了没用的滑杆。**

### 第 4 条 · 主题色（B16 已做）

桌面端「通用 → 主题色」= 9 个预设 + 原生取色器 + hex 输入 + 恢复默认。

本端 B16 做掉了，机制不同：`setTheme()` 是**整份替换**（只传 `primary` 会让 `card` / `sidebar` / `tool`
掉回 shadcn 默认 —— 探针实测，见 [08 §8.43](../08-host-spike.md)），所以先由 `scripts/gen-theme.mjs`
把 theme.json 生成成 `BASE_THEME`（门禁跑 `--check` 防漂移），再叠上派生的 8 个品牌 token
（`theme/accent.ts`，系数与桌面端 `accentPalette.ts` 逐字一致；默认色算出来必须等于 theme.json
现有值 —— 有一条单测就是拿那 16 个值对拍的）。

**没有原生取色器**：nsh 没有 `input[type=color]`，用「9 个色点 + hex 输入」替代（§7 第 4 条）。

---

## 6. DoD 七问

| # | 问题 | 代码事实 |
|---|---|---|
| 1 | **圆角** | 抽屉左边是 1px 描边（不是圆角）；导航项 8；选中指示器 8；分段轨道 8 / 段 6；开关轨道 12（24/2）/ 滑块 10；设置行无圆角（`.setting-row` 是横线分隔）；输入框仍是 `RADIUS`（10，桌面端 6） |
| 2 | **字号** | 抽屉标题 15/600；导航项 13（选中 600）；分组标题 16/600（行高 40）；行标题 14/500；行说明 12；分段 13（紧凑 12）；开关没有字。**B16 起这些档位随「字体大小」三档整体换**（`font(tier)` 读全局 signal） |
| 3 | **间距** | 左列 180（无外内距，内距 8 在导航里）+ 导航项 `10 12` + `margin-bottom 5`；内容 `padding: 24`；分组下距 12；行 `padding: 12 0`；保存条 `12 16` |
| 4 | **对齐** | 左列右缘 1px 线；内容区左缘 24；分组标题的底边线在内容列里满宽（两端到 24）；设置行左右两端顶到内容列 |
| 5 | **颜色** | 左列底 `sidebar`；选中 `accent-strong` + 主色字 + 600 + 图标主色；悬停 `accent`；分段选中 `control-active` + `SHADOW_SEGMENT`；开关开启 `primary` / 关闭 `toggle-off` / 滑块 `primary-foreground`；遮罩 `overlay`（亮 50% / 暗 70%） |
| 6 | **状态** | ① 悬停（导航项 `accent`、分段字转前景色）；② 选中（导航填实 + 分段凸起块）；③ 聚焦（输入框只有描边 —— `Input` 上不可给光晕，见小差异 10）；④ 禁用（`opacity .45`）；⑤ 开关 on/off；⑥ **未保存有改动**（底条计数，常显）；⑦ Esc 关闭抽屉 |
| 7 | **动效** | ① 抽屉滑入 + 遮罩淡入（`Sheet` 原生）；② 导航指示器弹簧；③ 分段选中块弹簧；④ 开关轨道底色 / 滑块位移各 200ms（`transitionProperty`，减动效时由框架直接落位）；⑤ 分组标题吸顶（无动画） |

**额外检查**：
- 12 组逐个点一遍 → **一条无头用例盖了五组 + 骨架几何**（`设置：外观 / 聊天 / 快捷输入 / 存储 / 关于 五组都能用`
  + `设置：骨架对齐（抽屉标题 15 / 分组标题 45 / 真开关 44×24 / 分段控件是一条轨道）`）；其余七组由另两条用例
  （安全与权限 / 搜索源 / 数据与配置 / 模型服务）盖住；
- **通用组四项（B16）**：一条用例盖「语言即时切换（含左列分组——那要求 `groups()` 是函数）/ 主题色即时预览 +
  恢复默认 / 字号三档重排 / 非法 hex 红字提示且不提交」；三张真机图：`settings-general`（浅色）、
  `settings-general-en`（英文）、`settings-general-dark`（深色 + 橙主题色—— 看色点选中环与主色贯穿
  「新会话 / 左列图标 / 保存键」）；
- **左列滚动**：12 项 × 41pt ≈ 500pt，抽屉高 = 窗高 - 30，窗高小于 540 就不够 ——
  桌面端为此外层写的就是 `overflow-y: auto`。**B8 已补齐**：`Tabs` 外面包一层 `Scroll`（`flex: 1` 纵向填满）
  + `testID="host-settings-nav-scroll"`；用例开一个 **424 高的窗**，先断言「关于」在视口外（`clipped`），
  再 `scroll` 到底后**按 y 位移**判定（见下）、点它并把右列切到那组。指示器的原生定位不受影响（指示器相对 `Tabs` 自身）。

  ⚠️ **真机的 `clipped` 不跟滚动更新**：滚到底后「关于」的 y 已从 560 到 372（视口 79–424），`clipped` 仍是 `true`
  —— 它按祖先链算（`Tabs` 总高 532 超出 Scroll 的 345，那一层本身就 clipped）。所以「滚出来了没」用 **y 真上移 ≥40** 判，
  再靠「点得到 → 右列真的切到关于」收尾。
- 键盘：`Tabs` 自己的上下键 / Home / End 可用，Tab 从选中项进内容区；Esc 关闭抽屉有用例；
- **深色档**：`accent-strong`（`#45475a`）与左列底 `sidebar`（`#242432`）的层次就是 §3.2 的结论。
  → ✅ 2026-10：`dark-settings` 图里左侧「聊天」选中块比列底亮一档、开关开 / 关两态分得清、分组标题吸顶正常。

⚠️ **验证缺口**：开关过渡的观感、导航弹簧的速度 —— 开发沙箱无显示后端，均未在真窗口看过（同 B1–B5 的口径）。
分组标题吸顶已在 `dark-settings` 真机图里看到（2026-10）。

---

## 7. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 17 组 | 12 组 | 5 组能力域未桥到本宿主（`nsh/DESIGN.md` §7 偏差 21） |
| 2 | 即时生效 | 草稿 + 底部保存条 | 引擎 `apply_patch` 只接受变化键；共库时另一进程可能同时在改 |
| 3 | 无保存条 | 有（且常显） | 同上；常显是为了不让人分不清「存过了」与「没改过」 |
| 4 | 主题色 9 档 + **原生取色器** + hex + 恢复默认 | 9 档 + hex + 恢复默认（**无取色器**） | nsh 没有 `input[type=color]`；hex 输入覆盖同一需求（B16） |
| 5 | 字体大小三档 **+ 界面缩放** | 字体大小三档（B16）；**界面缩放无** | 缩放没有框架通道（见 §5 第 3 条）；字号走 `font()` 读全局 signal，不需要重建树 |
| 6 | 抽屉宽 `min(680, 100%)` | 680 固定 | 本端最小窗宽 1000，680 永远放得下 |
| 7 | 导航选中「每项自己带 `active` 背景」 | 块指示器弹簧（底色、字重、图标色一致） | 机制不同、视觉同构；弹簧更好看且不跑 JS |
| 8 | `Select` 下拉（≥6 档时用） | 分段控件（枚举均 ≤4 档） | 见 §3.5；将来真出现长枚举再封 `ui/select.tsx` |
| 9 | `1.8em` / `2.6em` 等 em 尺寸 | 显式 px | 无字号缩放，em 无意义 |
| 10 | 输入框聚焦：主色描边 + 光晕 | 只有描边（没有光晕） | `Input` 只收描边色，`boxShadow` 上不了；`TextField` 的 `plain` 档同为描边 |
| 11 | 左列 `overflow-y: auto` | **已对齐**（B8：`Tabs` 外一层 `Scroll`） | 424 高的窗里 12 项放不下；补上后指示器仍由 `Tabs` 自己定位 |
| 12 | 分组标题吸顶时行从下面穿过 | 同（`position: 'sticky'` + `zIndex: 1` + 页面底色） | 机制一致；“盖住行”是真窗口观感，**未验** |
| 13 | `Toggle` 关闭色 `--toggle-off-bg` | 新 token `toggle-off`（同值） | 语义化：不复用 `scrollbar-thumb`（值一样但含义不同） |
| 14 | 通用组三项即时落库 | 三项**即时预览、保存才落库** | 与其余设置共用一条草稿 / 保存条；「改了没保存」由底条计数说清（§5 第 1 条） |
| 15 | 色点选中：背景色 2px 缝 + 自身色 4px 环 | 外层 2pt 自身色环 + 2pt 背景缝 + 内块缩 4 | 同一视觉构造；一个 `View` 只能画一道边框，所以用「外层做环、内层缩尺寸」 |
