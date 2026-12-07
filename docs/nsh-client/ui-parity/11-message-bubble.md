# 11 · 消息气泡

> **批**：B4（内容）· **落点**：`nsh/src/screens/host/messages.tsx` 的 `Bubble` 与 `MessageImage`
>
> **状态**：B4 已落地（2026-12）。气泡本体 / 图片 / 悬停动作条 / **超长折叠**都已按桌面端对齐；
> 2026-10 补上最后两件「有数据只是没画」的：**「已中断」小标**（读 core 的 `ui_data.pending` /
> `interrupted`）与 **流式期间不出动作条**；图片补了 `fadeDuration: 300`。
> 剩下没做的：引用条（C 类 + 协议限制，见 §4）。
>
> 气泡是「对话界面」的本体。桌面端的气泡有 **7 个可分辨的部分**：
> 思考块（外置）、气泡本体、图片条、正文、悬停动作条、超长折叠、引用条/文件条。
> nsh 端现在做了 6 个（思考块 ✅、气泡本体 ✅、图片 ✅、正文 ✅、动作条 ✅、折叠 ✅），少了 1 个（引用）。

---

## 1. 桌面端真值

出处：`src/ui/pages/chat/components/message/message-bubble.scss`（500 行）+ `message-bubble.tsx`（702 行）。

### 1.1 用户气泡

```
.message-bubble.user {
  flex-direction: row-reverse;
  margin-right: 18px;                     /* ← 整行右侧再让 18 */
  .message-body { align-items: flex-end; }
  .message-content {
    padding: 8px 12px;                    /* ← 用户是 8/12 */
    width: fit-content; margin-left: auto; /* 靠右 */
    background: var(--btn-bg-primary);    /* = primary-fill */
    color: var(--primary-fg);
    border-radius: 16px 4px 16px 16px;    /* ← 右上角是尖的 */
    word-break: break-word;
    &::selection { background-color: var(--usermsg-selected-bg); }
  }
}
```

| 项 | 真值 |
|---|---|
| 内距 | `8px 12px` |
| 圆角 | `16 4 16 16`（右上尖） |
| 底色 | `primary-fill` |
| 字色 | `primary-fg`（默认白） |
| 右外边距 | 行内 20 + `margin-right: 18` = 距窗口右缘 **38** |
| 最大宽 | `fit-content`，受外层 `max-width: 90%` 约束 |
| 字体 | 14 / 行高 1.6 |
| 选中色 | `--usermsg-selected-bg`（`mix(brand,#000,55%)`，比默认选区深，因为在品牌底上） |

### 1.2 助手气泡

```
.message-bubble.assistant {
  .message-body { max-width: 90%; }
  .message-content {
    padding: 10px 14px;                   /* ← 助手是 10/14 */
    background: var(--assistant-bubble-bg);   /* #f1f1f3e5 / #31324495 */
    color: var(--text-primary);
    border-radius: 4px 16px 16px 16px;    /* ← 左上角是尖的 */
  }
}
```

| 项 | 真值 |
|---|---|
| 内距 | `10px 14px` |
| 圆角 | `4 16 16 16`（左上尖） |
| 底色 | `#f1f1f3e5`（88% 不透明） |
| 字体 | 14 / 1.6（`.message-content { font-size: base; line-height: 1.6 }`） |

### 1.3 用户气泡的超长折叠

```
.message-content.is-collapsed {
  position: relative;
  max-height: 40vh;                       /* 折叠后只留 40vh */
  overflow: hidden;
  &::after {                              /* 底部 100px 与气泡同色的渐隐 */
    position: absolute; left: 0; right: 0; bottom: 0; height: 100px;
    background: linear-gradient(to bottom, transparent, transparent,
                var(--btn-bg-primary), var(--btn-bg-primary));
  }
}
.message-content-more {                   /* 「显示更多 / 收起」 */
  display: flex; align-items: center; gap: 3px;
  width: fit-content; margin: 2px 2px 0 auto;   /* 右对齐贴在气泡下面 */
  padding: 1px 6px; border-radius: 6px;
  font-size: var(--font-size-sm); color: var(--text-secondary);
  .more-icon { width: 12px; height: 12px; transition: transform .15s; }
  &.is-expanded .more-icon { transform: rotate(180deg); }
  &:hover { color: var(--accent-color); background: var(--hover-bg); }
}
```

