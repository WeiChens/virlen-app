# 08 · 侧栏

> **批**：B3（骨架）· **落点**：`nsh/src/screens/host/sidebar.tsx`、`nsh/src/screens/host/index.tsx`（`ResizablePanel`）
>
> 侧栏是「会话在哪」的唯一入口，也是 nsh 端与桌面端**结构差得最多**的一块：
> 桌面端有**三个页签**（会话 / 工作区 / 技能）、**两行式会话行**（图标 + 标题 + 状态 + 时间）、
> **可折叠的分组**（带展开动画）、**拖宽 2px 手柄**、**会话行可拖到别处**。
> nsh 端是一个 `List`：分组头（一行）+ 会话行（一行）。
>
> **B3 已落地（2026-12）**：两行式会话行（图标 18 / 标题 12 / 时间 10）、32 高分组头
> （计数胶囊 + 组内选中竖条 + 可折叠）、26 高胶囊搜索框（前置放大镜 + 聚焦变白）、
> 头区 `padding: 12` + 底边、新建按钮带图标与投影、`sidebar` 底色角色、
> 「在忙」双动画状态点。落地结果逐项在 §2.1，四处偏差在 §3.5。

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

## 2. B3 之前的现状与差距（快照）

> 下表是**动工前**的摸底快照，保留是为了「改了什么」有据可查。
> **落地结果看 §2.1**，不要再拿这张表当现状。

`nsh/src/screens/host/sidebar.tsx`（当时 394 行）+ `index.tsx` 的 `ResizablePanel`。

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
| 11 | 会话行内距 | `4 8` + `margin-bottom: 3` | `paddingVertical 4` / 水平 8 / `marginBottom 3` ✅ | ✅ |
| 12 | 会话行图标 | 18×18 | **无** | 加（[06](06-icons.md) `chat`） |
| 13 | 会话标题 | 12px | `font('sm')`（12） ✅ | ✅ |
| 14 | 会话时间 | 10px（`2xs`），第二行 | `font('2xs')`（10）+ `marginTop 2` ✅ | ✅ |
| 15 | 选中态 | `active-bg` + 标题主色 | 行底 `bg-accent-strong`（= `active-bg`）+ 标题 `text-primary` ✅ | ✅ |
| 16 | 「在忙」蓝点 | 双动画（呼吸 + 涟漪） | 已做双动画（`DOT_PULSE_*` + `RIPPLE_*`，1500ms 无限；减动效时静止） | ✅（[05 §3.3](05-motion.md)） |
| 17 | 归档标记 | 文字标签 | `Badge` | 近似 ✅ |
| 18 | 置顶标记 | `PinSvg` 12 | `Badge` | 换图标 |
| 19 | 拖宽手柄 | 2px 线，悬停主色 30% | 6px 拇指，悬停 40% 不透明（`08 §8.17`） | 见 §4 |
| 20 | 会话行拖拽成组 | 有（`session-badge-drag.ts`） | 无 | **不做**，见 §5 第 3 条 |
| 21 | 底部 | 无「连接/诊断/模型」排 | 有（三行：模型状态 / 归档开关 / 会话操作 / 连接电脑 / 诊断） | 见 §5 第 4 条 |

### 2.1 B3 落地结果（逐项）

