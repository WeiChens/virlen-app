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
| `bar-close-hover` | `#e81123` | 同左 | 关闭键悬停底。最小 / 最大悬停已改用 `primary-hover`（B2），原来那颗半透明白的 `bar-hover` 已删（没有使用点就会有人拿它去当品牌底上的悬停色） |
| `radius` | `0.625rem` | 同 | 圆角唯一源（`token('radius')`） |

> **主题色（B16）**：上面表里的颜色是 theme.json 的默认值。用户选了主题色时，
> `theme/accent.ts` 会重算 **8 个** token —— `primary` / `primary-foreground` / `primary-hover` /
> `primary-soft` / `primary-fill` / `primary-bar` / `focus-ring` / `focus-shadow`（系数与桌面端
> `accentPalette.ts` 逐字一致）；**其余 token 一个字不换**（单测钉住）。

**B1（UI 1:1 地基）补充的角色**（值与桌面端 `theme.scss` 逐项对齐，出处见 `docs/nsh-client/ui-parity/02-tokens.md`）：

| 分组 | token |
|---|---|
| 文字三级 | `muted-foreground-weak`（`#767676` / `#858b9e`，时间戳与元信息用） |
| 按下 / 标签底 | `accent-strong`（`#e8e8ed` / `#45475a`）、`control-active`（`#ffffff` / `#45475a`，分段控件选中项） |
| 骨架底色 | `sidebar`（`#f9fafb` / `#242432`）、`assistant-bubble`（`#f1f1f3e5` / `#31324495`，带 alpha）、`window-bg`（`#f0efef` / `#11111b`，窗口层） |
| 品牌四用 | `primary-fill`（实心按钮 / 用户气泡，暗色 `#454091`）、`primary-bar`（标题栏，暗色 `#322e69`）、`primary-hover`（悬停态，亮 `#453dc7` / 暗 `#8b85ee`） |
| 状态四色 | `info` / `info-soft`（「正在重试」那种蓝调）、`danger` / `danger-soft` / `danger-fill`（文字 / 底 / 实心钮）、`error` / `error-border` / `error-text`（错误条专用）、`success` / `warning` 不变 |
| 浮层与细节 | `overlay`（`#00000080` / `#000000b3`）、`tooltip-bg` / `tooltip-foreground`、`scrollbar-thumb`、`border-light`、`focus-ring` / `focus-shadow`、`primary-fg-opacity`（`#ffffff80` / `#00000080`，「回到最新」圆钮的半透明底，见偏差 35） |

**B4（内容批）补充的角色**（出处 `docs/nsh-client/ui-parity/02-tokens.md` §2.4）：

| token | 亮 / 暗 | 用在哪 |
|---|---|---|
| `success-bright` | `#0fcd55` / `#14b74f` | 小面积成功信号（工具卡的 8pt 状态点）。`success` 是「文字档」墨绿，8pt 上显脏 |
| `blockquote-bg` | `#f8f9fa` / `#181825` | Markdown 引用块底 |
| `table-header-bg` / `table-item-bg` | `#efeff5` / `#ffffff`（暗 `#181825` / `#383948`） | Markdown 表格的表头 / 正文单元 |
| `code-body-bg` / `code-body-color` | `#282c34` / `#abb2bf`（**亮暗同值**） | 代码块底与文字（桌面端的代码块不跟明暗走） |
| `code-header-bg` / `code-header-color` | `#323844` / `#abb2bf`（亮暗同值） | 代码块头栏；本端没有自绘头栏，**当前无消费者**（留着以免将来重改 theme.json） |

⚠️ **`destructive` 的语义不变**（实心危险按钮底）；「危险**文字**」（菜单里的删除项、错误字）用 `danger` / `error-text`。
两者不是同一档：把它俩混用的界面在浅底上会「红得不对」。

**写颜色的三条口径**（违反任一条都会静默失效，见 §7）：

1. 页面与控件里**不许出现十六进制 / RGBA**；缺一个角色 → 先加进 `theme.json`。
2. 静态外观用**类名**（`bg-card` / `text-muted-foreground`）。
3. 类名表达不了的（图标 `tintColor`、描边色、光标色）用 `color('token')` —— 它返回**已解析**颜色。
   **不要写 `var(--x)`**：nsh 把样式值按颜色解析，`var(...)` 属非法值，会被丢弃且只留一行 warning。
4. 要**带 alpha** 的颜色（投影、微光）用 [`rgbaOf('token', 0.28)`](src/ui/tokens.ts)：
   不要在页面里把品牌色再拄一份 hex —— 改 `theme.json` 时投影得跟着变。

## 2. 字号与间距

| 场景 | 字号（`font()` 的档位） | 说明 |
|---|---|---|
| 工具卡折叠行 / 微徽章 / `kbd` | `2xs` = 10 | 只给短标签 |
| 时间、元信息、工具名、思考用时 | `xs` = 11 | `Badge` 也用它 |
| 次要文字、会话行标题、tab 标签、按钮（sm） | `sm` = 12 | 菜单项也用它 |
| 设置页正文、`Select`、工具卡展开视图 | `md` = 13 | 导航项（`NavTabs`）也用它 |
| **正文**、按钮（md）、输入框、面板标题 | `base` = 14 | 消息正文由 `TextView` 自己排版（`styles.root.fontSize`） |
| 应用名（标题栏）、设置页分组标题 | `lg` = 15 | — |
| 设置页 `section-title` | `xl` = 16 | 抽屉标题也用它 |
| 大标题 | `2xl` = 18 | 少用 |
| 欢迎态副标题上一档 | `3xl` = 20 | 少用 |
| 最大一档 | `4xl` = 22 | 欢迎页字标（`h2`）与极少数大标题 |

十档都在 [`src/ui/tokens.ts`](src/ui/tokens.ts) 的 `FONT` / `font()` 里（**唯一源**）。
相对行高在同文件的 `LINE` / `lineHeightOf()`（nsh 的 `lineHeight` 只收点，没有 em/%）。

**字号三档（B16）**：`FONT_LEVELS.small / medium / large` 逐项照桌面端 `theme.scss` 的
`[data-font-size]` 三组数（**不是乘系数**：`2xl` 以上两档都跳 2）；`font(tier)` 在**渲染期**读
全局档位 signal，所以换档即时重排（含设置抽屉自己）。`FONT` 仍是 medium 档的同义词。

⚠️ **不许在页面里写裸 `fontSize: 13`**：要一个新值先在 `FONT_LEVELS` 里加档（桌面端刚清理过一遍同样的事）。
B16 把 51 处写死的归到了档位 —— **不归就会“一半字大一半字小”**（换档时它们不跟）。
另一个同样的坑：**表也不能在模块顶层算**（`button.tsx` 的 `SIZE` / `markdown.ts` 的 `CODE_SIZE` 都有过）——
模块只求值一次，取到的是加载时那一档。
为什么不用 `theme.json` 的字号 token：它生成的类型是 `string`（`"12px"`），`fontSize` 只收 `number | em | %`，
类型上过不了（见 ui-parity 20 篇 U1 的结论）。

间距只用 2 的倍数（`gap: 2/4/6/8/12/16`，内距 `6/8/10/12/16/20/24`）；
控件内距由变体决定，**页面不再自己写内距**。

等宽字体只有一个源：[`src/ui/tokens.ts`](src/ui/tokens.ts) 的 `MONO_FONT`
（`Cascadia Mono → Consolas → Menlo → DejaVu Sans Mono → monospace`）。
diff 块这类要列对齐的地方用它，**页面里不写裸字体名**。

## 3. 控件（`src/ui/`）

