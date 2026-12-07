# 02 · 颜色 token：桌面端 120+ CSS 变量 → `theme.json`

> **批**：B1（地基）· **落点**：`nsh/theme.json`（唯一色源）、`nsh/src/ui/tokens.ts`（`color()` / `RADIUS`）
>
> 桌面端的色源是 `src/ui/styles/theme.scss`（543 行，亮暗两块 + 9 档预设色板 + 运行期取色器注入）。
> NSH 端的色源是 `nsh/theme.json`（80 行，亮暗两块）。这篇给出完整映射与补齐顺序。

---

## 1. 桌面端的色彩架构（必须先看懂）

桌面端不是「一堆独立的变量」，而是**一棵派生树**。照抄叶子会抄错，必须抄根。

```
brand（品牌基色，默认 #4f46e5）
  ├─ 亮色：--primary      = brand
  │        --primary-hover = mix(brand, #000, 87%)      压暗一档
  │        --primary-soft  = mix(brand, #fff, 8%)       薄涂
  │        --primary-bar   = brand                      标题栏底
  │        --primary-fill  = brand                      实心按钮 / 用户气泡底
  │        --primary-fg    = 对比度更高的前景（黑 or 白，恒 ≥ 4.58:1）
  │        --primary-bar-fg= 同上，针对 bar
  │        --usermsg-selected-bg = mix(brand, #000, 55%) 用户气泡里的选中高亮
  └─ 暗色：--primary      = mix(brand, #fff, 82%)       提亮一档
           --primary-hover = mix(brand, #fff, 66%)
           --primary-soft  = mix(--primary, #1e1e2e, 21%)
           --primary-bar   = mix(--primary, #000, 45%)
           --primary-fill  = mix(--primary, #000, 62%)
           --usermsg-selected-bg = mix(brand, #fff, 45%)
```

派生系数集中在 `theme.scss` 的 `$accent-mix-*` 九个变量里。
**运行期**用户在设置里用取色器选任意颜色时，由 `src/ui/theme/accentPalette.ts` 用同一套系数算出同样的值，
并经 `useAccentColor()` 注入 `<style>`。两边由 `accent-color-contract.test.ts` 逐令牌对拍。

### 1.1 这对 NSH 端意味着什么

nsh 的 `theme.json` **不支持派生函数**（只有 `cssVars` 的静态值表）。
所以：

| 桌面端 | NSH 端 | 结论 |
|---|---|---|
| `--primary` 跟随用户选的 brand | `theme.json` 里 `#4f46e5`；运行期由 `setTheme()` 整份替换（B16） | ✅ 设置里有「主题色」，见 §5.1 |
| `--primary-fg` 按对比度自动选黑/白 | 运行期派生（`onColor()`，与桌面端同一条对比度判定） | ✅ B16 |
| 9 档预设色板（`[data-accent]`） | 9 个预设 + hex 输入（`theme/accent.ts`） | ✅ B16（无原生取色器） |
| `color-mix()` 在样式里现算 | `theme.json` 的 dark 块里**可以**写 `color-mix(...)`（已用了一处） | ✅ 可用，但只能写在 `theme.json` 里 |

> ⚠️ **`theme.json` 的 dark 块里已经有一个 `color-mix`**：
> `"destructive": "color-mix(in srgb, #f38ba8 62%, #000000)"`。
> 这说明 nsh 的颜色解析器接受它。**但 `style` 里的 `var(--x)` 不接受** —— 两者不是一回事。

---

## 2. 全量映射表

「nsh token」列里 **——** 表示当前没有对应物，需要按 §3 新增或按 §4 表示「不做」。

### 2.1 基础面（背景 / 文字 / 描边）

