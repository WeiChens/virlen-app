# 15 · 输入区

> **批**：B5（交互）· **落点**：`nsh/src/screens/host/composer.tsx`、`nsh/src/ui/text-field.tsx`
>
> 输入区是用户**每次发言都会碰**的东西，也是「手感」的主要来源。
> 桌面端的输入区结构比 nsh 端复杂得多：
> 一个 12px 圆角的大容器，里面自上而下是「引用条 / 文件条 / 图片条 / 文本域 / 工具条」，
> 容器上方浮着「AI 正在…」的波浪字，右侧有 token 环形进度、推理强度球、快捷输入、发送键。
>
> nsh 端是「一行：输入框 + 添加图片 + 发送 + 停止」。

---

## 1. 桌面端真值

出处：`src/ui/pages/chat/components/input/style.scss`（1532 行）。

### 1.1 容器

```
.chat-input {
  padding: 0 10px 6px;
  background: var(--bg-primary);
  min-width: clamp(40%, 700px, 100%);
  position: relative;                  /* working-indicator 的定位锚点 */
}

.input-wrapper {
  position: relative;
  display: flex; flex-direction: column; gap: 8px;
  background: var(--bg-tertiary);      /* = --input-bg #f1f1f3 / #313244 */
  border-radius: 12px;                 /* ← 12 */
  padding: 6px 6px 6px 12px;           /* ← 上右下 6，左 12（不左右对称） */
  border: 1px solid var(--border-color);
  margin-top: 10px;
  min-height: 0;
  transition: border-color .2s, background .2s, box-shadow .2s;

  &:focus-within, &:hover {
    border-color: var(--accent-color);
    background: var(--bg-primary);     /* ← 聚焦时底变白 */
  }

  &::after {                           /* 拖拽文件时的虚线框 */
    content: ''; position: absolute; inset: 0; border-radius: 12px;
    border: 2px dashed var(--accent-color); opacity: 0; transition: opacity .15s;
  }
  &.drag-over::after { opacity: 1; }
  &.drag-over { background: var(--hover-bg); box-shadow: var(--focus-shadow); }
}
```

**静止高度 125px** = `padding 12（上下 6） + 边框 2 + textarea 67 + 间距 8 + 工具条 36`。

| 项 | 真值 |
|---|---|
| 容器圆角 | **12** |
| 容器内距 | **`6px 6px 6px 12px`**（左宽右窄） |
| 容器底色 | `input`（`#f1f1f3`） |
| 聚焦 | 底变白 + 描边主色 |
| 外距 | `margin-top: 10`，外层 `padding: 0 10px 6px` |
| 最小宽 | `clamp(40%, 700px, 100%)` |

### 1.2 文本域

```
textarea {
  flex: 1; border: none; background: transparent; outline: none;
  resize: vertical;
  font-size: var(--font-size-base);    /* 14 */
  line-height: 1.5;
  min-height: 67px;                    /* 静止高 */
  max-height: 400px;
  padding: 6px 0;
  &::placeholder { color: var(--text-secondary); }
}
```

| 项 | 真值 |
|---|---|
| 字号 / 行高 | **14 / 1.5** |
| 静止高 | **67**（约 3 行） |
| 最大高 | **400** |
| 内距 | `6 0` |

### 1.3 工具条（`.input-toolbar`）

```
.input-toolbar {
  display: flex; align-items: center; gap: 8px;
  padding: 6px 0 1px;
}
```

里面的控件：

| 控件 | 尺寸 | 说明 |
|---|---|---|
| 图片按钮 `.image-btn` | **28×28**，圆角 6，1px 描边，图标 15 | 有图时描边/图标变主色 + 底 `active-bg` |
| 快捷输入 `.quick-input-btn` | **28×28**，圆角 6，1px 描边，图标 14 | `margin-left: auto`（推到右侧） |
| 推理强度 `.slider-trigger` | `min-width: 26`，内距 `3 4`，圆球 24 | 圆球液面表示档位 |
| token 环形 `.token-ring` | svg **30×30** | 环宽 4，`opacity: .7` |
| 发送键 `.send-btn` | **48×36**，圆角 **8**，图标 18 | 停止态图标 26；加载态底 `#e74c3c` |

