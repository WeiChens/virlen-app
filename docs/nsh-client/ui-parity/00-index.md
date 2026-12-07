# NSH 端 UI 1:1 还原施工手册 · 总纲（index）

> 这一套文档回答一个问题：**把 NSH 端（`nsh/`）的界面做成与 Tauri 桌面端（`src/ui/`）看起来一样的**，
> 需要改哪些地方、按什么顺序改、怎么验收。
>
> 它是一份**目标状态**的施工图。**当前状态**的唯一源仍然是 [`nsh/DESIGN.md`](../../nsh/DESIGN.md) ——
> 那里写「现在是什么样」，这里写「应该变成什么样、怎么做到」。
> 两边冲突时：**代码 > DESIGN.md > 本文档**，并且把冲突当成待办写进 §7。

配套文档：[`docs/nsh-client/`](../) 是 NSH 端的实施记录（M0–M7 + S0/S1，含每个坑的实测结论）。
本文档集**不重复**记那些坑，只在需要时引用（形如 `08 §8.13`）。

---

## 1. 「1:1 还原」在这里的准确含义

先把不能做的事说清楚，否则整份文档会变成一张骗人的清单。

| 维度 | 是否要求逐像素一致 | 说明 |
|---|---|---|
| **颜色** | ✅ 是 | 同一个 token 名 → 同一个色值。色差只允许出现在「桌面端用了 `color-mix` 而 nsh 只能用静态 token」的地方，且必须记录 |
| **字号 / 行高** | ✅ 是 | 桌面端 10 档 `--font-size-*`，nsh 端要做同样的 10 档（见 [03](03-typography.md)） |
| **间距 / 圆角 / 描边** | ✅ 是 | 同一处同样是 8 / 12 / `border-radius: 8px`（见 [04](04-spacing-and-depth.md)） |
| **布局骨架** | ✅ 是 | 侧栏宽、工具栏高、气泡最大宽、消息列缩进，全部按桌面端的数 |
| **动效时长 / 曲线** | ✅ 是 | 桌面端 CSS 的 `0.15s ease` ↔ nsh `motion` / `keyframes` 的同一条曲线（见 [05](05-motion.md)） |
| **图标** | ✅ 是 | 同一个 SVG 的 `d`，不重画（见 [06](06-icons.md)） |
| **交互手感** | ⚠️ 尽量 | 桌面端有的（悬停动作条、拖宽、右键菜单、键盘导航）都要有；**没做的**必须在该篇「小差异」里点名 |
| **功能** | ❌ 不做 | Monaco 编辑器、xterm 终端、内嵌浏览器、3D 查看器、Git 面板、轨迹视图、token 统计页…… 见 [19](19-unreachable.md) |
| **字体本身** | ⚠️ 部分 | 桌面端用 `AlimamaAgileVF-Thin`（自带 woff2）。nsh 能不能嵌字体见 [03 §3.4](03-typography.md)；不能时用系统字体栈兜底并记录 |

一句话：**看着一样、点着一样；做不了的功能不假装有。**

---

## 2. 三类差距（施工顺序的依据）

改造清单里的每一条都属于下面三类之一。分类决定「能不能做完」，也决定它进哪一批。

### A 类 · 外观差距（能做完，逐像素可验）

桌面端有明确的数，nsh 端也有对应的表达方式，只是数不对 / 没写。

- 标题栏：桌面端应用名字号 `--font-size-base`（14）、logo 20；nsh 现在 12 / 16。
- 主区工具栏：桌面端 `--chat-toolbar-h: 42px`；nsh 现在 44。
- 助手气泡内距：桌面端 `10px 14px`；nsh 现在 `8px 12px`。
- 会话行：桌面端 `padding: 4px 8px` + 标题 11px（`--font-size-sm`）；nsh 现在另一套。
- 悬停动作条、消息锚点列表、「回到最新」圆钮、波浪字「工作中」指示器 —— 桌面端有，nsh 端没有。

**A 类是施工量的主体，也是「看着不一样」的直接原因。**

### B 类 · 实现方式差距（观感可以对齐，写法必须换）

桌面端是浏览器（WebView2），nsh 是原生渲染。同一个观感往往要用不同的写法，甚至做不到。

