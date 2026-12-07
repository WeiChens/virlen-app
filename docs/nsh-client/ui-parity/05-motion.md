# 05 · 动效：55 个 keyframes 与全套 transition 的对应

> **批**：B1（地基）· **落点**：`nsh/src/ui/motion.ts`、`nsh/theme.json`（若放时长令牌）
>
> 桌面端有 **55 个 `@keyframes`** 与几百条 `transition`。这篇把它们编成一张可以照着查的表，
> 并给出「NC nsh 里怎么表达」的判定规则。
>
> ⚠️ 这是**最容易做成「看起来在动、但节奏不对」**的一块。时长差 50ms 人眼就能感觉出「这个应用很迟钝」。

---

## 1. 四个判定规则（先记这四条）

### 规则 1 · nsh 的动效工具箱只有三件

| 工具 | 能力 | 用于 |
|---|---|---|
| **`transition` 等价物**（状态样式 / `motion` 的单个通道） | 属性从 A 变到 B，一次 | 悬停变色、按下缩放、展开箭头旋转 |
| **`AnimatedValue.keyframes()`** | 沿线走一串关键帧，可循环 | 呼吸、闪烁、涟漪、波形 |
| **`createMotion({ enter })`** | 挂载时播放入场 | 卡片/提示条出现 |

三者都**尊重系统的「减少动效」**（`createMotion` 默认尊重；`reduceMotion()` 用来显式挡掉手写的）；
`nsh/DESIGN.md` §5 已定：**任何地方不许写 `ignoreReduceMotion: true`**。

### 规则 2 · 时长只有五档

桌面端的时长集中在这些值（扫全仓得到）：

| 时长 | 语义 | 典型用途 |
|---|---|---|
| **0.1s / 100ms** | 「立刻」 | 菜单项悬停底、下拉项 hover |
| **0.12s / 120ms** | **最快的一档** | 图标按钮背景、清除键、关闭键 |
| **0.15s** | **最常用** | 几乎全部的悬停变色、按钮透明度、tooltip 淡入 |
| **0.2s / 0.22s** | 「有东西在变形状」 | 抽屉滑入、tab 下划线、圆点颜色、modal 遮罩 |
| **0.3s** | 「大的位置变化」 | modal 内容 `slideUp`、侧栏拖宽结束后、下拉面板 |

**小于 100ms 的只有 `0.1s`；大于 0.3s 的只有三处**（欢迎页 logo 0.5s、setup 流程 0.45/0.55s、
`tokenStatsSlideIn` 0.35s）。**日常 UI 的动效全部落在 100–300ms 之间。**

### 规则 3 · 曲线只有四种

| 曲线 | 用在哪 |
|---|---|
| **`ease`（默认）** | 淡入淡出、颜色过渡（绝大多数） |
| **`ease-out`** | 入场（元素「落位」） |
| **`ease-in-out`** | 呼吸 / 循环动画（`reasoningAnim`、`dotPulse`、`workingWaveChar`） |
| **`cubic-bezier(0.16, 1, 0.3, 1)`** | **弹层入场**（`context-menu`、`search-panel`）：快速起步后长尾收敛 |

⚠️ **注意 `cubic-bezier(0.16, 1, 0.3, 1)` 这一条**：它是「弹出感」的关键。
nsh 的 `createMotion` 接 `easing` 字符串（`'easeOut'` 等）还是贝塞尔数组，**先查类型**。
只能写字符串时，用 `easeOut` 近似 —— 差别是「回弹一点」vs「直接减速」，肉眼可辨但可接受，记进小差异。

### 规则 4 · 什么**不**该有动效

桌面端明确不给动画的三处（照抄，别好心加）：

1. **消息列表的每一行**：`message-list` 用虚拟滚动，单元格会回收。行入场动画会在往回滚时重播。
   （`.message-bubble { animation: fadeIn .2s }` 是给**非虚拟列表**的移动端用的；
   桌面端聊天列表**没有**这一条 —— 见 [10 §4](10-message-list.md)。）
