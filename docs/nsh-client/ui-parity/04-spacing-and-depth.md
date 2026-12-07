# 04 · 间距 · 圆角 · 描边 · 阴影

> **批**：B1（地基）· **落点**：`nsh/theme.json`（`radius`）、`nsh/src/ui/tokens.ts`（`RADIUS` / `RADIUS_INNER`）、各控件的 `padding` / `borderRadius`
>
> 这篇管四样「看着不起眼、错了整屏就散」的东西：**内距 / 外距、圆角、描边、投影**。
> 它们比颜色更容易出问题，因为错 3px 不会报错，但一眼能看出来。

---

## 1. 桌面端的间距节奏

桌面端**没有间距 token**，全是字面 px。但从全部 86 个 scss 里能归纳出两个硬规律：

### 1.1 只出现在这几档

`2 · 3 · 4 · 5 · 6 · 7 · 8 · 10 · 12 · 14 · 16 · 18 · 20 · 24 · 28 · 32 · 36 · 40`

超过 40 的只有三种：`56`（空态留白）、`60`（页脚高）、`125`（输入区静止高）。

### 1.2 每个尺寸有一个固定用途

| 值 | 用在哪 | 出处 |
|---|---|---|
| **2** | 两行元信息之间、`gap` 的最小档 | `reasoning-elapsed { margin-left: 2px }` |
| **3** | 图标与文字的紧邻（图标字距） | `tool-call-message { gap: 3px }`（少用） |
| **4** | 同一组内的元素间距、菜单项圆角、`reasoning-header` 的 `gap` | `message-bubble.scss:139` |
| **5** | 徽章 / 胶囊的上内距 | `tool-call-message { padding: 3px 12px }` 的行内项 |
| **6** | **图标与文字的标准间距**、按钮内距、`error-banner` 的 `gap` | 全站最高频 |
| **8** | **同层元素间距**、卡片内距（小）、`gap` 常用档 | `.message-bubble .message-images { gap: 8 }` |
| **10** | **卡片内距（中）**、气泡的 `padding` 竖直档 | `.message-content { padding: 10px 14px }` |
| **12** | **横向内距（大）**、`message-bubble` 的 `gap` | `.message-bubble { gap: 12px }` |
| **14** | 气泡横向内距、设置页 `setting-row` 的 `padding` | `.message-content { padding: 10px 14px }` |
| **16** | **页面级外距**、设置页 `padding` | `.general-settings { padding: 24px }` 的次档、`.error-banner { padding: 8px 16px }` |
| **20** | **消息区横向外距**、页面级 padding | `.message-bubble { padding: 16px 20px }` |
| **24** | **设置页左右内距**、`modal-body` 的 `padding` | `.general-settings { padding: 24px }` |

**结论：间距用 `2 的倍数` + `6` 这一个例外。** 用 `3` / `5` / `7` 的地方都很少，不值得引入档位。

### 1.3 三条「比数值更重要」的规律

1. **横向 > 纵向**。气泡 `10px 14px`、卡片 `8px 10px`、错误条 `8px 16px` —— 横内距总是 ≥ 竖内距。
   反过来（竖 > 横）会让文字显得「上下被挤、左右空荡」。
2. **同层 gap ≤ 层内 padding**。卡片内 `gap: 8` + `padding: 10` 是健康的；
   `gap: 12` + `padding: 8` 会让「组内距离 > 组边距」，视觉上两行字像两块。
3. **消息列的左缘是一条硬线**。
   `.message-bubble` 的 `padding: 16px 20px` + `.message-content-wrapper` 的 `margin-left: 8px`
   = **内容左缘在 28px**。而工具卡 `.tool-call-message` 的 `margin: 0 8px 0 28px`、
   工具组 `.tool-group` 的 `margin: 2px 8px 2px 28px` —— **都是 28**。
   这是全仓最重要的一条对齐线，见 [10 §2](10-message-list.md)。

---

## 2. NSH 端的现状