**触发条件**：自然高度 > **70vh** 才折叠（`COLLAPSE_TRIGGER_RATIO = 0.7`）。
折叠后 `max-height: 40vh`。

> 为什么要折叠：用户粘贴一长段日志 / 代码时，一条消息能占满整屏，把整段对话顶走。

### 1.4 悬停动作条（`.message-actions`）

```
.message-actions {
  display: flex; align-items: center; justify-content: flex-end;
  gap: 6px; margin-top: 4px; margin-right: 4px;

  .action-time, .action-btn, .action-elapsed {
    opacity: 0; transition: opacity .15s;    /* ← 默认隐藏 */
  }
  .action-time     { font-size: var(--font-size-xs); color: var(--text-secondary); }
  .action-elapsed  { font-size: var(--font-size-xs); color: var(--text-tertiary); white-space: nowrap; }
  .action-interrupted {                       /* 「已中断」标记：常显 */
    font-size: var(--font-size-xs); line-height: 16px;
    padding: 0 5px; border-radius: 3px;
    color: var(--warning-text); background: var(--warning-bg);
    margin-right: auto;                       /* ← 推到最左 */
  }
  .action-btn {
    width: 20px; height: 20px; border-radius: 4px;
    color: var(--text-tertiary);
    &:hover { color: var(--text-primary); background: var(--hover-bg); }
    svg { width: 13px; height: 13px; }
  }
  .action-delete:hover { color: #e53e3e; background: rgba(229,62,62,.1); }
}
.message-body:hover .message-actions {
  .action-time, .action-btn, .action-elapsed { opacity: 1; }     /* ← 悬停在「消息体」上才显形 */
}
```

| 元素 | 什么时候显示 | 内容 |
|---|---|---|
| `action-time` | 悬停消息体 | 发送时间（`xs` 次要色） |
| `action-elapsed` | 悬停消息体 | 本轮总耗时（`xs` 三级色） |
| `action-interrupted` | **常显**，且在**最左**（`margin-right: auto`） | 「已中断」琥珀小标签 |
| `action-btn` × N | 悬停消息体 | 复制 / 编辑 / 删除（20×20，图标 13） |

⚠️ **显隐不能挂在 `.message-actions` 自己身上**：父级 `opacity` 会把整棵子树（含常显的耗时与中断标记）一起藏掉。
这是桌面端专门写注释记下的坑。

### 1.5 图片

```
.message-images {
  display: flex; gap: 8px; margin-top: 8px; flex-wrap: wrap;
  justify-content: flex-end;                     /* 用户侧靠右 */
  .message-image {
    background: var(--border-color); min-width: 80px; max-height: 210px;
    border-radius: 8px; object-fit: contain;     /* ← contain，不是 cover */
    border: 1px solid var(--border-color);
  }
}
```

| 项 | 真值 | nsh 端 |
|---|---|---|
| 尺寸 | `min-width: 80`、`max-height: 210`、**等比（`contain`）** | **168×168 正方形，`cover` 裁切** ❌ |
| 圆角 | 8 | `RADIUS` = 10 ⚠️ |
| 间距 | 8 | 6 ⚠️ |
| 描边 | 1px `border-color` | 无 ❌ |
| 对齐 | 用户侧靠右 | 都在同一位置 |

### 1.6 光标（流式时）

```
.cursor-blink {
  animation: blink 1.2s infinite;
  color: var(--accent-color); font-weight: bold;
  width: 7px; height: 20px; display: inline-block;
  background: currentColor; border-radius: 5%;
}
```

一块 **7×20** 的主色小方块，1.2s 闪烁。见 [12 §4](12-reasoning-and-stream.md)。

---

## 2. B4 之前的现状与差距（快照）

> 这一节是**动手前的样子**，留着是为了「改了什么」有对照。当前代码事实见 §2.1。

`messages.tsx` 的 `Bubble`（约 250 行）：

