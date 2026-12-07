# 10 · 消息流：行距、缩进、滚动、锚点、回到最新、错误条

> **批**：B3（骨架）· **落点**：`nsh/src/screens/host/messages.tsx`（`HostMessages` 组件）
>
> 这是**最容易「看着不像」但最难说清哪里不像**的一块。
> 原因：消息流的观感 80% 来自**行间距与缩进**，而这两样在桌面端是三层叠加算出来的，
> nsh 端只有一层。
>
> 这一篇里最有价值的一条是 §2 的「28px 左缘」——**全仓最重要的一条对齐线**。
>
> **B3 已落地（2026-12）**：行内距 `20 5` → **`16 20`**；左缘 **28**（行 20 + 气泡列 8）；
> 气泡宽 **`90%`**（原固定 660）；「回到最新」改成**右下浮层 36 圆钮**（原占 32 高的一条）。
> 逐项结果在 §3.1。

---

## 1. 桌面端真值

### 1.1 列表容器

出处：`src/ui/pages/chat/components/message/message-list.tsx` + `message-list.scss`。

桌面端聊天区用**自研虚拟列表**（`message-list/use-virtual-list.ts`，17.7 KB），行高动态测量。
容器本身没有内距，**所有内距都在行（`.message-bubble`）上**。

| 项 | 真值 | 出处 |
|---|---|---|
| 滚动条 | `6px` 宽，thumb `--scrollbar-thumb`，`border-radius: 3px` | `App.css:21` |
| 行入场动画 | **无**（虚拟列表回收会重播） | `message-bubble.scss:4` 的 `fadeIn` 只用于非虚拟列表场景 |
| 顶部回补 | 有「上翻加载更早」的哨兵 | `message-list/use-scroll-controller.ts` |

### 1.2 行（`.message-bubble`）

```
.message-bubble {
  display: flex; gap: 12px;
  padding: 16px 20px;                 /* ← 上下 16，左右 20 */
  animation: fadeIn .2s ease;         /* 见上：虚拟列表里不生效 */

  .message-content-wrapper {
    width: fit-content; max-width: 100%;
    margin-left: 8px;                 /* ← 关键：内容再右移 8 */
  }
}
```

**所以消息列的内容左缘 = 20（行内距）+ 8（wrapper margin）= 28px。**

### 1.3 三种角色的形状

| 角色 | 对齐 | 气泡底 | 圆角 | 内距 | 出处 |
|---|---|---|---|---|---|
| **用户** | 靠右，`margin-right: 18px` | `--btn-bg-primary`（= `primary-fill`），字 `primary-fg` | `16px 4px 16px 16px` | `8px 12px` | `message-bubble.scss:26-55` |
| **助手** | 靠左 | `--assistant-bubble-bg`（`#f1f1f3e5`） | `4px 16px 16px 16px` | `10px 14px` | `message-bubble.scss:100-116` |
| **工具** | 靠左，`margin: 0 8px 0 28px` | `--tool-bubble-bg`（`#fef9c3`） | 8 | `3px 12px` | `tool-call/style.scss:1-18` |
| **系统 / 反馈** | 靠左，`margin: 4px 20px` | `--feedback-bg` | 10 | `10px 16px` | `message-bubble.scss:344` |
| **todo / 服务提示** | 靠左，`margin: 4px 20px` | 透明 + 1px 琥珀描边 | **999（胶囊）** | `5px 12px` | `message-bubble.scss:410` |

⚠️ **用户气泡的内距是 `8 12`，助手是 `10 14`** —— 两个不一样！
桌面端的理由是「用户消息通常短，助手消息长，助手需要更多呼吸」。

⚠️ **用户气泡的 `max-width` 是内容宽（`fit-content`）+ 外层 `max-width: 90%`**
（`.assistant .message-body { max-width: 90% }`，用户侧由 `.message-content { margin-left: auto }` 控制）。

### 1.4 消息列表的辅助件

