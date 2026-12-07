# 15 · 输入区

> **批**：B5（交互）· B11（样式对齐）· **落点**：`nsh/src/screens/host/composer.tsx`、`nsh/src/ui/text-field.tsx`
>
> **状态**：B5 已落地（2026-12）。容器改成了**列**（附件条 / 文本域 / 工具条），内距 `6 6 6 12`、
> 底 `input`、聚焦底变白 + 主色描边（走 `focusWithinStyle`，不经 JS）；发送 / 停止是 **48×36 纯图标键**；
> 「AI 正在…」**波浪字**从列表 footer 改成了输入区上方的绝对定位浮层。
> **B11（样式对齐，2026-12）**把与桌面端的可见偏差逐项补齐 —— 描边常驻、hover 同聚焦、
> 图片缩略条**移进容器**、图片按钮换桌面端 `.image-btn` 外观（28×28 / 圆角 6 / 描边 / 图标 15 / 数量角标）、
> 文本域左右内距 0（文字左距 18 → 12）、行高 1.5、静止高 67、工具条右侧 gap 12、发送键用品牌色本身、
> 去掉了 900 居中封顶（列表是满宽的，输入区窄一条会显得与消息不在同一列）。
> 没做：token 环形、推理强度球、手动拖高、`@` 补全（见 §5）。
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
| 最小宽 | `clamp(40%, 700px, 100%)`（本端**不搬这个下限**：主区还能被侧栏拖窄，硬写 700 会挤出可视宽；满宽本身已与桌面端一致） |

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

> 上面那段代码与下面这张表都是 **B5 改造前的现状**（保留是为了说明「差在哪」）。
> **已落地长什么样**见 §3 / §4 与 [20](20-roadmap.md) 的批次表。

| # | 项 | 桌面端 | NSH 端（B5 前） | 处理 |
|---|---|---|---|---|
| 1 | 容器结构 | **列**（附件条 / 文本域 / 工具条自上而下） | **行**（输入框 + 按钮并排） | ★ 见 §3.1 |
| 2 | 容器圆角 | 12 | 12 ✅ | ✅ |
| 3 | 容器内距 | `6 6 6 12` | `6` 四周 | 改 |
| 4 | 容器底 | `input`（`#f1f1f3`） | `card`（`#fafafa`） | 改 |
| 5 | 聚焦态 | 底变白 + 描边主色 | 无 | 加 |
| 6 | 外距 | `margin-top: 10`，外层 `padding: 0 10 6` | 外层 `paddingHorizontal 10` / `paddingBottom 6`、内块 `marginTop 10` ✅ | ✅ |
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
| 18 | 拖拽文件 | 有虚线框 | 有（2px `dashed` 遮罩） | 见 §5 第 3 条 |
| 19 | 输入区可拖高 | 有（顶部 12px 拖拽带） | 无（自动长高到 200 上限） | 见 §5 第 4 条 |

### 2.1 逐项落地结果（B5，2026-12）

| # | 项 | 结果（代码事实） |
|---|---|---|
| 1 | 容器结构 | **列**：`flexDirection: 'column'` + `gap: 8`，文本域在上、工具条在下 ✅ |
| 2 | 容器圆角 | `INPUT_RADIUS = RADIUS_XL` = **12** ✅ |
| 3 | 容器内距 | `paddingTop/Right/Bottom: 6` + `paddingLeft: 12` ✅ |
| 4 | 容器底 | `class="bg-input"`（`#f1f1f3` / `#313244`）✅ |
| 5 | 聚焦态 | `focusWithinStyle={{ backgroundColor: color('background'), borderColor: color('primary') }}`（描边常驻透明，只换颜色不换厚度）✅（B11 修正：描边不该透明，见 §2.2） |
| 6 | 外距 | 外层 `paddingHorizontal: 10, paddingBottom: 6` + 内部 `marginTop: 10` ✅ |
| 7 | 文本域高 | `MIN_HEIGHT = 68` / `MAX_HEIGHT = 200`（上限从桌面端 400 收到 200，§3.2 的取舍）✅（B11：静止高回到 67） |
| 8 | 文本域字号 | `font('base')` = 14（行高仍由框架给；iOS / Android 的行高通道未验）⚠️（B11：`plain` 档补 `lineHeight: 21` = 14 × 1.5） |
| 9 | 图片按钮 | `IconButton name="add" size={28}` + tooltip ✅（B11 换成桌面端 `.image-btn` 外观，见 §2.2） |
| 10 | 发送键 | `View` 48×36 / 圆角 8 / `bg-primary-fill` / 图标 18 ✅；空输入 `opacity: 0.5` 且不可点 ✅（B11：底改品牌色本身 `bg-primary`） |
| 11 | 停止键 | **仍两颗**（忙时排队要发、也要能停）：停止是 48×36 红底方块图标（`bg-destructive`）✅ |
| 12 | token 环形 | 不做（§3.5） |
| 13 | 推理强度球 | 保留在模型面板里（按钮组） |
| 14 | 快捷输入 | 一排文字芯片（桌面端是图标 + 弹层），记小差异 |
| 15 | 图片缩略 | 64×64 / 圆角 8 / 1px 描边；移除键 18 圆形 `bg-overlay` + 白 ✕，**悬停或聚焦才出现**（`group-hover`）✅（B11：整条搬进容器内） |
| 16 | 波浪字 | `WorkingIndicator`：输入区上方绝对定位、逐字 `keyframes`（700ms / 错开 80ms）✅ |
| 17 | 底部提示 | 11pt 居中 ✅（未变） |
| 18 | 拖拽文件 | ✅（B7：路径读走原生 `attach_image_path`） |
| 19 | 输入区可拖高 | 不做（§5 第 4 条） |

