# S1 — 后续实现计划（本机模式）

> 对象：`nsh` 的**本机模式**（引擎在进程内，`docs/nsh-client/08-host-spike.md` §8 系列）。
> 现状基线：2026-10，`nsh test` **317** 例（客端移除后；移除记录见 [08 §8.36](08-host-spike.md)，
> 气泡收尾见 [08 §8.37](08-host-spike.md)、思考块复在见 [08 §8.38](08-host-spike.md)、正文软换行见 [08 §8.39](08-host-spike.md)、
> 深色档对拍见 [08 §8.40](08-host-spike.md)、输入区占用环见 [08 §8.41](08-host-spike.md)、
> 模型气泡见 [08 §8.42](08-host-spike.md)、通用设置（语言 / 主题色 / 字号）见 [08 §8.43](08-host-spike.md)）、
> `assert-isolation` 通过，**nsh 只剩本机（桌面）模式** —— 没有「连电脑」的客端了。
>
> 这份文档回答三件事：**还差什么**、**每件怎么落地（落点与 API 事实）**、**什么算做完**。
> 排序依据是「单位成本换来的手感」而不是「桌面端有什么」—— 桌面端的某些面板在本端没有对应后端，
> 抄一个点不动的按钮比不做更糟。
>
> **本文引用的 nsh API 都在 2026-10 的 `.nsh/types` 里逐条核对过**（nsh 0.8.1）。
> 实施时仍要以 `.nsh/types` 为准：那里没有的属性就是不存在，不要照抄本文的名字硬写。

## 1. 不变的四条红线

1. **引擎语义只在 Rust**（主仓库铁律 1）：本端不实现轮次、工具、压缩、检索的任何判据，
   一律调用 `virlen-core`。本文里凡是「调 core 的 X」，都不许在 `nsh/` 里另写一份。
2. **`nsh/` 与 `src/`、`src-tauri/` 零引用**（铁律③的隔离要求，`nsh/scripts/assert-isolation.mjs` 会拦）。
   相同逻辑拷进 `nsh/src/copied/` 或 `nsh/src/domain/{host-dto,answer,tool-args}.ts` 并标来源。
3. **外观只在 `src/ui/` 定义**（`nsh/DESIGN.md`）：页面不拼颜色 / 圆角 / 字号，颜色只写 token 类。
4. **一次只做一件事**：一个提交一件事；文档与代码同一次提交更新。

## 2. 已经具备的（不要重做）

| 能力 | 落点 | 状态 |
|---|---|---|
| 引擎常驻 + 会话库 + 事件回投 | `ext/virlen-nsh-native/src/host.rs` | ✅ |
| 会话增删改 / 置顶 / 归档 / 改名 | 同上 `sessions` / `open_session` / `rename_session` / `delete_session` / `update_session_flags` | ✅ |
| Provider 增删改 / 拉模型 / 验证 / 导入桌面端配置 | 同上 `provider*` / `save_provider` / `fetch_models` / `verify_provider` / `import_settings` | ✅ |
| 会话级模型 + 推理强度 | 同上 `set_session_model` / `set_session_effort` / `effort_options` | ✅ |
| 消息检索（跨会话 / 会话内） | 同上 `search_messages` → core `SessionRepo::search_messages` | ✅ |
| 消息流 / 工具卡 / 审批卡 / 运行态 | `src/screens/host/messages.tsx`、`src/domain/host-messages.ts` | ✅ |
| 会话工作目录（选择 + 按它装配沙盒根） | 同上 `set_workspace` → `run_turn` 现建 `security` | ✅ |
| 草稿按会话隔离 | `HostStore.drafts`（`src/state/host.ts`） | ✅ |
| 侧栏拖宽 / 收起 / 搜索 / 分组 | `src/screens/host/sidebar.tsx` + `state/ui-prefs.ts` | ✅ |

## 3. 待做总表