| 件 | 真值 | 出处 |
|---|---|---|
| **消息锚点列表**（右侧竖直小点） | `right: 10px`，垂直居中，`padding: 8px 6px`，圆角 12，`backdrop-filter: blur(4px)`，底色 `bg-primary 70%`，最多 12 个点 | `message-list.scss:151-200` |
| 锚点小点 | `6×10`，圆角 3，1px `text-secondary` 描边；当前项 `6×12` 实心主色；悬停 `scale(1.8)` | 同上 |
| **回到最新**（圆钮） | `36×36`，圆角 50%，1px 描边，`backdrop-filter: blur(4px)`，`box-shadow: 0 2px 8px rgba(0,0,0,.12)`；悬停 `scale(1.05)` + 主色图标 | `message-list.scss:120-155` |
| **正在重试条** | `padding: 8px 16px`，`margin: 8px 16px 0`，圆角 8，`--color-info-bg` 底 + `--color-info` 字，12px 转圈 | `message-list.scss:70-110` |
| **错误条** | 同上但 `--color-error-bg` / `--color-error-text` / `--color-error-border`，右侧「查看详情」+ `✕` | `message-list.scss:2-64` |
| **跳到命中提示** | 居中浮层，`left: 50%; top: 42%` | `message-list.scss:250+` |

---

## 2. ★ 28px 左缘：全仓最重要的一条对齐线

```
桌面端：
  行内距 20  ─┬─ 用户：右对齐（margin-right: 18）
              └─ 助手：左对齐 → wrapper margin-left 8 → 内容左缘 = 28
  工具卡：margin-left 28                        ← 直接给 28
  工具组：margin-left 28                        ← 同上
  思考块：在 message-body 内部 → 左缘 28        ← 与正文同一列
  系统卡：margin-left 20                        ← 例外：它更靠左（占满整行）
```

**NSH 端现在**：

```
messages.tsx:
  Row:   paddingHorizontal: 20                     ← 左缘 20
  Bubble: 直接放进去（没有 wrapper margin）          ← 内容左缘 20 ❌ 差 8
  ToolCard: 在 Row 里（同一层）                     ← 左缘 20 ❌ 差 8
```

**后果**：气泡、工具卡、思考块**三者都在 20**，看起来「一样深」；
桌面端三者都在 28，而系统卡在 20 —— **靠缩进区分「谁说的」**。

而且 nsh 端的工具卡与气泡之间**没有缩进差**，导致「工具调用属于哪条消息」看不出来。

### 2.1 落地

```tsx
// 方案：把 8px 的 wrapper margin 补上（推荐，与桌面端同构）
<View style={{ paddingHorizontal: 20, paddingVertical: 16 }}>   {/* 行：竖 16，不是 5！ */}
  <View style={{ flexDirection: 'row', justifyContent: mine ? 'flex-end' : 'flex-start' }}>
    <View style={{ maxWidth: BUBBLE_MAX_WIDTH, marginLeft: mine ? 0 : 8, gap: 6 }}>
      {/* 思考块 + 气泡 */}
    </View>
  </View>
</View>
```

工具卡与工具组：`marginLeft: 28`（**不要再叠行内距** —— 要么行内距为 0、要么工具卡自己减 20）。
⚠️ 这是最容易写错的地方：如果行已经给了 `paddingHorizontal: 20`，工具卡写 `marginLeft: 28` 就是**总 48**。
→ **定一个口径**：行内距 20 是「消息列的边界」，需要 28 的东西写 `marginLeft: 8`。

```
建议统一写成：所有行的 paddingHorizontal = 20
  气泡内容（助手）   → marginLeft: 8
  气泡内容（用户）   → marginLeft: 0（靠右）
  思考块             → 与气泡同层，marginLeft: 8
  工具卡 / 工具组     → marginLeft: 8
  系统卡 / 摘要卡     → marginLeft: 0（占满到 20）
```

### 2.2 行竖向间距：5 → 16