2. **工具卡展开/收起**：高度是任意长度的 Markdown，没有固定高度可插值。
3. **流式正文追加**：每帧都在变，动画只会抖。

---

## 2. 全量 keyframes 表（55 个）

`🔴` = NSH 端**必须要**（用户天天看得到）· `🟡` = 值得做（特定场景）· `⚪` = 不做（C 类功能）

| # | 名称 | 时长 / 曲线 | 做什么 | 用在哪 | 判定 |
|---|---|---|---|---|---|
| 1 | `reasoningAnim` | 1.5s / 无限 | 竖线透明度 1→0.4→1 + 色变 | 思考块左侧竖线 | ✅ **已做**（`PULSE_KEYFRAMES`） |
| 2 | `workingWaveChar` | 0.7s / ease-in-out / 无限 | 单字上下呼吸（相位错开 0.08s） | 输入区上方「AI 正在…」波浪字 | 🔴 见 [15 §4](15-composer.md) |
| 3 | `workingIndicatorIn` | 0.18s / ease-out | 淡入 + 上移 | 同上，出现时 | 🔴 |
| 4 | `fadeIn` | 0.2s / ease | 透明度 0→1 + 上移 8px | 气泡入场（非虚拟列表场景）、错误条、todo 提示 | 🟡 |
| 5 | `fadeOut` | 0.15s / ease | 透明度 1→0 | 设置遮罩关闭 | 🟡 见 [18 §3](18-overlays.md) |
| 6 | `slideIn` | 0.2s / ease | 从右平移 120px + 淡入 | 设置抽屉 | 🔴 `Sheet` 自带，见 [18](18-overlays.md) |
| 7 | `slideOut` | 0.2s / ease | 反向 | 同上 | 🔴 同上 |
| 8 | `slideUp` | 0.3s / ease | 上移 30px + 淡入 | `modal-content` | 🔴 `Dialog` 自带 `slide` 入场 |
| 9 | `context-menu-pop-in` | 0.13s / cubic-bezier(.16,1,.3,1) | 从鼠标点 `scale(.3)` 长到 1 | 右键菜单 | 🔴 `ContextMenu` 自带，见 [18](18-overlays.md) |
| 10 | `selectFadeIn` | 0.15s / ease | 上移 4px + 淡入 | 下拉面板 | 🟡 |
| 11 | `dropdownUp` / `agentDropdownUp` / `quickInputUp` | 0.15s / ease | 上移 6px + 淡入 | 输入区的各种向上弹层 | 🟡 |
| 12 | `tooltipFadeIn` | 0.15s / ease | 淡入 | tooltip | 🟡 nsh 有没有 Tooltip 见 [18 §6](18-overlays.md) |
| 13 | `toast-show-anim` | 0.3s | （已注释掉，现用 `scaleX` 过渡） | toast | ⚪ |
| 14 | `dotPulse` | 1.5s / ease-in-out / 无限 | 圆点 scale 1→0.85 + 透明度 1→0.6 | 侧栏会话行「在忙」蓝点 | 🔴 见 [08 §4](08-sidebar.md) |
| 15 | `ringRipple` | 1.5s / ease-out / 无限 | 圆环 scale .8→1.3 + 透明度 .6→0 | 同上，涟漪 | 🔴 |
| 16 | `phoneDotPulse` | 1.5s / ease-in-out / 无限 | 透明度 1→0.35 | 标题栏手机控制状态点 | 🟡 见 [07](07-window-shell.md) |
| 17 | `pulse` | 1s / 无限 | scale 1→1.2 + 旋转 180°→-90° + 圆→方 | **工具卡 pending 状态点** | 🔴 见 [14 §4](14-tool-cards.md) |
| 18 | `retrying-spin` | 0.8s / linear / 无限 | 旋转 360° | 「正在重试」条的小转圈 | 🔴 见 [10 §5](10-message-list.md) |
| 19 | `msg-jump-spin` | 0.7s / linear / 无限 | 旋转 360° | 消息锚点「定位中」 | 🟡 |
| 20 | `searchSpin` | 0.7s / linear / 无限 | 旋转 360° | 检索分页加载 | 🟡 |
| 21 | `btn-spin` | 0.6s / linear / 无限 | 旋转 360° | setup 流程按钮 loading | ⚪ |
| 22 | `wfp-spin` / `plaza-spin` / `todo-status-spin` / `image-ocr-spin` / `tokenStatsSpin` | 0.7–1s / linear | 旋转 | 各自页面 | ⚪ C 类 |
| 23 | `effortWave` | 1.5s / 3.2s linear / 无限 | 液面荡漾（两层反向） | 推理强度圆球 | 🟡 见 [09](09-chat-header.md)（nsh 用按钮组代替） |
| 24 | `effortPopoverUp` | 0.15s / ease | 上移 + 淡入 | 同上弹层 | ⚪ |
| 25 | `voice-wave` | 0.9s / ease-in-out / 无限 | 三条竖线错峰 scaleY .3→1 | 语音输入按钮（录音中） | ⚪ **nsh 无语音输入** |
| 26 | `voice-pulse` | 1.2s / ease-in-out / 无限 | 红色 box-shadow 扩散 | 同上 | ⚪ |
| 27 | `blink` | 1.2s / 无限 | 透明度 1→0→1 | **流式输出的光标**（`.cursor-blink`） | 🔴 见 [12 §4](12-reasoning-and-stream.md) |
| 28 | `welcome-logo-show` | 0.5s / ease-in-out | scale .8→1.1→1 + 淡入 | 欢迎页 logo 入场 | 🔴 见 [09 §5](09-chat-header.md) |
| 29 | `stepSlideUp` | 0.45s / 0.55s / cubic-bezier(.16,1,.3,1) | 上移 12px + 淡入 | 首次引导流程 | ⚪ 见 [19](19-unreachable.md) |
| 30 | `modalSlideIn` | 0.22s | — | 某个弹窗（与 `slideUp` 重复） | 🟡 |
| 31 | `expandIn` | 0.15s | 淡入 | 通用展开 | 🟡 |
| 32 | `summaryDrawerFadeIn` / `summaryDrawerSlideIn` | 0.2s | 摘要抽屉 | 摘要卡详情 | 🟡 见 [14](14-tool-cards.md) |
| 33 | `tokenStatsFadeIn` / `tokenStatsSlideIn` | 0.25s / 0.3s | token 统计抽屉 | 统计页 | ⚪ |
| 34 | `git-entry-breathing` | 2s / 无限 | 透明度呼吸 | 有未提交改动时的 git 图标 | ⚪ |
| 35 | `pendingSwitcherIn` | 0.15s | 上移 + 淡入 | 「N 个待回答」切换器 | 🟡 |
| 36 | `todo-title-marquee` | 8s / linear / 无限 | 超长标题横向滚动 | 标题栏任务清单 | ⚪ |
| 37 | `msg-search-highlight` | 0.3s（一次性） | 命中段底色闪一下 | 检索跳转落地 | 🟡 见 [10 §6](10-message-list.md) |
| 38 | `md-image-appear` | 0.3s | 图片淡入 | Markdown 里的图片 | 🟡 见 [13](13-markdown-and-code.md) |
| 39 | `kb-skeleton-shimmer` | 1.4s / linear / 无限 | 骨架屏流光 | 知识库加载 | ⚪ |
| 40 | `compacting-anim` | ? | 压缩中 | 压缩面板 | 🟡 见 [09](09-chat-header.md) |
| 41 | `browser-progress` | ? | 浏览器加载条 | 内嵌浏览器 | ⚪ |
| 42 | `phone-control-fade` / `-pop` / `-pulse` | — | 手机控制面板 | 设置里的手机控制 | ⚪ nsh 无此面板 |
| 43 | `trajectory-pulse` | — | 轨迹时间轴 | 轨迹视图 | ⚪ |
| 44 | `pathAutoUp` | 0.15s | 上移 6px | 路径补全下拉 | 🟡 见 [15](15-composer.md) |
| 45 | `goal-slide-in` | 0.1s | 从下移入 | 迭代目标输入行 | ⚪ |
| 46 | `searchOverlayIn` / `searchPanelIn` | 0.16s / 0.18s | 遮罩淡入 / 面板下移 10px + scale .99 | 检索弹窗 | 🔴 见 [18](18-overlays.md) |
| 47 | `git-*`（多组） | — | Git 面板 | ⚪ |
| 48 | 其余（`xlsx`、`skill-plaza` 等） | — | 各自页面 | ⚪ |

