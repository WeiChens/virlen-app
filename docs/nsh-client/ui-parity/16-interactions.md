# 16 · 待应答卡片（授权 / 选择 / 提问）

> **批**：B5（交互）· **落点**：`nsh/src/screens/interactions/{index,frame,card-*}.tsx`、`nsh/src/ui/button.tsx`
>
> **状态**：B5 已落地（2026-12）。尺寸与内部结构全部对齐桌面端行内卡（圆角 6 / 头 8 / 体 `0 10 8` /
> 真圆点选项 / 动作按钮 `xs` 档 22 高 / 「N 个待你回答」）。**位置已改**（B8）：对话面板里它进消息流
> footer（跟着正文滚，与桌面端同形），**其余四个面板里仍挂在工具栏之下**（两处都渲染，互斥）。
> 详 [§3.1](#31-位置从主区顶部移到消息流底部)。
>
> 待应答卡片是「AI 卡在等用户」的那块 —— 它是**唯一会拦住整轮对话**的界面元素。
> 桌面端把它做成了**极紧凑的行内卡**（挂在消息流底部，跟着滚），**不是弹窗**。
>
> nsh 端的卡片实现有两份历史：`screens/interactions/`（客端也用）与 `screens/host/interactions.tsx`。
> 形状上是「一张 `Card variant="flat"`」，比桌面端的行内卡大得多。

---

## 1. 桌面端真值

出处：`src/ui/pages/chat/components/inline-interactions/style.scss`（367 行）+ `index.tsx`（11 KB）。

### 1.1 位置与容器

```
/* 挂在消息滚动内容的**最底部**（ChatMessageList 的 footer），跟着对话一起滚
   —— 不是悬浮面板，所以没有边框容器 / 底色，只有每张卡自己的外框。 */
.inline-interactions {
  display: flex; flex-direction: column; gap: 6px;
  padding: 4px 20px 14px;              /* 与消息列对齐（.message-bubble 的左右内距 20） */
}

.inline-interactions-count {            /* 「N 个待你回答」只在 ≥2 张时出现 */
  font-size: var(--font-size-xs);      /* 11 */
  line-height: 1.45;
  color: var(--text-secondary);
}
```

| 项 | 真值 |
|---|---|
| 位置 | 消息列表 **footer**（跟着滚） |
| 外距 | `padding: 4px 20px 14px`（左右与消息列对齐） |
| 卡间距 | `gap: 6` |
| 多张时 | 顶部一行「N 个待你回答」（11px 次要色） |

### 1.2 卡片外框

```
.inline-interaction-card {
  border: 1px solid var(--border-color);
  border-radius: 6px;                  /* ← 6，很小 */
  background: var(--bg-secondary);     /* #f7f7f8 / #181825 */
  overflow: hidden;
  max-width: 100%;
  min-width: min(100%, 400px);
  width: fit-content;
  margin-left: 10px;                   /* 相对 20 的内距再右移 10 → 左缘 30 */
  &.is-auth.is-dangerous {
    border-left-color: var(--color-error);
  }
}
```

> 注释原文：「尺寸按「对话尾巴」设计：`sm` 级正文字、一行一个动作，展开一张也只占 3~4 行。」

| 项 | 真值 |
|---|---|
| 圆角 | **6** |
| 描边 | 1px `border-color`（高危时**左边**变红） |
| 底色 | `bg-secondary`（`#f7f7f8` / `#181825`） |
| 左缘 | 20（容器内距）+ 10 = **30** |
| 最小宽 | `min(100%, 400px)` |
| 宽 | `fit-content` |

### 1.3 卡头

```
.inline-interaction-head {
  display: flex; align-items: center; gap: 6px;
  padding: 8px;
  line-height: 1.6;
}

.inline-interaction-badge {            /* 类型徽标：「授权」/「选择」/「提问」 */
  flex: none;
  padding: 0 .55em; border-radius: .36em;
  font-size: var(--font-size-xs);      /* 11 */
  background: var(--tag-bg);           /* #e8e8ed */
  color: var(--accent-color);
  &.is-auth { background: rgba(245,158,11,.16); color: var(--accent-warn); }
}

.inline-interaction-summary {          /* 一句话摘要 */
  flex: 1; min-width: 0;
  font-size: var(--font-size-md);      /* 13 */
  color: var(--text-primary);
  省略号
}

.inline-interaction-perm {             /* 权限 key */
  flex: none;
  font-size: var(--font-size-xs);      /* 11 */
  color: var(--text-secondary);
}

.inline-interaction-toggle {           /* 展开/收起键：1.8em × 自身字号 = 18px */
  flex: none; width: 1.8em; height: 1.8em;
  border-radius: 4px; background: transparent;
  font-size: var(--font-size-2xs);     /* 10 */
  color: var(--text-secondary);
  &:hover { background: var(--hover-bg); color: var(--text-primary); }
}
```

| 元素 | 真值 |
|---|---|
| 卡头内距 | **8** |
| 卡头 gap | 6 |
| 类型徽标 | 11px，`0.36em` 圆角，`--tag-bg` 底（授权是琥珀 16%） |
| 摘要 | **13**（`md`）主文字色，占满剩余 |
| 权限 key | 11 次要色，靠右 |
| 展开键 | **18×18**（`1.8em` 挂 10px 字号） |

### 1.4 卡体

```
.inline-interaction-body { padding: 0 10px 8px; }

.inline-interaction-question {         /* 问题全文 */
  margin-bottom: 5px;
  font-size: var(--font-size-sm);      /* 12 */
  line-height: 1.45;
  color: var(--text-primary);
  max-height: 5.8em; overflow-y: auto; /* 超 4 行内部滚 */
}

.inline-interaction-options { display: flex; flex-direction: column; gap: 3px; }

.inline-interaction-option {
  display: flex; align-items: center; gap: 6px;
  width: 100%; padding: 3px 6px;
  border: 1px solid transparent; border-radius: 6px;
  background: transparent;
  font-size: var(--font-size-sm);      /* 12 */
  line-height: 1.5;
  &:hover { background: var(--hover-bg); }
  &.is-on {                            /* 选中 */
    border-color: var(--accent-color);
    background: color-mix(in srgb, var(--accent-color) 12%, transparent);
  }
}

.inline-interaction-mark {             /* 单选圆 / 多选方：1.3em @ 2xs = 13px */
  width: 1.3em; height: 1.3em;
  border: 1.5px solid var(--border-color);
  border-radius: 50%;                  /* 多选 3px */
  font-size: var(--font-size-2xs);
  color: var(--primary-fg);
  .is-on & { border-color: var(--accent-color); background: var(--accent-color); }
}

.inline-interaction-input {            /* 自定义回复 */
  width: 100%; margin-top: 4px;
  padding: 3px 8px;
  border: 1px solid var(--border-color); border-radius: 6px;
  background: var(--bg-primary);
  font-size: var(--font-size-sm);      /* 12 */
  &:focus { border-color: var(--accent-color); }
}
```

⚠️ **没有「用 ✓ 字符标记选中」，而是用一个真圆点 / 方框**（`.inline-interaction-mark`）。
nsh 端一开始用的是 `✓ ${option}` 字符前缀，**B5 已改成真圆点 / 方框**（见 §3.3）。

### 1.5 动作行

```
.inline-interaction-actions {
  display: flex; align-items: center; gap: 6px;
  margin-top: 6px;
  &.is-end { justify-content: flex-end; }
}

.inline-interaction-btn {
  min-height: 1.85em;                  /* 22px @ 12 字号 */
  padding: 2px 10px;
  border: 1px solid var(--border-color); border-radius: 6px;
  background: var(--bg-primary);
  font-size: var(--font-size-sm);      /* 12 */
  white-space: nowrap;
  &:hover { background: var(--hover-bg); }

  &.is-ghost   { border-color: transparent; background: transparent;
                 color: var(--text-secondary); margin-right: auto; }
  &.is-primary { border-color: transparent; background: var(--accent-color);
                 color: var(--primary-fg); }
  &:disabled  { opacity: .5; }
}
```

| 元素 | 真值 |
|---|---|
| 动作行 | `gap: 6`，`margin-top: 6` |
| 按钮 | 高 **22**（`1.85em`）、内距 `2 10`、圆角 6、字号 **12** |
| 左侧「幽灵」按钮（暂存 / 不回答） | 透明底、次要色、`margin-right: auto`（推到最左） |
| 主按钮 | 主色底、无描边 |

### 1.6 授权卡的专属部分

```
.inline-auth {
  display: flex; flex-direction: column; gap: 6px;
  .inline-interaction-actions { margin-top: 0; }    /* 段间距由 gap 给 */
}

.inline-auth-note {                    /* AI 的操作说明 */
  font-size: var(--font-size-sm);      /* 12 */
  line-height: 1.5;
  color: var(--text-secondary);
  overflow-wrap: anywhere;
}

.inline-auth-hint {                    /* 风险 / 脱壳提示 */
  display: flex; gap: 5px;
  padding: 4px 8px;
  border-left: 3px solid var(--accent-warn);        /* 琥珀左竖条 */
  border-radius: 0 6px 6px 0;
  background: color-mix(in srgb, var(--accent-warn) 12%, transparent);
  font-size: var(--font-size-xs);      /* 11 */
  line-height: 1.45;
  white-space: pre-line;
  &.is-dangerous { border-left-color: var(--color-error);
                   background: color-mix(in srgb, var(--color-error) 12%, transparent); }
}

.inline-auth-code {                    /* 待执行内容（命令 / 脚本） */
  border: 1px solid var(--border-color); border-radius: 8px;
  overflow: hidden;
  background: var(--code-body-bg);     /* #282c34 */
}
.inline-auth-code-head {               /* 工具头（脚本类才有） */
  padding: 3px 10px;
  background: var(--code-header-bg); color: var(--code-header-color);
  font-size: var(--font-size-xs);
}
```

**层级（作者注释原文）**：
> 「弹窗正文的层级是「大标题 → 引文块 → 满宽按钮」，缩一档只会得到一个小号弹窗；
> 卡片按「说明 → 警示 → 待执行内容 → 动作」重排，权限名留在卡片头。」

### 1.7 与 nsh 端的一个根本差异

nsh 端**有两条渲染路径**：

1. **全局卡**（`screens/host/interactions.tsx`，在主区顶部 `store.interactions()` 里）—— 现在用的；
2. **客端/行内卡**（`screens/interactions/card-*.tsx`）—— 客端（手机连电脑）用。

**桌面端只有「行内」一种**（挂在消息流底部，跟着滚）。

⚠️ 这是本篇**最重要的结构差异**：nsh 端的卡片挂在**主区顶部**（工具栏下方），
不跟消息滚，于是「AI 卡在等什么」与「上文说到哪」被切开了。

---

## 2. NSH 端现状与差距

`card-authorization.tsx`（196 行）+ `card-choice.tsx`（121 行）：

```tsx
<View style={{ margin: 12 }}>
  <Card variant="flat" animateIn={true}>
    <View style={{ gap: 8 }}>
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
        <Text class="text-xs text-muted-foreground">{headline().label}</Text>
        {high() ? <Badge label={copy.interactionHighRisk} variant="danger" /> : null}
        …
      </View>
      …
      <Card variant={selected ? 'selected' : 'option'} padding="sm" onPress={…}>
        <Text>{selected ? `✓ ${option}` : option}</Text>
      </Card>
      …
      <Button label={…} size="sm" variant="secondary" />
    </View>
  </Card>
</View>
```

| # | 项 | 桌面端 | NSH 端 | 处理 |
|---|---|---|---|---|
| 1 | **位置** | 消息流 footer（跟着滚） | **主区顶部**（工具栏下方，不滚） | ★ 见 §3.1 |
| 2 | 卡外距 | `padding: 4 20 14` + 卡 `margin-left: 10` | `margin: 12` | 改 |
| 3 | 卡圆角 | **6** | `RADIUS` = 10 | 改 |
| 4 | 卡底色 | `bg-secondary` | `card` | 改 |
| 5 | 卡宽 | `fit-content` + `min-width: min(100%, 400)` | 撑满 | 改 |
| 6 | 卡头内距 | 8 | `Card` 默认 `padding: 12` | 改（`padding="sm"` = 8） |
| 7 | 类型徽标 | 11px / 圆角 `0.36em` / `--tag-bg` 底 / 主色字 | `Text text-xs text-muted-foreground`（**8px ?**） | 改 |
| 8 | 摘要 | 13px 主文字色 | `Text class="text-foreground"`（默认 14） | 改 13 |
| 9 | 卡体 | `padding: 0 10 8` | 由 `Card` 的 `padding` 统一 | 改（内距要分开） |
| 10 | 问题 | 12px / 行高 1.45 / 最大 4 行滚 | `Text` 无行高约束 | 改 |
| 11 | **选项** | 圆点/方框 + 12px + `padding: 3 6` + 选中：描边主色 + 主色 12% 底 | **`Card variant="option"/"selected"` + `✓ ` 字符** | ★ 见 §3.3 |
| 12 | 自定义回复 | 12px / `padding: 3 8` / 圆角 6 | `TextField`（14px / minHeight 36） | 改 |
| 13 | 动作按钮 | 高 **22** / 内距 `2 10` / 圆角 6 / 12px | `Button size="sm"`（高 28 / 12px） | 改 |
| 14 | 幽灵按钮（暂存） | 透明底 + `margin-right: auto` | `Button variant="ghost"` | 改（推左） |
| 15 | 授权：说明 / 警示 / 待执行内容 | 三段，各有样式 | 部分有（`hint` / `meta`） | 见 §3.4 |
| 16 | 「N 个待你回答」 | ≥2 张时出现 | 无 | 加 |
| 17 | 入场动画 | 无（在 footer 里，跟着列表） | `animateIn={true}`（淡入 + 上移 6pt） | 保留 ✅ |

### 2.1 逐项落地结果（B5，2026-12）

| # | 项 | 结果（代码事实） |
|---|---|---|
| 1 | 位置 | **改**（B8）：对话面板进消息流 footer；其余四面板仍常驻工具栏之下，见 §3.1 |
| 2 | 卡外距 | 外层 `paddingLeft: 20, paddingTop: 4`；卡 `marginLeft/Right: 10`（左缘 **30**）、`marginBottom: 6` ✅ |
| 3 | 卡圆角 | `CARD_RADIUS = 6`（`frame.tsx`）✅ |
| 4 | 卡底 | `class="bg-secondary"`（`#f7f7f8` / `#181825`）✅ |
| 5 | 卡宽 | `alignSelf: 'flex-start'`（不写就会被拉伸）+ `minWidth: 320` + `maxWidth: '100%'` ✅ |
| 6 | 卡头 | `InteractionHead`：`padding: 8` / `gap: 6` ✅ |
| 7 | 类型徽标 | 11pt / 圆角 4 / 授权走 `bg-warning-soft` + `text-warning-strong`，其余 `bg-muted` + 主色 ✅ |
| 8 | 摘要 | `font('md')` = **13** + `numberOfLines: 1` ✅ |
| 9 | 卡体 | `InteractionBody`：`paddingLeft/Right: 10` + `paddingBottom: 8` + `gap: 6` ✅ |
| 10 | 问题 | 12pt / 行高 17（≈1.45）/ `numberOfLines: 4` ✅ |
| 11 | 选项 | **真圆点 / 方框**：13×13、描边 1.5、选中填主色 + 白勾（9）；行 `padding 3 6` / 圆角 6 / 选中描边主色 + `bg-primary-soft` ✅ |
| 12 | 自定义回复 | `TextField variant="plain"`，`minHeight 26` / `maxHeight 96`（字号仍 14，见 §6 第 9 条）⚠️ |
| 13 | 动作按钮 | `size="xs"`（高 22 / 内距 10 / 圆角 6 / 12pt）✅ |
| 14 | 幽灵按钮 | 暂存 `variant="ghost"` + 中间 `flex: 1` 占位（主按钮推右）✅ |
| 15 | 授权三段 | 说明 12/1.5 → 警示条（左 3pt + 软底 + 图标 13）→ 深底代码块 → 动作；权限 key 进卡头 ✅ |
| 16 | 「N 个待你回答」 | `store.interactions().length > 1` 时在卡上方给一行 11pt ✅ |
| 17 | 入场动画 | 卡外框不再用 `Card`（`animateIn` 随之消失）：它在顶部常驻，不是「浮出来」的东西 ⚠️ |

---

## 3. 落地方案

### 3.1 位置：从「主区顶部」移到「消息流底部」（✅ B8 已落地，两处都渲染）

**旧取舍**（B5，当时没改）：`screens/host/interactions.tsx` 的文件头写的是刻意取舍 ——
「AI 就卡在它上面等 —— 用户去翻了一眼模型清单，回来还得能接着答」；移进 `List` 的 footer 后，切到检索 /
模型 / 压缩 / 工作目录四个面板时就看不到待应答卡了。

**B8 的做法：两侧都要，靠 `panel()` 互斥**（[20](20-roadmap.md) 第 16 条选的就是这一侧）：

| 面板 | 位置 | 理由 |
|---|---|---|
| 对话 | `HostMessages` 的 `List.footer` | 与桌面端同形：「AI 卡在等什么」与「上文说到哪」在同一屏 |
| 检索 / 模型 / 压缩 / 工作目录 | 工具栏之下（原位置） | 那几个面板**没有消息流**可挂，而卡不能因为换面板就丢 |

落地细节（两个都不是多余的）：

- **footer 传的是元素不是函数**（`footer={<InteractionsFooter store={store} />}`）：`ListSlot` 两种都收，
  但传函数意味着由 `List` 决定什么时候重造——而 `InteractionCards` 的选中项 / 展开态存在
  它自己的 signal 里，重造就丢。传元素时元素在 `HostMessages` 的 body 里建一次（那里不读
  `interactions`），组件实例就稳。
- **里面用 `<If when=…}>` 而不是 `{cond() ? … : null}`**：后者值一变就**整块重插**，
  新卡到达时会把「刚选的选项」抹掉；`If` 只在这一格真翻的时候换分支。
- 外寑 `paddingHorizontal: 20` + 卡自己 `marginLeft: 10` → 左缘 **30**（桌面端同值）；
  「N 个待你回答」那行的左内距改由外寑给（以前自带 20，叠出 40）。

⚠️ 一个后果（与桌面端一致）：用户上翻看历史时卡在视口之外 —— 侧栏的琥珀点仍是「别处有待回答」的出口（`08 §8.24`）。

改法（已落地）：`HostInteractionCards` 进 `HostMessages` 的 `List.footer`，而 `index.tsx` 里那块
只在 `panel() !== 'chat'` 时渲染。

```tsx
// messages.tsx：单独一个组件，消息流本体不读 `interactions`
function InteractionsFooter(props: { store: HostStore }) {
  return (
    <If when={props.store.interactions().length > 0}>
      <View style={{ paddingHorizontal: 20, paddingTop: 4, paddingBottom: 8 }}>
        <HostInteractionCards store={props.store} />
      </View>
    </If>
  )
}
// … footer={<InteractionsFooter store={store} />}
```

⚠️ 两个都不能改成「顺手」写法：传函数会在每次列表重算时重造卡片（选中项丢），
`{cond() ? … : null}` 会在新卡到达时整块重插（选中项也丢）。

→ 侧栏的琥珀点仍作「别处有待回答」的出口。

### 3.2 卡片尺寸

统一改成桌面端的值：

| 项 | 值 |
|---|---|
| 外距 | `padding: 4px 20px 14px`（在 footer 里） |
| 卡与卡 | `gap: 6` |
| 卡圆角 | **6** |
| 卡描边 | 1px `border` |
| 卡底 | `secondary`（`#f7f7f8` / `#181825`） |
| 卡宽 | `width: 'fit-content'`、`minWidth: Math.min(400, …)` |
| 卡左缘 | 20 + 10 = **30** |
| 卡头 | `padding: 8`、`gap: 6` |
| 卡体 | `padding: 0 10px 8px` |

⚠️ **`Card` 控件的 `padding` 只有 `none/sm/md` 三档**（0/8/12），而这张卡需要「头 8 / 体 `0 10 8`」。
→ **不要用 `Card`**，直接写 `View`（这张卡的内距结构与 `Card` 的「四边统一」不同）。

或者给 `Card` 加一个 `padding="split"` 之类的变体 —— 但只有这一处用，不值得。
**建议在 `screens/interactions/` 里写一个 `InteractionFrame` 组件**，把外框统一。

### 3.3 选项：字符 ✓ → 真圆点 / 方框（✅ 已落地）

```tsx
<View
  style={{
    flexDirection: 'row', alignItems: 'center', gap: 6,
    paddingHorizontal: 6, paddingVertical: 3,
    borderRadius: 6,
    borderWidth: 1,
    borderColor: color(on() ? 'primary' : 'transparent'),
    backgroundColor: on() ? /* primary 12% */ : 'transparent',
  }}
  hoverStyle={{ backgroundColor: color(on() ? /* primary 12% */ : 'accent') }}
  onPress={() => toggle(option)}
>
  <View style={{
    width: 13, height: 13,                    // 1.3em @ 10px
    borderWidth: 1.5,
    borderColor: color(on() ? 'primary' : 'border'),
    borderRadius: multi() ? 3 : 7,            // 方 / 圆
    backgroundColor: on() ? color('primary') : 'transparent',
    alignItems: 'center', justifyContent: 'center',
  }}>
    {on() ? <Icon name="check" size={9} color={color('primary-foreground')} /> : null}
  </View>
  <Text class="text-foreground" style={{ fontSize: font('sm'), flexShrink: 1 }}>{option}</Text>
</View>
```

⚠️ **`primary` 12% 半透明的底**：nsh 的 `theme.json` 能不能写 `color-mix`？**能**（dark 块里已在用）。
→ 在 `theme.json` 加一个 `primary-soft-strong`（`color-mix(in srgb, #4f46e5 12%, transparent)`），
而不是在 JSX 里拼。

### 3.4 授权卡的三段

按桌面端的层级「说明 → 警示 → 待执行内容 → 动作」：

```tsx
{/* 1. 说明（AI 为什么这么做） */}
<Text class="text-muted-foreground" style={{ fontSize: font('sm'), lineHeight: 1.5 }}>
  {dto().subTitle}
</Text>

{/* 2. 警示（风险 / 脱壳） */}
{hasHint() ? (
  <View style={{
    flexDirection: 'row', gap: 5,
    paddingHorizontal: 8, paddingVertical: 4,
    borderLeftWidth: 3, borderLeftColor: color(dangerous() ? 'destructive' : 'warning'),
    borderRadius: 0,
    borderTopRightRadius: 6, borderBottomRightRadius: 6,
    backgroundColor: color(dangerous() ? 'destructive-soft' : 'warning-soft'),
  }}>
    <Icon name="alert" size={13} color={color(dangerous() ? 'destructive' : 'warning')} />
    <Text style={{ fontSize: font('xs'), lineHeight: 1.45, flex: 1 }}>{hintText()}</Text>
  </View>
) : null}

{/* 3. 待执行内容（命令 / 脚本）：等宽 + 深底 */}
<View style={{
  borderWidth: 1, borderColor: color('border'), borderRadius: 8,
  backgroundColor: color('code'),            // 或一个 code-body token
  paddingHorizontal: 10, paddingVertical: 8,
}}>
  <Text style={{ fontFamily: MONO_FONT, fontSize: font('xs'), color: color('code-foreground') }}>
    {commandText()}
  </Text>
</View>

{/* 4. 动作 */}
<View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
  …
</View>
```

⚠️ 桌面端「待执行内容」是 **Monaco**（`--code-body-bg = #282c34` + 语法高亮）。
nsh 端没有 → 用等宽 `Text` + 一个中性底（`code` token 就是 `#e8e8ed` / `#45475a`，
那是**行内代码**的底，不是整块代码的底）。
→ 用 [02 §4 第 4 条](02-tokens.md) 的讨论：若 `theme.json` 加 `code-block`（`#282c34` 两档同值），用它；
否则用 `muted`。记小差异。

### 3.5 高危的二次确认

nsh 端现在的做法（`08 §8.27`）：**高风险默认折叠** → 点「允许」→ 展开确认面板（可勾选）→ 勾选后才出现可点的按钮。

桌面端的行内卡没有这层展开（它靠「折叠 + 危险色左边框」+ 桌面端的弹窗授权）。

→ **保留 nsh 的做法**（更安全）。记小差异（「多一层确认」）。

### 3.6 动作按钮尺寸（✅ 已落地：`Button` 加了 `size="xs"`）

桌面端高 22、内距 `2 10`、圆角 6、字号 12。
nsh 的 `Button size="sm"` 是 高 28、内距 10、圆角 `RADIUS`(10)、字号 12。

> ⚠️ 「高 28 vs 22」在卡里差别很大：一张卡有 2–3 颗按钮，22 是三行卡的高度内的合适尺寸。

→ 给 `Button` 加一个 `size="xs"`（高 22 / 内距 8 / 圆角 6 / 字号 12）。**控件层加档位，不要在页面里重设。**
（已落地：`ui/button.tsx` 的 `SIZE.xs`，圆角取 `RADIUS_SM`）

---

## 4. 不做的项与理由

### 第 1 条 · 弹窗式授权（`modals/authorization.tsx`）

桌面端**同时有**行内卡与弹窗两种形态（弹窗用于「高风险 + 需要专注」的场景）。

nsh 端只有一种（现在是全局卡，改完是行内卡）。

→ 保留一种。记小差异。

### 第 2 条 · Monaco 显示待执行命令

C 类。见 §3.4。

### 第 3 条 · 「转移到新对话」

桌面端摘要消息的右键有这个。与待应答卡无关。→ [20](20-roadmap.md)。

---

## 5. DoD 七问

| # | 问题 | 代码事实 |
|---|---|---|
| 1 | **圆角** | 卡 `CARD_RADIUS`=6；选项行 6；勾选标记 6.5（圆）/ 3（方）；按钮 6（`SIZE.xs`）；徽标 4 |
| 2 | **字号** | 徽标 11；摘要 13；权限 key 11；问题 12 / 行高 17；选项 12；按钮 12；计数 11；警示 11 |
| 3 | **间距** | 外层 `paddingLeft 20 / paddingTop 4`；卡 `marginL/R 10` + `marginBottom 6`；头 `padding 8` / `gap 6`；体 `padding 0 10 8` / `gap 6`；选项 `3 6`；动作行 `gap 6` / `marginTop 6` |
| 4 | **对齐** | 卡左缘 **30**（20 + 10）；卡头一行（徽标 / 状态标 / 摘要 flex / 权限 key / 展开键 18）；动作行「拒绝」左、「暂存」中、「主按钮」右 |
| 5 | **颜色** | 卡 `bg-secondary`；徽标（授权 `bg-warning-soft` + `text-warning-strong`）；选项选中（`primary` 描边 + `bg-primary-soft`）；警示条（`warning-soft` / `destructive-soft` + 左 3pt 竖条）；高危时**整卡描边转 `destructive`** |
| 6 | **状态** | ① 悬停（选项 / 展开键）；② 选中（真圆点 / 方框 + `accessibilityState.checked`）；③ 空回执时「提交」不是按钮；④ 提交中（换成「正在提交…」/ 保留文本）；⑤ 高危：折叠 → 展开 → 勾选 → 可点；⑥ 禁用项不自带透明度衰减 |
| 7 | **动效** | **无入场**（卡在主区顶部常驻，不是「浮出来」的东西）；选项 / 展开键的变色走 `hoverStyle`（无过渡：桌面端也是瞬时） |

**额外检查**：
- 造 3 张待应答卡：确认顶部出现「3 个待你回答」，且三张都能独立应答；
- 造一条超长命令（200 字符）：确认代码块内部滚 / 换行，不撑破卡；
- 造一张多选卡（5 个选项）：确认选项列表不高过一屏；
- **深浅两档**：卡底 `secondary` 在深色下（`#181825`）比页面底（`#1e1e2e`）**更暗** —— 确认卡「沉下去」而不是浮起来；
  → ✅ 2026-10：`dark-choice-card` 图 + 取样（卡 `#181825` / 页 `#1e1e2e`）确认就是沉下去的；
- 键盘：Tab 到选项、Space 选中、Enter 提交。

---

## 6. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 挂在消息流 footer（跟着滚） | **已对齐**（B8：对话面板进 footer；其余四面板仍常驻工具栏之下） | 那几个面板没有消息流可挂；两处互斥，不会出现两张卡 |
| 2 | 高中危靠「折叠 + 危险色边框」 | 高危走二次确认（展开 + 勾选） | nsh 的做法更安全 |
| 3 | 待执行内容是 Monaco | `TextView` 的 Markdown 代码块（深底、可复制） | 无 Monaco |
| 4 | 选项用真圆点 / 方框 | **已对齐** | — |
| 5 | 按钮高 22 | **已对齐**（`size="xs"`） | — |
| 6 | 行内卡无入场动画 | **也无**（外框从 `Card` 改成了 `View`，`animateIn` 随之消失） | 常驻卡不是突发出现的 |
| 7 | 另有弹窗式授权 | 只有一种形态 | 保留一种 |
| 8 | `1.3em` / `1.85em` / `1.8em` 等 em 尺寸 | 显式 px | nsh 的继承链不同，用显式值（[03 §1.1](03-typography.md)） |
| 9 | 卡内输入框 12pt / 内距 `3 8` | `TextField` 是 14pt / 内距 `6 6` | `TextField` 没有 12pt 档；为这一处加一档不值（视觉差在 2pt 字号） |
| 10 | 选项选中底是 `primary 12%` | `bg-primary-soft`（主题里已有的浅主色底） | 不新增 token；深浅两档都已存在对应值 |