```tsx
<View style={{ flexDirection: 'row', justifyContent: props.mine ? 'flex-end' : 'flex-start' }}>
  <View style={{ maxWidth: BUBBLE_MAX_WIDTH, gap: 6 }}>
    <If when={reasoning()}><ReasoningBlock … /></If>     {/* ✅ 外置，形状已对 */}
    <If when={hasBubble()}>
      <View
        class={props.mine ? 'bg-primary' : 'bg-muted'}
        style={{
          paddingHorizontal: 12, paddingVertical: 8,      // ⚠️ 用户 8/12 ✅、助手应为 10/14 ❌
          gap: 6,
          borderRadius: RADIUS + 4,                        // ⚠️ 14，应 16
          borderTopLeftRadius: props.mine ? RADIUS + 4 : 4,  // ✅ 尖角方向对
          borderTopRightRadius: props.mine ? 4 : RADIUS + 4,
        }}
      >
        <If when={images().length > 0}><…图片条… /></If>
        <If when={hasText()}>
          <TextView markdown={keepSoftBreaks(text())} options={{ streaming: streaming() }} … />
        </If>
      </View>
    </If>
  </View>
</View>
```

| # | 项 | 桌面端 | NSH 端 | 处理 |
|---|---|---|---|---|
| 1 | 气泡大角 | 16 | 14 | 改 16（[04 §5.1](04-spacing-and-depth.md)） |
| 2 | 尖角 | 4 | 4 ✅ | ✅ |
| 3 | 用户内距 | `8 12` | `8 12` ✅ | ✅ |
| 4 | 助手内距 | `10 14` | `8 12` | **改 10/14** |
| 5 | 用户底 | `primary-fill` | `primary` | [02 §3 第 7 条](02-tokens.md) |
| 6 | 助手底 | `#f1f1f3e5` | `muted`（不透明） | 见 [02 §3 第 6 条](02-tokens.md) |
| 7 | 右外边距（用户） | 18 | 0 | 加 18 |
| 8 | 最大宽 | `90%` | 660 | 见 [10 §9](10-message-list.md) |
| 9 | 图片 | `contain`、高 ≤ 210、最小宽 80、圆角 8、1px 描边 | 168×168 `cover`、圆角 10、无描边 | 改 |
| 10 | 悬停动作条 | 有（时间 / 耗时 / 复制 / 编辑 / 删除 / 中断标） | **无**（只有右键菜单） | 见 §3.2 |
| 11 | 超长折叠 | > 70vh 折叠到 40vh + 渐隐 + 「显示更多」 | **无** | 见 §3.3（✅ 已落地） |
| 12 | 流式光标 | 7×20 闪烁 | **无** | [12 §4](12-reasoning-and-stream.md) |
| 13 | 引用条 / 文件条 / 技能条 | 有 | **无**（本端不发送引用与文件） | 见 §5 第 2 条 |
| 14 | `message-body` 上悬停触发 | 有 | 不适用 | 见 §3.2 |

---

### 2.1 逐项落地结果（B4，2026-12）

