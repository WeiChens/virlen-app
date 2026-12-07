# 09 · 主区头部：工具栏与视图 tab

> **批**：B3（骨架）· **落点**：`nsh/src/screens/host/index.tsx`（工具栏）、主区各面板的「标题 + 返回」头
>
> 「主区头部」在桌面端是**两层**：`--chat-toolbar-h: 42px` 的工具栏 + `--chat-view-tabs-h: 32px` 的视图 tab，
> 两者共 74px（+1px 底边线）。nsh 端是一层 44px 的工具栏。
>
> 这一块决定了「对话从哪儿开始」—— 它的高度一变，下面的消息流与输入区全跟着动。
>
> **B3 已落地（2026-12）**：高 **42**、内距 **8**、侧栏开关 **32×32 / 字形 18**；
> 五颗动作分两档（带数据的目录 / 模型是 `outline`，纯动作的压缩 / 搜索 / 设置是 28×28 图标按钮 + tooltip）；
> 欢迎态 logo 56 + 0.5s 缩放入场、标题 22/600、整块上移 80。逐项结果在 §2.1。

---

## 1. 桌面端真值

出处：`src/ui/pages/chat/chat-view.scss`、`src/ui/pages/chat/components/tabs/style.scss`、
`theme.scss` 的布局尺寸段。

### 1.1 两层结构

```
.chat-header {                       /* header 外框：工具栏 + tab，共用一条底边线 */
  flex: none; display: flex; flex-direction: column;
  background: var(--bg-primary);
  &.active { border-bottom: 1px solid var(--border-color); }
}
.chat-toolbar { height: var(--chat-toolbar-h); }      /* 42 */
.chat-view-tabs { height: var(--chat-view-tabs-h); }  /* 32（margin-top 2 + 行高 16 + 下划线留白 14） */
```

| 令牌 | 值 | 含义 |
|---|---|---|
| `--chat-toolbar-h` | **42px** | 工具栏高度 |
| `--chat-view-tabs-h` | **32px** | tab 条高度（含 2px 上间距） |
| 底边线 | 1px `border-color` | 挂在 `.chat-header` 上（**不是**在工具栏上） |

> 桌面端在 `theme.scss` 里写了注释：底边线必须挂在 `.chat-header` 上，
> 因为 tab 的**选中下划线要压在它上面**（`bottom: -1px`）。挂在工具栏上会变成两条线。

### 1.2 工具栏

```
.chat-toolbar {
  display: flex; align-items: center; gap: 8px;
  padding: 0 8px;
  background: var(--bg-primary);
  height: 42px;

  .toggle-sidebar-btn {           /* 侧栏开关 */
    width: 32px; height: 32px; border-radius: 6px; background: transparent;
    color: var(--text-secondary);
    &:hover { background: var(--hover-bg); }
    svg { width: 18px; height: 18px; }
  }

  .toolbar-icon-btn {             /* 图标按钮（搜索、右侧面板等） */
    position: relative;
    width: 28px; height: 28px; border-radius: 6px;
    color: var(--text-secondary);
    &:hover { background: var(--hover-bg); color: var(--text-primary); }
    &.is-active { background: var(--accent-bg); color: var(--accent-color); }
    svg { width: 16px; height: 16px; }
    .toolbar-badge {              /* 右上角小徽标 */
      position: absolute; top: -3px; right: -3px;
      min-width: 1.56em; height: 1.56em; padding: 0 .34em; border-radius: .78em;
      background: var(--accent-color); color: var(--primary-fg);
      font-size: calc(var(--font-size-2xs) - 1px);   /* 9 */
      pointer-events: none;
    }
  }

  .chat-title {                   /* 会话标题 */
    flex: 1; font-size: var(--font-size-base);   /* 14 */
    font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }

  .chat-toolbar-actions {         /* 右侧动作组 */
    display: flex; align-items: center; gap: 6px; margin-left: auto;
  }

  .workspace-btn {                /* 工作目录 */
    display: flex; align-items: center; gap: 4px;
    padding: 3px 8px; height: 28px;
    border: 1px solid var(--border-color); border-radius: 5px;
    background: var(--bg-primary);
    font-size: var(--font-size-sm);   /* 12 */
    color: var(--text-secondary);
    &:hover { background: var(--hover-bg); border-color: var(--accent-color); color: var(--text-primary); }
    &.has-path { color: var(--text-primary); }
    svg { width: 14px; height: 14px; }
    .workspace-label { max-width: 180px; 省略号 }
  }

  .cancel-btn {                   /* 「停止」 */
    padding: 4px 12px; border: 1px solid var(--border-color);
    border-radius: 6px; background: transparent;
    font-size: var(--font-size-md);   /* 13 */
    &:hover { background: var(--hover-bg); }
  }
}
```

