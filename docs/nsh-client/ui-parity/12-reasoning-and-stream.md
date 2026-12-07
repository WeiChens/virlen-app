# 12 · 思考块与流式上屏

> **批**：B4（内容）· **落点**：`nsh/src/screens/host/messages.tsx` 的 `ReasoningBlock`、`nsh/src/domain/host-messages.ts`
>
> **状态**：B4 已落地（2026-12）。原本差的三处（正文 40% 不透明 / 流式光标 / 箭头悬停显形）都已补上；
> 另顺带修正了两处口径（行高改成相对、用时换成三级色）。
> **2026-10 复查**：箭头"悬停才显"的**方向反了**（桌面端 `.collapsed` 类是「文本展开」时加的，
> 所以展开态才是常显）—— 已改；同时补掉气泡列多出的 `gap: 6`、补齐 `.reasoning-elapsed` 的 2pt，
> 并在真窗口拍了三张图把三处「无头看不出来」的项验完（见 §7 额外检查）。
>
> **2026-10 补记**：思考正文里的**单个换行**现在也真的换行（原来框架并成空格，两条思考黏成一行）——
> 与正文同一个修法（`domain/soft-break.ts`），见 [13 §9 第 12 条](13-markdown-and-code.md)。
>
> **这一块是 nsh 端做得最接近桌面端的**（`08 §8.33`），形状、字号、竖线呼吸都对上了。
> 所以本篇的重点不是「改造」，而是**把这套做法写成模板**（B4 当时还差三处：流式光标 / 思考用时的口径 /
> 「思考中 → 收起」的过渡，现均已落地）。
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
      transition: transform .2s;     /* 只有 transform：opacity 是瞬时的 */
      transform: rotate(-90deg);     /* 没带 .collapsed = 文本收起着 → 指向右（▸） */
      fill: var(--accent-color);
      opacity: 0;                    /* 收起态：默认不可见，悬停标题行才出现 */
      &.collapsed { opacity: 1; transform: rotate(0deg); }   /* 文本展开 → ▾ 常显 */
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
| **折叠箭头** | **`.collapsed` 是「文本展开」时加上的**（`showReasoning ? 'collapsed' : ''`）：展开态 `opacity: 1` + `rotate(0)`（▾ 常显）；文本收起时 `opacity: 0` + `rotate(-90)`（▸，悬停标题行才出现）；`opacity` **无**过渡，只有 `transform` 200ms |
| **正文 40% 不透明** | **这是思考块最重要的视觉特征** —— 它让读者一眼知道「这是旁注，不是答案」 |

### 1.2 什么时候摊开 / 收起

桌面端（`message-bubble.tsx` 的逻辑）：

- **`reasoningContent` 有内容 → 渲染思考块**；
- **正在流式、正文还没到 → 展开**（那一句 `isReasoningTime`：竖线闪动 + 光标）；
- **正文到了 → 收起成一行标题**（点一下再展开）。

⚠️ 两个容易读错的地方：

1. **标题行整行被 `{showContent && …}` 包着** —— 没有正文时连图标与文字都不渲染，
   所以那句 `showContent ? t('思考过程') : t('思考中...')` 里的**「思考中...」实际走不到**。
