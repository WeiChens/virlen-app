# 18 · 浮层族与层级表

> **批**：B5（交互）· **落点**：`nsh/src/ui/{layers,toast,menu,icon-button}.tsx`
>
> **状态**：B5 已落地（2026-12）：层级表（`ui/layers.ts`）+ Toast（`ui/toast.tsx`，并接管了原来的 `notice` 条）
> + ContextMenu 的 8 项细调。Tooltip 在 **B3 就已经有了**（`ui/icon-button.tsx` 的 `tooltipBubble()`，
> 本端 §2 / §3.4 的「无 Tooltip」说法已过期）。`Modal` 控件**没抽**：本端没有「品牌色头栏的弹窗」这个场景
> （唯一的 `Dialog` 是全屏黑底的图片预览），见 §3.2 的新结论。
>
> 桌面端有 **5 类浮层**，并且**用一张显式的 `z-index` 表**管它们之间的关系。
> nsh 端的每一类都有底座可用（`Dialog` / `Sheet` / `ContextMenu` / `Menu`），
> 但**外观几乎全靠自己给**，且**没有全局层级表**。
>
> 这一篇除了外观，还要解决一件更容易出错的事：**「浮层盖住浮层」的顺序**。

---

## 1. 桌面端真值

### 1.1 层级表（★ 先看这个）

| 层 | `z-index` | 是什么 | 出处 |
|---|---|---|---|
| 聊天区内部（侧栏 / 输入区） | 100 ~ 210 | 普通布局 | 各 scss |
| 代码块全屏 | **500** | `.code-block-fullscreen-layer` | `code-block.scss:14` |
| 搜索弹窗 | **900** | `.search-overlay` | `search-dialog.scss:17` |
| 设置 / 右侧面板 | **99 / 100 / 1200** | 遮罩 99、面板 100、用量统计抽屉 1200 | `settings-view.scss` |
| Modal | **1300** | `.modal-overlay` | `Modal/style.scss:20` |
| 右键菜单 | **2000** | `.context-menu`（**必须高于 Modal**） | `ContextMenu/style.scss:14` |
| Toast | **3012** | `.toast-view` | `Toast/style.module.scss:17` |
| Select 下拉 | **9000** | `.custom-select__dropdown` | `Select/style.scss:82` |
| Tooltip | **9999** | `.tooltip-bubble` | `Tooltip/style.scss:7` |
| 窗口标题栏 | 100 | `.window-top-bar` | `WindowLayout.scss:21` |

**三条顺序原则（注释里写明的）**：

1. **右键菜单（2000）必须高于 Modal（1300）** —— 否则「弹窗里的右键菜单」会被遮罩盖住
   （`ContextMenu/style.scss:10` 的原注释：「弹窗里的右键菜单（如「导入知识库」的消息列表）否则整个被遮罩盖住」）。
2. **Tooltip（9999）恒在最上** —— 任何情况下都不该被别的东西盖住。
3. **Select 下拉（9000）只低于 Tooltip** —— 它在 Modal 里也要能弹出来。

### 1.2 Modal

```
.modal-overlay {
  position: fixed; top: 30px; left: 0; right: 0; bottom: 0;   /* ← 顶让出标题栏 */
  background: var(--modal-overlay);       /* 亮 rgba(0,0,0,.5) / 暗 .7 */
  display: flex; align-items: center; justify-content: center;
  z-index: 1300;
  animation: fadeIn .2s ease;

  &.no-mask { background: transparent; pointer-events: none; }

  .modal-content {
    background: var(--bg-primary);
    border-radius: 8px;                   /* ← 8 */
    width: 90%; max-width: 1500px; max-height: 90vh;
    overflow: hidden;
    display: flex; flex-direction: column;
    box-shadow: var(--shadow-md);
    animation: slideUp .3s ease;

    .modal-header {                       /* ← 品牌色头栏！ */
      padding: 8px 12px;
      border-bottom: 1px solid var(--border-color);
      background: var(--accent-color);     /* 主色底 */
      cursor: pointer; user-select: none;
      h3 { font-size: var(--font-size-base); /* 14 */ font-weight: 500;
           color: var(--btn-primary-color); }   /* 品牌底上的前景色 */
      .modal-close { position: static; font-size: var(--font-size-3xl); /* 20 */
                     color: var(--btn-primary-color); border-radius: 4px;
                     &:hover { background: rgba(0,0,0,.05); } }
    }
    .modal-body   { padding: 12px 16px; overflow-y: auto; flex: 1; }
    .modal-footer { padding: 12px 16px; border-top: 1px solid var(--border-color);
                    display: flex; justify-content: flex-end; gap: 12px;
      button { padding: 8px 20px; border-radius: 4px; font-size: var(--font-size-md); }  /* 13 */
      .btn-cancel  { background: var(--bg-primary); border: 1px solid var(--border-color); }
      .btn-confirm { background: var(--accent-color); color: var(--btn-primary-color); }
    }
  }
}
```

