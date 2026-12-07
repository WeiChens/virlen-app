# 12 · 思考块与流式上屏

> **批**：B4（内容）· **落点**：`nsh/src/screens/host/messages.tsx` 的 `ReasoningBlock`、`nsh/src/domain/host-messages.ts`
>
> **这一块是 nsh 端做得最接近桌面端的**（`08 §8.33`），形状、字号、竖线呼吸都对上了。
> 所以本篇的重点不是「改造」，而是**把这套做法写成模板**，并补上三处还缺的：
> ① 流式光标；② 思考用时的口径；③ 思考块的「思考中 → 收起」过渡。
>
> ⚠️ 流式上屏的**正确性**（增量怎么拼）已经在 `08 §8.33` 里定死了。本篇只讲**外观**。

---

## 1. 桌面端真值

### 1.1 思考块（`.reasoning-block`）

出处：`message-bubble.scss:129-250`。

```
.reasoning-block {
  margin: 0 0 4px;
  border-radius: 8px;
  padding: 8px 10px;                 /* ← 8 / 10 */
  font-size: var(--font-size-md);    /* 13（容器级，内部再覆盖） */

  .reasoning-header {
    display: flex; align-items: center; gap: 4px;
    margin-bottom: 4px;
    font-weight: 500;
    color: var(--accent-color);      /* 主色 */
    font-size: var(--font-size-sm);  /* 12 */
    cursor: pointer; user-select: none;

    &:hover .collapsed-icon { opacity: 1; }

    .reasoning-icon { width: 14px; height: 14px; fill: var(--accent-color); }
    .reasoning-elapsed {
      margin-left: 2px;
      font-weight: 400;
      font-size: var(--font-size-xs);   /* 11 */
      color: var(--text-tertiary);
    }
    .collapsed-icon {                /* 折叠箭头 */
      width: 14px; height: 14px;
      color: var(--text-secondary);
      transition: transform .2s;
      transform: rotate(-90deg);     /* 收起态 */
      fill: var(--accent-color);
      opacity: 0;                    /* ← 默认不可见！悬停才出现 */
      &.collapsed { opacity: 1; transform: rotate(0deg); }
    }
  }

  .reasoning-text {
    color: var(--text-secondary);
    line-height: 1.5;
    white-space: pre-wrap; word-break: break-word;
    font-size: var(--font-size-sm); /* 12 */
    display: flex; flex-direction: row;

    .line {                          /* 左侧竖线 */
      width: 2px;
      background: var(--text-secondary);
      margin: 6px 8px 6px 0;
      border-radius: 2px;
      opacity: 0.4;
    }
    /* 竖线里嵌的 .reasoning 跑 reasoningAnim（1.5s 无限）：透明度 1→0.4→1 + 主色↔次要色 */

    .markdown-renderer { flex: 1; overflow: hidden;
      p, h1..h6, li { opacity: 0.4; }          /* ← 思考正文整体压到 40% 不透明 */
      .code-block-wrapper { opacity: 0.9; }    /* 代码块例外 */
      .md-li * { opacity: 1; }
    }
    p { margin: 4px 0; &:first-child { margin-top: 0 } &:last-child { margin-bottom: 0 } }
  }
}
```

| 项 | 真值 |
|---|---|
| 内距 | `8px 10px` |
| 圆角 | 8（**无底色**，所以看不见） |
| 下外边距 | 4 |
| 标题行 | 图标 14 + `gap: 4` + 标签 12/500 主色 + 用时 11/400 三级 + 箭头 14 |
| 标题行下距 | 4 |
| 正文 | 12px / 行高 **1.5** / 次要色 / **整体 `opacity: .4`** |
| 正文缩进 | 左竖线 2px + `margin: 6px 8px 6px 0` → 正文左缘 = 竖线右 + 8 |
| 竖线 | `opacity: .4` 静止；思考中跑 `reasoningAnim`（1.5s 无限，透明度 1→0.4→1 **且颜色主色↔次要色**） |
| **折叠箭头** | **默认 `opacity: 0`**，悬停整行才出现；收起态 `rotate(-90deg)`，展开态 `rotate(0)` |
| **正文 40% 不透明** | **这是思考块最重要的视觉特征** —— 它让读者一眼知道「这是旁注，不是答案」 |

### 1.2 什么时候摊开 / 收起

桌面端（`message-bubble.tsx` 的逻辑）：

- **`reasoningContent` 有内容 → 渲染思考块**；
- **正在流式、正文还没到 → 展开**（`expanded` 默认由 `hideToolCallThink` 设置决定）；
- **正文到了 → 收起成一行标题**（点一下再展开）。

### 1.3 流式光标（`.cursor-blink`）