| 控件 | 变体 / 参数 | 用在哪 |
|---|---|---|
| `TitleBar` | `title`（只传名字，不传窗口标题） | **整窗的窗口标题栏**（桌面端 `WindowLayout` 的顶条，B3 起提到 `App.tsx` 根上，任何页都有）：品牌底 30pt / 左内距 5 / logo 20 / 应用名 14-400 / 三颗 30×30 自绘细线按钮（悬停 `primary-hover`、关闭键旋 90°、最大化时画还原两格）；`desktop={{ windowDrag }}` 拖动、`desktop={{ windowControl }}` 直接当系统按钮 |
| `Button` | `variant: primary\|secondary\|ghost\|danger\|outline`，`size: xs\|sm\|md`，`icon`，`stretch`，`radius`（只给明确对应桌面端另一档的地方），`elevated`（主按钮的品牌色投影）；**内容恒定居中** | 全局动作；`outline` 是工具栏那颗「带数据的按钮」（高 28 / 圆角 5 / 12pt / 描边）；`xs` 只给待应答卡的动作行（高 22 / 圆角 6） |
| `IconButton` | `name` / `label`（必填，屏幕阅读器）/ `size`（默认 32）/ `iconSize`（默认 9/16 方块）/ `active` / `tooltip` | 工具栏动作（28 + 字形 16）、侧栏开关（32 + 18）、返回；`tooltipBubble()` 同时给 `Button` 用 |
| `ContextMenu` | `trigger` / `actions: () => MenuAction[]` / 受控 `open` | 右键菜单与会话行的动作（§8.30）；外观只在这里：底色 `popover`、描边、行内距、危险项红字 |
| `Popover` | 受控 `open` / `onOpenChange` / `placement`（默认 `top`）/ `align` / `offset`（默认 6）/ `trigger` / `children` | 贴着触发器往上弹的气泡（模型切换，§2.4 偏差 37）；底座是 `nsh/base` 的 `Popover`（锚点 / 点外 / Escape / 翻转 / 跟随滚动），这里只定外观（宽由内容给、圆角 10、描边、`popover` 底、`0 -4px 30px`） |
| `Drawer` | `open` / `onOpenChange` / `onClose` / `title` / `closeLabel` / `width`（680）/ `topInset`（30） | 右侧抽屉（设置，§8.31）：贴边 680、遮罩 `bg-black/30`、头部标题 + 关闭键；`topInset` 让标题栏与窗口按钮不被盖住 |
| `NavTabs` | `items` / `value: () => string` / `onChange` | 抽屉左列的分组导航：竖向 tablist，选中块是底座的**原生指示器**（弹簧滑到下一项，不经 JS） |
| `Logo` | `size` / `animateIn` | 品牌标（标题栏 20、欢迎态 56 + 0.5s 缩放入场）——logo 资源只引一处 |
| `Icon` | **44 个 SVG**（B1 起：`search` / `add` / `settings` / `folder` / `more` / `chevron-down` / `chevron-right` / `copy` / `chat` / `pin` / `edit` / `delete` / `refresh` / `drag` / `history` / `quote` / `user` / `alert` / `info` / `code` / `lock` / `stats` …… 全表见 `src/ui/icon.tsx` 的 `GLYPHS`） | 按钮、工具栏、侧栏行、设置分组、消息动作 |
| `Card` | `variant: flat\|bubble\|tool\|selected\|option\|plain`，`padding`，`animateIn` | 消息行、工具卡、会话行、选项行 |
| `Badge` | `variant: neutral\|warn\|danger\|success`，**不可点** | 状态标记（工作中、风险、置顶、全局） |
| `Banner` | `variant: error\|info`，`action` | 错误条（重试）、运行态提示 |
| `EmptyState` | `title` / `hint` | 无会话、无消息、右栏未选中 |
| `TextField` | `variant: default\|plain\|compact`，`multiline` / `submitBehavior` / 高度 / `stretch` / `inputRef` / `leading` / `focusWithinStyle` / `onSelectionChange` | 输入区（`default`）、提问卡的自定义回复（`plain`）、改名条、侧栏搜索（`compact`：高 26 / 圆角 7 / 前置图标，聚焦底变白 + 描边主色） |
| `TokenRing` | `ratioOf: () => number`（**必须传函数**，`Canvas` 靠它重画）/ `compacting` / `usage` / `onPress` | 输入区工具条里的上下文占用环（B14，见偏差 36）：30×30 `Canvas` 环、三档色（`>60%` 黄 / `>80%` 红）、`opacity .7`、压缩中转起来；数字全来自引擎的 `context` 回包 |
| `markdownStyles`（`ui/markdown.ts`，**不是组件**） | `{ size, lineRatio, foreground, opacity?, surfaces? }` | Markdown 的读数排版唯一源（B4）：段落 / 标题 / 行内代码 / 代码块（深色 `code-body-bg`）/ 引用块 / 列表 / 表格 / 分隔线 / 图片圆角。**页面里不要再自己拼 `styles={{ root: … }}`** |
| `keepSoftBreaks`（`domain/soft-break.ts`，**不是组件**） | `keepSoftBreaks(markdown): string` | 把**纯段落里**的单个换行换成硬换行（桌面端 `.md-p { white-space: pre-wrap }` 会保留它，框架会并成空格）。四类 Markdown 调用点都得套：消息正文 / 思考正文 / 摘要卡；**不要**套在 `fenced()` 的产物上（见偏差 34） |
| `ToastHost` + `showToast`（`ui/toast.tsx`） | `showToast(text, duration = 1600)`；宿主挂在**本机模式根**（`HostScreen`） | 一次性确认（已复制 / 已放回输入框）：屏幕正中、`pointerEvents: 'none'`、1.6s 自散；**错误仍走 `Banner`**（不自动消失） |
| `LAYER`（`ui/layers.ts`，**不是组件**） | 桌面端那张 z-index 表的常量 | 约定，不是能力：`zIndex` 只在同一父容器内比较。现在只有 `toast` 真用它 |
| `InteractionFrame` / `InteractionHead` / `InteractionBody`（`screens/interactions/frame.tsx`） | 待应答卡的外框 / 头 / 体（圆角 6 / 头 `padding 8` / 体 `0 10 8`） | 消息流 footer 与面板下的待应答卡（唯一一份实现） |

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

消息气泡里的**图片**（`screens/host/messages.tsx` 的 `MessageImage`）也不是控件：
**按原图尺寸等比**排（不写宽高，靠 `maxHeight: 210` + 父层 `alignItems: 'flex-start'`，B4 实测）、圆角 8、1px 描边；
还没拉到 `data:` URL 时是一块 80×80 `bg-muted` 占位 + 一行「图片不可用」。
点一下弹全屏预览（`Dialog` + `objectFit: 'contain'` 的 840×520 画布）。
输入区待发图的本地预览用 `URL.createObjectURL(file)` 的 `blob:`，发出去 / 移除时 `revoke`。
真窗口实测（08 §8.21）：`data:` 与 `blob:nsh://app/…` 都能直接喂 `<Image>`，capability 不拦这两类 URL。
⚠️ **列容器里的 `<Image>` 会被拉满宽**（默认 `align-items: stretch`）——缩略图必须 `alignSelf: 'flex-start'`
或父层 `alignItems: 'flex-start'`，否则「等比」就变成「满宽方块」（探针 `src/dev/ui-probe` 钉着这条）。

消息气泡里的**思考块**（`ReasoningBlock`）、**消息动作条**与**工具卡**也不是控件：