| 桌面端变量 | 亮色 | 暗色 | nsh token | 现状 |
|---|---|---|---|---|
| `--bg-primary` | `#fff` | `#1e1e2e` | `background` | ✅ 一致 |
| `--bg-secondary` | `#f7f7f8` | `#181825` | `secondary` | ✅ 一致（B5 用作待应答卡的外框底） |
| `--card-bg` | `#fafafa` | `#262635` | `card` | ✅ 一致 |
| `--sidebar-bg` | `#f9fafb` | `#242432` | `sidebar`（**B3 已补**，值同桌面端） | ✅ B3 已用在侧栏（`bg-sidebar`） |
| `--input-bg` | `#f1f1f3` | `#313244` | `input` | ✅ 一致（B5 用作输入容器底 / 聚焦变 `background`） |
| `--bg-tertiary` | `= --input-bg` | 同 | `input`（别名） | ✅ |
| `--hover-bg` | `#f0f0f0` | `#313244` | `accent` | ✅ 一致 |
| `--active-bg` | `#e8e8ed` | `#45475a` | `accent-strong` | ✅ 等价（B3 用在「选中会话行 / 组内有当前会话分组头」的底） |
| `--selected-bg` | `#4381ec83` | 同 | **——** | ❌ 缺（语义是「文本选区」，见 §4 第 3 条） |
| `--text-primary` | `#1a1a1a` | `#cdd6f4` | `foreground` | ✅ 一致 |
| `--text-secondary` | `#666` | `#a6adc8` | `muted-foreground` | ✅ 一致 |
| `--text-tertiary` | `#767676` | `#858b9e` | `muted-foreground`（共用） | ⚠️ 三级并成二级，见 §3 第 1 条 |
| `--border-color` | `#e5e5e5` | `#2c2c30` | `border` | ✅ 一致 |
| `--border-color-light` | `rgba(108,108,108,.134)` | `rgba(255,255,255,.08)` | **——** | ❌ 缺（更弱的分隔线） |
| `--icon-color` | `#1f1f1f` | `#fff` | `foreground`（`Icon` 默认） | ✅ 等价 |
| `--tag-bg` | `#e8e8ed` | `#45475a` | **——** | ❌ 缺（标签底，见 §3 第 2 条） |
| `--control-active-bg` | `#ffffff` | `#45475a` | `control-active` | ✅ 已补（B6 接到 `ui/segmented.tsx`） |
| `--scrollbar-thumb` | `#ccc` | `#585b70` | `scrollbar-thumb` | ✅ 已补（滚动条主题仍未接，见 [10 §6](10-message-list.md)） |
| `--toggle-off-bg` | `#ccc` | `#585b70` | `toggle-off` | ✅ 已补（B6，见 §3 第 13 条） |
| `--theme-color` | `#ffffff` | `#000000` | `background` | ✅ 等价 |

### 2.2 气泡与工具卡

| 桌面端变量 | 亮色 | 暗色 | nsh token | 现状 |
|---|---|---|---|---|
| `--assistant-bubble-bg` | `#f1f1f3e5`（**带 alpha**） | `#31324495`（带 alpha） | `assistant-bubble`（B1 已补，值同桌面端） | ✅ **B3 已换到调用点**（`messages.tsx` 助手气泡 `bg-assistant-bubble`），另有 `ui-probe` 用例钉住「8 位 hex 能当类名」 |
| `--tool-bubble-bg` | `#fef9c3` | `#2a2a2a` | `tool` | ✅ 一致 |
| `--btn-bg-primary` / `--primary-fill` | `#4f46e5` | `#454091` | `primary-fill`（B1 已补） | ✅ **B3 已换到调用点**（用户气泡 `bg-primary-fill`；之前用的是 `primary`，暗色偏亮）；暗色档按 `mix(primary,#000,62%)` 落值，见 §3 第 7 条 |
| `--primary-fg` | `#fff`（默认 brand 下） | `#fff` | `primary-foreground` | ✅ 当前值一致（换色会分叉，见 §5） |
| `--primary-fg-opacity` | `#ffffff80`（白 50%） | `#00000080`（**黑 50%**） | `primary-fg-opacity`（B13 已补，值同桌面端） | ✅ 「回到最新」圆钮的底 —— 桌面端还配 `backdrop-filter: blur(4px)`。⚠️ 深色那档是**黑**不是页面色：用不透明 `background` 时碟面与页面同色，根本看不见（见 [10 §5 第 1 条](10-message-list.md)） |

### 2.3 状态色（成功 / 错误 / 警告 / 信息）

桌面端的**关键设计**：每个状态色都有「底色」「文字色」「描边色」三个变体，
因为「同一个红做底色会让白字跌破 AA，做文字色在浅底上又看不清」。