| # | 项 | 结果（代码事实） |
|---|---|---|
| 1 | 气泡大角 | `BUBBLE_RADIUS = 16` ✅ |
| 2 | 尖角 | `borderTopLeft/RightRadius = 4`（朝说话人那只角）✅ |
| 3 | 用户内距 | `paddingHorizontal: 12 / paddingVertical: 8` ✅ |
| 4 | 助手内距 | `14 / 10` ✅（`props.mine` 两档） |
| 5 | 用户底 | `bg-primary-fill` ✅ |
| 6 | 助手底 | `bg-assistant-bubble`（`#f1f1f3e5`，带 alpha）✅ |
| 7 | 用户右外边距 | 气泡列 `marginRight: 18` ✅（右缘 = 20 + 18 = **38**） |
| 8 | 最大宽 | `BUBBLE_MAX_WIDTH = '90%'` ✅ |
| 9 | 图片 | **全落地**：`objectFit: 'contain'` / `maxHeight: 210` / `minWidth: 80` / `maxWidth: '100%'` / 圆角 `RADIUS_MD`(8) / 1px `border` 描边；图片条 `gap: 8` + `marginTop: 8` + 用户侧 `justifyContent: 'flex-end'` —— 不再固定 168×168 正方形（**不写宽高**：`<Image>` 不被拉满时按原图尺寸排，见 §3.4）；加载完成淡入 `fadeDuration: 300`（桌面端 `md-image-appear`） |
| 10 | 悬停动作条 | **已落地**：时间（`xs` 次要）+ 复制（20×20 / 字形 13）+ 用户消息多一颗「编辑后重发」；显隐走 `class="opacity-0 group-hover:opacity-100"` + `transitionProperty: opacity` / 150ms，**不建 signal**（行内不建 signal 是 `List` 纪律）。2026-10 两处补齐：① 外层那一行**不再挂 opacity**，时间 / 按钮才在内层（否则「已中断」一起被藏）；② **流式期间整条不渲染**（桌面端 `showActions = !streamingUi`），「已中断」琥珀小标（`bg-warning-soft` / `text-warning-strong` / 11pt / 行高 16 / 内距 `0 5` / 圆角 3）**常显且在最左**（`marginRight: 'auto'`） |
| 11 | 超长折叠 | **已落地**：页面层高度测量表（`heights` signal，取 `max(旧值, 新值)`）+ 气泡 `maxHeight`/`overflow: hidden` + 100px 同色渐隐 + 「显示更多 / 收起」（见 §3.3） |
| 12 | 流式光标 | 已落地（`streamingCaret` + `StreamingCaret`，见 [12 §4](12-reasoning-and-stream.md)） |
| 13 | 引用 / 文件 / 技能 chip | 不做（C 类 / 协议不支持），见 §4 |
| 14 | 「悬停消息体才显形」 | `group` 挂在气泡那一层（思考块与气泡都算「这一条」）：鼠标移上去 → 动作条显形（harness 用例钉着） |

顺带三件：

- 动作条的**显隐不挂在自己身上**：`group` 在父层、`group-hover:` 在动作条上——否则会连它自己的常显内容一起藏（桌面端专门写注释记过这个坑）；
- 动作条**占位置**（`marginTop: 4` + 20 高）：与桌面端一样，不搞「显形时才长高」，否则悬停时整条消息会跳一下；
- 「已中断」已对齐（2026-10）：判据是 `domain/host-messages.ts` 的 `isInterrupted()`（`ui_data.pending` **或** `interrupted`，两个标记同义），
  并用 `isStreamingUi()` 把这类行从「还在写」里摘出去 —— 库里那行可能还带着 `streaming: true`（引擎的未定稿占位就是这么落的），
  不摘就是「重开一条崩掉的会话，光标一直闪、动作条永远不出来」。

---

## 3. 落地方案

### 3.1 气泡本体：内距分角色（✅ 已落地）

```tsx
/** 气泡内距（桌面端用户 8/12、助手 10/14 —— 两个不一样，不是笔误）。 */
const BUBBLE_PADDING = {
  user: { horizontal: 12, vertical: 8 },
  assistant: { horizontal: 14, vertical: 10 },
}

const pad = (): { horizontal: number; vertical: number } =>
  props.mine ? BUBBLE_PADDING.user : BUBBLE_PADDING.assistant
```

⚠️ **不要写成 `const pad = BUBBLE_PADDING[props.mine ? 'user' : 'assistant']`** ——
组件体只跑一次，会冻住（[01 §3.1](01-method.md)）。

### 3.2 悬停动作条（✅ 已落地 —— 选的是「B 的 class 版」）

**这是本篇最值得做的一项**：桌面端每条消息在悬停时露出「时间 / 耗时 / 复制 / 编辑 / 删除」，
是「这条消息还能做点什么」的唯一可见入口。nsh 端只有右键菜单 —— **右键是不可发现的**。

**难点：需要「悬停消息体 → 显示子元素」**，而 nsh 的 `hoverStyle` 只作用于元素自己。

三条路：

