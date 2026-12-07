# 17 · 设置抽屉

> **批**：B6 · **落点**：`nsh/src/screens/host/settings-sheet.tsx`（661 行）、`nsh/src/ui/drawer.tsx`、`nsh/src/ui/nav-tabs.tsx`、`settings-*.tsx` 四个列表型分组
>
> 桌面端的设置面板有 **17 组**；nsh 端有 **12 组**（`nsh/DESIGN.md` §7 偏差 21 已记）。
> 两边的骨架（右侧贴边 + 左列分组 + 右列内容）已经一致，差的是：
> **① 左列分组没有图标；② 表单骨架（`section` / `setting-row` / `segmented-control` / `Toggle`）的细节；
> ③ 抽屉宽度与遮罩。**
>
> ⚠️ 这一块**改动量大但收益集中**：它是「设置页看起来像另一个 App」的全部原因，
> 也是唯一一处「一屏里有 30+ 个控件」的地方。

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
| 宽度 | `min(680px, 100%)` | 680（固定）⚠️ 见 [02 §3 第 10 条](02-tokens.md) |
| 左描边 | 1px `border-color` | `borderLeftWidth: 1` ✅ |
| **阴影** | `-4px 0 20px rgba(0,0,0,.08)`（向左投） | **无** ❌ |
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
| 左列底 | `sidebar-bg`（`#f9fafb` / `#242432`） | `secondary`（`#f7f7f8` / `#181825`） ⚠️ |
| 头部 | `padding: 16` + 底边 + 标题 15/600 + 关闭键 **28×28**（图标 16） | 标题 16/600，关闭键 28 ✅ |
| 导航外距 | `padding: 8` | `NavTabs` 内 `padding: 4` ⚠️ |
| 每项 | `padding: 10 12` / 圆角 **8** / `margin-bottom: 5` / 字号 **13** / **图标 18 + gap 8** | 无图标 / `padding: 8 10` / 圆角 8 / 字号 13 |
| 悬停 | `hover-bg` | `accent` ✅（同值） |
| 选中 | 底 `active-bg` + 字主色 + **600** + **图标也变主色** | 底 `background`（挖空）+ 字主色 |
| 选中块怎么来 | 每个 `nav-item` 自己带背景 | `Tabs` 的原生指示器弹簧 |

⚠️ **选中态的机制不同**：桌面端是「每项自己带 `active` 背景」，nsh 端是「一块指示器滑过去」。
nsh 的做法**更好看**（有弹簧动画），但底色不同（`background` 挖空 vs `active-bg` 填实）。
→ 见 §3.2。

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

| 项 | 真值 |
|---|---|
| 内容内距 | **24** |
| 分组（section） | 下距 12 |
| 分组标题 | **16 / 600 / 行高 40** + 底边 1px + **吸顶** |
| 分组说明 | 12 / 次要色 / 行高 1.6 / `margin: 2 0 16` |
| 设置行 | `padding: 12 0` + 底边 1px（最后一个无） |
| 行标题 | **14 / 500** |
| 行说明 | **12 / 次要色 / `margin-top: 2`** |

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

⚠️ **`--control-active-bg` 是亮暗**方向相反**的两档**（亮 `#fff`，暗 `#45475a`）——
见 [02 §3 第 4 条](02-tokens.md)。

### 1.5 其它控件

| 控件 | 关键真值 | 出处 |
|---|---|---|
| **Toggle** | 44×24，滑块 20，内距 2，开启 `accent`，关闭 `--toggle-off-bg`（`#ccc` / `#585b70`），`transition: .2s` | `shared/Toggle/style.scss` |
| **Toggle（sm）** | 32×18，滑块 14 | 同上 |
| **Select** | 高 **2.6em**（≈34px @13），圆角 8，`input` 底，1px 描边，聚焦主色 + 光晕；下拉面板圆角 8 + `0 8px 24px`；选中项主色 + 主色薄底 | `shared/Select/style.scss` |
| **Slider** | — | `shared/Slider/style.scss`（1005 B） |
| **输入框** | `padding: 7 10`，圆角 6，`input` 底，聚焦主色 + 光晕 | `general-settings.scss:340` |
| **数值输入（带单位）** | 内距 `0 10`，输入区宽 64，右对齐，`tabular-nums` | `general-settings.scss:390` |
| **保存条** | 见下 | — |

### 1.6 保存条

nsh 端有一个「改动计数 + 保存」的底条。桌面端**没有**这种条 ——
桌面端的设置是**即时生效**（每个控件变了就写）。

→ 见 §5 第 1 条。

---

## 2. NSH 端现状与差距

`settings-sheet.tsx`：