| 桌面端变量 | 亮色 | 暗色 | nsh token | 现状 |
|---|---|---|---|---|
| `--color-success` | `#0fcd55` | `#14b74f` | `success-bright`（B4 已补） | ✅ 改名保留原值（小面积元素用：工具卡 8pt 状态点） |
| `--color-success`（作文字色时） | — | — | `success` = `#2e7d32` / `#a6e3a1` | ⚠️ **值不同**：nsh 的 `success` 是桌面端的 `--color-success-text`，见 §4 第 1 条 |
| `--color-success-bg` | `#dafbe1` | `#1a3a1a` | `success-soft` | ✅ 一致 |
| `--color-success-text` | `#2e7d32` | `#a6e3a1` | `success` | ✅ |
| `--color-error` | `#cf222e` | `#f35b5e` | `error`（B1 已补） | ✅ |
| `--color-error-bg` | `#ffebe9` | `#3a1a1a` | `destructive-soft` | ✅ 一致 |
| `--color-error-border` | `#fecaca` | `#5a2a2a` | `error-border`（B1 已补） | ✅ 错误条描边 |
| `--color-error-text` | `#991b1b` | `#f38ba8` | `error-text`（B1 已补） | ✅ |
| `--color-warning` / `--accent-warn` | `#f59e0b` | `#f9e2af` | `warning` | ✅ 一致 |
| `--color-warning-bg` | `#fffbeb` | `#3a3a1a` | `warning-soft` | ✅ 一致 |
| `--color-warning-text` | `#b45309` | `#f9e2af` | `warning-strong` | ✅ 一致 |
| `--color-info` | `#0969da` | `#89b4fa` | `info`（B1 已补） | ✅ 见 §3 第 8 条 |
| `--color-info-bg` | `#dbeafe` | `#1a2a3a` | `info-soft`（B1 已补） | ✅ |
| `--color-danger` | `#e53e3e` | `#f38ba8` | `danger`（B1 已补） | ✅ 危险**文字**用它，见 §3 第 9 条 |
| `--color-danger-bg` | `#fee2e2` | `#3a1a1a` | `danger-soft`（B1 已补） | ✅ |
| `--color-danger-fill` | `#c0392b` | `color-mix(...)` | `danger-fill`（B1 已补） | ✅ 名字也对了 |

### 2.4 代码与 diff

| 桌面端变量 | 亮色 | 暗色 | nsh token | 现状 |
|---|---|---|---|---|
| `--inline-code-bg` | `#e8e8ed` | `#45475a` | `code` | ✅ |
| `--inline-code-color` | `#642dd1` | `#cba6f7` | `code-foreground` | ✅ |
| `--inline-code-hover-bg` | `#dbdbdb` | `#313244` | **——** | ❌ 缺（可点的行内代码悬停；`styles` 没有悬停通道，**不做**） |
| `--blockquote-bg` | `#f8f9fa` | `#181825` | `blockquote-bg`（B4 已补） | ✅ |
| `--table-header-bg` | `#efeff5` | `#181825` | `table-header-bg`（B4 已补） | ✅ |
| `--table-item-bg` | `#ffffff` | `#383948` | `table-item-bg`（B4 已补） | ✅ |
| `--diff-old-line-bg` | `#fef2f2` | `#2a1515` | `diff-del` | ✅ |
| `--diff-new-line-bg` | `#f0fdf4` | `#152a15` | `diff-add` | ✅ |
| `--diff-old-linenum-bg` | `#fee2e2` | `#3a2020` | **——** | ❌ 缺（行号列底色） |
| `--diff-new-linenum-bg` | `#dcfce7` | `#203a20` | **——** | ❌ 缺 |
| `--diff-old-linenum-color` | `#b91c1c` | `#f38ba8` | **——** | ❌ 缺 |
| `--diff-new-linenum-color` | `#166534` | `#a6e3a1` | **——** | ❌ 缺 |
| `--diff-linenum-color` | `#6b7280` | `#6b7080` | **——** | ❌ 缺 |
| `--code-body-bg` | `#282c34`（不分明暗） | 同 | `code-body-bg`（B4 已补） | ✅ 见 §4 第 4 条 |
| `--code-header-bg` | `#323844` | 同 | `code-header-bg`（B4 已补） | ✅（本端没有自绘头栏，先存着） |
| `--code-body-color` / `--code-header-color` | `#abb2bf` | 同 | `code-body-color` / `code-header-color`（B4 已补） | ✅ |
| `--code-selection-bg` | `#3e4451` | 同 | **——** | ❌ 缺（无选区色通道，同 §4 第 3 条） |

### 2.5 窗口与标题栏

| 桌面端变量 | 亮色 | 暗色 | nsh token | 现状 |
|---|---|---|---|---|
| `--primary-bar` | `= brand` | `#322e69` | `primary-bar`（B1 已补） | ✅ 见 §3 第 7 条 |
| `--primary-bar-fg` | `-on-color(bar)` | 同 | `primary-foreground` | ✅ 当前值一致（本端无色板切换，两者恒等） |
| `--window-bg` | `#f0efef` | `#11111b` | `window-bg`（**B3 已补**） | ✅ B3 把窗口条上提到 `App.tsx` 根，内容区三边 1px 外框 + 这层底色一起落了（[07 §3.2](07-window-shell.md)） |
| `--window-color` | `#222` | `#cdd6f4` | `foreground` | ✅ 等价 |
| `--window-menu-bg` | `#323131` | `#181825` | **——** | ❌ 缺（左侧 100px 竖排菜单，见 [07](07-window-shell.md)） |
| `--window-menu-item-hover` | `#444343` | `#313244` | **——** | ❌ 缺 |
| `--window-menu-inner-bg` | `rgba(0,0,0,.06)` | `rgba(255,255,255,.06)` | **——** | ❌ 缺 |
| `--modal-overlay` | `rgba(0,0,0,.5)` | `rgba(0,0,0,.7)` | `bg-black/30`（抽屉）/ `bg-black/60`（图片预览） | ⚠️ 两处硬编码，见 §3 第 10 条 |

