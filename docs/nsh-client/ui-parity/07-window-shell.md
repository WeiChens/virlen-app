# 07 · 窗口壳：标题栏与内容区

> **批**：B2 + B3 · **落点**：`nsh/src/ui/title-bar.tsx`、`nsh/nsh.json`、`nsh/App.tsx`（根：顶条 + 内容区外框）
>
> 用户打开应用**第一眼看到的就是标题栏**。它已按本手册对齐（**B2 批已落地**，2026-12）：
> 30pt / 左内距 5 / logo 20 / 应用名 14-400 / 三颗 30×30 按钮 / 悬停底 `primary-hover` /
> 关闭键悬停转 90°。
>
> **B3 又补了两件**：① 顶条上提到 `App.tsx` 根（三页也能量拖窗，与桌面同构）；
> ② 内容区三边 1px 外框 + `window-bg` 新角色（见 §3.2）。
> 剩下不做的是「桌面端有、nsh 端不做」的三件（左侧菜单 / 手机按钮 / 改名铅笔）
> 与只能真窗口量的两件（系统边框是否已画、整条 `brightness(1.1)`）。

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
| 悬停底（最小/最大） | `--primary-hover` + `brightness(0.7)` | B2 之前用 `bar-hover` = `#ffffff26`；现用 `primary-hover` |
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

## 2. NSH 端现状（B2 之前 → 现在）

> **本节的意义已经变了**：下面这段代码与表格是 B2 **动工前**的快照（保留是为了「当时差在哪」有据可查）；
> 当前形态见 §2.1。按 [20 §6](20-roadmap.md) 的维护约定，表格的「处理」列已回填为落地结果。

`nsh/src/ui/title-bar.tsx`（B2 之前，127 行）：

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

| # | 项 | 桌面端 | B2 之前 | 处理（已落地） |
|---|---|---|---|---|
| 1 | 高度 | 30 | 30 | ✅ 本来就对 |
| 2 | 底色 | `--primary-bar` | `primary` | ✅ `bg-primary-bar`（B1 补的 token） |
| 3 | 左内距 | 5 | 8 | ✅ 改 5 |
| 4 | logo | 20 | 16 | ✅ 改 20（B1 已栅） |
| 5 | logo↔文字间距 | 3 | 6 | ✅ 改 3 |
| 6 | 应用名 | 14 / 400 | 12 / 600 | ✅ 改 14 / 400（B1 已栅） |
| 7 | 窗口按钮尺寸 | 30 × 30 | 34 × 30 | ✅ 改 30 × 30 |
| 8 | 窗口按钮字形 | 16 画布、墨迹 10–12、线宽 ~1 | 10 / 10 / 10（最小/最大/关） | ✅ 三颗改自绘细线（墨迹 10），见 §3.1 |
| 9 | 最小/最大悬停底 | `primary-hover` + `brightness(.7)` | `bar-hover` (`#ffffff26`) | ✅ 改 `primary-hover`（不叠 brightness，见 §4 第 1 条） |
| 10 | 关闭悬停底 | `#e81123` | `#e81123` | ✅ 本来就对 |
| 11 | 悬停图标旋转 | 有（180° / 90°，0.3s） | 无 | ✅ 关闭键 90°（0.3s）；最小化 180° 是**视觉空操作**，见 §4 第 3 条 |
| 12 | 整条悬停变亮 | `brightness(1.1)` | 无 | **不做**，见 §4 第 4 条 |
| 13 | 内容区 1px 外框 | 有（`--border-color-light`，三边） | `App.tsx` 根：内容区三边 1px `border-light` | ✅ **B3 已落地**（先把窗口条上提到 App 根，见 §3.2） |
| 14 | 窗口底 `--window-bg` | 亮 `#f0efef` / 暗 `#11111b` | `window-bg` 新角色（`App.tsx` 根底） | ✅ **B3 已补**；它只在那圈外框的外侧可见 |
| 15 | 左侧 100px 竖排菜单 | 有 | 无 | **不做**，见 §5 第 1 条 |
| 16 | 手机控制按钮 + 状态点 | 有 | 无 | **不做**，见 §5 第 2 条 |
| 17 | 标题栏改名铅笔 | 有（`.edit`） | 无（改名在条下面） | **不做**，见 §5 第 3 条 |