| 桌面端写法 | nsh 端的对应物 | 状态 |
|---|---|---|
| `transition: color .15s` | `motion` / `createAnimatedValue` / 状态样式 | ✅ 可对齐，写法不同 |
| `@keyframes` 循环动画 | `animatedValue.keyframes(keyframes, { iterations: 'infinite' })` | ✅ 已用（思考块竖线） |
| `position: absolute` 相对任意祖先 | `position: 'absolute'` + 父级 `position: 'relative'` | ✅ 支持（`types.d.ts` 的 `LayoutStyle.position`） |
| `position: sticky`（标题吸顶） | `position: 'sticky'` + `top` | ✅ 支持 |
| `box-shadow` 三档 | `boxShadow`（字符串或 `BoxShadowLayer[]`） | ✅ 支持 |
| `backdrop-filter: blur()` | `backdropFilter` | ✅ 支持（且 iOS 还有 `backdropMaterial`） |
| `z-index` 层级表 | `zIndex` | ✅ 支持，但**没有跨层级的全局栈**，见 [18 §4](18-overlays.md) |
| `:hover .child`（父悬停改子元素） | `hoverStyle` 只作用于自己；子元素看 `group` / `group-hover:` | ⚠️ 有的组合表达不了 |
| `::after` / `::before` 伪元素 | 只能落成真实 `View` | ⚠️ 装饰件要显式写 |
| `:has()` 选择器 | 无 | ❌ 用信号改写（见 [15](15-composer.md)） |
| `em` 相对字号（`2.6em` 定控件高） | `em` 可用，但计算时机与继承链不同 | ⚠️ 改成显式数 |
| CSS 变量 `var(--x)` 做样式值 | **不允许**（nsh 会把 `var(...)` 当非法值丢弃，见 `nsh/src/ui/tokens.ts` 文件头） | ❌ 只能走类名或 `token()` |
| 富文本 inline span 上的 class | span 上自定义 token 类名不上色，只能 `color()`（`08 §8.20`） | ⚠️ 已记录 |
| `@media (prefers-reduced-motion)` | `reduceMotion()` / `createMotion` 自带 | ✅ |
| 全局滚动条样式（`::-webkit-scrollbar`） | `Scrollbar` 的 `thumbStyle` / `theme` | ⚠️ 逐处给，没有全局 |
| `white-space: pre-wrap` 断行 | 框架按语言规则断行 | ⚠️ 中英混排断点略不同 |

> ⚠️ **这张表是「先查再写」的依据**：动手前先在这里找到对应关系；
> 不在表里的写法，**先查 `nsh/.nsh/types/nsh/types.d.ts` 确认有没有**，再决定。

### C 类 · 功能差距（不做，或换成另一个形态）

Monaco 代码编辑器与全屏 diff、xterm 终端、内嵌浏览器 webview、3D 模型查看、图片 OCR、
Git 面板、轨迹视图、token 统计图表、知识库/MCP/技能/Agent/Hook 五个设置分组。

**一律不做**，并在 [19](19-unreachable.md) 里逐条给出「为什么不做 + 替代形态是什么 + 用户看到什么」。
**每一篇的「小差异」小节也要带一句**，避免读者以为漏了。

---

## 3. 施工顺序：六批

理由只有一条：**先改地基，再改楼**。地基没对就改屏，每一屏都要返工。