| 项 | NSH 端 | 桌面端 | 结论 |
|---|---|---|---|
| 间距 | 2 的倍数为主，偶有 `3` / `5` | 同上 | ✅ 基本一致 |
| 气泡内距 | `paddingHorizontal: 12, paddingVertical: 8` | `padding: 10px 14px` | ⚠️ **竖 8 vs 10、横 12 vs 14** |
| 消息行外距 | `paddingHorizontal: 20, paddingVertical: 5` | `.message-bubble { padding: 16px 20px }` | ⚠️ 竖 5 vs 16 |
| 气泡左缘 | 20（行内距）+ 0 | 20 + 8 = **28** | ❌ 差 8，工具卡另给 28 → **两者不对齐** |
| 卡片内距 | `PADDING = { none: 0, sm: 8, md: 12 }` | 各处 8 / 10 / 12 | ✅ 有档位，但缺 10 |
| 圆角 | `RADIUS = 0.625rem = 10px`、`RADIUS_INNER = max(10-2,2) = 8` | 见 §3 阶梯 | ⚠️ 见 §3 |

---

## 3. 圆角阶梯

桌面端**没有圆角 token**，也是一个一个写的。但从全部 scss 归纳出的阶梯非常整齐：

| 圆角 | 用在哪 | 出处 |
|---|---|---|
| **2px** | 行内代码的第二个圆角、`code-block` 细节 | `markdown-renderer.scss:64` |
| **3px** | `search-result-item mark`、`action-interrupted` 小标签 | `search-dialog.scss:325` |
| **4px** | 菜单项、小按钮、`kbd`、`inline-code`、`tooltip` 箭头区 | `ContextMenu/style.scss:45` |
| **5px** | `toast` 的 box、`tool-group__tools` 的等宽片段 | `Toast/style.module.scss:21` |
| **6px** | **`context-menu` 外框**、`tool-call-message`、`input-toolbar` 的图标按钮、`settings-nav .nav-item`（8 才对）、`modal` 的 footer 按钮 | `ContextMenu/style.scss:37` |
| **8px** | **最常见**：`.reasoning-block`、`.code-block-wrapper`、`.tooltip`、`.custom-select`、`.segmented-control`、`search-result-item`、`.modal-content`、`.inline-interaction-card` | 全站 |
| **10px** | **`input-wrapper`**（输入区大容器）、`.feedback-content`、设置页 `.btn-secondary`、`.slider-popover` | `input/style.scss:959` |
| **12px** | `.search-panel`、`.input-wrapper::after`（拖拽虚线） | `search-dialog.scss:26` |
| **14px** | **`.search-panel` 外框** | `search-dialog.scss:27` |
| **16px** | **气泡的「大角」**：`.user .message-content { border-radius: 16px 4px 16px 16px }`、`.assistant … { 4px 16px 16px 16px }` | `message-bubble.scss:35` |
| **20px** | 欢迎页快捷按钮（胶囊）、`.tool-call-point.error { border-radius: 20% }` | `welcome/style.scss:48` |
| **50% / 999px** | 圆点、头像、胶囊提示条 | `.tool-call-point`、`.message-todo-notice` |

### 3.1 气泡的「四角不同」是最容易被忽略的一处

```
用户气泡：16px 4px 16px 16px   → 左上 16 / 右上 4 / 右下 16 / 左下 16
助手气泡：4px 16px 16px 16px   → 左上 4  / 右上 16 / 其余 16
```

意思是：**气泡的「尖角」朝着头像那一侧**（用户靠右 → 右上尖；助手靠左 → 左上尖）。
这个细节决定了「这句话是谁说的」可以不用看名字。

### 3.2 NSH 端现状与差距

NSH 端只有两个圆角常量：

```ts
export const RADIUS = token('radius')             // 0.625rem = 10px
export const RADIUS_INNER = Math.max(RADIUS - 2, 2) // 8px
```

气泡的写法（`messages.tsx`）：

```ts
borderRadius: RADIUS + 4,                                  // 14
borderTopLeftRadius: props.mine ? RADIUS + 4 : 4,          // 14 / 4
borderTopRightRadius: props.mine ? 4 : RADIUS + 4,         // 4 / 14
```

| | 桌面端 | NSH 端 | 差 |
|---|---|---|---|
| 气泡大角 | 16 | 14 | 小 2 |
| 气泡尖角 | 4 | 4 | ✅ |
| 思考块 | 8 | 0（无底色，圆角看不见） | 无可见差 |
| 工具卡 | 6 | `RADIUS` = 10 | **大 4** |
| 输入容器 | 10 | `RADIUS + 2` = 12 | 大 2 |
| 菜单外框 | 6 | `RADIUS` = 10 | **大 4** |
| 菜单项 | 4 | `RADIUS_INNER` = 8 | **大 4** |
| 卡片（`Card`） | 8 | 10 | 大 2 |
| 代码块 | 8 | 见 [13](13-markdown-and-code.md) | — |