| 路 | 做法 | 可行性 |
|---|---|---|
| **A** | 动作条整个 `View` 挂 `hoverStyle`（鼠标悬在**动作条那一行**才显形） | ✅ 简单，但要求鼠标移到底部空白处才出现 —— 体验差 |
| **B** | 外层 `View` 有 `onHoverIn` / `onHoverOut`（若 nsh 支持）→ 驱动一个 `signal` 控制动作条 `opacity` | ✅ 最好；**先查 `types.d.ts` 有没有 hover 事件** |
| **C** | 动作条**常显**（不做悬停隐藏），放在气泡下方 | ⚠️ 每条消息多一行，列表变长。但**可发现性最好**，且不依赖 hover 事件 |

→ **建议先查 B**。查不到就选 **C 的变体**：动作条常显、但只显示「时间 + 复制」，把「编辑 / 删除」留在右键菜单里。
> 理由：一条消息一行 20px 的辅助信息，在 `16` 的行内距下不会显得挤（气泡下方本来就有空白）。

**落地结果（B4）**：两条路都没用 —— 用了**第三条**：`class="group"` + 子元素 `group-hover:opacity-100`。
悬停态由框架在原生的状态样式层应用（**不跑 JS、也不建 signal**），所以「行内不建 signal」与「悬停才显形」两个约束同时成立。
`app.hover()` 在无头里能驱动它，`app.viewStyle()` 能读到 `opacity` 从 0 变成 1 ——
`src/dev/ui-probe` 与 `host-shell-harness` 各钉了一条。

⚠️ **动作条里的「已中断」标记要常显**（桌面端如此）。2026-10 的做法：外层那一行不挂 `opacity`，
「时间 + 按钮」单独一层挂 `opacity-0 group-hover:opacity-100`，小标在外层（`marginRight: 'auto'` 顶到最左）——
「选 C 之后自然满足」不成立：显隐挂在外层时整棵子树一起被藏。另：**流式期间整条不渲染**（桌面端 `showActions = !streamingUi`），
「已中断」的行反而一定会出现（`isStreamingUi()` 已把它从「还在写」里摘出去）。

### 3.3 超长折叠（✅ 已落地）

**真值**（桌面端 `message-bubble.tsx` 的 `COLLAPSE_TRIGGER_RATIO` + `.is-collapsed` + `.message-content-more`）：

| 项 | 桌面端 | NSH 端（代码事实） |
|---|---|---|
| 触发 | 自然高度 > `0.7 × innerHeight`，**只对用户消息** | 同（`COLLAPSE_TRIGGER_RATIO`，比的是 `windowSize().height`） |
| 折叠后 | `max-height: 40vh` + `overflow: hidden` | `COLLAPSE_KEEP_RATIO = 0.4` → `maxHeight` + `overflow: 'hidden'` |
| 底部渐隐 | `::after` 100px，`linear-gradient(transparent, transparent, var(--btn-bg-primary)…)` | 绝对定位 `height: 100` 的 `View` + `backgroundImage`（同色，取自 `color('primary-fill')`） |
| 开关 | `.message-content-more`：`margin: 2px 2px 0 auto` / `padding: 1px 6px` / 圆角 6 / 12pt / 箭头 12（展开转 180°） | 同；`alignSelf: 'flex-end'` 替掉 `margin-left: auto`（本端列容器会拉伸子项） |
| 文案 | 显示更多 / 收起 | `copy.hostShowMore` / `copy.collapse` |

**四个前提的答案**（B4 摸排 → 本轮定稿）：

| 疑问 | 结论 |
|---|---|
| `TextView` 能报内容高吗？ | ❌ 不能（`onContentSizeChange` 是 `RichEditor` 的）。只能给**包着正文的 `View`** 挂 `onLayout`，取 `event.bounds.size.height` |
| 量到的值存哪？ | **页面层**：`HostMessages` 的 `heights` signal（`Map<消息 id, 高度>`）；行里不建 signal，`onMeasure` 往上报告 |
| 折叠态会不会把自己量小、来回抖？ | 会 —— 所以取 **`max(旧值, 新值)`**：自然高度先量到一次，此后再也降不下去，判据单调收敛 |
| 渐变能表达吗？ | ✅ `backgroundImage: 'linear-gradient(...)'`，配 `overflow: 'hidden'` + `position: 'relative'`（做遮罩的包含块） |
| `style` 里的表达式会重算吗？ | ✅ `src/dev/ui-probe` 新增探针（`height: flip() ? 40 : 10`，按一下 `layout` 从 10 变 40）—— 折叠的 `maxHeight` / `overflow` 全押在它上面 |