```
.cursor-blink {
  animation: blink 1.2s infinite;      /* 0% → 100% opacity:1；40%–60% opacity:0 */
  color: var(--accent-color);
  font-weight: bold;
  width: 7px; height: 20px;
  display: inline-block;
  background: currentColor;
  border-radius: 5%;
}
```

| 项 | 真值 |
|---|---|
| 尺寸 | **7 × 20** |
| 圆角 | `5%`（约 1px） |
| 颜色 | 主色 |
| 动画 | 1.2s 无限：亮 → 40% 处灭 → 60% 处亮 |
| 位置 | 接在**正在流式的那段文字后面**（`inline-block`） |

---

## 2. NSH 端现状（做对的部分）

`messages.tsx` 的 `ReasoningBlock`（约 130 行）：

```tsx
// 形状：与桌面端 .reasoning-block 同形
<View style={{ paddingHorizontal: 10, paddingVertical: 8, gap: 4 }}>
  <View style={{ flexDirection: 'row', alignItems: 'center', gap: 4 }}
        onPress={props.thinking() ? undefined : props.onToggle}>
    <Icon name="think" size={14} color={color('primary')} />
    <Text class="text-primary" style={{ fontSize: 12, fontWeight: 500 }}>
      {props.thinking() ? copy.hostReasoningLive : copy.hostReasoning}
    </Text>
    {elapsedText() ? <Text class="text-muted-foreground" style={{ fontSize: 11, fontWeight: 400 }}>…</Text> : null}
    {props.thinking() ? null : (
      <View style={{ transform: [{ rotate: props.expanded() ? '0deg' : '-90deg' }] }}>
        <Icon name="expand" size={14} color={color('muted-foreground')} />
      </View>
    )}
  </View>
  <If when={showText()}>
    <View style={{ flexDirection: 'row', gap: 8 }}>
      <View style={{ width: 2, borderRadius: 2, marginVertical: 6,
                     backgroundColor: color(props.thinking() ? 'primary' : 'muted-foreground'),
                     opacity: props.thinking() ? pulse : 0.4 }} />
      <View style={{ flex: 1 }}>
        <TextView markdown={props.text()} options={{ streaming: props.thinking() }}
                  styles={{ root: { fontSize: 12, lineHeight: 18, color: color('muted-foreground') } }} />
      </View>
    </View>
  </If>
</View>
```

| 项 | 桌面端 | NSH 端 | 结论 |
|---|---|---|---|
| 内距 | `8 10` | `8 10` | ✅ |
| 圆角 | 8（不可见） | 0（不可见） | ✅ 等效 |
| 标题图标 | 14 | 14 ✅ | ✅ |
| `gap` | 4 | 4 ✅ | ✅ |
| 标签 | 12 / 500 / 主色 | 12 / 500 / 主色 ✅ | ✅ |
| 用时 | 11 / 400 / 三级色 | 11 / 400 / **二级色** | ⚠️ 差一档（三级色补了就对，[02 §3 第 1 条](02-tokens.md)） |
| 箭头位置 | 紧跟标签（**悬停才显形**） | 紧跟标签（**恒显形**） | ⚠️ 见 §3.2 |
| 正文 | 12 / 1.5 / 次要色 / **40% 不透明** | 12 / 18px / 次要色 / **不透明** | ❌ **差最关键的一条** |
| 竖线 | 2px，`opacity .4`，思考中呼吸（**含变色**） | 2px，`opacity .4`，思考中呼吸（只透明度） | ⚠️ 变色没做（可接受，`05 §8`） |
| 竖线↔正文 | 8 | 8 ✅ | ✅ |
| 竖线 margin | `6 8 6 0` | `marginVertical: 6` ✅ | ✅ |
| 流式光标 | 7×20 闪烁 | **无** | ❌ 见 §4 |
| 折叠箭头默认隐藏 | 是 | 否 | ⚠️ 见 §3.2 |

**结论：只差三处**（正文 40% 不透明、光标、箭头悬停显形）。其余已经对齐。

---

## 3. 三处要补的

### 3.1 思考正文的 40% 不透明（★ 最值得补）

**为什么重要**：思考正文是「旁注」，正文是「答案」。桌面端靠一个 `opacity: .4` 把两者的**视觉权重**拉开。
nsh 端两者都是 100% 不透明、同色、同字号 —— 屏幕上看起来**思考比正文还显眼**（因为它在上面）。

**落地**：

```tsx
// 方案 A：给 TextView 的 root 加 opacity（若 styles.root 支持 opacity）
<TextView
  styles={{ root: { fontSize: 12, lineHeight: 18, color: color('muted-foreground'), opacity: 0.4 } }}
/>

// 方案 B：外层 View 加 opacity
<View style={{ flex: 1, opacity: 0.4 }}>
  <TextView … />
</View>
```