| # | 项 | 层 | 成本 | 依赖 | 前置 |
|---|---|---|---|---|---|
| P0-1 | 快捷键层 | 手感 | 1–2 天 | — | ✅ 已做（`8c3fb2b`，见 08 §8.16） |
| P0-2 | 侧栏手柄可见性 | 手感 | 0.5 天 | — | ✅ 已做（见 08 §8.17） |
| P0-3 | 草稿光标位置 | 手感 | 1–1.5 天 | — | ✅ 已做（见 08 §8.18） |
| P1-4 | 检索三项补齐（翻页 / 角色过滤 / 片段高亮） | 能力 | 2–3 天 | Rust + TS | ✅ 已做（见 08 §8.20） |
| P1-5 | 工具卡 diff 视图 | 能力 | 2–3 天 | 纯前端 | ✅ 已做（见 08 §8.19） |
| P1-6 | 图片 / 附件发送 | 能力 | 5–8 天 | Rust + 消息结构 | ✅ 已做（见 08 §8.21） |
| P1-7 | 手动压缩 | 能力 | 2–3 天 | Rust | ✅ 已做（见 08 §8.22） |
| P1-8 | 会话工作目录选择 | 能力 | 1–2 天 | — | ✅ 已做（见 08 §8.23） |
| P2-9 | 系统通知（跑完 / 待审批） | 平台 | 1–2 天 | — | ✅ 已做（见 08 §8.24；**不需要 capabilities**） |
| P2-10 | 托盘与「再次启动」 | 平台 | 2–4 天 | `nsh/desktop` | ✅ 已做（见 08 §8.25；关闭=藏到托盘） |
| P2-11 | 安装包（Inno Setup） | 交付 | 0.5–1 天 | — | ✅ 已做（见 08 §8.26；装机手验过） |
| P2-12 | 二期 i18n（`nsh/i18n`） | 交付 | 2–3 天 | — | 无 |
| — | Agent 选择 | — | ? | ? | **未核实，不排期**（见 §9） |

## 4. P0 — 手感层

### P0-1 快捷键层（✅ 已落地 2026-10，见 [`08` §8.16](08-host-spike.md)；下方留作口径备忘）

**为什么先做**：本轮把面板从 1 个做到 4 个（模型 / Provider / 检索 / 对话），但进面板全靠点工具栏。
桌面端是 Ctrl+P / Ctrl+N（**口径以桌面端为准，实施时 grep `src/ui` 的 keydown 分支确认**），
本端点了才到 —— 这不只是效率问题：工具栏在窄窗口会挤掉按钮（§8.15 踩过），快捷键是唯一的兜底入口。

**API 事实（已核实，`nsh/types` `Keymap`）**

- `keymap.bind(keystroke, handler, options?)` 返回解绑函数；**在组件体内绑，随组件卸载自动移除**。
- 键名：`"mod+k"`（`mod` = Apple 上的 Command，其余平台 Control）、`"ctrl+shift+p"`、`"escape"`、`"f5"`、`"mod+plus"`。
  大写字母等于同一个键（不是 Shift），`"shift+/"` 才是 `?`。
- `options`：`when`（**只有 `"always"` | `"notEditing"`**，没有 `"editing"`；不给时的默认是「输入框自己在用的键让路」：
  打字 / 挪光标 / 删除 / 全选剪切复制粘贴撤销重做）、`overFocused`（`true` | `"pointer"`，用于抢被聚焦控件自己绑的键）、
  `scope`（`"app"` | `"window"`）、`passThrough`、`repeat`、`forFocus`。
- `keymap.label(keystroke)` 给提示文案（Apple 上出 `⇧⌘L`，其余 `Ctrl+Shift+L`）—— 提示里**不要手写键名**。
- 平台保留键（Ctrl+Q / Alt+F4 / F11 等）`bind` 会**抛错**，不要绑。

**落点**

- `src/screens/host/index.tsx`：在 `HostScreen` 组件体里一次绑完（它比 `HostSidebar` / 各面板活得久，
  不会因为面板切换而反复解绑重绑）。
- `src/domain/copy.ts`：提示文案（`hostShortcutNewSession` 等），用 `keymap.label()` 拼。
- `nsh/DESIGN.md`：加一张**键位表**（唯一源，其他地方只引用不复制）。落地时放在了**新的 §8**
  （原文写的 §7 是「已知偏差与未验证」，键位表塞进去反而找不到）。

**建议键位（以「不与输入框抢键」为第一约束）**

| 键 | 动作 | `when` |
|---|---|---|
| `mod+n` | 新建会话 | 无 |
| `mod+p` | 打开 / 关闭检索面板 | `notEditing` |
| `mod+b` | 收起 / 展开侧栏 | `notEditing` |
| `mod+k` | 聚焦侧栏搜索框 | `notEditing` |
| `escape` | 关面板 → 清搜索词 → 回对话（逐级退） | 无（面板内自己判） |

**两个必须写进代码注释的坑**

- `mod+b` 若不给 `when: "notEditing"`，在输入框里按它会被绑定吃掉（用户以为打不出字）。
- `escape` 在检索面板里**先清关键词、再关面板**：一次按下就退出面板会让「清空重搜」变成「关掉重开」。

**验收**

- 用例（`dev/host-shell-harness.test.tsx`）：`app.keyboard.press("mod+p")` 开面板、再按一次关；
  在输入框里输入文字后 `app.keyboard.press("mod+b")` 侧栏照常收起（`when` 生效）。**注意**：键盘是
  `app.keyboard.press(...)`，`app.press(...)` 是按**视图**（选择器）—— 两者不是一回事。
