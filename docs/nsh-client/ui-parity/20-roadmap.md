# 20 · 剩余项与路线图

> **批**：B6 · 这一篇回答两个问题：
> ① **做完 02–18 之后还剩什么**；② **哪些前置未知项必须先摸清**（它们决定别的篇能不能开工）。

---

## 1. 前置未知项（先做这些，否则会白干）

这 8 项**必须在动手改之前摸清**。它们每一项都决定了后面若干篇的写法。

| # | 未知项 | 怎么查 | 影响哪几篇 | 若答案是「不行」 |
|---|---|---|---|---|
| **U1** | `theme.json` 能不能定义**字号 token**？ | 加 `"font-sm": "12px"` → `nsh check` → 看 `.nsh/types/nsh/tokens.d.ts` 有没有出现 | [03](03-typography.md)（整篇的路径选择） | 走路径 B（`tokens.ts` 常量），代价是不能跟随字号设置 |
| **U2** | nsh 有没有 **hover 事件**（`onHoverIn` / `onHoverOut`）？ | 查 `types.d.ts` 的 `TouchProps` / `HoverProps`；搜 `onHover` | [07 §4](07-window-shell.md)（图标旋转）、[11 §3.2](11-message-bubble.md)（悬停动作条）、[12 §3.2](12-reasoning-and-stream.md)（箭头淡入）、[18 §3.4](18-overlays.md)（tooltip） | 悬停动作条改常显；箭头改「收起态显示」；**tooltip 做不了** |
| **U3** | `nsh/base` 有没有 **Tooltip / Popover**？ | 搜 `types.d.ts` 的 `Tooltip` / `Popover` | [09 §3.2](09-chat-header.md)（文字按钮换图标）、[18 §3.4](18-overlays.md) | 工具栏保留文字按钮 |
| **U4** | `TextView` 的 **`styles` 能覆盖哪些键**？ | 读 `base.d.ts` 的 `TextView` props；截图逐项比对 | [13](13-markdown-and-code.md) 整篇 | 只改 root；其余记 [19](19-unreachable.md) |
| **U5** | `TextView` 的 `options.streaming` **带不带光标**？ | 读类型 + 真窗口看 | [12 §4](12-reasoning-and-stream.md) | 自做光标（A/B/C 三方案） |
| **U6** | nsh 有没有 **全局字号缩放 / `pointerEvents` / `background` 渐变**？ | 分别搜 `types.d.ts` | [03 §5](03-typography.md)、[15 §4.2](15-composer.md)、[11 §3.3](11-message-bubble.md) | 分别记 [19](19-unreachable.md) 的 H2 / 折叠改纯色遮罩 |
| **U7** | **弹窗里的右键菜单会不会被遮罩盖住？** | 真窗口实验：`Dialog` 里右键 | [18 §3.1](18-overlays.md) | 需要更高的挂载层，可能要改 `nsh/base` 用法 |
| **U8** | `Image` 能不能**按原比例自适应**（给 max-height 不给宽）？ | 读类型 + 真窗口试 | [11 §3.4](11-message-bubble.md) 图片 | 保留正方形缩略 |

### 1.1 已结论（2026-12，B0 摸底）

八项全部查完，**六项「能做」、两项待真窗口**。改代码前先读这一节，不要重复摸底。