| 项 | 真值 |
|---|---|
| 工具栏高 | **42** |
| 内距 | `0 8`，元素间 `gap: 8` |
| 侧栏开关 | **32×32**，图标 **18**，圆角 6 |
| 图标按钮 | **28×28**，图标 **16**，圆角 6 |
| 会话标题 | **14 / 600**，`flex: 1`，单行省略 |
| 右侧动作组 | `gap: 6`，`margin-left: auto` |
| 工作目录按钮 | 高 **28**，内距 `3 8`，圆角 **5**，字号 12，图标 14，描边 1px |
| 停止按钮 | 内距 `4 12`，圆角 6，字号 **13**，描边 1px |

### 1.3 视图 tab（对话 / 轨迹）

```
.chat-view-tabs {
  display: flex; margin-top: 2px; padding-left: 12px;
  position: relative; z-index: 1;
  --tab-underline-x: 0px; --tab-underline-w: 0px;
  &::after {                      /* 两枚 tab 共用一条下划线 */
    position: absolute; left: 0; bottom: -1px;
    width: var(--tab-underline-w); height: 2px; border-radius: 2px;
    background: var(--accent-color);
    transform: translateX(var(--tab-underline-x));
    transition: transform .2s ease-in-out, width .2s ease-in-out;
  }
}
.chat-view-tab {
  padding: 6px 18px 8px;          /* 行高 16 + 6 + 8 = 30，+2 margin = 32 */
  border: none; background: transparent;
  font-size: var(--font-size-sm);   /* 12 */
  line-height: 16px;
  font-weight: 500;
  color: var(--text-tertiary);
  transition: color .2s ease-in-out;
  &:hover { color: var(--text-secondary); }
  &.is-active { color: var(--accent-color); }
}
```

| 项 | 真值 |
|---|---|
| tab 条高 | **32**（2 上距 + 30） |
| 左内距 | **12** |
| 每个 tab | `padding: 6 18 8`，行高 16，字号 **12**，字重 **500** |
| 未选色 | `--text-tertiary`（**三级**，不是二级） |
| 悬停色 | `--text-secondary` |
| 选中色 | `--accent-color`（主色） |
| **下划线** | **2px 高**，圆角 2，主色，`bottom: -1px`（压在底边线上），**两 tab 共用一条并平移**，`transform + width` 0.2s ease-in-out |

**「共用一条下划线平移」是关键**：不是每个 tab 自己画一条，而是容器上一条，
x 与 width 由 tsx 量出后写进 CSS 变量。所以切换时是「滑过去」而不是「灭一个亮一个」。

### 1.4 无会话时的欢迎态

```
.welcome-layout {
  flex: 1; display: flex; flex-direction: column;
  align-items: center; justify-content: center;
  gap: 24px; padding-bottom: 80px;      /* ← 视觉重心上移 80px */
}
.welcome-screen {
  padding: 10px; text-align: center;
  .welcome-icon { animation: welcome-logo-show .5s ease-in-out; img { width: 56px; height: 56px; } }
  h2 { font-size: var(--font-size-4xl); /* 22 */ font-weight: 600; margin: 0 0 8px; }
  p  { color: var(--text-secondary); font-size: var(--font-size-base); margin: 0 0 32px; }
  .quick-actions {                     /* 快捷动作胶囊 */
    display: flex; flex-wrap: wrap; gap: 8px; justify-content: center; max-width: 500px;
    button { padding: 8px 16px; border: 1px solid var(--border-color); border-radius: 20px;
             background: var(--bg-primary); font-size: var(--font-size-md);   /* 13 */
             &:hover { background: var(--hover-bg); border-color: var(--accent-color); } }
  }
}
```