- 真窗口：`--target windows` 跑一次，手按 5 个键确认不与输入法冲突。
- 文档：`nsh/DESIGN.md` 键位表 + `08` 新 § + 索引用例数。

**风险**：`escape` 与输入法的组合期可能互相干扰；组合中（`onCompositionChange({composing:true})`）不响应 `escape`。

### P0-2 侧栏手柄可见性（✅ 已落地 2026-10，见 [`08` §8.17](08-host-spike.md)；下方留作口径备忘）

**为什么**：§8.13 落地时只画了 1pt 的 `bg-border` 细线，用户没有理由知道那里能拖。
这是一行配置的事，但它决定「拖宽」这个功能是否被发现。

**API 事实（已核实，`ResizablePanelGroupProps`）**

- `handleClass` / `handleStyle`：手柄**指示线**的类与样式（1pt 细线区）。
- `handleThumbClass` / `handleThumbStyle`：手柄**拇指**（居中的抓握条）；不给就没有。
  类型文档明说它「在状态变化时是同一个视图」，所以 `group-hover:` / `group-active:` 的过渡会生效。
- `handleAccessibilityLabel`：给屏幕阅读器的说明（`copy.hostSidebarResize` 已存在，§8.13 加的）。

**做法**：给 `handleThumbClass` 一套 token 类（`opacity-0` → `group-hover:opacity-40`，`transition`），
指示线保持 1pt。**颜色一律 token 类**（`bg-border` / `bg-muted-foreground`），不写 `var(--x)`（DESIGN §1）。

**验收**：真窗口截图两张（hover 前 / hover 后）。**诚实标注**：无头用例测不了这一项 ——
`app.hover(selector)` 是有的，但手柄是 `ResizablePanelGroup` 的**内部视图**，没有 testID 也挂不上，
选不中它就 hover 不到。所以这一项写「仅手验」，不要写「已验证」。

### P0-3 草稿光标位置（✅ 已落地 2026-10，见 [`08` §8.18](08-host-spike.md)；下方留作口径备忘，两处已被实测推翻）

**为什么**：§8.14 让草稿按会话存了，但只存文字。用户在会话 A 的正文中间改了一半，切去 B 再回来，
光标落在末尾 —— 接着打字就打到错的地方。（桌面端也只存 `cursorPos` 从不写回，所以这一项比桌面端多做一步。）

**API 事实（已核实，`InputHostProps` / `InputRef`）**

- 上报选区：`onSelectionChange?: (e: { start: number; end: number }) => void` —— 打字与程序设定时会报，
  **方向键挪光标不报**（真窗口实测）。
- 命令式：`InputRef.setSelection(start, end?)` 与 `InputRef.focus()`（`TextField.inputRef` 透传）。
  ✅ **这才是要用的那个**。
- 受控选区：`selectedRange?: { start: number; end?: number }` —— 但它 ❌ **不能一直喂**：
  每帧回灌会跟打字抢光标（实测连打 `abcdefghij` 得 `acjihgfedb`）。
- 组合期：`onCompositionChange`（组合中不覆盖选区，否则中文输入会被打断）。

**做法（落地后的）**

- `HostStore.drafts` 的值从 `string` 扩成 `HostDraft { text, cursor }`：**同一格存**，
  否则切会话时会出现「A 的字 + B 的光标」。`setDraftCursor` 夹到 `[0, text.length]`；空串连光标一起删。
- `src/ui/text-field.tsx` 透出 `onSelectionChange` 与 `inputRef`（纯透传，不管逻辑）。
- 切到另一格草稿时 `setSelection(cursor)` **只调一次**，同时 `focus()` 把键盘送回输入区
  （不送的话这一项等于没做：点侧栏行会把焦点拿走）。

**验收（实际做法）**：`state/host.test.ts` 1 条（文字与光标同格、越界夹取、清字即清光标、两格互不影响）+
UI 1 条（焦点回到输入区）。❌ 原计划的「在 A 的第 3 个字处切走」无头环境写不出来 ——
无头 runner 的输入框没有光标模型（方向键 / `selectedRange` 都不生效，选区永远报末尾），
**光标位置本身只有真窗口验**（验法见 08 §8.18）。

## 5. P1 — 能力层

### P1-4 检索三项补齐（✅ 已落地 2026-10，见 [`08` §8.20](08-host-spike.md)；下方留作口径备忘，两处已被改动）

**现状**：`search_messages` 固定 `SEARCH_LIMIT = 40`、`cursor: None`、`role: None`，`hasMore` 只在界面上说一句。

