# Virlen NSH · 设计系统（DESIGN.md）

> M7 的产出物之一。它回答三件事：**有哪些颜色/字号/间距**、**控件长什么样**、**什么该动、什么不该动**。
> 动手改 UI 之前先读这里；要加一个新外观，先在这里加一行，再去 `src/ui/` 实现。

一期只有中文文案，全部集中在 [`src/domain/copy.ts`](src/domain/copy.ts)（二期接 `nsh/i18n` 只换数据源）。

> **本文写「现在是什么样」**。要和 Tauri 桌面端做到像素级一致的目标状态、施工顺序与逐项差异，
> 见 [**UI 1:1 还原施工手册**](../docs/nsh-client/ui-parity/00-index.md)（20 篇）。
> 两边冲突：**代码 > 本文 > 施工手册**，并把冲突当成待办写进施工手册。
> 本文 §7 的「已知偏差」是**已经做过的取舍**；施工手册里的「待补」是**还没做的改造**，两者不重复。

## 1. 颜色 token

唯一色源是 [`theme.json`](theme.json)（值与桌面端 `src/ui/styles/theme.scss` 对齐，
品牌基色 `#4f46e5`，深色档不用手挑）。

| token | 亮色 | 深色 | 用在哪 |
|---|---|---|---|
| `background` | `#ffffff` | `#1e1e2e` | 页面底 |
| `card` | `#fafafa` | `#262635` | 卡片、顶部条、输入区底 |
| `muted` | `#f1f1f3` | `#313244` | 用户气泡、提示条、中性徽章底 |
| `accent` | `#f0f0f0` | `#313244` | 「已选中」的行 / 选项 |
| `foreground` | `#1a1a1a` | `#cdd6f4` | 主文字、图标 |
| `muted-foreground` | `#666666` | `#a6adc8` | 次要文字（时间、角色标签、元信息） |
| `border` | `#e5e5e5` | `#2c2c30` | 分隔线、未选中选项的描边 |
| `input` | `#f1f1f3` | `#313244` | 输入框底 |
| `primary` / `primary-foreground` | `#4f46e5` / `#ffffff` | `#6f67ea` / `#ffffff` | 主按钮、发送、强调 |
| `secondary` / `secondary-foreground` | `#f7f7f8` / `inherit` | `#181825` / `inherit` | 次按钮（拒绝、停止） |
| `destructive` / `destructive-foreground` / `destructive-soft` | `#c0392b` / `#fff` / `#ffebe9` | `#975668` 系 / `#fff` / `#3a1a1a` | 错误条、危险按钮、高风险标记 |
| `success` / `success-soft` | `#2e7d32` / `#dafbe1` | `#a6e3a1` / `#1a3a1a` | 工具成功标记、「工作中」 |
| `warning` / `warning-strong` / `warning-soft` | `#f59e0b` / `#b45309` / `#fffbeb` | `#f9e2af` / `#f9e2af` / `#3a3a1a` | 风险等级、压缩中 |
| `tool` / `tool-foreground` | `#fef9c3` / 跟随正文 | `#2a2a2a` / 跟随正文 | 工具卡（语义沿用桌面端 `--tool-bubble-bg`） |
| `diff-add` / `diff-del` | `#f0fdf4` / `#fef2f2` | `#152a15` / `#2a1515` | 工具卡 diff 的行底（值取桌面端 `--diff-new-line-bg` / `--diff-old-line-bg`） |
| `search-hit` | `#b8b5f4` | `#3e3b79` | 检索命中的片段底（`primary` 40% 混合；比桌面端 mark 的 24% 深一档，原因见 §7 偏差 8） |
| `code` / `code-foreground` | `#e8e8ed` / `#642dd1` | `#45475a` / `#cba6f7` | 行内代码（`TextView` 内） |
| `bar-hover` / `bar-close-hover` | `#ffffff26` / `#e81123` | 同左 | 标题栏按钮悬停（品牌底上只这两个例外） |
| `radius` | `0.625rem` | 同 | 圆角唯一源（`token('radius')`） |

**写颜色的三条口径**（违反任一条都会静默失效，见 §7）：