### 1.4 「AI 正在…」波浪字（`.working-indicator`）

```
.working-indicator {
  position: absolute; left: 12px; top: -18px;    /* ← 浮在容器上方 18px */
  display: flex; align-items: center;
  padding: 4px 12px 0 14px;
  width: fit-content; max-width: min(60vw, 480px);
  border-radius: 8px;
  pointer-events: none;                          /* 不拦截下方点击 */
  z-index: 1;
  animation: workingIndicatorIn .18s ease-out;

  .working-wave {
    --wave-duration: .7s; --wave-step: .08s;
    font-size: var(--font-size-sm);   /* 12 */
    font-weight: 600;
    color: var(--accent-color);
    .working-wave-char { display: inline-block; margin: 0 .5px;
                         animation: workingWaveChar var(--wave-duration) ease-in-out infinite; }
  }
  .working-text {                     /* 超长文案的降级：静态 + 省略号 */
    font-size: var(--font-size-sm); font-weight: 600; color: var(--accent-color);
    white-space: nowrap; overflow: hidden; text-overflow: ellipsis;
  }

  &.is-compacting {                   /* 压缩中：切琥珀色 */
    .working-wave, .working-text { color: var(--accent-warn); }
    border-color: …amber 22%; box-shadow: …amber 10%;
  }
}
```

| 项 | 真值 |
|---|---|
| 位置 | **绝对定位**，`left: 12`，`top: -18`（容器上方） |
| 文字 | **12 / 600 / 主色**，逐字波浪（0.7s 一个来回，每字错开 0.08s） |
| 最大宽 | `min(60vw, 480px)` |
| 入场 | 0.18s ease-out |
| 超长降级 | 超过 24 字（`WAVE_MAX_CHARS`）改静态 + 省略号 |
| 压缩中 | 琥珀色 |

**这是输入区最有辨识度的动效**：一排字像波浪一样上下起伏。

### 1.5 附件条

```
.image-preview-strip {
  display: flex; flex-wrap: wrap; gap: 8px; padding: 4px 0;
  max-height: 72px; overflow-y: auto;      /* 只放一行，多的滚 */
  .image-preview-item {
    position: relative; width: 64px; height: 64px;
    border-radius: 8px; overflow: hidden; border: 1px solid var(--border-color);
    img { width: 100%; height: 100%; object-fit: cover; }
    .image-preview-remove {                /* 右上角移除键：悬停才出现 */
      position: absolute; top: 2px; right: 2px;
      width: 18px; height: 18px; border-radius: 50%;
      background: rgba(0,0,0,.55); color: #fff;
      opacity: 0; transition: opacity .15s;
    }
    &:hover .image-preview-remove { opacity: 1; }
  }
}
```

| 项 | 真值 |
|---|---|
| 缩略 | **64×64**，圆角 8，1px 描边，`object-fit: cover` |
| 条 | `gap: 8`，`max-height: 72`，内部滚动 |
| 移除键 | **18×18 圆形**，黑底 55%，白色，**悬停才出现** |

### 1.6 输入区底部提示

```
.input-hint {
  font-size: var(--font-size-xs);   /* 11 */
  color: var(--text-secondary);
  text-align: center;
  margin-top: 4px;
}
```

---

## 2. NSH 端现状与差距

`composer.tsx`（303 行）的结构：

```tsx
<View>                                        {/* 外层 */}
  {待发图片条}                                 {/* 56×56 缩略 + 移除键 */}
  {快捷输入芯片}                                {/* ghost 按钮 */}
  <View style={{                                // 输入容器
    flexDirection: 'row', alignItems: 'flex-end', gap: 8, padding: 6,
    borderWidth: 1, borderColor: color('border'),
    borderRadius: RADIUS + 2,                   // 12
    backgroundColor: color('card'),             // ⚠️ card，桌面端是 input
  }}>
    <View style={{ flex: 1 }}><TextField variant="plain" multiline … /></View>
    <Button label={copy.hostImageAdd} variant="ghost" size="sm" />   {/* ⚠️ 文字 */}
    <Button label={working() ? copy.hostQueueSend : copy.send} icon="send" variant="primary" />
    {working() && <Button label={copy.stop} icon="stop" variant="danger" />}
  </View>
  <Text style={{ fontSize: 11, textAlign: 'center' }}>{copy.hostComposerHint(…)}</Text>
</View>
```