**注意这个方向**：NSH 的圆角普遍**偏大**。整体看起来「更圆润、更像移动端」，桌面端更「方正」。
这就是「看着不是同一个应用」的隐性原因之一 —— 人眼不会说「圆角大了 4px」，只会觉得「气质不同」。

---

## 4. 描边与投影

### 4.1 描边

桌面端只有两档宽度：**1px**（绝大多数）与 **2px**（焦点环、拖拽虚线）。

| 1px 描边的颜色 | 用在哪 |
|---|---|
| `--border-color` | 分隔线、卡片边、输入框边、菜单外框 |
| `--border-color-light` | 更弱的分隔（`search-filter-row` 的底线、`text` 分栏） |
| `--accent-color`（悬停时） | 输入框 / 图标按钮的悬停态描边 |
| `--color-error-border` | 错误条 |

**虚线**（`dashed`）只出现在两处：输入区拖拽态（`2px dashed accent`）、通用拖放区（`2px dashed`）。

### 4.2 投影

桌面端三档：

| 名称 | 值 | 用在哪 |
|---|---|---|
| `--shadow-md` | 亮 `0 8px 24px rgba(0,0,0,.12)` / 暗 `0 12px 32px rgba(0,0,0,.5)` | **弹层统一用它**：`context-menu`、`modal-content`、`custom-select__dropdown`、`search-panel` |
| 小阴影 | `0 2px 5px rgba(0,0,0,.119)` | `toast` |
| 中阴影 | `0 4px 12px rgba(0,0,0,.15)` | `tooltip` |
| 抽屉专用 | `-4px 0 20px rgba(0,0,0,.08)` | 设置面板、右侧面板（**带方向的**） |
| 页签专用 | `0 1px 3px rgba(0,0,0,.08)` | `segmented-control` 的选中块 |
| 按钮专用 | `0 2px 6px color-mix(primary 28%, transparent)` | 侧栏「新会话」按钮 |

**规律**：
- **亮色阴影淡而大，暗色阴影深而更大**（`.12` → `.5`，8/24 → 12/32）；
- 只有「浮起来的东西」有投影（弹层、抽屉、toast、tooltip）。**消息、气泡、卡片都没有投影**；
- 抽屉的阴影带方向（`-4px 0`：向左侧投），暗示「从右边推进来的」。

### 4.3 NSH 端现状

- `Card` / `Button` / `Drawer` / `ContextMenu` **全部没有投影**。
- 桌面端的 `context-menu` 有 `--shadow-md`、`modal-content` 有 `--shadow-md`、设置抽屉有方向阴影。
  **这是最明显的「扁平 vs 有层次」差别。**
- nsh 支持 `boxShadow`（`types.d.ts:353`，字符串或 `BoxShadowLayer[]`），**能做，只是没写**。

---

## 5. 落地方案

### 5.1 圆角：建立阶梯（改 `tokens.ts`）

**不要只改一个 `RADIUS`** —— 桌面端的圆角是「按形状分档」的，不是「一个主圆角 + 内外差 2」。

```ts
// nsh/src/ui/tokens.ts

/** 主圆角（theme.json 的 radius，0.625rem = 10px）：卡片、输入框、按钮的中档。 */
export const RADIUS = token('radius')

/**
 * 圆角阶梯（桌面端按形状分档，不是一个主值加减）。
 * 出处见 docs/nsh-client/ui-parity/04-spacing-and-depth.md §3。
 */
export const RADIUS_XS = 4     // 菜单项、行内代码第二个角、kbd
export const RADIUS_SM = 6     // 菜单外框、工具卡、图标按钮、nav-item
export const RADIUS_MD = 8     // reasoning-block、code-block、tooltip、select、segmented、modal
export const RADIUS_LG = 10    // 输入容器、feedback、slider popover
export const RADIUS_XL = 12    // search-panel（内层）
export const RADIUS_2XL = 14   // search-panel（外框）
export const RADIUS_BUBBLE = 16 // 气泡的大角
export const RADIUS_BUBBLE_CORNER = 4 // 气泡的尖角
/** 嵌套元素（选项行）的圆角：比外层收 2pt。 */
export const RADIUS_INNER = Math.max(RADIUS - 2, 2)
```

