# 13 · Markdown 与代码块

> **批**：B4（内容）· **落点**：`TextView`（`nsh/base`）的可用配置 —— **本篇大部分是「查清 nsh 能给什么」**
>
> 桌面端自己写了一套 Markdown 渲染器（`markdown-renderer.tsx` 9.7 KB + `markdown-renderer.scss` 5 KB），
> 加一个 Monaco 代码块组件（`code-block.tsx` 26 KB + `code-block.scss` 5.4 KB）。
>
> nsh 端用的是 `nsh/base` 的 `TextView`（`markdown` + `options.streaming` + `codeBlockActions` + `styles`）。
> **能改什么取决于 `TextView` 暴露了什么** —— 这一篇的核心任务是**先把能力摸清楚**，
> 而不是急着改样式。
>
> ⚠️ 本篇的多处结论标着「**待查**」。查完要回填，**不要留着猜**。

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
| 段落 `p` | `margin: 0 0 2px`，`white-space: pre-wrap`，最后一个 `margin-bottom: 0` | 8-19 |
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
  markdown={text()}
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
| 全屏代码 | 有 | **无** |
| 语法高亮 | Monaco | **未知** |

**所以本篇第一件事：把 `TextView` 的实际外观截下来，与桌面端逐项比对。**

---

## 3. 第一步：能力摸底（必须先做）

### 3.1 截图比对实验

造一条**包含所有 Markdown 元素**的消息，在桌面端与 nsh 端各拍一张：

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

### 3.2 要查的 API

| 问题 | 查哪里 |
|---|---|
| `styles` 里能写哪些键？ | `.nsh/types/nsh/base.d.ts` 的 `TextView` props；`TextStyle` 的字段 |
| 有没有「代码块」单独的样式通道（`codeBlockClass` / `codeBlockStyle`）？ | 同上 |
| `options.streaming` 具体做什么？带不带光标？ | 同上 + `https://nsh.dev/elements/textview.md` |
| `codeBlockActions` 能放几个动作？有图标吗？ | 同上 |
| 语法高亮是内置还是可关？ | 同上 |
| 图片怎么渲染（`Image` 还是别的）？ | 同上 |
| 表格超宽怎么办（横向滚动）？ | 同上 |

### 3.3 填这张表

| 元素 | 桌面端 | NSH 端（实测） | 能否改 | 结论 |
|---|---|---|---|---|
| 正文行高 | 1.6 | ？ | ？ | |
| 行内代码底色 | `#e8e8ed` | ？ | ？ | |
| 代码块底色 | `#282c34` | ？ | ？ | |
| 代码块头栏 | 有（`#323844`） | ？ | ？ | |
| 语言标签 | 11px 大写 | ？ | ？ | |
| 复制按钮 | 26×26 | ？ | ？ | |
| 链接悬停下划线 | 有 | ？ | ？ | |
| 表格头的底色 | `#efeff5` | ？ | ？ | |
| 引用块左边线 | 3px 主色 | ？ | ？ | |
| `h1` 底边 | 有 | ？ | ？ | |
| 列表缩进 | 20 | ？ | ？ | |

---

## 4. 三种处置路径（按摸底结果选）

### 路径 A · `TextView` 的 `styles` 能覆盖大部分

**最好情况**。做法：

```tsx
const MARKDOWN_STYLES = {
  root: { fontSize: font('base'), lineHeight: 1.6 },
  // 下面这些键名要按 TextView 的 API 写 —— 是 `p` / `h1` / `code` 这样的标签名，还是 `paragraph` / `heading` 这样的语义名？
  // 以 base.d.ts 为准。
}
```

⚠️ **`styles` 里的颜色只能用 `color()`（已解析值），不能写类名**（`styles` 是对象，不是 class）。

### 路径 B · 「代码块」这个元素 `TextView` 表达不了

如果 `TextView` 的代码块**没有头栏、没有语言标、没有复制按钮**（很可能），
而桌面端有 —— 这是一处**可见的差异**。

三条路：

| 路 | 做法 | 代价 |
|---|---|---|
| B1 | 接受现状（只有一块等高亮代码，无头栏） | 0 |
| B2 | 用 `codeBlockActions` 补复制按钮（如果它渲染在块内某处） | 小 |
| B3 | **自己做代码块的渲染**：把 Markdown 里的代码块切出来，用 `View + Text` 自绘（头栏 + 语言 + 复制 + 代码正文），其余仍交给 `TextView` | **大**：要切分 Markdown、要处理流式期间的「半截代码块」、要自己做语法高亮 |

⚠️ **B3 是明确的下策**：`nsh/DESIGN.md` 与技能文档都说「Markdown 是 `TextView`，不要写一个 Markdown 解析器」。
B3 相当于重写一个部分解析器。**除非头栏信息（语言 + 复制）是硬需求，否则走 B1。**

→ **建议 B1 + B2**：接受「没有头栏」，但确保「复制代码」这个动作**可达**
（`codeBlockActions` 已经在用）。

### 路径 C · 完全不可配