| | 桌面端 | NSH 端 |
|---|---|---|
| 行竖向内距 | **16** | **5** |
| 行间重叠 | 无（相邻行的 16 与 16 不相邻 —— 气泡本身有高度） | 无 |

**这是「nsh 消息流看起来更挤」的第一原因**：桌面端每行上下各 16，nsh 端各 5。
两条消息之间的实际间距：桌面端 32（16+16，气泡之外），NSH 端 10。

→ 改成 16。⚠️ 但 `List` 有自己的行间隔机制，先确认是「行的 padding」还是「`List` 的 `gap`」在起作用，
**只加一处**（两处都加会变成 32）。

---

## 3. B3 之前的现状与差距（快照）

> 下表是动工前的样子（`paddingVertical: 5` / 左缘 20 / 一条 32 高的「回到最新」）；
> **落地结果看 §3.1**。

`nsh/src/screens/host/messages.tsx` 的 `HostMessages`：

```tsx
const NEAR_BOTTOM = 80        // 「贴底」判据
const JUMP_BAR_HEIGHT = 32    // 「回到最新」那条的恒定高度

<List
  contentStyle={{ paddingVertical: 12 }}
  initialScrollAtEnd={true}
  maintainVisibleContentPosition={{ autoscrollToBottomThreshold: NEAR_BOTTOM }}
  onLoadMoreAtStart={() => void store.loadOlderMessages()}
  header={…「加载更早」按钮…}
  footer={…「正在工作」文字…}
  empty={<EmptyState …/>}
/>
<View style={{ height: JUMP_BAR_HEIGHT, alignItems: 'center', justifyContent: 'center' }}>
  {atBottom() ? null : <Button testID="host-jump-latest" label={copy.hostJumpLatest} size="sm" variant="secondary" />}
</View>
```

| # | 项 | 桌面端 | NSH 端 | 处理 |
|---|---|---|---|---|
| 1 | 内容竖向内距 | 无（行自己有 16） | `paddingVertical: 12` | 去掉，靠行的 16 |
| 2 | 行内距 | `16 20` | `20 5`（`paddingHorizontal: 20, paddingVertical: 5`） | 改 `16 20` |
| 3 | 内容左缘 | 28 | 20 | 见 §2 |
| 4 | 滚动条 | 6px thumb 主题色 | 已设主题，但本平台不出条 | 见 §6 |
| 5 | 「回到最新」 | 36×36 圆钮 + 模糊 + 阴影 | 一颗 `sm` 文字按钮，占 32 高的一条 | 见 §5 |
| 6 | 「加载更早」 | 哨兵（贴顶自动） | 一颗按钮（`host-load-older`）+ `onLoadMoreAtStart` | 近似 ✅ |
| 7 | 「正在工作」 | **输入区上方的波浪字**（不在列表里） | 列表 `footer` 的一行文字「AI 正在回复…」 | 见 [15 §4](15-composer.md) |
| 8 | 消息锚点列表 | 右侧竖排小点 | 无 | 见 §5 第 2 条 |
| 9 | 错误条 / 重试条 | 在列表**上方**（`margin: 8px 16px 0`） | `Banner` 在工具栏下方（`index.tsx`） | ✅ 位置对 |
| 10 | 命中高亮 | 跳到命中后那一行闪一下底色（`msg-search-highlight` 0.3s） | 命中行**常亮** `bg-accent` | 近似 ✅（记小差异） |
| 11 | 行入场动画 | 无 | 无 | ✅ |
| 12 | 空态 | `EmptyState` | `EmptyState` ✅ | ✅ |

### 3.1 B3 落地结果（逐项）