2. 收起后**默认不展开**（`useState(false)`）：设置项 `hideToolCallThink` 只影响
   「没有正文、但有工具调用」那一种——本端把它读成「默认展开」，记 [§8](#8-小差异) 第 8 条。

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
// 形状：与桌面端 .reasoning-block 同形（下外边距 4 对着气泡，见 §3.4）
<View testID={`host-msg-reasoning-${props.id}`}
      style={{ paddingHorizontal: 10, paddingVertical: 8, gap: 4, marginBottom: 4 }}>
  <View class="group" style={{ flexDirection: 'row', alignItems: 'center', gap: 4 }}
        onPress={props.thinking() ? undefined : props.onToggle}>
    <Icon name="think" size={14} color={color('primary')} />
    <Text class="text-primary" style={{ fontSize: 12, fontWeight: 500 }}>
      {props.thinking() ? copy.hostReasoningLive : copy.hostReasoning}
    </Text>
    {elapsedText() ? <Text class="text-muted-foreground-weak"
                          style={{ fontSize: 11, fontWeight: 400, marginLeft: 2 }}>…</Text> : null}
    {props.thinking() ? null : (
      <View testID={`host-msg-reasoning-arrow-${props.id}`}
            // 展开态常显、文本收起时悬停标题行才显（桌面端的 .collapsed 类是「文本展开」，见 §3.2）
            class={props.expanded() ? '' : 'opacity-0 group-hover:opacity-100'}
            style={{ transform: [{ rotate: props.expanded() ? '0deg' : '-90deg' }],
                     transitionProperty: 'transform', transitionDuration: DURATION.shape }}>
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
                  styles={markdownStyles({ size: font('sm'), lineRatio: LINE.reasoning,
                                           foreground: color('muted-foreground'), opacity: 0.4, surfaces: false })} />
      </View>
    </View>
  </If>
</View>
```

| 项 | 桌面端 | NSH 端（B4 之后） | 结论 |
|---|---|---|---|
| 内距 | `8 10` | `8 10` | ✅ |
| 圆角 | 8（不可见） | 0（不可见） | ✅ 等效 |
| 标题图标 | 14 | 14 ✅ | ✅ |
| `gap` | 4 | 4 ✅ | ✅ |
| 标签 | 12 / 500 / 主色 | `font('sm')` / 500 / `text-primary` | ✅ |
| 用时 | 11 / 400 / 三级色 | `font('xs')` / 400 / **`text-muted-foreground-weak`** / `marginLeft: 2` | ✅（B4 从二级色改成三级色；2026-10 补 2pt） |
| 箭头位置 / 显隐 | 紧跟标签；**展开态常显 ▾**、文本收起时悬停才显 ▸ | 紧跟标签；`expanded` → 常显 ▾，否则 `opacity-0 group-hover:opacity-100` ▸ | ✅（2026-10 纠正：B4 时记反了） |
| 正文 | 12 / 1.5 / 次要色 / **40% 不透明** | `font('sm')` / `lineHeightOf(12, LINE.reasoning)`=18 / 次要色 / **`opacity: 0.4`** | ✅（B4 补，关键是这条） |
| 竖线 | 2px，`opacity .4`，思考中呼吸（**含变色**） | 2px，`opacity .4`，思考中呼吸（只透明度） | ⚠️ 变色没做（可接受，`05 §8`） |
| 竖线↔正文 | 8 | 8 ✅ | ✅ |
| 竖线 margin | `6 8 6 0` | `marginVertical: 6` ✅ | ✅ |
| 块的外边距 | `margin: 0 0 4px` | `marginBottom: 4`，气泡列**没有** `gap` | ✅（2026-10 补：以前列 `gap: 6`，比桌面端多 2） |
| 流式光标 | 7×20 闪烁 | `streamingCaret` + 7×20 主色方块，1.2s 闪 | ✅（B4 补） |

---

## 3. 三处要补的

### 3.1 思考正文的 40% 不透明（✅ 已落地）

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

**落地（B4）**：走的是**方案 A 的变体** —— `opacity` 写在 `styles.root` 上（`ui/markdown.ts` 的 `markdownStyles({ opacity: 0.4 })`）。
`TextStyle` 继承 `ViewStyle`，所以 `styles.root` 里能写 `opacity`（这一点不用再猜，类型上就成立）。
副作用与桌面端一致地接受了：代码块也变淡（桌面端代码块是 0.9）。

⚠️ **`lineHeight` 已改成相对**：`lineHeightOf(font('sm'), LINE.reasoning)` = 18（桌面端 1.5）。
原来写死的 `18` 在字号档位改动时就不对了（[03 §1.1 第 2 条](03-typography.md)）。
`TextStyle.lineHeight` 只收**点数**（没有倍数），所以相对行高必须自己乘（`03 §1.2`）。

### 3.2 折叠箭头的悬停显形（✅ 已落地 —— C + `group-hover`，2026-10 纠正方向）

桌面端：`.collapsed-icon` 默认 `opacity: 0`，**悬停整行标题才出现**；而那枚 `.collapsed` 类
是 `showReasoning ? 'collapsed' : ''` —— **文本展开时**才带上。所以真实规则是：

| 文本 | 类名 | 视觉 |
|---|---|---|
| 展开（正文在屏上） | `.collapsed-icon.collapsed` | `opacity: 1` + `rotate(0)` → **▾ 常显** |
| 收起（只剩标题行） | `.collapsed-icon` | `opacity: 0` + `rotate(-90)` → **▸，悬停标题行才出现** |

也就是说「▾ = 这一块是开的，点一下收起」，与常见折叠块同一个语义。

⚠️ **别按类名反推**：B4 时把 `collapsed` 读成「文本收起了」，于是做成了相反的一套
（展开态悬停才显、收起态常显）；真机上对照桌面端才发现。改的时候一起把 `transition`
收窄成只有 `transform`：桌面端的 `opacity` 是瞬时的，只有 `transform: transform .2s`。

**落地**：标题行挂 `class="group"`，箭头 `class={expanded() ? '' : 'opacity-0 group-hover:opacity-100'}`。
关键发现：**`hoverStyle` 只能作用于元素自己，但 `group-hover:` 不是** —— 悬停态由框架在原生的状态样式层应用，
不跑 JS、也不需要在行里建 signal（`List` 回收单元格那条约束因此不破）。
`src/dev/ui-probe` 用 `app.hover()` + `app.viewStyle()` 钉着这条运行时事实，
`host-shell-harness` 的思考块用例则把三态（收起 0 / 展开 1 / 收起后悬停标题 1）逐个钉死。

### 3.3 思考用时的口径

现状：`reasoningElapsedOf()` 从 `EngineMessage.reasoningElapsedMs` 取，`null` 时**不显示**。

桌面端的 `formatDuration(ms)` 输出形如 `1.2s` / `12s` / `1m05s`。
→ 本端已用 `copied/time.ts` 的 `formatDuration`，**用的是同一份实现**（`08 §8.33`）。✅

⚠️ **一个隐患**：引擎只在 `sync_assistant`（阶段边界）与 `finalize_assistant_message` 给 `reasoningElapsedMs`，
流式期间**没有**。所以思考过程中不显示用时 —— 桌面端也一样（它只在思考结束后显示）。

→ **无需改**。但要在小差异里记一句：「思考中不显示动态计时，与桌面端一致」。

### 3.4 思考块与气泡之间的外边距（✅ 2026-10 补）

桌面端 `.reasoning-block { margin: 0 0 4px }`，而 `.message-body` 是**纯列排**（没有 `gap`）：
思考块下 4、`message-content-more` 上 2、`message-actions` 上 4 —— 间距全部由孩子自己给。

本端原来给气泡列写了 `gap: 6`，于是这三处变成了 6 / 8 / 10（各多 2–6pt）。
**去掉 `gap`**，把思考块的 `marginBottom: 4` 交回给它自己；另两处原本就带 `marginTop`，去掉 `gap` 自然回到桌面端的 4 / 2。

⚠️ **不要再给这一列加 `gap`**：`host-shell-harness` 的思考块用例用两条 `expectPt` 钉住了「思考块底 → 气泡顶 = 4」
与「气泡底 → 动作条顶 = 4」—— 一加 `gap` 这两条立刻变红。

---

## 4. 流式光标（✅ 已落地）

**这是「正在输出」的最直观信号**，仅次于文字本身在长。

**结论（B4）**：走 **D** —— `TextView` 有 `streamingCaret?: JSX.Element`，
“Shown inline at the end of the last block” —— 位置由框架算，本端只给那个方块：

```tsx
<TextView markdown={text()} options={{ streaming: true }} streamingCaret={<StreamingCaret />} />
```

`StreamingCaret` 自己跑 `BLINK_KEYFRAMES`（1.2s 无限，`05 §3.5` 的那组）、`reduceMotion()` 时**常亮**
（不闪也仍能表达「还在输出」）。两处用它：正文气泡与思考正文。

### 4.1 落地难点（已有结论，不必再查）

nsh 的 `TextView` 渲染的是 Markdown，**没有「在正文里插一个元素」的 API**，但有 `streamingCaret` 这个专用口子：

| 方案 | 结论 |
|---|---|
| **A** 气泡下方单独一行 | 不用（光标不在末尾，像另起一行） |
| **B** 拼一个 `▍` 字符 | 不用（参与排版，末尾会跳） |
| **C** 不用光标 | 不用（表达力最弱） |
| **D** `streamingCaret` | ✅ **就用它**（位置由框架算） |

### 4.2 只在流式时为真（✅ 已落地）

```tsx
function StreamingCaret() {
  const blink = createAnimatedValue(1)
  let running = false
  effect(() => {
    if (reduceMotion() || running) return
    running = true
    void blink.keyframes(BLINK_KEYFRAMES, { duration: BLINK_MS, iterations: 'infinite' })
  })
  return <View testID="host-streaming-caret" style={{ width: 7, height: 20, borderRadius: 1,
    marginLeft: 2, backgroundColor: color('primary'), opacity: blink }} />
}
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

| # | 问题 | 代码事实 |
|---|---|---|
| 1 | **圆角** | 思考块无底色（圆角不可见）；竖线 `borderRadius: 2`；光标 `borderRadius: 1` |
| 2 | **字号** | 标签 `font('sm')`=12/500；用时 `font('xs')`=11/400；正文 `font('sm')`=12 / 行高 `lineHeightOf(12, LINE.reasoning)`=**18（= 1.5，相对推导）** |
| 3 | **间距** | 块内距 `8 10`；标题行 `gap: 4`；竖线↔正文 `gap: 8`；竖线 `marginVertical: 6`；用时 `marginLeft: 2`；块下 `marginBottom: 4`（气泡列无 `gap`） |
| 4 | **对齐** | 思考块左缘 = 气泡左缘 = **28**（同一列）；标题行一排左对齐：图标 / 标签 / 用时 / 箭头 |
| 5 | **颜色** | 标题 `text-primary`、用时 `text-muted-foreground-weak`、正文 `muted-foreground` + `opacity: 0.4`；竖线静止 `muted-foreground` × 0.4、思考中主色 + 呼吸 |
| 6 | **状态** | ① 思考中（「正在思考…」+ 竖线呼吸 + 正文摊开 + 光标，**无箭头**）；② 正文到达（改「思考过程 + 用时」+ 收起，箭头 ▸ 隐藏）；③ 展开（箭头 ▾ 常显）/ 收起（悬停标题行才显 ▸）；④ 减动效（竖线静止、光标常亮） |
| 7 | **动效** | ① 竖线呼吸 1500ms ×∞；② 箭头 `transform` 200ms（`DURATION.shape`）—— **`opacity` 是瞬时的**（桌面端也只过渡 `transform`）；③ 光标 1.2s ×∞；④ 展开/收起无高度动画（与桌面端一致） |

**额外检查**（`nsh test src/dev/shots.test.tsx --target windows` 出的三张图：`reasoning-collapsed` / `reasoning-expanded` / `reasoning-streaming`，2026-10）：
- ✅「正在思考… → 正文到达 → 收起」整条链路：`host-shell-harness` 的「流式」用例钉着（真引擎路径由 `host-harness` 钉）；
- ✅ **箭头三态**（无悬停 0 / 展开 1 / 收起后悬停标题行 1）有无头断言，真机图另证「收起时确实什么都不画」「展开时 ▾ 在」；
- ✅ **光标在末尾**：真机图里那颗 7×20 方块就贴在最后一行文字后（位置由 `streamingCaret` 算）；
- ✅ **亮色档 40% 不透明仍读得出**：真机图里思考正文明显比正文淡一档，但仍可读；
- ✅ **思考正文是两行**：`先看一下时间。\n再决定要不要改文件。` 在 `reasoning-expanded` 里就是两行（2026-10，见 §8 第 9 条），
  流式那张 `reasoning-streaming` 也是两行且光标贴在最后一行末尾；
- ✅ **深色档**（2026-10 补看）：`dark-messages` 图里思考正文 40% 仍读得出、左侧竖线在、标题与用时两档色也分得开；
  通道是 `open({ colorScheme: 'dark' })`，见 `08 §8.40`（之前写的「本端没有用例层切深色的通道」是错的）；
- ⚠️ **光标抖不抖**：一张静止帧只能证位置对，抖不抖靠 `streamingCaret` 的实现（本端不自己算位置，没可控变量）；
- ⚠️ **思考正文 500 字**：整段铺开（无内部滚动），与桌面端一致；真机样例只两行，长文本的观感未拍。

---

## 8. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 思考正文按块加 `opacity: .4`，代码块例外 0.9 | 整块加（代码块也淡） | `styles.root` 只能给一个整体透明度 |
| 2 | 竖线呼吸含**颜色**渐变（主色↔次要色） | 只透明度 | `keyframes` 单通道 |
| 3 | 思考中没有标题行（`{showContent && <div className="reasoning-header">}` 把整行挡住，那句「思考中...」实际走不到） | 保留一行「正在思考…」 | 那一行是「模型在动」的**文字**说明（竖线 / 光标只是动效）；它占的是标题行本来就有的高度，正文到达时不会跳一下 |
| 4 | 光标是正文末尾的 inline 块，1.2s 闪 | `streamingCaret` 给的方块，同闪 | ✅ 已对齐（位置由框架算） |
| 5 | `line-height: 1.5` | `lineHeightOf(12, 1.5)` = 18 | ✅ 已改成相对推导 |
| 6 | 思考中不显示动态计时 | 同 | 引擎只在阶段边界给 `reasoningElapsedMs`（两边一致） |
| 7 | 思考块的 `border-radius: 8`（无底色，看不见） | 不设 | 等效 |
| 8 | 正文一到就收起（`showReasoning` 初值恒 `false`），设置项 `hideToolCallThink` **只管「无正文 + 有工具调用」那一种** | 设置项被读成「默认展开思考」（关掉它的人看到的是展开的） | 本端口径：用户明确关掉「隐藏思考过程」就是希望一进来看到思考；两边只在「关掉那项设置的人」身上不同 |
| 9 | 单个换行（`\n`）因 `white-space: pre-wrap` **保留成换行** | 同（2026-10 起：`domain/soft-break.ts` 预处理成硬换行） | ✅ 已对齐。剩两处不覆盖（引用块内的段落 / 松散列表项里的段落），详见 [13 §9 第 12 条](13-markdown-and-code.md) |