| # | 项 | 结果 |
|---|---|---|
| 1 | 默认宽 260 | ✅ 未动 |
| 2 | 可拖范围 180–500 | ✅ 未动 |
| 3 | 底色 `sidebar-bg` | ✅ 新角色 `sidebar`（亮 `#f9fafb` / 暗 `#242432`）+ `class="bg-sidebar"` |
| 4 | 新建按钮 | ✅ `icon="add"` + `elevated`（`0 2px 6px primary 28%`）+ `radius={10}`；内距沿用 `md` 档 14（桌面端 `0 12`，记小差异） |
| 5 | 头区 | ✅ `padding: 12` + 底边 1px |
| 6 | 三页签 | ❌ 不做（§5 第 1 条） |
| 7 | 搜索框 | ✅ `TextField variant="compact"`：高 26 / 圆角 7 / 内距 `0 8` / 字号 12 / 前置放大镜 13；聚焦底变白 + 描边主色走 `focusWithinStyle`（**原生状态样式，不经 JS**，所以打字不会重插原生 `Input`） |
| 8 | 分组头 | ✅ 高 32 / 内距 `3 6` / 圆角 6 / 计数胶囊（11pt、底 `accent`、圆角 10、内距 `1 7`、最小宽 20）/ 组内有当前会话时左侧 3×14 主色竖条 + `accent-strong` 底；**箭头恒显**（不叠图标，见 §3.5 偏差 1） |
| 9 | 折叠动画 | ❌ 无动画；但**折叠本身做了**（`collapsed` 信号 + 行数据重排，桌面端 B3 之前本端根本没有折叠） |
| 10 | 会话行高 ≈ 40 | ✅ 两行式（`4 + 15 + 2 + 15 + 4`） |
| 11 | 会话行内距 | ✅ `paddingVertical: 4` / 右 8 / **组内左 20**（桌面端 `.session-group .session-item { padding-left: 20px }`）+ `margin-bottom: 3`；列表内容内距改 `px-1 py-2`（桌面端 `.session-list { padding: 8px 4px }`） |
| 12 | 会话行图标 | ✅ `chat` 18、次要色 |
| 13 | 会话标题 | ✅ `font('sm')`、单行省略、`minWidth: 0` + `flexShrink: 1` |
| 14 | 会话时间 | ✅ `font('2xs')` + `marginTop: 2`（有工作目录时后接 ` · 路径`） |
| 15 | 选中态 | ✅ `bg-accent-strong` + 标题 `text-primary` |
| 16 | 「在忙」蓝点 | ✅ 6pt 呼吸 + 14pt 涟漪双 `keyframes`（1500ms 无限）；`reduceMotion()` 时不动但静态圆点仍在 |
| 17 | 归档标记 | ✅ `Badge`（文字标签） |
| 18 | 置顶标记 | ✅ `pin` 12 主色（B3 从「6pt 圆点」改） |
| 19 | 拖宽手柄 | ⚠️ 保留 4×32 圆角拇指（§4 的结论） |
| 20 | 会话行拖拽成组 | ❌ 不做（无右侧面板标签栏） |
| 21 | 底部那四行 | ✅ 保留（本端独有出口）+ 顶边 1px（与头区同一手法） |

顺带补上的三件（原表没有）：

- **分组可折叠**（`host-group-*` 可点，箭头 200ms 转 90°）+ 一条无头用例钉住「收起后组内行从树上消失」；
- 「等你回答」的**无障碍名**（`hostWaitingAnswer`，问的是「这一条在等用户」）：空槽位不念，避免屏幕阅读器把每条会话都读成「工作中」；
- 状态槽**固定 14 宽**：出现 / 消失不推挤标题（桌面端同口径）。

---

## 3. 落地方案（**B3 已落地**）

> 下面是当时的**目标形态**；落地后的四处偏差集中在 §3.5。

### 3.1 会话行：改成两行 ✅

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

### 3.2 分组头：改成 32px 的「图标/箭头同格 + 计数胶囊」（已落地；箭头一项见 §3.5 偏差 1）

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

### 3.3 搜索框：`TextField variant="compact"`（✅ 走了方案 A）

桌面端的搜索框是 26px 高的**胶囊**，`TextField` 是 36px 高的方块。差 10px 在小栏里非常明显。

**B3 已按方案 A 落地**：`TextField` 新增 `compact` 档（外层胶囊 + `leading` 插槽 + `focusWithinStyle`），
页面只传 `variant` / `leading` / `value`。下面是当时的两种做法，留作取舍记录。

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

