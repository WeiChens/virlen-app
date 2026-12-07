# 11 · 消息气泡

> **批**：B4（内容）· **落点**：`nsh/src/screens/host/messages.tsx` 的 `Bubble` 与 `MessageImage`
>
> 气泡是「对话界面」的本体。桌面端的气泡有 **7 个可分辨的部分**：
> 思考块（外置）、气泡本体、图片条、正文、悬停动作条、超长折叠、引用条/文件条。
> nsh 端做了 4 个（思考块 ✅、气泡本体、图片、正文），少了 3 个（动作条、折叠、引用）。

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

## 2. NSH 端现状与差距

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
          <TextView markdown={text()} options={{ streaming: streaming() }} … />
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
| 11 | 超长折叠 | > 70vh 折叠到 40vh + 渐隐 + 「显示更多」 | **无** | 见 §3.3 |
| 12 | 流式光标 | 7×20 闪烁 | **无** | [12 §4](12-reasoning-and-stream.md) |
| 13 | 引用条 / 文件条 / 技能条 | 有 | **无**（本端不发送引用与文件） | 见 §5 第 2 条 |
| 14 | `message-body` 上悬停触发 | 有 | 不适用 | 见 §3.2 |

---

## 3. 落地方案

### 3.1 气泡本体：内距分角色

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

### 3.2 悬停动作条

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
理由：一条消息一行 20px 的辅助信息，在 `16` 的行内距下不会显得挤（气泡下方本来就有空白）。

⚠️ **动作条里的「已中断」标记要常显**（桌面端如此）。选 C 之后这一点自然满足。

### 3.3 超长折叠

需要三件：

1. **量自然高度**：`TextView` 有没有 `onLayout` / `onContentSizeChange`？
   `TextField` 有 `onContentHeight`，`TextView` 待查。
2. **折叠态**：`maxHeight: 40vh` + `overflow: hidden`。`40vh` 怎么表达？
   nsh 的 `DimensionValue` 支持百分比（`'40%'` 相对父容器）。**但消息列的高度不是视口高** ——
   要用 `windowSize()` 算 `0.4 * height`。
3. **底部渐隐**：桌面端用 `linear-gradient` 遮罩。nsh 有没有渐变？
   查 `types.d.ts` 有没有 `linearGradient` / `backgroundImage` 一类。
   **没有就降级**：底部叠一块半透明的主色 `View`（`backgroundColor` 带 alpha，`height: 60`）。
   因为用户气泡是纯色底，纯色遮罩**在纯色底上是完全等效的**（桌面端的渐变从 transparent 到纯色，
   中间段本来就是「往纯色过渡」，纯色叠层会让上半部分偏暗一档）。

→ **先查渐变能力**。有渐变的写法：一个 `height: 100` 的 `View` 绝对定位在气泡底部，
`background` 用渐变从透明到 `primary-fill`。

> ⚠️ 折叠是**低频但高价值**的功能（用户粘长日志时）。优先级：中。放在动作条之后。

### 3.4 图片

```tsx
// 目标形态
<View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 8, marginTop: 8,
               justifyContent: props.mine ? 'flex-end' : 'flex-start' }}>
  <Each of={images()} key={(ref) => ref()}>
    {(ref) => (
      <Image
        src={props.imageUrl(ref()) ?? ''}
        style={{
          minWidth: 80,
          maxHeight: 210,
          borderRadius: RADIUS_MD,          // 8
          borderWidth: 1,
          borderColor: color('border'),
          objectFit: 'contain',             // ← 不是 cover
          // 宽度怎么办：nsh 的 Image 不给宽高时按原图尺寸？
          //   → 先查 Image 的默认行为；若必须给尺寸，就只好保留正方形缩略
        }}
      />
    )}
  </Each>
</View>
```

⚠️ **这里有个真问题**：桌面端靠浏览器「图片按原比例 + max-height 210 + min-width 80」自适应，
nsh 的 `Image` 若必须给显式宽高，就**拿不到原图比例**（`nsh/DESIGN.md` §7 偏差 9 已经记过这条）。

**先查 `Image` 的 props**（`types.d.ts`）：