> **统计**：55 个里 NSH 端**必须做 10 个**（🔴），值得做约 15 个（🟡），其余 30 个不做（⚪）。

---

## 3. 必须做的 10 个（🔴）的落地方案

### 3.1 已完成的样板：`reasoningAnim` → 思考块竖线

```ts
// nsh/src/ui/motion.ts（现成）
export const PULSE_MS = 1500
export const PULSE_KEYFRAMES = [
  { offset: 0, value: 1 },
  { offset: 0.5, value: 0.3 },
  { offset: 1, value: 1 },
]
```

```tsx
// nsh/src/screens/host/messages.tsx（现成）
const pulse = createAnimatedValue(1)
let blinking = false
effect(() => {
  if (!props.thinking()) { blinking = false; pulse.set(1); return }
  if (blinking || reduceMotion()) return
  blinking = true
  void pulse.keyframes(PULSE_KEYFRAMES, { duration: PULSE_MS, iterations: 'infinite' })
})
```

**这个写法就是模板**，其余循环动效照抄：

1. `createAnimatedValue(静止值)` 建一次（组件体只跑一次）；
2. `effect` 里判断「该不该动」，不该动就 `set(静止值)` 停下；
3. `let 已启动 = false` 防止重复启动（`keyframes` 一旦挂上就一直跑）；
4. `reduceMotion()` 时**不启动**（而不是启动后立刻停 —— 后者会闪一下）。