⚠️ **`opacity: 0.4` 会让文字颜色变淡，但同时也会让「选中高亮」变淡** —— 桌面端也是这个行为
（它给 `p / h1..h6 / li` 单独加 opacity，代码块例外保持 0.9）。
→ nsh 端如果只能整块加 opacity，就接受「代码块也变淡」。记进小差异。

⚠️ **`opacity` 在 `styles.root` 里支持吗？** 先查 `TextStyle` 有没有 `opacity`。
不支持就走方案 B（外层 `View`）。

⚠️ **`lineHeight: 18` 改为相对**：桌面端是 `1.5`。nsh 的 `TextStyle.lineHeight` 接受数字（倍数）还是像素？
查一下。写死 18 在字号改成别的档位时就不对了（[03 §1.1 第 2 条](03-typography.md)）。

### 3.2 折叠箭头的悬停显形

桌面端：箭头默认 `opacity: 0`，**悬停整行标题才出现**。
展开态：箭头淡出（因为「展开了」由正文本身表达）。
收起态：箭头以 `rotate(-90deg)` 存在且可见。

nsh 端现在**恒显形**，于是「收起」时箭头一直挂着，占位置也抢注意力。

**落地**（按可行性）：

| 路 | 做法 |
|---|---|
| **A** | 若 nsh 有 hover 事件（`onHoverIn` / `onHoverOut`）→ 一个 `signal` 控制箭头 `opacity` |
| **B** | 箭头那个 `View` 自己挂 `hoverStyle` → 鼠标移到箭头附近才显形（范围小，`opacity: 0` 时几乎点不到 → **不行**） |
| **C** | **恒显形但降低对比**：`color('muted-foreground')` 已是最低，可以再改成「只在收起态显示箭头，展开态不显示」 |

→ **建议 C**：收起态显示箭头（提示「可以点开」），展开态不显示（正文本身说明了它是展开的）。
这一条**与桌面端的 `is-expanded` 语义一致**，只是少了「悬停淡入」这个动效。记进小差异。

### 3.3 思考用时的口径

现状：`reasoningElapsedOf()` 从 `EngineMessage.reasoningElapsedMs` 取，`null` 时**不显示**。

桌面端的 `formatDuration(ms)` 输出形如 `1.2s` / `12s` / `1m05s`。
→ 本端已用 `copied/time.ts` 的 `formatDuration`，**用的是同一份实现**（`08 §8.33`）。✅

⚠️ **一个隐患**：引擎只在 `sync_assistant`（阶段边界）与 `finalize_assistant_message` 给 `reasoningElapsedMs`，
流式期间**没有**。所以思考过程中不显示用时 —— 桌面端也一样（它只在思考结束后显示）。

→ **无需改**。但要在小差异里记一句：「思考中不显示动态计时，与桌面端一致」。

---

## 4. 流式光标（要做）

**这是「正在输出」的最直观信号**，仅次于文字本身在长。

### 4.1 落地难点

nsh 的 `TextView` 渲染的是 Markdown，**没有「在末尾插一个元素」的 API**。
所以做不到「光标贴在正在写的那个字后面」。

三种替代：

| 方案 | 做法 | 观感 |
|---|---|---|
| **A** | 气泡下方（正文之后）单独一行一个闪烁方块 | ⚠️ 光标不在正文末尾，像「另起一行」 |
| **B** | 正文最后一个字符后面用 `Text` 拼一个 `▍` 字符 | ✅ 位置对；但它是**字符**，会参与排版（末尾多一个字符宽） |
| **C** | 不用光标，改用**其他信号**：如思考块竖线的呼吸（已在跑）、或气泡外的脉动 | ✅ 最简单，但表达力弱 |
| **D** | `TextView` 的 `options.streaming` 是否自带光标？**先查文档** | 若自带，直接 ✅ |

→ **先查 D**（`https://nsh.dev/elements/textview.md` 里 `streaming` 的说明）。
不自带的话：**建议 B**，用一个 `▍`（U+258D）字符 + 主色 + 闪烁动画。
⚠️ 但 B 有个坑：`▍` 会在「正文每帧更新」时重新计算宽度，**末尾可能跳一下**。

→ 若 B 抖动明显，退回 **A**（气泡内底部一行 7×20 的方块）。

### 4.2 只在流式时为真

```tsx
<If when={streaming()}>
  <View style={{
    width: 7, height: 20, borderRadius: 1,
    backgroundColor: color('primary'),
    opacity: blink(),                 // AnimatedValue：1 / 0 / 1，1.2s 无限
    marginLeft: 2,
  }} />
</If>
```

⚠️ 挂动画的规矩同 [05 §3.1](05-motion.md)：`createAnimatedValue` 建一次 + `effect` 里判断该不该跑 + `reduceMotion()` 时不动。
**减动效时**：方块**常亮**（不闪），仍能表达「在输出」。

---

## 5. 流式上屏的正确性（已定型，此处只做索引）

已经解决的问题（**不要重新设计**）：