```tsx
<Drawer testID="host-settings-drawer" open={…} title={copy.hostSettingsTitle} topInset={TITLE_BAR_HEIGHT}>
  <View style={{ flexDirection: 'row', flex: 1 }}>
    <View class="bg-secondary" style={{ width: 180, borderRightWidth: 1, borderRightColor: color('border'), padding: 4 }}>
      <NavTabs testID="host-settings-nav" items={GROUPS} value={props.group} onChange={…} />
    </View>
    <SettingsBody store={store} group={props.group} />
  </View>
</Drawer>
```

| # | 项 | 桌面端 | NSH 端 | 处理 |
|---|---|---|---|---|
| 1 | 抽屉阴影 | `-4px 0 20px rgba(0,0,0,.08)` | 无 | 加 |
| 2 | 抽屉顶偏移 | 30 | 30 ✅ | ✅ |
| 3 | 抽屉宽度 | `min(680, 100%)` | 680 固定 | ⚠️ 本端最小窗宽 1000，680 永远放得下 → **不改** |
| 4 | 左列宽 | 180 | 180 ✅ | ✅ |
| 5 | 左列底 | `sidebar-bg` | `secondary` | 补 token（[02 §3 第 3 条](02-tokens.md)） |
| 6 | 左列头部 | `padding: 16` + 底边 + 标题 15/600 | `Drawer` 的头部 `paddingHorizontal: 16, paddingVertical: 10` + 标题 **16/600** | 标题改 15？见 §3.1 |
| 7 | 导航外距 | `padding: 8` | `padding: 4` | 改 8 |
| 8 | **导航图标** | 每项 18×18 + `gap: 8` | **无** | ★ 加（[06 §3.4](06-icons.md)） |
| 9 | 导航项内距 | `10 12` | `8 10` | 改 |
| 10 | 导航项字号 | 13 | 13 ✅ | ✅ |
| 11 | 导航选中 | 底 `active-bg` + 主色 + 600 + 图标主色 | 指示器 `background`（挖空）+ 主色字 | 见 §3.2 |
| 12 | 内容内距 | **24** | 待查 | 改 |
| 13 | 分组标题 | 16/600/行高 40 + 底边 + **吸顶** | 待查 | 改 |
| 14 | 设置行 | `padding: 12 0` + 底边 | 待查 | 改 |
| 15 | 行标题 / 说明 | 14/500 + 12/次要 | 待查 | 改 |
| 16 | 分段控件 | 轨道 8 / 段 6 / 内距 3 / 13px / 选中 `control-active` | 用 `Button` 的 `secondary`/`ghost` 切换 | ★ 见 §3.3 |
| 17 | Toggle | 44×24 | 待查（可能用 `Button` 两态） | 见 §3.4 |
| 18 | Select | 2.6em / 圆角 8 | 待查 | 见 §3.5 |
| 19 | 保存条 | **无**（即时生效） | 有「改动计数 + 保存」 | 见 §5 第 1 条 |
| 20 | 17 组 vs 12 组 | 17 | 12 | 见 §5 第 2 条 |

---

## 3. 落地方案

### 3.1 左列头部标题字号

| | 桌面端 | NSH 端（`Drawer`） |
|---|---|---|
| 抽屉标题 | `--font-size-lg` = **15** / 600 | **16** / 600 |

差 1px。**这一处改 `Drawer` 会影响所有抽屉**（目前只有设置这一个）→ 改。

⚠️ 但 `Drawer` 的标题也用于「屏幕阅读器的对话框名字」，改字号不影响它。

### 3.2 导航选中态：两种机制的取舍

| | 桌面端 | NSH 端 |
|---|---|---|
| 机制 | 每项自己带 `active` 背景 | `Tabs` 的原生指示器（弹簧滑过去） |
| 底色 | `active-bg`（`#e8e8ed` / `#45475a`） | `background`（`#fff` / `#1e1e2e`，**挖空效果**） |
| 字色 | 主色 + 600 | 主色 |
| 图标 | 变主色 | （无图标） |

**桌面端的做法是「填实」，nsh 是「挖空」。** 在浅色下：
- 填实 = `#e8e8ed` 灰块（左列底 `#f9fafb` 上略深）
- 挖空 = `#fff` 白块（左列底 `#f9fafb` 上略白）

**两个都行，视觉差别不大。** 但深色下差别明显：

- 桌面端：左列 `#242432`，选中 `#45475a`（**更亮**）
- nsh：左列 `#181825`，选中 `#1e1e2e`（**更亮一点，但很弱**）

→ **改 nsh 的指示器底色为 `active-bg`**：

```tsx
indicatorStyle={{
  left: 4, right: 4,
  borderRadius: RADIUS_INNER,
  backgroundColor: color('active-bg'),   // ← 新 token（02 §3 第 2 条）
}}
```