### 2.6 浮层与反馈

| 桌面端变量 | 亮色 | 暗色 | nsh token | 现状 |
|---|---|---|---|---|
| `--tooltip-bg` | `#333` | `#45475a` | `tooltip-bg`（B1 已补） | ✅ |
| `--tooltip-color` | `#fff` | `#f5f5f7` | `tooltip-foreground`（B1 已补） | ✅ |
| `--feedback-bg` | `primary` 6% | `primary` 12% | **——** | ❌ 缺（迭代验证反馈条） |
| `--feedback-border` | `primary` 15% | `primary` 26% | **——** | ❌ 缺 |
| `--focus-ring` | `2px solid primary 65%` | 同 | `focus-ring`（B1 已补，存的是颜色） | ✅ 线宽/样式由控件写 `BORDER_WIDTH_THICK` |
| `--focus-shadow` | `0 0 0 2px primary 15%` | 同 | `focus-shadow`（B1 已补） | ✅ |
| `--shadow-md` | `0 8px 24px rgba(0,0,0,.12)` | `0 12px 32px rgba(0,0,0,.5)` | `shadowMd()`（B1 已补，TS 常量不是 token） | ✅ 见 [04 §4](04-spacing-and-depth.md) |
| `--link-color` | `= primary` | `= primary-hover` | `primary` | ✅ 亮色一致，暗色差一档（见 §5） |
| `--link-color-hover` | `= primary-hover` | `mix(primary-hover,#fff,65%)` | `primary-hover`（B2 已补） | ⚠️ 直接复用 `primary-hover`，暗色档差一档亮 |

### 2.7 终端与 Git（NSH 端不做，仅备查）

`--terminal-bg` `--terminal-header-bg` `--terminal-text` `--terminal-stdout` `--terminal-stderr`
`--terminal-note` `--terminal-text-secondary`、`--git-graph-1..8`、`--xlsx-row-hover` `--xlsx-row-even`、
`--slider-bg` `--slider-text-color` `--toggle-off-bg` `--radio-border-color` `--warn-color`、
`--bg-primary-t` `--primary-fg-opacity`。

→ 全部属于 [19 不可还原清单](19-unreachable.md) 的 C 类。**除了 `--toggle-off-bg` 与 `--slider-bg`**：
设置抽屉里可能有开关/滑块，见 [17](17-settings.md)。

---

## 3. 必须补的 token（按优先级）

顺序就是施工顺序。每条给出「名字 / 两档值 / 用在哪 / 不补会怎样」。

### 第 1 条 · `muted-foreground-weak`（三级文字）

| | 亮 | 暗 |
|---|---|---|
| 值 | `#767676` | `#858b9e` |

- **用在哪**：时间戳、`tool-call-timing`、`result-meta`、`action-time` —— 桌面端所有「比次要文字还弱一档」的地方。
- **不补会怎样**：全部落到 `muted-foreground`。在消息流里「时间」与「正文说明」同色同重，
  一屏十几行时看不出层级，密而不清。
- **注意**：`#767676` 不是随便挑的 —— 它是「白底 4.54:1，刚好过 AA」。不要为了「更淡」往 `#999` 走（3.54:1，不达标）。

### 第 2 条 · `accent-strong`（按下态 / 标签底）

| | 亮 | 暗 |
|---|---|---|
| 值 | `#e8e8ed` | `#45475a` |

- **现状问题**：nsh 的 `accent = #f0f0f0` 对应桌面端 `--hover-bg`（**悬停**底），
  而桌面端还有一档更深的 `--active-bg = #e8e8ed`（**按下**底）与 `--tag-bg = #e8e8ed`（标签底）。
  nsh 把三档并成了一档。
- **用在哪**：按钮按下、选中行的按下态、徽章底、标签底（`inline-interaction-badge` 的 `--tag-bg`）。
- **不补会怎样**：按下的按钮与悬停时一模一样，「按到了没有」只能靠 `activeStyle` 的透明度兜底。

### 第 3 条 · `sidebar`

| | 亮 | 暗 |
|---|---|---|
| 值 | `#f9fafb` | `#242432` |

