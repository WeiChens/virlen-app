# 07 · 窗口壳：标题栏与内容区

> **批**：B2 · **落点**：`nsh/src/ui/title-bar.tsx`、`nsh/nsh.json`、`nsh/src/screens/host/index.tsx`（内容区外层）
>
> 用户打开应用**第一眼看到的就是标题栏**。它现在是 nsh 端偏差最集中的一处：
> 字号小 2px、字重重一档、logo 小 4px、按钮 34×30 vs 30×30、悬停效果不同、
> 而且**桌面端标题栏右侧还有一颗手机控制按钮**，nsh 端没有。
>
> 好消息：底色、高度、拖动、系统按钮行为这四件**已经对了**（`08 §8.26` 验过装好的包）。

---

## 1. 桌面端真值

出处：`src/ui/layout/WindowLayout/WindowLayout.scss:1-130` + `theme.scss` 的布局尺寸段。

### 1.1 整体

```
.WindowLayout {
  width: 100%; height: 100vh;
  background: var(--window-bg);        /* 亮 #f0efef / 暗 #11111b —— 注意不是页面底！ */
  color: var(--window-color);          /* 亮 #222 / 暗 #cdd6f4 */
  display: flex; flex-direction: column;
  font-family: AlimamaAgileVF-Thin, 'Noto Color Emoji';
}
```

### 1.2 标题栏

```
.window-top-bar {
  height: var(--window-top-bar-height, 30px);   /* 30 */
  display: flex; align-items: center; justify-content: space-between;
  padding-left: 5px;                            /* ← 左内距只有 5 */
  background: var(--window-bar-color);          /* = --primary-bar */
  user-select: none;
  position: relative; z-index: 100;
  transition: 0.2s;
  &:hover { filter: brightness(1.1); }          /* ← 整条悬停变亮 */
}
```

| 元素 | 真值 | 出处 |
|---|---|---|
| 标题栏高 | **30** | `theme.scss` `--window-top-bar-height: 30px` |
| 左内距 | **5** | `WindowLayout.scss:19` |
| 底色 | `--primary-bar`（亮 = brand `#4f46e5`；暗 = `mix(primary,#000,45%)`） | `theme.scss` |
| 悬停 | 整条 `brightness(1.1)` | `WindowLayout.scss:24` |
| 前景 | `--window-topbar-color` = `--primary-bar-fg` | `theme.scss` |

### 1.3 标题区（logo + 应用名）

```
.title {
  font-size: var(--font-size-base);   /* 14 */
  display: flex; gap: 3px; align-items: center;
  color: var(--window-topbar-color, aliceblue);
  .logo { width: 20px; height: 20px; }
  .edit { font-size: var(--font-size-2xl); margin: 0 10px; transform: translateY(5px); }
}
```

| 元素 | 真值 |
|---|---|
| 应用名字号 | **14**（`--font-size-base`），**字重继承 `:root` 的 400** |
| 应用名颜色 | `--primary-bar-fg` |
| logo | **20 × 20** |
| logo 与文字间距 | **3** |
| `.edit`（改名铅笔） | 18px，左右 margin 10，下移 5px |

### 1.4 右侧窗口按钮

```
.window-controls {
  .control {
    width: 30px; height: 30px;         /* ← 30×30，不是 34×30 */
    display: flex; transition: 0.3s;
    svg { margin: auto; width: 16px; height: 16px; fill: var(--primary-bar-fg); }
    &:hover { background: var(--primary-hover); filter: brightness(0.7); }
    &.close:hover { background: var(--color-error, #e81123); }
  }
  .minimize:hover svg { transform: rotate(180deg); }   /* ← 悬停时图标转 180° */
  .close:hover svg    { transform: rotate(90deg); }    /* ← 悬停时 ✕ 转 90° */
}
```

| 元素 | 真值 | 注意 |
|---|---|---|
| 按钮尺寸 | **30 × 30** | nsh 现在是 34 × 30 |
| 图标 | **16 × 16** | nsh 现在是 10（最小/最大化）/ 10（关闭） |
| 悬停底（最小/最大） | `--primary-hover` + `brightness(0.7)` | nsh 现在用 `bar-hover` = `#ffffff26` |
| 悬停底（关闭） | `#e81123`（`--color-error`） | nsh 用的是 `bar-close-hover = #e81123` ✅ 值对 |
| **最小化悬停** | 图标 `rotate(180deg)`，0.3s | nsh 无 |
| **关闭悬停** | 图标 `rotate(90deg)`，0.3s | nsh 无 |
| 手机控制按钮 | 一颗 `.phone`（`PhoneSvg`）+ 三态状态点（等待琥珀呼吸 / 已连绿 / 出错红） | nsh 无（本端没有「被手机控制」的功能） |