| 项 | 真值 |
|---|---|
| logo | **56×56**，入场动画 `scale .8→1.1→1` + 淡入，**0.5s** |
| 标题 `h2` | **22**（`4xl`）/ 600，下距 8 |
| 副标题 | 14，次要色，下距 **32** |
| 快捷胶囊 | `padding: 8 16`，圆角 **20**（胶囊），字号 13，悬停变主色描边 |
| 整体 | 居中但**上移 80px**（`padding-bottom: 80`） |

---

## 2. NSH 端现状与差距

`nsh/src/screens/host/index.tsx`（工具栏在主区顶部）：

```tsx
<View class="bg-background" style={{
  height: 44,                          // ⚠️ 桌面端 42
  flexDirection: 'row', alignItems: 'center', gap: 8,
  paddingHorizontal: 16,               // ⚠️ 桌面端 8
  borderBottomWidth: 1, borderColor: color('border'),
}}>
  <IconButton testID="host-sidebar-toggle" name="panel" size={28} />   {/* ⚠️ 桌面端 32，图标 18 */}
  <Text testID="host-title" style={{ flex: 1, fontSize: 14, fontWeight: 600 }}>{title()}</Text>
  <Button label={copy.hostWorkspace} size="sm" variant={...} />        {/* 文字按钮 */}
  <Button label={copy.hostCompress}  size="sm" variant={...} />
  <Button label={copy.hostSearch}    size="sm" variant={...} />
  <Button label={modelLabel()}       size="sm" variant={...} />
  <Button label={copy.hostSettings}  size="sm" variant={...} />
</View>
```

| # | 项 | 桌面端 | NSH 端 | 处理 |
|---|---|---|---|---|
| 1 | 头部高度 | 42 + 32(tab) = 74 | **44**（一层） | 见 §3.1 |
| 2 | 内距 | `0 8` | `0 16` | 改 8 |
| 3 | 侧栏开关 | 32×32 / 图标 18 | 28×28 / 图标 14 | 改 32 / 18 |
| 4 | 会话标题 | 14 / 600 | 14 / 600 ✅ | ✅ |
| 5 | 底边线 | 1px（挂 header 上） | 1px ✅ | ✅ |
| 6 | 五个动作 | **图标按钮 28×28**（带徽标） | **文字按钮** `sm`（高 28） | 见 §3.2 |
| 7 | 视图 tab | 对话 / 轨迹（12px，滑动下划线） | **无** | 见 §5 第 1 条 |
| 8 | 欢迎态 logo 入场 | 0.5s 缩放 | 无 | 加（[05 §3.6](05-motion.md)） |
| 9 | 欢迎态 `h2` | 22 / 600 | 20 / 600 | 改 22 |
| 10 | 欢迎态上移 | `padding-bottom: 80` | `paddingBottom: 80`（B3 已对齐） | ✅ |
| 11 | 快捷胶囊 | 圆角 20，字号 13 | 无（快捷输入在输入区） | 见 §5 第 2 条 |
| 12 | 工作目录按钮 | 高 28 / 圆角 5 / 12px / 图标 14 / 描边 | 文字按钮 `sm` | 改 |

### 2.1 B3 落地结果（逐项）

| # | 项 | 结果 |
|---|---|---|
| 1 | 头部高度 74 | ✅ **42 单层**（§3.1 方案 A）；视图 tab 不做（§5 第 1 条） |
| 2 | 内距 `0 8` | ✅ 改 8（`paddingHorizontal: 8`） |
| 3 | 侧栏开关 32×32 / 18 | ✅ `IconButton size={32} iconSize={18}` + tooltip（「隐藏 / 显示侧栏」随状态变） |
| 4 | 会话标题 14/600 | ✅ 未动（`font('base')` + 600 + `numberOfLines: 1`） |
| 5 | 底边线 1px | ✅ 只有一条（在工具栏自己身上；本端没有 tab 条，所以不需要桌面端「挂 header 上」那手） |
| 6 | 五个动作 | ✅ 分两档：**带数据的**（目录 / 模型）→ `Button variant="outline"`（高 28 / 圆角 5 / 12pt / 描边 1px / 图标 14）；**纯动作**（压缩 / 搜索 / 设置）→ `IconButton size={28}`（字形 16）+ tooltip；面板开着时 `active`（底 `accent` + 字形主色） |
| 7 | 视图 tab | ❌ 不做（§5 第 1 条） |
| 8 | 欢迎态 logo 入场 | ✅ `Logo size={56} animateIn={true}`（`logoInMotion`：scale 0.8→1.1→1 + 淡入 **500ms**，减动效时直接落终点） |
| 9 | 欢迎态 `h2` 22/600 | ✅ `font('4xl')` + 600 |
| 10 | 欢迎态上移 | ✅ `paddingBottom: 80` |
| 11 | 快捷胶囊 | ❌ 不做（§5 第 2 条） |
| 12 | 工作目录按钮 | ✅ `outline` + `folder` 图标 14；**不是**「按钮 + 下拉箭头」（§3.3） |