- 思考块：标题行（图标 + 「思考过程 / 正在思考…」+ 用时 + 箭头）+ 左侧 2pt 竖线 + 12/1.5 的次要色正文（**整块 40% 不透明**）；
  正文到了就收成一行标题，点开才给全文（**折叠态不放预览行** —— 思考能有几万字，一行预览既读不出内容、流式里还会每帧跳）；
- 动作条：时间 + 复制（+ 用户消息的「编辑后重发」）在**内层**，显隐走 `class="group"` + `group-hover:opacity-100`；
  外层那一行不挂 `opacity`（那样会把常显的「已中断」小标一起藏掉），**流式期间整条不出现**；
  右键菜单仍然接在 `TextView` 自己的 `contextMenu` 上（内置「复制选中」+「复制这条消息」），
  **不要**在外面再包一层 `Menu.popup` —— 那会把它抢掉；
- 工具卡：一行**无框无底**的聚合行（`padding 3 12` / `RADIUS_SM` / `alignSelf: flex-start`）+ 8pt 状态点
  （绿圆 / 失败红方 / 进行中琥珀脉冲） + 三段文字（11 次要 / 10 次要 / 11 三级）；展开态是下方一块 `bg-accent`
  （`padding 7 12` / `marginTop 4` / `marginLeft 25`）。连做 10 次调用时屏幕上应该是 10 行灰字，**不是一叠黄卡**。

⚠️ **“悬停才显形”只能用 `group-hover:` 类，不许在行里建 signal**：`List` 会回收单元格，
行内 signal 的生命周期跟不上；`group-hover:` 由框架在原生状态层应用（不跑 JS）。
已验证：`app.hover()` 能驱动、`app.viewStyle()` 能读到 `opacity` 从 0 变 1（`src/dev/ui-probe`）。

⚠️ **行内要“记住”的东西放页面层**（展开态、量到的高度）：行里不能建 signal，也不能指望单元格不被回收。
两个实例：展开态存在 `HostScreen` 的 `expandedKeys`（按行 key）；超长消息的自然高度存在
`HostMessages` 的 `heights` 表（按消息 id，取 `max(旧值, 新值)`，见 `11 §3.3`）。
附带一条前提：`style` 里的表达式会跟着 signal **重算**（`ui-probe` 钉着，`height: flip() ? 40 : 10`）。

待应答交互（审批 / 提问）区**不是本机模式自己的**：卡片实现只有 [`src/screens/interactions/`](src/screens/interactions)
一份，本机模式只提供 `InteractionAnswerer` / `InteractionCardEntry`（结构类型）与载荷适配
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

## 4. 布局（只有一种）

客端（手机 / 平板的自适应骨架）已于 2026-10 整体移除（见 `docs/nsh-client/08` §8.36），
现在只有**桌面骨架**一种：

| 项 | 值 | 落点 |
|---|---|---|
| 侧栏 | 默认 260，可拖 180–500，可收起 | `domain/layout.ts`（`clampHostSidebarWidth`）+ §8.13 |
| 窗口 | 1200×800 默认、最小 1000×600，标题栏自绘（`titleBar: hidden`，高 30） | `nsh.json` / `App.tsx` |
| 主区 | 工具栏 42 + 消息流 + 输入区；面板（检索 / 模型 / 压缩 / 目录）占满主区，设置是右侧抽屉 | `screens/host/index.tsx` |

**为什么读 `windowSize()`**：nsh 没有 Tailwind 的响应式前缀（`md:` 一类不会生效），
断点只能由代码算。计划里「只用 platform.desktop 与断点」在这里落成「platform.desktop + 纯函数断点」。

## 5. 动效

| 场景 | 实现 | 令牌 |
|---|---|---|
| 按钮按下 | `scale` 0.96（90ms）/ 回 1（120ms），另加 `activeStyle` 透明度 | `motion.press` |
| 窗口条三颗按钮 | 关闭键悬停旋 **90° / 300ms**（最小化不转：横线转 180° 是同形，视觉空操作）；悬停底走 `hoverStyle` | `DURATION.slow` |
| 欢迎态字标 | logo scale **0.8 → 1.1 → 1** + 淡入，**500ms**（减动效时直接落终点） | `logoInMotion` |
| 侧栏「在忙」状态点 | 6pt 圆点呼吸（容度 1↔0.6）+ 14pt 涟漪（0.8↔1.35、0.6↔0），均 **1500ms 无限**；换走 / 不在忙时停回静止态 | `DOT_PULSE_*` / `RIPPLE_*` |
| 侧栏分组折叠 | **无高度动画**（直接换行数据）；箭头 `transform` 旋转 **200ms**（收起 -90°） | `DURATION.base` |
| 侧栏搜索聚焦 | 底变白 + 描边转主色，走 `focusWithinStyle`（**原生状态样式**，不经 JS，所以打字不重插 `Input`） | — |
| 工具栏图标按钮 | 悬停底 `accent`；面板开着时底 `accent` + 字形主色（**静态**，不闪） | — |
| 「回到最新」浮层 | 出现 / 消失**无动画**（浮层不参与布局，不会推动列表） | — |
| 审批 / 提问卡出现 | 淡入 120ms + 上移 6pt | `motion.enter` |
| 错误条 / 提示条 | 同 `motion.enter`，且不自动消失 | `motion.enter` |
| 工具卡展开 | 无动画（`expandedKeys` 直接换渲染）；箭头 `transform` 旋转 **200ms**（展开 180°） | `DURATION.shape` |
| 工具卡状态点 | 失败红方 / 成功绿圆 / 进行中琥珀 + `animationName: 'pulse'` **1000ms 无限**（原生动画，不建 `AnimatedValue`）；减动效时不给这两个字段 | `motion.pulse` |
| 消息动作条 | 时间 / 复制在**内层**：默认 `opacity: 0`，悬停这条消息 → `group-hover:opacity-100`，`transitionProperty: opacity` **150ms**；外层那一行不透明（「已中断」常显），流式期间整条不渲染 | `DURATION.base` |
| 超长消息折叠 / 展开 | 高度**无动画**（折叠只是一个 `maxHeight` 上限，动画它要逐帧量高）；底部渐隐是静态层；「显示更多」的箭头 `transform` 旋转 **180° / 150ms** | `DURATION.base` |
| 「AI 正在…」波浪字 | 每个字一条 `keyframes`（`transform: translateY` 0 → −6 → 0）**700ms / ease-in-out / 无限**，相邻字相位差 **80ms**（`waveTiming(index)`）；减动效时不动、字仍在 | `WAVE_*` |
| Toast | 入场 **300ms**（`opacity 0→1` + `scale 0→1`）；**无出场**（`createMotion` 只有 `enter`） | `DURATION.large` |
| 流式光标 | 正文 / 思考末尾的 7×20 主色方块，`keyframes` 亮→灭→亮 **1200ms 无限**；减动效时常亮 | `BLINK_*` |
| 流式正文追加 | **无动画**（每帧都在变，动画只会抖；靠 `TextView` 的 `options.streaming` 只重排变化的块）| — |
| 流式思考追加 | 同正文；标题行改说「正在思考…」（桌面端那时**没有**标题行，§7 偏差 16），左侧竖线 `keyframes` 透明度 1 → 0.3 → 1 循环 1500ms（「还在想」的唯一动效信号），思考结束即停回 0.4 静止 | `motion.pulse`（1500ms）|
| 思考块箭头 | **展开态常显 ▾**（`opacity` 无过渡）；文本收起时 `opacity-0 group-hover:opacity-100`（▸，悬停标题行才出现）；两态都只有 `transform` 200ms | `DURATION.shape` |
| 思考块收起（正文到达）| **无动画**：高度是任意长度 Markdown，与工具卡展开同一个理由（§7 偏差 2）| — |
| 上滑回补 | **无动画**，靠 `scrollToIndex` 保持阅读位置 | — |
| 新消息入流 | **无动画**（`List` 会回收单元格，动画会在往回滚时重播） | — |
| 右键菜单 / 确认框 | 框架自带（`ContextMenu` 弹出定位与 `Dialog` 的 `slide` 入场），**不自绘** | — |
| 设置抽屉 / 分组切换 | 框架自带（`Sheet` 从右滑入 + 遮罩淡入；`Tabs` 的选中块弹簧滑过去），**不自绘** | — |
| 卡片被电脑处理 | 无退场动画（见 §7 偏差） | `motion.exit`（未做） |