1. 页面与控件里**不许出现十六进制 / RGBA**；缺一个角色 → 先加进 `theme.json`。
2. 静态外观用**类名**（`bg-card` / `text-muted-foreground`）。
3. 类名表达不了的（图标 `tintColor`、描边色、光标色）用 `color('token')` —— 它返回**已解析**颜色。
   **不要写 `var(--x)`**：nsh 把样式值按颜色解析，`var(...)` 属非法值，会被丢弃且只留一行 warning。

## 2. 字号与间距

| 场景 | 字号 | 说明 |
|---|---|---|
| 页面标题 | 16 / 26（登录页字标） | `fontWeight: 600` / `700` |
| 正文 | 14 | 消息正文由 `TextView` 自己排版 |
| 次要文字 | 12 | 时间、角色、元信息、运行态 |
| 徽章 | 11 | 只在 `Badge` 里出现 |

间距只用 2 的倍数（`gap: 2/4/6/8/12/16`，内距 `6/8/10/12/16/20/24`）；
控件内距由变体决定，**页面不再自己写内距**。

等宽字体只有一个源：[`src/ui/tokens.ts`](src/ui/tokens.ts) 的 `MONO_FONT`
（`Cascadia Mono → Consolas → Menlo → DejaVu Sans Mono → monospace`）。
diff 块这类要列对齐的地方用它，**页面里不写裸字体名**。

## 3. 控件（`src/ui/`）

| 控件 | 变体 / 参数 | 用在哪 |
|---|---|---|
| `TitleBar` | `title`（只传名字，不传窗口标题） | **本机模式的窗口标题栏**（桌面端 `WindowLayout` 的顶条）：品牌底 30pt + logo + 右侧最小/最大/关闭；`desktop={{ windowDrag }}` 拖动、`desktop={{ windowControl }}` 直接当系统按钮 |
| `Screen` | `maxWidth`（默认 720，`undefined` 不封顶） | 每个页面的骨架（底色 + 安全区 + 单列内容列） |
| `AppBar` | `title` / `subtitle` / `leading` / `trailing` | 会话列表、会话页、诊断页 |
| `Button` | `variant: primary\|secondary\|ghost\|danger`，`size: sm\|md`，`icon`，**内容恒定居中** | 全局动作 |
| `IconButton` | `name` / `label`（必填，屏幕阅读器） | 返回 |
| `ContextMenu` | `trigger` / `actions: () => MenuAction[]` / 受控 `open` | 右键菜单与会话行的动作（§8.30）；外观只在这里：底色 `popover`、描边、行内距、危险项红字 |
| `Drawer` | `open` / `onOpenChange` / `onClose` / `title` / `closeLabel` / `width`（680）/ `topInset`（30） | 右侧抽屉（设置，§8.31）：贴边 680、遮罩 `bg-black/30`、头部标题 + 关闭键；`topInset` 让标题栏与窗口按钮不被盖住 |
| `NavTabs` | `items` / `value: () => string` / `onChange` | 抽屉左列的分组导航：竖向 tablist，选中块是底座的**原生指示器**（弹簧滑到下一项，不经 JS） |
| `Logo` | `size` | 品牌标（标题栏 16、欢迎态 56）——logo 资源只引一处 |
| `Icon` | 7 个 SVG：`back/check/close/expand/panel/send/stop` | 按钮与工具状态 |
| `Card` | `variant: flat\|bubble\|tool\|selected\|option\|plain`，`padding`，`animateIn` | 消息行、工具卡、会话行、选项行 |
| `Badge` | `variant: neutral\|warn\|danger\|success`，**不可点** | 状态标记（工作中、风险、置顶、全局） |
| `Banner` | `variant: error\|info`，`action` | 错误条（重试）、运行态提示 |
| `EmptyState` | `title` / `hint` | 无会话、无消息、右栏未选中 |
| `TextField` | `multiline` / `submitBehavior` / 高度 / `stretch` / `inputRef` / `onSelectionChange` | 输入区、提问卡的自定义回复、改名条、侧栏搜索 |