### 2.2 B11：样式对齐（2026-12）

B5 把结构与尺寸换成了桌面端的，但**颜色与细节还是另一样** —— 「两个输入框放一起能一眼看出不是同一个应用」，
就出在下面这几条。全部照 `input/style.scss` 落地：

| # | 项 | 桌面端真值 | B11 前的 nsh | 现在 |
|---|---|---|---|---|
| 1 | 容器描边 | `1px solid var(--border-color)`，**静止态就看得见** | `borderColor: 'transparent'`（只在聚焦时出现） | `color('border')` 常驻 |
| 2 | 悬停态 | `:focus-within, &:hover` 同形（底变白 + 主色描边） | 只有 focus-within | 加 `hoverStyle`（同值） |
| 3 | 宽度 | 满宽（外层 `padding: 0 10 6`，无封顶） | `maxWidth: 900` + 居中 | 满宽（列表也是满宽，窄一条会看着像另一列） |
| 4 | 文本域内距 | `padding: 6px 0`（**左右 0**，缩进靠容器左 12） | `plain` 档给 `paddingHorizontal: 6` → 文字左距 18 | 0 → 文字左距 12 |
| 5 | 文本域行高 | `line-height: 1.5`（14 → 21） | 没写（跟框架默认） | `plain` 档 `lineHeightOf(base, 1.5)` |
| 6 | 静止高 | 67 | 68 | 67 |
| 7 | 图片按钮 | `.image-btn`：28×28 / 圆角 6 / **1px 描边** / 白底 / 图标 15；有图时主色描边 + 底 `active-bg` + 右上角数量角标；hover 底 `hover-bg` + 主色描边 | `IconButton`（无描边、悬停只是灰底、图标是 `add`，没有角标） | 新局部组件 `AttachButton`（图标 `image`） |
| 8 | 图片缩略条位置 | `.input-wrapper .image-preview-strip`（容器**内**第一个孩子，`padding: 4px 0`） | 容器**外**上方一排 | 容器内、`paddingVertical: 4` |
| 9 | 工具条右侧间距 | `.input-right { gap: 12 }`（左侧 `.input-toolbar` 是 `gap: 8`） | 全行 `gap: 8` | 内层 `gap: 12` |
| 10 | 发送键底 | `var(--accent-color)` = `--primary` | `bg-primary-fill`（= 桌面的 `--btn-bg-primary`，暗色下深一截） | `bg-primary` |
| 11 | 底部提示间距 | `.input-hint { margin-top: 4 }` | 外层 `gap: 4` 已给 | 不叠（加了就变 8） |
| 12 | 模型切换入口 | `.model-switcher-trigger` 在 `.input-toolbar` 里（图片按钮之后）：内距 `5 8 5 6` / 圆角 6 / 1px 描边 / 「Provider 小字 + 模型名 + 箭头 10」/ 封顶 220 | 在主区**工具栏**（`Button outline sm`，只有模型名，与搜索 / 压缩 / 设置挤在一排） | 搬进工具条左侧（`ModelButton`），主区那颗删掉 |