1. **翻页**：core 已有游标 —— `SearchCursor { timestamp, rowid }` 与 `MessageSearchPage.next_cursor`。
   Rust 侧给 `search_messages` 加游标入参与 `nextCursor` 回包（✅ **实际是 `Option<String>`**：
   TS 只能给标量，回合里用 JSON 传；计划原本写的 `Option<{ timestamp, rowid }>` 传不过去）；
   TS 侧 `loadMoreSearch()` 追加而非替换（`searching` 复用）。UI：列表底部一颗「加载更多」。
   ❌ **原计划的「还有 N 条以上」做不到**：引擎只回 `hasMore`，没有总数 —— 改成一句「还有更多命中未显示」，不编数字。
   **注意**：翻页要沿用同一个关键词与范围 —— 换词必须重置游标，否则会拿到上一批的续页。
2. **角色过滤**：core 已支持 `role`（`user` / `assistant` / `tool` / `system`）——
   本端只是没往界面给。面板加分段（全部 / 我 / AI / 工具），换分段即重查。
   ✅ 落地时补一句：`全部` 交给引擎是「不指定」，而 core 的 `None` **只含 user / assistant** ——
   工具行必须显式选「工具」（与桌面端检索弹窗的四段同口径）。
3. **片段高亮**：纯前端，在引擎给的 `text` 片段里定位关键词（大小写不敏感）。
   **不要在 nsh 里重截片段**（截法一差，用户看到的上下文就跟库里对不上）。

**验收（实际做法）**：`state/host.test.ts` 2 条（游标续页不重复 + 条件快照、`role` 生效）+
`domain/search-highlight.test.ts` 8 条 + UI 1 条（分段换结果 / 加载更多是追加）。

### P1-5 工具卡 diff 视图（✅ 已落地 2026-10，见 [`08` §8.19](08-host-spike.md)；下方留作口径备忘，两处已被改动）

**为什么能做**：数据**不缺**。`edit_file` / `write_file` 的 `old_string` / `new_string` 就在工具入参里。
桌面端 `EditFileMessage.tsx` 从同一处取（`props.useContent?.input`），已当口径参照（未 import）。

**做法（落地后的）**

- 新增 `src/domain/tool-diff.ts`：纯函数。**只做「首尾公共行折叠 + 中间逐行配对」**，不做完整 LCS
  （成本不值，且结果差异很难向用户解释）。输出 `DiffHunk { lines: { kind, text, oldLine?, newLine? }[], added, removed }`。
- `messages.tsx`：工具卡**展开时**且工具名 ∈ {`edit_file`, `write_file`} → 单栏 unified 块
  （`MONO_FONT` 等宽、`bg-diff-add` / `bg-diff-del` 行底、`text-success` / `text-destructive` 文字、行号列）。
  收起态不变（仍是一行摘要）。
- ✅ **首尾公共行照常显示，不折叠**：它们是看懂改动的上下文；折叠的是「中间未变行合并成 `…`」这件事
  （不做）。每块只限 200 行，多了如实说「还有 N 行未显示」。
- ✅ **数据不从 `toolArgsFull` 反解析**：那是格式化后的 JSON，超 5000 字符会中间省略、路径也被缩过 ——
  正好把 `write_file` 的关键内容丢掉。改为本端加一层 `HostMessageDTO.toolInput`（共享包不动），
  取值只走 `toolInputOf()`。

**验收（实际做法）**：`domain/tool-diff.test.ts` **10 条**（比原计划多 5 条：行号归属、中间插入、
CRLF / 末尾换行、多段 `edits[]`、入参是 JSON 字符串）+ UI 1 条（展开后出现加删两类行、且不再出现
入参 JSON 里的 `expected_hash`；收起时不出现）。真窗口截图核过配色与等宽对齐。

### P1-6 图片 / 附件发送（✅ 已落地 2026-10，见 [`08` §8.21](08-host-spike.md)；下方留作侦察备忘）

**落地结果（三句话）**：core 只加了一个 pub `write(mime, bytes)` 与 `read_data_url(name)`（内容寻址、
与 data URL 外置共用一份编码）；宿主加 `attach_image` / `read_attachment`，`send` 多一个
`attachments` 入参；界面加「添加图片」+ 缩略图（`blob:` 预览）+ 气泡里的 `data:` 缩略。
**落库自动外置、引擎自动还原这两段没重写** —— 那是 core 已有的。

**API 事实（2026-10 逐条核过 `.nsh/types` 与 core 源码，与初版计划有三处出入）**

- 选图：`Picker.pickImages({ multiple?, limit?, maxDimension?, quality?, format? })` → `PickedImage[]`，
  每一项是 **`{ file: File; size: PixelSize }`**（不是计划写的 name / type / size / bytes —— 名字与 mime 从
  `file.name` / `file.type` 取，字节走 `file.bytes()`）。