**令牌**都在 [`src/ui/motion.ts`](src/ui/motion.ts)：时长五档 `DURATION`（100/120/150/200/300）、
曲线 `EASING`（`base` / `out` / `inOut` / `pop` = `[0.16, 1, 0.3, 1]`）、
循环关键帧 `PULSE_*` / `DOT_PULSE_*` / `RIPPLE_*` / `WAVE_*` / `BLINK_*` / `SPIN_*`。
**页面里不写裸毫秒**：要给一个新时长，先在 `DURATION` 里加档。

**减动效**：`createMotion` / `motion.play` 默认尊重系统「减少动效」设置（值直接落到终点），
按钮的按压缩放另外用 `reduceMotion()` 显式挡掉。任何地方都不许写 `ignoreReduceMotion: true`。

## 6. 文案

集中在 [`src/domain/copy.ts`](src/domain/copy.ts)（中文基准表 `copyZh`），英文在
[`src/domain/copy-en.ts`](src/domain/copy-en.ts)（`CopyTable = typeof copyZh`，**漏一条编译就红**）。
按功能分组：会话列表 / 消息流 / 工具卡 / 运行态 / 输入区 / 待应答交互 / 设置各分组 / 页面标题与空态。

三条口径：

- **失败要说「我该做什么」**（不是「被拒绝」）；
- **两种「没有」不许混**：还没拉到（`正在读取…`）与确实没有（`这个会话还没有消息`）；
- **新增一条文案就写两份**（英文漏了 TS 会报；但**值写成空串不会报**，`copy.test.ts` 钉了这条）。

**`copy` 是一个 Proxy**（B16）：每次读都问一次当前语言（`locale()` 是 signal），所以切语言时
在渲染期读过它的地方会重排。两条约束：

1. **模块顶层不要读 `copy.xxx`** —— 那样会被钉死在加载时那门语言（`settings-sheet.tsx` 的
   `groups()` / `settings-rules.tsx` 的 `kinds()` 就是为此刻意写成函数）；
2. **带参数的文案写成函数**（英文要拼复数 / 语序不同），不要用字符串模板占位符。

## 7. 已知偏差与未验证

1. **`motion.exit`（卡片淡出 160ms）未做**：卡片的生命周期在 `state/interactions.ts`，
   要淡出就得让「电脑已处理」的卡片在屏幕上多留 160ms（还要防重连时复活）。收益不抵复杂度，一期不做。
2. **工具卡展开没有高度动画**：`Collapsible` 的高度动画需要固定高度，而这里是任意长度的 Markdown。
3. **本机模式的桌面骨架是简化版**：侧栏可拖宽（180–500）/ 可收起（也能用 `mod+b`），拖宽带上有握柄（静止透明、
   悬停才显形，§3），快捷键只做了四颗（见 §8，不是桌面端全套）；会话行有**右键菜单**
   （置顶 / 归档 / 重命名 / 删除，删除走确认框；底部另留一颗「会话操作」当第二入口，§8.30），
   归档的会话默认收起；工具栏五颗分两档（**带数据的**目录 / 模型是 `outline` 描边按钮，
   **纯动作**压缩 / 搜索 / 设置是 28×28 图标 + tooltip；全是 `store.current()` 为空时不长出口）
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
9. **图片：等比缩略 + 点开预览，没有左右切换 / 缩放拖拽**：缩略**按原比例**排（不写宽高的 `<Image>` 按原图尺寸排，
   只限高 210；见 B4 偏差 26），点开是全屏 `Dialog` 里一块 840×520 的 `objectFit: contain` 画布。
   多图仍要逐张点开，没有滑动切换。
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

14. **消息动作：悬停动作条 + 右键菜单两处同源**（B4 补齐了动作条）：「复制这条消息 / 编辑后重发」两条动作
    既在悬停才显形的动作条上，也在右键菜单里；「编辑后重发」**只把正文放回输入框，原消息保留** —— 引擎
    没有「删掉这条及其之后的回合」的能力，界面不能假装它被取代。
    「已中断」已对齐（读 core 的 `ui_data.pending` / `interrupted`，见 11 篇 §6 状态 ④）；
    「耗时 / 删除」没做：前者引擎没有这个字段（桌面端是前端算完写进 `ui_data`），后者没有引擎能力。

15. **忙时发送 = 按会话排队，且队列不落盘**：`HostStore.queues` 只在内存里（切会话 / 重开不丢，关应用就没了）；
    `run-end` 后自动放行下一条，发失败的那条放回队首。没做「排队项可编辑」「延迟发送（定时）」与
    桌面端的队列面板那一套。真窗口下的观感（切会话 + 后台跑完交叠）未验。

16. **思考用时取自引擎，思考中不显示计时**：值来自 `Message.reasoning_elapsed_ms`（core 在阶段边界 / 定稿时写入，
    与桌面端同一份数据），显示在标题行（`xs` / `text-muted-foreground-weak` / `marginLeft: 2`）。
    **思考中**没有这个数（引擎那时还没算），所以流式那一段只显示「正在思考…」不定时 —— 与桌面端一致。
    另：桌面端在「没有正文」时**整行标题都不渲染**（`{showContent && …}`，它那句「思考中...」实际走不到），
    本端保留一行标题；取舍见 `docs/nsh-client/ui-parity/12` §8 第 3 条。

17. **数据根目前与桌面端分开（共库开关已就绪，默认关）**：`App.tsx` 的 `SHARED_DATA_ROOT = false`
    → 用本机模式自己的数据根（`process.dataDir`）；改成 `true` → `<平台数据根>/JianWeichen.virlen`
    （零迁移，会话 / 设置 / 附件 / 技能都在那一份里），代价是两个进程不能同时跑：引擎打开前会探
    桌面端的单实例互斥体，在跑就拒开；反方向（NSH 开着时开桌面端）拦不住 —— 只有设置面板里那条
    红条（`hostDataConflict`）在提醒。⚠️ 开关必须是**常量**：App 一挂载就会 `open()`，任何按运行时
    条件推断（如 `process.dataDir !== null`）的写法在无头用例里都会打开用户真实库（踩过，见 08 §8.28）。

18. **设置面只搬了「引擎真会读」的键**：抽屉里不给默认值也不夹数，有效值与区间都来自 Rust
    （`host_settings::snapshot` / `apply_patch`）。脱壳规则与搜索源**都有完整的行级编辑器**
    （规则：文本 / 正则 / JS 三种匹配 + 前缀 / 后缀 / 完全比较 + 大小写；搜索源：类型 / baseUrl / key，
    key 永不回传、留空即保持原值），只是它们自带保存（行级增删改，不混进底部草稿）。

19. **消息只取尾部窗口，往上分页**：开会话只回最近 60 条（`hasMore` / `oldestRowid`），更早的由
    `HostStore.loadOlderMessages` 补 —— 贴顶自动补（`List` 的 `onLoadMoreAtStart`）或点顶部那枚
    `host-load-older`；一次补到「≥ 20 行且页边界落在 `user`」，最多 5 页（行数用 `buildRows` 算，
    不另写一份判据）。没有「跳到指定消息 / 按日期跳」；检索跳转太早时会自己一页页找（上限 10 次）。