⚠️ **`RADIUS` 本身不动**（它来自 `theme.json` 的 `radius`，改它会牵动全站）。
新增常量只用于「明确对应桌面端某一档」的地方。

### 5.2 逐处替换

| 位置 | 现在 | 应为 | 常量 |
|---|---|---|---|
| `Bubble` 大角 | `RADIUS + 4` = 14 | 16 | `RADIUS_BUBBLE` |
| `Bubble` 尖角 | 4 ✅ | 4 | `RADIUS_BUBBLE_CORNER` |
| `ToolCard` | `RADIUS` = 10 | 6 | `RADIUS_SM` |
| `ContextMenu` 外框 | `RADIUS` = 10 | 6 | `RADIUS_SM` |
| `ContextMenu` 菜单项 | `RADIUS_INNER` = 8 | 4 | `RADIUS_XS` |
| 输入容器 | `RADIUS + 2` = 12 | 10 | `RADIUS_LG` |
| `Card`（默认） | `RADIUS` = 10 | 8 | `RADIUS_MD` |
| `ReasoningBlock` | 0（无底） | 8（不可见） | `RADIUS_MD` |
| `Badge` | `RADIUS` = 10 | 桌面端 `panel-badge` 是 `border-radius: 0.91em`（胶囊） | 见 §5.3 |
| `Banner` | 0（占满宽度） | 桌面端 `error-banner` 是 8 | `RADIUS_MD` |

### 5.3 徽章的圆角

桌面端有**三种徽章**，不是一个：

| 类型 | 圆角 | 出处 |
|---|---|---|
| `panel-badge`（数字徽章） | `0.91em`（胶囊，跟着字号） | `App.css:130` |
| `inline-interaction-badge`（类型标） | `0.36em` | `inline-interactions/style.scss:57` |
| `result-tool-label`（工具名标） | 4px | `search-dialog.scss:299` |

NSH 端只有一个 `Badge`，圆角 `RADIUS` = 10。→ 给 `Badge` 加一个 `shape: 'pill' | 'tag'` 变体：
`pill` 用 `height/2`，`tag` 用 `RADIUS_XS = 4`。默认保持 `tag`（多数场景）。

### 5.4 描边

给 `tokens.ts` 补两个常量：

```ts
/** 1px 描边（桌面端绝大多数边框）。 */
export const BORDER_WIDTH = 1
/** 焦点环 / 拖拽虚线的 2px。 */
export const BORDER_WIDTH_THICK = 2
```

⚠️ **`borderWidth: 1` 在 nsh 里会不会按 DPI 缩放？** 先用真窗口确认：给一个 `View` 设 `borderWidth: 1`，
截图放大看是不是 1 物理像素的整数倍。不是的话记进 [19](19-unreachable.md)。

### 5.5 投影

在 `tokens.ts` 加投影常量（`boxShadow` 支持字符串）：

```ts
/**
 * 投影三档（桌面端 theme.scss 的 --shadow-md 与几处专用值）。
 *
 * ⚠️ 亮暗两档不一样（暗色要更深更大）：需要按当前主题取，
 * 用 `colorScheme()` 或用一个 signal 包一层 —— 不要写死亮色那一档。
 */
export const SHADOW_MD_LIGHT = '0 8px 24px rgba(0, 0, 0, 0.12)'
export const SHADOW_MD_DARK = '0 12px 32px rgba(0, 0, 0, 0.5)'
export const SHADOW_SM = '0 2px 5px rgba(0, 0, 0, 0.119)'      // toast
export const SHADOW_TOOLTIP = '0 4px 12px rgba(0, 0, 0, 0.15)' // tooltip
export const SHADOW_DRAWER = '-4px 0 20px rgba(0, 0, 0, 0.08)' // 右侧抽屉（带方向）
export const SHADOW_SEGMENT = '0 1px 3px rgba(0, 0, 0, 0.08)'   // 分段选中块
```

**怎么按主题取**：先查 nsh 有没有读当前配色方案的 API（`colorScheme()` / `useTheme` 一类）。
有 → `() => (dark() ? SHADOW_MD_DARK : SHADOW_MD_LIGHT)`；
没有 → 只能取一档，记进 [19](19-unreachable.md)，并**优先保证亮色档对**（大部分用户）。

**用在哪**（对应桌面端）：