| 项 | 真值 |
|---|---|
| 遮罩 | `rgba(0,0,0,.5)` 亮 / `.7` 暗；**从标题栏下方开始** |
| 内容圆角 | **8** |
| 内容宽 | `90%`，`max-width: 1500`，`max-height: 90vh` |
| 阴影 | `--shadow-md` |
| **头栏** | **品牌色底**（`accent-color`）+ 白字 14/500 + ✕（20px） |
| 体 | `padding: 12 16` |
| 脚 | `padding: 12 16` + 顶边 + 按钮 `8 20` / 圆角 4 / 13px |
| 入场 | 遮罩淡入 0.2s + 内容 `translateY(30px) → 0` 0.3s |

⚠️ **「头栏是品牌色」这一条容易漏** —— 桌面端所有 `Modal` 都是品牌色头栏 + 白 ✕。

### 1.3 ContextMenu

```
.context-menu {
  position: fixed; z-index: 2000;
  min-width: 132px; padding: 4px;
  display: flex; flex-direction: column;
  background: var(--bg-primary);
  border: 1px solid var(--border-color);
  border-radius: 6px;                    /* ← 6 */
  box-shadow: var(--shadow-md);
  user-select: none;
  transform-origin: var(--origin-x) var(--origin-y);    /* 从鼠标点长开 */
  animation: context-menu-pop-in .13s cubic-bezier(.16,1,.3,1) both;

  .context-menu-item {
    padding: 5px 10px;
    border-radius: 4px;                  /* ← 4 */
    color: var(--text-primary);
    font-size: var(--font-size-sm);       /* 12 */
    white-space: nowrap;
    &:hover:not(:disabled) { background: var(--hover-bg); }
    &.is-danger:not(:disabled) { color: var(--color-danger); }
    &:disabled { color: var(--text-tertiary); }   /* 置灰不降透明 */
  }
  .context-menu-divider { height: 1px; margin: 4px 6px; background: var(--border-color); }
}
```

| 项 | 真值 | nsh 端 |
|---|---|---|
| 圆角 | **6** | `RADIUS` = 10 ❌ |
| 最小宽 | 132 | 168 ⚠️ |
| 内距 | 4 | 4 ✅ |
| 项内距 | **`5 10`** | `10 7` ⚠️（横向/纵向反了） |
| 项圆角 | **4** | `RADIUS_INNER` = 8 ❌ |
| 项字号 | **12**（`sm`） | 13 ⚠️ |
| 危险项 | `--color-danger`（`#e53e3e`） | `destructive`（`#c0392b`） ⚠️ |
| 禁用项 | **`text-tertiary` 文字色，不降透明度** | `disabled` + 透明度？ |
| 阴影 | `--shadow-md` | **无** ❌ |
| 入场 | 从鼠标点 `scale(.3) → 1` 0.13s 弹出曲线 | 框架自带 ✅ |

⚠️ **「置灰但不做透明度衰减」** 是桌面端特别注明的：「半透明文字在浅底上会跌破对比度」。

### 1.4 Select 下拉

见 [17 §1.5](17-settings.md)。关键：圆角 8、`0 8px 24px`、选中项主色 + 主色薄底、`z-index: 9000`。

### 1.5 Toast

