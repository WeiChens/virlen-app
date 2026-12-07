# 14 · 工具卡

> **批**：B4（内容）· **落点**：`nsh/src/screens/host/messages.tsx` 的 `ToolCard` / `ToolGroup` / `StatusDot`、`nsh/src/domain/message-rows.ts` 的视图模型
>
> **状态**：B4 已落地（2026-12）。通用卡的形状（无框无底的聚合行 / 3-12 内距 / 圆角 6 / 8pt 状态点 /
> 三段文字）与工具组（组头 + 工具名胶囊 + 左边 1px 竖线）都已按桌面端对齐；40 种专属卡仍然不做（§5）。
>
> ⚠️ **本篇与用户当前需求冲突，先读 §0。**
>
> 桌面端有 **40+ 种工具卡**（`src/ui/pages/chat/components/tool-call/` 下 40 个 tsx + 60 KB 的 `style.scss`）：
> 每种工具（`read_file` / `edit_file` / `execute_command` / `web_search` / `todo_write` / `mcp` / …）
> 有自己的卡片形态与专属交互。
>
> nsh 端只有**一种**通用卡（名字 + 入参摘要 + 规模 + 折叠）。
> **这是 C 类差距里最大的一块。**

---

## 0. 前置：与当前需求的关系

会话开始时用户明确说过：**「先不考虑 tools 的展示」**（`08 §8.33`）。
所以：

- 本篇**只做**：通用卡的形状对齐（折叠行 / 分组 / 状态点 / diff 块）+ 40 种卡的**现状记录**；
- 本篇**不做**：逐种工具卡的复刻。

若以后要做，按 §6 的清单挑高价值的几种（建议先做 `read_file` / `edit_file` / `execute_command` 三种，
它们占真实使用的绝大多数）。

---

## 1. 桌面端真值

### 1.1 单条工具卡（折叠态）

出处：`tool-call/style.scss:1-80`。

```
.tool-call-message {
  display: flex; align-items: center; gap: 8px;
  padding: 3px 12px;
  margin: 0 8px 0 28px;            /* ← 左缘 28（与消息正文同一列） */
  border-radius: 6px;
  font-size: var(--font-size-sm);  /* 12（容器级） */
  max-width: 95%;
  width: fit-content;
  cursor: pointer;

  .tool-call-point {               /* 状态点 8×8 */
    width: 8px; height: 8px; border-radius: 50%;
    background: var(--done-color);  /* 成功 = --color-success #0fcd55 */
    margin-right: 2px;
    transform: translateY(-2px);    /* ← 上移 2px（视觉对齐文字基线） */
    transition: all .3s ease;
    &.error   { background: var(--error-color); border-radius: 20%; }   /* 方形 */
    &.pending { background: var(--pending-color); animation: pulse 1s infinite; }
  }

  .tool-call-label       { font-size: var(--font-size-xs);  /* 11 */
                           color: var(--text-secondary); 省略号 }
  .tool-call-short-text  { font-size: var(--font-size-2xs); /* 10 */
                           color: var(--text-secondary); flex: 1; 省略号 }
  .tool-call-timing      { font-size: var(--font-size-xs); color: var(--text-tertiary); }
  .tool-call-status      { font-size: var(--font-size-xs); }
}
```

| 元素 | 真值 |
|---|---|
| 卡片外距 | `margin: 0 8px 0 28px`（**左缘 28**） |
| 内距 | `padding: 3px 12px` |
| 圆角 | **6** |
| 字号 | 容器 12；工具名 **11**；短文本 **10**；计时 **11** 三级色 |
| **无底色** | ⚠️ 折叠态**没有底色**（透明），只有展开态才有 `hover-bg` |
| 状态点 | 8×8：成功绿色圆 / 失败红色（**圆角 20%，变方**）/ pending 琥珀 + `pulse` 1s |
| 状态点上移 | `translateY(-2px)` |
| 最大宽 | `95%`，`width: fit-content` |

⚠️ **注意与 nsh 端的最大差别**：桌面端的单条工具卡是**一行「无框、无底色」的聚合行**
（`tool-call-group.scss` 的注释专门说了：「折叠头不是移动端那张描边卡片的翻版…无描边、透明底、hover 高亮」）。