语义控件（`Input` / `List` / `Scroll` / `TextView` / `Dialog` / `Sheet` / `Tabs`）直接用 `nsh/base`——那是 nsh 的实现，
包一层只会多一份要同步的代码。侧栏拖宽同理：`ResizablePanelGroup` / `ResizablePanel`（`nsh/base`，
与 `List` / `Scroll` 同类的布局原语）—— 拖动由核心逐帧处理，包一层只会把 `size` / `onResize` 藏起来。
拖宽带上的握柄用 `handleThumbClass`（框架负责把它居中在 1pt 指示线上）：
`bg-muted-foreground rounded-full w-1 h-8 opacity-0 group-hover:opacity-40`，`group` 放在 `handleClass` 上。
**不要改用 `renderHandle` 画握柄**：它的插槽是内容尺寸且贴顶边，`flex: 1` 与 `position: absolute` 都定不到中心
（实测记录见 `docs/nsh-client/08-host-spike.md` §8.17）。

⚠️ **输入框不要放进 `{cond() ? <子树/> : null}` 这类绑定里**：绑定重算时是整块**重插**、不是 diff 复用，
原生 `Input` 会被换掉 —— 表现为「每敲一个字就丢焦，只有第一个字符落上」。带输入的表单要写成**真组件**，
且父组件的绑定不能依赖输入自身的 signal（见 [`src/screens/host/provider-panel.tsx`](src/screens/host/provider-panel.tsx) 文件头）。

⚠️ **光标要挪就一次性下命令（`InputRef.setSelection`），不要用受控 `selectedRange` 一直喂**：
实测每帧回灌会跟打字抢光标，连打 10 个字被排成 `acjihgfedb`（`docs/nsh-client/08` §8.18）。

⚠️ **`Dialog` 自己不带外观，默认从窗口左上角排**：居中要显式给
`style={{ height: '100%', alignItems: 'center', justifyContent: 'center' }}`。
只写 `alignItems` / `justifyContent` 时**只有水平方向生效** —— 弹层高度是内容高（实测，见 08 §8.30）。

⚠️ **`Sheet` 与 `Dialog` 同一口径：自己不带外观，且它的 `testID` 查不到**。右侧抽屉不给 `popupStyle` 宽度会缩成内容宽；
遮罩要自己上色（`backdropClass`）；`testID` 要挂在自己那层 `View` 上（`Sheet` 那一层不是可查询视图，
`app.waitFor` 会一直等不到，见于 08 §8.31）。

⚠️ **`Tabs` 不负责排版**：`orientation` 只管方向键与 aria，横向 / 竖向要 `class="flex-row"` / `class="flex-col"` 自己给；
指示器只写「跨轴」的 `left` / `right`（轴向由核心按选中项算）。

⚠️ **`ContextMenu` 的左键不开菜单**：只有右键 / 长按 / Shift+F10。要让一颗按钮把菜单叫出来，
只能自己改 `open`；而受控时「选了一项 / 点外面 / Esc」三路关闭**不报** `onOpenChange`，只报 `onClose`
（两处都接才不会出现「选完一次后按钮要点两下」，见 08 §8.30）。

工具卡的 **diff 块**不是控件（就在 `screens/host/messages.tsx` 里，不另外抽）：
单栏 unified、一行一条、`MONO_FONT` 等宽，增 / 删分别用 `bg-diff-add` / `bg-diff-del` 行底
+ `text-success` / `text-destructive` 文字，行号用 `text-muted-foreground`。
行算法（不做 LCS）与「有 diff 就不画入参 JSON」两条口径在 [`docs/nsh-client/08-host-spike.md`](../docs/nsh-client/08-host-spike.md) §8.19。

检索命中的**片段高亮**也不是控件（就在 `screens/host/search-panel.tsx`）：命中段是 `<Text>` 的嵌套 span
（框架口径：同一段话里的 span），底色 `color('search-hit')` + `fontWeight: 600`；切段由
`domain/search-highlight.ts` 算（只定位，不改字）。
⚠️ span 上**不要**写 `class="bg-search-hit"`：自定义 token 的类名在 span 上不上色（同一个类名放 `View` 上有效），
必须走 `color()`（实测见 `docs/nsh-client/08-host-spike.md` §8.20）。