| # | 项 | 桌面端 | NSH 端 | 处理 |
|---|---|---|---|---|
| 1 | 容器结构 | **列**（附件条 / 文本域 / 工具条自上而下） | **行**（输入框 + 按钮并排） | ★ 见 §3.1 |
| 2 | 容器圆角 | 12 | 12 ✅ | ✅ |
| 3 | 容器内距 | `6 6 6 12` | `6` 四周 | 改 |
| 4 | 容器底 | `input`（`#f1f1f3`） | `card`（`#fafafa`） | 改 |
| 5 | 聚焦态 | 底变白 + 描边主色 | 无 | 加 |
| 6 | 外距 | `margin-top: 10`，外层 `padding: 0 10 6` | 待查 | 对齐 |
| 7 | 文本域高 | 静止 67 / 最大 400 | `MIN_HEIGHT = 40` / `MAX_HEIGHT = 168` | 改 |
| 8 | 文本域字号 | 14 / 1.5 | 14（框架行高） | 补行高 |
| 9 | 图片按钮 | 28×28 图标 15 | `Button variant="ghost" size="sm"` **文字「添加图片」** | 改（[06](06-icons.md) `add`） |
| 10 | 发送键 | **48×36**，圆角 8，图标 18 | `Button` `md` = 高 36，宽度按内容（图标+文字） | 见 §3.3 |
| 11 | 停止键 | 与发送**同一颗**（加载态切换底 + 图标 26） | 两颗并排 | 见 §3.4 |
| 12 | token 环形进度 | 30×30，环宽 4 | 无 | 见 §3.5 |
| 13 | 推理强度球 | 24px 液面球 | 在模型面板里（改用按钮组） | 保留现状 |
| 14 | 快捷输入 | 28×28 图标按钮 + 向上弹层 | 一排 `ghost` 文字芯片 | 近似 ✅ |
| 15 | 图片缩略 | 64×64，移除键悬停出现 | 56×56，移除键恒显示 | 改 |
| 16 | 「AI 正在…」波浪字 | 绝对定位在容器上方 | 列表 `footer` 一行「AI 正在回复…」 | ★ 见 §4 |
| 17 | 底部提示 | 11px 居中 | 11px 居中 ✅ | ✅ |
| 18 | 拖拽文件 | 有虚线框 | 无 | 见 §5 第 3 条 |
| 19 | 输入区可拖高 | 有（顶部 12px 拖拽带） | 无（自动长高到 168 上限） | 见 §5 第 4 条 |

---

## 3. 落地方案

### 3.1 容器：行 → 列（★ 最主要的一项）

**这是输入区「形状完全不同」的根源**：桌面端是一个「大盒子」，文本域占上半，工具条在下半；
nsh 端是一条「横排」——输入框与按钮肩并肩。

改法：

```tsx
<View style={{ paddingHorizontal: 10, paddingBottom: 6, marginTop: 10 }}>
  <View style={{
    flexDirection: 'column',          // ← 列
    gap: 8,
    paddingTop: 6, paddingRight: 6, paddingBottom: 6, paddingLeft: 12,  // ← 6 6 6 12
    borderRadius: 12,
    borderWidth: 1,
    borderColor: color(focused() ? 'primary' : 'border'),
    backgroundColor: color(focused() ? 'background' : 'input'),
  }}>
    {/* 附件条（若有） */}
    <If when={props.store.pendingImages().length > 0}>…</If>

    {/* 文本域：撑满宽度 */}
    <TextField variant="plain" multiline … height={height()} … />

    {/* 工具条：一行，左图标 / 右动作 */}
    <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8, paddingTop: 6 }}>
      <IconButton name="add" label={copy.hostImageAdd} size={28} onPress={() => void pickImages()} />
      {/* 快捷输入推到右侧 */}
      <View style={{ flex: 1 }} />
      {working() ? <StopOrSend … /> : <SendButton … />}
    </View>
  </View>
  <Text style={{ fontSize: 11, textAlign: 'center', marginTop: 4 }}>{hint}</Text>
</View>
```

