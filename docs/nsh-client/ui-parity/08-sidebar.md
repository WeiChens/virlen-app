# 08 · 侧栏

> **批**：B3（骨架）· **落点**：`nsh/src/screens/host/sidebar.tsx`、`nsh/src/screens/host/index.tsx`（`ResizablePanel`）
>
> 侧栏是「会话在哪」的唯一入口，也是 nsh 端与桌面端**结构差得最多**的一块：
> 桌面端有**三个页签**（会话 / 工作区 / 技能）、**两行式会话行**（图标 + 标题 + 状态 + 时间）、
> **可折叠的分组**（带展开动画）、**拖宽 2px 手柄**、**会话行可拖到别处**。
> nsh 端是一个 `List`：分组头（一行）+ 会话行（一行）。

---

## 1. 桌面端真值

出处：`src/ui/pages/chat/components/sidebar/style.scss`（1567 行）。

### 1.1 整体

```
.chat-sidebar {
  width: var(--width, 260px);          /* 默认 260（nsh 也是 260 ✅） */
  height: 100%;
  background: var(--sidebar-bg, #f7f7f8);   /* 亮 #f9fafb / 暗 #242432 */
  border-right: 1px solid var(--border-color);
  display: flex; flex-direction: column;
  overflow: hidden;
  white-space: nowrap;
  transition: width .25s ease, border-color .25s ease;
  &.no-transition { transition: none !important; }   /* 拖动时关掉 */

  &.collapsed {
    width: 0; min-width: 0; border-right-color: transparent; padding: 0;
    /* 内容 opacity: 0 + pointer-events: none，过渡 0.15s ease 0.05s 延迟 */
  }
}
```