```
.toast-view {
  position: fixed; inset: 0;               /* 全屏覆盖但 pointer-events: none */
  display: flex; align-items: center; justify-content: center;
  z-index: 3012;
  transition: all .3s ease-in-out;
  opacity: 1;
  &.toast-view-hide { opacity: 0; transform: scaleX(0); }

  .box {
    font-size: var(--font-size-base);      /* 14 */
    padding: 8px;
    border-radius: 5px;                    /* ← 5 */
    box-shadow: 0 2px 5px rgba(0,0,0,.119);
    background: var(--theme-color);        /* 白 / 黑 */
    color: var(--text-primary);
    word-break: break-all;
    white-space: pre-wrap;
    max-width: 90vw;
  }
}
```

| 项 | 真值 |
|---|---|
| 位置 | **屏幕正中**（不是右下角！） |
| 内距 | 8 |
| 圆角 | **5** |
| 阴影 | `0 2px 5px rgba(0,0,0,.119)` |
| 底色 | `--theme-color`（白 / 黑） |
| 字号 | 14 |
| 入场 / 出场 | `opacity 1 ↔ 0` + `scaleX(1 ↔ 0)`，**0.3s ease-in-out** |
| 交互 | `pointer-events: none`（不拦点击，除非点 toast 本身） |

⚠️ **位置在正中**是一个不常见的取舍（多数应用放右下角）。**照抄**。

### 1.6 Tooltip

```
.tooltip-bubble {
  position: fixed; z-index: 9999;
  background: var(--tooltip-bg);        /* 亮 #333 / 暗 #45475a */
  color: var(--tooltip-color);          /* 亮 #fff / 暗 #f5f5f7 */
  font-size: var(--font-size-xs);       /* 11 */
  line-height: 1.5;
  padding: 5px 10px;
  border-radius: 6px;
  width: max-content;
  max-width: 24em;                       /* 264px @ 11 */
  white-space: normal;
  pointer-events: none;
  box-shadow: 0 4px 12px rgba(0,0,0,.15);
  animation: tooltipFadeIn .15s ease;
  /* 四个方向的小三角用 ::after + border 画（top/bottom/left/right 各一套） */
}
```

| 项 | 真值 |
|---|---|
| 底 / 字 | `#333` / `#fff`（暗 `#45475a` / `#f5f5f7`） |
| 字号 | **11** / 行高 1.5 |
| 内距 | `5 10` |
| 圆角 | 6 |
| 最大宽 | **24em**（字号变时跟着变） |
| 阴影 | `0 4px 12px rgba(0,0,0,.15)` |
| 箭头 | 5px 的三角 |
| 入场 | 淡入 0.15s |

### 1.7 「确认框」（`MessageBox`）

```
.message-box-content {
  padding-top: 10px;
  .text { font-size: var(--font-size-sm); /* 12 */ white-space: pre-wrap; word-break: break-all; }
  .bottom-view { display: flex; justify-content: flex-end; margin-top: 5px; }
  .cancel, .confirm {
    font-size: var(--font-size-sm);       /* 12 */
    min-height: 26px; padding: 7px 18px; border-radius: 6px;
  }
  .cancel  { background: rgba(205,205,205,.233); color: var(--text-primary); }
  .confirm { background: var(--accent-color); color: var(--primary-fg); }
  .confirm.danger { background: var(--color-danger-fill); }
}
```

---

## 2. NSH 端现状

nsh 端的浮层**全部建立在 `nsh/base` 的底座上**（这是对的），但外观几乎没给：

| 类 | 底座 | 现状 |
|---|---|---|
| Dialog | `nsh/base` `Dialog` | 自己不给外观；⚠️ 默认从窗口左上角排，居中要显式给（`nsh/DESIGN.md` §3） |
| Sheet（抽屉） | `nsh/base` `Sheet` | 由 `ui/drawer.tsx` 封装 ✅ |
| ContextMenu | `nsh/base` `ContextMenu` | 由 `ui/menu.tsx` 封装（**B5 已对齐**：圆角 6 / 最小宽 132 / 项内距 `5 10` / 项圆角 4 / 12pt / 阴影） |
| Toast | 自绘 `ui/toast.tsx`（`ToastHost` 挂在本机模式根上） | **B5 已落地**：屏幕正中、`pointerEvents: 'none'`、1.6s 自散 |
| Tooltip | `nsh/base` `Tooltip` | **B3 已有**（`ui/icon-button.tsx` 的 `tooltipBubble()`：深底白字 / 圆角 6 / 延迟 500ms） |
| Select | **无** | 用 `Button` 一排 / `Menu` |

