# 14 · 工具卡

> **批**：B4（内容）· **落点**：`nsh/src/screens/host/messages.tsx` 的 `ToolCard` / `ToolGroup`、`nsh/src/domain/message-rows.ts` 的视图模型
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

## 2. NSH 端现状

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
| 6 | 工具名 | 11px 次要色 | 待查 | 改 |
| 7 | 短文本 | 10px（`2xs`）次要色 | 待查 | 改 |
| 8 | 规模（行数） | 11px 三级色 | 待查 | 改 |
| 9 | 悬停 | `hover-bg` | `activeStyle` 透明度 | 改 `hoverStyle` |
| 10 | 工具组 | 「N 次工具调用」+ 工具名预览 + 计时 + 箭头 + 左 1px 竖线 | 有 `ToolGroup`（待查形状） | 对齐 |
| 11 | 展开态 | `padding: 7 12`，底 `hover-bg`，圆角 6 | 待查 | 对齐 |
| 12 | diff 块 | Side-by-side / Monaco | 单栏 unified（`domain/tool-diff.ts`，`08 §8.19`） | **保留**（本端取舍，见 §5） |
| 13 | 40 种专属卡 | 有 | **一种通用卡** | C 类，见 §6 |

---

## 3. 落地方案（通用卡）

### 3.1 去掉折叠态的底色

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

### 3.2 状态：图标 → 圆点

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

### 3.3 三段文字的层次

| 段 | 字号 | 颜色 | 内容 |
|---|---|---|---|
| 工具名 | **11**（`xs`） | 次要 | `read_file` |
| 短文本（入参摘要） | **10**（`2xs`） | 次要 | `src/main.rs` |
| 规模 / 计时 | **11**（`xs`） | **三级** | `128 行` / `1.2s` |

⚠️ **`2xs` = 10px 在 nsh 端需要先建这个档位**（[03 §3.1](03-typography.md)）。
没建之前用 11 兜底，记小差异。

### 3.4 工具组

按 §1.2 的规格对齐（组头 `padding: 4 10`、圆角 8、标签 12、工具名预览 10 等宽 + `accent` 底、
计时 11 三级、箭头 12、组体左边 1px 竖线 `gap: 2`）。

⚠️ **等宽字体的片段**（工具名预览）用 `MONO_FONT`（`tokens.ts`）。

### 3.5 diff 块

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

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | **圆角** | 折叠行 6、组头 8、组体左边竖线 1px、展开态 6 |
| 2 | **字号** | 工具名 11；短文本 10（`2xs`）；规模/计时 11（三级色）；组标签 12；工具名预览 10 等宽 |
| 3 | **间距** | 卡片内距 `3 12`；外距左 28；组头 `4 10`；组体 `gap: 2`；展开态 `7 12` + `margin: 4 25` |
| 4 | **对齐** | ★ 工具卡左缘 **28**（与消息正文同列）；组内卡片左缘 = 组体竖线 + 0（`margin-left: 0`）；状态点的垂直中轴 |
| 5 | **颜色** | 折叠态**透明底**；悬停 `accent`；状态点 `success` / `destructive` / `warning`；文字三段（次要 ×2 + 三级） |
| 6 | **状态** | ① 悬停（整行变色）；② 展开/收起（箭头 `rotate(180deg)` 0.2s）；③ 状态三态（成功圆 / 失败方 / 进行中脉冲）；④ 组展开（左 1px 竖线）；⑤ 省略态（`omitted` vs `deferred` 文案不同） |
| 7 | **动效** | ① 状态点颜色过渡 300ms；② 进行中脉冲 1s 无限；③ 箭头旋转 200ms；④ **展开/收起无高度动画**（任意长度内容） |

**额外检查**：
- 造 10 次连续工具调用：确认**合成一组**而不是 10 行；
- 造一次失败调用：确认状态点是**方形红点**而不是圆形；
- 造一次进行中（`deferred`）调用：确认琥珀点**在脉冲**；
- 造一条 `write_file`（`toolArgsFull` 含整段文件内容）：确认**不点开不渲染**全文；
- **深浅两档**：折叠态透明底在深色下是否与消息列表融在一起（应该融为一体）。

---

## 8. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 40+ 种工具专属卡 | 一种通用卡 | C 类（§5 第 1 条） |
| 2 | Side-by-side diff / Monaco | 单栏 unified | 无 Monaco |
| 3 | 终端块（xterm） | 等宽文本 | 无终端控件 |
| 4 | 路径可点 → 打开文件预览 | 只能复制 | 无文件浏览 |
| 5 | 成功色 `#0fcd55`（亮绿） | `#2e7d32`（墨绿） | nsh 的 `success` 取的是桌面端「文字档」；8px 小点上差别明显 |
| 6 | `2xs` = 10px | 暂用 11 | [03](03-typography.md) 待建档位 |
| 7 | 入参 JSON 与 diff 都给 | 有 diff 就不给入参 | 本端取舍（`08 §8.19`） |
| 8 | `tool-call-timing`（每次调用耗时） | 无（协议有没有？） | 待查；若无则记「不做」 |
| 9 | 组内 `border-left: 1px` 竖线 | 待对齐 | §3.4 |
