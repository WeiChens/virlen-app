# 03 · 字体与排版：10 档字号、字重、行高、字体族

> **批**：B1（地基）· **落点**：`nsh/theme.json`（若 nsh 支持字号 token）、`nsh/src/ui/tokens.ts`、各控件的 `fontSize`
>
> 桌面端有**一套十档字号令牌**，并且明确规定了「组件里不许再写 px 字号」。
> NSH 端目前只有 4 档（11 / 12 / 13 / 14）散落在各处，且大量内联 `fontSize: 13`。
>
> **这是「看着不一样」的第二大原因**（第一大是没有图标族，见 [06](06-icons.md)）。

---

## 1. 桌面端的字号体系

出处：`src/ui/styles/theme.scss:481-520`（`medium` 默认档）+ 三档缩放覆盖。

| 令牌 | medium | small | large | 典型用途 |
|---|---|---|---|---|
| `--font-size-2xs` | 10px | 9px | 11px | 工具卡折叠行正文、标签、微徽章、`kbd` |
| `--font-size-xs` | 11px | 10px | 12px | 时间戳、元信息、工具名、`action-btn` 图标旁字 |
| `--font-size-sm` | 12px | 11px | 13px | 次要文字、会话行标题、tab 标签、按钮（小） |
| `--font-size-md` | 13px | 12px | 14px | **设置页正文**、`custom-select`、`tool-call-expand-view` |
| `--font-size-base` | **14px** | 13px | 15px | **消息正文**、按钮（中）、输入框、面板标题 |
| `--font-size-lg` | 15px | 14px | 16px | 应用名（标题栏）、设置页分组标题 |
| `--font-size-xl` | 16px | 15px | 18px | 设置页 `section-title` |
| `--font-size-2xl` | 18px | 16px | 20px | 大标题（少用） |
| `--font-size-3xl` | 20px | 18px | 22px | 弹窗关闭键 `✕`（`min-width: 1em`） |
| `--font-size-4xl` | 22px | 20px | 24px | 欢迎页 `h2` |

**三档缩放**：`html[data-font-size='small'|'large']` 覆盖全部十档（不用改 px → rem）。
用户在设置里切「字体大小」，全站跟着变。

### 1.1 两条配套纪律（照抄过来）

1. **承字的盒子用 `em` 挂在字号上**，不写死 px。
   例：`.inline-interaction-toggle { width: 1.8em; height: 1.8em; font-size: var(--font-size-2xs) }`
   —— 字号调大时盒子跟着长，不把字裁掉。
   `.custom-select { min-height: 2.6em; font-size: var(--font-size-md) }` 同一思路（34px = 13 × 2.6）。
2. **相对行高**（`line-height: 1.5`），不写 px。
   写了 px 会随继承变成固定值，字号调大后被裁（`search-count` / `inline-interactions-count` 的注释都提过）。

### 1.2 行高真值

| 场景 | 行高 | 出处 |
|---|---|---|
| 消息正文（`.message-content`） | `1.6` | `message-bubble.scss:283` |
| Markdown 正文（`.markdown-renderer`） | `1.7` | `markdown-renderer.scss:3` |
| 思考正文（`.reasoning-text`） | `1.5` | `message-bubble.scss:169` |
| 计划 / 代码（`--code-line-height`） | `1.5` | `theme.scss` 兜底块 |
| 全局 `:root` | `1.5` | `App.css:8` |
| 标题（`md-h1..h4`） | `1.35` | `markdown-renderer.scss:29` |
| 常见 UI 文字（按钮、行标题） | `1.5`（继承 `:root`） | — |

---

## 2. NSH 端的现状

### 2.1 现在有哪几个字号

`nsh/src/` 里出现的 `fontSize` 值（人工清点）：

| 值 | 出现处 | 对应桌面端档位 |
|---|---|---|
| 11 | `Badge`、时间、元信息、`hostSearchMoreHint`、思考块用时 | `--font-size-xs` ✅ |
| 12 | 标题栏应用名、`Banner`、思考标题、`ReasoningBlock` 正文、状态行 | 混用 `sm`(12) 与 `base`(14) ⚠️ |
| 13 | 消息正文（部分）、菜单项、摘要卡、搜索命中、设置正文 | `--font-size-md` ✅ |
| 14 | 部分正文、面板标题、`EmptyState` | `--font-size-base` ✅ |
| 16 | `AppBar` 标题、面板标题 | `--font-size-xl` ✅ |
| 20 | 欢迎态 `appName` | `--font-size-3xl` ✅ |
| 56 | 欢迎态 logo（尺寸非字号） | — |

**问题不在值的个数，在「同一个值被用了两种语义」**：