| 批 | 名称 | 覆盖 | 为什么在这个位置 | 出口条件 | 状态 |
|---|---|---|---|---|---|
| **B1** | 地基 | [02](02-tokens.md) token · [03](03-typography.md) 字号 · [04](04-spacing-and-depth.md) 间距/圆角/阴影 · [05](05-motion.md) 动效 · [06](06-icons.md) 图标 | 后面每一屏都引用它们；改动集中在 `theme.json` / `tokens.ts` / `motion.ts` / `ui/icons/`，**几乎不碰 screens** | 五篇的「DoD」全绿；`nsh check` + `nsh test` 通过 | ✅ 2026-12 |
| **B2** | 窗口壳 | [07](07-window-shell.md) 标题栏 + 内容区 | 用户第一眼看到的是标题栏；改它不动布局，风险最低 | 同一窗口尺寸下与桌面端截图逐项对齐 | ✅ 2026-12（截图对比待真窗口） |
| **B3** | 骨架 | [08](08-sidebar.md) 侧栏 · [09](09-chat-header.md) 主区头部 · [10](10-message-list.md) 消息流 | 这三块决定「内容从哪儿开始」，气泡要靠它们定位 | 双栏骨架的每个横线 / 竖线与桌面端同位置 | ✅ 2026-12（截图画线未做） |
| **B4** | 内容 | [11](11-message-bubble.md) 气泡 · [12](12-reasoning-and-stream.md) 思考与流式 · [13](13-markdown-and-code.md) Markdown/代码 · [14](14-tool-cards.md) 工具卡 | 对话本体。前一批没对齐时，这一批无法判断「差多少」 | 四条短样例（纯文本 / 思考+正文 / 带代码块 / 带工具调用）与桌面端同屏对比 | ✅ 2026-12（代码侧已对，含超长折叠；**同屏对比未做**，见 [20 §2.1](20-roadmap.md)；2026-10 补了 [11](11-message-bubble.md) 的「已中断」小标与「流式不出动作条」（[08 §8.37](../08-host-spike.md)）、[12](12-reasoning-and-stream.md) 的箭头显隐纠偏 + 气泡列去 `gap` + 三张真机图（[08 §8.38](../08-host-spike.md)）） |
| **B5** | 交互 | [15](15-composer.md) 输入区 · [16](16-interactions.md) 待应答卡 · [18](18-overlays.md) 浮层族 | 输入区依赖气泡的列宽；浮层依赖前四批的层级 | 每类浮层有一张截图 + 一条无头用例 | ✅ 2026-12（输入区列式容器 + 48×36 发送键 + 波浪字浮层；卡片对齐行内卡尺寸；`ui/layers.ts` + Toast + ContextMenu 六项。**未做**：截图 / 层叠实验 / Modal 控件） |
| **B6** | 设置与收尾 | [17](17-settings.md) 设置抽屉 · [19](19-unreachable.md) 不可还原清单 · [20](20-roadmap.md) 剩余项 | 设置是「壳内的另一套表单」，最后做 | 抽屉与桌面端 12 组逐个对齐；19 篇清单每一条都有结论 | ✅ 2026-12（设置骨架重做 + 三个新控件：`SettingSection`/`SettingRow` / `Segmented` / `Toggle`；导航图标 + 选中填实 + 内容 24 + 吸顶标题；19 篇五处「待查」全部落实到结论，D4 图片比例改为「已能做」。**未做**：截图与人眼对拍（无显示后端）、左列超长时的 `Scroll`） |

> **不要跳批**。B1 里改一个 token 名，B4 里少改三十处内联字号 —— 顺序反了就是双倍返工。

| **B7** | 补遗留（真机验 + 最后三件 + 拖拽） | [10](10-message-list.md) 锚点/滚动条 · [13](13-markdown-and-code.md) 全屏 · [14](14-tool-cards.md) 清卡片 · [15](15-composer.md) 拖拽/粘贴 | B6 的四条遗留都源于「无显示后端」，先把**截图通道**打开 | 每项都有 `--target windows` 截图；三关全绿 | ✅ 2026-12（锚点列表 / 代码块全屏 / `todo_write` 清单卡 / `Scrollbar` 主题（本平台不出条）；`src/dev/shots.test.tsx` 截图批；另修真机才看得见的 `Toggle` 滑块、`Dialog` 贴顶、浮层压在遮罩上。补完：**输入区拖拽 / 粘贴本地图片**——`onFileDrop` 在原生平台只给 `uris`，且 JS 的 `fs/promises.readFile` 在**任何测试宿主**都被 `capabilities.fs.read` 拒，故读文件放原生 `attach_image_path`；`pasted.files`（截图）仍走字节） |