- 选文件：`Picker.pickFiles({ filters?, maxSize? })` → `PickedFile[]`；超过 `maxSize`（默认 512MiB）只给名字与大小。
- 粘贴：`Input` 的 `onPaste` 会把粘贴的图片给成 `File`（`pasteBehavior` 只管文本）。
- 预览：`URL.createObjectURL(file)` 给 `blob:` URL（`Image` 能显示），用完 `revokeObjectURL`。
  **没有 `FileReader.readAsDataURL`** —— TS 侧要 data URL 得自己分块 `btoa`，不值得。
- core 侧已有附件存储：`virlen-core::attachment::AttachmentStore`（`<库目录>/attachments/`，内容寻址、
  与 `virlen.db` 一起搬迁；`read` / `externalize_message` / `resolve_messages` 是 pub）。

**侦察结论（前置条件，已做）**

1. **落库路径会自动外置图片**：`append_messages` / `replace_messages` 在写前调
   `attachments.externalize_messages(...)`（`session_db/sqlite.rs`），库里只会是
   `attachment://<sha256>.<ext>` —— **不需要在本端另写一套落盘逻辑**。
2. 引擎组装请求前 `resolve_messages` 把引用还原成 `data:` URL（`agent/engine.rs`）：交给 Provider 的是真图。
3. 用户消息的 content 只按桌面端 `buildUserContent` 的形状组装（已核对 `src/utils/messageContent.ts`）：
   块顺序 quote → skill → text → **image** → file，图片块是
   `{ "type": "image_url", "image_url": { "url": …, "detail": "auto" } }`。
4. **写口缺一个**：`AttachmentStore::write_bytes` 与 `ext_for_mime` 都是**私有** —— 本端要把 `Uint8Array`
   落成附件，只能在 core 加一个 pub `write(mime, bytes) -> Result<name>`（内部就是这两步）。
   这是 P1-6 唯一要动的 core 代码（新增 pub 方法，不改现有行为）。
5. **显示侧是原计划没写的缺口**：库里存的是 `attachment://` 引用，桌面端靠自定义协议加载，
   **nsh 没有那个协议** —— 本端要加 `read_attachment(url) -> data:` URL（`AttachmentStore::read` + base64，
   core 已有 base64 依赖），前端按附件名缓存，气泡里的 `<Image>` 才显得出历史图。
6. `Vec<u8>` ↔ `Uint8Array` 是框架支持的（`transport.send(bytes: Uint8Array)` 已在用）——
   `attach_image` 直接收字节，不必 base64 过 IPC。

**缺口（侦察后）**：`send` 只收 `text`；core 的 `AttachmentStore` 缺 pub 写口；本端缺读附件的通道（第 4 / 5 条）。

**实施顺序（必须分两个提交）**

1. **core + Rust**：`AttachmentStore::write`（pub）+ `attach_image(mime, bytes) -> "attachment://…"`
   + `send(session_id, text, attachments: Vec<String>)` 把引用拼进 content + `read_attachment(url)`。
2. **UI**：输入区下方一排缩略图（`URL.createObjectURL`）+ 单张删除；发送成功后清空；失败保留（与草稿同一约定）。
   气泡里按 `HostMessageDTO.images` 渲染（本端字段，同 `toolInput` 的手法，共享包不动）。

**明确不做**：目录上传、大图（上限自定，建议 8MB，超过就提示而不是静默拒），
以及远端文件浏览（那是「工作目录文件域」，S0 一期已列不做）。

**验收**：Rust 单测（落盘路径 + 引用可读回 + 超限拒绝）+ `state/host.test.ts` 1 条 +
UI 1 条（选图 → 发送 → 气泡里带图）。**真窗口要验三件**（都是无头测不到的）：
本地缩略图（`blob:`）、历史消息里的图（`data:` 且要过 capability）、以及真实 Provider 收到图后的回复。

### P1-7 手动压缩（✅ 已落地 2026-10，见 [`08` §8.22](08-host-spike.md)；下方留作口径备忘，三处已被实测推翻）

**落地结果（三句话）**：`host.rs` 新增 `context` / `compress` / `cancelCompress`（模式与切片全交给 core，
本端只做编排与三道闸）；工具栏「压缩」→ 主区第五屏（当前占用 + 两种方式 + 不可逆说明 + 压缩中可停止 +
结果行）；`role:'summary'` 的消息改成**折叠卡**（点开才渲染全文）。

**为什么侦察先行**：`compress` 的签名决定界面形状 —— 它只算那条 summary 消息，落库 / 记账 / 切片 / 附件还原全在调用方。