两条仍然不一样、且不改的：

1. **停止键是独立一颗**（桌面端是同一颗变红 + 图标 26）：本端忙时还要能「排队发送」，两颗都是真实动作（§3.4）；
2. **快捷输入是容器外一排芯片**（桌面端是工具条右侧一颗图标按钮 + 弹层）：那一颗要新建一个浮层，
   而芯片本身更直接（点一下就把模板填进去），记小差异；
3. **点模型按钮开的是主区那块模型面板**（桌面端是向上弹的 dropdown）：功能一致、形式不同 ——
   本端的模型面板要两个 tab（模型 / Provider）且内容多，塞进一个 220 宽的浮层会变成另一个小页面。

> 真机核验：`src/dev/shots.test.tsx` 新增 `composer-image`（缩略条在容器内 / 「+」角标 / 描边都看得到），
> `src/dev/host-attach.test.tsx` 补 `id:host-image-count` 一条断言（角标真的挂上了）。

---

## 3. 落地方案

> **B5 已全落地**：本节三条（容器行→列 / 高度 / 发送停止键）都已照下面的数落地，实现与此处的方案一致，
> 差别只有三处（都是实现时才发现的具体写法）：
> ① 发送 / 停止用 **`View` 而不是 `Button`**（`Button` 没有「纯图标、固定 48×36」这个档，硬用要穿三个覆盖参数）；
> ② 聚焦态用 `focusWithinStyle`（原生状态样式），**不进 signal**；
> ③ 空输入时发送键 `opacity: 0.5` 且 `onPress` 为 `undefined`（不是「点了报错」）。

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

### 3.5 token 环形进度（不做）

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

## 4. 「AI 正在…」波浪字（✅ 已落地）

**落地形态（代码事实）**：`composer.tsx` 的 `WorkingIndicator` + `WaveChar`。

- 绝对定位在容器上方（`top: -8`，等价于桌面端「容器上边距 10 里的 −18」）；`pointerEvents: 'none'` 写在 **`style` 里**
  （它是 `ViewStyle` 的字段；写成外层属性类型不过，写成 `pointer-events` 会被静默丢掉 —— 两种错法都是「整窗忽然点不动」）；
- 每个字一条 `keyframes`（`ui/motion.ts` 的 `WAVE_KEYFRAMES` + `waveTiming(index)`，相位 80ms），减动效时不动、字仍在；
- 文案超过 24 字降级成静态 + 省略号；
- **from footer to overlay**：消息列表的 footer 不再画那一行 —— 它会跟着列表滚出视野。

三个「必须先确认」都有了答案：`keyframes` 有 `delay`（`KeyframeTiming.delay`）；
`pointerEvents` 必须写进 `style`；24 个字 24 个动画值在无头里无压力（真窗口 CPU 未测，进 DESIGN 的验缺口）。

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

### 第 3 条 · 拖拽文件进输入区（✅ B7 已做）

桌面端有 `drag-over` 虚线框 + 高亮，nsh 端现在一样：输入容器上挂
`onFileDragEnter` / `onFileDragLeave` / `onFileDrop`，拖进来时里层一层 **2px `dashed` 主色** 的
绝对定位遮罩（`testID="host-drop-hint"`，`pointerEvents: 'none'` 所以不吃点击、也不让内容跳 1pt）。

两条入口共用一个函数（`composer.tsx::addPaths`）：

| 入口 | 平台给什么 | 字节从哪来 |
|---|---|---|
| 拖拽 `onFileDrop` | 只有 `uris` + `mimeTypes`（文档：**别处 `files` 是空的**，只有 Web 有内容） | 原生模块 `attach_image_path` 按路径读 |
| 粘贴文件管理器复制的文件（`onPaste.uris`） | 同上 | 同上 |
| 粘贴截图 / 网页图（`onPaste.files`） | `File[]`，自带字节 | `File.arrayBuffer()` |