⚠️ **聚焦态**：桌面端用 `:focus-within`。nsh 有没有？
- 有 `Input` 的 `onFocus` / `onBlur` → 用 `signal` 记，动态换 class；
- ⚠️ **注意不要把它写进会重插 `Input` 的绑定里**（[01 §3.2](01-method.md)）。
  `focused()` 只在 focus / blur 时变，不随打字变，所以**安全**。

### 3.2 高度

| 量 | 桌面端 | NSH 端（建议） |
|---|---|---|
| 静止 | 67（3 行） | **改为 68**（40 太矮，只 1 行半） |
| 最大 | 400 | **改为 200**（400 会把消息区挤没；桌面端窗口高 800 时 400 是半屏） |
| 长高方式 | `onContentSizeChange` | ✅ 已有（`onContentHeight`） |

⚠️ **静止高 67 会让输入区看起来「空了一半」**。这是桌面端的观感 —— **照着改**。

### 3.3 发送键：48×36 纯图标

桌面端：**48×36**，圆角 8，主色底，只有图标（18px），`margin-left: auto`。

nsh 端现在是 `Button`（图标 + 文字「发送」）。改成：

```tsx
<View
  testID="host-send"
  accessibilityLabel={copy.send}
  role="button"
  onPress={send}
  activeStyle={{ opacity: 0.85 }}
  style={{
    width: 48, height: 36, borderRadius: 8,
    alignItems: 'center', justifyContent: 'center',
    backgroundColor: color('primary-fill'),
  }}
>
  <Icon name="send" size={18} color={color('primary-foreground')} />
</View>
```

⚠️ **可发现性**：纯图标 + 无文字，新用户可能不认识。
→ 保留 `accessibilityLabel`，并且**输入框里有内容时**它才变亮（禁用态 `opacity: .5`，桌面端如此）。

### 3.4 停止键：与发送同一颗

桌面端**只有一颗按钮**：空闲时是发送（主色底 + 飞机图标），运行中是停止（底 `#e74c3c` + 方块图标 26）。

nsh 端是**两颗并排**（发送 + 停止）。这个差异**看起来只是少一颗按钮**，但：

- 桌面端「运行中」时**没有发送键**（要发只能等或自己排队的语义不同）；
- nsh 端有「忙时排队发送」（`08 §8.27`），所以**两颗都需要**。

→ **保留两颗**（功能需要），但把停止键改成桌面端的样式：红底（`#e74c3c`）、方块图标。
⚠️ `#e74c3c` 不是 token（桌面端写死）。→ 用 `destructive` 兜底，记小差异。

### 3.5 token 环形进度（可选）

桌面端输入区右侧有一个 **30×30 的环形进度**（上下文占用），点一下 = 压缩，
右键 = 选压缩方式，悬停 = tooltip 显示「123k / 200k（62%）」。

nsh 端**没有**（压缩在主区第五屏）。

**做不做？** 成本评估：

| 要素 | 难度 |
|---|---|
| 画环（`strokeDasharray` / `strokeDashoffset`） | ✅ nsh 有 `Canvas` 与 `Shader`；也可以用一个 `View` 的 `border` 三段拼 —— **都不简单** |
| tooltip | 需要 Tooltip 组件（[18 §6](18-overlays.md)） |
| 右键菜单 + 三态（可压 / 不可压 / 压缩中） | 现有逻辑能复用 |
| 点击 → 压缩 | 已有 |

→ **建议不做**（记 [20](20-roadmap.md)）。理由：**收益是「能看见占用了多少」，而 nsh 端已经有完整的压缩面板**；
成本是一个自己画的环形图 + tooltip。并且它会让输入区更拥挤。

> 如果想做，最省的办法是 `nsh/base` 的 `Progress`（若有环形变体）或用 `Shader` 画。