| # | 项 | 结果 |
|---|---|---|
| 1 | 内容竖向内距 | ✅ 去掉（`contentStyle` 整条删了）：竖向呼吸全部交给行的 16 |
| 2 | 行内距 | ✅ `paddingVertical: 16` + `paddingHorizontal: 20`（`ROW_PADDING_H` / 行的 `16` 两个常量就在 `messages.tsx` 顶部） |
| 3 | 内容左缘 **28** | ✅ 气泡列 `marginLeft: BUBBLE_INSET`(8) → 20+8；工具卡 / 工具组 / 思考块同列（它们本来就在气泡列里）；用户消息 `marginRight: 18` |
| 4 | 滚动条 6px | ⚠️ 已设主题但本平台不出条（`List` 右缘空白），见 §6 |
| 5 | 「回到最新」 | ✅ 右下浮层：36×36 / 圆角 18 / 1px 描边 / `0 2px 8px foreground 12%` / 悬停描边转主色 / 图标 `chevron-down` 18 / 底 `primary-fg-opacity`（亮 `#ffffff80` / 暗 `#00000080`）+ `backdropFilter: blur(4px)`（2026-10 补，见 §5 第 1 条） |
| 6 | 「加载更早」 | ✅ 哨兵 + 一颗显式按钮（`host-load-older`），两条路都留 |
| 7 | 「正在工作」 | ✅ 仍在列表 `footer`（一行 12pt 主色字），不搬输入区（那是 [15](15-composer.md) 的事） |
| 8 | 消息锚点列表 | ✅ 已落地（B7：`measureScrollPosition` + 等距抽样 12 点，见 §5 第 2 条） |
| 9 | 错误条 / 重试条 | ✅ 位置对（工具栏下方的 `Banner`） |
| 10 | 命中高亮 | ✅ 命中行常亮 `bg-accent`（桌面端是 0.3s 闪一下） |
| 11 | 行入场动画 | ✅ 无（两边一致） |
| 12 | 空态 | ✅ `EmptyState` |

顺带改的两处：

- 气泡最大宽 **`660` → `'90%'`**（`BUBBLE_MAX_WIDTH`）：窄窗自然收、宽窗跟着放，与桌面端 `.message-body { max-width: 90% }` 同构；
- 「回到最新」从**布局内**（32 高一条）改成**浮层**（`position: absolute` 在列表容器里、`bottom: 16`）：
  出现 / 消失不再改列表视口，也就不用为它恒定占高。

---

## 4. 落地方案（**B3 已落地**）

### 4.1 行的骨架（✅ 已落地）

```tsx
// Row 组件的外层（目标）
<View
  class={jumped() ? 'bg-accent' : 'bg-transparent'}
  style={{ paddingHorizontal: 20, paddingVertical: 16, gap: 0 }}
>
  {/* 思考块与气泡在同一列，都靠 marginLeft 8 对齐到 28 */}
  …
</View>
```

⚠️ **不要给每个角色写不同的 `paddingVertical`**。桌面端所有行都是 16；
工具卡虽然只有 3px 12 的内距，但**它所在的行**仍是 16（于是工具卡与小气泡之间自然有呼吸）。

### 4.2 `List` 的选项

| 选项 | 现值 | 桌面端对照 | 建议 |
|---|---|---|---|
| `contentStyle.paddingVertical` | 12 | 无 | ✅ 已删（行自己有 16） |
| `maintainVisibleContentPosition.autoscrollToBottomThreshold` | 80 | 桌面端是自研判据 | ✅ 保持 |
| `initialScrollAtEnd` | true | 桌面端进会话滚到底 | ✅ |
| `onLoadMoreAtStart` | 有 | 桌面端同上 | ✅ |
| `keyExtractor` | `row.key` | — | ✅ |

### 4.3 行高与「一条消息多高」

改完内距后，一条纯文本消息的高度 = `16 + 气泡(8 + 文字行数 × 22.4 + 8) + 16`。
（14px 字号 × 1.6 行高 = 22.4）

**核对办法**：与桌面端同屏对比，看「一屏能放几条消息」。当前 nsh 端一屏明显放得更多（更挤）。

---

## 5. 两个「桌面端有、nsh 端要做」的辅助件