| # | 结论 | 依据 / 落地 |
|---|---|---|
| **U1** | ✅ 查过：字号 token **会出现**，但类型是 `string`（`"12px"`），而 `fontSize` 只收 `number \| em \| %` —— **走路径 B** | `theme.json` 的 `theme` 段里的字号键已试过并从 `theme.json` 移除；十档落在 `nsh/src/ui/tokens.ts` 的 `FONT` / `font()`（[03 §3.1](03-typography.md)） |
| **U2** | ✅ **有 hover**：`hoverStyle` / `activeStyle` / `focusStyle` / `focusWithinStyle` / `focusVisibleStyle` / `disabledStyle`，外加 `onMouseEnter` / `onMouseLeave` / `onMouseMove` | 悬停动作条、箭头淡入、tooltip 全都能做 |
| **U3** | ✅ **有 Tooltip**：`nsh/base` 的 `Tooltip`（`TooltipProps`：`open` / `delay` / `placement`），另可直接给任意 View 一个 `tooltip?: JSX.Element` | 工具栏可以把文字按钮换成图标 + tooltip |
| **U4** | ✅ **`TextViewStyles` 很全**：`root` / `paragraph` / `heading`+`heading1..6` / `blockquote` / `alert`+`alertNote..Warning` / 代码块 / 表格 / 图片…… 逐部分可覆盖 | [13](13-markdown-and-code.md) 不必只改 root；`blockquote-bg` / `table-*` 那三个 token（[02 §3 第 12 条](02-tokens.md)）可以补 |
| **U5** | ✅ **光标可自做**：`streamingCaret?: JSX.Element` 是框架给的口子（跟随最后一个块的末尾），不必自己算位置 | 已落地（B4）：`StreamingCaret` + `BLINK_KEYFRAMES`，见 [12 §4](12-reasoning-and-stream.md) |
| **U6** | ⚠️ **一半**：`pointerEvents` ✅、`backgroundImage`（`linear-gradient` / `radial-gradient` / `conic-gradient`）✅、`backdropFilter` ✅；**全局字号缩放 ❌**（只有 `maxFontSizeMultiplier` / `adjustsFontSizeToFit`，那是逐控件自缩） | 渐变遮罩、`box-none` 都能做；「字体大小」三档缩放仍记 [19](19-unreachable.md) H2 |
| **U7** | ⚠️ **无头验不了 / B5 未验**：类型上 `ContextMenu` / `Menu` 的弹层是独立挂载层（`popupClass` / `popupStyle`），理论上在 `Dialog` 之上，但没有实测记录 | B5 做浮层时**没验成**（开发沙箱无显示后端）。风险很低的两个理由：① `ui/layers.ts` 把菜单放在 `modal` 之上；② Modal 控件本身没有消费者（见 [18 §3.2](18-overlays.md)） |
| **U8** | ✅ **能做等比**：`Image` 支持 `aspectRatio`（`number` / `"16/9"`）与 `objectFit`，给宽或高 + `aspectRatio` 即可；拿不到原图像素时仍可给固定画布 | 已落地（B4）：**根本不需要比例** —— 不写宽高的 `<Image>` 按原图尺寸排（只要容器不拉伸），见 [11 §3.4](11-message-bubble.md) |

> 摸底**没有留下实验文件**：U1 是改 `theme.json` + `nsh check` 的一次性验证（结论已回填），
> U2–U8 全部读 `.nsh/types/nsh/*.d.ts` 就能定案（`types.d.ts` 1774 行 / `base.d.ts` 的组件接口）。

---

## 2. 做完 02–18 之后还剩什么

按「是否已在本手册里给出方案」分两类。

### 2.1 已给方案、只是排在后面（属于「该做」）