20. **设置抽屉与桌面端的两处差异**：① 宽度固定 680（桌面端是 `min(680px,100%)`，为高缩放下不被挤出屏；
    本端窗口最小宽 1000，680 永远放得下）；② **保存条常显**（桌面端即时生效、没有这条；本端是「草稿 + 保存」，
    共库时另一个进程随时可能在改同一张表，`apply_patch` 只接受变化键 —— 见偏差 28）。
    左列分组**已有图标**（B6 补齐，照桌面端 `settings-nav` 那一套：外观 system / 聊天 message / 数据 folder /
    安全 lock / 请求 tool / 图片 compass / 记忆 pin / 搜索 search / 存储 storage / 快捷输入 quick-input /
    模型服务 settings / 关于 info）。

21. **设置分组仍是桌面端的子集（§8.32）**：NSH 端 12 组 ↔ 桌面端 17 组。少的两类：
    ① **宿主没有对应物**：「代码显示」（无 Monaco）/「浏览器」（无内嵌 webview 标签）——
    搬过来只能改一个没有消费方的键；② **能力域未桥到本宿主**：「Agent 管理」「技能」「MCP」
    「Hook 插件」「知识库」—— 它们背后是 `src-tauri/src/commands/{agent,mcp,hooks,rag}.rs`，
    `HostEngine` 里一个方法都没有；其中 Agent 与技能还先要把 `sessions.agent_id` / `sessions.skills`
    写进会话（本端恒 `None`，引擎不会用）。这五个分组做出来只会是「能改但改完没效果」。
    另外「通用」里的**界面缩放**仍没有对应物（nsh 没有全局 zoom / density；见偏差 38），
    字体大小与主题色 **B16 已补**。

22. **B1（UI 1:1 地基）过后变了外观的控件** —— 这是「有意对齐桌面端」，不是回退：
    ① `Button` 圆角 10 → **8**（设置页 `.btn-primary` / `.btn-secondary` 的真值；桌面端另有 6 与 10 的局部变体，
    留到 B6 逐一加变体）；`IconButton` 10 → **6**（`.icon-btn` 28×28 的真值）；`Card` 默认圆角 10 → **8**。
    ② 标题栏应用名 **12/600 → 14/400**、logo **16 → 20**、品牌底改 `primary-bar`（深色下比 `primary` 暗一档）。
    ③ `Badge` 默认形状 `tag`（4pt），新增 `pill`；徽章字 11 → `font('xs')`（同一个值，只是走档位）。
    ④ `Banner variant="info"` 从灰底改成 `info-soft` / `info` 蓝调（桌面端「正在重试」条的颜色）。
    ⑤ 浮层开始有投影：`ContextMenu` 用 `shadowMd()`、`Drawer` 用 `shadowDrawer()`；**消息 / 卡片仍然没有**。
    ⑥ 菜单：外框 10 → 6、菜单项 8 → 4、字 13 → `font('sm')`（12）、危险项文字色改 `danger`。
    ⑦ `MONO_FONT` 改成桌面端那一串（`Consolas` 打头，`Cascadia Code` 在后）。
    → 逐项可对照 `docs/nsh-client/ui-parity/02–06` 篇的「真值」表；真窗口截图对拍（DoD 七问）本轮**未做**（在开发沙箱里）。

23. **B2（窗口壳）对齐与两处未做**：标题栏数值全部对齐（左内距 5 / logo 20 / 应用名 14-400 / 三颗 30×30 /
    悬停底 `primary-hover`（亮 `#453dc7` / 暗 `#8b85ee`）/ 关闭键悬停转 90°、0.3s）；三颗字形改**自绘细线**
    （墨迹 10pt，与桌面端 16 画布里的图形同量级；图标集是 24 画布实心形，换上去又粗又小）。
    未做：① 整条 `brightness(1.1)`（nsh 无 `filter`）；② 内容区三边 1px 外框 + `--window-bg`
    —— 它依赖「窗口条上提到 `App.tsx` 根上」，否则会连标题栏一起框住，见 `docs/nsh-client/ui-parity/07 §3.2`。

24. **窗口条已在整窗层**（B3 修正了 B2 的偏差）：`TitleBar` 上提到 `App.tsx` 根上，
    整窗都有了拖动区与系统三颗按钮；内容区三边 1px 外框 + `window-bg` 底色同时在那一层落的（见偏差 25）。

25. **B3（骨架）对齐与四处偏差**：侧栏（两行式会话行 / 32 高分组头 + 计数胶囊 + 组内选中竖条 / 26 高胶囊搜索框 /
    头区 `padding: 12` + 底边 / `sidebar` 底色）、主区头部（42 高 / 内距 8 / 开关 32-18 / 图标按钮 28 + tooltip /
    目录与模型 `outline` / 欢迎态 22 + 80 + logo 入场）、消息流（行距 `16 20` / 左缘 28 / 气泡 90% / 回到最新浮层圆钮）。
    四处偏差：① 分组头只留箭头（无「图标↔箭头同格」—— 逐行 hover 需要行内 signal，而 `List` 回收单元格）；
    ② 会话行行距统一 3（桌面端组内 1）；③ 新建按钮内距 14（桌面端 `0 12`）；④ 拖宽带仍是 4×32 圆角拇指（没改 2pt 竖线）。
    未做：消息锚点列表（右侧小点）、滚动条主题（平台默认）、视图 tab（只剩一个 tab）。
    补记（B4 发现）：偏差 ① 现在**有解**了 —— `class="group"` + `group-hover:` 是原生状态样式、
    不跑 JS 也不建 signal，所以「图标↔箭头同格 + 悬停换箭头」可以补（待到下一次改侧栏时一并做）。

26. **B4（内容批）对齐与两处未做**：气泡（用户 `8 12` + `primary-fill`、助手 `10 14` + `assistant-bubble`、
    大角 16 / 尖角 4、右外边距 18）、**超长折叠**（用户气泡 > 0.7 窗高 → 0.4 窗高 + 100px 同色渐隐 +「显示更多 / 收起」，
    判据来自页面层的高度测量表：`TextView` 没有内容高回调，只能包一层 `onLayout`，而行里不能建 signal ——
    表存 `max(旧值, 新值)`，所以折叠态把自己量小也拉不回去）、图片（按原图尺寸等比 + 高不过 210 + 圆角 8 + 1px 描边 + `gap 8`）、
    动作条（时间 + 复制 + 用户消息的「编辑」）、思考块（正文 40% 不透明 / 行高相对推导 / 用时三级色 +
    2pt 左边距 / 箭头**展开态常显、文本收起时悬停标题行才显**）、流式光标（`streamingCaret`）、工具卡（无框无底的聚合行 + 8pt 状态点 + 三段文字 +
    展开块）、工具组（组头 + 工具名胶囊 + 左 1px 竖线）、Markdown 读数排版（`ui/markdown.ts`：
    深色代码块 / 行内代码 / 引用块 / 表格 / 列表 / 分隔线）。
    气泡列**没有 `gap`**（桌面端 `.message-body` 也是纯列排）：思考块下 4 / 显示更多上 2 / 动作条上 4，
    全由孩子自己的外边距给 —— 一加回 `gap`，三处就各多出 2–6pt。
    未做：① 动作条缺「耗时 / 删除」（引擎没有「本轮耗时」字段，也没有删单条的能力；
    「已中断」已对齐）。代码块全屏已在 B7 解决（偏差 29）。
    折叠的两处取舍：窗宽拉大后判据会滞后（表里是历史最大值）；展开 / 收起不补偿滚动锚点（交给 `List` 跟随）。
    ⚠️ **验证缺口**：`styles.*` 不落到 `TextView` 的宿主视图上，`app.viewStyle()` 查不到 ——
    Markdown 改完长什么样**只能靠真窗口看**（本轮开发沙箱无显示后端）。