- `12` 有时当「次要文字」（时间、元信息 → 应为 `xs` = 11），有时当「正文」（思考正文 → 应为 `sm` = 12），
  有时当「标题」（标题栏应用名 → 桌面端是 `base` = **14**）。
- 消息正文有 `13` 也有 `14` 两处（`Viewer`/`SummaryRow` 用 13，`Bubble` 用 14）。

### 2.2 关键偏差：消息正文

| | 桌面端 | NSH 端 | 差 |
|---|---|---|---|
| 消息正文 | `--font-size-base` = **14** | `Bubble` 的 `styles.root.fontSize = 14` | ✅ 对 |
| 正文行高 | `1.6` | 框架默认 | ⚠️ 待确认 |
| 思考正文 | `--font-size-sm` = **12**，行高 `1.5` | 12 / 18（写死 18） | ✅ 近似 |
| 思考标题 | `--font-size-sm` = 12，`fontWeight: 500` | 12 / 500 | ✅ 对 |
| 思考用时 | `--font-size-xs` = **11**，`fontWeight: 400` | 11 / 400 | ✅ 对 |

→ **思考块是 nsh 端排版做得最准的一块**（`08 §8.33` 记的），可以当模板。

### 2.3 关键偏差：标题栏

| | 桌面端 | NSH 端 | 差 |
|---|---|---|---|
| 应用名 | `--font-size-base` = **14**，`fontWeight` 继承（400） | **12**，`fontWeight: 600` | **小 2px、重一档** |
| logo | `20×20` | `16×16` | 小 4px |

→ 见 [07 窗口壳](07-window-shell.md)。

---

## 3. 落地方案

### 3.1 目标：在 NSH 端重建十档

**先确认 nsh 能不能在 `theme.json` 里定义字号 token。** 两条路径：

- **路径 A（优先）**：`theme.json` 的 `cssVars.theme` 加字号键。
  ```json
  "theme": {
    "radius": "0.625rem",
    "font-2xs": "10px",
    "font-xs": "11px",
    "font-sm": "12px",
    "font-md": "13px",
    "font-base": "14px",
    "font-lg": "15px",
    "font-xl": "16px",
    "font-2xl": "18px",
    "font-3xl": "20px",
    "font-4xl": "22px"
  }
  ```
  → 检查方式：`npx nsh check` 后看 `.nsh/types/nsh/tokens.d.ts` 里有没有出现这些键。
  **出现了才能用 `token('font-sm')`**；没出现说明 nsh 只把 `theme` 段的数字型 token 当尺寸（`radius` 那种），
  走路径 B。

- **路径 B（保底）**：`nsh/src/ui/tokens.ts` 导出字号常量。
  ```ts
  /** 十档字号（桌面端 theme.scss 的 --font-size-*）。改这里等于改全站。 */
  export const FONT = {
    '2xs': 10, xs: 11, sm: 12, md: 13, base: 14,
    lg: 15, xl: 16, '2xl': 18, '3xl': 20, '4xl': 22,
  } as const
  export type FontSize = keyof typeof FONT
  /** 取一个字号（函数形式：组件体只跑一次，不能取出常量再用）。 */
  export const font = (name: FontSize): number => FONT[name]
  ```
  用法：`style={{ fontSize: font('sm') }}`。

⚠️ **路径 B 的代价：不跟随「字体大小」设置**（nsh 没有 `data-font-size` 那套）。
→ **B16 已解决**：`FONT_LEVELS` 三档表 + `font(tier)` 在渲染期读全局 signal，换档即时重排。
下面这段是当时的形态，保留作历史；现行实现见 `ui/tokens.ts` 头注释。

### 3.2 逐处替换表

按「桌面端档位」归位，**不要按现值反推档位**。