| # | 事项 | 出处 | 估算 |
|---|---|---|---|
| 1 | ~~**消息锚点列表**（右侧竖排小点）~~ | [10 §5 第 2 条](10-message-list.md) | ✅ **B7 已落地**（`measureScrollPosition` 直接给视口首行，**不需要**行偏移表；>12 条等距抽样） |
| 2 | ~~**超长用户消息折叠**（>70vh 折叠到 40vh + 「显示更多」）~~ | [11 §3.3](11-message-bubble.md) | ✅ **2026-12 已落地**（页面层测量表取最大值 + `maxHeight`/`overflow` + 100px 渐隐；只折用户气泡。两处取舍：窗宽变了判据会滞后、展开不补偿滚动锚点） |
| 3 | ~~**悬停动作条**（时间 / 耗时 / 复制）~~ | [11 §3.2](11-message-bubble.md) | ✅ **B4 已落地**（时间 + 复制 + 用户消息的编辑；显隐走 `group-hover:`，不需要 hover signal） |
| 4 | ~~**代码块全屏**~~ | [13 §5](13-markdown-and-code.md) | ✅ **B7 已落地**（`codeBlockActions` 自加 `expand` 项 + `Dialog` 重画；无查找框） |
| 5 | **多语言（`nsh/i18n`）** | [19 H4](19-unreachable.md) | 2–3 天（主要是翻译量） |
| 6 | **`todo_write` / `web_search` / `mcp_tool` 三种工具卡** | [14 §6](14-tool-cards.md) | ⚠️ 部分落地（B7）：**只做了 `todo_write`**（清单三档状态 + 回执不套代码块）。另两个不做：折叠行已有查询词 / 服务器名，展开就是输出全文 |
| 7 | ~~**输入区拖拽文件**~~ | [15 §5 第 3 条](15-composer.md) | ✅ **B7 已落地**（拖入 2px 虚线遮罩；`onFileDrop` 只给 `uris` → 字节由原生 `attach_image_path` 按路径读；粘贴走同一条路。⚠️ **读文件不能走 JS 的 `fs`**：`nsh test` 宿主一律拒 `capabilities.fs.read`） |
| 8 | ~~**token 环形进度**~~ | [15 §3.5](15-composer.md) | ✅ **B14 已落地**：当初把「画环」估成最难的一项，实际一个 `arc` 就够（不需要 Shader，也不需要 `Progress` 的环形变体）；真正的工作量在「数据从哪来」，而它早就在（压缩面板用的那个 `context` 回包） |
| 9 | ~~**「转移到新对话」**（摘要消息右键）~~ | [11 §5 第 4 条](11-message-bubble.md) | ✅ **B8 已落地**。答案：**引擎原本没这个能力** —— `HostEngine` 里没有任何写消息的方法（能碰消息的只有 `send` = 真跑一轮与 `compress` = 产摘要），所以先加了原生 `transfer_summary`（模板字段 / 新 id / 落库全在 Rust），再是摘要卡右键菜单 |
| 10 | ~~**ANSI 剥色渲染**（命令输出带颜色）~~ | [19 B1](19-unreachable.md) | ✅ **B9 已落地（简化版）**：`domain/ansi.ts` 剥 SGR / 其它 CSI / OSC + 16 个前端色语义名（256 色与真彩按通道近似）+ `\r` 回行首重画；`ui/ansi-text.tsx` 复用代码块外壳（`codeBlockSurface`）。**不做**：光标 / 交互 / 背景色 / 反显 |
| 11 | **轨迹的表格版**（若引擎暴露数据） | [19 F1](19-unreachable.md) | 2 天 |
| 12 | ~~**token 统计页**~~ | [19 F2](19-unreachable.md) | ❌ **B6 摸底：数据不下行** —— 协议只有 `host.session.context`，没有用量 / 费用那一路 → 已移到 §2.2 |
| 13 | ~~**只读工作区文件树**~~ | [19 D1](19-unreachable.md) | ✅ **B10 已落地**：原生 `HostEngine::list_files`（`host.rs::list_dir_json`）—— 相对**会话工作目录**，`normalize_rel_path` 吃掉 `..`（弹到根就停）+ `resolve_safe_path` + `root_contains_path` 三重过闸才 `read_dir`；`domain/file-tree.ts` 拍平 / 排序 / 三档图标（与共享包同一比较器）；`screens/host/file-tree.tsx` 用 `List` 懒加载，收起不清缓存；500 条上限在原生侧截并回 `total`。**不做**：拖拽 / 重命名 / 删除 / 预览（`@` 补全仍是 #14） |
| 14 | **`@` 路径补全**（依赖 13） | [19 D3](19-unreachable.md) | 1 天 |
| 15 | ~~**滚动条主题**（先封 `ui/scroll`，再套 `ScrollbarTheme`）~~ | [10 §6](10-message-list.md) | ⚠️ **B7 试过：本平台不出条**（全局 `setTheme` / `always` / 逐视图三段全试）→ 配置留在 `ui/scrollbar.ts`，记 [19 H5](19-unreachable.md) |
| 16 | ~~**待应答卡进消息流 footer**~~ | [16 §3.1](16-interactions.md) | ✅ **B8 已落地**：对话面板进 `List.footer`，其余四面板仍常驻工具栏之下（`panel()` 互斥，两处都渲染）。两个坑写进 16 篇：footer 传**元素**（不是函数）+ 里面用 `<If>`（不是 `{cond() ? …}`），否则新卡到达会把已选中的选项抹掉 |
| 17 | ~~**7 段动画类动效的真窗口校验**~~ | [15 §4](15-composer.md) | ✅ **B8 已收口（部分）**：`src/dev/motion-shots.test.tsx` 用「隔几十毫秒拍两帧、比 PNG 字节」验了 **2 段**（波浪字 / 流式思考竖线）+ 一条**静止对照**（不动时两帧必须逐字节相同，否则「不同」没意义）。**5 段验不了**，理由写在文件尾：一次性入场（Toast / logo / 展开淡入）在 `waitFor` 返回时已落定（实测 false）；转圈 / 状态点脉冲 / 侧栏忙点在替身引擎里没有可复现的触发 |
| 18 | ~~**正文里的单个换行**~~ | [13 §9 第 12 条](13-markdown-and-code.md) | ✅ **B12 已落地**：`domain/soft-break.ts` 把纯段落里的软换行预处理成硬换行（先探针钉死框架行为，再逐类单测）。不覆盖：引用块内段落 / 松散列表项段落 |