### 1.2 工具组（≥2 条连续调用）

出处：`message/tool-call-group.scss`（91 行）。

```
.tool-group {
  margin: 2px 8px 2px 28px;        /* 左缘 28 */
  width: 93%;

  &__head {
    display: flex; align-items: center; gap: 8px;
    padding: 4px 10px;
    border-radius: 8px;
    background: transparent;
    color: var(--text-secondary);
    transition: background .15s ease;
    width: fit-content; max-width: 82%;
    &:hover { background: var(--hover-bg); }
  }

  &__label  { font-size: var(--font-size-sm); /* 12 */ white-space: nowrap; }
  &__tools  {                      /* 工具名预览 */
    font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
    font-size: var(--font-size-2xs);   /* 10 */
    color: var(--text-tertiary);
    background: var(--hover-bg);
    border-radius: 5px;
    padding: 1px 6px;
    max-width: 280px; 省略号
  }
  &__timing { font-size: var(--font-size-xs); color: var(--text-tertiary); }
  &__caret  { width: 12px; height: 12px; fill: var(--text-tertiary);
              transition: transform .2s ease;
              &.is-open { transform: rotate(180deg); } }

  &__body {
    display: flex; flex-direction: column; gap: 2px;
    margin-top: 2px;
    border-left: 1px solid var(--border-color);   /* ← 组内左侧 1px 竖线 */
  }
  &__body .tool-call-message { margin-left: 0; }  /* 组内卡片去掉左外边距 */
}
```

| 元素 | 真值 |
|---|---|
| 组外距 | `margin: 2px 8px 2px 28px` |
| 组头内距 | `padding: 4px 10px`，圆角 8，`gap: 8` |
| 组头标签 | 12px 次要色（**「N 次工具调用」**） |
| 工具名预览 | **10px 等宽**，`hover-bg` 底，圆角 5，内距 `1 6`，最大宽 280 |
| 计时 | 11px 三级色 |
| 箭头 | 12×12，三级色，展开 `rotate(180deg)`，0.2s |
| 组体 | `gap: 2`，**左边 1px 竖线**（`border-color`） |

### 1.3 展开态

```
.tool-call-expand-view {
  padding: 7px 12px;
  margin: 4px 25px;
  border-radius: 6px;
  background: var(--hover-bg);      /* ← 展开才有底色 */
  font-size: var(--font-size-sm);   /* 12 */
  max-width: 80%;
  width: fit-content;
}
```

### 1.4 40+ 种工具的专属形态

`src/ui/pages/chat/components/tool-call/` 下，每种工具一个 tsx，且都共享 `style.scss`（60 KB）
里的通用片段（`.tool-short-row` / `.tool-short-strong` / `.tool-short-dim` / `.tool-short-danger`）。

数量最多的几类：

| 类别 | 工具 | 专属形态 |
|---|---|---|
| 文件读取 | `read_file` | 语法高亮预览 + 行号 + 折叠 + 「点击打开文件」 |
| 文件编辑 | `edit_file` | **Side-by-side diff**（`SideBySideDiff.tsx` 20 KB）+ Monaco Diff（`MonacoDiffView.tsx` 24.8 KB） |
| 命令执行 | `execute_command` | 终端块（`TerminalBlock.tsx` 17.9 KB，xterm） |
| 脚本执行 | `execute_script` | 同终端 |
| 搜索 | `web_search` / `search_text_in_file` / `search_file_by_name` | 命中列表（带高亮） |
| 网页抓取 | `web_fetch` | 正文摘要 + 「打开浏览器」 |
| 待办 | `todo_write` | 清单（勾选态图标 + 删除线） |
| MCP | `mcp_tool` / `mcp_resource` | 服务名徽标 + 工具名 |
| 知识库 | `knowledge_base` | 文档卡片 |
| 文档解析 | `parse_document` | 元信息 + 页数/表数 |
| 图片 OCR | `vision_analyze` | 图片缩略 + 识别文本 |
| 后台服务 | `background_service` | 服务状态面板（启动 / 停止 / 日志） |
| 对话历史 | `query_messages` | 命中消息列表 |
| 记忆 | `memory` | 记忆条目卡 |
| 呈现 | `present` | 交付物卡片（文件预览） |
| 简单 | `get_current_time` / `mkdir` / `list_files` / `delete_file` / `copy_move_file` / `write_file` | 一行摘要 |