**三处被推翻的计划前提**

1. 「压掉几条」不成立：压缩**不删消息**（只追加一条 summary，旧消息留在库里供检索），能报的是占用 before→after。
2. 闸不只属界面：桌面 token 环与 CLI 都拦 <40%，且「还没有用量数据」也拦 —— 本端把闸放在 Rust，`context` 回包里直接给
   `canCompress` / `reason`，面板不自己拿 `0.4` 去比。
3. 计划漏了显示侧：`summary` 原来整段正文铺在列表里（正文压缩产物可达数万字符），必须先折叠；且判据只能靠
   `role`，`systemLabel` 里那套 `[上下文摘要]` 前缀在 core 的产物上不存在。

**为什么要接取消**：`ai` 摘要是一次非流式模型调用，大历史下能等几十秒；机制现成
（`begin_compress` / `cancel_compress`），不接就只能关窗。

### P1-8 会话工作目录选择（✅ 已落地 2026-10，见 [`08` §8.23](08-host-spike.md)；下方留作口径备忘，一条前提被推翻）

**落地结果（三句话）**：`run_turn` 改成按**会话**记的目录现建一份 `NativeToolSecurity`（端级那份只在会话
没记目录时兜底）；`set_workspace` 做归一 + 校验 + 0 条消息闸 + 落库；工具栏「目录」→ 主区第六屏（当前目录 /
手填 + 保存 / 最近用过 / 已开始则解释 + 新建对话）。

**被推翻的前提**：「`run_turn` 用会话 workspace 做沙盒根」—— 实际它传的是端级 `state.security`，
会话的 `workspace` 只显示、不参与工具调用。所以本项先修引擎侧（否则输入框是假的），再做界面。

**语义口径（复核后定稿）**：只在**会话开始前**可改（0 条消息）—— 桌面端 `WorkspaceDisplay` 有会话时
只显示、能改的 `selectedWorkspace` 只决定新会话；CLI `resolve_workspace`「记录非空就与 `--workspace` 报错」。
有消息的会话给解释 + 「新建对话」，判据在 Rust（`workspace_change_block`）。

**手填仍是主方案**（复核不变）：`PickFilesOptions` 没有目录模式、`nsh/desktop` 也没有目录对话框；
路径校验（展开 `~` / `%USERPROFILE%`、绝对路径、必须存在且是目录、canonical 化）全在 Rust。

**未验**：真模型下一轮工具是不是真的落在新目录（演示 Provider 只调 `get_current_time`，不碰文件）。

## 6. P2 — 平台与交付

- **P2-9 系统通知（✅ 已做 2026-10，见 [`08` §8.24](08-host-spike.md)）**：判据 = **窗口不在前台**
  （`focusedWindow() === null`，与桌面端 `decide_remind` 同口径，去掉了本端没有的 `enabled` / `force_active`）；
  两个场景都提醒：一轮结束（含出错）+ 审批卡到达。**两处前提被推翻**：
  1. **不要写 `capabilities`** —— nsh 是「不写 = 全放开，写了 = 白名单」，为一条通知加一段就会把客端的
     WebSocket 一起锁掉（写漏即断连）；
  2. **通知在开发宿主里恒不可用**（`nsh test` 与 `--target windows` 都是 `permission()='unavailable'`、
     `show()=false`）—— 「真弹」只能等 P2-11 的安装包验证，本轮钉的是判据 / 内容 / 收尾 / 点击路由。
  另：`windowState()` 在组件外读不到（实测 `null`），前台只能问 `focusedWindow()`。
- **P2-10 托盘与「再次启动」（✅ 已做 2026-10，见 [`08` §8.25](08-host-spike.md)）**：托盘有
  （`Tray.set`，菜单「显示主窗口 / 退出」，左键点图标同「显示」）；关闭按钮改成**藏到托盘不退出**
  （与桌面端 `closeToTray` 默认 `true` 一致），再次启动走 `Application.on('reopen')` 把窗口叫回来
  （`secondInstance` 必在 `reopen` 之后，不另接）。**两条要记住的**：
  1. `Tray.set` **没有返回值** —— 图标到底有没有出现，运行时判断不了，开发宿主也验证不了（窗口截图
     拍不到通知区、UIA 也枚举不到）。所以托盘抛错 / 平台无托盘时关闭必须**真退出**，否则窗口藏了
     就没有召回路径；
  2. `currentWindow()` 只能在渲染期读（事件回调里调用会抛），回调里要用 `<Window ref>` 存下的 `WindowRef`。