### 2.2 需要先做别的（依赖 Rust / 协议侧）

| # | 事项 | 前置 |
|---|---|---|
| 16 | 设置里的 **Agent / 技能 / MCP / Hook / 知识库** 五个分组 | `HostEngine` 要新增方法桥接到 `src-tauri/src/commands/{agent,mcp,hooks,rag}.rs`；且 `sessions.agent_id` / `sessions.skills` 要能写入 |
| 17 | ~~**主题色（9 档 + 取色器）**~~ | [19 H1](19-unreachable.md) | ✅ **B16 已做**（不依赖 Rust：`setTheme()` 是运行期通道） |
| 18 | ~~**字号三档缩放**~~ | [19 H2](19-unreachable.md) | ✅ **B16 已做**（`font()` 读全局 signal，不需要重建树） |
| 19 | **界面缩放**（webview `setZoom` 的等价物） | nsh 要给一个全局 scale / density 通道（[19 H2](19-unreachable.md)）；自己乘系数不可行 |
| 20 | **token 统计页**（用量折线 + 表） | 协议加 `host.usage.*`（`usage_ledger` 目前不下行）；`Plot` / `DataTable` 都是现成控件 |
| 21 | **后台服务面板**（状态 / 日志 / 端口） | 协议加 `host.service.*`（`HostDataSource` 现在一组都没有），日志流还要一个订阅通道 |

> 剩下这几项**不是 UI 任务**，动它们要先改 Rust 或等 nsh。

---

## 3. 分批与出口条件（回扣 [00 §3](00-index.md)）