消息气泡里的**图片**（`screens/host/messages.tsx` 的 `MessageImage`）也不是控件：正方形 168pt 缩略、
圆角 `RADIUS`；还没拉到 `data:` URL 时是一块 `bg-muted` 占位 + 一行「图片不可用」。
点一下弹全屏预览（`Dialog` + `objectFit: 'contain'` 的 840×520 画布）。
输入区待发图的本地预览用 `URL.createObjectURL(file)` 的 `blob:`，发出去 / 移除时 `revoke`。
真窗口实测（08 §8.21）：`data:` 与 `blob:nsh://app/…` 都能直接喂 `<Image>`，capability 不拦这两类 URL。

消息气泡里的**思考过程**（`ReasoningBlock`）与**消息动作**（右键菜单）也不是控件：
思考块是折叠卡（标题行 + 最后一行预览，点开才给全文）；消息动作接在 `TextView` 自己的右键菜单上
（内置「复制选中」+「复制这条消息」/「编辑后重发」），**不要**在外面再包一层 `Menu.popup`——那会把它抢掉。

待应答交互（审批 / 提问）区**不是本机模式自己的**：卡片实现只有 [`src/screens/interactions/`](src/screens/interactions)
一份（客端也在用），本机模式只提供 `InteractionAnswerer` / `InteractionCardEntry`（结构类型）与载荷适配
（`src/domain/host-interaction.ts`）。新增一类交互 → 先确认引擎载荷能不能映射成 `InteractionDTO`，不要另写一张卡。

**压缩面板**（`screens/host/compress-panel.tsx`）与**摘要卡**（`messages.tsx` 的 `SystemRow`）同样不是控件：

- 面板是主区第五屏：`Card variant="option"` 两种方式（AI 摘要 / 正文压缩，`Badge` 标「默认」）、
  结果用 `Banner variant="info"`、压缩中才出现「停止」。
  **面板只展示**：能不能压、百分比、格式化后的 token 数都是引擎算好的（`context` 回包），
  本端不拿 `0.4` 去比 —— 两处口径分叉时，面板会说「可以压」而引擎回「无需压缩」。
- 摘要卡：`role:'summary'` 折叠成「标签 + 方式 · 压缩后约 X + **一行预览**」，点开才渲染全文
  （复用工具卡那套展开态：`expandedKeys` 按行 key 存在页面里）。
  判据是 `role`，**不是**正文前缀 —— core 的摘要没有 `[上下文摘要]`（`raw` 以 `# Conversation history` 开头）。
- 正文压缩的产物可达**数万字符**：不要把 summary 当普通系统卡整段铺在流里（列表测量与 Markdown 渲染会跟着涨）。

**工作目录面板**（`screens/host/workspace-panel.tsx`）也不是控件：主区第六屏，`Card variant="flat"` 放当前目录，
`TextField` + 主按钮一行，`Card variant="option"` 列「最近用过」（默认目录带一枚 `Badge`）。
- **判据在 Rust**：绝对路径 / 目录存在 / 0 条消息才能改都由 `set_workspace` / `workspace_change_block` 给；
  面板只按 `messages().length` 摆界面（有消息 = 一句解释 + 「新建对话」，输入框不在树上）。
- 「最近用过」是纯函数（`domain/session-workspace.ts`）：去重按**统一分隔符 + 忽略大小写**（Windows / macOS 语义），
  当前会话的目录与端级默认不重复出现。
- 输入框自己装草稿（`WorkspaceForm`）：与 `RenameBar` 同一个理由 —— 草稿 signal 被父级读到就会每敲一个字重插原生 `Input`。

**系统通知**（`screens/host/notifier.ts`）不是控件，也没有外观可调：

- 出口是一个可注入的 `NotificationSink`（`ensure` / `show` / `close` / `onPress`），真实现走 `Notifications`；
  **一切失败都吞掉** —— 通知是旁路（结果本来就在界面上），系统没弹不是业务失败。
- 判据只有一条：**窗口不在前台**（`focusedWindow() === null`，与桌面端 `decide_remind` 同口径）。
  文案 / id / 预览截断在 `domain/host-notify.ts`（纯函数，用例钉住）。
- 标题用会话名、正文用最后一条 AI 正文前 120 字：**不要**剥 markdown，也不要加前缀（系统通知已在应用名之下）。