**已落地**：`Button` 新增 `elevated` + `radius` 两个口子，侧栏顶部那颗传 `icon="add"` /
`radius={10}` / `elevated={true}`。

### 3.5 B3 落地偏差（四处）

1. **分组头只留箭头，没有「图标 ↔ 箭头同格叠两层」**：桌面端靠「悬停换箭头」提示可折叠，
   那需要逐行的 hover 信号；而 `List` 会回收单元格、**行里不许建 signal**（建了也会跟着回收跑到别行）。
   → 箭头常显（展开朝下 / 折叠朝右，`transform` 200ms 过渡），它同时是那行的点击目标。
2. **会话行行距统一 3**：桌面端组内是 `margin-bottom: 1px`（组间距由 `.session-group` 管），
   本端分组头与会话行共用一个 `List`，行距只能写在行上 —— 统一 3、分组头另加 2。
3. **新建按钮内距 14**（桌面端 `0 12`）：`Button` 的 `md` 档内距是 14，图标 + 文字的 `gap: 6` 已对上；
   为 2pt 再开一个内距覆盖不值得（`radius` 已单独覆盖，因为 10 与 8 看得出来）。
4. **搜索框的聚焦态用 `focusWithinStyle`**，不是 JS 切 class：受控切 class 会让外层绑定依赖输入信号，
   打字时整块重插原生 `Input`（`DESIGN.md` §3 的红线）。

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

**B3 结论：没改。** 三条理由：① 它是手感、不是骨架；② 2pt 拇指与框架画的 1pt 指示线会叠成 3pt 灰带，
反而更脏（且拇指的垂直居中仍由框架算，不靠 `handleThumbClass` 能定）；
③ 这条带子要连手势一起验，而本轮只在无头 / 开发宿主里跑过。留到真窗口验收时按本节的写法试。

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

**B3 已按此落地，且折叠本身补上了**：`collapsed` 是这一栏自己的 signal（不进 store），
折叠只改行数据；无头用例「侧栏：分组头可折叠」钉住「收起后组内行从树上消失，再点回来」。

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

## 6. DoD 七问（已按代码事实填）

| # | 问题 | 答案（代码事实） |
|---|---|---|
| 1 | **圆角** | 新建按钮 **10**（`radius={10}`）、搜索框 **7**（`COMPACT_RADIUS`）、分组头 **6**（`RADIUS_SM`）、会话行 **8**（`RADIUS_MD`）、计数胶囊 **10**（不按 `height/2` 算，跟桌面端） |
| 2 | **字号** | 新建按钮 `font('base')`=14/500、分组名 `font('sm')`=12/600、计数 `font('xs')`=11、会话标题 `font('sm')`=12、会话时间 `font('2xs')`=10、搜索 12、模型状态行 `font('xs')`=11 |
| 3 | **间距** | 头区 `padding: 12` + 底边 1px；列表内容 `px-1 py-2`（左右 4 / 上下 8，同桌面端 `.session-list: 8px 4px`）；分组头 `height: 32` / 内距 `3 6` / `margin-bottom: 2`；会话行 `paddingVertical: 4` / 左 **20**（组内缩进）/ 右 8 / `margin-bottom: 3`；图标↔文字 8（会话行）/ 6（分组头）；底部 `padding: 10 8` + 顶边 1px |
| 4 | **对齐** | ① 会话行内 `alignItems: center`：图标与两行文字共用一条中轴；② 组内会话行左 20 = 分组头的箭头槽（`6 + 14`）右侧，与桌面端 `.session-group .session-item { padding-left: 20px }` 同值；③ 侧栏右缘 1px `border` 常驻（收起时整栏不渲染，不需要「边框透明」那一档） |
| 5 | **颜色** | 底 `sidebar`（亮 `#f9fafb` / 暗 `#242432`）；选中 `accent-strong`；悬停 `accent`；图标 / 时间 `muted-foreground`；标题 `foreground`、选中 `primary`；计数胶囊底 `accent`；置顶 `primary`；在忙 `primary`；等你回答 `warning`；归档 `Badge`（neutral） |
| 6 | **状态** | ✅① 悬停：会话行 / 分组头 `accent`、按钮 `activeStyle` 0.82；✅② 选中：底 `accent-strong` + 标题 `primary`；✅③ 在忙：呼吸（容度 1↔0.6）+ 涟漪（0.8↔1.35、0.6↔0）双 `keyframes`；✅④ 等你回答：7pt `warning` + `0 0 4px` 微光；✅⑤ 置顶 `pin` 12；✅⑥ 归档 `Badge`（不降调，桌面端是降调，见小差异 8）；✅⑦ 收起 = 面板 `visible={false}`（**无过渡**，与桌面端宽度动画不同，见小差异 5） |
| 7 | **动效** | ① 悬停底 **150ms**：走 `hoverStyle`，由框架给过渡（本端不手写时长）；② 在忙双动画 **1500ms 无限**（`DOT_PULSE_MS` / `RIPPLE_MS`，减动效时不动但静态圆点仍在）；③ 侧栏收起无动画（面板显隐）；④ 折叠无高度动画，但**箭头旋转 200ms**（`transitionProperty: 'transform'`） |