| 控件 | 该不该有投影 | 用哪个 |
|---|---|---|
| `ContextMenu` | ✅ 应该有，现在没有 | `SHADOW_MD` |
| `Drawer`（右侧设置抽屉） | ✅ 应该有，现在没有 | `SHADOW_DRAWER` |
| `Dialog` | 桌面端 `modal-content` 有 | `SHADOW_MD` |
| Toast | ✅ | `SHADOW_SM` |
| Tooltip | ✅ | `SHADOW_TOOLTIP` |
| 分段控件选中块 | ✅ | `SHADOW_SEGMENT` |
| **消息 / 气泡 / 工具卡 / 卡片** | ❌ **绝对不要** | — |

> 最后一行是最常犯的错：给卡片加投影会让消息流看起来像「十几个浮着的盒子」，
> 而桌面端消息流是**平的**，只有「浮在他上面的东西」才有影子。

---

## 6. 施工步骤

1. `tokens.ts` 加圆角 / 描边 / 投影常量（一次加完，后面逐处引用）；
2. 先改**控件层**（`Card` / `ContextMenu` / `Drawer` / `Badge` / `Banner`）—— 它们是多个屏共用的，
   改完所有引用的地方自动跟着变；
3. 再改**屏内**的圆角（气泡、工具卡、输入容器）；
4. 加投影时**一次只加一处**，拍一张截图确认「浮起来了但不脏」，再加下一处；
5. 全站扫一遍：有没有「不该有投影的地方有投影」（消息、卡片）。

---

## 7. DoD 七问

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | **圆角** | ★ 主体。逐个报：气泡 16/4、工具卡 6、菜单 6/4、卡片 8、输入容器 10 —— **每个都要给实际值 vs 桌面端值** |
| 2 | 字号 | 不适用 |
| 3 | **间距** | ★ 重点。① 气泡内距 = `10 / 14`；② 消息列左缘 = **28**（`20 + 8`），且工具卡与之对齐；③ 卡片内距 8/10/12 三档，补齐 10 |
| 4 | **对齐** | ★ 重点。画出三条基准线：① 消息列左缘 28；② 侧栏与主区的分界（1px）；③ 工具栏文字与图标按钮的垂直中轴。**三条都要在截图里画辅助线核对** |
| 5 | 颜色 | 不适用（描边色见 [02](02-tokens.md)） |
| 6 | 状态 | 悬停时描边变主色（输入框、图标按钮）：现在有没有？没有就是缺口 |
| 7 | 动效 | 不适用（但投影出现/消失要不要动画见 [05](05-motion.md) —— 桌面端弹层入场自带 `scale` + `opacity`，影子跟着走） |

**额外检查**：
- 拿尺子量：同一屏里，两个「8px 间距」看起来是不是一样宽（如果不一样，说明某处写的是 `margin` 而另一处是 `padding` 叠加）；
- 暗色档单独拍一张：投影在深底上要**明显更黑**，否则浮层「浮不起来」。

---

## 8. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 每个圆角各写各的（16 / 14 / 12 / 10 / 8 / 6 / 5 / 4 / 3 / 2） | **已归纳成 7 档常量**（`RADIUS_XS/SM/MD/LG/XL/2XL/BUBBLE` + `RADIUS_BUBBLE_CORNER`） | B1 已落 `tokens.ts`；5 / 3 / 2 三档不单独建常量（用 `RADIUS_XS = 4` 兜底） |
| 2 | `border-color-light`（更弱的分隔线） | **已补**：`border-light`（`#6c6c6c22` / `#ffffff14`） | 两档值从 `theme.scss:195` / `:335` 的 rgba 换成等值 8 位十六进制（nsh 的 8 位写法已验证） |
| 3 | 投影亮暗两档（`.12` / `.5`） | **已对齐**：`shadowMd()` / `shadowDrawer()` 读 `colorScheme()` 现取 | 桌面端靠 CSS 变量自动切，nsh 靠一个响应式 accessor，效果同一个 |
| 4 | `backdrop-filter: blur()` 的光晕（`fog`、`msg-anchor-list`） | 有 `backdropFilter`，但需逐处写 | 见 [10 §7](10-message-list.md) |
| 5 | 徽章三种形状（胶囊 / 小圆角标 / 直角标） | **已补两个**：`Badge` 的 `shape: 'tag' | 'pill'` | 见 §5.3；直角标目前用 `tag` 兑付 |
| 6 | 1px 边框在 125% / 150% 缩放下按 CSS 像素算 | nsh 按逻辑点算，疑同一结果 | **未验证**，真窗口放大截图确认 |