### 2.1 B2 落地后的形态（当前码）

```tsx
// 标题栏本体：五个数就是全部验收口径
<View class="bg-primary-bar" desktop={{ windowDrag: true }}
      style={{ height: 30, flexDirection: 'row', alignItems: 'center', paddingLeft: 5 }}>
  <View style={{ flex: 1, flexDirection: 'row', alignItems: 'center', gap: 3 }}>
    <Logo size={20} />
    <Text class="text-primary-foreground"
          style={{ fontSize: font('base'), fontWeight: 400, numberOfLines: 1 }}>{props.title}</Text>
  </View>
  {/* 三颗按钮：宽 30、高 30、悬停底 primary-hover（关闭键 #e81123） */}
</View>
```

三颗字形都是**自绘细线**（`MinimizeGlyph` / `MaximizeGlyph` / `CloseGlyph`）：
桌面端那三颗是 16 画布里的图形（墨迹 10–12、线宽 ~1），而图标集是 24 画布的实心形，
换上去会又粗又小（[06](06-icons.md) 的图标不适用于系统按钮）。

---

## 3. 落地方案

### 3.1 标题栏：逐条改（**B2 已落地**）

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
  hoverStyle={{ backgroundColor: color(/* 见 §4 第 1 条 */) }}
>
  {props.glyph}    // ⑧ 自绘字形（墨迹 10）
</View>
```

图标尺寸：

| 按钮 | 桌面端图形 | B2 之前 | 已改成 |
|---|---|---|---|
| 最小化 | 一条横线（`16×16` 的 `WinMinSvg`，墨迹约 12×1.3） | `10×1` 的 `View` | ✅ 保持 `10×1`（1pt 细线，与另两颗对齐） |
| 最大化 | 一个细边框方块（`WinMaxSvg`，墨迹 10×10、描边 1.5） | `8×8` 的 `View` | ✅ **10×10**，描边 1；最大化状态画两格 8×8（偏移 2） |
| 关闭 | `CloseSvg`（`16×16`，墨迹约 11） | `Icon name="close" size={10}`（墨迹仅 5） | ✅ 两条 10pt 细线交叉（`CloseGlyph`） |

> ⚠️ 这三颗**不要换成 SVG 图标组件**（`WinMinSvg` 等）。
> `desktop={{ windowControl }}` 让整块 `View` 就是系统按钮（Windows 11 的贴靠布局、双击最大化全都靠它），
> 自绘图形只是里面的装饰。见 `title-bar.tsx` 文件头。

### 3.2 内容区外框（**B3 已落地**）

桌面端的 `.window-content` 有三边 1px 描边（`border: 1px solid var(--border-color-light)` +
`border-top: none`）+ 外层 `--window-bg` 底。B2 暂缓过一轮，原因是**结构不对位**：
那时 `TitleBar` 渲染在 `screens/host/index.tsx` 内部（只有本机模式那页有），不在 `App.tsx` 的根上 ——
把描边加在 `App` 根上会连标题栏一起框进去。

B3 先把顶条上提（这一步同时修掉了「connect / sessions / probe 三页整窗不能拖」），外框就自然有了位置：

```tsx
// App.tsx 的根（B3 起的形态）
<View class="flex-1" style={{ backgroundColor: color('window-bg') }}>
  <TitleBar title={copy.appName} />{/* 任何一页都有顶条，也是整窗唯一的拖动区 */}
  <View class="flex-1" style={{
    borderWidth: 1,
    borderTopWidth: 0,               // 顶边不画（贴着标题栏，画了就是两条线）
    borderColor: color('border-light'),
    overflow: 'hidden',
  }}>
    {页面}
  </View>