- **用在哪**：侧栏底色（桌面端 `.chat-sidebar` 的 `background`）。
- **不补会怎样**：nsh 侧栏当时用 `card`。`card` 是 `#fafafa`，与 `sidebar-bg` 的 `#f9fafb` **亮色几乎一样**，
  但暗色档差得多：`card = #262635`，`sidebar = #242432`，比页面底 `#1e1e2e` 亮一档但比 `card` 暗一档。
  当前 nsh 侧栏在深色下比桌面端**亮一档**，侧栏与主区之间没有那条「深度差」。
- **B3 已落地**：`theme.json` 加了 `sidebar` 两档值，侧栏根 `class="bg-sidebar"`（`screens/host/sidebar.tsx`）。
- **现值够用的地方**：设置抽屉的左列（桌面端也用 `--sidebar-bg`），见 [17](17-settings.md)。

### 第 4 条 · `control-active`（分段控件选中底）

| | 亮 | 暗 |
|---|---|---|
| 值 | `#ffffff` | `#45475a` |

- **为什么两档的**方向相反**：亮色档选中项要比轨道（`--input-bg = #f1f1f3`）**更亮**；
  暗色档轨道是 `#313244`，如果选中项还用 `--bg-primary`（`#1e1e2e`）就**更暗**，
  看起来像「被挖空」。桌面端为此专门加了 `--control-active-bg = #45475a`（`theme.scss` 有注释说明）。
- **用在哪**：设置页所有 `segmented-control`、视图 tab（`chat-view-tab.is-active` 的底）。
- **不补会怎样**：暗色档的分段控件看起来是「三个洞」。

### 第 5 条 · `scrollbar-thumb`

| | 亮 | 暗 |
|---|---|---|
| 值 | `#ccc` | `#585b70` |

- **用在哪**：`Scrollbar` 的 `thumbStyle`（每个滚动区各自给，nsh 没有全局滚动条样式）。
- **现状**：nsh 端**完全没设**，滚动条是平台默认的。
- **落地方式**：写一个 `ui/scrollbar.ts` 导出 `THUMB_STYLE`，所有 `Scroll` / `List` 引用它
  （见 [10 §6](10-message-list.md)）。

### 第 6 条 · `assistant-bubble`（带 alpha 的助手气泡底）

| | 亮 | 暗 |
|---|---|---|
| 值 | `#f1f1f3e5` | `#31324495` |

- **为什么不能直接用 `muted`**：`muted` 亮色是 `#f1f1f3`（**不透明**），桌面端是 `#f1f1f3e5`（88% 不透明）。
  在纯白页面底上两者几乎一样；但**气泡叠在工具卡或代码块旁边时**，桌面端能透出一点底色差别。