顺带补上的两件（原表没有）：

- **tooltip**：`IconButton` 的 `tooltip` 走 `nsh/base` 的 `Tooltip`（`tooltipBubble()`：深底白字 / 圆角 6 / 小投影 / `delay: 500`）—— 图标按钮没文字，不给说明就是让人猜；
- **方向键 / 键盘可达**：按钮都是 `nsh/base` 的 `Button`，Tab 可达、回车 / 空格可触发（不另做 roving tabindex）。

---

## 3. 落地方案（**B3 已落地**）

### 3.1 高度：42 还是 44？（✅ 选了 A）

**桌面端 42 + 32(tab) = 74；nsh 端只有一层 44。**

三个选择：

| 方案 | 做法 | 代价 |
|---|---|---|
| **A** | 工具栏改成 **42**，不加 tab | 头部从 44 → 42（-2px）。**最小改动，视觉基本一致** |
| **B** | 工具栏 42 + 一个 32px 的空 tab 条 | 头部 74，多出 32px 空白 —— **除非真做 tab，否则是浪费** |
| **C** | 保持 44 | 与桌面端差 2px。在 800 高的窗口里占 5.5% vs 5.25%，**看不出来** |

→ **推荐 A**（改成 42，不加 tab）。2px 的变化在真窗口里能看出「比例更紧」，且与其他对齐项（内距 16→8）一起改时整体更像。

### 3.2 五个文字按钮 → 图标按钮（✅ 已落地，但「设置」也换了图标）

桌面端工具栏右侧是**图标按钮**（28×28 + 徽标），nsh 端是**文字按钮**（5 个中文词）。
这是「看着不是同一个应用」的又一来源：一排四字中文标签 vs 一排小图标。

**但**：桌面端的那些图标按钮**有 tooltip**（`title` 或 `Tooltip` 组件），
nsh 端如果没有 tooltip 能力，换成图标会让用户「不认识」。

→ 分两步：

1. **先确认 nsh 有没有 tooltip**（`nsh/base` 里有没有 `Tooltip`，查 `types.d.ts`）。
   有 → 换成图标 + tooltip。
   没有 → **保留文字按钮，但统一成桌面端的 `workspace-btn` 形状**（高 28 / 内距 3 8 / 圆角 5 / 字号 12 / 描边 1px），
   这样至少「一排胶囊按钮」的观感接近。
2. 无论哪条，**「设置」这颗保留文字**（它是全局入口，图标不够直观）。

### 3.3 工作目录按钮的两种形态（✅ 按本节落地）

桌面端 `.workspace-display` 是「按钮 + 右侧下拉箭头」的组合（`border-radius: 6px 0 0 6px` +
`border-right: none`），点箭头弹「最近用过」菜单。而且**任一半悬停时两个同时高亮**（`:has()`）。

nsh 端的工作目录是**主区的一整屏**（`workspace-panel.tsx`），不是下拉。
→ **保持现状**（面板形态），但把工具栏那颗按钮改成桌面端形状（§3.2 第 1 步）。

### 3.4 欢迎态（✅ 已落地）

```tsx
// 目标形态
<View style={{ flex: 1, alignItems: 'center', justifyContent: 'center', gap: 24, paddingBottom: 80 }}>
  <Logo size={56} />                       // 加 0.5s 入场动画（见 05 §3.6）
  <Text class="text-foreground" style={{ fontSize: font('4xl'), fontWeight: 600 }}>{copy.appName}</Text>
  <Text class="text-muted-foreground" style={{ fontSize: font('base'), marginBottom: 32 }}>
    {copy.hostWelcomeHint}
  </Text>
</View>
```