| # | 项 | 桌面端 | NSH 端 | 处理 |
|---|---|---|---|---|
| 1 | **层级表** | 显式 9 档（100 → 9999） | `ui/layers.ts` 已建（约定；只有 toast 真用它） | ✅ 见 §3.1 |
| 2 | Dialog 遮罩 | `rgba(0,0,0,.5)` / `.7` | `overlay` token 已有（`#00000080` / `#000000b3`） | ✅ |
| 3 | Dialog 顶偏移 | 30（让出标题栏） | 没有该场景（唯一 Dialog 是全屏图片预览） | — |
| 4 | Dialog 内容圆角 | 8 | 同上 | — |
| 5 | Dialog 头栏 | **品牌色** | 无此控件（见 §3.2） | ❌ 不做 |
| 6 | Dialog 内容宽 | `90%` / `max 1500` / `max-h 90vh` | 同上 | — |
| 7–12 | ContextMenu 六项 | 6 / `5 10` / 4 / 12 / 阴影 / 不降透明 | **全部对齐** | ✅ §3.5 |
| 13 | **Toast** | 屏幕正中，圆角 5，0.3s 入场 | **已落地**（缺出场动画） | ✅ §3.3 |
| 14 | **Tooltip** | 4 方向三角，11px，`#333` | B3 已有（无三角箭头） | ✅（小差异） |
| 15 | 确认框 | 12px / 按钮 `7 18` / 圆角 6 | 用 `Dialog` + 按钮 | 近似 |

---

## 3. 落地方案

### 3.1 先建一张层级表（✅ 已落地：`ui/layers.ts`）

nsh 的 `zIndex` 是**局部的**（同一层父容器内比较），没有全局栈。
但这不代表不需要约定 —— **约定的作用是不让它「碰巧能用」**。

落地形态就是下面这段（去掉了没用到的 `usageDrawer`，其余一字不差）；**当前只有 `toast` 真的用了它**
（其余几层由 `nsh/base` 的 `Dialog` / `Sheet` / `ContextMenu` / `Tooltip` 自己管，
本端给不给 zIndex 都改不了它们的相对顺序）。

```ts
// nsh/src/ui/layers.ts

/**
 * 浮层层级（桌面端的 z-index 表，见 docs/nsh-client/ui-parity/18-overlays.md §1.1）。
 *
 * ⚠️ nsh 的 zIndex 只在同一层父容器内比较，不是全局栈。这张表的用途是：
 * ① 同一父容器里的多个浮层有确定的先后；② 换地方挂载时不会「碰巧」盖住别人。
 *
 * 三条顺序原则（与桌面端一致）：
 * - 右键菜单 > Modal（弹窗里的右键菜单不能被遮罩盖住）
 * - Tooltip 恒在最上
 * - Select 下拉只低于 Tooltip
 */
export const LAYER = {
  codeFullscreen: 500,
  searchOverlay: 900,
  drawerBackdrop: 99,
  drawer: 100,
  usageDrawer: 1200,
  modal: 1300,
  /** 右键菜单：必须高于 modal。 */
  contextMenu: 2000,
  toast: 3012,
  selectDropdown: 9000,
  tooltip: 9999,
} as const
```

⚠️ **一项仍未验的层叠实验**：同一个 `Dialog` 里弹一个 `ContextMenu`，menu 会不会被遮罩盖住？
**必须在真窗口做**（无头 runner 没有真实层叠）。本端目前没有「弹窗里开右键菜单」的场景
（唯一的 `Dialog` 是图片预览），所以它挡不住任何已完成的功能。

### 3.2 抽一个 `Modal` 控件（❌ 本轮**不做**，附理由）