- **影响面**：小。可以按 [01 §4 第 1 条](01-method.md#4-怎么判断这个差异值不值得改) 判定为「看不出，不改」，
  **但要在 [11](11-message-bubble.md) 的「小差异」里记一笔**。
- **如果决定补**：nsh 的 `theme.json` 接受 8 位十六进制（`overlay` 的 `#00000080` / `bar-close-hover` 的 `#e81123` 都在用），
  所以直接加 `"assistant-bubble": "#f1f1f3e5"` 是可行的 —— **B1 已经这么加了**。

### 第 7 条 · 分清 `primary` 的四个用途（结构问题，不是缺色）

桌面端有 4 个「品牌色」，值相同但**语义不同**：

| 桌面端 | 用在哪 | 暗色档 |
|---|---|---|
| `--primary` | 文字、图标、描边、下划线 | `mix(brand,#fff,82%)` = `#6f67ea` |
| `--primary-fill` | 实心按钮底、用户气泡底 | `mix(primary,#000,62%)` = 更深 |
| `--primary-bar` | 标题栏底 | `mix(primary,#000,45%)` |
| `--primary-hover` | 悬停态 | `mix(brand,#fff,66%)` |

**B1/B2 之前 nsh 只有一个 `primary = #6f67ea`**（= 桌面端的 `--primary` 暗色档）。当时的后果（现已修）：

1. **暗色档的用户气泡**：桌面端用 `--primary-fill`（压暗过，白字对比度够），nsh 用 `primary`（`#6f67ea`，偏亮）。
   白字在 `#6f67ea` 上是 4.6:1（勉强过 AA），在 `--primary-fill` 上更高。**看着就是 nsh 的用户气泡"发亮"。**
2. **暗色档的标题栏**：桌面端 `--primary-bar` 更暗，nsh 用 `primary`，**标题栏明显偏亮**。

→ **已落地**（B1 补 `primary-fill` / `primary-bar`，B2 补 `primary-hover`）：`theme.json` 现有这三个角色，亮色档 fill / bar 等于 `primary`，暗色档按 §1 的系数实算。调用点：

- [11 气泡](11-message-bubble.md)：用户气泡底 `bg-primary` → `bg-primary-fill`（B4 批）
- [07 标题栏](07-window-shell.md)：`bg-primary` → `bg-primary-bar`，悬停底用 `primary-hover`（**B2 已改完**）
- [15 输入区](15-composer.md)：发送按钮底 `bg-primary` → `bg-primary-fill`（B5 批）

暗色档的手算值（brand `#4f46e5`）：

```
primary       = 0.82 * brand + 0.18 * #fff   = #6f67ea   （已有）
primary-fill  = 0.62 * primary + 0.38 * #000 = #454091
primary-bar   = 0.45 * primary + 0.55 * #000 = #322e69
primary-hover = 0.87 * brand + 0.13 * #000   = #453dc7   （亮色，直接 mix brand）
primary-hover = 0.66 * brand + 0.34 * #fff   = #8b85ee   （暗色，注意用的是 brand 不是 primary）
```

> ⚠️ 这三个数**必须与 `accentPalette.ts` 的算法逐通道一致**（不取整后再派生）。
> 上面是按「先算 primary（不取整）→ 再派生」的顺序算的，与 `theme.scss` 的注释一致。
> 2026-12 按 `accentPalette.ts::mixSrgb` + `toHex`（逐通道 `Math.round`）重算过一遍：
> 本文件早先写的 `#452f91` / `#312d66` 是手算笔误（绿通道错），已按实算值修正；
> `nsh/theme.json` 里用的就是 `#454091` / `#322e69`。

### 第 8 条 · `info` / `info-soft`（信息色）

| | 亮 | 暗 |
|---|---|---|
| `info` | `#0969da` | `#89b4fa` |
| `info-soft` | `#dbeafe` | `#1a2a3a` |

- **用在哪**：「正在重试」提示条（`retrying-banner`，蓝调中性）、文件类型图标、部分说明文字的高亮。
- **不补会怎样**：nsh 端现在的「提示条」用 `Banner variant="info"` = `bg-muted`（灰）。
  桌面端重试条是**蓝底蓝字**，与「错误」（红）明确区分；nsh 端灰底与普通提示同形，
  用户分不出「失败了」与「正在重试」。

### 第 9 条 · 状态色命名分叉（结构问题）

nsh 的 `destructive = #c0392b`（亮）其实是桌面端的 `--color-danger-fill`（**实心危险按钮底**）。
而桌面端的 `--color-danger = #e53e3e`（**危险文字/图标**）在 nsh 里没有对应物。

后果：nsh 里所有「危险**文字**」（右键菜单的删除项、错误文字）用的是 `#c0392b` —— 比桌面端深一档。
在浅底上 `#c0392b` 是 5.44:1（更好），但它**不是桌面端的那个颜色**。

→ 补齐方式（二选一，**选后者**）：

- (a) 保持现状，把 `#c0392b` 记成「比桌面端深一档，为了 AA」→ 与桌面端截图一比就能看出来，不行；
- (b) **加 `danger` 角色**（`#e53e3e` / `#f38ba8`）给文字与图标，`destructive` 留给实心按钮底，
  然后删掉 `destructive-soft` 之外的误用。

同理要补 `error`（`#cf222e`）与 `error-soft` = 现有 `destructive-soft`、`error-border`。

> 这条与 [§4 第 1 条](#4-不做或改口径的项) 是同一件事的两面：**先分清命名，再决定值**。

### 第 10 条 · `overlay`（遮罩）

| | 亮 | 暗 |
|---|---|---|
| 值 | `rgba(0,0,0,.5)` | `rgba(0,0,0,.7)` |

- **现状**：nsh 端有两处硬编码 —— `Drawer` 的 `backdropClass="bg-black/30"`、
  图片预览的 `bg-black/60`。桌面端分别是 `--modal-overlay`（50% / 70%）与 `--modal-overlay`。
- **为什么值得补**：暗色档的遮罩要**更深**（70% vs 50%）—— 在深底上 50% 的黑几乎看不出「被遮住了」。
  nsh 端现在两档同值，深色下浮层与背景分不开。
- **落地**：`theme.json` 加 `overlay`（两档不同值），`Drawer` / `Dialog` 用 `style={{ backdropStyle: ... }}`。

### 第 11 条 · `focus-ring` / `focus-shadow`

| | 亮 / 暗 |
|---|---|
| `focus-ring` | `2px solid <primary 65%>` |
| `focus-shadow` | `0 0 0 2px <primary 15%>` |

- **用在哪**：键盘可达性的焦点环（桌面端 `:focus-visible` 统一用它）、输入框聚焦光晕。
- **现状**：nsh 端**没有焦点环**。这是**无障碍缺口**，不只是外观差距：
  `nsh/DESIGN.md` 与技能文档都要求「每个动作都能用键盘做，且有可见焦点」。
- **落地难点**：nsh 的焦点样式要看 `focus-visible:` 类或 `focusStyle`（若有）。
  **先查 `types.d.ts`**，查不到就在 [19](19-unreachable.md) 记一笔并给出替代（如：聚焦项加 1px primary 描边）。

### 第 12 条 · `blockquote` / `table` 三件套（✅ 已落地）

`blockquote-bg`、`table-header-bg`、`table-item-bg`（见 §2.4）。

- **用在哪**：`TextView` 渲染 Markdown 的引用块与表格。
- **结论**：`TextView` 的 `styles.blockquote` / `tableHead` / `tableCell` 都能改（`StyleProp<TextStyle>`），
  所以三个 token 已补、并且已接到 `ui/markdown.ts`（B4）。

### 第 13 条 · `toggle-off`（开关的关闭轨道，✅ B6 已落地）

| | 亮 | 暗 |
|---|---|---|
| 值 | `#cccccc` | `#585b70` |

- **用在哪**：`ui/toggle.tsx` 的轨道（关闭态）。
- **为什么不直接复用 `scrollbar-thumb`**：两者在两档里**值完全一样**（`#ccc` / `#585b70`），
  但一个是「滚动条拇指」、一个是「开关轨道」，将来任何一边调整都会把另一边带歪。
  颜色只有 theme.json 能定，所以加一个新的语义名比偷值便宜。
- **选中态怎么办**：开启时的轨道直接用 `primary`，滑块用 `primary-foreground`（两档都是 `#fff`）——
  不需要额外 token。

---

## 4. 不做或改口径的项

写在这里的意思是：**已经想过，结论是不做**。不要在施工时重新纠结。

### 第 1 条 · 状态色「三档变体」的价值取舍

桌面端每个状态色有 3 个变体（`--color-X` / `-bg` / `-text`），共 15 个变量。
桌面端为此写了一堆注释说明「原先把 `--color-success` 直接当文字色用，白底 1.91:1 几乎不可读」。

nsh 端已经用 `success` / `success-soft` / `warning` / `warning-soft` / `warning-strong` 做到了三档。
**但值的来源是「取桌面端的 text 档做 nsh 的主档」** —— 这是个刻意的口径：

> **nsh 的状态色主档 = 桌面端的 `-text` 档（文字用）**，因为 nsh 里这个 token 主要拿来写字。

所以 `success = #2e7d32`（桌面端 `--color-success-text`）而不是 `#0fcd55`（`--color-success`）。
**这个口径本身没问题，问题是没有 `success-fill` 那样的「实心底」档** —— 见 §3 第 9 条的处理方式。

### 第 2 条 · 9 档预设色板（`[data-accent]`）

**B16 已做**（不再是 C 类）：机制与桌面端不同 —— 桌面端用 SCSS 的 `@each` 构建期算死 9 档、
运行期只切一个属性；nsh 用 `setTheme()` 交一份**全量**主题（`BASE_THEME` 由
`scripts/gen-theme.mjs` 从 theme.json 生成）+ 运行期派生的 8 个品牌 token（`theme/accent.ts`）。
→ 设置页那一侧见 [17 §5 第 4 条](17-settings.md)。

### 第 3 条 · `--selected-bg`（文本选区）

`#4381ec83` 是**文本选中**的底色（`::selection`）。nsh 的 `TextView` 有选区，但底色由框架定。
→ 先查 `TextView` 的 `styles` 有没有 selection 相关字段。没有 → [19](19-unreachable.md)。

⚠️ 注意别与 `--usermsg-selected-bg` 搞混：那个是**用户气泡内**的选区色（`mix(brand,#000,55%)`），
因为气泡底已经是品牌色，用 `#4381ec83` 看不清。

### 第 4 条 · 代码块配色（`--code-*`）

桌面端的代码块底色 **不分明暗**（永远是深色 `#282c34`，因为有 Monaco 与主题切换）。
**已定（B4）**：照桌面端做 —— 亮暗两档同值，补 4 个 token
（`code-body-bg` / `code-body-color` / `code-header-bg` / `code-header-color`），
接在 `ui/markdown.ts` 的 `codeBlock` / `codeBlockCode` 上。
本端没有自绘的代码块头栏，所以 `code-header-*` 当前**无消费者**，先存着（将来真要自绘头栏时不至于再改一次 theme.json）。

### 第 5 条 · 终端与 Git 的 20+ 个 token

C 类，见 §2.7。

---

## 5. 已知的结构性限制（会给未来的改造挖坑）

### 5.1 自定义主题色（B16 已解）

用户选了别的 brand 色，桌面端整套派生令牌都会变（`accentPalette.ts` 运行期注入）。
nsh 端 `theme.json` 是静态的 —— 当时的结论是「主题色一变，所有派生色都不对」。

**B16 落地的是当时的方案 B**：nsh 8.1 有 `setTheme(theme | null)`（整份替换，文档原话
「in place of `nsh.json`'s `theme`」），所以 `theme/accent.ts` 先拿 `BASE_THEME` 全量、再叠
8 个派生 token（`primary` / `primary-foreground` / `primary-hover` / `primary-soft` / `primary-fill` /
`primary-bar` / `focus-ring` / `focus-shadow`）。

⚠️ **必须全量**：只传 `{ light: { primary } }` 时，theme.json 里其余自定义 token（`card` / `sidebar` /
`tool` / `assistant-bubble` …）会一起掉回 shadcn 默认值（探针实测：`card` 从 `#fafafa` 变 `#ffffff`）。
所以 `BASE_THEME` 是生成文件（`node scripts/gen-theme.mjs`，门禁跑 `--check` 防漂移）。

### 5.2 `--primary-fg` 恒白（B16 已解）

桌面端 `--primary-fg = -on-color(fill)`：品牌色浅（黄、青）时自动转黑字，恒 ≥ 4.58:1。
B16 之前 nsh 写死 `primary-foreground = #ffffff`。

现在 `theme/accent.ts::onColor()` 镜了同一条对比度判定（白 / `#1a1a1a` 里取高者），
且**默认色算出来必须等于 theme.json 里那 16 个值**（单测对拍，含两档）。

### 5.3 没有「三级文字」导致的信息密度问题

见 §3 第 1 条。这不是视觉小事：桌面端聊天区一屏有 4 档文字（正文 / 次要 / 三级 / 主色），
nsh 只有 3 档。**所有「元信息」挤在同一档**是「看久了累」的直接原因之一。

### 5.4 遮罩只有一档

见 §3 第 10 条。

---

## 6. DoD 七问（本篇的验收）

改完 token 后逐条回答：

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | **圆角** | 本篇不改圆角（见 [04](04-spacing-and-depth.md)）；确认 `radius` 没被动过 |
| 2 | **字号** | 本篇不改字号（见 [03](03-typography.md)）；确认没顺手加 `fontSize` |
| 3 | **间距** | 本篇不改间距；确认没顺手加 padding |
| 4 | **对齐** | 不适用 |
| 5 | **颜色** | ★ 主体。逐条走 §2 表中「❌ 缺」与「⚠️ 不同」的项，每项报「亮 `#xxx` / 暗 `#xxx`，与 `theme.scss:N` 一致」。**亮暗两档都要报**（`appearance` 走设置 → 外观 → 深色 → 保存） |
| 6 | **状态** | 补了 `accent-strong` 后，逐个控件确认「悬停」与「按下」能分辨：按钮、会话行、菜单项、设置导航 |
| 7 | **动效** | 不适用 |

**额外检查（本篇特有）**：
- `nsh build` 没有报「未知 class」（新增 token 会新增类名，拼错只有 build 报）；
- 所有新 token 在 `nsh/src/ui/tokens.ts` 的 `ColorToken` 类型里能用（`token('新名字')` 不报错）。

---

## 7. 小差异（改了也还是不一样的地方）

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 助手气泡底 `#f1f1f3e5`（88% 不透明） | `muted = #f1f1f3`（不透明） | 见 §3 第 6 条。**B1 已加 `assistant-bubble` 角色**（两档值已入 `theme.json`），调用点随 [11](11-message-bubble.md) 换过去 |
| 2 | 三级文字 `#767676` / `#858b9e` | 与二级共用 `muted-foreground` | **B1 已加 `muted-foreground-weak`**；调用点（时间戳 / `tool-call-timing` / `result-meta`）随 B3／B4 逐处换 |
| 3 | `--selected-bg` 文本选区色 | 框架默认 | 见 §4 第 3 条 |
| 4 | 主题色 9 档 + 任意取色器 | 9 档 + hex 输入（B16；无原生取色器） | 取色器没有等价控件；见 [17 §5 第 4 条](17-settings.md) |
| 5 | `--primary-fg` 自动选黑/白 | 恒白 | 见 §5.2，当前 brand 下无影响 |
| 6 | 遮罩亮 50% / 暗 70% 两档 | 两处硬编码（30% / 60%），不分亮暗 | **B1 已加 `overlay`（`#00000080` / `#000000b3`）**，`Drawer` 已改用它；图片预览那处随 [18](18-overlays.md) |
| 7 | 桌面端 `--code-*` 十件套 | 未定义 | 见 §4 第 4 条，等 [13](13-markdown-and-code.md) 定 |
| 8 | 终端 / Git / xlsx 共 20+ token | 无 | C 类，见 [19](19-unreachable.md) |
