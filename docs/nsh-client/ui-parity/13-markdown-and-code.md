# 13 · Markdown 与代码块

> **批**：B4（内容）· **落点**：`nsh/src/ui/markdown.ts`（新）+ 三处 `TextView` 的调用点
>
> **状态**：B4 已落地（2026-12）。走了 §4 的**路径 A**：`TextView` 的 `styles.*` 能覆盖绝大部分，
> 整套读数排版抽到了 `nsh/src/ui/markdown.ts`（消息正文 / 思考正文 / 工具输出 / 摘要共用一份）。
> 剩下的差距都是「框架不暴露」或「本端不做」，见 §9。
>
> **2026-10 补记**：§9 第 12 条（单个换行被并成空格）已做掉 —— `domain/soft-break.ts` 把**纯段落里**的
> 软换行预处理成硬换行（先用 `ui-probe` 钉死「框架并成空格 / 行尾两空格真的换行」，再动手），
> 三处 Markdown 调用点（正文 / 思考 / 摘要）都接上了；引用块内的段落与松散列表项里的段落仍不覆盖。
>
> 桌面端自己写了一套 Markdown 渲染器（`markdown-renderer.tsx` 9.7 KB + `markdown-renderer.scss` 5 KB），
> 加一个 Monaco 代码块组件（`code-block.tsx` 26 KB + `code-block.scss` 5.4 KB）。
>
> nsh 端用的是 `nsh/base` 的 `TextView`（`markdown` + `options.streaming` + `codeBlockActions` + `styles`）。
> **能改什么取决于 `TextView` 暴露了什么** —— 这一篇的核心任务是**先把能力摸清楚**，
> 而不是急着改样式。
>
> ⚠️ 本篇第一稿里多处标着「**待查**」，B4 已全部回填（结论优先于段落）。

---

## 1. 桌面端真值

### 1.1 Markdown 容器

出处：`markdown-renderer.scss`。

```
.markdown-renderer {
  font-size: var(--font-size-md);      /* 13（消息里的 .message-content 覆盖成 base 14） */
  line-height: 1.7;
  color: var(--text-primary);
  white-space: normal;
```

| 元素 | 样式 | 出处行 |
|---|---|---|
| 段落 `p` | `margin: 0 0 2px`，`white-space: pre-wrap`，最后一个 `margin-bottom: 0`（**单个换行因此保留成换行**，见 §9 第 12 条） | 8-19 |
| 标题 `h1`–`h4` | `margin: 16px 0 8px`，`font-weight: 600`，`line-height: 1.35`；首个 `margin-top: 0` | 22-35 |
| `h1` | **`font-size: 1.35em`** + 底边 1px + `padding-bottom: 6` | 38-43 |
| `h2` | `1.2em` | 46 |
| `h3` | `1.1em` | 50 |
| `h4` | `1.05em` | 54 |
| 行内代码 | `padding: 1px 6px`，圆角 4，底 `--inline-code-bg`，色 `--inline-code-color`，`0.9em`，等宽 | 66-78 |
| 链接 | 主色，无下划线，**悬停才加下划线**（`border-bottom` 1px，`transition .15s`） | 80-91 |
| 引用块 | `margin: 10px 0`，`padding: 8px 14px`，**左边 3px 主色**，底 `--blockquote-bg`，圆角 `0 6px 6px 0`，次要色，**斜体** | 95-108 |
| 列表 | `margin: 3px 0`，`padding-left: 20px`，`li { margin: 3px 0 }`；`ul` = `disc`，嵌套 `circle`；`ol` = `decimal` | 111-135 |
| 分隔线 | `border-top: 1px`，`margin: 16px 0` | 138-142 |
| 表格 | 外层 `overflow-x: auto` + 1px 边 + 圆角 6；`th` 底 `--table-header-bg` / 600 字 / 不换行；`td` 底 `--table-item-bg`；`th,td` `padding: 8px 12px`；`tbody tr:hover` 变色 | 145-181 |
| 粗体 | `font-weight: 600` | 184 |
| 删除线 | 次要色 | 190 |
| 图片 | `max-width: 100%`，圆角 8，`margin: 8px 0` | 194-199 |
| `<details>` | 开合由 `details-fold.ts` 用 WAAPI 插值高度 | 202-216 |

### 1.2 代码块

出处：`code-block.scss`。