| 问题 | 结论 | 出处 |
|---|---|---|
| 引擎只回增量 | 引擎每 33ms 发 `contentDelta` / `reasoningDelta` | `08 §8.33` |
| 增量怎么拼 | 只有 `applyAssistantPatch` 一个入口（`domain/host-messages.ts`） | 同上 |
| 同帧既有全文又有增量 | **全文优先**（不镜像桌面端的「增量优先」，那样正文会翻倍） | 同上 |
| 富内容（图片块）不吃正文增量 | `applyAssistantPatch` 里判类型 | 同上 |
| 分支用 `<If>` 不用三元 | 否则每帧重插 `TextView`，Markdown 从头解析、选中与滚动位置一起丢 | `nsh/README.md` 纪律 7 |
| `TextView` 的 `options.streaming` | 只重排「正在写的那一块」 | `08 §8.33` |
| `hasText()` 用 `/\S/.test()` 不用 `trim().length` | 后者每帧复制几十 KB 字符串 | 同上 |

→ 本篇**不改这条链路**。若以后要动，先读 `08 §8.33`。

---

## 6. 不做的项与理由

### 第 1 条 · 思考正文的整体 40% 不透明（改为整块）

见 §3.1：桌面端对 `p / h1..h6 / li` 逐个加、代码块例外；nsh 只能整块加。
→ 整块加之后代码块也变淡。**接受**（代码块在思考里很少见）。记小差异。

### 第 2 条 · 竖线的颜色呼吸

桌面端 `reasoningAnim` 同时改透明度与颜色（主色 ↔ 次要色）。nsh 只能动一个数值通道。

→ 现在只动透明度，颜色由 `thinking()` 直接切。**接受**（1.5s 里的颜色渐变看不出来）。记小差异。

### 第 3 条 · 思考块的折叠高度动画

桌面端也是硬切（`expanded` 直接换渲染）。✅ 一致。

### 第 4 条 · 「思考中」的动态计时

桌面端没有（引擎不给流式期间的时间戳）。✅ 一致。

---

## 7. DoD 七问

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | **圆角** | 思考块 8（无底色，不可见）；竖线 2（`borderRadius: 2`）；光标 1 |
| 2 | **字号** | 标签 12/500；用时 11/400；正文 12 / 行高 **1.5**（现在写死 18px，要改成相对） |
| 3 | **间距** | 块内距 `8 10`；标题行 `gap: 4` + 下距 4；竖线↔正文 8；竖线上下内缩 6 |
| 4 | **对齐** | 思考块左缘 = 气泡左缘（都在 28）；竖线与正文的间距；标题行里图标 / 标签 / 用时 / 箭头的水平排列 |
| 5 | **颜色** | 标题主色、用时三级色、正文次要色、竖线（静止 `muted-foreground` + `opacity .4`；思考中主色 + 呼吸） |
| 6 | **状态** | ① 思考中（「正在思考…」+ 竖线呼吸 + 正文摊开）；② 正文到达（标题变「思考过程 + 用时」+ 收起）；③ 收起 / 展开；④ **减动效**（竖线静止，仍可见）；⑤ 流式光标闪烁 |
| 7 | **动效** | ① 竖线呼吸 1.5s 无限；② 箭头 `rotate` 0.2s；③ 光标 1.2s 无限；④ 展开/收起无动画 |

**额外检查**：
- **造一段真思考**（用支持 reasoning 的模型，或直接喂一份含 `reasoningContent` 的替身数据），
  看「正在思考…」→ 正文到达 → 收起的整条链路；
- **思考正文很长**（500 字）：确认内部滚动或整段铺开不会把消息列表顶爆（现在整段铺开）；
- **深色档**：思考正文 40% 不透明的次要色在深底上是否还读得出来（可能太淡）；
- **光标**：末尾在长时是否抖动。

---

## 8. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 思考正文按块加 `opacity: .4`，代码块例外 | 整块加（代码块也淡） | 只能整块加 |
| 2 | 竖线呼吸含**颜色**渐变 | 只透明度 | `keyframes` 单通道 |
| 3 | 折叠箭头悬停淡入（默认 `opacity: 0`） | 收起态恒显示、展开态不显示 | 缺 hover 事件通道，用 `is-expanded` 语义替代 |
| 4 | 用时用三级色 `#767676` | 二级色 `#666` | 缺三级色 token（[02 §3 第 1 条](02-tokens.md)） |
| 5 | 光标是正文末尾的 inline 块 | 待定（A/B/C/D 四方案，见 §4.1） | `TextView` 无法在文内插元素 |
| 6 | `line-height: 1.5`（相对） | `18px`（固定） | 待改成相对（[03 §1.1](03-typography.md)） |
| 7 | 思考中不显示动态计时 | 同 | 引擎不给流式期间的时间戳 |