**托盘与关闭语义**（`desktop/shell.ts`，P2-10）不是控件，也没有本端画的外观：

- 关闭键 = **藏到托盘**（与桌面端 `closeToTray` 默认一致），进程 / 引擎 / 正在跑的一轮继续；
  托盘菜单「显示主窗口 / 退出」，左键点图标等同「显示」。
- **兜底是硬的**：`isAvailable` 且 `Tray.set` 没抛错才拦关闭，否则 `closeRequested()` 直接退出 ——
  `Tray.set` 没有返回值，托盘没起来还把窗口藏了，用户就只剩任务管理器。
- 再次启动 = `Application.on('reopen')` → `show` + `focus`；**不另接** `secondInstance`（它必在 `reopen` 之后）。
- 事件回调里**不许**用 `currentWindow()`（只在渲染期有效，实测会抛）：用 `<Window ref>` 存下的 `WindowRef`
  （`attachMainWindow`）。点通知也先 `showMainWindow()` —— 窗口可能在托盘里，否则点了像没反应。

## 4. 自适应

| 窗口 | 骨架 | 判据 |
|---|---|---|
| 桌面且 ≥ 700 | 双栏：左列表（280，窗口 < 1000 时 220）+ 右对话 | `layoutFor(true, width) === 'two-column'` |
| 桌面但 < 700 | 退回单列翻页 | 同上 |
| 手机 / 平板 | 单列，列表与对话是两个页面；内容列封顶 720 | `layoutFor(false, …) === 'single'` |

**本机模式例外（§8.8）**：它是桌面端本身，侧栏默认 260、可拖到 180–500 或收起（§8.13），不走上面的自适应；
窗口尺寸也按桌面端定（`nsh.json` 1200×800 / 最小 1000×600），标题栏自绘（`titleBar: hidden`，高 30）。

判据是纯函数（[`src/domain/layout.ts`](src/domain/layout.ts)），用例钉住；
骨架只有一份（[`src/screens/shell.tsx`](src/screens/shell.tsx)），`App.tsx` 与无头用例共用。

**为什么读 `windowSize()`**：nsh 没有 Tailwind 的响应式前缀（`md:` 一类不会生效），
断点只能由代码算。计划里「只用 platform.desktop 与断点」在这里落成「platform.desktop + 纯函数断点」。

## 5. 动效

| 场景 | 实现 | 令牌 |
|---|---|---|
| 按钮按下 | `scale` 0.96（90ms）/ 回 1（120ms），另加 `activeStyle` 透明度 | `motion.press` |
| 审批 / 提问卡出现 | 淡入 120ms + 上移 6pt | `motion.enter` |
| 错误条 / 提示条 | 同 `motion.enter`，且不自动消失 | `motion.enter` |
| 工具卡展开 | 无动画（`expandedKeys` 直接换渲染） | — |
| 流式正文追加 | **无动画**（每帧都在变，动画只会抖；靠 `TextView` 的 `options.streaming` 只重排变化的块）| — |
| 流式思考追加 | 同正文；标题行改说「正在思考…」，左侧竖线 `keyframes` 透明度 1 → 0.3 → 1 循环 1500ms（「还在想」的唯一动效信号），思考结束即停回 0.4 静止 | `motion.pulse`（1500ms）|
| 思考块收起（正文到达）| **无动画**：高度是任意长度 Markdown，与工具卡展开同一个理由（§7 偏差 2）| — |
| 上滑回补 | **无动画**，靠 `scrollToIndex` 保持阅读位置 | — |
| 新消息入流 | **无动画**（`List` 会回收单元格，动画会在往回滚时重播） | — |
| 右键菜单 / 确认框 | 框架自带（`ContextMenu` 弹出定位与 `Dialog` 的 `slide` 入场），**不自绘** | — |
| 设置抽屉 / 分组切换 | 框架自带（`Sheet` 从右滑入 + 遮罩淡入；`Tabs` 的选中块弹簧滑过去），**不自绘** | — |
| 卡片被电脑处理 | 无退场动画（见 §7 偏差） | `motion.exit`（未做） |

**减动效**：`createMotion` / `motion.play` 默认尊重系统「减少动效」设置（值直接落到终点），
按钮的按压缩放另外用 `reduceMotion()` 显式挡掉。任何地方都不许写 `ignoreReduceMotion: true`。