如果 `TextView` 的样式一个都不给改（只能改 `root`）——
那就**只改 `root` 的字体与颜色**，其余记进 [19](19-unreachable.md) 的「已知差异」。

---

## 5. 代码块全屏

桌面端有「代码块全屏」（`position: fixed`，顶让 30px）。
nsh 端没有。

**成本**：需要在 `Dialog` 或一个 `position: 'fixed'` 的 `View` 里重画整个代码块。
**收益**：长代码（几百行）时能全屏读。

→ 记进 [20](20-roadmap.md)（中优先级）。**本轮不做**。

---

## 6. 斜体

⚠️ **这是一个必须验的点**。

桌面端为此写了很长的注释（`App.css:490-517`）：界面字体 `AlimamaAgileVF-Thin` **没有 italic 字面**，
而 `:root` 又设了 `font-synthesis: none`，所以直接 `font-style: italic` **完全无效**。
桌面端的三件套：

```css
font-style: italic;
font-synthesis-style: auto;          /* 只在这一层把合成斜体开回来 */
font-variation-settings: 'slnt' 12;  /* 变量字体自带的 slnt 轴 → 真斜体 */
```

nsh 端（字体大概率不同）：

1. 先看 `*斜体*` 在 `TextView` 里**到底斜不斜**（截图）；
2. 不斜 → 想办法（`TextStyle` 有 `fontStyle` 吗？有 `fontVariationSettings` 吗？）；
3. 都不行 → 记进 [19](19-unreachable.md)，并**在文档里写清「nsh 里星号斜体不显示」**，
   免得以后有人以为是渲染 bug。

---

## 7. 不做的项与理由

### 第 1 条 · Monaco 代码编辑器与全屏 Diff

C 类。桌面端的代码块在「已完成」状态下是**真 Monaco 编辑器**（带行号、缩进、语法高亮、查找框、右键菜单）。
nsh 端只有静态高亮。

→ [19](19-unreachable.md)。

### 第 2 条 · `<details>` 折叠块的 WAAPI 高度插值

桌面端用 `details-fold.ts`（5 KB）插值高度。nsh 端 `TextView` 怎么渲染 `<details>` 未知。

→ 先摸底。不支持就记进 [19](19-unreachable.md)。

### 第 3 条 · 代码块的语言标签与文件名

见 §4 路径 B。若 `TextView` 不暴露，接受差异。

### 第 4 条 · 表格的横向滚动

桌面端 `table-wrapper { overflow-x: auto }`。nsh 里表格超宽会怎样（换行？裁切？横向滚？）—— 摸底。

---

## 8. DoD 七问

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | **圆角** | 行内代码 4；代码块 8；表格 6；图片 8 |
| 2 | **字号** | 正文 14 / **行高 1.6**；`h1..h4` `1.35/1.2/1.1/1.05em`；代码 13 / 行高 1.5 / 等宽；语言标 11 大写 |
| 3 | **间距** | 段落下距 2；标题 `16 0 8`；列表 `3 0` + 缩进 20；代码块 `margin: 10 0` + 内距 `14 16`；引用块 `10 0` + `8 14` |
| 4 | **对齐** | 列表的项目符号与文字基线；代码块的等宽对齐；表格列的对齐 |
| 5 | **颜色** | ★ 代码块 `#282c34` / `#abb2bf` / 头栏 `#323844`；行内代码 `#e8e8ed` / `#642dd1`；引用块左线主色；表格头 `#efeff5` |
| 6 | **状态** | ① 链接悬停（下划线出现）；② 表格行悬停（变色）；③ 代码块复制按钮悬停；④ 流式中半截代码块（`options.streaming` 的处理）；⑤ 减动效 |
| 7 | **动效** | ① 链接下划线 150ms；② 代码块复制按钮 150ms；③ 图片出现（`md-image-appear` 0.3s）；④ `<details>` 开合 |

**额外检查**：
- **流式期间的半截 Markdown**：`**粗体`（未闭合）、`` ``` ``（未闭合代码块）、`| 表格 |`（未闭合）——
  三种都要看着不崩；
- 超长代码行（200 字符）：横向滚动还是折行？桌面端是**横向滚动**（`overflow-x: auto`）；
- 表格 10 列：是否会撑破气泡；
- **中文与英文混排**的断行位置。

---

## 9. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | Monaco 编辑器（行号 / 缩进参考线 / 查找 / 右键菜单） | 静态高亮 | C 类 |
| 2 | 代码块头栏（语言 + 文件名 + 复制） | 待摸底 | 若 `TextView` 不暴露 → 接受 |
| 3 | 代码块全屏 | 无 | §5，记 roadmap |
| 4 | `<details>` WAAPI 高度插值 | 待摸底 | §7 第 2 条 |
| 5 | 斜体三件套（变量字体 `slnt` 轴） | 待验 | §6 |
| 6 | 表格 `overflow-x: auto` | 待摸底 | §7 第 4 条 |
| 7 | 代码主题可切换（`domain/code-display/themes.ts` 20 KB） | 无（框架内置一种） | C 类（设置里没有「代码主题」） |