---

## 2. NSH 端（B4 之前的差距快照）

> 完整对照表在 §2.1；这里只留「改之前长什么样」，因为那是一个**方向性**的错误。

`messages.tsx` 的 `ToolCard`：

```tsx
<View
  class={props.nested ? 'bg-card' : 'bg-tool'}    // ⚠️ 有底色（桌面端折叠态无底色）
  onPress={props.onToggle}
  style={{ paddingHorizontal: 10, paddingVertical: 8, gap: 4, borderRadius: RADIUS }}  // ⚠️ 10，应 6
>
  <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
    <Icon name={view().status === 'ok' ? 'check' : 'close'} size={13}
          color={view().status === 'ok' ? color('success') : color('destructive')} />
    …名字 / 规模…
  </View>
  …
</View>
```

| # | 项 | 桌面端 | NSH 端 | 处理 |
|---|---|---|---|---|
| 1 | 折叠态底色 | **透明** | `bg-tool`（浅黄 `#fef9c3`） | **去掉**（见 §3.1） |
| 2 | 左缘 | **28** | 20（行内距） | [10 §2](10-message-list.md) |
| 3 | 内距 | `3 12` | `10 8` | 改 |
| 4 | 圆角 | **6** | 10 | 改 |
| 5 | 状态 | 8×8 圆点（绿圆 / 红方 / 琥珀脉冲） | `check` / `close` **图标 13** | 改成圆点（见 §3.2） |
| 6 | 工具名 | 11px 次要色 | `font('xs')`（11）+ `muted-foreground` ✅ | ✅ |
| 7 | 短文本 | 10px（`2xs`）次要色 | `font('2xs')`（10）+ `muted-foreground` ✅ | ✅ |
| 8 | 规模（行数） | 11px 三级色 | `font('xs')` + `muted-foreground-weak` ✅ | ✅ |
| 9 | 悬停 | `hover-bg` | `hoverStyle`（`accent`） ✅ | ✅ |
| 10 | 工具组 | 「N 次工具调用」+ 工具名预览 + 计时 + 箭头 + 左 1px 竖线 | 组头 + 工具名胶囊 + 左 1px 竖线；**没有计时**（引擎不给时间戳，见 `nsh/DESIGN.md` 偏差 16） | 近似 ✅ |
| 11 | 展开态 | `padding: 7 12`，底 `hover-bg`，圆角 6 | `paddingVertical 7` + 水平 12 + `accent` 底 + 圆角 6 ✅ | ✅ |
| 12 | diff 块 | Side-by-side / Monaco | 单栏 unified（`domain/tool-diff.ts`，`08 §8.19`） | **保留**（本端取舍，见 §5） |
| 13 | 40 种专属卡 | 有 | **一种通用卡** | C 类，见 §6 |

---

### 2.1 逐项落地结果（B4，2026-12）

| # | 项 | 桌面端 | NSH 端（现在） | 结论 |
|---|---|---|---|---|
| 1 | 折叠态底色 | **透明** | `bg-transparent` + `hoverStyle: accent` | ✅ 已改（以前是 `bg-tool` 浅黄卡） |
| 2 | 左缘 | **28** | 行内距 20 + 包裹 8 = 28 | ✅ |
| 3 | 内距 | `3 12` | `paddingVertical: 3` / `paddingHorizontal: 12` | ✅ |
| 4 | 圆角 | **6** | `RADIUS_SM` = 6 | ✅ |
| 5 | 状态点 | 8×8（绿圆 / 红方 / 琥珀脉冲） | `StatusDot`：8×8、`success-bright` 圆 / `destructive` **圆角 2（方）** / `warning` + `animationName: 'pulse'` | ✅ |
| 6 | 工具名 | 11px 次要色 | `font('xs')` + `text-muted-foreground` | ✅ |
| 7 | 短文本（入参） | 10px `2xs` | `font('2xs')` + `numberOfLines: 1` | ✅ |
| 8 | 规模 | 11px 三级色 | `font('xs')` + `text-muted-foreground-weak` | ✅ |
| 9 | 悬停 | `hover-bg` | `hoverStyle={{ backgroundColor: color('accent') }}` | ✅ |
| 10 | 工具组 | 组头 `4 10` + 圆角 8 + 标签 12 + 工具名胶囊（10 等宽）+ 计时 11 + 箭头 12 + 组体左 1px 竖线 | 同形：组头 `padding 4 10` / `RADIUS_MD` / 标签 `font('sm')` / **工具名胶囊**（`MONO_FONT` + `font('2xs')` + `accent` 底 + 圆角 5 + `1 6` + `maxWidth: 280`）/ 规模当计时位 / 箭头 12 + `rotate(180deg)`；组体 `gap: 2` + `borderLeftWidth: 1` | ✅（新增 `toolGroupView().names`：去重保序、最多三个 + …） |
| 11 | 展开态 | `padding: 7 12` / `margin: 4 25` / 底 `hover-bg` / 圆角 6 | 同（`bg-accent` + `padding 7 12` + `marginTop: 4` / `marginLeft: 25` + `RADIUS_SM`） | ✅ |
| 12 | diff 块 | Side-by-side / Monaco | 单栏 unified（`domain/tool-diff.ts`） | 保留（本端取舍） |
| 13 | 40 种专属卡 | 有 | 一种通用卡 | C 类（§5） |