</View>
```

`nsh/src/screens/host/index.tsx` 的最外层因此只剩「侧栏 + 主区」（`testID="host-screen"`）——
它的无头用例全部不受影响（用例挂的是 `HostScreen`，不经过 `App` 的顶条）。

⚠️ 仍未验的一条：`titleBar: { style: 'hidden' }` 在 Windows 上到底还留不留系统边框（需真窗口放大截图）。
若系统已画，这里就是 2px —— 装机手验时重点看这条。


### 3.3 `nsh.json` 里的相关配置（**B2 已核对，不动**）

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

## 4. 四条「桌面端有、nsh 端要做」的悬停效果（B2 都有结论了）

前三条的共同难点：**它们都是「父元素悬停改变子元素」或「filter」**，
而 nsh 的 `hoverStyle` 只作用于元素自己。第四条（`user-select`）默认就是对的。

### 第 1 条 · 最小/最大按钮悬停底

桌面端：`background: var(--primary-hover)` + `filter: brightness(0.7)`。

- `primary-hover` 是**不透明**的（亮 `#453fcc`）。
- `brightness(0.7)` 再压暗一档 → 实际约 `#302c8f`。

**nsh 端做法**：直接用 `primary-hover`，**不加 brightness**（✅ 已落地）。
理由：`filter` 在 nsh 里没有（`types.d.ts` 无 `filter`），而 `primary-hover` 已经够明显。
→ 记进小差异（差一档暗）。

`primary-hover` 原来是**两个档都缺**，B2 已按 `accentPalette.ts::mixSrgb` + `toHex` 实算补上：

| 档 | 值 | 算法 |
|---|---|---|
| 亮 | `#453dc7` | `mix(brand, #000, 87%)` |
| 暗 | `#8b85ee` | `mix(brand, #fff, 66%)`（注意用 **brand**，不是 `primary`） |

> 本文件早先写的 `#453fcc` / `#8b84ef` 是手算近似值（各差 1–2/通道），已按实算值修正。

### 第 2 条 · 关闭按钮悬停

✅ 已对（`bar-close-hover = #e81123`）。桌面端还叠了 `brightness(0.7)`，同样忽略。

### 第 3 条 · 悬停图标旋转（**关闭键已做，最小化是空操作**）

桌面端：`:hover svg { transform: rotate(180deg) }`（最小化）、`rotate(90deg)`（关闭），`transition: 0.3s`。

**实际做法（比原计划 A/B 都简单）**：把 `transform: rotate(90deg)` 写在**按钮自己**的 `hoverStyle` 里。
30×30 的方框转 90° 形状不变，子元素跟着父元素一起转 —— 不需要 hover 信号、不需要 Animated，
也没有「悬停中断」的中间态；`transitionProperty: 'background-color, transform'` + `300` 就是桌面端那句 `transition: .3s`。

> ✅ 原来担心的「nsh 没有 hover 事件」不成立（B0 的 U2：有 `onMouseEnter` / `onMouseLeave`），
> 但这条路线根本用不上它们。

⚠️ **最小化那颗的 180° 是视觉空操作**：`WinMinSvg` 是一条**水平横线**，转 180° 与不转同形。
桌面端那行为写了等于没写，所以不为一颗看不见的旋转去加状态。→ 记进小差异（实际看不出差别）。

### 第 4 条 · 整条标题栏悬停变亮

桌面端：`.window-top-bar:hover { filter: brightness(1.1) }`，`transition: 0.2s`。

同样没有 `filter`。**替代方案**：不做（✅ 已定）。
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

### 第 4 条 · `--window-bg` 与内容区外框（**B3 已落地**）

B2 暂缓是因为「结构上没地方放」；B3 把窗口条上提到 `App.tsx` 根后两件一起补上了
（`window-bg` 新角色 + 内容区三边 1px）。代码形态见 §3.2。

⚠️ 仍留一条**只能真窗口量**的：系统边框是否已画（是的话两道 1px 叠成 2px）。

### 第 5 条 · 窗口条只在本机页（**B3 已解决**）

B2 时 `TitleBar` 只被 `screens/host/index.tsx` 渲染，`connect / sessions / probe` 三页**整窗没有可拖区域**。
B3 选了①：顶条上提到 `App.tsx` 根，所有页共用同一条（与桌面同构）——
顺带修掉拖窗，也给内容区外框腾出位置。三页整体下移 30pt 是预期内的（它们的用例都挂页面组件，不经过 `App`）。

---

## 6. DoD 七问