**额外检查**（代码侧已核，真窗口未做）：

- ✅ 「等你回答」与「在忙」同时存在时**只画一个**（`!waiting && working` 两个分支互斥）；
- ✅ 长标题：标题 `flexShrink: 1` + 父层 `minWidth: 0`，标记不会被顶出；无头用例未造 60 字标题；
- ⚠️ 分组头**跟着滚**（在 `List` 里）：桌面端也是（`.session-list` 里的普通元素），两边一致；
- ⚠️ 拖宽到 180 / 500 两端要看真窗口（无头用例只验到「点一行 → 标题与消息区都换」）。

---

## 7. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 三页签（会话 / 工作区 / 技能） | 只有会话 | 另两个是 C 类；单页签的分段控件没有意义 |
| 2 | `sidebar-bg`（`#f9fafb` / `#242432`） | ✅ B3 已补 `sidebar` 角色，同值 | — |
| 3 | 分组折叠 `grid-template-rows` 动画 0.25s | 无高度动画（箭头旋转 200ms 有） | `Collapsible reveal` 会把整组塞进一个高度盒子，`List` 虚拟化就没了（§5 第 2 条） |
| 4 | 拖宽手柄：2px 线悬停亮 30% | 4×32 圆角拇指悬停 40% | `renderHandle` 定位坑（`08 §8.17`）；改 2pt 竖线的代价与风险见 §4 结论 |
| 5 | 侧栏收起：宽 → 0 + 内容淡出 0.15s | 面板 `visible={false}`（瞬切） | 收起是**布局层**的事（`ResizablePanel`），本端没有「宽度动画」这条路；好处是收起后不占位 |
| 6 | 会话行可拖拽搬标签 | 无 | 无右侧面板标签栏（C 类） |
| 7 | 底部无「连接/诊断/模型」排 | 有（nsh 端独有出口） | 本机模式需要独立出口；桌面端对应功能在标题栏竖排菜单与设置 |
| 8 | 组内会话行 `margin-bottom: 1px` | 3（与组外一致） | 分组头与会话行共用一个 `List`，行距只能写在行上（§3.5 偏差 2） |
| 9 | 分组头：图标 ↔ 箭头同格叠两层（悬停换） | 箭头常显（展开 ↓ / 折叠 →） | 逐行 hover 需要行内 signal，而 `List` 会回收单元格（§3.5 偏差 1） |
| 10 | 归档会话：文字标签 + 标题降调 + 图标 55% | `Badge` 标签（不降调） | 降调需要另造一层文字色，收益小；标签已经能把「归档」说清 |
| 11 | 新建按钮内距 `0 12` | 14（`md` 档） | §3.5 偏差 3 |