顺带四件：

- 折叠行加了 `alignSelf: 'flex-start'`：否则悬停底会横跳整屏（桌面端是 `width: fit-content`）；
- 单卡多了一枚 **12pt 的箭头**（展开时 `rotate(180deg)`，200ms）——桌面端单卡没有它，但本端靠它告诉用户「这行能点」（记 §8）；
- 工具卡的 `Icon check/close` **删了**，换成状态点（桌面端就是圆点）；
- 工具输出与入参 JSON 的 `TextView` 开始走 `ui/markdown.ts` 的读数排版 —— 代码块变成深色 `#282c34`（以前是框架默认）。
- **命令输出的 ANSI 颜色已还原**（B9）：带转义时改走 `ui/ansi-text.tsx`（外壳仍是 `codeBlockSurface()`），
  没有转义的一律仍是 `TextView` —— 代码块动作 / 语言标签 / 选中都照旧。

---

## 3. 落地方案（通用卡）

### 3.1 去掉折叠态的底色（✅ 已落地）

**这是一处方向性错误**：桌面端折叠态是「一行无框无底的聚合行」，
nsh 端是「一张浅黄色的卡」。

后果：连续 10 次工具调用时，屏幕上是一叠黄色块（nsh）vs 是 10 行灰字（桌面端）。
**视觉噪音差一个量级。**

改：

```tsx
<View
  class="bg-transparent"                                  // ← 折叠态无底色
  hoverStyle={{ backgroundColor: color('accent') }}       // ← 悬停才显形
  onPress={props.onToggle}
  style={{
    paddingHorizontal: 12,
    paddingVertical: 3,
    borderRadius: RADIUS_SM,      // 6
    flexDirection: 'row',
    alignItems: 'center',
    gap: 8,
  }}
>
```

⚠️ **`bg-tool`（`#fef9c3`）这个 token 该怎么处置？**
桌面端 `--tool-bubble-bg` 在**展开态**用于「工具输出正文块」的底（`.tool-call-expand-view`
用的是 `hover-bg`，不是 `tool-bubble-bg`）。

查桌面端 `tool-bubble-bg` 的真实消费者：`.message-bubble.tool .message-content`
（`message-bubble.scss:118`）—— 那是**老版工具气泡**（role='tool' 整条消息），
现在的桌面端已经不这么用了（改用 `tool-call-message`）。

→ **`tool` token 保留**（[02](02-tokens.md) 已列），但**通用卡的折叠态不用它**。
（B4 实际做法：折叠行 `class="bg-transparent"` + `hoverStyle: accent`；`tool` / `tool-foreground`
在本端已无消费者，没删是因为它还在 `theme.json` 的语义色表里、删了要同步 02 篇。）

### 3.2 状态：图标 → 圆点（✅ 已落地：`StatusDot`）

桌面端用 8×8 的圆点表示状态，**不用图标**。理由（从形态推断）：工具调用很密，一行一个 13px 的
`✓` / `✕` 会显得重复；8px 的圆点足够表达「成 / 败 / 进行中」且不抢空间。