## 6. 文案

集中在 [`src/domain/copy.ts`](src/domain/copy.ts)，按功能分组：
会话列表 / 消息流 / 工具卡 / 运行态 / 输入区 / 待应答交互 / 登录页 / 页面标题与空态。

两条口径：

- **失败要说「我该做什么」**（不是「被拒绝」）；
- **两种「没有」不许混**：还没拉到（`正在读取…`）与确实没有（`这个会话还没有消息`）。

## 7. 已知偏差与未验证

1. **`motion.exit`（卡片淡出 160ms）未做**：卡片的生命周期在 `state/interactions.ts`，
   要淡出就得让「电脑已处理」的卡片在屏幕上多留 160ms（还要防重连时复活）。收益不抵复杂度，一期不做。
2. **工具卡展开没有高度动画**：`Collapsible` 的高度动画需要固定高度，而这里是任意长度的 Markdown。
3. **本机模式的桌面骨架是简化版**：侧栏可拖宽（180–500）/ 可收起（也能用 `mod+b`），拖宽带上有握柄（静止透明、
   悬停才显形，§3），快捷键只做了四颗（见 §8，不是桌面端全套）；会话行有**右键菜单**
   （置顶 / 归档 / 重命名 / 删除，删除走确认框；底部另留一颗「会话操作」当第二入口，§8.30），
   归档的会话默认收起；工具栏是「目录 / 压缩 / 搜索 / 模型 / 设置」五颗
   （模型那颗只管 Provider；推理强度与模型同一面板，没有桌面端工具栏的独立强度按钮；
   「设置」开的是右侧抽屉，不占主区，§8.31）；关闭按钮 = 收进托盘
   （P2-10 起，与桌面端 `closeToTray` 默认一致；托盘没起来时才真退出）。详见 `docs/nsh-client/08-host-spike.md` §8.8–§8.30。
4. **草稿光标只记得住「最后一次上报的位置」**：`Input` 的 `onSelectionChange` 在打字 / 程序设定时会报，
   **方向键挪光标不报**（真窗口实测）。所以用方向键挪完就切走的话，切回来落在上一次上报的位置。
   另：有选区（start ≠ end）时只记起点，切回来给一个光标而不还原选区。
5. **草稿光标没有无头用例**：无头 runner 的输入框没有光标模型（方向键 / `home` / `end` 都不动，
   `selectedRange` 不生效，选区永远报在末尾），只有真窗口验得了（§8.18 记了验法）。
6. **无头用例的视口要自己给**：`nsh test` 默认 390×844（手机），而本机模式是桌面端本身，
   用例里必须 `open(…, { width: 1200, height: 800 })` —— 否则工具栏会被挤成 0 宽、文本从树上消失。
7. 打包：`nsh package --target windows` 产出 `.nsh/out/Virlen/`（`Virlen.exe` + 运行时）、`Virlen.zip` 与
   `Virlen-setup.exe`（Inno Setup 6.7.4，只认默认安装位置；**未签名**，SmartScreen 会拦一次）；
   详见 `docs/nsh-client/07` §11.4 与 `08` §8.26。
8. **检索命中的底色比桌面端深一档**：桌面端 mark 是 `primary` 24% 混合（`#d5d3f9`），而 nsh 里 span 的底色
   只覆盖文字行内、面积小，24% 基本看不出来 —— 取 40%（亮 `#b8b5f4` / 暗 `#3e3b79`）。
   另：span 上自定义 token 的类名不生效（§3），这是框架行为，不是本端的选择。
9. **图片：缩略 + 点开预览，没有左右切换 / 缩放拖拽**：缩略是方块 168pt 等比裁切（不还原原比例）；
   点开是全屏 `Dialog` 里一块 840×520 的 `objectFit: contain` 画布 —— 本端拿不到原图的像素尺寸，
   所以不猜比例、等比装进固定画布（不放大到模糊）。多图仍要逐张点开，没有滑动切换。
   另：真 Provider 收到图后能不能认（需视觉模型）**本轮没验**，因为要花真钱且要有 key。