⚠️ **三条边界**（取舍，不是 bug）：

1. **只折用户气泡**（桌面端同）：助手的长回答就是答案，折它等于藏结论；
2. **窗宽变了判据会滞后**：表里存的是历史最大值，窗口拉宽后正文变矮但仍算超长 —— 要更准就得按宽度分桶，收益不值；
3. **展开 / 收起不补偿滚动锚点**（桌面端有 `useRowToggleHold`）：本端交给 `List` 的 `maintainVisibleContentPosition`，
   用例也不点第二次（展开后那颗按钮已滚到 4000pt 之外，点了也是在测滚动而不是折叠）。

**用例钉住的**（`src/dev/host-shell-harness.test.tsx`「超长用户消息」）：折叠高度 ≤ 321（= 0.4×800 + 1）、
渐隐高 100、点「显示更多」后气泡高 > 1000 且渐隐收掉、按钮文案变成「收起」。

### 3.4 图片（✅ 已落地 —— 不用拿原图比例）

**最终形态**（代码事实）：

```tsx
// 图片条那层：`alignItems: 'flex-start'` 是不被拉满的关键
<View style={{ flexDirection: 'row', flexWrap: 'wrap', alignItems: 'flex-start',
               justifyContent: props.mine ? 'flex-end' : 'flex-start', gap: 8, marginTop: 8 }}>
  <Image
    src={url}
    style={{ minWidth: 80, maxHeight: 210, maxWidth: '100%', borderRadius: RADIUS_MD,
             borderWidth: 1, borderColor: color('border'), objectFit: 'contain' }}
  />
</View>
```

⚠️ 两个坑：

1. **列容器里的 `Image` 会被拉满宽**（默认 `align-items: stretch`）——必须 `alignSelf: 'flex-start'`
   或父层 `alignItems: 'flex-start'`，否则「等比自适应」就变成「满宽方块」；
2. `viewStyle` **不报告 `borderRadius`**，所以「圆角 8」只能靠真窗口看（用例只能钉尺寸与底色）。
⚠️ **这里有个真问题**：桌面端靠浏览器「图片按原比例 + max-height 210 + min-width 80」自适应，
nsh 的 `Image` 若必须给显式宽高，就**拿不到原图比例**（`nsh/DESIGN.md` §7 偏差 9 已经记过这条）。

**落地结果（B4，无头探针实测）**：不需要拿原图比例 —— `<Image>` 在**不被拉满**的容器里就按原图尺寸排：

| 写法 | 实测盒子（16×16 的图） | 结论 |
|---|---|---|
| 列容器里只给 `maxHeight: 210` + `maxWidth: '100%'` | 390×390（被拉满容器宽） | ❌ 坑：默认 `align-items: stretch` 会把它拉满 |
| 同上 + `alignSelf: 'flex-start'` | 16×16 | ✅ **就是桌面端那条规则**：按原图尺寸、高不过 210 |
| 给高 210 + `aspectRatio: '1/1'` | 210×210 | ✅ 拿到比例时的备选（本轮用不上） |

所以气泡里的图**不写宽高**，图片条那层给 `alignItems: 'flex-start'` + `gap: 8` + 用户侧 `flex-end`，
四条实测都在 `src/dev/ui-probe` 里（其中「被拉满」那条是故意钉住的坑）。
> 像素→点的换算（`pixelRatio()`）本轮不需要：没写死尺寸就不存在换错的风险。

---

## 4. 引用 / 文件 / 技能条

桌面端气泡上方可以挂三类「chip 条」：