```tsx
/** 工具卡状态点（8×8）：成功绿圆 / 失败红方 / 进行中琥珀脉冲。 */
function StatusDot(props: { status: ToolView['status']; pending?: boolean }) {
  // pending 的脉冲动画见 05-motion.md §3.4
  return (
    <View style={{
      width: 8, height: 8,
      borderRadius: props.status === 'error' ? 2 : 4,     // 方 / 圆
      backgroundColor: color(
        props.status === 'error' ? 'destructive'
          : props.pending ? 'warning' : 'success'),
      // 桌面端的 translateY(-2px)：让圆点的视觉中心与文字基线对齐
      marginTop: -2,
    }} />
  );
}
```

⚠️ 桌面端的成功色是 `--color-success = #0fcd55`（很亮），nsh 的 `success = #2e7d32`（深绿）。
在 8px 的小点上，`#0fcd55` 与 `#2e7d32` 的差别**很显眼**（亮绿 vs 墨绿）。
→ 这一处值得为「小面积元素」单独补一个 `success-bright`（见 [02 §3 第 9 条](02-tokens.md) 的同一处理）。
若补不了，接受（记小差异）。

**落地（B4）**：补了 `success-bright` token（亮 `#0fcd55` / 暗 `#14b74f`，与桌面端两档一致），状态点用它。
三件代码事实：

1. 尺寸 / 形状：8×8，`borderRadius: status === 'error' ? 2 : 4`（方 / 圆），`marginTop: -2`；
2. 脉冲：`animationName: 'pulse'` + `animationDuration: 1000` + `iterations: 'infinite'`（**原生动画**，
   不建 `AnimatedValue` —— 行里不能建 signal）；`reduceMotion()` 时不给这两个字段；
3. 验证边界：`app.viewStyle()` 只报 `backgroundColor` / `opacity`，**不报 `borderRadius`** ——
   「失败是方点」只能真窗口看，用例钉的是「8×8 + 成败换色」。

### 3.3 三段文字的层次（✅ 已落地）

| 段 | 字号 | 颜色 | 内容 |
|---|---|---|---|
| 工具名 | **11**（`xs`） | 次要 | `read_file` |
| 短文本（入参摘要） | **10**（`2xs`） | 次要 | `src/main.rs` |
| 规模 / 计时 | **11**（`xs`） | **三级** | `128 行` / `1.2s` |

`2xs` 档在 B1 已建档（`FONT['2xs'] = 10`），不用兑底 11：三段各自取档，不写裸 px。

### 3.4 工具组（✅ 已落地）

按 §1.2 的规格对齐（组头 `padding: 4 10`、圆角 8、标签 12、工具名预览 10 等宽 + `accent` 底、
规模当计时位、箭头 12、组体左边 1px 竖线 `gap: 2`）。等宽字体用 `MONO_FONT`（`tokens.ts`）。

**工具名预览的数据**在 `domain/message-rows.ts` 的 `toolGroupView().names`：按首次出现顺序**去重**，
多于三个给省略号（同名重复调用不该列三遍）—— 有单测（`message-rows.test.ts`）。

### 3.5 diff 块（✅ 保留现状 + 配色核对）

nsh 端现在的做法（`08 §8.19`）：单栏 unified，一行一条，`bg-diff-add` / `bg-diff-del` 行底，
`MONO_FONT` 等宽，行号次要色。

桌面端是 **Side-by-side**（左右对比）+ Monaco。

→ **不搬**（见 §5 第 1 条）。但要**核对配色**是否一致（`--diff-new-line-bg` 等已在 [02 §2.4](02-tokens.md)）。
⚠️ **行号列的底色**（`--diff-*-linenum-bg`）nsh 端没有 → 补齐或在 diff 块里内联（见 [02 §2.4](02-tokens.md)）。

---

## 4. 一处必须保留的本端做法

### 4.1 「有 diff 就不画入参 JSON」（`08 §8.19`）

桌面端 `edit_file` 卡是「Monaco diff + 底部入参」，nsh 端是「unified diff」+ **不摊入参**。

这是本端的取舍：unified diff 已经把 `old_string` / `new_string` 表达清楚了，再摊一份 JSON 是重复。