⚠️ 桌面端 `reasoningAnim` 除了透明度，还**同时改颜色**（主色 ↔ 次要色）。
nsh 端只改了透明度，颜色靠 `thinking()` 直接切换。这个简化**可以接受**（记进小差异）：
nsh 的 `keyframes` 只能动一个数值通道，颜色要动得再建一个 `AnimatedValue` 绑到 `backgroundColor`。

### 3.2 波浪字「工作中」（`workingWaveChar` + `workingIndicatorIn`）

**这是最值得做的一个** —— 它是「AI 正在干活」的唯一动态信号。

桌面端做法：把文案拆成单字，每字一个 `<span>`，`animation-delay: calc((i - n) * 0.08s)`，
动画是 `translateY` 上下呼吸。

nsh 里怎么做：**逐字一个 `Text`，每个绑一个 `AnimatedValue` 跑同一组 keyframes，相位用起始偏移。**

```tsx
// 示意：nsh 的近似做法（详见 15-composer.md §4）
const CHARS = Array.from(text)                   // Array.from 处理 emoji 代理对
const WAVE_STEP = 80                             // 每字错开 80ms（桌面端 0.08s）
const WAVE_DURATION = 700                        // 0.7s 一个来回
// 每个字：createAnimatedValue(0)，然后 keyframes([3, -3, 3] 之类) 循环
```

**难点**：nsh 的 `keyframes` 没有 `animation-delay` 参数，但有 `delay` 选项吗 —— **先查 `KeyframeTiming` 类型**。
- 有 `delay` → 每字传 `delay: i * WAVE_STEP`。
- 没有 → 用 `timing()` 先等 `i * WAVE_STEP` 再启动，或干脆**整段一起呼吸**（放弃相位差）。