```
.code-block-wrapper {
  margin: 10px 0;
  border-radius: 8px;
  border: 1px solid var(--border-color);
  background-color: var(--code-body-bg);   /* #282c34，不分明暗 */

  .code-block-header {
    display: flex; align-items: center; justify-content: space-between;
    padding: 6px 12px;
    background: var(--code-header-bg);     /* #323844 */
    color: var(--code-header-color);       /* #abb2bf */
    font-size: var(--font-size-sm);        /* 12 */

    .code-language {                       /* 语言标签 */
      font-weight: 500; text-transform: uppercase;
      font-size: var(--font-size-xs);      /* 11 */
      letter-spacing: .5px;
      font-family: 'Segoe UI Mono', 'SF Mono', Consolas, 'Courier New', monospace;
    }
    .code-file-name {                      /* 文件名（有的话） */
      font-size: var(--font-size-xs);
      opacity: .72;
      &::before {                          /* 前面的竖分隔符 */
        width: 1px; height: 11px; opacity: .35; margin-right: 8px; vertical-align: -1px;
      }
    }
    .code-copy-btn, .actions-list .action-btn {
      width: 26px; height: 26px; border-radius: 4px;
      background: rgba(255,255,255,.08);
      color: var(--code-header-color);
      transition: background .15s;
      svg { width: 14px; height: 14px; }
      &:hover { background: rgba(255,255,255,.18); color: #fff; }
    }
    .actions-list { gap: 6px; justify-content: flex-end; }
  }

  .code-fallback {                         /* 流式 / 超大文件时的纯文本回退 */
    padding: 14px 16px;
    background: var(--code-body-bg); color: var(--code-body-color);
    font-size: var(--code-font-size);      /* 13 */
    line-height: var(--code-line-height);  /* 1.5 */
    overflow-x: auto;
    font-family: var(--code-font-family);
  }
}
```

| 项 | 真值 |
|---|---|
| 块外距 | `margin: 10px 0` |
| 圆角 / 描边 | 8 / 1px `border-color` |
| **底色** | **`#282c34`，不分明暗**（Monaco 的深色主题，跟着代码主题走而不是应用主题） |
| 头栏 | `padding: 6 12`，底 `#323844`，字 `#abb2bf` 12px，**高约 38**（6+24+6 或 6+12+6 = 24？实际 `6+6+12×1.5 ≈ 30`） |
| 语言标签 | **11px 大写**，`letter-spacing: .5px`，等宽 |
| 复制按钮 | **26×26**，圆角 4，底 `rgba(255,255,255,.08)`，图标 **14**，悬停 `.18` + 白 |
| 代码正文 | 13px / 行高 1.5 / 等宽 / `padding: 14 16` |
| 全屏 | `position: fixed`，顶让出 30px，底 `--code-body-bg`，`z-index: 500` |
| 行号 | Monaco 自己画（`--diff-linenum-color` 等） |

### 1.3 代码块的关键取舍

```
⚠️ 流式 / 超大文件的回退层必须与 Monaco 同一套字号、行高、字族：
   两边差 1px，消息从「流式中」变成「已完成」（<pre> → Monaco）时就会跳一行。
```

—— `code-block.scss:150` 的原注释。**nsh 端没有 Monaco**，所以这一条不适用；
但它揭示了一个通用原则：**同一段代码在两种状态下渲染必须同参数**。

---

## 2. NSH 端现状

`TextView` 的使用（`messages.tsx`）：

```tsx
<TextView
  markdown={keepSoftBreaks(text())}   // 单个换行画成换行（§9 第 12 条）
  selectable={true}
  options={{ streaming: streaming() }}
  contextMenu={contextItems()}
  onContextMenuSelect={onContextSelect}
  codeBlockActions={CODE_ACTIONS}          // [{ id: 'copy', label: copy.copyCode }]
  styles={{ root: { fontSize: 14, color: color(props.mine ? 'primary-foreground' : 'foreground') } }}
/>
```

| 项 | 桌面端 | NSH 端 |
|---|---|---|
| 正文 | 14 / 行高 1.6 | 14 / **框架默认行高** |
| 代码块 | 深色 `#282c34`，头栏 + 语言标 + 复制 | **框架默认**（底色、头栏、语言标都未知） |
| 行内代码 | `#e8e8ed` / `#642dd1` | 框架默认？ |
| 链接 | 主色 + 悬停下划线 | 框架默认？ |
| 表格 | 自定义全套 | 框架默认？ |
| 引用块 | 左边 3px 主色 + 斜体 | 框架默认？ |
| 标题 | `1.35/1.2/1.1/1.05em` + `h1` 底边 | 框架默认？ |
| 列表缩进 | 20 | 框架默认？ |
| 图片 | 圆角 8、`max-width: 100%` | 框架默认？ |
| 全屏代码 | 有 | ✅ 有（B7：`Dialog` 重画，语言标 + 关闭；无查找框） |
| 语法高亮 | Monaco | **未知** |