| 类型 | 组件 | 外观 |
|---|---|---|
| 引用（`quotes`） | `QuoteChip` | 左侧 3px 主色竖条 + 引文摘要，圆角 6，悬停主色描边 |
| 文件（`files`） | `FileChip` | 图标 + 文件名 + 大小，圆角 8，悬停 `hover-bg` |
| 技能（`skills`） | `SkillChip` | 卡片形态（header + 描述），圆角 8 |

**NSH 端都没有**，因为：

- **引用**：需要「发送时带 `quotes`」+ 协议支持 → `nsh/DESIGN.md` 的「不实现清单」已列；
- **文件引用**：协议有 `files` 字段，但本端只做了**图片附件**（`08 §8.21`），文本文件引用没做；
- **技能**：`HostEngine` 没有技能能力（C 类）。

→ 见 [19](19-unreachable.md) 与 [20](20-roadmap.md)。**本篇不做**。

---

## 5. 不做的项与理由

### 第 1 条 · ~~用户气泡的超长折叠~~

✅ 已落地（2026-12），见 §3.3。方案就是当时写下的那一条：**页面级测量表 + 取最大值**（行里不建 signal）。

### 第 2 条 · 引用 / 文件 / 技能 chip 条

见 §4。C 类（引用、技能）或未做（文件引用）。

### 第 3 条 · 气泡内的右键菜单分目标（正文 / 图片 / 摘要各一套）

桌面端同一个气泡里，右键正文、右键图片、右键摘要有**三套不同的菜单**
（`textMenuItems` / `imageMenuItems` / `fileMenuItems`）。

nsh 端只有一套（`TextView` 自己的 + 「复制这条消息」/「编辑后重发」）。

→ 保留现状（够用）。记小差异。

### 第 4 条 · ~~摘要卡的「转移到新对话」~~

✅ **已落地（B8）**：桌面端摘要消息的右键菜单有一项「转移到新对话」（以当前会话为模板新建并切过去）。

nsh 端一开始没有，因为先要回答「有没有那个能力」：`HostEngine` 里**没有任何写消息的方法**
（能碰消息的只有 `send` = 真跑一轮与 `compress` = 产出摘要），所以它先加了原生方法
`transfer_summary`（模板字段 / 新 id / 落库全在 Rust，见 [08 §8.22 第四段](../08-host-spike.md)），
然后才是界面：摘要卡右键 → 「复制 / 转移到新对话」（左键仍是展开），选完切过去并给一条 Toast。

判据在 `host.rs::transfer_summary`：换 id / 换时间 / 置顶与归档不搬、Provider·模型·目录·提示词全沿、
只认 `role:'summary'` 且找不到就报错（不退化成「随便搬一条」）。

---

## 6. DoD 七问

| # | 问题 | 代码事实 |
|---|---|---|
| 1 | **圆角** | 用户 `16/4/16/16`、助手 `4/16/16/16`（`BUBBLE_RADIUS` / `4`）；图片 `RADIUS_MD`=8；折叠开关 `RADIUS_SM`=6 |
| 2 | **字号** | 正文 `font('base')`=14 / 行高 `lineHeightOf(14, LINE.body)`=22（= 1.6）；动作条时间 `xs`=11；三个按钮无字 |
| 3 | **间距** | 气泡列**没有 `gap`**（桌面端 `.message-body` 也是纯列排，间距由孩子自己给）：思考块下 4 / 折叠开关上 2 / 动作条上 4；用户内距 `8 12`、助手 `10 14`；图片条 `gap: 8` + `marginTop: 8` + `1px` 描边；动作条 `marginTop: 4` + `marginRight: 4` + `gap: 6`；折叠开关 `marginTop: 2` + `marginRight: 2` + `padding 1 6` + `gap: 3`；用户右外边距 18 |
| 4 | **对齐** | 助手左缘 **28**（行 20 + 气泡列 8）、用户右缘 **38**（20 + 18）、动作条 `justifyContent: flex-end` 对齐气泡右缘 |
| 5 | **颜色** | 用户底 `primary-fill` + `primary-foreground`；助手底 `assistant-bubble`（带 alpha）；动作条时间 `muted-foreground`、按钮悬停底 `accent` |
| 6 | **状态** | ① 悬停 → 动作条里「时间 + 按钮」那层 `opacity 0 → 1`（外层不透明，否则小标一起被藏）；② **流式期间整条动作条不渲染**；③ 流式光标（见 12 篇）——被中断的行**不**出光标（`isStreamingUi`）；④ 「已中断」琥珀小标常显在最左（`ui_data.pending` / `interrupted`，见 §2.1）；⑤ 图片未拉到 → 80×80 `bg-muted` 占位 + 「图片不可用」；⑥ 超长折叠：> 0.7 窗高 → 0.4 窗高 + 渐隐（见 §3.3） |
| 7 | **动效** | ① 动作条 `transitionProperty: 'opacity'` / `DURATION.base`(150)；② 光标 1.2s 闪烁；③ 折叠开关的箭头 `transform rotate 180°` + `DURATION.base` |