### 1.5 内容区

```
.window-content {
  flex: 1; overflow: hidden;
  border: 1px solid var(--border-color-light, rgba(108,108,108,.134));
  border-top: none;                              /* ← 顶边不画（贴着标题栏） */
  display: flex; flex-direction: row;
  .window-content-value { flex: 1; overflow: hidden; }
}
```

⚠️ **内容区外面还有一圈 1px 的浅描边**（左/右/下三边，顶边不画），
颜色是 `--border-color-light`（亮 `rgba(108,108,108,.134)` / 暗 `rgba(255,255,255,.08)`）。
`--window-bg`（亮 `#f0efef`）就是这圈描边外侧露出来的「窗口边框」色。

**这是 Windows 原生感的一部分**：应用内容四周有一道极淡的框，不是纯白到底。

### 1.6 左侧竖排菜单（桌面端有，nsh 端没有）

```
.window-content > .menu {
  width: 100px; height: 100%; overflow-y: auto;
  background: var(--window-menu-bg);             /* 亮 #323131 / 暗 #181825 */
  .menu-inner { margin: 7px; padding: 5px; background: var(--window-menu-inner-bg); border-radius: 7px;
    .menu-item { padding: 10px 0; flex-direction: column; align-items: center; gap: 4px; border-radius: 7px;
      box-shadow: 1px 1px 2px 1px rgba(0,0,0,.2);
      &:hover { background: var(--window-menu-item-hover); }
      &.active { background: var(--bg-primary); }
      svg { width: 24px; height: 24px; }
      .menu-item-title { font-size: var(--font-size-lg); }   /* 15 */
    }
  }
}
```

**这是桌面端在「聊天」之外还有其他主视图（设置 / 关于 / 测试页）时的左侧 100px 竖排导航。**
nsh 端的导航在侧栏与工具栏里，**没有这一列** → 见 §5 第 2 条。

---

## 2. NSH 端现状与差距

`nsh/src/ui/title-bar.tsx`（127 行）：

```tsx
export const TITLE_BAR_HEIGHT = 30                 // ✅ 对
<View testID="title-bar" class="bg-primary"          // ⚠️ 应为 bg-primary-bar
      desktop={{ windowDrag: true }}
      style={{ height: TITLE_BAR_HEIGHT, flexDirection: 'row', alignItems: 'center',
               paddingLeft: 8 }}>                    // ⚠️ 桌面端是 5
  <View style={{ flex: 1, flexDirection: 'row', alignItems: 'center', gap: 6 }}>  // ⚠️ 桌面端 gap 3
    <Logo size={16} />                                // ⚠️ 桌面端 20
    <Text class="text-primary-foreground"
          style={{ fontSize: 12, fontWeight: 600, numberOfLines: 1 }}>  // ⚠️ 桌面端 14 / 400
```

```tsx
function WindowButton(...) {
  <View style={{ width: 34, height: TITLE_BAR_HEIGHT, ... }}   // ⚠️ 桌面端 30×30
        hoverStyle={{ backgroundColor: color(props.danger ? 'bar-close-hover' : 'bar-hover') }}>
                                                               // ⚠️ 桌面端最小/最大是 primary-hover + brightness(.7)
    {props.glyph}                                              // ⚠️ 图标 10，桌面端 16
```

| # | 项 | 桌面端 | NSH 端 | 处理 |
|---|---|---|---|---|
| 1 | 高度 | 30 | 30 | ✅ |
| 2 | 底色 | `--primary-bar` | `primary` | ⚠️ **暗色档偏亮**（[02 §3 第 7 条](02-tokens.md)） |
| 3 | 左内距 | 5 | 8 | 改 5 |
| 4 | logo | 20 | 16 | 改 20 |
| 5 | logo↔文字间距 | 3 | 6 | 改 3 |
| 6 | 应用名 | 14 / 400 | 12 / 600 | 改 14 / 400 |
| 7 | 窗口按钮尺寸 | 30 × 30 | 34 × 30 | 改 30 × 30 |
| 8 | 窗口按钮图标 | 16 | 10 | 改 16 |
| 9 | 最小/最大悬停底 | `primary-hover` + `brightness(.7)` | `bar-hover` (`#ffffff26`) | 见 §4 第 3 条 |
| 10 | 关闭悬停底 | `#e81123` | `#e81123` | ✅ |
| 11 | 悬停图标旋转 | 有（180° / 90°，0.3s） | 无 | 见 §4 第 4 条 |
| 12 | 整条悬停变亮 | `brightness(1.1)` | 无 | 见 §4 第 5 条 |
| 13 | 内容区 1px 外框 | 有（`--border-color-light`，三边） | 无 | 补 |
| 14 | 窗口底 `--window-bg` | 亮 `#f0efef` / 暗 `#11111b` | 无（直接 `background`） | 补 |
| 15 | 左侧 100px 竖排菜单 | 有 | 无 | **不做**，见 §5 第 2 条 |
| 16 | 手机控制按钮 + 状态点 | 有 | 无 | **不做**，见 §5 第 3 条 |
| 17 | 标题栏改名铅笔 | 有（`.edit`） | 无（改名在条下面） | 见 §5 第 4 条 |