⚠️ **`gap: 24` 与 `marginBottom: 32` 会叠加**（桌面端也是这样：`gap: 24` 用于 logo↔h2，
`p { margin: 0 0 32px }` 用于 h2↔p）。照抄即可。

### 3.5 主区各面板的「标题 + 返回」头

nsh 端有五个主区面板（检索 / 模型 / 压缩 / 工作目录 / Provider 设置），
每个内部都有自己的一行「16px 标题 + 一颗返回按钮」。

桌面端这类面板（模型切换、压缩、工作目录）都是**弹层**（`model-switcher` / 抽屉 / 下拉），
**没有对照物**。

→ 统一这五处为同一个形状（现在各写各的）：

```tsx
// 建议抽成 ui/panel-header.tsx
<View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
  <Text class="text-foreground" style={{ flex: 1, fontSize: font('xl'), fontWeight: 600 }}>{title}</Text>
  {action}
</View>
```

字号用 `xl`(16) / 600 —— 与桌面端 `.section-title` 一致（`general-settings.scss:196`）。

**B3 未做抽控件**：五屏的面板头**形状已经一致**（`flex: 1` + `fontSize: 16` + 600 + 右侧动作），
差的只是「没抽成一个组件」—— 那是重构、不改外观，而 B3 想动的是骨架。
→ 留到 B6 收尾时连 B4/B5 新加的面板一起收。

---

## 4. 如果要做视图 tab（可选）

桌面端 tab 有「对话 / 轨迹」。**轨迹是 C 类**（无轨迹数据），所以 tab 只剩一个 → 无意义。

但 nsh 端主区有**五屏**（对话 / 检索 / 模型 / 压缩 / 工作目录），
如果以后想把它们做成 tab 而不是「工具栏按钮切屏」，那 tab 条就有意义了。

**那是产品决策，不是 UI 还原** → 记进 [20](20-roadmap.md)，本篇不做。

若要真做，落地要点：

- 下划线要「两 tab 共用一条并平移」→ 用 `AnimatedValue` 驱动 `translateX` + `width`，
  或直接用 `nsh/base` 的 `Tabs`（它的 `indicatorStyle` 是**原生弹簧平移**，见 `types.d.ts:5341`）。
  **`Tabs` 是正解** —— 它在选中项变化时原生移动指示器，不经过 JS。
- `NavTabs`（`ui/nav-tabs.tsx`）已经是对 `Tabs` 的封装，但它写死了 `orientation="vertical"`。
  加一个 `orientation` prop 就能同时服务「抽屉左列（竖）」与「头部 tab（横）」。

---

## 5. 不做的项与理由

### 第 1 条 · 视图 tab（对话 / 轨迹）

轨迹视图是 C 类（需要 `domain/trajectory/*` 那套 27KB 的构建逻辑 + 协议下行，nsh 端没有）。
只剩一个 tab 的 tab 条没有意义。→ 记进 [19](19-unreachable.md)。

### 第 2 条 · 欢迎页的快捷动作胶囊

桌面端欢迎页有一排 `quick-actions`（预设的提问模板，`QUICK_ACTIONS_POOL.json` 60 KB）。

nsh 端已经有「快捷输入芯片」（在输入区上方，`host-quick-input-*`），**功能重复**。
→ 不搬到欢迎页。记进小差异。

### 第 3 条 · 工作目录的下拉箭头（`.workspace-dropdown-toggle`）

需要 `:has()`（两个按钮同时悬停高亮）。nsh 没有 `:has()`。

→ 做成一颗按钮 + 主区面板，见 §3.3。记进小差异。

### 第 4 条 · `.chat-title` 的可编辑铅笔

桌面端工具栏的会话标题旁有改名入口（`.edit`）。nsh 端改名走主区下方的 `RenameBar`。

→ 见 [07 §5 第 3 条](07-window-shell.md)，同一处理。

---

## 6. DoD 七问（已按代码事实填）