> B7 不是新一批功能，是「把 B0–B6 的验证缺口补上」：`nsh test <file> --target windows` 会起真宿主，
> 那时 `app.screenshot()` 才出图（headless 明确「draws nothing」）。**无头仍是主门禁**（真机要显示后端，不进 CI）。
> 真机差异面已收口（`host-shell-harness` 33 条：无头 33 绿 / 真机 33 绿）。两个根因都不是 headless-only API：
> ① 通知两条要「窗口在后台」，而真机跑用例时窗口有焦点，nsh 又没有窗口级 `blur()` → 前台判据改成**可注入**（`HostScreen.foreground`）；
> ② `--target windows` 的布局是「设备像素 ÷ DPR」的浮点数（同一个 45 量到 `44.66666793823242`）→ 像素断言统一走 `expectPt`（±1pt）。
> 详见 [08 §8.35](../08-host-spike.md)。
> **全量真机基线**：`nsh test --target windows` 253 条 → 246 过 / 7 红，七条全是同一个模式边界
> （`could not load module 'virlen-nsh-native'`：测试文件自己不能运行期 import 原生模块，那是 app bundle 的特权）。
> 别手敲全量：`node nsh/scripts/test-windows.mjs <file>` 只跑那一个（**不给参数就报错**），`--all` 才是全量。