---

## 3. 落地方案

### 3.1 逐条改（`title-bar.tsx`）

```tsx
// 目标形态（不要求逐字照抄，但每个数值都要对得上）

<View
  testID={props.testID ?? 'title-bar'}
  class="bg-primary-bar"                       // ② 换成新 token（见 02 §3 第 7 条）
  desktop={{ windowDrag: true }}
  style={{
    height: TITLE_BAR_HEIGHT,                  // 30
    flexDirection: 'row',
    alignItems: 'center',
    paddingLeft: 5,                            // ③
  }}
  hoverStyle={{ /* 见 §4 第 5 条：整条变亮 */ }}
>
  <View style={{ flex: 1, flexDirection: 'row', alignItems: 'center', gap: 3 }}>   {/* ⑤ */}
    <Logo size={20} />                                                             {/* ④ */}
    <Text class="text-primary-bar-foreground"
          style={{ fontSize: font('base'), numberOfLines: 1 }}>                     {/* ⑥ 14 / 不加 fontWeight */}
      {props.title}
    </Text>
  </View>
  ...
</View>
```

窗口按钮：

```tsx
<View
  style={{ width: 30, height: TITLE_BAR_HEIGHT, alignItems: 'center', justifyContent: 'center' }}  // ⑦
  hoverStyle={{ backgroundColor: color(/* 见 §4 第 3 条 */) }}
>
  {props.glyph}    // ⑧ 图标 16
</View>
```

图标尺寸：

| 按钮 | 桌面端图形 | nsh 当前 | 改法 |
|---|---|---|---|
| 最小化 | 一条横线（`16×16` 的 `WinMinSvg`，实际内容约 10×1） | `10×1` 的 `View` | 保持 `10×1`（SVG 在 16 画布里画的横线也是 10 宽） |
| 最大化 | 一个细边框方块（`WinMaxSvg`） | `8×8` 的 `View` | 改到 **10×10**（桌面端图形边长约 10） |
| 关闭 | `CloseSvg`（`16×16`） | `Icon name="close" size={10}` | 改 `size={12}`（视觉上桌面端的 ✕ 约占 12） |

> ⚠️ 这三颗**不要换成 SVG 图标组件**（`WinMinSvg` 等）。
> `desktop={{ windowControl }}` 让整块 `View` 就是系统按钮（Windows 11 的贴靠布局、双击最大化全都靠它），
> 自绘图形只是里面的装饰。见 `title-bar.tsx` 文件头。

### 3.2 内容区外框（`index.tsx` 外层）

桌面端的 `.window-content` 有三边 1px 描边 + `--window-bg` 底。nsh 端要在
`<Window>` 里的最外层补：

```tsx
// nsh/src/screens/host/index.tsx 的最外层（现在直接是 ResizablePanelGroup）
<View class="flex-1" style={{ backgroundColor: color('window-bg') }}>   {/* 新增 token */}
  <View
    class="flex-1"
    style={{
      borderWidth: 1,
      borderTopWidth: 0,               // 顶边不画（贴着标题栏）
      borderColor: color('border-light'),   // 新增 token
      overflow: 'hidden',
    }}
  >
    {/* 原有的 ResizablePanelGroup */}
  </View>
</View>
```

⚠️ **先确认 nsh 的 `<Window>` 里有没有已经画好的系统边框**。
在 Windows 上 `titleBar: { style: 'hidden' }` 之后系统边框通常还在（1px 的窗口边）。
**截图放大看**：如果系统边框已经存在且颜色接近，就不加这一层（加了会变成 2px）。
见 §5 第 5 条。