| 批 | 覆盖 | 出口条件 | 状态 |
|---|---|---|---|
| **B0 摸底** | §1 的 U1–U8 | 8 项都有结论并回填；临时实验用例已删 | ✅ 2026-12 |
| **B1 地基** | 02 token · 03 字号 · 04 间距 · 05 动效 · 06 图标 | 五篇 DoD 全绿；`nsh check` / `build` / `test` 通过 | ✅ 2026-12 |
| **B2 窗口壳** | 07 | 标题栏逐项对齐（30 / 5 / 20 / 14-400 / 30×30 / 字形 10） | ✅ 2026-12（对齐 / 悬停 / 动效待真窗口看，见 [07 §6](07-window-shell.md)） |
| **B3 骨架** | 08 侧栏 · 09 主区头部 · 10 消息流 | 三条基准线（28 左缘 / 1px 分界 / 工具栏中轴）在截图里画线核对通过 | ✅ 2026-12（三线代码侧已对：行内距 `16 20` + 气泡列 8 = **28**；侧栏右边 1px；工具栏 **42** + 内距 8 + 开关 32-18。**截图画线未做** —— 开发沙箱无显示后端） |
| **B4 内容** | 11 气泡 · 12 思考流式 · 13 Markdown · 14 工具卡 | 四条样例（纯文本 / 思考+正文 / 带代码 / 带工具）与桌面端同屏对比 | ✅ 2026-12（代码侧已全对：气泡两档内距 / 图片等比 / 动作条 / 超长折叠 / 思考 40% + 光标 / `ui/markdown.ts` 的读数排版 / 工具卡与工具组。**四条样例的同屏对比未做** —— 开发沙箱无显示后端；代码块全屏未做，见 §2.1） |
| **B5 交互** | 15 输入区 · 16 待应答卡 · 18 浮层 | 每类浮层一张截图 + 一条无头用例；§18 的 6 条层叠实验全过 | ✅ 2026-12（输入区列式容器 / 48×36 发送键 / 波浪字浮层；卡片对齐行内卡尺寸与真圆点选项，**位置仍常驻主区顶部**（§16 §3.1）；`ui/layers.ts` + Toast + ContextMenu 六项。**未做**：截图与 6 条层叠实验（无显示后端）、Modal 控件（无消费者）） |
| **B6 设置与收尾** | 17 设置 · 19 清单 · 本篇 | 12 组逐个对齐；19 每条都有结论 | ✅ 2026-12（设置骨架按 `general-settings.scss` 重做：左列 180 / `sidebar` 底 / 导航图标 18 + `10 12` / 选中 `accent-strong` 填实 / 内容 24 / 分组标题 16-600-40 吸顶 / 行 `12 0` / 行标题 14-500；新控件 `SettingSection`+`SettingRow` / `Segmented` / `Toggle`（底座 `Switch`）+ 新 token `toggle-off`。19 的五处「待查」全部落实到结论（A3 头栏做不了 / B3 F2 协议无那两路 / D1 协议已有文件列表 / I3 有 `onFileDrop`）+ D4 图片比例已能做。**未做**：截图与人眼对拍（无显示后端）；左列超长时的 `Scroll` 已由 B8 补上） |
| **B7 收尾第二批** | 10 锚点 · 13 全屏 · 14 清卡片 · 10 滚动条 | 三项都有真机截图（`nsh test --target windows`） | ✅ 2026-12（锚点列表 / 代码块全屏 / `todo_write` 清单卡 / `Scrollbar` 主题（本平台不出条）/ 真机截图批 `src/dev/shots.test.tsx`；另修：`Toggle` 滑块甩出轨道、`Dialog` 贴顶不居中、浮层压在遮罩上。B7 补完：**输入区拖拽 / 粘贴本地图片**（`onFileDrop` 只给 `uris` → 读文件放原生 `attach_image_path`，不走 JS 的 `fs` 能力）。**另收口真机门禁**：`host-shell-harness` 真机 33/33（原 30 过 / 3 红）—— 前台判据做成可注入 + 像素断言走 `expectPt`（±1pt），见 [08 §8.35](../08-host-spike.md)） |
| **B8 交互收尾** | 16 待应答卡 · 17 设置左列 · 11 摘要卡 · 15 动效 | 四项都在门禁里有可复现的用例 | ✅ 2026-12（待应答卡进消息流 footer（其余四面板仍常驻，`panel()` 互斥）/ 设置左列 `Scroll`（424 高窗里滚到最后一项）/ 摘要卡右键「转移到新对话」（**新加原生方法** `host.rs::transfer_summary` + 模板字段单测）/ 动效真窗口两帧对比（波浪字 + 思考竖线 + 静止对照）。无头 `353 tests` 全过；新增的 `src/dev/motion-shots.test.tsx` 只在 `--target windows` 下有断言，无头下自动跳过） |
| **B9 输出可读性** | 19 B1（xterm 简化版）· 14 工具卡 | 一条用例钉住「转义不露头」，一张真机图钉住「颜色真的是颜色」 | ✅ 2026-12（`domain/ansi.ts` 10 条单测 + `ui/ansi-text.tsx`；本机 / 客端两屏同一套渲染。**关键事实**：span 是 `<Text>` 的子元素、**不是可查询视图**（探针实测子 span `testID` 命中 0），所以颜色只能真机截图看 —— 新增 `shots.test.tsx` 的 `ansi-output` 一条，图里能同时看到黄警告 / 蓝箭头 / 绿 Compiling / 红 error。门禁：`nsh check` / `build` / `test` **365 条全过**、真机 harness 37/37、真机 shots 9/9） |
| **B10 文件树** | 19 D1（只读版） | Rust 单测钉「出不了工作目录 / 排序 / 三条错误文案」；一条界面用例钉「点会话才出现、展开才拉、空与错各说一句」；一张真机图钉住观感 | ✅ 2026-12（原生 `HostEngine::list_files` + `domain/file-tree.ts`（拍平 / 排序 / 三档图标）+ `screens/host/file-tree.tsx`（`List` 懒加载）；顺手修了两个真机才显形的问题：`List` 在固定高度盒里必须 `flex-1`、组件里提前 `return null` 之后不会再被重跑。门禁：Rust 单测 1 条、`nsh test` **374 全过**、真机 harness 37/37 · 文件树 1/1 · shots 10/10。**不做**：拖拽 / 重命名 / 预览 / `@` 补全） |
| **B11 输入区对齐** | 15（样式）· 06（图标） | 逐条对 `input/style.scss`，每条都能在真机截图里指出来 | ✅ 2026-12（描边常驻 / hover 同 focus / 图片缩略条搬进容器 / 图片按钮换 `.image-btn` 外观 + 数量角标（新增 `image` 图标）/ 文本域内距 0 + 行高 1.5 / 静止高 67 / 工具条右侧 gap 12 / 发送键改 `bg-primary` / 去掉 900 封顶 / **模型切换入口从主区工具栏搬进工具条左侧**（`ModelButton`，照 `.model-switcher-trigger`）。门禁：`nsh test` **375 全过**、真机 shots 11/11（新增 `composer-image`）、`host-attach` 1/1（新增角标断言）。**不改**：发送 / 停止仍两颗（忙时排队是真动作）、快捷输入仍是容器外芯片、点模型按钮开的是主区面板而不是弹层） |
| **B12 正文换行** | 13 §9 第 12 条 · 12 §8 第 9 条 | 探针钉死框架行为（`ui-probe`）；单测钉五类不能动的地方；真机图里能指出「两行」 | ✅ 2026-10（`domain/soft-break.ts`：只给纯段落续行加行尾两空格；三处调用点。`nsh test` **282 全过**、真机 shots 13/13。剩两处不覆盖：引用块内段落 / 松散列表项段落） |
| **B13 深色档** | 00 §4.2 · 10 · 11–17 各篇 DoD | 深浅两档都能拍；深色图里能指出「次要信息仍可读」；发现的真差当场修 | ✅ 2026-10（通道 `open({ colorScheme: 'dark' })`；六张深色图 + 1 条无头断言；**修了一处**：「回到最新」圆钮换成 `primary-fg-opacity` + `blur(4px)`。`nsh test` **288 全过**、真机 shots **18/18**） |
| **B14 占用环** | 15 §3.5 · 20 §1 第 8 条 | 三条纯函数单测（三档阈值 / 端帽补偿 / 小到画不出就不画）+ 一条界面用例（环 / tooltip / 右键两种方式 / 点击压一次）+ 两档真机图 | ✅ 2026-10（`ui/token-ring.tsx` 用 `Canvas` 画环；口径抽到 `domain/token-ring.ts` 好单测；`openSession` 后顺手拉一次 `context`（环的数据源，与压缩面板同一份）。**顺带发现**：`context` 是全局一个 signal，切会话时必须校验 `sessionId`，否则旧值会画到新会话上。门禁：`nsh test` **全过**、真机 shots **20/20**（新增 `token-ring` / `token-ring-critical`，`dark-composer` 里也能看到环随主题重算）） |
| **B15 模型气泡** | 15 §1 小差异第 3 条 · §2.4 · [08 §8.42](../08-host-spike.md) | 探针先钉 Popover（无头可测、检索框里 ↑↓/Enter 能到 keymap、Escape 抢不过框架、点外关闭真机行无头不行）；然后三条界面用例（气泡 / 会话级 / 检索+键盘）+ 一张真机图 | ✅ 2026-10（`ui/popover.tsx` + `screens/host/model-picker.tsx` + `domain/model-options.ts`（镜像桌面端口径，6 条单测）；顺手把模型清单改成 `openSession` 后拉一次。**删了**输入区底部提示 —— 它是照桌面端死样式 `.input-hint` 抄出来的。`nsh test` **302 全过**、真机 shots **21/21**） |
| **B16 通用设置** | [17 §5 第 3/4 条](17-settings.md) · [02 §5.1](02-tokens.md) · [03 §5](03-typography.md) | 先探针（`setTheme` / 字号 signal / `t()`+`setLocale`）；三项（语言 / 主题色 / 字号）各自即时预览 + 用例 + 真机图；界面缩放**确认无通道**后不摆控件 | ✅ 2026-10（`setTheme` 是**整份替换** → `scripts/gen-theme.mjs` 生成 `BASE_THEME` + `--check` 防漂；`theme/accent.ts` 镜像桌面端派生（默认色 16 个值对拍）；`copy` 改 Proxy + `copy-en.ts`（TS 类型强制逐键对齐，全量英文）；`FONT_LEVELS` 三档 + 51 处写死字号归位。两个坑：effect 会把即时预览刷回库里的值（加“应用过的快照”守卫）；模块级常量表读 `copy` 会被钉死在加载语言（改函数）。门禁：`nsh test` **317 全过**、`gen-theme --check` / isolation 通过、真机 shots **24/24**（新增 `settings-general` / `-en` / `-dark`）） |