⚠️ 同时把 `NavTabs` 的 `hoverStyle` 保持 `accent`（== 桌面端 `hover-bg`）。
这样「悬停 = 浅一档、选中 = 深一档」，与桌面端同构。

### 3.3 分段控件（★ 需要新控件）

**现状**：nsh 端所有「几选一」都用 `Button variant="secondary"/"ghost"` 拼一排。
桌面端用的是 `segmented-control`（一条轨道 + 一个凸起的选中块）。

**视觉差别很大**：一排按钮 vs 一条分段控件。

**落地**：在 `ui/` 加一个 `Segmented` 控件：

```tsx
// nsh/src/ui/segmented.tsx

/**
 * 分段控件（桌面端 .segmented-control）：一条 `input` 底的轨道 + 一个凸起的选中块。
 *
 * 底座用 `Tabs`（原生指示器弹簧平移，不经过 JS），而不是自己拼一排按钮。
 * ⚠️ 需要 `Tabs` 的 `indicatorStyle` 支持「跨轴内缩 + 底色」（`NavTabs` 已在用同一套）。
 */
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
| 选中块 | 底 `control-active`（**新 token**）+ `boxShadow: SHADOW_SEGMENT` |
| 未选字色 | `muted-foreground`，悬停 → `foreground` |
| 选中字色 | `foreground` + **500** |

⚠️ **`Tabs` 的指示器是原生弹簧，做不出「凸起的阴影」**（指示器是底层的一个 `View`）。
→ 给 `indicatorStyle` 加 `boxShadow`。若 `indicatorStyle` 只接受部分字段，就在**选中的那个 `Tab` 自己身上**加阴影与底色
（用 `group-selected:` 类或 `selected` 判断），放弃弹簧动画。

### 3.4 Toggle

桌面端 `Toggle`：44×24，滑块 20，内距 2，0.2s 过渡。

nsh 端如果是「用 `Button` 两态」，形状完全不同（一个开关 vs 一个按钮）。

**先查 `nsh/base` 有没有 `Switch` / `Toggle`**（`types.d.ts` 搜 `switch`）。
有 → 包一层 `ui/toggle.tsx`（外观：轨道圆角 `height/2`，开启 `primary`，关闭 `toggle-off`，滑块白圆）。
没有 → **两种做法**：
- (a) 用 `Button` 两态（现状），补一句「这是开关」的文案；
- (b) 自己拼一个：一个 `View`（轨道）+ 一个 `View`（滑块）+ `AnimatedValue` 驱动 `translateX`。

→ 建议 (b)：**开关是设置页出现频率最高的控件，值得做**。成本约 60 行。

### 3.5 Select

桌面端 `custom-select`：高 2.6em、圆角 8、`input` 底、聚焦主色 + 光晕、下拉面板带阴影。

nsh 端如果用的是 `Menu` / `Popover` + 一排按钮，形状不同。

→ 先查 `nsh/base` 有没有 `Select`（`types.d.ts` 搜 `select`）。
有 → 包一层 `ui/select.tsx`（外观照桌面端）。
没有 → 用 `Menu` 做（触发器是一颗「值 + 箭头」的按钮，与桌面端近似），记小差异。

### 3.6 内容区：抽一个 `SettingRow` / `Section`

nsh 端的设置各组（`settings-quick-input` / `settings-rules` / `settings-search` / `settings-storage` / `settings-sheet` 的 body）
现在**各写各的表单行**。桌面端是共用的 `.setting-row`。

→ 在 `ui/` 加两个轻量组件：

```tsx
// nsh/src/ui/settings-form.tsx
/** 设置分组：标题（吸顶）+ 说明 + 内容。 */
export function SettingSection(props: { title: string; desc?: string; children?: JSX.Element })
/** 设置行：左侧「标题 + 说明」，右侧控件。 */
export function SettingRow(props: { label: string; desc?: string; children?: JSX.Element })
```

这样 12 组的表单骨架**只有一处答案**，改一次全站跟着变（符合 `nsh/DESIGN.md` §3 的纪律）。

---

## 4. 施工步骤

1. **先抽 `SettingSection` / `SettingRow`**（§3.6），把现有 5 个设置文件改成用它；
2. 改 `Drawer`（标题 15 + 阴影）；
3. 改 `NavTabs`（内距 8 + 项内距 `10 12` + **加图标** + 指示器底色 `active-bg`）；
4. 加 `Segmented`（§3.3），替换所有「一排按钮选一个」；
5. 加 `Toggle`（§3.4），替换所有开关式设置；
6. 逐组核对内容区（§1.3 的规格）；
7. **每改一组拍一张截图**（设置页是最容易「改着改着不一致」的地方）。

---

## 5. 不做的项与理由

### 第 1 条 · 保存条（nsh 的「改动计数 + 保存」）

桌面端**即时生效**（每个控件变就写）。

nsh 端是「草稿 + 底部保存条」，理由是 `settings-sheet.tsx` 文件头写的：
> 「只提交改动过的键（`commitOf` 比较草稿与快照）：共库时另一个进程随时可能在改同一张表。」

**这是一个真实的技术约束**（引擎 `apply_patch` 只接受变化键）。

→ **保留保存条**，但**把它做成桌面端没有的一件东西**：

- 位置：抽屉底部固定；
- 外观：`padding: 12 16`，顶边 1px，右侧主按钮「保存」+ 左侧「N 项未保存」；
- **未改动时隐藏**（现在是否常显？待查）。桌面端没有这条，但**留一条比假装即时生效要诚实**。

记小差异并说明原因。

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

### 第 3 条 · 字体大小 / 界面缩放

桌面端有「通用 → 字体大小（小/中/大）」与「界面缩放」。

nsh 端**没有**（`nsh` 没有全局字号缩放通道，见 [03 §5 第 1 条](03-typography.md)）。

→ 归入 C 类。[19](19-unreachable.md)。

### 第 4 条 · 主题色 9 档色板

桌面端「通用 → 主题色」有 9 个预设 + 取色器。
nsh 端只有「外观 → 浅色 / 深色 / 跟随系统」（`setColorScheme` 三态）。

→ [02 §5.1](02-tokens.md)。C 类。

---

## 6. DoD 七问

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | **圆角** | 抽屉左描边 0；导航项 8；选中指示器 8；分段轨道 8 / 段 6；输入框 6；Toggle 12（24/2） |
| 2 | **字号** | 抽屉标题 15/600；导航项 13；分组标题 16/600（行高 40）；行标题 14/500；行说明 12；分段 13（紧凑 12） |
| 3 | **间距** | 左列 180 + 头部 `padding: 16` + 导航 `padding: 8` + 项 `padding: 10 12` + `margin-bottom: 5`；内容 `padding: 24`；行 `padding: 12 0` |
| 4 | **对齐** | ★ 左列右缘 1px 线；内容区左缘 24；每组标题的底边线**左缘与内容区左缘齐**（不是满宽）；设置行左右两端 |
| 5 | **颜色** | 左列底 `sidebar-bg`；选中 `active-bg` + 主色字 + 600；分段选中 `control-active`；Toggle 开启 `primary`；遮罩 30% |
| 6 | **状态** | ① 悬停（导航 / 行内按钮）；② 选中（导航 / 分段）；③ 聚焦（输入框主色描边 + 光晕）；④ 禁用；⑤ 开关 on/off；⑥ **未保存有改动**（保存条出现）；⑦ Esc 关闭抽屉 |
| 7 | **动效** | ① 抽屉滑入 0.2s + 遮罩淡入 0.15s；② 导航指示器弹簧平移；③ 分段选中块弹簧；④ Toggle 滑块 0.2s；⑤ 分组标题吸顶（无动画） |

**额外检查**：
- 12 组逐个点一遍，确认每组都能开、内容不空、底部保存条行为正确；
- **左列滚动**：分组多到超出高度时能滚（桌面端为此外加了 `overflow-y: auto`）；
- 键盘：Tab 顺序（左列 → 内容）、Esc 关闭、焦点关闭后回到打开它的那颗按钮；
- **深色档**：`active-bg` 与左列底 `sidebar-bg` 的层次（这是 §3.2 的核心）。

---

## 7. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 17 组 | 12 组 | 5 组能力域未桥到本宿主（`nsh/DESIGN.md` §7 偏差 21） |
| 2 | 即时生效 | 草稿 + 底部保存条 | 引擎 `apply_patch` 只接受变化键；共库时另一进程可能同时在改 |
| 3 | 无保存条 | 有 | 同上 |
| 4 | 主题色 9 档 + 取色器 | 三态（浅 / 深 / 跟随） | 无运行期换主题通道（[02 §5.1](02-tokens.md)） |
| 5 | 字体大小三档 + 界面缩放 | 无 | 无全局字号缩放通道（[03 §5](03-typography.md)） |
| 6 | 抽屉宽 `min(680, 100%)` | 680 固定 | 本端最小窗宽 1000，680 永远放得下 |
| 7 | 导航选中「填实」 | 现在「挖空」（建议改填实） | §3.2 |
| 8 | 设置页 `.section-title` 吸顶 | 待查（建议做） | `position: 'sticky'` 在 nsh 可用 |
| 9 | `1.8em` / `2.6em` 等 em 尺寸 | 显式 px | 无字号缩放，em 无意义 |