### 3.3 `nsh.json` 里的相关配置

```json
"window": {
  "title": "Virlen",
  "defaultSize": { "width": 1200, "height": 800 },
  "minSize": { "width": 1000, "height": 600 }
}
```

桌面端的窗口默认尺寸要查 `src-tauri/tauri.conf.json`（不在本手册范围），
但**1200×800 / 最小 1000×600 与桌面端一致**已在 `08 §8.8` 确认过。
`titleBar: hidden` 在代码里（`App.tsx`）设，不在 `nsh.json`。

✅ 这一项不用改。

---

## 4. 四条「桌面端有、nsh 端要做」的悬停效果

这四条的共同难点：**它们都是「父元素悬停改变子元素」或「filter」**，
而 nsh 的 `hoverStyle` 只作用于元素自己。

### 第 1 条 · 最小/最大按钮悬停底

桌面端：`background: var(--primary-hover)` + `filter: brightness(0.7)`。

- `primary-hover` 是**不透明**的（亮 `#453fcc`）。
- `brightness(0.7)` 再压暗一档 → 实际约 `#302c8f`。

**nsh 端做法**：直接用 `primary-hover`，**不加 brightness**。
理由：`filter` 在 nsh 里没有（`types.d.ts` 无 `filter`），而 `primary-hover` 已经够明显。
→ 记进小差异（差一档暗）。

⚠️ 但 `primary-hover` 在 nsh 里**只有亮色档**（`theme.json` 没有暗色档的 `primary-hover`）。
先查 `theme.json`：亮 `#4f46e5` / 暗 `#6f67ea`，**没有 `primary-hover` 这一项**。
→ 需要在 [02 §3 第 7 条](02-tokens.md) 一起补：亮 `#453fcc`（mix 87%）、暗 `mix(brand,#fff,66%)` = `#8b84ef`。

### 第 2 条 · 关闭按钮悬停

✅ 已对（`bar-close-hover = #e81123`）。桌面端还叠了 `brightness(0.7)`，同样忽略。

### 第 3 条 · 悬停图标旋转

桌面端：`:hover svg { transform: rotate(180deg) }`（最小化）、`rotate(90deg)`（关闭），`transition: 0.3s`。

nsh 端两种写法：

- **A（推荐）**：`createAnimatedValue(0)` + `Animated.timing`，在 `onHoverIn`/`onHoverOut` 里驱动。
  需要先确认 `View` 有没有 `onHoverIn` / `onHoverOut`（查 `types.d.ts` 的 `TouchProps` / `HoverProps`）。
- **B（保底）**：不做旋转，只做颜色变化。

> ⚠️ 这条**优先级低**：用户不会因为最小化图标悬停不转而觉得「不是同一个应用」。
> 如果查下来 nsh 没有 hover 事件（只有 `hoverStyle` 静态样式），**直接跳过，记进小差异**。

### 第 4 条 · 整条标题栏悬停变亮

桌面端：`.window-top-bar:hover { filter: brightness(1.1) }`，`transition: 0.2s`。

同样没有 `filter`。**替代方案**：不做。
理由：`brightness(1.1)` 在品牌色上是「亮一点点」，肉眼几乎无感；为了它去叠一层半透明白 `View` 不值得。

→ 记进小差异。

### 第 5 条 · `user-select: none`

桌面端标题栏禁用了文字选择（拖窗口时不会顺手选中「Virlen」）。

nsh 里查 `Text` 有没有 `selectable`（有，默认 `false`）—— **默认就是不可选** → ✅ 无需处理。

---

## 5. 不做的项与理由

### 第 1 条 · 左侧 100px 竖排菜单

桌面端的窗口左缘有一列 100px 宽的深色竖排菜单（`.window-content > .menu`），
装「设置 / 关于 / 测试页」这几个**主视图**的入口。

**NSH 端不做**，理由三条：

1. **导航位置不同**：nsh 端把「设置」放在工具栏最右一颗按钮（开右侧抽屉），
   「诊断」放在侧栏底部。这是 `08 §8.8` 起就定的骨架，是**一次已经做过的产品决策**；
2. 要搬它就得把侧栏右移 100px，**双栏骨架全部要重算**（[08](08-sidebar.md) / [09](09-chat-header.md) 全受影响）；
3. 它服务的是桌面端**三四个主视图**，而 nsh 端的主区是「对话 / 检索 / 模型 / 压缩 / 工作目录」五屏 ——
   这些是**会话级**的，塞进 100px 的列里语义不对。