- **P2-11 安装包（✅ 已做 2026-10，见 [`08` §8.26](08-host-spike.md)）**：Inno Setup 6.7.4 装到**默认位置**
  （`nsh` 只在那几个默认路径里找 `ISCC.exe`），`nsh package --target windows` 出 `.exe`；装机后手验了
  关闭 = 藏托盘 / 再次启动 = 召回 / 托盘图标（目视）/ 系统通知（通知历史库里有实体）。**两条要记住的**：
  1. **退出码不等于结果** —— PowerShell 5.1 的 `-Command` + 原生命令写 stderr + `*>` 会把成功报成 1，看 ✓ 与产物；
  2. 安装包**未签名**（无证书），SmartScreen 会拦一次。
- **P2-12 i18n**：`nsh/i18n` + 把 `copy.ts` 换成数据源。**调用点不动**（这是 §8 系列一直守的约定：
  文案集中在一个文件，二期只换数据源）。

## 7. 明确不做（S1 全期）

| 域 | 理由 |
|---|---|
| 远端工作目录文件（浏览 / 下载 / 上传 / 编辑） | 那是**客端**的能力，而客端 2026-10 已整体移除（08 §8.36）；本机模式的文件域走本地文件树 |
| 终端镜像 / 用户终端 | 无终端控件，自研 VT 渲染是另一个子系统 |
| 3D 模型查看器 | 无 WebGL 替代 |
| 图形化 Git / 变更列表 | 桌面端是独立子系统（`docs/agents/14`），本端抄不出价值 |
| MCP / hooks 管理面板 | 配置层面可以做，但「本机模式要先能自己跑起来」优先级更高；且两者都需要各自的编辑界面 |
| 埋点面板 | 协议与本机都没有下行 |
| Agent 选择 | 见下节（未核实） |

## 8. 每项的完成定义（DoD）

一项算完成，必须同时满足：

1. `nsh check` 退出 0；`nsh test` 全绿且**条数只增**（提交信息里写清新增了哪几条、加在哪一层）；
2. `nsh build` 无新警告（`nsh check` 看不到 `View` 里的文本错误，两个都要跑）；
3. `cargo test --lib` 通过（动了 `host.rs` 时）；`node nsh/scripts/assert-isolation.mjs` 通过；
4. **真窗口**至少一张截图（`nsh test <file> --target windows` + `app.screenshot()`），
   或者文档里明确写「本项无可见面 / 无头测不了，未覆盖」——**不许含糊成"已验证"**；
5. 文档同提交：`08-host-spike.md` 新 §、索引 `README.md` 状态行与用例数、必要时 `nsh/README.md` / `nsh/DESIGN.md`；
6. 临时探针、截图、日志全部删除（`git status` 干净）。

## 9. 待侦察（未核实，不要当计划写）

| 项 | 未知 | 怎么核实 |
|---|---|---|
| Agent 选择 | core 里**没有** `agents` 表（本轮 grep `CREATE TABLE ... agents` / `FROM agents` 均无命中）；桌面端的 Agent 定义来源未查 | grep 桌面端 agent 的读写路径 → 若在 settings 的 JSON 里，本端要新增一份读写；若是文件（`.virlen/agents/*.md`），另有口径 |
| 托盘 / 单实例 | **已核实（P2-10）**：`Tray.set` 有（菜单 / 左键点击 / 无返回值）；`singleInstance` 已有，后续启动**先报 `reopen`** 再报 `secondInstance` | —（见 08 §8.25） |
| 桌面端快捷键口径 | Ctrl+P / Ctrl+N 是否就是这两个 | grep `src/ui` 的 keydown 分支 |
| notifications 的 capability 名 | **已核实：不需要** —— 不写 `capabilities` 就是全放开（写了才是白名单），见 08 §8.24 | —（P2-9 已落地并在文档里写明理由） |

## 10. 横切纪律（都来自这几轮真踩到的坑）

1. **主机屏用例必须自己声明桌面视口**：无头默认 390×844，侧栏 260 一占，工具栏标题被挤成 0 宽直接消失在树里
   （§8.13 / §8.15 各踩一次）。在 `open()` 时给 `{ width: 1200, height: 800 }`。
2. **含输入的面板要独立绑定 + 真组件**：`{cond() ? <子树/> : null}` 重算是**整块重插**，原生 `Input` 会被换掉
   （表现：只有第一个字符落上）。父组件的绑定也不能依赖输入自身的 signal。
3. **判「面板可见」用 `app.layout(id) !== null`**：`visible={false}` 时子视图仍在树上（`shows` 恒真），
   `texts()` 还会滞后一帧 —— 用它们会得到随机假阳。