| 项 | 真值 | nsh 端 |
|---|---|---|
| 默认宽 | **260** | 260 ✅（`HOST_SIDEBAR_*`） |
| 可拖范围 | 桌面端：`sidebar` 宽度由拖拽手柄改，范围见 `use-side-resizer` | nsh：180–500 ✅（`08 §8.13`） |
| 底色 | `sidebar-bg`（`#f9fafb` / `#242432`） | `card`（`#fafafa` / `#262635`）⚠️ **暗色偏亮一档** |
| 右边框 | 1px `border-color` | 1px `border` ✅ |
| 收起 | 宽 → 0 + 边框透明 + 内容淡出 | `visible={false}`（无宽度动画） |
| 拖动手柄 | 2px 宽的 `.sidebar-resizer`，悬停变主色 30% 透明 | [§4](#4-%E6%8B%96%E5%AE%BD%E6%89%8B%E6%9F%84) |

### 1.2 顶部：新建按钮

```
.sidebar-header {
  padding: 12px;
  border-bottom: 1px solid var(--border-color);
  .new-chat-btn {
    width: 100%; height: 36px; padding: 0 12px;
    display: flex; align-items: center; justify-content: center; gap: 6px;
    border-radius: 10px;
    background: var(--primary-fill); color: var(--primary-fg);
    font-size: var(--font-size-base);   /* 14 */
    font-weight: 500;
    box-shadow: 0 2px 6px color-mix(in srgb, var(--primary) 28%, transparent);
    transition: background .15s ease, box-shadow .15s ease, transform .12s ease;
    svg { width: 16px; height: 16px; fill: var(--primary-fg); }
    &:hover  { background: color-mix(in srgb, var(--primary-fill) 88%, #000); box-shadow: 0 3px 10px …34%; }
    &:active { background: color-mix(in srgb, var(--primary-fill) 82%, #000); box-shadow: 0 1px 3px …30%; transform: scale(.985); }
    &:focus-visible { outline: 2px solid var(--primary); outline-offset: 2px; }
  }
}
```

| 项 | 真值 | nsh 端（`Button variant="primary" stretch`） |
|---|---|---|
| 高 | 36 | `md` 档 = 36 ✅ |
| 内距 | `0 12` | `14`（`sizeOf().padding`）⚠️ |
| 圆角 | 10 | `RADIUS` = 10 ✅ |
| 字号 / 字重 | 14 / 500 | 14 / 500 ✅ |
| 图标 | `AddSvg` 16px | **无图标**（纯文字）❌ |
| 图标↔文字 | 6 | `SIZE.md.gap = 6` ✅ |
| 底色 | `primary-fill` | `primary` ⚠️（暗色档偏亮，[02 §3 第 7 条](02-tokens.md)） |
| 投影 | `0 2px 6px primary 28%` | **无** ❌ |
| 悬停 | 压暗 12% + 投影变大 | `activeStyle` 透明度 0.82 ❌ 方向不同 |
| 按下 | 压暗 18% + `scale(.985)` | 透明度 + `scale(.96)`（90ms）≈ 近似 |
| 头区外距 | `padding: 12` + 底边 1px | `padding: 10`，**无底边线** ⚠️ |

### 1.3 三页签（桌面端有，nsh 端没有）

```
.sidebar-tabs {
  display: flex; gap: 2px; margin: 8px 10px; padding: 2px;
  border-radius: 9px; background: var(--input-bg);
  .sidebar-tab {
    flex: 1; height: 24px; border-radius: 7px;
    font-size: var(--font-size-sm);            /* 12 */
    transition: background .15s, color .15s, box-shadow .15s;
    &.active { background: var(--bg-primary); color: var(--primary); font-weight: 600;
               box-shadow: 0 1px 3px rgba(0,0,0,.12); }
  }
}
```

三个页签：**会话 / 工作区 / 技能**（`sessions` / `workspace` / `skills`）。
每个高度 24px，轨道高 28px（2 内距 × 2 + 24），圆角 9 / 7，底色 `input`，活动项白底 + 主色字 + 600。

### 1.4 搜索框

```
@at-root .sidebar-search {
  height: 26px; margin: 0 10px 8px; padding: 0 8px; gap: 6px;
  border: 1px solid transparent; border-radius: 7px; background: var(--input-bg);
  transition: border-color .12s, background .12s;
  &:focus-within { border-color: var(--accent-color); background: var(--bg-primary); }
  .sidebar-search-icon { width: 13px; height: 13px; fill: var(--text-secondary); }
  .sidebar-search-input { font-size: var(--font-size-sm); }   /* 12 */
}
```

| 项 | 真值 | nsh 端（`TextField`） |
|---|---|---|
| 高 | 26 | `minHeight: 36` ❌ **高 10** |
| 圆角 | 7 | `RADIUS` = 10 ❌ |
| 底色 | `input` | `input` ✅ |
| 搜索图标 | 13px 前缀 | **无** ❌ |
| 聚焦 | 描边变主色 + 底变白 | 无 ❌ |
| 字号 | 12 | 14 ❌ |

### 1.5 分组头

```
.session-group-header {
  display: flex; align-items: center; gap: 6px;
  padding: 3px 6px; border-radius: 6px;
  height: 32px;                      /* ← 固定 32 */
  transition: background .15s;
  &:hover { background: var(--hover-bg); }

  &.has-active {                     /* 组内有当前会话 */
    background: var(--active-bg);
    &::before {                      /* 左侧 3px 主色竖条 */
      position: absolute; left: 0; top: 50%; transform: translateY(-50%);
      width: 3px; height: 14px; border-radius: 0 2px 2px 0;
      background: var(--accent-color);
    }
  }

  .group-slot {                      /* 图标与折叠箭头共用一格 14×14 */
    display: grid; place-items: center; width: 14px; height: 14px;
    .group-icon  { opacity: 1; transition: opacity .12s ease; }
    .group-toggle{ opacity: 0; }
  }
  &.is-expanded .group-slot { .group-icon { opacity: 0 } .group-toggle { opacity: 1 } }
  &:hover .group-slot        { .group-icon { opacity: 0 } .group-toggle { opacity: 1 } }

  .group-toggle { width: 14; height: 14; fill: var(--text-secondary);
                  transition: transform .2s ease, opacity .12s ease;
                  &.collapsed { transform: rotate(-90deg); } }
  .group-name   { flex: 1; min-width: 0; font-size: var(--font-size-sm);  /* 12 */
                  font-weight: 600; color: var(--text-primary); 省略号 }
  .group-count  { font-size: var(--font-size-xs);  /* 11 */
                  color: var(--text-secondary); background: var(--hover-bg);
                  border-radius: 10px; padding: 1px 7px; min-width: 20px; text-align: center; }
  .group-pin-indicator svg { width: 12; height: 12; fill: var(--accent-color); }
  .new-reply-dot { width: 8; height: 8; border-radius: 50%; background: #f5222d;
                   box-shadow: 0 0 4px rgba(245,34,45,.5); }
  &.archived { .group-name { color: var(--text-secondary) } .group-slot { opacity: .55 } }
}
```

**分组头有两个精妙设计**：

1. **`group-slot` 一格叠两层**：展开态常显箭头，收起态显示类型图标，**悬停一律换箭头**。
   （`display` 切换会硬闪，所以用 `opacity` 过渡 + 同格叠放。）
2. **折叠动画用 `grid-template-rows: 1fr → 0fr`**（`auto` 高度过渡的标准做法），
   同时 `opacity` 0↔1，**0.25s ease**。内层必须 `min-height: 0`。

### 1.6 会话行

```
.session-item {
  display: flex; align-items: center; gap: 8px;
  padding: 4px 8px; border-radius: 8px;
  transition: background .15s;
  margin-bottom: 3px;
  position: relative;
  &:hover { background: var(--hover-bg); }
  svg { width: 18px; height: 18px; color: var(--text-secondary); }

  .session-info { flex: 1; min-width: 0; display: flex; flex-direction: column;
    .session-title { font-size: var(--font-size-sm);   /* 12 */
                     color: var(--text-primary);
                     display: flex; align-items: center; gap: 6px; min-width: 0;
                     省略号 }
    .session-meta  { font-size: var(--font-size-2xs);  /* 10 */
                     color: var(--text-secondary); margin-top: 2px; }
  }
  &.active { background: var(--active-bg);
             .session-info .session-title { color: var(--accent-color); } }
}
```

| 项 | 真值 |
|---|---|
| 行内距 | `4px 8px`，**行距 `margin-bottom: 3px`** |
| 圆角 | 8 |
| 图标 | **18×18**，次要色 |
| 图标↔文字 | 8 |
| 标题 | **12px**（`sm`），主色文字，单行省略 |
| 元信息（时间） | **10px**（`2xs`），次要色，`margin-top: 2px` |
| 选中 | 底 `active-bg`（比悬停深一档）+ 标题变主色 |
| 分组内缩进 | `.session-group .session-item { padding-left: 20px; margin-bottom: 1px }` |

**关键：会话行是「两行」（标题 + 时间），不是一行。** 这也是侧栏看起来「信息密」的原因 ——
一行 12px 标题 + 一行 10px 时间，行高约 `4 + 15 + 2 + 15 + 4 = 40`。

### 1.7 状态标记

| 标记 | 规格 |
|---|---|
| 「在忙」蓝点 | 14×14 的槽，中心 6×6 主色圆点 + 涟漪环，1.5s 无限（`dotPulse` + `ringRipple`） |
| 「等你回答」琥珀点 | 7×7，`#f59e0b`，`box-shadow: 0 0 4px rgba(245,158,11,.55)` |
| 新回复红点 | 8×8，`#f5222d`，`box-shadow: 0 0 4px rgba(245,34,45,.5)` |
| 置顶 | `PinSvg` 12×12，主色 |
| 归档 | 文字标签「归档」，`2xs`，`hover-bg` 底，圆角 4 |
| 状态槽 | **同时只放一枚**：`waiting` 优先于 `working`；槽固定 14px 宽，不推挤标题 |

### 1.8 底部

桌面端的侧栏底部是 `.session-pane` / `.skill-list-panel` 等面板的收尾，以及一条
`.show-all-btn`（「显示全部」）。**没有「连接电脑 / 诊断 / 模型状态」那一排** —— 那些在桌面端的
标题栏竖排菜单和设置里。

---

## 2. NSH 端现状与差距

`nsh/src/screens/host/sidebar.tsx`（394 行）+ `index.tsx` 的 `ResizablePanel`。

| # | 项 | 桌面端 | NSH 端 | 处理 |
|---|---|---|---|---|
| 1 | 默认宽 | 260 | 260 | ✅ |
| 2 | 可拖范围 | 桌面端自己定 | 180–500 | ✅（`08 §8.13`） |
| 3 | 底色 | `sidebar-bg` | `card` | ⚠️ [02 §3 第 3 条](02-tokens.md) 补 token |
| 4 | 顶部新建按钮 | 高 36 / 内距 0 12 / 圆角 10 / 图标 16 / 投影 | 高 36 / 内距 14 / 圆角 10 / **无图标** / **无投影** | 换图标 + 加投影 |
| 5 | 头区 | `padding: 12` + **底边 1px** | `padding: 10`，无底边 | 改 |
| 6 | 三页签 | 会话 / 工作区 / 技能 | **无**（只有会话） | 见 §5 第 1 条 |
| 7 | 搜索框 | 高 26 / 圆角 7 / 图标 13 / 聚焦变白 / 12px | 高 36 / 圆角 10 / 无图标 / 无聚焦态 / 14px | 改（自绘，见 §3.3） |
| 8 | 分组头 | 高 32 / 内距 3 6 / 圆角 6 / 图标与箭头同格 / 计数胶囊 / 组内有选中时左侧 3px 竖条 | 一行文字 + 计数（`paddingHorizontal: 10, paddingTop: 10, paddingBottom: 4`） | **重写** |
| 9 | 分组折叠动画 | `grid-template-rows` 1fr↔0fr + opacity，0.25s | 无（`List` 的行数据变化，直接重排） | 见 §5 第 2 条 |
| 10 | 会话行高 | ≈ 40（两行） | 一行（`SessionRow` 见下） | **重写为两行** |
| 11 | 会话行内距 | `4 8` + `margin-bottom: 3` | 待查 `SessionRow` | 改 |
| 12 | 会话行图标 | 18×18 | **无** | 加（[06](06-icons.md) `chat`） |
| 13 | 会话标题 | 12px | 待查 | 改 |
| 14 | 会话时间 | 10px（`2xs`），第二行 | 待查 | 改 |
| 15 | 选中态 | `active-bg` + 标题主色 | 待查 | 改 |
| 16 | 「在忙」蓝点 | 双动画（呼吸 + 涟漪） | 状态点（静态？待查） | 加动画（[05 §3.3](05-motion.md)） |
| 17 | 归档标记 | 文字标签 | `Badge` | 近似 ✅ |
| 18 | 置顶标记 | `PinSvg` 12 | `Badge` | 换图标 |
| 19 | 拖宽手柄 | 2px 线，悬停主色 30% | 6px 拇指，悬停 40% 不透明（`08 §8.17`） | 见 §4 |
| 20 | 会话行拖拽成组 | 有（`session-badge-drag.ts`） | 无 | **不做**，见 §5 第 3 条 |
| 21 | 底部 | 无「连接/诊断/模型」排 | 有（三行：模型状态 / 归档开关 / 会话操作 / 连接电脑 / 诊断） | 见 §5 第 4 条 |

### 2.1 `SessionRow` 现在长什么样

需要打开 `sidebar.tsx` 的 `SessionRow` 确认（约第 270–394 行）。已知的结构是
「标题 + 时间 + 状态点」一行 —— 与桌面端的两行式不同。

---

## 3. 落地方案

### 3.1 会话行：改成两行

```tsx
// 目标结构（数值全部来自 §1.6）
<View
  testID={`host-session-${session.id}`}
  onPress={...}
  class={isCurrent() ? 'bg-accent-strong' : 'bg-transparent'}   // 选中用 active-bg（新 token）
  hoverStyle={{ backgroundColor: color('accent') }}
  style={{
    flexDirection: 'row', alignItems: 'center', gap: 8,
    paddingHorizontal: 8, paddingVertical: 4,
    borderRadius: RADIUS_MD,        // 8
    marginBottom: 3,
  }}
>
  <Icon name="chat" size={18} color={color('muted-foreground')} />
  <View style={{ flex: 1, minWidth: 0 }}>
    <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6, minWidth: 0 }}>
      <Text
        class={isCurrent() ? 'text-primary' : 'text-foreground'}
        style={{ fontSize: font('sm'), flexShrink: 1, numberOfLines: 1 }}
      >
        {session.title}
      </Text>
      {/* 状态标记（同一时刻只放一枚） */}
      <SessionFlag session={session} />
    </View>
    <Text
      class="text-muted-foreground"
      style={{ fontSize: font('2xs'), marginTop: 2, numberOfLines: 1 }}
    >
      {timeFormat(session.updatedAt)}
    </Text>
  </View>
</View>
```

⚠️ **`flexShrink: 1` 不能省**：`Text` 在 nsh 里的默认行为（是否收缩、如何省略）
需按 `List` 单元格实测。桌面端为此专门写了三行注释
（`min-width: 0` 不能省，否则长标题把置顶标记顶出可视区）。

### 3.2 分组头：改成 32px 的「图标/箭头同格 + 计数胶囊」

```tsx
<View
  onPress={() => toggle(group.bucket)}
  hoverStyle={{ backgroundColor: color('accent') }}
  class={hasActive() ? 'bg-accent-strong' : 'bg-transparent'}
  style={{ flexDirection: 'row', alignItems: 'center', gap: 6,
           paddingHorizontal: 6, height: 32, borderRadius: RADIUS_SM }}
>
  {/* 同格叠两层：展开/悬停显箭头，否则显类型图标（用 opacity 而不是换元素） */}
  <View style={{ width: 14, height: 14, alignItems: 'center', justifyContent: 'center' }}>
    <View style={{ position: 'absolute', opacity: showArrow() ? 0 : 1 }}>
      <Icon name="folder" size={14} />
    </View>
    <View style={{ position: 'absolute', opacity: showArrow() ? 1 : 0,
                   transform: [{ rotate: expanded() ? '0deg' : '-90deg' }] }}>
      <Icon name="chevron-down" size={14} />
    </View>
  </View>
  <Text class="text-foreground" style={{ flex: 1, fontSize: font('sm'), fontWeight: 600, numberOfLines: 1 }}>
    {label}
  </Text>
  <View style={{ backgroundColor: color('accent'), borderRadius: 10, paddingHorizontal: 7, paddingVertical: 1, minWidth: 20, alignItems: 'center' }}>
    <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>{count}</Text>
  </View>
</View>
```

⚠️ **`position: 'absolute'` 叠两层**在 nsh 里可用（`LayoutStyle.position`），
但**父 `View` 必须显式 `position: 'relative'`** 才能作为包含块 —— 见 [01 §3](01-method.md)。

`has-active` 的 3px 左侧竖条：桌面端用 `::before`。nsh 里落成一个真实 `View`：
```tsx
<View style={{ position: 'absolute', left: 0, top: 8, width: 3, height: 14,
               borderTopRightRadius: 2, borderBottomRightRadius: 2,
               backgroundColor: color('primary') }} />
```

### 3.3 搜索框：自绘（不用 `TextField`）

桌面端的搜索框是 26px 高的**胶囊**，`TextField` 是 36px 高的方块。差 10px 在小栏里非常明显。

两种做法：

- **A（推荐）**：给 `TextField` 加一个 `variant="compact"`（高 26、圆角 7、内距 0 8、字号 12）
  + 一个 `leading` 插槽放图标。控件层加变体，符合 `nsh/DESIGN.md` §3 的纪律。
- **B**：页面里自绘一个 `View` + `Input variant="plain"`。**违反「控件层是唯一样式入口」**，不推荐。

聚焦时「底变白 + 描边主色」：`TextField` 的 `Input` 有没有 `focusStyle`？先查 `types.d.ts`。
没有的话用 `onFocus`/`onBlur` 手动切一个 signal，动态换 class —— 但**注意别把 `Input` 放进会重插的绑定里**
（[01 §3.2](01-method.md)）。

### 3.4 新建按钮

```tsx
<Button
  testID="host-new-session"
  label={copy.hostNewSession}
  icon="add"                        // ← 新增（06-icons.md）
  variant="primary"
  size="md"                         // 高 36 ✅
  stretch={true}
  onPress={props.onNewSession}
/>
```

投影：给 `Button` 加一个可选 `elevated?: boolean`，`primary` 变体 + `elevated` 时
`boxShadow: '0 2px 6px …'`。**不要在每个调用处写内联投影**。

---

## 4. 拖宽手柄

| | 桌面端 | NSH 端（`08 §8.13` / `§8.17`） |
|---|---|---|
| 形状 | `.sidebar-resizer`：2px 宽的独立 div，`cursor: col-resize`，`::after` 把命中区扩到 ±3px | `ResizablePanelGroup` 的 1pt 指示线 + `handleThumbClass` 拇指 |
| 静止 | 透明 | 完全透明 ✅ |
| 悬停 | 背景 `accent-color` + `opacity: .3` | 拇指 `bg-muted-foreground ... opacity-0 group-hover:opacity-40` |
| 拖动时 | 无特殊 | 无特殊 |
| 收起时 | `visibility: hidden`（不能拖一个宽度 0 的面板） | 无 |

**差距**：桌面端悬停时整条 2px 线亮起来；nsh 端是「一块 4×32 的圆角拇指」亮起来。
两种视觉效果不同（线 vs 拇指），但**功能一致、可发现性一致**。

→ **建议保留 nsh 的做法**，理由：`renderHandle` 的坑已经踩过两轮
（`08 §8.17`：插槽是内容尺寸且贴顶边，`flex: 1` 与 `position: absolute` 都定不到中心）。
记进小差异。

⚠️ 但可以把**拇指的形状**改得更像桌面端：`w-0.5 h-full opacity-0 group-hover:opacity-30`（一条 2pt 竖线）。
**先试，看着不对再退回圆角拇指**。

---

## 5. 不做的项与理由

### 第 1 条 · 三页签（会话 / 工作区 / 技能）

桌面端侧栏顶部有三个页签，切「会话列表 / 工作区文件树 / 技能列表」。

**NSH 端不做**：

- **工作区文件树**是 C 类（无文件浏览协议 + 无文件图标族）；
- **技能列表**是 C 类（`HostEngine` 里没有技能方法，`nsh/DESIGN.md` §7 偏差 21）；
- 只剩「会话」一个页签 → **一个页签的分段控件没有意义**（它还占 28px 高度）。

→ 记进 [19](19-unreachable.md)。

### 第 2 条 · 分组折叠动画

桌面端用 `grid-template-rows: 1fr → 0fr` 做「auto 高度过渡」。nsh 里：

- `grid` 是支持的（`display: 'grid'`），但 `gridTemplateRows` 的过渡**没有**（nsh 没有 CSS transition）；
- 有 `Collapsible` + `reveal`（`nsh/base`），它是**原生高度弹簧**（`types.d.ts:3089`）！

→ **可以做**：分组内容包一层 `<Collapsible open={…} reveal>`。
⚠️ 但分组内容是一个**列表**（几十行），塞进 `Collapsible` 会破坏 `List` 的虚拟化。

**结论**：分组切换**不加动画**，直接换行数据（`List` 会重排）。
记进小差异，并在 [20](20-roadmap.md) 留一条「若某组会话很多且用户抱怨跳，再考虑」。

### 第 3 条 · 会话行拖拽成组（`.session-badge-drag`）

桌面端能把会话行上的「右侧面板标签徽标」拖到另一个会话，把标签搬过去。

**NSH 端不做**：没有右侧面板标签栏（C 类）。记进小差异。

### 第 4 条 · 底部那四行（模型状态 / 归档 / 会话操作 / 连接 / 诊断）

桌面端侧栏底部没有这些 —— 它们是 nsh 端为了「本机模式能独立运行」加的出口
（模型状态一句话、显示已归档、会话操作菜单、连接电脑、诊断）。

**保留**，但要**统一外观**：

| 项 | 现状 | 建议 |
|---|---|---|
| 模型状态行 | 11px 次要色，`paddingHorizontal: 10, paddingVertical: 8` | 桌面端无对照物；保持，但**加一条顶边 1px**（与桌面端 `.sidebar-header` 的底边同一手法，让底部成组） |
| 「显示已归档（N）」 | `Button size="sm" variant="ghost"` | 桌面端是 `.show-all-btn`：`padding: 5px 10px`、圆角 6、`xs` 字号、悬停 `hover-bg`。→ 用 `Button size="sm" variant="ghost"` 已近似 |
| 会话操作 | `Button size="sm" variant="ghost"` | 同上 |
| 连接电脑 / 诊断 | 两颗 `ghost` | 同上 |

→ 这四行是**nsh 端独有的**，记进「小差异」并说明「桌面端对应功能在标题栏竖排菜单与设置里」。

---

## 6. DoD 七问

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | **圆角** | 新建按钮 10、搜索框 7、分组头 6、会话行 8、计数胶囊 10（或 `height/2`）。逐个报 |
| 2 | **字号** | 新建按钮 14/500、分组名 12/600、计数 11、会话标题 12、会话时间 10、搜索 12。逐个报 |
| 3 | **间距** | 头区 `padding: 12` + 底边 1px；会话行 `4 8` + `margin-bottom: 3`；分组头 `height: 32`、`padding 3 6`；图标↔文字 8（会话行）/ 6（分组头）。逐个报 |
| 4 | **对齐** | ① 会话行图标与两行文字的垂直中轴；② 分组头的箭头轴与组内会话行的图标轴（**桌面端两者都在 `padding-left` 上错开 20px**）；③ 侧栏右缘那条 1px 线 |
| 5 | **颜色** | 侧栏底亮 `#f9fafb` / 暗 `#242432`；选中 `active-bg`；悬停 `accent`；图标次要色；标题主色 / 选中主色。**六个数都要报** |
| 6 | **状态** | ① 悬停（会话行 / 分组头 / 按钮）；② 选中（底 + 标题色）；③ 「在忙」蓝点动（呼吸 + 涟漪）；④ 「等你回答」琥珀点；⑤ 置顶标记；⑥ 归档降调；⑦ 收起态侧栏（内容淡出） |
| 7 | **动效** | ① 悬停底 150ms；② 「在忙」双动画 1.5s 无限；③ 侧栏收起（无宽度动画，记小差异）；④ 分组折叠（**无动画**，记小差异） |

**额外检查**：
- 「待回答」「在忙」两个标记**同时存在时只显示一个**（等回答优先）；
- **长标题**：造一条 60 字标题，确认省略号出现且**标记没被顶出可视区**；
- **10 条会话 + 3 个分组**：确认分组头不跟着滚（桌面端分组头在滚动区内，跟着滚 —— 复核一下）；
- 拖宽到 180 与 500 两端，确认行内文字不挤、标题不溢出。

---

## 7. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 三页签（会话 / 工作区 / 技能） | 只有会话 | 另两个是 C 类；单页签的分段控件没有意义 |
| 2 | `sidebar-bg`（`#f9fafb` / `#242432`） | `card`（`#fafafa` / `#262635`） | 待补 token（[02 §3 第 3 条](02-tokens.md)）；暗色下差一档 |
| 3 | 分组折叠 `grid-template-rows` 动画 0.25s | 无动画 | `Collapsible reveal` 会破坏 `List` 虚拟化 |
| 4 | 拖宽手柄：2px 线悬停亮 30% | 4×32 圆角拇指悬停 40% | `renderHandle` 定位坑（`08 §8.17`）；可尝试改成 2pt 竖线 |
| 5 | 会话行可拖拽搬标签 | 无 | 无右侧面板标签栏（C 类） |
| 6 | 底部无「连接/诊断/模型」排 | 有（nsh 端独有出口） | 本机模式需要独立出口；桌面端对应功能在标题栏竖排菜单与设置 |
| 7 | 分组 `has-active` 左侧 3px 竖条 | 待做 | 见 §3.2 |
| 8 | 搜索框 26px 胶囊 | 36px 方块 | 待加 `TextField variant="compact"` |
| 9 | 分组头「图标/箭头同格」过渡 | 待做 | 见 §3.2；`position: absolute` 叠放可行 |
