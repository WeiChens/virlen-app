# 16 · 待应答卡片（授权 / 选择 / 提问）

> **批**：B5（交互）· **落点**：`nsh/src/screens/interactions/card-authorization.tsx` / `card-choice.tsx`、`nsh/src/ui/card.tsx`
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
nsh 端用的是 `✓ ${option}` 字符前缀。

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

---

## 3. 落地方案

### 3.1 位置：从「主区顶部」移到「消息流底部」（★ 最重要）

**为什么改**：桌面端的理由写在注释里 ——「跟着对话一起滚 —— 不是悬浮面板」。
用户要看清「AI 要执行什么命令」，必须**同时看到上文**（为什么它要这么做）。
nsh 端把卡挂在工具栏下方，滚动的消息区被压缩，上下文一屏少了一半。

改法：把 `HostInteractionCards` 从 `index.tsx` 的工具栏下方移到 `HostMessages` 的
`List` 的 `footer`（与现在「正在工作」那一行同一个位置）。

```tsx
// messages.tsx 的 footer
footer={() => (
  <View>
    {store.interactions().length > 0 ? (
      <View style={{ paddingTop: 4, paddingBottom: 14, gap: 6 }}>
        {store.interactions().length > 1 ? (
          <Text class="text-muted-foreground" style={{ paddingHorizontal: 20, fontSize: 11 }}>
            {copy.interactionCount(store.interactions().length)}
          </Text>
        ) : null}
        <HostInteractionCards store={store} />
      </View>
    ) : null}
    {store.working() ? <View>…</View> : null}
  </View>
)}
```

⚠️ **一个副作用**：卡片不再「全局常驻」。如果用户在检索面板 / 模型面板，就看不到待应答卡。
桌面端在那种情况下也没有 —— 但桌面端的「其他会话有待应答」在侧栏有琥珀点（`08 §8.24` 已做）。

→ 保留侧栏的琥珀点作为「别处有待回答」的出口即可。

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

### 3.3 选项：字符 ✓ → 真圆点 / 方框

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

### 3.6 动作按钮尺寸

桌面端高 22、内距 `2 10`、圆角 6、字号 12。
nsh 的 `Button size="sm"` 是 高 28、内距 10、圆角 `RADIUS`(10)、字号 12。

> ⚠️ 「高 28 vs 22」在卡里差别很大：一张卡有 2–3 颗按钮，22 是三行卡的高度内的合适尺寸。

→ 给 `Button` 加一个 `size="xs"`（高 22 / 内距 8 / 圆角 6 / 字号 12）。**控件层加档位，不要在页面里重设。**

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

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | **圆角** | 卡 6；选项 6；勾选标记 7（圆）/ 3（方）；按钮 6；代码块 8 |
| 2 | **字号** | 类型徽标 11；摘要 13；问题 12 / 行高 1.45；选项 12；输入 12；按钮 12；计数 11 |
| 3 | **间距** | 外距 `4 20 14`；卡间 `gap: 6`；卡头 `padding: 8` / `gap: 6`；卡体 `padding: 0 10 8`；选项 `3 6`；动作行 `gap: 6` / `margin-top: 6` |
| 4 | **对齐** | 卡左缘 **30**（20 + 10）；卡头里徽标 / 摘要 / 权限 key / 展开键的水平排列；动作行里幽灵按钮靠左、主按钮靠右 |
| 5 | **颜色** | 卡底 `secondary`；徽标（授权琥珀 16% / 其他 `tag-bg`）；选项选中（主色描边 + 主色 12% 底）；警示条（琥珀 / 危险）；高危险左边框红 |
| 6 | **状态** | ① 悬停（选项 / 按钮）；② 选中；③ 禁用（空回执时提交键不可点）；④ **提交中**（按钮消失换成「正在提交…」）；⑤ 高危折叠 → 展开 → 勾选 → 可点；⑥ 焦点环 |
| 7 | **动效** | 入场（淡入 + 上移 6pt，120ms）—— 桌面端行内卡**没有**入场动画（在 footer 里跟着列表），nsh 有。**保留**（卡片出现是突发事件，给一个淡入更自然） |

**额外检查**：
- 造 3 张待应答卡：确认顶部出现「3 个待你回答」，且三张都能独立应答；
- 造一条超长命令（200 字符）：确认代码块内部滚 / 换行，不撑破卡；
- 造一张多选卡（5 个选项）：确认选项列表不高过一屏；
- **深浅两档**：卡底 `secondary` 在深色下（`#181825`）比页面底（`#1e1e2e`）**更暗** —— 确认卡「沉下去」而不是浮起来；
- 键盘：Tab 到选项、Space 选中、Enter 提交。

---

## 6. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 挂在消息流 footer | 现在在主区顶部（**建议改**） | §3.1 |
| 2 | 高中危靠「折叠 + 危险色边框」 | 高危走二次确认（展开 + 勾选） | nsh 的做法更安全 |
| 3 | 待执行内容是 Monaco | 等宽 `Text` | 无 Monaco |
| 4 | 选项用圆点/方框 | 现在用 `✓ ` 字符（建议改） | §3.3 |
| 5 | 按钮高 22 | 现在 28（建议加 `xs` 档） | §3.6 |
| 6 | 行内卡无入场动画 | 有（淡入 + 上移 120ms） | 卡片出现是突发事件，淡入更自然 |
| 7 | 另有弹窗式授权 | 只有一种形态 | 保留一种 |
| 8 | `1.3em` / `1.85em` / `1.8em` 等 em 尺寸 | 显式 px | nsh 的继承链不同，用显式值（[03 §1.1](03-typography.md)） |