**不做理由**：本端没有「品牌色头栏的模态弹窗」这个场景 —— 唯一的 `Dialog` 是图片预览
（全屏黑底 + 图 + 关闭），桌面端的 `Modal` 在 nsh 端没有对应屏幕；
为一个零消费者的控件写封装，只会多一份没人维护的外观代码。
若以后要弹「确认删除库」这类真模态框），再照 §1.2 建（数都在上表里）。

下面是当时的方案（保留供后用）：

```tsx
/**
 * 模态框（桌面端 Modal）：品牌色头栏 + 体 + 脚。
 *
 * ⚠️ `Dialog` 自己不带外观，且**默认从窗口左上角排** —— 居中必须显式给
 * `style={{ height: '100%', alignItems: 'center', justifyContent: 'center' }}`
 * （只写 alignItems / justifyContent 时只有水平方向生效，见 nsh/DESIGN.md §3）。
 */
export interface ModalProps {
  open: boolean
  title: string
  onClose: () => void
  /** 脚部动作（右侧，从右排）。 */
  actions?: Array<{ label: string; variant?: ButtonVariant; onPress: () => void; testID?: string }>
  width?: number
  children?: JSX.Element
}
```

外观（全部来自 §1.2）：

| 部位 | 样式 |
|---|---|
| 遮罩 | `style={{ backdropStyle: { backgroundColor: color('overlay') } }}`（补 token） |
| 居中 | `style={{ height: '100%', alignItems: 'center', justifyContent: 'center' }}` |
| 内容 | `width`（默认 560）/ `borderRadius: RADIUS_MD`(8) / `boxShadow: SHADOW_MD` / `overflow: 'hidden'` |
| 头栏 | `backgroundColor: color('primary')` + `padding: 8 12` + 标题 14/500 白 + ✕ 20 |
| 体 | `padding: 12 16` / `flex: 1` / 可滚 |
| 脚 | `padding: 12 16` / 顶边 1px / `justifyContent: 'flex-end'` / `gap: 12` / 按钮 `8 20` 圆角 4 字号 13 |

⚠️ **顶偏移 30px**：桌面端 `.modal-overlay { top: 30px }` 让出标题栏。
nsh 端如果 `Dialog` 全屏，遮罩会盖住自绘标题栏 → **看起来标题栏被压暗了**。
→ 试一试 `style={{ marginTop: 30, height: '100%' }}` 或用 `Dialog` 的 `popupStyle`。

### 3.3 Toast（✅ 已落地：`ui/toast.tsx`）

nsh 端原来用 `Banner`（主区顶部一条）代替 toast。两者语义不同：

- **Banner** = 需要读的错误 / 提示（不自动消失）；
- **Toast** = 一次性的确认（「已复制」「已放回输入框」），**1.6s 后自己消失**。

**落地形态**（与下面的方案相比只有三处差别，都已验证）：

1. `pointerEvents: 'none'` **必须写在 `style` 里**（它是 `ViewStyle` 字段）：写成外层属性类型不过，
   写成 `pointer-events` 会被静默丢 —— 两种错法都是「整窗忽然点不动」；
2. `ToastHost` 挂在 **`HostScreen` 的根上**（不是 `App` 的根）：本机模式是提示的唯一生产者，
   而挂在 `App` 根上时无头用例的窗根不是 `App`，断言就什么都看不到；
3. `store.notice` 在 `HostScreen` 里由一个 effect 消费一条就清一条（`untracked`），
   再交给 `showToast` —— 否则同一句会被下一次重算再弹一遍。

**入场**：`createMotion` 的 `enter`（`opacity 0→1` + `scale 0→1`，300ms）。
**出场仍不做**（§4 第 2 条）：桌面端的 `scaleX` 出场要一层「延迟卸载」状态机，收益不值。