### 第 1 条 · 「回到最新」圆钮（✅ 已落地）

桌面端：**36×36 的圆钮**，浮在列表右下、`backdrop-filter: blur(4px)`、有阴影、悬停放大 1.05 倍。

nsh 端：一条 **32px 高的常驻横条**，中间放一颗 `sm` 文字按钮。

**差的不是按钮，是「占了一整条高度」**。桌面端那个圆钮是**浮层**（`position: absolute`），
不占布局高度；nsh 端占了 32px，**每次出现/消失都改了列表视口**（现在的解法是给恒定 32 高）。

**改法**：

```tsx
// 把这条改成浮层：包一层 position: relative 的容器
<View style={{ flex: 1 }}>
  <List … />
  <If when={!atBottom()}>
    <View style={{
      position: 'absolute', right: 16, bottom: 16,
      width: 36, height: 36, borderRadius: 18,
      alignItems: 'center', justifyContent: 'center',
      backgroundColor: color('background'),
      borderWidth: 1, borderColor: color('border'),
      boxShadow: '0 2px 8px rgba(0, 0, 0, 0.12)',
      backdropFilter: 'blur(4px)',          // 若支持
    }} onPress={() => list?.scrollToEnd({ animated: true })}
       accessibilityLabel={copy.hostJumpLatest}>
      <Icon name="chevron-down" size={18} color={color('muted-foreground')} />
    </View>
  </If>
</View>
```

**落地形态**（实际代码，与上面的示意差两处）：

- 容器是 `HostMessages` 的根（`class="flex-1" style={{ position: 'relative' }}`），圆钮在里面 `absolute`；
- **没写 `backdropFilter`**：桌面端那个圆钮的底是 70% 半透明 + `blur(4px)`（为了透出底下正文）；
  本端用**不透明的 `background`** + 1px 描边 + 投影 —— 在深色下能保证图标可读，也不会让下面的
  正文从钮里透出来（真窗口里如果把「透出正文」当成设计要的，再把底换成半透明 + `blur`）。
  → **2026-10 换了（B13 深色档真机图上发现的）**：不透明底在深色下是**页面同色**，碟面根本不存在，
  只剩一个描边飘着。改用桌面端同一个 token `primary-fg-opacity`（亮 `#ffffff80` / 暗 `#00000080`，
  深色那档是**更暗**，所以碟面看得见）+ `backdropFilter: 'blur(4px)'`；亮色两档看不出差别（白上的白），
  深色图 `dark-messages` 与亮色图 `reasoning-collapsed` 各自能指出那颗圆。`blur` 在 Windows 上画出来了，
  但**没有与 WebView2 的 `blur(4px)` 并排对比过**（这里没有桌面端窗口）—— 碟面与描边才是主视觉，模糊只是锦上添花。
- 悬停：`hoverStyle` 把描边转主色（桌面端是 `scale(1.05)` + 图标转主色：本端无 `filter` 但有 `transform`，
  想完全对齐就要给一层 `Animated`）——**本轮只做描边**，记小差异。

⚠️ **两个前提**：
1. `position: 'absolute'` 的包含块是「最近的 positioned 祖先」→ 外层 `View` 必须 `position: 'relative'`；
2. `backdropFilter` 支持（`types.d.ts:359` 有），但**在 Windows 上效果要与 WebView2 的 `blur(4px)` 对齐** ——
   真窗口看，不对就只留 `backgroundColor` 半透明。

### 第 2 条 · 消息锚点列表（右侧小点）（✅ B7 已落地）

桌面端右侧有一列 6×10 的小点，每个点代表一条**用户消息**，点了滚过去，当前视口内的点高亮变大。

**这是「长对话里快速跳」的功能**，实现成本：

- 需要「所有用户消息的 id + 它们距顶端的偏移」→ nsh 的 `List` 有没有 `scrollToIndex`？有（现用）；
- 需要「当前视口内的第一条用户消息」→ 要靠 `onScroll` 算（现有 `atBottom` 就是这么算的）；
- 需要一列浮层小点（`position: absolute` + 右侧 10px + 垂直居中）。