| # | 问题 | B2 的答案（代码事实；标「真窗口」的需要装上包看） |
|---|---|---|
| 1 | **圆角** | 标题栏 `0`。窗口本身由系统给（Win11 有 / Win10 无）→ 报「跟随系统」 |
| 2 | **字号** | 应用名 `font('base')` = **14**、字重 **400**；三颗字形是自绘细线（墨迹 10pt、线宽 1），对应桌面端 16 画布里的图形 |
| 3 | **间距** | 左内距 **5**；logo **20**；logo↔文字 **3**；三颗按钮 **30 × 30**（栏高 30） |
| 4 | **对齐** | 同一水平中轴由 `alignItems: 'center'` + 30pt 栏高保证（logo 20 / 文字 14 / 字形 10 都在中线）；**真窗口**放大 200% 截图核对 |
| 5 | **颜色** | 底（`primary-bar`）亮 **#4f46e5** / 暗 **#322e69**；前景 **#ffffff**；关闭悬停 **#e81123**；最小/最大悬停亮 **#453dc7** / 暗 **#8b85ee** |
| 6 | **状态** | ① 悬停：三颗各一次（底色 + 形变 300ms）② 按下：由平台处理，应用**不挂 `onPress`** ③ 最大化时画「还原」两格（`windowState()?.mode === 'maximized'`）④ 拖动：整条可拖，三颗按钮不可拖（`windowControl` 盖住）——**后两条真窗口验** |
| 7 | **动效** | 底色与形变共用 `transitionProperty: 'background-color, transform'` + `transitionDuration: 300`（= 桌面端 `.control { transition: .3s }`）；关闭键悬停转 **90°**；整条变亮不做（§4 第 4 条） |

**额外检查**：
- 窗口最大化 / 还原 / 最小化 / 关闭四条路各按一次（`windowControl` 有没有被自己的 `onPress` 抢掉）；
- 拖到屏幕边缘贴靠、双击最大化（Windows 11 特性）—— 这两条是「不自绘」的收益，**验收时要确认还在**；
- 关窗 = 藏托盘（`08 §8.25`），确认这次改动没破坏它。

> ⚠️ 本轮 **B2 只做到了「代码事实」这一层**：`nsh check` / `build` / `test` 三道全绿只能证明类型、
> 打包与行为没坏，**对齐、颜色、悬停手感这三项必须装包在真窗口里看**（开发沙箱没有显示后端）。

---

## 7. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 最小/最大悬停 = `primary-hover` + `brightness(.7)` | `primary-hover`（不压暗） | 无 `filter`；差一档暗，肉眼几乎无感 |
| 2 | 悬停图标旋转（最小化 180° / 关闭 90°，0.3s） | 关闭键 90° ✅；最小化**不做** | 最小化那颗是水平横线，180° 与不转同形（视觉空操作），不值得为它加状态 |
| 3 | 整条标题栏 `brightness(1.1)` | 不做 | 无 `filter`；效果本就极弱 |
| 4 | 左侧 100px 竖排主视图菜单 | 无 | 见 §5 第 1 条（导航位置的产品决策） |
| 5 | 手机控制按钮 + 三态状态点 | 无 | 见 §5 第 2 条（本端无被控能力） |
| 6 | 标题栏内改名铅笔 | 改名条在主区下方 | 见 §5 第 3 条 |
| 7 | `--window-bg`（`#f0efef` / `#11111b`）+ 三边 1px 浅描边 | ✅ B3 已补（`window-bg` + 内容区三边 `border-light`） | 一个未验点：系统边框若已画就是 2px（需真窗口放大看） |
| 8 | 标题栏高 30 是 CSS 变量（右侧面板等也引用） | 常量 `TITLE_BAR_HEIGHT = 30` | 数值一致；nsh 端已用它算抽屉 `topInset` |
| 9 | 暗色档标题栏 `--primary-bar` = `mix(primary,#000,45%)` | `#322e69` | ✅ B1 已补 `primary-bar`，与桌面端一致 |
| 10 | 图标是 16 画布的 SVG（`WinMinSvg` 等） | 三颗都是**自绘 View 细线** | 图形不换图标集（墨迹 10 vs 图标集的实心 24 画布，换上去又粗又小）；`windowControl` 才是系统按钮本体 |
| 11 | 任何页都有窗口顶条 | ✅ B3 起都在（顶条在 `App.tsx` 根） | §5 第 5 条：三页整体下移 30pt 是预期内的代价 |