```tsx
// 一个 window 级的 signal 存当前 toast，配一个绝对定位的居中 View
const toastText = signal<string | null>(null)
let timer: ReturnType<typeof setTimeout> | null = null

export function showToast(text: string, duration = 1600): void {
  toastText.set(text)
  if (timer) clearTimeout(timer)
  timer = setTimeout(() => toastText.set(null), duration)
}

/** 挂在 App 根部（最高层）。 */
export function ToastHost() {
  return (
    <View style={{ position: 'absolute', inset: 0, alignItems: 'center', justifyContent: 'center', zIndex: LAYER.toast }}>
      <If when={toastText()}>
        <View style={{
          padding: 8, borderRadius: 5,
          backgroundColor: color('popover'),
          boxShadow: SHADOW_SM,
          maxWidth: '90%',
        }}>
          <Text style={{ fontSize: font('base') }}>{toastText() ?? ''}</Text>
        </View>
      </If>
    </View>
  )
}
```

⚠️ **`pointerEvents: 'none'` 必须有**（否则全屏那层会拦住所有点击）。
若 nsh 不支持 `pointerEvents` → 改成一个**只包住 toast 本身**的居中容器（不铺满全屏），
用 `position: absolute` + `alignSelf: 'center'`。

⚠️ **入场 / 出场 0.3s `scaleX`**：桌面端是从 `scaleX(0)` 长到 1。
nsh 用 `createMotion` 做一个 `scaleX` 通道的入场（`05` 的工具箱里有）。
出场需要「延迟移除」——**若太复杂就只做入场**（记小差异）。

### 3.4 Tooltip（✅ B3 就已落地，本节标题已过期）

B3 做消息动作条时就已经落了：`ui/icon-button.tsx` 的 `tooltipBubble()`
（底座是 `nsh/base` 的 `Tooltip`：深底白字 / 圆角 6 / `SHADOW_TOOLTIP` / `delay: 500`），
工具栏图标按钮、侧栏开关、消息动作条都在用。

**与桌面端的差距**只有一条：没有**四方向的三角箭头**（桌面端用 `::after` + border 画的）。
小三角的价值在「不遮住触发元」；本端靠偏移（默认在下方）也能读，记小差异。

下面是当时的可行性分析（结论：能做，且确实做成了）：

| 要素 | 可行性 |
|---|---|
| 定位（相对某个 view，四方向） | `nsh/base` 有没有 `Popover` / `Tooltip`？**先查 `types.d.ts`** |
| 悬停触发 + 延迟 | 需要 hover 事件（与 [07 §4 第 3 条](07-window-shell.md) 同一个未确认项） |
| 三角箭头 | 用两个旋转 45° 的小 `View` 拼，或一个 SVG |
| 层级 9999 | `LAYER.tooltip` |

→ **分两步**：

1. **先查底座**：`nsh/base` 有 `Popover`（`types.d.ts:1556` 的 `onPressOutside` / `anchor` 暗示有）。
   有 → 包一层 `ui/tooltip.tsx`，用 `anchor` + 定位。
2. 没有 → 用 `Popover` 手动定位，或者**不做**（记 [20](20-roadmap.md)）。

⚠️ **如果没有 hover 事件，tooltip 就做不了**（只能 `onPress` 触发，那不是 tooltip）。
→ **这是「有 tooltip 才能换图标」这条链的关键前置**。先验它。

### 3.5 ContextMenu 的细调（✅ 已全部落地）

| 项 | 落地值 |
|---|---|
| 外框圆角 | `RADIUS_SM` = 6 |
| 外框最小宽 | **132** |
| 项内距 | `paddingHorizontal: 10, paddingVertical: 5` |
| 项圆角 | `RADIUS_XS` = 4 |
| 项字号 | `font('sm')` = 12 |
| 危险色 | `danger`（文字色）+ 悬停底 `danger-soft` |
| 阴影 | `shadowMd()` |
| 禁用项 | 文字色 `muted-foreground-weak`，**不降 opacity** |

> 这 8 行就是「右键菜单看起来是不是同一个应用」的全部。

### 3.6 Dialog 的「内容宽 / 圆角 / 阴影」

无消费者（§3.2 一样的理由）：唯一的 `Dialog` 是图片预览，遮罩已经用 `overlay` token，
宽 / 圆角 / 阴影由它自己的形状定（全屏黑底）。

---

## 4. 不做的项与理由

### 第 1 条 · `backdrop-filter` 类的浮层效果