27. **B5（交互批）对齐与两处未做**：输入区从「一条横排」改成桌面端的**大容器**（圆角 12 / 内距 `6 6 6 12` /
    `input` 底 / `focusWithinStyle` 聚焦变白 + 主色描边）；文本域 68–200；工具条左「添图」右「发送 / 停止」，
    两颗都是 **48×36 纯图标**（空输入 `opacity 0.5` 且不可点）；待发图 **64×64** + 隐藏式移除键（`group-hover`）；
    「AI 正在…」从消息列表 footer 搬到**输入区上方的波浪浮层**（逐字 `keyframes` / 相位 80ms / `pointerEvents: none`）；
    待应答卡换成行内卡尺寸（外框 6 / 头 8 / 体 `0 10 8` / 真圆点选项 / `Button xs` / 「N 个待你回答」）；
    浮层：`ui/layers.ts` + **Toast**（屏幕正中、1.6s 自散，接管了原来的 `notice` 条）+ ContextMenu 六项细调。
    未做：① **卡片位置没搬到消息流 footer**（代码注释里的刻意取舍：AI 卡在那里等，切面板不能弄丢）；
    ② `Modal` 控件（无消费者）；③ toast 出场动画（`createMotion` 无 exit）。
    ⚠️ **验证缺口**：波浪字 / toast 入场 / 波浪振幅的真观感与 CPU 占用未在真窗口看过（无显示后端）。

28. **B6（设置与收尾）对齐与三处偏差**：设置抽屉按桌面端 `general-settings.scss` 重做了一遍骨架 ——
    左列 180 + `sidebar` 底 + 导航外距 8 + 每项 `10 12` / 圆角 8 / `margin-bottom 5` / 图标 18 + `gap 8` /
    选中 = `accent-strong` 填实 + 主色字 600 + 图标同色；内容内距 **24**、分组标题 **16/600/行高 40 + 底边 + 吸顶**、
    行 `padding: 12 0` + 底边（末行无）、行标题 **14/500**、行说明 12。控件族补了三个：
    `ui/settings-form.tsx`（`SettingSection` / `SettingRow`：12 个分组只有这一处答案）、
    `ui/segmented.tsx`（分段控件：`input` 底轨道 + `control-active` 凸起块 + `SHADOW_SEGMENT`，底座是 `Tabs`，
    弹簧与键盘都是原生的）、`ui/toggle.tsx`（真开关：44×24 轨道 / 20 滑块 / 开启 `primary` / 关闭新 token
    `toggle-off` / 0.2s 过渡，底座是 `nsh/base` 的 `Switch`）。
    三处偏差：① **保存条常显**（桌面端即时生效，没有这条；隐藏它反而分不清「存过了」和「没改过」）；
    ② **没有 `Select` 下拉**：本端枚举项都 ≤4 档，分段控件更省一次点击也不吃浮层层级；
    ③ 分组标题的底边线是**满宽**（桌面端也满宽，但 `position: sticky` 在 nsh 里贴的是滚动容器上沿，
    滚动时标题块会盖住行 —— 真窗口观感未验）。
    未做：17 组里少的那 5 组仍是能力域缺口（偏差 21）；**主题色 9 档 / 字号三档 B16 已补**，
    只剩界面缩放无通道（偏差 38）。

29. **B7（真机截图通道 + 最后三件）**：这一轮最大的产出不是功能，是**验证通道** ——
    `nsh test <file> --target windows` 会起真 Windows 宿主，那时 `app.screenshot()` 才出图（headless 明确「draws nothing」）。
    固化在 `src/dev/shots.test.tsx`（11 条：设置×2 / 消息流 / 检索面板 / 代码块全屏 / 清单卡 / 滚动条 / 锚点 / 命令输出 ANSI / 文件树 / 输入区有图，产物 `tmp-shots-*.png` 已 gitignore）；
    无头下这 11 条只跑导航（`screenshot` 拒绝「needs a real platform」时吞掉该错，其余错误照抛）。
    ① **抓到并修掉一个 333 条用例全绿也看不见的 bug**：`Toggle` 的滑块用 `thumbStyle.transform: translateX`
    在真机上甩到轨道外（截图里胶囊被咬掉一口）；改用 `marginLeft`（`position:'absolute', right:2` 同样可行）。
    布局断言只量轨道（44×24 是对的），无头又画不出图 —— 这类错误只有截图能抓。
    ② **三件落地**：右侧锚点列表（`ListRef.measureScrollPosition` 直接给视口首行，**不需要**自建行偏移表；>12 条等距抽样；
    容器底色是 `background` 而非 `primary` —— 桌面端 `--bg-primary` 是页面底色）、代码块全屏（`codeBlockActions`
    自加 `expand` 项 + `Dialog` 重画 + 语言标）、`todo_write` 清单卡（三档状态靠**形状**分：勾 / 实心圆 / 空心圆）。
    ③ **顺带修两处浮层**：`Dialog` 默认是**贴顶 sheet**（补 `style={{flex:1, alignItems, justifyContent:'center'}}`，`ImageViewer`
    一并）；`Dialog` 遮罩盖不住**同级**绝对定位浮层（「回到最新」圆钮亮在遮罩上）→ 有浮层时不渲染它。
    ④ **滚动条主题做了但不出条**：全局 `Scrollbar.setTheme` / `mode: 'always'` / `List` 上逐视图 `scrollbar`
    三种写法在本平台都画不出来；配置留在 `ui/scrollbar.ts` 并记入 19 H5（**不要据此认为已对齐**）。
    ⑤ **真机与无头的三个差异面**（实测 33 条：30 过 / 3 红）：2 条是 `setLifecycle('background')` 这类
    headless-only API 在真机无效（不是产品问题），1 条是 **DPR 舍入**（`expect 45` 实得 `44.66666793823242`）——
    所以真机断言要带 ±1pt 容差，否则会在 CI 里假红。
    未做：输入区拖拽 —— 桌面宿主 `onFileDrop` 只给 `uris`（`files` 为空），读内容需要 `capabilities.fs.read`（未授权）。

30. **B9（ANSI 简化版）**：19 篇 B1 的「将来」兑现成 300 行 —— `domain/ansi.ts` 管语义（SGR / 256 色与真彩按通道近似 /
    `\r` 回行首重画），`ui/ansi-text.tsx` 管外观（16 个 `ansi-*` token + 与 Markdown 代码块共用的 `codeBlockSurface()`）。
    ① **先探针后写码**：`<Text>` 里嵌套 `<Text>` 结构上成立（文本拼成 `abbc`），但子 span **不是可查询视图**
    （子 `testID` 的 `count` 命中 0，`layout` 也是 null）—— 「颜色对不对」在无头里根本问不出来，只能真机截图看。
    所以回归判据只能是「文本里不再出现 `\x1b` / `[1m`」+「`\r` 重画只留最后一次」，颜色交给
    `shots.test.tsx` 的 `ansi-output` 那张图（图里能同时看到黄警告 / 蓝箭头 / 绿 Compiling / 红 error）。
    ② **token 在浅深两档取同一组值**：代码块底 `code-body-bg` 两档都是 `#282c34`，用语义 token（`danger` / `success`）
    会在浅色档的深底上暗到看不清 —— 这 16 个值是按 One Dark 的深底调的。
    ③ **`\r` 不能只当时空白剥掉**：cargo / npm 用 CR 刷进度，真剥不看就留下一排半截进度行；按终端语义回行首重画才对。