⚠️ 如果只能「整段一起呼吸」，那就**不做波浪**，改成「整行透明度呼吸」——
相位是波浪字的全部意义，没有相位差的上下浮动看起来像坏了。

### 3.3 侧栏「在忙」蓝点（`dotPulse` + `ringRipple`）

两个动画叠在同一个 14×14 盒子上：

```
::before  → 6×6 圆点，scale 1→0.85 + opacity 1→0.6，1.5s ease-in-out 无限
::after   → 14×14 圆环边框，scale .8→1.3 + opacity .6→0，1.5s ease-out 无限
```

nsh 里没有伪元素，要落成**两个真实 `View`**，各绑一个 `AnimatedValue`（一个动 `scale`+`opacity`，
一个动 `scale`+`opacity`）。
⚠️ 一个 `createMotion` 能带动多个通道（`scale` / `opacity` 都在 `Motion` 里），
所以第一个用 `createMotion` 的通道，第二个需要另一个实例。**两个值不能是同一个**（节奏不一样：一条 `ease-in-out`，一条 `ease-out`）。

### 3.4 工具卡 pending 圆点（`pulse`）

桌面端这个动画很花：`scale 1→1.2` + `rotate 180deg → -90deg` + `border-radius 50% → 20%`，
1s 无限。**三通道同时动**。

nsh 的 `createMotion` 有 `rotate` / `scale` 通道，`borderRadius` 不在通道里。
- 简化 A：只动 `scale` + `opacity`（圆点呼吸）；
- 简化 B：只动 `rotate`（方块转）；
- **建议 A**：pending 状态下「有个东西在动」就够了，形状变化在 8px 的元素上看不出来。

### 3.5 流式光标（`blink`）

桌面端 `.cursor-blink`：`7×20` 的块，主色，`animation: blink 1.2s infinite`
（`opacity 1 → 0` 在 40%–60% 区间，即**它不是均匀闪烁，而是"亮一会儿、快速灭掉、再亮"**）。

nsh：一个 `View` + `AnimatedValue(1)` 跑 `[1, 1, 0, 0, 1]` 五帧，1.2s 无限。
只在 `streaming()` 时为真才挂。

### 3.6 其余 5 个

| 动画 | 落地方案 |
|---|---|
| `welcome-logo-show` | 欢迎态 logo 用 `createMotion({ enter: { keyframes: { opacity: [0,1], scale: [0.8, 1.1, 1] }, duration: 500 } })` |
| `retrying-spin` | 转圈：`rotate` 通道 + `iterations: 'infinite'`，一条 `border` 一边透明的技巧在 nsh 里**没有** → 用**旋转的图标**（`Icon name="refresh"` 之类）替代，或者用一个 12×12 的 `View` 画成三段弧（不可行）→ 用图标 |
| `searchSpin` | 同上 |
| `searchOverlayIn` / `searchPanelIn` | `Sheet` / `Dialog` 自带；检索面板如果做成主区一个屏（现状就是），就没有「浮层入场」这件事 —— 见 [18 §5](18-overlays.md) |
| `dotPulse` | 见 3.3 |

---

## 4. transition 的对应（非 keyframes）

桌面端几百条 `transition` 归纳成 6 类：

| 类 | 桌面端 | nsh 表达 | 备注 |
|---|---|---|---|
| **悬停变色** | `transition: background .15s` | `hoverStyle={{ backgroundColor }}` | nsh 的状态样式**自带动画**还是瞬变？**先测**：瞬变就够用（150ms 与瞬变在悬停底色上几乎无感），但要在小差异里记 |
| **按下反馈** | `:active { opacity: .8 }` | `activeStyle={{ opacity: 0.82 }}` | ✅ 已有 |
| **按钮缩放** | `transform: scale(.985)` | `createAnimatedValue` + `Animated.timing`（90ms / 120ms） | ✅ 已有（`Button`） |
| **抽屉 / tab 位置** | `transform: translateX(...)` + `transition .2s` | 框架原生（`Tabs` 的指示器弹簧、`Sheet` 滑入） | ✅ 已有 |
| **颜色渐变（keyframes）** | `transition: stop-color .3s` | `AnimatedValue` + `backgroundColor` 绑定 | 只用于环形进度变色 |
| **宽度 / 高度** | `transition: width .25s`（侧栏） | **不做动画**（拖宽是逐帧跟手） | 见下 |