| **B8** | 交互收尾（四项半天活） | [16](16-interactions.md) 待应答卡位置 · [17](17-settings.md) 左列 `Scroll` · [11](11-message-bubble.md) 摘要卡右键 · [15](15-composer.md) 动效 | B7 已把真机通道打开，四项都能当场验 | 四项各自有可复现的用例（无头或真机） | ✅ 2026-12（对话面板的待应答卡进消息流 footer，其余四面板仍常驻；设置左列可滚；摘要卡右键「转移到新对话」——**为此新增了原生方法** `host.rs::transfer_summary`；`src/dev/motion-shots.test.tsx` 用两帧 PNG 字节对比验了波浪字与思考竖线，并配一条**静止对照**。一次性入场动效（Toast / logo）拍不到，理由写在那个文件尾） |
| **B9** | 输出可读性（xterm 简化版） | [19](19-unreachable.md) B1 · [14](14-tool-cards.md) 工具卡输出 | 19 篇里剩下的一条「将来」；纯前端、自包容，能当场用门禁钉住 | 一条用例钉「转义不露头 + `\r` 重画」，一张真机图钉「颜色真的是颜色」 | ✅ 2026-12（`domain/ansi.ts` 剥 SGR / 其它 CSI / OSC，前色归 16 个语义名 `ansi-*`（256 色与真彩按通道近似），`\r` 回行首重画；`ui/ansi-text.tsx` 与代码块共用 `codeBlockSurface()`。本机 / 客端两屏都接了。**颜色无头验不了**：span 是 `<Text>` 子元素、`testID` 命中 0，只能靠 `shots.test.tsx` 的 `ansi-output` 真机图） |
| **B10** | 文件树（只读） | [19](19-unreachable.md) D1 | 19 篇里最值钱的一条「将来」：协议早就有 `host.file.list`，缺的只是本端那层（工作量） | Rust 单测钉闸与排序，一条界面用例钉「展开才拉 + 空与错各说一句」，一张真机图钉住观感 | ✅ 2026-12（新增原生 `HostEngine::list_files`：`..` 弹到根就停 + `resolve_safe_path` + `root_contains_path` 三重过闸才 `read_dir`；`domain/file-tree.ts` 拍平 / 排序 / 三档图标；`screens/host/file-tree.tsx` 用 `List` 懒加载（收起不清缓存）。**两个坑**：`List` 在固定高度盒里必须 `flex-1`；组件里提前 `return null` 之后不会再被重跑（父层条件渲染）。门禁：`nsh test` **374 全过**、真机 harness 37/37 · 文件树 1/1 · shots 10/10） |
| **B11** | 输入区样式对齐 | [15](15-composer.md) · [06](06-icons.md) | B5 换成了桌面端的**结构**，但颜色与细节仍是另一样：放一起一眼看出不是同一个应用 | 逐条对 `input/style.scss`（描边 / 悬停 / 内距 / 行高 / 工具条间距 / 按钮外观与角标），每条都能在真机图里指出来 | ✅ 2026-12（描边常驻（原只在聚焦时出现）/ `hover` 与 `focus-within` 同形 / 图片缩略条搬进容器（桌面 `.image-preview-strip` 是 `.input-wrapper` 的第一个孩子）/ 图片按钮换 `.image-btn` 外观 + 数量角标（新增 `image` 图标，替掉借用的 `add`）/ 文本域内距 0（文字左距 18 → 12）+ 行高 1.5 / 静止高 67 / 发送键改 `bg-primary`（桌面 `.send-btn` 吃 `--accent-color`）/ 去掉 `maxWidth: 900` 封顶 / **模型切换入口从主区工具栏搬进工具条左侧**。门禁：`nsh test` **375 全过**、真机 harness 37/37 · shots 11/11 · attach 1/1） |
| **B12** | 正文换行（软换行） | [13](13-markdown-and-code.md) · [12](12-reasoning-and-stream.md) | 13 篇 §9 第 12 条：桌面端 `.md-p { white-space: pre-wrap }` 把正文里的**单个换行**画成换行，本端框架按 CommonMark 并成空格 —— 影响**全部消息正文与思考正文**（最常看见的一处排版差） | 先探针钉死「框架并成空格 / 行尾两空格真的换行」；单测逐类钉「围栏 / 列表 / 表格 / 标题 / 引用 / 缩进行都不动」；真机图里能指出「两行」 | ✅ 2026-10（`domain/soft-break.ts` + 三处调用点（正文 / 思考 / 摘要卡）；`ui-probe` 一条框架级探针 / `soft-break.test.ts` 七条单测 / `host-shell-harness` 一条正文用例 + 一条思考块高度断言（+42pt = 4 gap + 36 两行 + 2 段落距）。门禁：`nsh test` **282 全过**、真机 shots 13/13。不覆盖：引用块内段落 / 松散列表项段落） |
| **B13** | 深色档真机对拍 | [00 §4.2](#42-截图对拍唯一能验看起来一样的手段) · [10](10-message-list.md) · 11–17 各篇的 DoD | 几乎每篇 DoD 都挂着「深色档未看」，而那条「没有用例层切深色的通道」是**假阻塞** —— 花半天把通道打开，十几条待验项一次性收口 | 深浅两档都能拍；深色图里能指出「次要信息仍可读」；发现的真差当场修 | ✅ 2026-10（通道：`open({ colorScheme: 'dark' })` / `app.setColorScheme()`。六张深色图 + 一条无头断言。**修了一处真差**：「回到最新」圆钮的碟面原本是与页面同色的不透明底，换成桌面端的 `primary-fg-opacity`（亮 `#ffffff80` / **暗 `#00000080`**）+ `backdropFilter: blur(4px)`，深色下才看得见那个圆。门禁：`nsh test` **288 全过**、真机 shots **18/18**（19 张图）） |
| **B14** | 输入区占用环（token ring） | [15 §3.5](15-composer.md) · [20 §1 第 8 条](20-roadmap.md) | 15 篇里唯一还挂着「建议不做」的一条；理由是「收益只是看见占用、成本是一个自己画的环」—— 而画环的通道（`Canvas` 的 `arc`）与数据（压缩面板那个 `context` 回包）其实都在 | 三条纯函数单测（三档阈值 / 端帽补偿 / 小到画不出就不画）+ 一条界面用例（环 / tooltip / 右键两种方式 / 点击压一次）+ 两档真机图 | ✅ 2026-10（`ui/token-ring.tsx`：`Canvas` 画环、三档色、`opacity .7`、压缩中旋转、向上 tooltip；口径抽到 `domain/token-ring.ts`。数据由 `openSession` 后顺手拉的 `context` 提供（与压缩面板同一份），**必须校验 `sessionId`**（全局一个 signal）。门禁：`nsh test` **全过**、真机 shots **20/20**（新增 `token-ring` / `token-ring-critical`）） |
| **B15** | 模型气泡（把「开主区面板」改成向上弹的下拉） + 删掉多画的底部提示 | [15 §1 小差异第 3 条](15-composer.md) · §1.6 · §2.4 · [08 §8.42](../08-host-spike.md) | 两处不合理的根因相同：**照着桌面端的样子抄，但没验它到底成不成立** —— `.input-hint` 是死样式（零 JSX 引用）却抄成了一行提示；「一期没有通用弹层」是旧认知，而 `Popover` 一直都在 | 探针先钉四条（无头可测 / ↑↓ 与 Enter 能到 keymap / Escape 抢不过框架 / 点外关闭真机行无头不行）；模型过滤口径 6 条单测 + 3 条界面用例 + 1 张真机图 | ✅ 2026-10（`ui/popover.tsx` + `screens/host/model-picker.tsx` + `domain/model-options.ts`；模型清单改成 `store.open()` 后拉一次；推理强度与 Provider 管理仍从气泡底部入口进主区面板。`nsh test` **302 全过**、真机 shots **21/21**） |
| **B16** | 通用设置：语言 / 主题色 / 字体大小（界面缩放确认无通道，不做） | [17 §5 第 3、4 条](17-settings.md) · [02 §5.1](02-tokens.md) · [03 §5](03-typography.md) | 设置抽屉的「通用」组只长了一个主题三态，而桌面端那一页剩下四项全是用户每天会动的 | 先探针钉三条通道（`setTheme` / 字号 signal / `t()`+`setLocale`）+ 一条运行时事实（只传部分 token 会让其余掉回默认）；三项各自即时预览 + 单测 + 真机图；无通道的界面缩放**不摆控件** | ✅ 2026-10（`theme/accent.ts` 镜像桌面端派生（默认色 16 个值对拍）；`scripts/gen-theme.mjs` 生成 `BASE_THEME` + `--check` 门禁；`copy` 改 Proxy + `copy-en.ts`（TS 强制逐键对齐）；`FONT_LEVELS` 三档 + 51 处写死字号归位。**两个坑**：effect 会把即时预览刷回库里的值（加“应用过的快照”守卫）；模块级常量表读 `copy` 会被钉死在加载语言（改函数）。`nsh test` **317 全过**、真机 shots **24/24**） |

---

## 4. 验收方式（每批出口都跑这一套）

### 4.1 三道自动关

```powershell
cd nsh
nsh check     # 唯一的类型检查（也会生成 .nsh/types）
nsh build     # bundler 的错误：check 看不到 View 里的文字、未知 class
nsh test      # 无头用例（*.test.tsx）
```

三道都要绿。**只过 check 不算过** —— 未知的 Tailwind class 只有 `build` 会报。

### 4.2 截图对拍（唯一能验「看起来一样」的手段）

无头用例**只证明行为，不证明样子**。外观必须看真窗口。

流程：

1. 桌面端跑起来，窗口设成 **1200×800**（与 `nsh/nsh.json` 的 `defaultSize` 一致）；
2. 造同一份数据：一条用户消息（≥ 2 行）、一条带思考的 AI 回复、一个代码块、一次工具调用；
3. 两边的截图裁到同一块区域（同一坐标、同一尺寸）；
4. **逐条核对**下面七组（就是本手册每篇的「DoD 七问」）：
   圆角 / 字号 / 间距 / 对齐 / 颜色 / 状态（hover、pressed、disabled、focus）/ 动效。

> 深浅两套都要拍。nsh 里切深色**一条参数就够**：`open(…, { colorScheme: 'dark' })`（运行期是
> `app.setColorScheme('dark')`）—— 它换的是**系统外观**，而本端主题默认跟随系统，不要再去点设置。
> ⚠️ 之前这里写的是「用例上下文里切不了深色，只能人工点」—— **那条结论是错的**（`08 §8.40`），
> 深色档从此是自动门禁的一部分：`shots.test.tsx` 的 `dark-messages` / `dark-diff` / `dark-markdown` /
> `dark-composer` / `dark-settings` / `dark-choice-card` 六张图，`host-shell-harness` 还有一条「暗档 token 真的重算」的断言。

### 4.3 每篇的 DoD 七问

每一篇末尾都有一张表，逐条回答：

| # | 问 | 怎么答 |
|---|---|---|
| 1 | 圆角对不对 | 报出实际值 vs 桌面端值 |
| 2 | 字号对不对 | 同上 |
| 3 | 间距对不对 | 同上 |
| 4 | 对齐对不对 | 左缘 / 基线 / 居中，指出基准线 |
| 5 | 颜色对不对 | 亮暗两档各报一次 |
| 6 | 状态齐不齐 | hover / pressed / disabled / focus / 选中，逐个点名 |
| 7 | 动效对不对 | 有没有、多长、什么曲线、减动效时什么样 |

**答不上来就是没做完。**

---

## 5. 篇目地图

| # | 文档 | 管什么 | 主要落点（nsh 侧） | 批 |
|---|---|---|---|---|
| 00 | [总纲](00-index.md) | 定义、三类差距、顺序、验收 | — | — |
| 01 | [方法](01-method.md) | 怎么读桌面端 SCSS、怎么翻成 nsh 写法、真值提取脚本 | — | — |
| 02 | [颜色 token](02-tokens.md) | 桌面端 120+ CSS 变量 → `theme.json` | `nsh/theme.json`、`src/ui/tokens.ts` | B1 |
| 03 | [字体与排版](03-typography.md) | 10 档字号、字重、行高、字体族 | `theme.json`、`src/ui/tokens.ts`、全屏的 `fontSize` | B1 |
| 04 | [间距 · 圆角 · 描边 · 阴影](04-spacing-and-depth.md) | 间距节奏、圆角阶梯、边框与投影 | `src/ui/tokens.ts`、各控件 | B1 |
| 05 | [动效](05-motion.md) | 55 个 keyframes 与全套 transition 的对应 | `src/ui/motion.ts` | B1 |
| 06 | [图标](06-icons.md) | 65 个 SVG 的抽取管线与命名 | `src/ui/icons/`、`src/ui/icon.tsx` | B1 |
| 07 | [窗口壳](07-window-shell.md) | 标题栏、内容区边框、窗口按钮 | `src/ui/title-bar.tsx`、`nsh.json` | B2 |
| 08 | [侧栏](08-sidebar.md) | 会话列表、分组、拖宽、状态点、底部出口 | `src/screens/host/sidebar.tsx` | B3 |
| 09 | [主区头部](09-chat-header.md) | 工具栏、视图 tab、工作目录、模型入口 | `src/screens/host/index.tsx` | B3 |
| 10 | [消息流](10-message-list.md) | 行距、缩进、滚动、锚点、回到最新、错误条 | `src/screens/host/messages.tsx` | B3 |
| 11 | [消息气泡](11-message-bubble.md) | 用户/助手气泡、图片、悬停动作条、折叠 | `src/screens/host/messages.tsx` | B4 |
| 12 | [思考与流式](12-reasoning-and-stream.md) | 思考块、流式上屏、光标 | 同上 + `domain/host-messages.ts` | B4 |
| 13 | [Markdown 与代码块](13-markdown-and-code.md) | `TextView` 能改什么、不能改什么 | `TextView` 的 `styles` / `class` | B4 |
| 14 | [工具卡](14-tool-cards.md) | 折叠行形状、分组、状态点、diff | `src/screens/host/messages.tsx` | B4 |
| 15 | [输入区](15-composer.md) | 容器、工具条、环形进度、波浪字、附件、快捷输入 | `src/screens/host/composer.tsx` | B5 |
| 16 | [待应答卡片](16-interactions.md) | 授权卡 / 选择卡 / 提问卡 | `src/screens/interactions/` | B5 |
| 17 | [设置抽屉](17-settings.md) | 17 组导航（12 组有对应物）、表单骨架、控件族 | `src/screens/host/settings-*.tsx` | B6 |
| 18 | [浮层族与层级表](18-overlays.md) | Dialog / Sheet / ContextMenu / Select / Toast / Tooltip | `src/ui/*` + 各页面 | B5 |
| 19 | [不可还原清单](19-unreachable.md) | C 类逐条给结论与替代形态 | — | B6 |
| 20 | [剩余项与路线图](20-roadmap.md) | 8 个前置未知项、做完还剩什么、怎么排 | — | B6 |

### 5.1 先跑摸底（B0）

[20 §1](20-roadmap.md) 有 **8 个前置未知项**（U1–U8），它们决定了 [03](03-typography.md) /
[12](12-reasoning-and-stream.md) / [13](13-markdown-and-code.md) / [18](18-overlays.md) 等多篇怎么写。
**动手改之前先花半天摸清并回填**，否则会在错误的路径上做完整篇。

最关键的三个：

- **U2 nsh 有没有 hover 事件** —— 决定「悬停动作条」「图标旋转」「tooltip」能不能做；
- **U3 `nsh/base` 有没有 Tooltip** —— 决定工具栏能否把文字按钮换成图标；
- **U4 `TextView` 的 `styles` 能覆盖哪些键** —— 决定 Markdown 那一整篇的形态。

---

## 6. 读这份手册的方式

**要动手改一个地方**：
1. 在 [§5 篇目地图](#5-篇目地图) 找到它属于哪一篇；
2. 读那一篇的「目标真值」表 —— 里面是桌面端的原始数值与出处文件:行；
3. 读「落地方案」—— 里面是 nsh 侧怎么表达，含不能表达时的替代；
4. 改完按「DoD 七问」自查，再拍截图。

**要查「为什么 nsh 做不出这个效果」**：先看 [§2 B 类表](#b-类--实现方式差距观感可以对齐写法必须换)；
表里没有的，去 [19](19-unreachable.md)；19 里也没有的，说明**还没研究过**，不要猜。

**要新增一个 UI 需求**：先在 [02](02-tokens.md) 确认颜色角色存在，再在 [04](04-spacing-and-depth.md) 确认圆角/间距档位存在。
两者都不在时，**先加档位再写界面** —— 这是 `nsh/DESIGN.md` 的既有纪律，本手册不改变它。

---

## 7. 冲突与偏差的记账规则

改造过程中一定会出现「桌面端是 X，nsh 只能做到 Y」。这类事**必须记账**，否则下次有人看到 Y 会以为是 bug。

记账位置，按性质分：

| 性质 | 记在哪 | 例子 |
|---|---|---|
| **本屏的偏差**（只影响这一屏） | 该篇末尾的「小差异」表 | 「消息锚点列表：nsh 没有绝对定位的圆点列，改成…」 |
| **跨屏的偏差**（影响所有屏） | 该篇末尾「小差异」+ [19](19-unreachable.md) 汇总 | 「没有 `:has()` 选择器」 |
| **暂时没做、以后可能做** | [20](20-roadmap.md) | 「输入区拖高」 |
| **改了设计口径**（桌面端也要跟着改） | 先改 `nsh/DESIGN.md`，再回填本文档 | 「搜索命中底色取 40% 而不是 24%」 |

每条偏差写三样：**桌面端是什么 / nsh 端是什么 / 为什么**。
只写前两样不写第三样的，视为没写 —— 下一个人会「顺手改回去」。

---

## 8. 现状速览（写这份手册时的基线）

- NSH 端：`nsh/src/ui/` 18 个控件，`nsh/src/screens/host/` 12 屏；`nsh test` 320 例全绿。
- 桌面端：`src/ui/` 下 **86 个 `.scss`**、**65 个图标组件**、**55 个 `@keyframes`**。
- **8 个前置未知项尚未摸底**（[20 §1](20-roadmap.md)）—— 见 §5.1。
- 已对齐得比较好的部分（可以直接当样板看）：
  - 窗口标题栏的品牌底色与 30pt 高（[07](07-window-shell.md)）；
  - 思考块的形状（`padding 8/10`、圆角 8、无底色、2px 竖线、呼吸 1500ms）——见 [12](12-reasoning-and-stream.md)；
  - 设置抽屉的「右侧贴边 + 左列分组 + 右列内容」骨架（[17](17-settings.md)）。
- 差距最大的三处（按用户感知排序）：
  1. **没有图标族**：桌面端 65 个 SVG，nsh 端 8 个 —— 屏幕上近一半的视觉信息是「文字代替图标」（[06](06-icons.md)）；
  2. **字号阶梯只有 4 档**：桌面端 10 档，全站字号系统性偏小/偏大（[03](03-typography.md)）；
  3. **缺少「正在发生」的动效**：波浪字工作中指示器、消息入场、悬停动作条、视图 tab 下划线 —— 桌面端在动的地方 nsh 端是静止的（[05](05-motion.md)、[10](10-message-list.md)）。