10. **压缩的 `ai` 摘要在真模型上没跑过**：本端调的是 core 的同一份实现（桌面 / CLI 已覆盖），
   本轮钉的是闸 / 三态（done / skipped / cancelled）/ 落库 / 展示；真 key 下的 AI 摘要与计费留给有配置时手验。
   另：压缩方式**不写回设置**（本端没有设置页），只读 `contextCompressMode` 当默认值。
11. **工作目录只能手填、且只在会话开始前能改**：nsh 没有目录选择 API（`PickFilesOptions` 无目录模式，`nsh/desktop`
   也没有目录对话框），输入框旁只有「最近用过」可点；已有消息的会话只给解释 + 「新建对话」（与桌面端 / CLI 同语义）。
   另：**真模型下的工具是否真的落在新目录没验**（演示 Provider 只调 `get_current_time`，不碰文件），
   本轮钉的是「哪一份 security 交给引擎」这条路径（§8.23）。

12. **系统通知在开发宿主里恒不可用**：`nsh test` 与 `nsh test --target windows` 里 `Notifications.permission()`
    都是 `unavailable`、`show()` 恒 `false`（开发宿主不注册 AUMID，与桌面端 `tray/notify.rs` 踩过的是同一条
    Windows 规则）。**装好的本端已验**：Windows 通知历史库里有实体，标题 / 正文 / `launch=run:<sessionId>`
    三样全对（`08` §8.26）；开发宿主里验的只是判据 / 内容 / 收尾 / 点击路由。
    另：`nsh.json` **不要加 `capabilities` 段** —— nsh 的语义是「不写 = 全放开，写了 = 白名单」。

13. **托盘图标只能目视验**：`Tray.set` 没有返回值，窗口截图拍不到通知区，UI Automation 也枚举不到
    `Shell_TrayWnd` 与溢出区里的按钮。装好的本端已由**用户目视确认**图标在、关闭后能从托盘召回；
    「再次启动」的真链路（`singleInstance` + `reopen`）也已验成同一 pid / 同一 hwnd 变可见。
    兜底不变：托盘 API 抛错时关闭 = 真退出（见 `docs/nsh-client/08` §8.25 / §8.26）。

14. **消息动作只有右键菜单，没有悬停动作条**：`TextView` 的 `contextMenu` 里是「复制选中（内置）/ 复制这条消息 /
    编辑后重发」。「编辑后重发」**只把正文放回输入框，原消息保留** —— 引擎没有「删掉这条及其之后的回合」的
    能力，界面不能假装它被取代。也不做悬停才出现的动作条：`List` 单元格里它要么占一行高度（悬停时整段跳动），
    要么靠 `position: absolute`（本框架里对根容器定位，见 §3 的握柄坑）。

15. **忙时发送 = 按会话排队，且队列不落盘**：`HostStore.queues` 只在内存里（切会话 / 重开不丢，关应用就没了）；
    `run-end` 后自动放行下一条，发失败的那条放回队首。没做「排队项可编辑」「延迟发送（定时）」与
    桌面端的队列面板那一套。真窗口下的观感（切会话 + 后台跑完交叠）未验。

16. **思考过程没有「思考用时」**：引擎的 `assistant_message_updated` 里没有任何时间戳（只有全文 patch），
    所以只给行数与最后一行预览。桌面端的「思考 12s」在本端拿不到同口径数据 —— 不编。

17. **数据根目前与桌面端分开（共库开关已就绪，默认关）**：`App.tsx` 的 `SHARED_DATA_ROOT = false`
    → 用本机模式自己的数据根（`process.dataDir`）；改成 `true` → `<平台数据根>/JianWeichen.virlen`
    （零迁移，会话 / 设置 / 附件 / 技能都在那一份里），代价是两个进程不能同时跑：引擎打开前会探
    桌面端的单实例互斥体，在跑就拒开；反方向（NSH 开着时开桌面端）拦不住 —— 只有设置面板里那条
    红条（`hostDataConflict`）在提醒。⚠️ 开关必须是**常量**：App 一挂载就会 `open()`，任何按运行时
    条件推断（如 `process.dataDir !== null`）的写法在无头用例里都会打开用户真实库（踩过，见 08 §8.28）。