⚠️ **侧栏拖宽的 0.25s transition**：桌面端在 `collapsed` 切换时用 `transition: width .25s ease`；
拖动时加 `.no-transition` 类关掉。nsh 端侧栏收起走 `ResizablePanel` 的 `visible={false}`，
**没有宽度动画**（`08 §8.13`）—— 这个是接受的偏差，记进 [08](08-sidebar.md)。

---

## 5. 落地方案：把令牌写进 `motion.ts`

**现状**（`nsh/src/ui/motion.ts` 43 行）：只有 `enterMotion()` / `expandMotion()` / `PULSE_MS` / `PULSE_KEYFRAMES`。

**要加**（按上面 §3 的需求）：

```ts
// nsh/src/ui/motion.ts 追加

/** 时长令牌（桌面端 transition 的五档，见 05-motion.md §1 规则 2）。 */
export const DURATION = {
  instant: 100,   // 菜单项悬停
  fast: 120,      // 图标按钮
  base: 150,      // 绝大多数悬停 / 淡入
  shape: 200,     // 形状变化、抽屉、tab
  large: 300,     // 大的位移（modal 内容）
} as const

/** 弹层入场曲线（桌面端 cubic-bezier(.16,1,.3,1)）。 */
export const EASING_POP = 'easeOut'   // ⚠️ 若 nsh 支持贝塞尔数组，换成 [0.16, 1, 0.3, 1]

/** 呼吸（透明度 1 → 0.3 → 1），1500ms。已用于思考块竖线。 */
export const PULSE_MS = 1500
export const PULSE_KEYFRAMES = [
  { offset: 0, value: 1 },
  { offset: 0.5, value: 0.3 },
  { offset: 1, value: 1 },
]

/** 「在忙」蓝点：圆点缩放 + 淡出（1.5s ease-in-out 无限）。 */
export const DOT_PULSE_MS = 1500
export const DOT_PULSE_SCALE = [
  { offset: 0, value: 1 },
  { offset: 0.5, value: 0.85 },
  { offset: 1, value: 1 },
]
export const DOT_PULSE_OPACITY = [
  { offset: 0, value: 1 },
  { offset: 0.5, value: 0.6 },
  { offset: 1, value: 1 },
]

/** 涟漪环（scale .8 → 1.3，透明度 .6 → 0，1.5s ease-out 无限）。**注意：终点要回到起点才能循环**。 */
export const RIPPLE_MS = 1500
export const RIPPLE_SCALE = [
  { offset: 0, value: 0.8 },
  { offset: 1, value: 1.3 },
]
export const RIPPLE_OPACITY = [
  { offset: 0, value: 0.6 },
  { offset: 1, value: 0 },
]

/** 波浪字（每字错开 80ms，0.7s 一个来回）。 */
export const WAVE_MS = 700
export const WAVE_STEP_MS = 80
export const WAVE_KEYFRAMES = [
  { offset: 0, value: 0 },
  { offset: 0.5, value: -6 },
  { offset: 1, value: 0 },
]

/** 流式光标（亮 → 快速灭 → 亮，1.2s）。 */
export const BLINK_MS = 1200
export const BLINK_KEYFRAMES = [
  { offset: 0, value: 1 },
  { offset: 0.4, value: 1 },
  { offset: 0.5, value: 0 },
  { offset: 0.6, value: 0 },
  { offset: 1, value: 1 },
]

/** 一次性旋转（加载指示用，0.8s linear 无限）。 */
export const SPIN_MS = 800
```