→ 记进 [19](19-unreachable.md) 的 C 类。

### 第 2 条 · 手机控制按钮 + 三态状态点

桌面端标题栏右侧有一颗 `PhoneSvg` 按钮（开「手机控制」，即有别的设备连到本机）。
状态点：等待（琥珀，呼吸 1.5s）/ 已连接（绿）/ 出错（红）。

**NSH 端不做**：nsh 端是「本机模式」，它自己就是那个引擎进程，
没有被远程连接的客户端（那是桌面端侧的 `phone_control` 功能）。
nsh 端有「连接电脑」的**反向**能力（作为客户端连别人的桌面端），走的是 `screens/connect.tsx`。

→ 语义不同，不搬。记进小差异。

### 第 3 条 · 标题栏里的改名铅笔

桌面端 `.title .edit` 是「点一下给会话改名」的入口（18px 的铅笔，下移 5px）。
nsh 端改名走主区下方的一条 `RenameBar`（`08 §8.11`）。

→ 位置不同、交互不同。**不搬**。记进小差异。

### 第 4 条 · `--window-bg` 与内容区外框

见 §3.2。**先量，再决定加不加**。若系统已经有 1px 边框，只补 `--window-bg` 的底色即可
（其实也看不出 —— 边框内看不到 `--window-bg`）。

---

## 6. DoD 七问

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | **圆角** | 标题栏无圆角（`0`）。窗口本身的圆角由系统给（Windows 11 有，Windows 10 无）—— **报「跟随系统」** |
| 2 | **字号** | 应用名 `base`(14)，字重 **400**；窗口按钮图标 16。报实际值 |
| 3 | **间距** | 左内距 5，logo↔文字 3，按钮 30×30。报实际值 |
| 4 | **对齐** | logo 的垂直中轴、应用名的基线、三颗窗口按钮的垂直中轴 —— **三者要在同一条水平线上**（截图放大到 200% 看） |
| 5 | **颜色** | 底色亮 `#4f46e5` / 暗 `#452f91`（`primary-bar`）；前景白；关闭悬停 `#e81123`；最小/最大悬停 `#453fcc` / `#8b84ef`。**六个数都要报** |
| 6 | **状态** | ① 悬停（三颗按钮各一次）；② 按下（系统处理，但要看有没有奇怪的反馈）；③ 最大化时那颗键是否画成「还原」两格（`windowState()?.mode === 'maximized'`）；④ **拖动区域**：整条能拖，按钮不能拖 |
| 7 | **动效** | 悬停底色的过渡（150ms 量级）；图标旋转（若做）；整条变亮（不做）。报「有没有 / 多长」 |

**额外检查**：
- 窗口最大化 / 还原 / 最小化 / 关闭四条路各按一次（`windowControl` 有没有被自己的 `onPress` 抢掉）；
- 拖到屏幕边缘贴靠、双击最大化（Windows 11 特性）—— 这两条是「不自绘」的收益，**验收时要确认还在**；
- 关窗 = 藏托盘（`08 §8.25`），确认这次改动没破坏它。

---

## 7. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 最小/最大悬停 = `primary-hover` + `brightness(.7)` | `primary-hover`（不压暗） | 无 `filter`；差一档暗，肉眼几乎无感 |
| 2 | 悬停图标旋转（最小化 180° / 关闭 90°，0.3s） | 不做 | 需要 hover 事件通道；优先级低 |
| 3 | 整条标题栏 `brightness(1.1)` | 不做 | 无 `filter`；效果本就极弱 |
| 4 | 左侧 100px 竖排主视图菜单 | 无 | 见 §5 第 1 条（导航位置的产品决策） |
| 5 | 手机控制按钮 + 三态状态点 | 无 | 见 §5 第 2 条（本端无被控能力） |
| 6 | 标题栏内改名铅笔 | 改名条在主区下方 | 见 §5 第 3 条 |
| 7 | `--window-bg`（`#f0efef` / `#11111b`）+ 三边 1px 浅描边 | 视系统边框情况而定 | 见 §5 第 4 条，**需量** |
| 8 | 标题栏高 30 是 CSS 变量（右侧面板等也引用） | 常量 `TITLE_BAR_HEIGHT = 30` | 数值一致；nsh 端已用它算抽屉 `topInset` |
| 9 | 暗色档标题栏 `--primary-bar` = `mix(primary,#000,45%)` | 现用 `primary`（偏亮） | [02 §3 第 7 条](02-tokens.md) 补 `primary-bar` 后一致 |