4. **`List` 单元格不放状态**：展开态按行 key 存在外面。
5. **文案键名先 grep 再加**：`copy.ts` 重复键由 TS 挡住（§8.15 撞过一次），但同一个中文被两个用途复用不会报错。
6. **护栏是硬的**：`localStorage` 与 `import '../../src'` 一律被 `assert-isolation.mjs` 拦（§8.13 撞过一次）。
7. **`--filter` 不能当"全量绿"用**：它可能根本没选中新用例（§8.14 踩过）。收尾一律全量跑一次。
8. **别把两件事塞进一个提交**：Rust 改动 + 界面改动尤其如此 —— 出问题时无法二分。

## 11. 建议顺序

```
P0-1 快捷键（✅ 已做）──┐
P0-2 手柄（✅ 已做）    ├─ 一起做也可，但分三个提交
P0-3 光标（✅ 已做）    ┘
      │
      ├→ P1-4 检索补齐（✅ 已做：Rust 一个入参 + 检索面板三项）
      ├→ P1-5 工具卡 diff（✅ 已做）
      │
      └→ P1-6 附件（✅ 已做）· P1-7 压缩（✅ 已做）
P1-8 工作目录（✅ 已做）→ P2-9 通知（✅ 已做）→ P2-10 托盘（✅ 已做）→ P2-11 安装包（✅ 已做）→ P2-12 i18n
```

**若只能做一件**：做 P1-5（工具卡 diff）。它是纯前端、无新后端、每天都被看见，
而且它验证的是「本端能不能自己把引擎的原始数据渲染好」这条主线。（✅ 已落地。）

**若目标是「能长期用下去」**：先做 P0-1（快捷键）+ P0-3（光标），这两项决定了「顺手」——功能再多，
输入体验不好也不会被日常使用。（三项 P0 已全部落地；按上面的顺序，**下一件是 P2-12 i18n**。）

## 12. 附录 A：改动面索引（排期时看冲突）

| 文件 | 会被哪些项改 |
|---|---|
| `nsh/ext/virlen-nsh-native/src/host.rs` | P1-4（游标入参）、P1-6（`attach_image` + `send` 入参）、P1-7（✅ `context` / `compress` / `cancelCompress`）、P1-8（✅ `set_workspace` + 按会话装配 security） |
| `nsh/src/state/host.ts` | P0-3（drafts 结构）、P1-4（`loadMoreSearch` / role）、P1-6（附件草稿）、P1-7（✅ 压缩）、P1-8（✅ setWorkspace）、P2-9（✅ `runEnded` / `takeRunEnded`） |
| `nsh/src/screens/host/index.tsx` | P0-1（快捷键）、P1-7（✅ 压缩面板入口）、P1-8（✅ 目录面板入口）、P2-9（✅ 前台判据 + 两条通知 effect + 点通知开会话）、P2-10（✅ 点通知先把窗口叫回来） |
| `nsh/src/desktop/shell.ts`（新） | P2-10（✅ 托盘 / 关闭语义 / 再次启动 / 主窗口句柄） |
| `nsh/App.tsx` | P2-10（✅ `closeOnPress:false` + `onClosePress` + `Window ref` → `DesktopShell`） |
| `nsh/src/screens/host/notifier.ts`（新） | P2-9（✅ 通知出口 + `HostNotifier`） |
| `nsh/src/domain/host-notify.ts`（新） | P2-9（✅ 判据 / id / 预览截断） |
| `nsh/src/screens/host/messages.tsx` | P1-5（diff 块）、P1-6（气泡里的图） |
| `nsh/src/screens/host/search-panel.tsx` | P1-4（翻页 / 分段 / 高亮） |
| `nsh/src/screens/host/composer.tsx` | P0-3（光标）、P1-6（附件缩略图） |
| `nsh/src/ui/text-field.tsx` | P0-3（`onSelectionChange` 透传） |
| `nsh/src/domain/tool-diff.ts`（新） | P1-5（✅ 已落地） |
| `nsh/src/domain/copy.ts` | 全部新增文案都会落到这里（先 grep 键名） |
| `nsh/DESIGN.md` | P0-1（键位表）、P0-2（手柄外观） |

**冲突提示**：`host.rs` / `state/host.ts` / `index.tsx` 是三份热点文件。如果两个人并行，
按「一个文件一个人」切分（例如 A 拿 P0 三项 + P1-5，B 拿 Rust 两项 + P1-4）比按特性切更安全。

## 13. 附录 B：本文没有做的事

这是一份**计划**，不是实现。它没有：

- 新增任何代码（`git status` 应当只有文档）；
- 修任何现存缺陷（现存偏差都在 `08-host-spike.md` 各自的 § 里，本文只在 §10 引用它们的结论）；
- 确认 §9 那五项待侦察项（未核实的就是未核实，不要当计划）。