⚠️ **`RIPPLE_*` 的循环陷阱**：桌面端的 `ringRipple` 是 `0% scale(.8) opacity(.6)` → `100% scale(1.3) opacity(0)`，
靠 `infinite` 重播。**nsh 的 `keyframes` 循环时会从最后一帧"跳"回第一帧**，
如果终点与起点不一样，会看到一次「啪」的跳变 —— 桌面端也有这个跳变（因为 opacity 从 0 跳回 .6），
但那恰好是「涟漪扩散后消失再出现」的预期效果。**保持原样即可，不要自作聪明把它改成往返。**

---

## 6. 减动效（reduce motion）

三道保险，缺一不可：

1. `createMotion` 默认尊重系统设置（值直接落终点）；
2. `keyframes` / `timing` **不会**自动尊重 —— 调用方必须 `if (reduceMotion()) return`；
3. **静态形态必须仍然可见**。思考块的竖线在减动效时是一条**静止的主色竖线**（`opacity: 0.4` 那份），
   不是一个「消失了」的元素。

> 桌面端 `App.css:530` 那段 `@media (prefers-reduced-motion: reduce)` 把**所有**动画压到 0.01ms，
> 并且注释写明「已核查：没有任何元素靠动画才能可见」。nsh 端改造时**每加一个循环动画都要过这一问**：
> 关掉动画后，这个元素还在吗？

---

## 7. DoD 七问

| # | 问题 | 怎么答 |
|---|---|---|
| 1–4 | 圆角 / 字号 / 间距 / 对齐 | 不适用 |
| 5 | 颜色 | 循环动画若改颜色（如涟漪、工具点），亮暗两档都要报 |
| 6 | 状态 | 每个动画的**进 / 出**两种状态都要有：① 开始（是否突然出现？桌面端有些有淡入）；② 结束（是淡出还是硬切？桌面端多数是硬切） |
| 7 | **动效** | ★ 主体。逐个报：**有没有 / 多长 / 什么曲线 / 无限还是单次 / 减动效时什么样**。五项都答不全等于没验 |

**验证手法**：
- 时长与曲线**只能靠真窗口看**（无头 runner 不渲染动画）；
- 想量化时长时：录屏 + 逐帧数（30fps 一帧 33ms，能分辨 100 / 150 / 200ms）；
- 循环动画要**盯 5 秒**：有没有跳变、有没有越跑越慢、CPU 有没有飙（nsh 的 keyframes 在 UI 线程算，不该占 JS）。

---

## 8. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | `reasoningAnim` 同时动透明度与颜色 | 只动透明度，颜色直接切 | `keyframes` 只能动一个数值通道；色差在 1.5s 里看不出来 |
| 2 | `cubic-bezier(.16,1,.3,1)` | **已逐字对齐**：nsh 的 `Easing` 直接收 `[x1,y1,x2,y2]` | 令牌是 `motion.ts` 的 `EASING.pop`（B0 摸底查到的，原先担心只能用 `easeOut`） |
| 3 | 波浪字逐字相位差 0.08s | **已能做**：`KeyframeTiming.delay` 存在，每字 `delay: i * WAVE_STEP_MS` | 令牌是 `motion.ts` 的 `WAVE_*` / `waveTiming(i)`（不必退化成整行呼吸） |
| 4 | 工具点 `pulse` 三通道（scale + rotate + 圆→方） | 只做 scale + opacity | 8px 元素上的形状变化看不出来 |
| 5 | 转圈（border 一边透明的技巧） | 旋转一个图标 | nsh 没有「三边实一边虚的圆」 |
| 6 | 侧栏收起 `width .25s` | 无动画（直接收起） | `ResizablePanel` 的 `visible` 不支持宽度过渡，`08 §8.13` |
| 7 | 55 个 keyframes | 做 10 个 | C 类功能不需要（终端、Git、浏览器、语音、引导流程……） |
| 8 | 全局 `@media (prefers-reduced-motion)` 一把压掉 | 逐个调用点判断 | nsh 没有全局动画开关；靠 `ui/motion.ts` 的约定 |