- 有 `resizeMode` / `autoSize` 一类 → 照桌面端做；
- 没有 → **保留 168×168 正方形缩略**，把 `objectFit` 从 `cover` 改成 `contain`（不裁切，留白比裁掉好），
  记进小差异。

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

### 第 1 条 · 用户气泡的超长折叠（暂时）

见 §3.3：**卡在「渐变能否表达」与「TextView 能否量高」两个未知上**。
如果都可行，做；否则记进 [20](20-roadmap.md)。**不是 C 类，是「本轮未做」**。

### 第 2 条 · 引用 / 文件 / 技能 chip 条

见 §4。C 类（引用、技能）或未做（文件引用）。

### 第 3 条 · 气泡内的右键菜单分目标（正文 / 图片 / 摘要各一套）

桌面端同一个气泡里，右键正文、右键图片、右键摘要有**三套不同的菜单**
（`textMenuItems` / `imageMenuItems` / `fileMenuItems`）。

nsh 端只有一套（`TextView` 自己的 + 「复制这条消息」/「编辑后重发」）。

→ 保留现状（够用）。记小差异。

### 第 4 条 · 摘要卡的「转移到新对话」

桌面端摘要消息的右键菜单有一项「转移到新对话」（以当前会话为模板新建并切过去）。
nsh 端没有。→ 记进 [20](20-roadmap.md)（有对应能力吗？需要先查 `HostEngine`）。

---

## 6. DoD 七问

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | **圆角** | 用户 `16/4/16/16`、助手 `4/16/16/16`、图片 8、折叠开关 6 |
| 2 | **字号** | 正文 14 / 行高 1.6；动作条时间 11（`xs`）、耗时 11（三级色）；折叠开关 12 |
| 3 | **间距** | 用户内距 `8 12`、助手 `10 14`；图片 `gap: 8` + `marginTop: 8`；动作条 `marginTop: 4` + `marginRight: 4` + `gap: 6`；用户右外边距 18 |
| 4 | **对齐** | ★ 三种角色的左缘/右缘：助手左缘 28、用户右缘 38（窗口右边 - 20 - 18）、动作条右对齐到气泡右缘 |
| 5 | **颜色** | 用户底 `primary-fill` + 白字；助手底 `#f1f1f3e5` / `#31324495`；动作条图标三级色、悬停主文字色；删除悬停 `#e53e3e` |
| 6 | **状态** | ① 悬停（动作条显形）；② 「已中断」常显；③ 折叠 ↔ 展开；④ 流式光标；⑤ 图片未加载占位 |
| 7 | **动效** | ① 动作条淡入 150ms；② 折叠开关箭头 `rotate(180deg)` 150ms；③ 光标 1.2s 闪烁；④ 图片加载完淡入（`md-image-appear` 0.3s） |

**额外检查**：
- 造一条「用户粘了 200 行日志」的消息，确认折叠生效且「显示更多」可点；
- 造一条「3 张图」的用户消息，确认图片条换行、不超出气泡；
- 助手消息里放一个超长 URL，确认不撑破气泡（`word-break`）；
- **深浅两档各拍一次**：用户气泡底在深色下是否偏亮（`primary` vs `primary-fill`）。

---

## 7. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 助手气泡底 88% 不透明 | 不透明 `muted` | [02 §3 第 6 条](02-tokens.md)，影响极小 |
| 2 | `max-width: 90%` | 660 定值 | [10 §9](10-message-list.md) |
| 3 | 图片等比 `contain`、高 ≤ 210 | 168×168 正方形 | `Image` 可能拿不到原图比例（§3.4） |
| 4 | 悬停才显形的动作条 | 常显（若走 C 方案）或悬停显形（若 B 可行） | 见 §3.2 |
| 5 | 超长折叠 + 渐变遮罩 | 待定（依赖渐变与量高能力） | 见 §3.3 |
| 6 | 引用 / 文件 / 技能 chip 条 | 无 | C 类或未做 |
| 7 | 右键分目标三套菜单 | 一套 | 够用 |
| 8 | `::selection` 用户气泡内用 `--usermsg-selected-bg` | 框架默认 | 无选区色 API（[02 §4 第 3 条](02-tokens.md)） |
| 9 | 摘要卡「转移到新对话」 | 无 | 见 §5 第 4 条 |