→ **保留**。记小差异（「少一块入参 JSON」）。

---

## 5. 不做的项与理由

### 第 1 条 · 40+ 种工具的专属卡片

C 类中最大的一块。理由：

1. **每种卡都要专属交互**：`read_file` 要点开文件、`edit_file` 要 diff、`execute_command` 要终端、
   `present` 要预览交付物 —— 这些都依赖**本端没有的能力**（文件浏览、Monaco、xterm、预览面板）；
2. **数据也未必齐**：本端的 `MessageDTO` 只有 `toolName` / `toolArgs` / `toolArgsFull` / `text`，
   而桌面端的每种卡都读自己的结构化字段（如 `parse_document` 读页数/表数、`web_search` 读命中数组）；
3. **收益与成本不成比例**：真实使用里 90% 是 `read_file` / `edit_file` / `execute_command` / `search_*`，
   其余是长尾。

→ [19](19-unreachable.md) 逐条给结论。若以后要做，按 §6 挑。

**B7 的例外：`todo_write` 已经做了，而且只做了它一条。** 理由是它**不需要任何新能力**：
清单就在入参里（`todos[{content,status}]`），展开后是状态点 + 文字，不用终端 / 浏览器 / 预览。

- 三档状态靠**形状**分：完成是勾（+ 删除线）、进行中是实心圆、待办是空心圆；认不出的值一律算待办
  （编一个「已完成」比不显示更糟）；
- 清单卡下**不再把输出套代码块**：引擎的回执就一句「已更新 3 项任务」，套 `fenced()` 会占掉半张卡高；
  判断依据是「入参里有 `todos`」，与工具名无关（名字缺失时也能画出来）；
- `web_search` / `mcp_tool` **不做专属卡**：它们的折叠行已经有查询词 / 服务器名（`tool-args.ts` 一处给），
  展开就是输出全文 —— 再包一层卡片只是多一个框，没有新信息。

### 第 2 条 · Side-by-side diff / Monaco Diff

C 类（无 Monaco）。→ [19](19-unreachable.md)。

### 第 3 条 · 终端块（xterm）

C 类（无终端控件）。→ [19](19-unreachable.md)。

### 第 4 条 · 「点击打开文件」的跳转

桌面端 `read_file` 卡的路径可点，点了在侧栏打开文件预览。

→ C 类（无文件浏览）。记小差异。

---

## 6. 如果以后要做：优先级与最小形态

按「真实使用频率 × 实现成本」排序：

| 优先 | 工具 | 最小形态 | 成本 |
|---|---|---|---|
| 1 | `read_file` | 名字 + 路径（可复制）+ 行数 + 展开看内容（已是现状） | 0（现状够） |
| 2 | `edit_file` | unified diff（已是现状） | 0 |
| 3 | `execute_command` | 命令原文（等宽）+ 退出码 + 输出（已是现状） | 0 |
| 4 | `todo_write` | 清单（勾选图标 + 删除线）—— **本端有数据吗？** 需要 `toolArgsFull` 里的清单 JSON | 中 |
| 5 | `web_search` / `search_text_in_file` | 命中列表（带高亮） | 中 |
| 6 | `mcp_tool` | 服务名徽标 + 工具名 | 小 |
| 7 | `present` | 文件名 + 「无法预览」 | 小 |
| — | 其余 33 种 | 保持通用卡 | — |

> 判据：**只有当「通用卡的信息不够用」时才做专属卡**。`read_file` 的行数与内容、`edit_file` 的 diff、
> `execute_command` 的命令与输出 —— 这三样的信息在通用卡里已经全了。

---

## 7. DoD 七问