---

## 4. 「AI 正在…」波浪字（★ 值得做）

### 4.1 为什么值得

现在 nsh 端把「AI 正在回复」写在**消息列表的 footer**里 —— 一行 12px 的主色文字。
问题是：

1. **它会跟着列表滚**：用户上翻看历史时，「正在回复」跟着滚出视野，就「没反应了」；
2. **它是静态的**：没有「还在动」的信号。

桌面端把它做成**绝对定位在输入区上方**的一行波浪字 —— **永不滚走**，且**一直在动**。

### 4.2 落地方案

```tsx
{/* 在 .chat-input 的容器上（position: relative） */}
<If when={working()}>
  <View
    style={{
      position: 'absolute',
      left: 12, top: -18,
      flexDirection: 'row', alignItems: 'center',
      paddingTop: 4, paddingHorizontal: 12, paddingLeft: 14,
      maxWidth: Math.min(windowWidth() * 0.6, 480),
      borderRadius: 8,
      pointerEvents: 'none',        // ← 若 nsh 支持（查 types.d.ts）
      zIndex: 1,
    }}
  >
    <WaveText text={workingText()} compacting={compacting()} />
  </View>
</If>
```

`WaveText`：

```tsx
/** 逐字波浪（桌面端 workingWaveChar：0.7s ease-in-out 无限，每字错开 80ms）。 */
const WAVE_MS = 700
const WAVE_STEP_MS = 80
const WAVE_MAX_CHARS = 24          // 超过就降级成静态 + 省略号

function WaveText(props: { text: string; compacting: boolean }) {
  const chars = Array.from(props.text)     // Array.from 处理 emoji 代理对
  const long = (): boolean => chars.length > WAVE_MAX_CHARS
  const tint = (): string => color(props.compacting ? 'warning' : 'primary')
  // ⚠️ 每个字一个 AnimatedValue：字符数固定时（同一条文案）才能这样建；
  //    文案变了要重建 —— 所以文案要按「语义」固定（如「AI 正在回复」），不要把进度写进去。
  return (
    <View style={{ flexDirection: 'row', alignItems: 'center' }}>
      {long()
        ? <Text style={{ fontSize: 12, fontWeight: 600, color: tint() }} numberOfLines={1}>{props.text}</Text>
        : chars.map((ch, i) => <WaveChar key={i} char={ch} index={i} tint={tint()} />)}
    </View>
  )
}
```

⚠️ **三个必须先确认的事**：

1. **`keyframes` 支持 `delay` 吗？**（`KeyframeTiming` 类型）。不支持就只能「整行一起呼吸」（[05 §3.2](05-motion.md)）。
2. **`pointerEvents: 'none'` 有吗？**（`types.d.ts` 的 `LayoutStyle`）。没有的话这行字会挡住消息区底部的点击 ——
   **那就把 `top: -18` 改成 0（放进容器内）**。
3. **每个字一个 `AnimatedValue`**：24 个字 = 24 个动画值。**性能要先测**（真窗口看 CPU）。
   太多就降到 12 字上限。

### 4.3 文案

`copy` 里应该已经有「AI 正在回复…」一类。**同一条文案**（不随进度变），
这样 `Array.from` 的字符数稳定，`AnimatedValue` 不用反复重建。

⚠️ **动态文案（如「正在调用 read_file…」）不要用波浪字** —— 文案一变就要重建所有动画值。
→ 用静态文本 + 一个旋转图标，或干脆只显示静态文案。

---

## 5. 不做的项与理由

### 第 1 条 · 推理强度液面球（`.effort-ball`）

桌面端是一个 24px 的圆球，内部有「液面高度」表示推理档位，两层波浪反向荡漾。

→ nsh 端已有「模型面板里的按钮组」（`08 §8.10`）。**不做**。
理由：需要画 SVG 液面 + 两层波浪动画（`effortWave` 1.5s / 3.2s 反向），成本高、收益是「一个漂亮的球」。

### 第 2 条 · token 环形进度

见 §3.5。

### 第 3 条 · 拖拽文件进输入区