| 位置 | 现在 | 应为 | 参考 |
|---|---|---|---|
| 标题栏 · 应用名 | 12 / 600 | `base`(14) / 400 | `WindowLayout.scss:31` |
| 标题栏 · 窗口按钮图标 | 10（尺寸） | 16 | `WindowLayout.scss:64` |
| 主区工具栏 · 会话标题 | 14 / 600 | `base`(14) / 600 ✅ | `chat-view.scss:189` |
| 主区工具栏 · 按钮文字 | `Button size="sm"` → 12 | 桌面端工具栏图标按钮无文字；有文字的 `workspace-btn` 是 `sm`(12) | `chat-view.scss:216` |
| 侧栏 · 会话行标题 | 方案未定（见 08） | `sm`(12) | `sidebar/style.scss:198` |
| 侧栏 · 分组标题 | 11 / 600 | `xs`(11) / 600 ✅ | — |
| 消息正文 | 14 ✅ | `base`(14)，行高 1.6 | `message-bubble.scss:283` |
| 思考标题 | 12 / 500 ✅ | `sm`(12) / 500 | `message-bubble.scss:139` |
| 思考正文 | 12 / 18 | `sm`(12)，行高 **1.5**（不是 18px 固定） | `message-bubble.scss:169` |
| 思考用时 | 11 / 400 ✅ | `xs`(11) / 400 | `message-bubble.scss:157` |
| 工具卡折叠行 | 见 14 | `2xs`(10) 短文本 + `xs`(11) 工具名 | `tool-call/style.scss:51` |
| 输入区 placeholder / 正文 | 14 | `base`(14) | `input/style.scss:1183` |
| 输入区提示行 | 11 | `xs`(11) ✅ | `input/style.scss:1250` |
| 菜单项 | 13 | `sm`(12) | `ContextMenu/style.scss:49` |
| 徽章 | 11 ✅ | `xs`(11) | — |
| 设置页正文 | 13 | `md`(13) ✅ | `general-settings.scss:190` |
| 设置页分组标题 | 16 / 600 | `xl`(16) / 600 ✅ | `general-settings.scss:196` |
| `EmptyState` 主行 | 14 | `base`(14) ✅ | — |
| `EmptyState` 次行 | 12 | `sm`(12) ✅ | — |
| 欢迎态应用名 | 20 / 600 | `3xl`(20) / 600 ✅ | `welcome/style.scss:36` |

> 「✅」= 现值已经对，只需要走一遍确认没被别的屏带歪。
> **没标 `✅` 的都要改**，改的时候同步把内联 px 换成 `font('…')`。

### 3.3 字重

桌面端只用了 3 档：

| 值 | 用在哪 |
|---|---|
| **400** | 正文、次要文字、思考正文、元信息 |
| **500** | 按钮文字、思考标题、设置页 `label-text`、`md` 里的强调、tab 标签 |
| **600** | 面板标题、`section-title`、分组标题、应用名（**注意：桌面端应用名是 400，见下表**）、`md-h1..h4` |
| 700 | 只有 `check-mark` 一处（`✓`） |

⚠️ **nsh 端把标题栏应用名写成了 600，桌面端是继承的 400**。见 [07 §2](07-window-shell.md)。

### 3.4 字体族

桌面端：`font-family: AlimamaAgileVF-Thin, 'Noto Color Emoji'`
（`WindowLayout.scss:10`，字体自带 woff2：`src/ui/assets/font/AlimamaAgileVF-Thin.woff2`，56 KB，
外加 `NotoColorEmoji.ttf` 10 MB 用于彩色 emoji）。

它是**变量字体**，自带 `slnt` 轴（0→12），桌面端靠它做真斜体（`App.css:517` 那段注释很详细）。

**nsh 端怎么办**：三选一，按可行性从高到低。

1. **能不能嵌字体？** 查 `nsh/.nsh/types/nsh/assets.d.ts` 有没有 `font` 相关的资源类型，
   或查 `nsh.dev` 的元素清单里有没有「字体」条目。
   **能嵌 → 照搬 woff2**（需要确认字体授权允许随 app 分发；`ls` 一下有没有 LICENSE）。
2. **不能嵌 → 用系统字体栈**：
   ```
   -apple-system, "Segoe UI Variable Text", "Segoe UI", "Microsoft YaHei UI",
   "PingFang SC", "Hiragino Sans GB", "Noto Sans CJK SC", sans-serif
   ```
   → 记进本篇「小差异」。
3. **等宽字体**：桌面端 `--code-font-family: Consolas, 'JetBrains Mono', 'Fira Code', 'Cascadia Code', 'SF Mono', 'Courier New', monospace`。
   nsh 端已有 `MONO_FONT`（`src/ui/tokens.ts`）= `Cascadia Mono, Consolas, Menlo, 'DejaVu Sans Mono', monospace`。
   ⚠️ **两处不一致**（`Cascadia Mono` vs `Cascadia Code`；顺序不同）。
   → 把 `MONO_FONT` 改成桌面端那一串，**顺序也照抄**（第一个命中的就是实际用的）。

⚠️ **斜体**：桌面端用「变量字体的 `slnt` 轴 + `font-synthesis-style: auto`」三件套做真斜体，
因为界面字体没有 italic 字面。nsh 端 `TextView` 渲染的 `*斜体*` 走框架自己的字体处理。
→ 先用截图确认 nsh 里 `*斜体*` **是不是真的斜**。不斜就是缺陷，记进 [13](13-markdown-and-code.md)。

---

## 4. 施工步骤