| # | 问题 | 代码事实 |
|---|---|---|
| 1 | **圆角** | 折叠行 `RADIUS_SM`=6；组头 `RADIUS_MD`=8；组体左边 1px 竖线；展开态 `RADIUS_SM`=6 |
| 2 | **字号** | 工具名 `xs`=11；短文本 `2xs`=10；规模 `xs`=11（`muted-foreground-weak`）；组标签 `sm`=12；工具名胶囊 `2xs`=10 等宽 |
| 3 | **间距** | 折叠行 `padding 3 12` + `gap 8`；左缘 **28**（行 20 + 包裹 8）；组头 `padding 4 10` + `gap 8`；组体 `gap 2` + `marginTop 2`；展开态 `padding 7 12` + `marginTop 4` / `marginLeft 25` |
| 4 | **对齐** | ★ 工具卡左缘 **28**（与消息正文同列）；组内卡片左缘 = 组体竖线 + 0；状态点 `marginTop: -2` 对齐基线 |
| 5 | **颜色** | 折叠态**透明底** + 悬停 `accent`；状态点 `success-bright` / `destructive` / `warning`；三段文字（次要 ×2 + 三级） |
| 6 | **状态** | ① 悬停（整行 `accent` 底）；② 展开/收起（箭头 `rotate(180deg)` 200ms）；③ 三态（绿圆 / 红方 / 琥珀脉冲）；④ 组展开（左 1px 竖线）；⑤ `omitted` vs `deferred` 文案仍分开 |
| 7 | **动效** | ① 状态点颜色过渡：没有（未设 `transitionProperty`）；② 脉冲 `pulse` 1s ×∞；③ 箭头 `transform` 200ms；④ 展开/收起无高度动画 |

**额外检查**（本轮实际能做的）：
- ⚠️ 「10 次连调用合成一组」：行模型单测早就钉着（`buildRows`），本轮未新增场景；
- ⚠️ 「失败是方点 / 进行中在脉冲」：代码已写，**无头只能验到尺寸与颜色**（`borderRadius` 不进 `viewStyle`）；
- ✅「不点开不渲染全文」：`host-shell-harness` 的 diff 用例钉着折叠态没有正文；
- ⚠️ 深浅两档：无显示后端，**未看**。

---

## 8. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 40+ 种工具专属卡 | 一种通用卡 | C 类（§5 第 1 条） |
| 2 | Side-by-side diff / Monaco | 单栏 unified | 无 Monaco |
| 3 | 终端块（xterm） | 等宽文本 | 无终端控件 |
| 4 | 路径可点 → 打开文件预览 | 只能复制 | 无文件浏览 |
| 5 | 成功色 `#0fcd55` | **同**（`success-bright`） | ✅ 已补 token，不再是差异 |
| 6 | `2xs` = 10px | 同（B1 已建档） | ✅ 不再是差异 |
| 7 | 入参 JSON 与 diff 都给 | 有 diff 就不给入参 | 本端取舍（`08 §8.19`） |
| 8 | `tool-call-timing`（每次调用耗时） | 无 | 协议/引擎没有单次调用耗时（不编数）；规模位现在放行数 |
| 9 | 组内 `border-left: 1px` 竖线 | 同 | ✅ 已对齐 |
| 10 | 单卡**没有**箭头（悬停底就够） | 单卡右侧常驻一枚 12pt 箭头（展开时转 180°） | 本端没有 `cursor: pointer` 之外的「可点」提示，箭头是可发现性；代价是多一个视觉元素 |
| 11 | 展开态按卡片的 `margin: 4px 25px` 内缩 | 同 | ✅ |
| 12 | 折叠行 `max-width: 95%` / `width: fit-content` | `alignSelf: 'flex-start'` + `maxWidth: '95%'` | `fit-content` 在 nsh 里的等价写法（实测不带 `alignSelf` 就被拉满） |
| 13 | 状态点形状：失败是方 | 同 | 但 `viewStyle` 不报 `borderRadius`，**无头验不了**（只能真窗口看） |
| 14 | 终端块：SGR 全支持（256 色 / 真彩 / 背景色 / 反显 / 光标） | 16 个前端色语义名（`ansi-*`）；256 色与真彩按通道**近似**；背景色 / 反显 / 光标不做 | 不做终端（`19 B1`）。代码块底在深浅两档都是 `#282c34`，所以两档用同一组值 —— 语义 token（`danger` / `success`）在浅色档的深底上暗到看不清 |
| 15 | 输出可选中、可查找 | 可选中（`selectable` 在外层 `View` 上）；**颜色不能断言** | span 是 `<Text>` 的子元素，不是可查询视图（探针实测：子 span 的 `testID` 命中 0）—— 颜色只能靠 `shots.test.tsx` 的真机图看，无头只能钉「转义不露头」 |