31. **B10（只读文件树）**：19 篇 D1 的「将来」落地 —— 原生 `HostEngine::list_files` + `domain/file-tree.ts`
    （拍平 / 排序 / 三档图标）+ `screens/host/file-tree.tsx`（`List` 懒加载，收起不清缓存）。两条真机之外的经验：
    ① **`List` 在固定高度的盒子里必须 `class="flex-1"`**：只给父 `View` 高度、不给它撑满，它**一条都不画** ——
    无头里表现为「外壳 `id:` 查得到、里面的 `text:` 等不到」，很像「数据没回来」，实际是布局问题。
    ② **组件里提前 `return null` 之后不会再被重跑**：`HostFileTree` 原先在「还没选会话」时 `return null`，
    之后选会话再也不出现（父层重渲染也不会把它叫回来）；由父层判 `currentId()` 条件渲染才对。
    ③ **只读也得过闸**：`normalize_rel_path`（吃掉 `..`，弹到根就停）→ `resolve_safe_path` → `root_contains_path`
    三重过去才 `read_dir`；软链指到根外面就 fail-closed 报错。这条口径与原生工具是同一套，不能另写一份。

32. **B11（输入区样式对齐）**：B5 把**结构**换成了桌面端的（列 / 大容器 / 48×36 发送键），但**颜色与细节**
    还是另一样 —— 两个应用放一起一眼能看出不同，就出在这一批。全部照 `input/style.scss` 落地：
    描边**常驻**（原来只在聚焦时出现，静止态是个没边的灰块）、`hover` 与 `focus-within` 同形（桌面端就是同一个选择器）、
    图片缩略条搬进容器**内**（桌面 `.image-preview-strip` 是 `.input-wrapper` 的第一个孩子，放外面时缩略图与输入框
    像两块不相干的东西）、图片按钮换成 `.image-btn` 外观（28×28 / 圆角 6 / 1px 描边 / 图标 15 + 有图时主色描边与浅底 +
    右上角数量角标）、文本域左右内距 0（文字左距 18 → 12）+ 行高 1.5、静止高 68 → 67、工具条右侧 `gap 12`、
    发送键从 `primary-fill` 换成品牌色**本身**（桌面 `.send-btn` 吃 `--accent-color` = `--primary`，深色档两者差一截）、
    去掉 `maxWidth: 900` 居中（列表是满宽的，输入区窄一条就与消息不在同一列）。
    ① **换图标不是装饰**：`+` 在工具栏里已经代表「新建」，同一排出现两个 `+` 会读成同一个动作 —— 新增 `image` 图标（桌面 `.image-btn` 的内联 svg）。
    ② **模型切换入口也从主区工具栏搬进了工具条**（桌面端 `ModelSwitcher` 就在那个位置）：形态照
    `.model-switcher-trigger`（内距 `5 8 5 6` / 圆角 6 / Provider 小字 + 模型名 + 箭头），主区那颗删掉 ——
    同一个动作不该在屏幕上两处入口。点它仍然开主区模型面板（不是弹层，见 15 篇 §2.2）。
    ③ **仍然不合并发送 / 停止键**：桌面的停止可以顶掉发送，是因为它没有「忙时排队」；本端忙时两颗都是真实动作。
    真机只看得见颜色与位置 —— 新增 `shots.test.tsx` 的 `composer-image`（缩略条在容器内 / 角标 / 描边），
    `host-attach.test.tsx` 补 `id:host-image-count` 一条断言（角标真的挂上了）。

33. **B4 补记（思考块复在 + 真机验证）**：对照 `message-bubble.tsx` 又找出三处，其中一处是**记反了**：
    ① **箭头显隐反了** —— 桌面端 `.collapsed-icon.collapsed` 是「文本**展开**」时加的类，所以**展开态常显 ▾**、
    文本收起时 `opacity: 0`（悬停标题行才出现 ▸）。B4 时按类名反推成「收起态常显」，已在真机对照后发现改回；
    顺手把 `transition` 收窄成只有 `transform`（桌面端的 `opacity` 是瞬时的）。
    ② **气泡列的 `gap: 6` 多余** —— 桌面 `.message-body` 是纯列排，间距全由孩子自己给；去掉 `gap` 后
    思考块下 4 / 显示更多上 2 / 动作条上 4（原来分别是 6 / 8 / 10）。
    ③ **用时少 2pt**（`.reasoning-elapsed { margin-left: 2px }`）。
    验证：`shots.test.tsx` 新增 `reasoning-collapsed` / `reasoning-expanded` / `reasoning-streaming` 三张真机图
    （收起时确实什么都不画 / 展开时 ▾ 在 / 思考时「正在思考…」+ 光标跟在末尾）；`host-shell-harness`
    把箭头三态（无悬停 0 / 展开 1 / 收起后悬停标题行 1）与两条间距（4 / 4）逐个钉住。
    仍差的一条记在 `ui-parity/12` §8：**思考中保留标题行**（桌面端那时整行不渲染）。
    当时列的「单个换行被合并成空格」已在偏差 34 做掉。

34. **B12（正文软换行）**：桌面端 `.md-p { white-space: pre-wrap }` 把正文里的单个换行直接画成换行，
    而本端框架按 CommonMark 并成一个空格（真机图里两行思考黏成一行）—— 这影响**全部消息正文与思考正文**。
    `TextView` 的 `MarkdownOptions` 没有 soft-break 开关（只有 math / html / alerts / links / images /
    frontmatter / mdx / streaming），硬换行是唯一通道，所以预处理在 `domain/soft-break.ts`。
    ① **先探针后写码**：`ui-probe` 先钉住两件事 —— 单换行只量到一行（框架确实并成空格）、
    行尾两空格与行尾反斜杠都能换行（两种写法都成全）；选两空格是因为失败模式是「变回空格」而不是「露出一个反斜杠」。
    ② **只给相邻两行都是纯段落续行的位置加**：围栏代码（含未闭合）/ 列表 / 表格 / 标题 / 引用 /
    分隔线 / 任何带缩进的行一律不动 —— 那些地方的换行另有语义，动了就是改坏原文（模型给的多行代码最常见）。
    ③ **两条断言口径**：无头看无障碍文本里带不带 `\n`（框架的硬换行就是这样上报的），
    另用「展开后思考块高 - 收起时高 = 42pt（4 gap + 36 两行 + 2 段落距）」把「真的画成两行」量出来；
    真机图 `messages` 与 `reasoning-expanded` 里各能指出一处两行。
    不覆盖：**引用块内的段落**与**松散列表项里的段落**（行首带 `>` 或缩进，与围栏里的代码长得一样，靠行首分不开）。