桌面端 `.msg-anchor-list` / `.msg-jump-btn` / 输入区工作中指示器都用了 `backdrop-filter: blur(4~6px)`。

nsh 支持 `backdropFilter`（`types.d.ts:359`），**能做**。
但 Windows 上它的实现与 WebView2 的 `blur()` 观感差别要**真窗口验证**（可能更糊或更清）。

→ 逐处试，不对就去掉（用半透明底色代替）。记小差异。

### 第 2 条 · Toast 的出场动画（`scaleX(0)`）

需要「延迟移除」。`createMotion` 只有 `enter`（`MotionOptions` 没有 exit 通道）→ **只做入场**。
要做就得再加一层「先播出场、播完再卸载」的状态机，而它自己要再持一个 signal —— 收益不值。

### 第 3 条 · 命令面板（`Command`）

桌面端有 `Command`（命令面板）。nsh 端没有对应功能（无快捷键面板）。C 类。

---

## 5. DoD 七问

| # | 问题 | 代码事实 |
|---|---|---|
| 1 | **圆角** | menu 6 / menu 项 4 / toast 5 / tooltip 6；Modal 不存（无此控件） |
| 2 | **字号** | menu 项 12；toast 14；tooltip 11；确认框（无） |
| 3 | **间距** | menu 外 4 / 项 `5 10`；toast 8；tooltip `5 10` |
| 4 | **对齐** | toast **屏幕正中**（全屏层 `alignItems/justifyContent: center`）；tooltip 贴触发器（底座给）；menu 从鼠标点长开（底座给） |
| 5 | **颜色** | menu 底 `popover`；toast 底 `popover` + `SHADOW_SM`；tooltip 深底白字；遮罩 `overlay`（图片预览用） |
| 6 | **状态** | ① menu 项悬停 `accent`；② 禁用项文字三级色、不降透明；③ 危险项 `text-danger` + `danger-soft` 悬停底；④ Esc / 点外关（底座）；⑤ 焦点困在 Dialog 内（底座） |
| 7 | **动效** | menu 从点 `scale(.3)` → 1（底座）；toast 入场 300ms（`opacity`+`scale`）；tooltip 淡入（底座） |

**额外检查（本篇特有，逐条做实验）**：
1. **「弹窗里的右键菜单」能弹出来吗？** ⚠️ **未验**（无真窗口 / 无该场景）
2. **Modal 里的 Select 下拉能盖住 Modal 吗？** ⚠️ 不适用（本端无 Modal）
3. **Modal 遮罩是否盖住了自绘标题栏**？ ⚠️ 不适用
4. **toast 出现时能否点击下面的东西**：✅ `pointerEvents: 'none'`（用例只钉了「它会自己消失」，点穿未验）
5. **两个浮层叠加**（抽屉里开 Modal）：⚠️ 未验（本端无此组合）
6. **深浅两档**：⚠️ 未拍（开发沙箱无显示后端）

---

## 6. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 全局 `z-index` 表 | 局部 `zIndex` + `ui/layers.ts` 的约定 | nsh 没有跨父容器的全局栈 |
| 2 | Toast 屏幕正中 + `scaleX` 出入场 | 屏幕正中 + `scale` 入场，**无出场** | `createMotion` 只有 `enter` |
| 3 | Tooltip 4 方向三角箭头 | 无三角（深底白字 + 偏移） | 三角要靠两个旋转 45° 的 `View` 或 SVG；偏移已足够读 |
| 4 | `backdrop-filter: blur()` 的毛玻璃 | 支持，但 Windows 上的观感待验 | 实现不同（本轮未在真窗口看） |
| 5 | Modal 头栏品牌色 | **没有 Modal 控件** | 本端无此屏幕（§3.2） |
| 6 | 命令面板 `Command` | 无 | C 类（无命令面板功能） |
| 7 | `.no-mask` 无遮罩模态 | 无 | 无该场景需求 |
| 8 | toast 变宽时从中心向两侧展开（`scaleX`） | 等比 `scale` | `keyframes` 的 `scaleX` 键未验；等比缩放在 2~10 个字上视觉等价 |