桌面端有 `drag-over` 虚线框 + 高亮。nsh 端没有（`nsh` 的 `onDrop` 能不能拿到文件？待查）。

→ 见 [20](20-roadmap.md)。图片目前靠「添加图片」按钮选。

### 第 4 条 · 输入区可拖高

桌面端顶部有 12px 的拖拽带（`row-resize`，悬停显示三点握柄）。

nsh 端是「自动长高到 168 上限」（改成 200）。**不做手动拖高**：
自动长高已经覆盖 99% 场景，加拖拽带要处理「拖高后与自动长高的冲突」。记小差异。

### 第 5 条 · 语音输入

桌面端有录音按钮（`voice-wave` / `voice-pulse` 两个动画）。**nsh 无麦克风 API**。C 类。

### 第 6 条 · @ 路径补全

桌面端有 `path-autocomplete`（11 KB + `pathAutoUp` 动画）。需要「工作区文件列表」→ C 类。

---

## 6. DoD 七问

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | **圆角** | 容器 12；图片缩略 8；移除键 9（18 的一半）；发送键 8；快捷输入按钮 6 |
| 2 | **字号** | 文本域 14 / 行高 1.5；提示 11；波浪字 12/600 |
| 3 | **间距** | 容器内距 `6 6 6 12`；`gap: 8`；工具条 `padding-top: 6`；外层 `0 10 6` + `margin-top: 10`；图片条 `gap: 8` + `max-height: 72` |
| 4 | **对齐** | ★ 输入容器左右缘与消息列的左右缘对齐（都是 20 内距）；工具条内的控件垂直居中；发送键右缘贴到容器内距 |
| 5 | **颜色** | 容器底 `input`（`#f1f1f3`）→ 聚焦变 `background` + 主色描边；发送键 `primary-fill` + 前景色；波浪字主色（压缩中琥珀） |
| 6 | **状态** | ① 聚焦（底变白 + 描边主色）；② 空内容时发送键禁用（`opacity: .5`）；③ 运行中（停止键出现）；④ 有待发图片（图片条出现）；⑤ 拖拽态（不做） |
| 7 | **动效** | ① 波浪字 0.7s 逐字无限 + 入场 0.18s；② 容器底色/描边 0.2s；③ 图片移除键悬停淡入 0.15s；④ 按钮按下缩放（已有） |

**额外检查**：
- **输入法**：打一整句中文（组合中不发送），确认 Enter 不误发（已有 `composing` 挡）；
- **多行**：粘 10 行文本，确认长高到上限后**内部滚动**而不是撑破；
- **注意力**：输入框为空时发送键看起来「不能点」（桌面端 `opacity: .5`）；
- **波浪字**：24 个字时确认不抖、CPU 正常；
- **深色档**：容器底 `input`（`#313244`）在深底下与页面底 `#1e1e2e` 的层次是否够。

---

## 7. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 工具条里的 6 个控件（图片 / 快捷 / 强度球 / 环形进度 / 发送 / 停止） | 3 个（添加图片 / 发送 / 停止） | 强度球与环形进度不做（§5） |
| 2 | 输入区可拖高 | 自动长高到 200 上限 | 功能覆盖，实现简单 |
| 3 | 拖拽文件进输入区 | 无 | 未做（roadmap） |
| 4 | 语音输入 | 无 | 无麦克风 API（C 类） |
| 5 | @ 路径补全 | 无 | 无工作区文件列表（C 类） |
| 6 | 停止键红底 `#e74c3c` | `destructive` | 该值不是 token |
| 7 | 波浪字逐字错开 80ms | 若 `keyframes` 无 `delay` → 整行呼吸 | 见 §4.2 |
| 8 | 发送与停止是同一颗按钮 | 两颗并排 | 本端有「忙时排队发送」，两颗都需要 |
| 9 | 输入容器 `min-width: clamp(40%, 700px, 100%)` | 撑满主区 | 桌面端在宽屏下输入区不会比消息列窄 |
| 10 | 快捷输入是「一颗图标按钮 + 向上弹层」 | 一排文字芯片 | 弹层需要 Popover；芯片更直接 |