35. **B13（深色档真机对拍）**：之前十来个 DoD 都挂着「深色档未看 —— 本端没有用例层切深色的通道」，
    **这条结论是错的**。`nsh/test` 的 `open(…, { colorScheme: 'dark' })`（或运行期 `app.setColorScheme('dark')`）
    换的是**系统外观**，而本端主题默认跟随系统（`setColorScheme('system')`），所以一条参数就到深色 ——
    不需要点设置，也不需要桌面端。
    ① **发现的真差**：「回到最新」圆钮的底用的是**不透明 `background`**（B3 当时的取舍：深色下保证图标可读），
    而桌面端是 `--primary-fg-opacity`（亮 `#ffffff80` / **暗 `#00000080`**）+ `backdrop-filter: blur(4px)`。
    亮色两档看着一样（白上的白），深色下就露馅了：碟面与页面同色，只剩一个描边飘在那里。
    修法：新增 token `primary-fg-opacity` + `backdropFilter: 'blur(4px)'` —— 深色碟面比页面**更暗**，一圈看得见。
    ② **看完的七处**（`shots.test.tsx` 六张深色图）：思考正文 40% 仍读得出且竖线在（`dark-messages`）；
    diff 的增 / 删底色与字色不发光也不糊（`dark-diff`）；代码块 / 引用 / 表格的深浅关系对（`dark-markdown`）；
    输入区层次与描边在（`dark-composer`）；设置左列选中块与开关都在（`dark-settings`）；
    待应答卡的卡底 `secondary`（`#181825`）确实比页面底（`#1e1e2e`）暗、卡「沉下去」（`dark-choice-card`）；
    图标全跟随主题色。
    ③ **两处特意记下来的「不是偏差」**：助手气泡（`#31324495`）与代码块底（`#282c34`）在深色下几乎同色、
    工具输出块反而比卡片亮 —— 这是桌面端自己的取值（代码底**不分明暗**），靠 1px 描边分层，不要顺手「修」。

36. **B14（输入区占用环）**：15 篇 §3.5 挂了很久的「建议不做」，实际**通道与数据都在** —— 用 `Canvas` 的
    `arc` 画环（桌面端是 SVG + `strokeDashoffset`），数据是压缩面板早就在用的 `context` 回包。
    ① **先探针后写码**（同 B12）：四条假设一次钉死 —— 无头里有 layout、外层按钮能接住点击、
    `draw` 里读的 signal 变了会**重画**（这条最要紧：占用变了环不动，界面上不报任何错）、
    `transform` 会作用到画布（压缩中的旋转 / 悬停缩放靠它）。
    ② **`ratio` 必须传函数**（`ratioOf`）：`draw` 只在自己读过的 signal 变化时重跑，父组件传一个数字进去时
    重渲染**不会**重画 —— 环会停在旧占用上，而这件事从界面上看不出来。
    ③ **端帽补偿与桌面端同一口径**：圆头端帽各外扩半个线宽，所以可见弧长先减一个线宽（`domain/token-ring.ts`）；
    占用 < 5% 时补偿吃光，什么都不画（不是画一个点）。
    ④ **`context` 是全局一个 signal**：切会话时它到 `openSession` 结尾才清，环必须校验 `sessionId`，
    否则会把这个会话的占用画成上一个的。数据由 `openSession` 结尾顺手拉一次（**不 await**）——
    「切会话」与「一轮结束重拉会话」（`finishRun` → `openSession`）两条路就都有值，不必再加第二个调用点。
    ⑤ 深色档：`dark-composer` 里环随主题重算（`color()` 在 `draw` 里读，是 reactive 的）—— 但轨道 `border`
    （`#2c2c30`）在容器底（`#313244`）上几乎看不见，桌面端同样如此（同吃 `--border-color`），**不是偏差**。

37. **B15（模型气泡）**：两处「和桌面端不一样」其实同根 —— **照样子抄了，但没验它到底成不成立**。
    ① **底部提示是抄出来的**：桌面端 `input/style.scss` 有 `.input-hint`，但 `src/` 里**零 JSX 引用**
    （死样式）。当时只看 SCSS 就写了一行「Enter 发送 · Shift+Enter 换行 · Ctrl+P 检索 · Ctrl+N 新会话」，
    既不对齐又白占 4pt。**已删**。教训：**样式存在 ≠ 界面存在**，抄 CSS 前先找渲染点。
    ② **「没有弹层」是旧认知**：`model-panel.tsx` 头注释写「一期没有通用弹出层（`Overlay` 要自己管锚点）」，
    实际 `nsh/base` 有 `Popover`（锚点 / 点外 / Escape / 另一侧没空间翻转 / 跟随触发器滚动 / 进出场 class /
    `onPosition`）。模型切换已改成向上弹的 300 宽气泡，推理强度与 Provider 管理仍从底部入口进主区面板。
    ③ **探针钉住四条平台事实**（[`docs/nsh-client/08-host-spike.md`](../docs/nsh-client/08-host-spike.md) §8.42）：
    无头可测；检索框聚焦时 **↑↓ / Enter 能到 `keymap`**（`when: 'always'` + `overFocused: true`，Enter 还能抢走输入框的 submit）；
    **Escape 抢不过框架**（`closeOnEscape` 只能控制关不关，不能把键放行 → 本端 Escape 直接关，清词用 ×）；
    **点外关闭真机行、无头不行**（界面用例不能拿它当判据）。
    ④ **模型清单改在 `store.open()` 的 ready 之后拉**：以前只有打开主区面板才拉，气泡从输入区直接开就只剩空态。
    ⑤ 过滤口径**镜像**桌面端 `modals/model-options.ts`（`domain/model-options.ts`，6 条单测钉住）：
    供应商名命中整组保留、否则只留模型名命中的、空组只在过滤时去掉、顺序不重排、`start` 与 flat 对齐。

38. **B16（通用设置：语言 / 主题色 / 字号）**：三条通道都先探针验过再写码，四条可复用的事实：
    ① **`setTheme()` 是整份替换，不是合并** —— 只传 `{ light: { primary } }` 会让 theme.json 里其余
    自定义 token（`card` 从 `#fafafa` → `#ffffff`、`sidebar` / `tool` / `assistant-bubble` 全掉回 shadcn 默认）。
    所以有 `scripts/gen-theme.mjs` + 生成的 `src/theme/base-theme.ts`（门禁 `--check` 防漂移），
    主题色 = 全量 + 8 个派生 token。
    ② **字号可以用 signal 驱动**：`font(tier)` 在渲染期读全局档位 → 重排而不重建树（保焦点）。
    两个“只在换档时才暴露”的坑：**写死的 `fontSize: 12`**（B16 归了 51 处）与**模块顶层算好的表**
    （`button.tsx` 的 `SIZE` / `markdown.ts` 的 `CODE_SIZE`）。
    ③ **effect 会把即时预览刷回库里的值**：设置页三项是“预览 + 保存才落库”，而外观效果每次重渲染后
    都跑 —— 点 English 后紧接两次 `setHostLocale('zh-CN')`（TMP 日志），界面看着就是“点了没反应”。
    解法：effect 里记“上次应用过的快照引用”，同一个引用不再重复套。
    ④ **模块级常量表会被钉死在加载语言**：`copy` 改成 Proxy 后，`settings-sheet.tsx` 的 `GROUPS` /
    `search-panel.tsx` 的 `ROLES` / `settings-rules.tsx` 的 `KINDS` / `messages.tsx` 的 `CODE_ACTIONS`
    全改成了函数（或 `computed`），否则切语言后那几处不跟。
    ⑤ **测试侧读不到界面侧的语言**：`hostLocale()` 在 test bundle 与 app bundle 各一份（同进程也不行）——
    界面用例只能断言屏幕文本，不能断言模块状态。
    ⑥ **界面缩放没做**：`nsh` 8.1 只有 `setColorScheme` / `setTheme` / `setLocale` / `setSnapToWindowMargin`，
    无全局 zoom / density（`windowState().scaleFactor` 是显示器 DPI）。**不摆空控件**。
    ⑦ 英文表逐键对齐靠 TS 类型（`CopyTable = typeof copyZh`）；“值写成空串”编译不报，所以另有一条
    单测扫空值。左列分组名英文要短（`Security` / `Requests` / `Data` / `Search` / `Models`）——
    180 宽下 `Security & permissions` 会截成 `Security &…`（真机图里看到的）。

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