**所以本篇第一件事：把 `TextView` 能给什么查清（B4 已做完，见 §3.2 / §3.3）。**

⚠️ 上面这张表是 B4 **动手前**的现状（右列一堆「框架默认？」）；现在的逐项结论在 §3.3。

---

## 3. 能力摸底（✅ B4 已查完）

### 3.1 截图比对实验（未做：开发沙箱无显示后端）

→ 改成**读类型 + 无头探针**：`TextViewStyles` 的每个键都能给 `StyleProp<TextStyle>`，
而 `TextStyle` 继承 `ViewStyle`（可以写 `backgroundColor` / `padding` / `opacity`）——
所以「能不能改」这一层的答案直接是 **能**，不用截图也能定。

⚠️ 但**改完长什么样**仍然只能靠真窗口看：`styles.*` 不落到 `TextView` 的宿主视图上，
`app.viewStyle()` 查不到（B4 实测），没有一条能断言的入口。这是本篇最大的验证缺口。

````markdown
# 一级标题
## 二级标题
### 三级标题
#### 四级标题

普通段落，含 **粗体**、*斜体*、~~删除线~~、`行内代码`、[链接](https://nsh.dev)。

> 引用块第一段
> 引用块第二段

- 无序项 1
- 无序项 2
  - 嵌套项（circle）

1. 有序项 1
2. 有序项 2

---

| 列 A | 列 B |
|---|---|
| 值 1 | 值 2 |

```rust
fn main() {
    println!("hello");
}
```

![图片](…)
````

**逐项记录**：字体、字号、颜色、间距、圆角、有没有底边、有没有高亮。

### 3.2 要查的 API（✅ 全部有结论）

| 问题 | 结论 |
|---|---|
| `styles` 里能写哪些键？ | 50+ 个部件键：`root` / `paragraph` / `heading`+`heading1..6` / `blockquote` / `alert*` / `list` / `listItem` / `listMarker` / `code` / `codeBlock` / `codeBlockHeader` / `codeBlockCode` / `link` / `strong` / `emphasis` / `strikethrough` / `image` / `table` / `tableHead` / `tableHeaderCell` / `tableCell` / `rule` / `details` / `footnote*` …。每键都是 `StyleProp<TextStyle>`，而 `TextStyle extends ViewStyle`（可写 `backgroundColor` / `padding` / `opacity` / `borderRadius`） |
| 有「代码块」单独的样式通道吗？ | 有：`codeBlock`（整块）/ `codeBlockHeader`（动作行）/ `codeBlockCode`（代码本身）/ `codeBlockScroll`（不折行的横向滚动层） |
| `options.streaming` 带不带光标？ | 不自带，但另有 `streamingCaret?: JSX.Element`（“Shown inline at the end of the last block”）—— 见 [12 §4](12-reasoning-and-stream.md) |
| `codeBlockActions` 能放几个？有图标吗？ | 不限；`{ id: 'copy' }` 内置（复制后自己显一下对勾），其余 id 的图标由 `renderCodeBlockAction` 给；按钮悬在代码块右上角，**悬停才现** |
| 语法高亮是内置还是可关？ | 内置（按语言着色），不能关；换整个代码块走 `renderCodeBlock`（= 自己做高亮，**不做**） |
| 图片怎么渲染？ | 默认 `<Image>`；可给 `renderImage` 自绘。**不给宽高时按原图尺寸排**（容器不拉伸时，见 [11 §3.4](11-message-bubble.md)） |
| 表格超宽？ | 框架自带横向滚动层（`tableScroll`），可用 `tableScrollbar={false}` 关掉指示条 |

### 3.3 逐项结论（B4 落地后的代码事实）

| 元素 | 桌面端 | NSH 端（`ui/markdown.ts`） | 结论 |
|---|---|---|---|
| 正文行高 | 1.6 | `lineHeightOf(14, LINE.body)` = 22 | ✅ |
| 行内代码 | `#e8e8ed` / `#642dd1` / 圆角 4 / `1 6` / 0.9em 等宽 | `code` 底色 + `code-foreground` + `RADIUS_XS` + 同上 | ✅ |
| 代码块底色 | `#282c34`（不分明暗） | `code-body-bg`（亮暗同值） | ✅ |
| 代码块头栏 | `#323844` + 语言标 11 大写 + 复制 26×26 | 无自定义头栏；**语言标签由框架给**（`codeBlockLanguageLabel`，工具输出里关掉），复制走 `codeBlockActions` 的悬停动作行 | ⚠️ 形状不同（见 §9 第 2 条） |
| 代码正文 | 13 / 1.5 / 等宽 / `14 16` | `codeBlockCode`：13 / 20 / `MONO_FONT`，内距 `14 16` 在 `codeBlock` 上 | ✅ |
| 链接悬停下划线 | 有 | 无（`link` 能改颜色/下划线，**没有悬停通道**） | ❌ 框架限制 |
| 表格头底 | `#efeff5` | `table-header-bg`（亮暗各一档） | ✅ |
| 表格正文底 | `#ffffff` | `table-item-bg` | ✅ |
| 引用块 | 左 3px 主色 + `f8f9fa` 底 + 右两角 6 + 斜体 | 同（思考块里关底色，只留左边线与斜体） | ✅ |
| `h1..h4` 字号 | `1.35/1.2/1.1/1.05em` | 同（`em` 跟着正文档位等比缩） | ✅ |
| 标题行高 | `1.35` | 继承 `root` 的点数（表达不了 em 行高） | ⚠️ 小差异 |
| 列表缩进 | 20 | `list { paddingLeft: 20 }` + `listItem` 上下 3 | ✅ |
| 分隔线 | `16 0` + 1px | `rule { marginVertical: 16, borderTopWidth: 1 }` | ✅ |
| 段落内换行 | 单个 `\n` 画成换行（`p { white-space: pre-wrap }`） | 同（`domain/soft-break.ts` 预处理成硬换行） | ✅ 2026-10 |

---

## 4. 三种处置路径（✅ 走了路径 A）

### 路径 A · `TextView` 的 `styles` 能覆盖大部分（**实际走的就是它**）

落地位置：`nsh/src/ui/markdown.ts` 的 `markdownStyles({ size, lineRatio, foreground, opacity, surfaces })`。
三处调用：消息气泡（14 / 1.6 / 前景或 `foreground`）、思考正文（12 / 1.5 / 次要色 / 0.4 不透明 / 关底色）、
工具输出与摘要（12–13 / 1.5）。

```tsx
styles={markdownStyles({ size: font('base'), lineRatio: LINE.body, foreground: color('foreground') })}
```

⚠️ 三条硬约束（写在新文件头注释里）：

1. **颜色只能用 `color()`**（已解析值）——`styles` 是对象不是 class，`bg-*` 写进去会被静默丢弃；
2. `lineHeight` 只有**点**这一支（没有 em），所以相对行高自己乘：`lineHeightOf(size, ratio)`；
3. 必须在**渲染期**调用（它读 `color()`，切深浅色要重算）——不要提成模块顶层常量。

### 路径 B · 「代码块」表达不了的部分（⚠️ 只做到 B2）

| 路 | 取舍 |
|---|---|
| B1 接受无头栏 | 不用（底色 / 等宽 / 内距 / 圆角都改成了桌面端那套） |
| **B2 用 `codeBlockActions` 补复制** | ✅ **做了**：悬在代码块右上角现形的 ghost 按钮 |
| B3 自绘代码块 | **不做**（要自己做 Markdown 切分 + 语法高亮） |

→ 净差：桌面端有一条 **`#323844` 的头栏**（语言大写标签 + 文件名 + 复制），
本端是「深色代码块 + 框架的语言标签 + 悬停动作行」。记 §9 第 2 条。

### 路径 C · 完全不可配（❌ 不成立）

---

## 5. 代码块全屏（✅ B7 已落地）

桌面端有「代码块全屏」（`position: fixed`，顶让 30px）。

**B7 的实现走了「重画」而不是「提升」**（不提升的理由见 [19 A2](19-unreachable.md)）：

1. `TextView` 的 `codeBlockActions` 支持**应用自己的 id**（`{ id: 'expand', label: '全屏查看' }`），
   回来走 `onCodeBlockAction`，`event.code` 直接给 `{ id, language, meta, code }` —— 不需要自己从
   Markdown 里挖代码块；
2. 全屏是 `Dialog` + `fenced(code, language)` 重画一遍：语法高亮仍是框框架给的（自己画就等于自己实现高亮）；
3. 头栏只有「语言标 + 关闭」（桌面端那里还有查找框，未做）。

**两处真机才看出来的问题（都已修，写在这里是因为以后每个浮层都会遇）**：

- `Dialog` 默认是**贴顶的 sheet**（`animation: "slide"`）。要它居中就得给 popup 一个
  `style={{ flex: 1, alignItems: 'center', justifyContent: 'center' }}` —— `ImageViewer` 也一并补了；
- `Dialog` 的遇罩盖不住**同级**的绝对定位浮层（「回到最新」那颗圆钮亮在遇罩上）。解法不是在浮层里调
  zIndex（`zIndex` 只在同一父容器内比较，见 `ui/layers.ts` 文件头），而是**有浮层时不渲染它**。

未做：查找框（全屏内的 Ctrl+F）；代码块自身的行号（`TextView` 不给）。

---

## 6. 斜体（⚠️ 本端已写上 `fontStyle: 'italic'`，但未在真窗口验）

结论：`TextStyle` **有** `fontStyle`，引用块已写 `fontStyle: 'italic'`。

但「`*斜体*` 里的星号文字到底斜不斜」取决于框架会不会把 `emphasis` 渲染成 italic 以及**字体有没有 italic 字面** ——
本端的字体栈是系统字体（`UI_FONT`，不是 `AlimamaAgileVF-Thin`），Windows 的 Segoe UI / 微软雅黑
都有真 italic 字面，所以**大概率是斜的**。
⚠️ 但本轮**没有真窗口**验证，也没在 `emphasis` 上叠 `fontStyle`（框架自带的 italic 会被 `styles` 覆盖吗？未验）。
→ 留一条「待真窗口确认」，不当作已对齐。

---

## 7. 不做的项与理由

### 第 1 条 · Monaco 代码编辑器与全屏 Diff

C 类。桌面端的代码块在「已完成」状态下是**真 Monaco 编辑器**（带行号、缩进、语法高亮、查找框、右键菜单）。
nsh 端只有静态高亮。

→ [19](19-unreachable.md)。

### 第 2 条 · `<details>` 折叠块的 WAAPI 高度插值

桌面端用 `details-fold.ts`（5 KB）插值高度。
本端：`TextView` 有 `details` / `summary` / `summaryMarker` 三个样式键，所以**渲染得上**，
但「开合有没有高度动画」未验（框架自己的行为）→ 归零风险，不追。

### 第 3 条 · 代码块的语言标签与文件名

语言标签：框架的 `codeBlockLanguageLabel` 给了（工具输出里关掉，因为那一段本来就没有语言）。
文件名：桌面端的 `code-file-name` 没有对应通道 → **不做**。

### 第 4 条 · 表格的横向滚动（✅ 框架自带）

`tableScroll` 就是那个横向滚动层，`tableScrollbar={false}` 可关指示条。无需自己做。

---

## 8. DoD 七问

| # | 问题 | 代码事实 |
|---|---|---|
| 1 | **圆角** | 行内代码 `RADIUS_XS`=4；代码块 `RADIUS_MD`=8；表格 `RADIUS_SM`=6；图片 8 |
| 2 | **字号** | 正文 14 / 行高 22（1.6）；`h1..h4` `1.35/1.2/1.1/1.05em` + 600；代码 13 / 行高 20 / 等宽；语言标由框架 |
| 3 | **间距** | 段落下距 2；标题 `16 0 8`；列表 `paddingLeft: 20` + `listItem` 上下 3；代码块 `marginVertical: 10` + 内距 `14 16`；引用块 `marginVertical: 10` + 内距 `8 14` |
| 4 | **对齐** | 列表符号由框架摆在缩进上（`listMarker` 右对齐到正文）；代码块等宽对齐；表格 `tableScroll` 横向滑 |
| 5 | **颜色** | ★ 代码块 `code-body-bg` `#282c34` / `code-body-color` `#abb2bf`；行内代码 `code` / `code-foreground`；引用块左线 `primary` + `blockquote-bg`；表头 `table-header-bg` / 正文 `table-item-bg`。深色档已看过（`dark-markdown` 图，2026-10）：代码块与助手气泡**几乎同色**是桌面端自己的取值（代码底不分明暗），靠 1px 描边分层 |
| 6 | **状态** | ① 链接悬停下划线：❌ 无通道；② 表格行悬停：❌ 无通道；③ 代码块复制按钮：✅ 悬停现形（框架）；④ 流式中半截 Markdown：`options.streaming` 处理（`08 §8.33`）；⑤ 减动效：无自主动效 |
| 7 | **动效** | ① 链接 150ms：无；② 复制按钮：框架自己给；③ 图片淡入：未设（见 [11 §7](11-message-bubble.md) 第 9 条）；④ `<details>`：框架行为，未验 |

**额外检查**（本轮实际能做的）：
- ✅ **段落里的单个换行**：桌面端靠 `white-space: pre-wrap`，本端靠 `domain/soft-break.ts` 换硬换行 ——
  `host-shell-harness` 的「正文：单个换行」用例钉着（无障碍文本里必须带 `\n`），真机图 `messages` 里
  「完事。/ 顺手把 clippy 也跑一遍。」是两行；思考正文那两行在 `reasoning-expanded` 里也看得见；
- ✅ 围栏代码块里不动：单测钉了「``` / ~~~ / 未闭合」三种；
- ⚠️ 流式半截 Markdown（未闭合 `**` / ``` ``` `` / 表格）：靠 `options.streaming`，本轮没造新用例（旧用例的流式断言仍在跑）；
- ⚠️ 超长代码行：框架的 `codeBlockScroll` 是横向滚动（桌面端同）；
- ⚠️ 表格 10 列：靠 `tableScroll`，不挤破气泡；
- ⚠️ **改完到底好不好看：本轮无一条可断言的入口**（`styles.*` 不进 `viewStyle`）——这是本篇最大的风险缺口。

---

## 9. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | Monaco 编辑器（行号 / 缩进参考线 / 查找 / 右键菜单） | 静态高亮 | C 类 |
| 2 | 代码块头栏（`#323844`：语言大写 + 文件名 + 复制 26×26） | 深色代码块 + 框架的语言标签 + **悬停动作行**（复制） | 不做自绘代码块（§4 路径 B3）：要重写 Markdown 切分 + 语法高亮 |
| 3 | 代码块全屏（`Dialog` 里重画 + 语言标） | 同（`codeBlockActions` 自加 `expand` 项） | ✅ 已对齐（B7）；差一个查找框 |
| 4 | `<details>` WAAPI 高度插值 | 框架行为（未验） | §7 第 2 条 |
| 5 | 斜体三件套（`font-synthesis-style` + `slnt` 轴） | 只写 `fontStyle: 'italic'` | 字体栈不同，大概率不需要那三件；**未真窗口验证**（§6） |
| 6 | 表格 `overflow-x: auto` | 框架自带 `tableScroll` | ✅ 不算差异 |
| 7 | 代码主题可切换（20 KB 主题表） | 无（框架内置一种） | C 类（设置里没有「代码主题」） |
| 8 | 链接悬停加下划线、表头行悬停变色 | 无 | `styles` 没有悬停通道（`hoverStyle` 只给控件，不给 Markdown 部件） |
| 9 | 标题行高 1.35（相对字号） | 继承 `root` 的点数 | `lineHeight` 只收数字，没有 em |
| 10 | 行内代码悬停底色 `--inline-code-hover-bg` | 无 | 同上；且只在「可点的行内代码」上用（本端没有） |
| 11 | 引用块 / 表格在思考块里也有底色 | 思考块里**关掉**（`surfaces: false`） | 一长段旁注里冒出两块色斑比什么都显眼（本端取舍） |
| 12 | 段落 `white-space: pre-wrap`：正文里**单个换行**保留成换行 | 同（`domain/soft-break.ts` 预处理成硬换行） | ✅ 2026-10 已对齐。`MarkdownOptions` 没有 soft-break 开关（只有 math / html / alerts / links / images / frontmatter / mdx / streaming），所以只能预处理：**只给「相邻两行都是纯段落续行」**加行尾两空格，围栏代码 / 列表 / 表格 / 标题 / 引用 / 分隔线 / 带缩进的行一律不动（都有单测）。剩两处不覆盖：**引用块内的段落、松散列表项里的段落**（行首带 `>` 或缩进，与围栏里的代码长得一样，靠行首分不开） |