→ **建议做**，成本约半天。如果这轮不做，记进 [20](20-roadmap.md)。

**B7 落地（2026-12，与上面的 B3 结论相反的地方是关键）**：卡住 B3 的「行偏移表」**根本不需要** ——
`ListRef.measureScrollPosition()` 直接回 `{ index, offset }`（视口顶端落在第几行），文档原话就是
「Read it as the list scrolls (`onScroll`) to keep a reading position」。所以：

- 锚点集 = `rows()` 里 `kind === 'message' && message.role === 'user'` 的行索引；
- 点击 = `scrollToIndex({ index, viewPosition: 0.2 })`；
- 高亮 = `onScroll` → `measureScrollPosition()` → 取「最后一条起始行 ≤ 视口首行」的用户消息。

**三处实现取舍（代码里都有注释，这里记当时的判断）**：

1. **贴底时直接高亮最后一条**，不用 `firstVisible`：底座给的是视口**顶端**的行，而一屏能装下好几条
   短消息时「顶端行」会把高亮留在很早的一条上（桌面端是 IntersectionObserver 取最后可见）。
2. **超过 12 条按等距抽样**（首尾保留）：桌面端 `max-height: 12 × 12px + 16`，本端不滚动内部、直接抽样，
   省掉一层 `Scroll`（也就不用碰 `::scrollbar { display: none }` 那条）。
3. **容器底色是 `background` 不是 `primary`**：桌面端 `color-mix(--bg-primary 70%)` 里的 `--bg-primary`
   是**页面底色**（白），不是品牌色。写成 `primary` 时整列变成一条紫带、点在上面几乎看不见 ——
   这是真机截图（`nsh test --target windows`）才看出来的，无头用例全绿也发现不了。

未做：悬停放大 1.8 是否被容器裁切没在真机核（静止截图看不出 hover）。

⚠️ 它有 `backdrop-filter` 与 `::scrollbar { width: 2px; display: none }`（12 个点以上时内部滚）。
`display: none` 的滚动条在 nsh 里怎么做 —— 查 `Scrollbar` 有没有 `hidden` 选项。

---

## 6. 滚动条（⚠️ B7：主题已写，但本平台不画条 —— 结论在段末）

桌面端全局设了 `::-webkit-scrollbar { width: 6px }` + thumb `--scrollbar-thumb` + 圆角 3。
nsh 端**没有全局滚动条样式**（`08` 里没提过），滚动条是平台默认 —— 在 Windows 上是一条较宽的灰色条，
与桌面端的细条差别明显，而且**暗色下平台默认是浅灰**，很跳。

**落地**：nsh 的 `Scroll` / `List` 有 `Scrollbar` 主题或 `thumbStyle`（`types.d.ts:2113` 提到
`ScrollbarTheme`：`class` / `style` / `thumbClass` / `thumbStyle`）。

```ts
// nsh/src/ui/tokens.ts 新增
/** 滚动条（桌面端 App.css 的 ::-webkit-scrollbar）：6px 宽，thumb 用主题色，圆角 3。 */
export const SCROLLBAR_THUMB_STYLE = {
  width: 6,
  backgroundColor: color('scrollbar-thumb'),   // 需先在 theme.json 加这个 token（02 §3 第 5 条）
  borderRadius: 3,
}
```

然后每个 `Scroll` / `List` 都传它。**先做一个 `ui/scroll-view.tsx` 包装**，否则二十几处要逐个改。

⚠️ **`Scrollbar` 的 API 具体长什么样，必须先查 `.nsh/types/nsh/base.d.ts` 里 `Scrollbar` 的 props**。
上面是示意，不是确定可用的写法。

**B3 结论：没做，且不是「顺手就能做」。** 三条前提：