| # | 问题 | 答案（代码事实） |
|---|---|---|
| 1 | **圆角** | 侧栏开关 **6**（`IconButton` → `RADIUS_SM`）、图标按钮 **6**、工作目录 / 模型 **5**（`outline` 变体自己的档）、欢迎态胶囊不做 |
| 2 | **字号** | 会话标题 `font('base')`=14/600；图标按钮无文字；目录 / 模型 `font('sm')`=12；欢迎 `h2` `font('4xl')`=22/600、副标题 `font('base')`=14；停止按钮本端没有（停止在输入区，见 [15](15-composer.md)） |
| 3 | **间距** | 工具栏高 **42**、内距 `0 8`（左右各 8）、元素 `gap: 8`；右侧两颗 `outline` 与三颗图标按钮同一个 `gap: 8`（桌面端动作组内部是 6，本端统一 8，见小差异 9）；欢迎态 `gap: 24` + 内部 `gap: 8` + `paddingBottom: 80` |
| 4 | **对齐** | ① 侧栏开关 32×32 的图标居中于工具栏中轴（42 高里上下各 5）；② 标题 `flex: 1` 吃满剩余，单行省略；③ 最右一颗图标按钮右缘距窗口右 = **8**（`paddingHorizontal: 8`），与侧栏的 4（列表内距）+ 8（行内距）构成内容列的边界 |
| 5 | **颜色** | 工具栏底 `background`；图标 `muted-foreground`，面板开着时 `primary` + 底 `accent`（`IconButton active`）；`outline` 按钮默认字 / 图标 / 描边都是 `muted-foreground` / `border`，悬停换 `primary` 描边 + `accent` 底；标题 `foreground` |
| 6 | **状态** | ✅① 悬停：图标按钮与 `outline` 都换底（`accent`）；✅② 激活：面板开着时底 `accent` + 字形主色（`IconButton active`）；✅③ 无会话时「目录」「压缩」**不出现**（`store.current()` 为 `null` 就不渲染，没有置灰态）；✅④ tooltip：悬停 500ms / 键盘聚焦即现 |
| 7 | **动效** | ① 悬停底走框架的 `hoverStyle` 过渡（本端不手写时长）；② 欢迎态 logo **500ms**（`logoInMotion`，减动效时直接落到终点）；③ 视图 tab 不做 |

**额外检查**（代码侧已核，真窗口未做）：

- 窗口宽 **1000**（最小宽）时：标题吃 `flex: 1` 且 `numberOfLines: 1`，按钮都是固定宽 —— 排得下，但**标题会被压得很短**（桌面端也是这个行为，不是回归）；
- 工具栏底边线只有**一条**；
- 图标按钮的 `tooltip` 与 `accessibilityLabel` 是**两句话**：前者给鼠标用户，后者给屏幕阅读器与 `app.press('id:…')` 用例。

---

## 7. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 42 + 32(tab) = 74 高 | 42（单层） | 见 §3.1 方案 A；轨迹是 C 类，单 tab 无意义 |
| 2 | 视图 tab + 滑动下划线 | 无 | 同上 |
| 3 | 五个图标按钮（+ 右上角徽标） | ✅ **已换成图标按钮 + tooltip**（徽标没做：它标的是右侧面板标签数） | 见 §3.2；`Tooltip` 在 `nsh/base` 里（B0 的 U3） |
| 4 | 工作目录「按钮 + 下拉箭头」 | 一颗 `outline` 按钮 → 打开主区面板 | 无 `:has()`；面板形态是既有产品决策 |
| 5 | 弹层式模型切换 / 压缩 / 工作目录 | 主区整屏（五屏切换） | nsh 一期无通用弹层（`08 §8.7`） |
| 6 | 欢迎页快捷动作胶囊 | 无（快捷输入在输入区上方） | 功能重复 |
| 7 | 工具栏图标按钮带右上角数字徽标 | 无 | 徽标标的是「右侧面板标签数」，nsh 无右侧面板 |
| 8 | `.chat-title` 改名铅笔 | 改名条在主区下方 | 见 [07](07-window-shell.md) |
| 9 | 桌面端动作组内部 `gap: 6` | 统一 `gap: 8` | 与工具栏外层的 8 同一档；混合「描边按钮 + 图标按钮」时 6 会比 8 挤（真窗口看再定） |
| 10 | 「设置」保留文字（B3 方案里写的） | 也换成了图标 + tooltip | 桌面端那颗也是图标；而 Tooltip 已经在（U3），换成图标后工具栏宽度省下 ~50pt |
| 11 | 停止按钮 `4 12` / 13pt / 描边 | 工具栏上没有：停在输入区内部（[15](15-composer.md)） | 本端的停止跟着「正在跑」那一行走，不在工具栏 |