**额外检查**（本轮实际能做的）：
- ✅「3 张图换行不超出气泡」：图片条 `flexWrap` + `maxWidth: '100%'`，harness 里那张图能拉到真盒子；
- ✅ 「动作条默认不显、悬停显形」：`host-shell-harness` 两条断言（内层 `opacity 0 → 1`）；
- ✅ 「已中断」常显且在最左 / 不在悬停层里 / 不出流式光标：`host-shell-harness` 一条用例（`badge.x < hover.x`、
  `hover.opacity === 0`、`count('id:host-streaming-caret') === 0`），判据本身在 `src/domain/host-messages.test.ts`；
- ✅ 「粘 200 行日志的折叠」：`host-shell-harness` 一条用例（折叠 ≤ 0.4 窗高 + 渐隐 100 + 展开后 > 1000）；
- ⚠️ 「深浅两档各拍一次」：开发沙箱无显示后端，**未拍**（颜色用的是 token 名，不是十六进制）。

---

## 7. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 动作条含「耗时」与「删除」（+ 用户消息的「保存到快捷输入」） | 只有「时间 + 复制」，用户消息多一颗「编辑后重发」 | 「删除单条」是引擎能力缺失；「本轮耗时」是引擎没有这个字段（桌面端是前端算完写进 `ui_data.agentElapsedMs`，本端没有「写单条消息」的 repo 接口）；快捷输入的面板在设置里 |
| 2 | 动作条图标悬停时**字形**也变主文字色 | 悬停只变底（`accent`），字形一直是 `muted-foreground` | `IconButton` 的字形颜色是**属性**（`color()` 返回值），不是 class，没有「悬停换色」的通道 |
| 3 | 「已中断」琥珀小标常显 | **已对齐**（2026-10）：琥珀小标在最左、常显；被中断的行不再当流式 | — |
| 4 | 超长折叠（>70vh → 40vh + 渐变） | 同（`>` 0.7 窗高 → `0.4` 窗高 + 100px 渐隐） | 判据存的是历史最大高度：窗宽拉大后可能仍折叠（§3.3 边界 2） |
| 5 | 引用 / 文件 / 技能 chip 条 | 无 | C 类或协议不支持（§4） |
| 6 | 右键分目标三套菜单 | 一套（`TextView` 自带 + 复制 / 编辑） | 够用 |
| 7 | `::selection` 用户气泡内用 `--usermsg-selected-bg` | 框架默认 | 无选区色 API（[02 §4 第 3 条](02-tokens.md)） |
| 8 | 摘要卡「转移到新对话」 | **已对齐**（右键菜单；`HostEngine.transferSummary`） | — |
| 9 | 图片加载后淡入（`md-image-appear` 0.3s） | `fadeDuration: 300`（给在 `<Image>` 上，宿主不支持时退成立即显示） | 无头里拍不到，只能真窗口看 |
| 10 | 图片圆角 8 可见 | 圆角 8 写在 style 里，但 `viewStyle` 不报 `borderRadius` | 用例只能钉尺寸/底色，圆角只能真窗口看（§3.4） |
| 11 | 展开 / 收起后把气泡顶部拉回视野（`useRowToggleHold`） | 不补偿（交给 `List` 的贴底跟随） | 要另做「量位置 → 页面层 `scrollToIndex`」，与折叠本身无关（§3.3 边界 3） |