⚠️ **读文件必须走原生模块**：JS 侧的 `fs/promises.readFile` 在任何宿主都要过 `capabilities.fs.read`，
`nsh test`（无头与 `--target windows` 都一样）**直接拒**；而 `nsh.json` 没写 `capabilities` 段的打包产物
默认全允许（[sandbox-and-capabilities](https://nsh.dev/docs/sandbox-and-capabilities.md)）。
把读文件放 Rust 侧（`attach_image_path`，只读用户拖进来 / 粘进来的那一个路径、扩展名白名单仍是图片）
既不用给整个 app 开一个读根，也让这条链在测试宿主里能真跑通。

非图片整批跳过但**报一次名**（`copy.hostDropNotImage`）：拖 5 个文件只要其中 3 张图时，
剩下 2 张不能静默消失。

### 第 4 条 · 输入区可拖高

桌面端顶部有 12px 的拖拽带（`row-resize`，悬停显示三点握柄）。

nsh 端是「自动长高到 200 上限」。**不做手动拖高**：
自动长高已经覆盖 99% 场景，加拖拽带要处理「拖高后与自动长高的冲突」。记小差异。

### 第 5 条 · 语音输入

桌面端有录音按钮（`voice-wave` / `voice-pulse` 两个动画）。**nsh 无麦克风 API**。C 类。

### 第 6 条 · @ 路径补全

桌面端有 `path-autocomplete`（11 KB + `pathAutoUp` 动画）。需要「工作区文件列表」→ C 类。

---

## 6. DoD 七问

| # | 问题 | 代码事实 |
|---|---|---|
| 1 | **圆角** | 容器 `RADIUS_XL`=12；图片缩略 `RADIUS_MD`=8；移除键 9（18 的一半）；发送 / 停止 8 |
| 2 | **字号** | 文本域 `font('base')`=14；提示 11；波浪字 `font('sm')`=12/600 |
| 3 | **间距** | 容器内距 `6 6 6 12`；`gap: 8`；工具条 `paddingTop: 6`；外层 `paddingHorizontal: 10` + `paddingBottom: 6` + 内部 `marginTop: 10`；图片条 `gap: 8` |
| 4 | **对齐** | 外层左内距 10（桌面端 `.chat-input` 的 `0 10px 6px`；消息列是 20，**两者本就不齐**——照桌面端）；发送键贴右内距 6 |
| 5 | **颜色** | 容器 `input` → 聚焦 `background` + 主色描边；发送 `primary-fill` + `primary-foreground`；停止 `destructive` + `destructive-foreground`；波浪字主色 |
| 6 | **状态** | ① 聚焦（底变白 + 主色描边，原生状态样式）；② 空输入发送键 `opacity 0.5` 且不可点；③ 运行中停止键出现；④ 有待发图图片条出现；⑤ 移除键悬停才显；⑥ 拖拽态一层 2px 虚线遮罩（B7） |
| 7 | **动效** | ① 波浪字 `WAVE_KEYFRAMES` 700ms / 逐字 `delay = index × 80ms` 无限；② 图片移除键 `opacity` 过渡 `DURATION.fast`(120ms)；③ 按钮按下缩放（`motion.press`） |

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
| 3 | 拖拽文件进输入区 | ✅ | B7（[§5 第 3 条](#第-3-条--拖拽文件进输入区-b7-已做)） |
| 4 | 语音输入 | 无 | 无麦克风 API（C 类） |
| 5 | @ 路径补全 | 无 | 无工作区文件列表（C 类） |
| 6 | 停止键红底 `#e74c3c` | `destructive` | 该值不是 token |
| 7 | ~~波浪字逐字错开 80ms~~ | **已对齐**（`keyframes` 有 `delay`，见 §4） | — |
| 8 | 发送与停止是同一颗按钮 | 两颗并排 | 本端有「忙时排队发送」，两颗都需要 |
| 9 | 输入容器 `min-width: clamp(40%, 700px, 100%)` | `maxWidth: 900` 居中 | 本端主区宽度由侧栏拖宽决定，固定下限会在窄窗上溢出 |
| 10 | 快捷输入是「一颗图标按钮 + 向上弹层」 | 一排文字芯片 | 弹层需要 Popover；芯片更直接 |
| 11 | 文本域 `line-height: 1.5` | 框架默认行高（`Input` 没有行高通道） | 只能等 nsh 加；行高差在 14pt 上约 1pt |
| 12 | 图片条 `max-height: 72` + 内部滚 | 不限高（`flexWrap` 换行，多张就多行） | 64×64 缩略图一行也只占 64：不封顶不会把消息区挤没 |
| 13 | 波浪字入场 0.18s ease-out | 无入场（直接出现，字在动就是信号） | 浮层挂载即开始循环，加入场要额外一条动画值 |