18. **设置面只搬了「引擎真会读」的键，两块仍只读**：沙盒脱壳规则只报生效条数、搜索源只报能不能用
    （编辑器 —— regex / JS 匹配体、key + baseUrl —— 还没搬）；抽屉里不给默认值也不夹数，
    有效值与区间都来自 Rust（`host_settings::snapshot` / `apply_patch`）。

19. **消息只取尾部窗口，往上分页**：开会话只回最近 60 条（`hasMore` / `oldestRowid`），更早的由
    `HostStore.loadOlderMessages` 补 —— 贴顶自动补（`List` 的 `onLoadMoreAtStart`）或点顶部那枚
    `host-load-older`；一次补到「≥ 20 行且页边界落在 `user`」，最多 5 页（行数用 `buildRows` 算，
    不另写一份判据）。没有「跳到指定消息 / 按日期跳」；检索跳转太早时会自己一页页找（上限 10 次）。

20. **设置抽屉与桌面端的两处差异**：① 左列分组**没有图标**（桌面端 `settings-nav` 每项一枚；
    `ui/icon.tsx` 只收了 7 个字形，补齐要新开一套同族 SVG）；② 宽度固定 680（桌面端是 `min(680px,100%)`，
    为高缩放下不被挤出屏；本端窗口最小宽 1000，680 永远放得下）。

21. **设置分组仍是桌面端的子集（§8.32）**：NSH 端 12 组 ↔ 桌面端 17 组。少的两类：
    ① **宿主没有对应物**：「代码显示」（无 Monaco）/「浏览器」（无内嵌 webview 标签）——
    搬过来只能改一个没有消费方的键；② **能力域未桥到本宿主**：「Agent 管理」「技能」「MCP」
    「Hook 插件」「知识库」—— 它们背后是 `src-tauri/src/commands/{agent,mcp,hooks,rag}.rs`，
    `HostEngine` 里一个方法都没有；其中 Agent 与技能还先要把 `sessions.agent_id` / `sessions.skills`
    写进会话（本端恒 `None`，引擎不会用）。这五个分组做出来只会是「能改但改完没效果」。
    另外「通用」里的**字体大小 / 界面缩放**也没有对应物（NSH 没有 CSS 缩放与全局字号），
    主题与主题色只做了主题（`setColorScheme` 三态）。

## 8. 键盘快捷键（唯一源）

本机模式的键位只在这一张表里维护；别处（`08-host-spike.md`、README、提交信息）只引用不复制。
提示文案里的键名**不手写**：一律 `keymap.label('mod+p')` —— Apple 上是 `⌘P`，其余平台 `Ctrl+P`。

| 键 | 动作 | `when` | 说明 |
|---|---|---|---|
| `mod+n` | 新建会话（回到欢迎态） | `always` | 与桌面端 Ctrl+N 同口径 |
| `mod+p` | 打开 / 关闭消息检索面板 | `always` | 桌面端 Ctrl+P，再按一次关 |
| `mod+b` | 收起 / 展开侧栏 | `always` | 收起后主区工具栏那颗开关仍在，两条路都能叫回 |
| `mod+k` | 展开侧栏并聚焦会话搜索框 | `always` | 收起时先展开（同一轮就能聚焦） |
| `escape` | 逐级退：检索面板先清关键词、再关面板；改名条 = 取消；设置抽屉关闭（框架自带） | `always` | 对话区**不绑**：输入框里的 Esc 要能取消输入法组合 |

四颗都用 `when: "always"`（输入框里也生效），两个理由：

1. 本端输入框是**纯文本**（没有 Ctrl+B 粗体 / Ctrl+K 之类的语义），而这四颗都不是打字、挪光标、删除、
   剪切复制粘贴类的键 —— 不会抢字；
2. 反面代价更贵：`notEditing` 下只要焦点落在**已隐藏**的输入框里（侧栏收起后的搜索框；macOS 上按按钮不移焦点），
   四颗键会一直失效到用户再去别处点一下。

平台保留键（Ctrl+Q / Alt+F4 / F11 等）`keymap.bind` 会抛错，不要往这张表里加。
桌面端那套键位（`src/ui/shortcuts/commands.ts`）是**右栏**的，键名与语义都不同，不要照抄。