**每批之间都要跑一遍**：
```powershell
cd nsh
nsh check
nsh build
nsh test
```

---

## 4. 「做完」的定义

这套手册的终点不是「和桌面端一模一样」，而是：

| 判据 | 怎么验 |
|---|---|
| **A 类（外观）全部对齐** | 每篇的 DoD 七问逐条有答案 |
| **B 类（实现方式）每条都有明确结论** | 要么已对齐，要么在「小差异」里写了「桌面端 X / nsh 端 Y / 为什么」 |
| **C 类（功能）每条都有结论** | [19](19-unreachable.md) 里每条都有「用户看到什么 + 替代」 |
| **没有「不知道」** | 全文搜「待查」「待摸底」「？」——**应为 0** |

> 最后一条是最硬的：**「不知道」比「不做」更危险**。不做是有意识的取舍，不知道是隐患。

---

## 5. 长期不做的事（别再来问）

写在这里，是为了**下次有人提起来时有据可依**：

1. **不用 NSH 重写 Monaco 编辑器。**
2. **不自己实现 ANSI 终端的完整 VT 渲染**（只做剥色）。
3. **不实现 3D / PDF / Excel 预览。**
4. **不实现 Git 面板。**
5. **不内嵌系统 webview。**
6. **不为 40 种工具各做一张专属卡**（只做 §2.1 第 6 条那三种）。
7. **不追求「能和桌面端互操作」的数据格式**（本端已经是共库开关可选的，`08 §8.28`）。

---

## 6. 维护这份手册

| 情况 | 怎么做 |
|---|---|
| 改了一处外观 | 更新对应篇的「表」与「DoD 七问」的答案；若产生了新偏差，加进该篇的「小差异」 |
| 摸底了一个未知项 | 回填答案；把该项从 §1 表里移到「已结论」；若是「能做」→ 加进 §2.1 |
| 发现新差异 | 先判 A / B / C 类；A/B 进对应篇，C 进 [19](19-unreachable.md) |
| 桌面端改了 | 这个手册会过期。**先看桌面端的 scss 有没有变**，再决定要不要改手册 |
| 加了新屏幕 | 按 [00 §5](00-index.md#5-篇目地图) 的粒度决定「并入某篇」还是「新开一篇」 |

⚠️ **手册里的行号会漂**（`message-bubble.scss:190` 这类）。漂了就顺手改，
**不要删掉行号** —— 有行号至少能定位到附近，没行号就只能全文搜。