1. 它是一个**全局样式**：`List` / `Scroll` / 多行 `Input` / 抽屉 / 设置表单全部要过一遍，
   本端有十几处 —— 必须先把 `ui/scroll` 封出来，否则就是逐处改、逐处漂；
2. `ScrollbarTheme` 只接受 `class` / `style` / `thumbClass` / `thumbStyle`，**宽度能不能改**没验
   （先查 `base.d.ts` 的 `ScrollbarProps`，再真窗口量）；
3. 真窗口才能判断「6px 是不是太细、拖得动吗」—— 本端滚动条目前是平台默认，**能用**，只是不好看。

→ 留到 **B4（内容）**或 B6 收尾时一次做完；[20 §2.1](20-roadmap.md) 已经列了「滚动条主题」这一项。

**B7 结论（2026-12）：主题写完了，但在这台 Windows 开发宿主上不画条 → 记为「实测做不了」。**

先纠正上面 B3 的两条前提：

- **不必封 `ui/scroll`**：`Scrollbar.setTheme(theme)` 是**一次设置、全局生效**（底座把它套到所有
  `Scroll` / `List` 上），`ScrollbarTheme` 也有 `mode` / `motion` / `minThumbLength`；宽度走
  `vertical.style.width`，能改；
- 也能逐视图给：`Scroll` / `List` 的 `scrollbar?: boolean | ScrollbarTheme`。

落地的是 `nsh/src/ui/scrollbar.ts`（`SCROLLBAR_THEME` + `installScrollbarTheme()`，`App.tsx` 与
开发外罩各装一次）。**但它不出条**：三种写法都试过 —— 全局 `setTheme`、`mode: 'always'`、
`List` 上直接 `scrollbar={SCROLLBAR_THEME}` —— 真机截图里列表右缘都是空白（不是「退回平台默认」，
是**一条都没有**）。本端在这条后端上大概是覆盖式指示器，只在它自己的时机画。

→ 配置留着（纯声明无副作用，换平台或底座升级可能就生效），但**不要据此认为「滚动条已对齐」**。
真窗口判定用例在 `nsh/src/dev/shots.test.tsx`（`--filter 滚动条`），换后端时跑一次就能定案。

---

## 7. 不做的项与理由

### 第 1 条 · 「上翻加载更早」的哨兵（无感自动）

桌面端是「滚到接近顶部就自动加载，无感」。nsh 端有两条路：
`onLoadMoreAtStart`（贴顶自动）**+** 一颗显式按钮（`host-load-older`）。

→ 已经比桌面端**多**一条显式入口（可发现性更好），保留。记小差异（「多一颗按钮」）。

### 第 2 条 · 列表的行入场动画

桌面端聊天列表**没有**（虚拟列表回收会重播）。nsh 端也不做。✅ 一致。

### 第 3 条 · 「正在重试」条的转圈

桌面端用「border 一边透明的圆」转圈。nsh 没有这个技巧 → 用一个旋转的图标
（见 [05 §3.6](05-motion.md)）。**或者不转**，只留文字 + 一个静态图标。

→ 记进小差异。

---

## 8. DoD 七问（已按代码事实填）