1. 跑一遍路径 A 的确认（加 `font-2xs` 等键 → `nsh check` → 看 `tokens.d.ts`）；
2. 落 `FONT` / `font()`（路径 B）或 `token('font-*')`（路径 A）；
3. 按 §3.2 的表**逐个文件**改：从 `ui/` 的控件改起（它们被多个屏引用），最后改 `screens/`；
4. 每次改 3–5 处就 `nsh check`（`fontSize` 类型错会在这里暴露）；
5. **不要一次性全改**：改完控件层先拍一张截图，确认「标题/正文/次要」三层的层级感出来了，再改屏。

⚠️ **改字号的连带效应**：字号变大 → 行高变大 → **固定高度的容器会裁字**。
凡是写了 `height: 28` / `height: 44` 的地方，改完字号后必须重新量：
`Button size="sm"` 是 `height: 28 / font: 12`，字号若改到 13 就要看高度够不够（13 × 1.5 = 19.5 + 上下内距）。

---

## 5. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 三档`字体大小`缩放（`data-font-size` 覆盖十档） | **B16 已对齐**：`FONT_LEVELS` 三档表（逐项照搬桌面端那三组数）+ `font()` 读全局 signal | 不是乘系数：桌面端 `2xl` 以上两档都跳 2；换档即时重排，不重建树（保焦点） |
| 2 | `AlimamaAgileVF-Thin`（变量字体 + 真斜体） | 系统字体栈 | 见 §3.4；字形宽度不同 → 同样的文字在不同字号下折行位置会差一两个字 |
| 3 | `Noto Color Emoji`（10 MB，unicode-range 限定） | 系统 emoji 字体 | Windows 上 emoji 风格（Segoe UI Emoji）与 Noto 不同。**只在表情符号出现时可见** |
| 4 | `--code-font-family` 含 `JetBrains Mono` 等多个候选 | **已对齐**：`MONO_FONT` 照抄桌面端的字面与顺序（`Consolas, 'JetBrains Mono', 'Fira Code', 'Cascadia Code', 'SF Mono', 'Courier New', monospace`） | B1 已改，原先两边不一致 |
| 5 | 行高 `1.6` / `1.7` / `1.5` 分场景 | 部分场景框架默认（待测） | 见 §3.2 表 |
| 6 | 十档全用（含 `2xl` `3xl` `4xl`） | `2xl`/`3xl` 少用 | 只反映在少数地方（弹窗关闭键、欢迎页），不构成可见差异 |

---

## 6. DoD 七问

| # | 问题 | 怎么答 |
|---|---|---|
| 1 | 圆角 | 不适用 |
| 2 | **字号** | ★ 主体。§3.2 表逐行报「现值 → 应为 → 与 `theme.scss:N` 一致」。**至少覆盖：标题栏应用名、消息正文、思考三行、会话行标题、工具卡折叠行、菜单项、设置页正文/标题** |
| 3 | 间距 | 不适用（但改字号后要复查固定高度容器有没有裁字，见 §4） |
| 4 | **对齐** | 字号变了，**文字基线会动**：① 标题栏里 logo 与文字是否仍然垂直居中；② 侧栏会话行的图标与两行文字是否仍居中；③ 按钮文字是否仍居中（`Button` 用 `justifyContent: center`，应该没事，但要看一眼） |
| 5 | **颜色** | 不适用（但字号变小会让浅色文字更难读 —— 改完后确认 `muted-foreground` 的小字仍能读） |
| 6 | 状态 | 不适用 |
| 7 | 动效 | 不适用 |

**额外检查**：
- 同屏之内「标题 / 正文 / 次要」三层的**尺寸差 ≥ 2px**（否则视觉上分不出来）。
  桌面端是靠 14 / 12 / 11 这三档做到的；如果 NSH 端把某个标题写成 13，层级就塌了。
- 「一行能放几个字」：同一段中文，在 1200 宽的窗口里，NSH 端与桌面端的折行位置应大致相同。
  差太多说明字体宽度不同（§5 第 2 条）或字号档位错了一档。

---

## 7. 附：一次性的「字号巡检」

改完后跑一遍这个，确认没有漏网的裸 px：

```powershell
# 找出所有内联 fontSize: <数字> 的地方（这些都应改为 font('…')）
Select-String -Path 'nsh/src/**/*.tsx' -Pattern 'fontSize:\s*\d+' |
  ForEach-Object { "$($_.Filename):$($_.LineNumber)  $($_.Line.Trim())" }
```

理想输出：**只剩 `font('xs')` 这类调用，没有裸数字**。
如果某个位置确实没法走档位（例如从 `motion` 或从数据算出来的），
在那一行写一句注释说明为什么 —— 这是桌面端 `theme.scss` 的既有规矩。