| # | 问题 | 答案（代码事实） |
|---|---|---|
| 1 | **圆角** | 用户气泡 **16 / 4**（大圆 16，右上 4）、助手气泡 **4 / 16**（左上 4）、图片缩略 10、工具卡 / 摘要卡 10（桌面端工具卡是 8，见小差异 9）、回到最新圆钮 **18**（36 直径的一半） |
| 2 | **字号** | 正文 `font('base')`=14（行高 1.6）；思考块标题 12 / 预览 12；「正在工作」12；「加载更早」`sm`=12；工具卡见 [14](14-tool-cards.md) |
| 3 | **间距** | ★ 行内距 **`16 20`**（`paddingVertical: 16` + `ROW_PADDING_H`）；内容左缘 **28**；用户气泡内距 `8 12`、助手 `10 14`；回到最新浮层 `right: 16 / bottom: 16` |
| 4 | **对齐** | ★ **28px 左缘**：气泡列 `marginLeft: 8`（行 20 + 8）；工具卡 / 工具组 / 思考块都在同一列里，工具卡自己再给 `marginLeft: 8`（**不要再写 28**，否则总 48）；用户气泡右缘 **18**（`marginRight`） |
| 5 | **颜色** | 助手 `assistant-bubble`（亮 `#f1f1f3e5` / 暗 `#31324495`，带 alpha）；用户 `primary-fill` + `primary-foreground`（亮 `#4f46e5` / 暗 `#454091`）；工具卡 `tool`（亮 `#fef9c3`）；摘要卡 `card`；命中行 `accent`；思考块底 `card` + 主色标题 |
| 6 | **状态** | ✅① 贴底跟随（`maintainVisibleContentPosition.autoscrollToBottomThreshold: 80`）；✅② 上翻后**不被拽回**；③ 「回到最新」贴底时**不渲染**，离底才出现；④ 命中行常亮 `bg-accent`；⑤ 空态 `EmptyState`；⑥ 流式光标走 `TextView` 的 `streamingCaret`；⑦ 「加载更早」按钮加载中置灰 |
| 7 | **动效** | ① 悬浮钮：悬停描边转主色（桌面端是 `scale(1.05)`，本端没做，见小差异 4）；② 命中高亮：常亮（桌面端 0.3s 闪一下）；③ 行入场：**无**（两边一致）；④ 工具卡展开无高度动画；⑤ 思考竖线脉动 1500ms（[05](05-motion.md)） |

**额外检查**（代码侧已核，真窗口未做）：

- 造 30 条消息（长文 + 代码块 + 工具卡），**上翻到顶再回到底** —— 无头用例里有分页与跳转，但没有「位置不跳」的重型断言（需真窗口）；
- 流式输出时贴底跟随、手动上翻后不被拽回：机制用 `autoscrollToBottomThreshold`，**未写真模型下的用例**；
- 窗口宽 1000 / 1200 / 1400 三档：气泡是 `90%`，随窗口自适应（不再需要对着 812 换算）。

---

## 9. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 气泡 `max-width: 90%` | ✅ **已改 `'90%'`**，同口径 | — |
| 2 | 消息锚点列表（右侧小点） | 无 | 见 §5 第 2 条：行偏移表还没抽出来，先做容易白干 |
| 3 | 「回到最新」：36×36 浮层圆钮 + `blur(4px)` 半透明底 + 悬停 `scale(1.05)` | ✅ 36×36 浮层圆钮，但底是**不透明** `background` + 描边 + 投影，悬停只改描边色 | 本端要让图标在深浅两色下都读得出来；`scale` 要另加一层 `Animated`，留到 B5 浮层批 |
| 4 | 命中行底色 0.3s 闪一下 | 常亮 | 少一个一次性动画；不影响可用性 |
| 5 | 「加载更早」无感哨兵 | 哨兵 + 一颗显式按钮 | 多一条入口（更好发现） |
| 6 | 重试条转圈（三边实一边虚的圆） | 旋转图标（`Banner` 自带图标）/ 不转 | nsh 没有这个画法 |
| 7 | 滚动条 6px 主题色 | 已设主题但本平台不画条 | 见 §6：`Scrollbar.setTheme` 一次生效，无需封 `ui/scroll` |
| 8 | 浏览器惯性滚动 | 平台滚动 | 惯性曲线不同，属平台差异 |
| 9 | 工具卡圆角 8 / 系统卡 8 | 10（`RADIUS`） | 两处都是裸 `View`（不是 `Card`），B3 没改；属于 [14](14-tool-cards.md) 的地盘 |
| 10 | 助手气泡底带 alpha（`#f1f1f3e5`） | ✅ 已用 `assistant-bubble`（带 alpha） | 以前是 `bg-muted`（不透明，差 12% alpha） |
