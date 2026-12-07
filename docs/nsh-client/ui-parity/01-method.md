# 01 · 方法：怎么把桌面端的一个样式搬进 nsh

> 这篇不涉及具体屏幕。它回答「**照着什么流程做，才不会做出一个看着像、点着不像的东西**」。
>
> 先读 [00 总纲](00-index.md) 的 §2（三类差距）。下面所有步骤都建立在那个分类之上。

---

## 1. 四步流程

每一处外观改造都走这四步，**不要跳步**。

```
① 取真值      →  ② 找对应物   →  ③ 落地      →  ④ 验
（桌面端是什么）  （nsh 怎么写）   （改哪个文件）    （七问 + 截图）
```

### ① 取真值

**「真值」= 桌面端源码里的那个数，不是眼睛估的那个数。**

每一步都要能报出「文件:行」：

| 要找的东西 | 去哪看 |
|---|---|
| 颜色 | `src/ui/styles/theme.scss`（唯一的色源，分亮/暗两块） |
| 字号 / 行高 | 同上文件末尾的 `--font-size-*` 十档 |
| 某个组件的形状 | 该组件旁边的 `*.scss`，**不是** `*.tsx`（tsx 只给结构） |
| 布局尺寸（栏宽、栏高） | `theme.scss` 末尾「布局尺寸」一节；否则在对应 scss 里找 `width:` / `height:` |
| 动效 | 该 scss 里的 `transition:` / `animation:`，以及文件底部的 `@keyframes` |
| 图标 | `src/ui/components/icons/XxxSvg.tsx` 里的 `d` 属性 |

⚠️ **不要相信 `*.tsx` 里的内联 style 是最终值**：很多组件把尺寸写在 scss 里，tsx 只给 className。

### ② 找对应物

在 [00 §2 B 类表](00-index.md#b-类--实现方式差距观感可以对齐写法必须换) 里找写法对应关系。
找不到时，**按这个顺序试**：

1. **查类型**：`nsh/.nsh/types/nsh/types.d.ts` 的 `LayoutStyle` / `ViewStyle` / `TextStyle`，
   搜关键词（`position` / `shadow` / `backdrop` / `border` / `flex`）。
   **类型里有 = 能写**；没有就是没有，不要试 `as any`（`nsh check` 会过，运行时静默失效）。
2. **查类名**：Tailwind 的任意值写法 `bg-[#fff]`、`w-1`、`gap-[3px]` 在 nsh 里可用；
   但**自定义 token 的类名在 `Text` 的 span 上不上色**（`08 §8.20`）。
3. **查元素**：`https://nsh.dev/llms.txt` 的组件清单。写一个 Markdown 解析器之前先确认
   `TextView` 做不到什么；写一个下拉之前先确认 `Select` / `Popover` / `Menu` 有没有。
4. **实在没有** → 用「一个真实 `View` 组合出来」或「不做」，并记进该篇的「小差异」。

### ③ 落地

**改哪个文件，由「这个值属于谁」决定，不由「哪个页面用到它」决定。**

| 值的性质 | 落在哪 |
|---|---|
| 颜色、圆角、字号档位 | `nsh/theme.json`（**新增角色**先在这里加） |
| 从 token 派生的常量（`RADIUS` / `RADIUS_INNER` / `MONO_FONT` / `CONTENT_MAX_WIDTH`） | `nsh/src/ui/tokens.ts` |
| 动效时长、曲线、关键帧 | `nsh/src/ui/motion.ts` |
| 一个控件的形状 | 该控件的 `nsh/src/ui/*.tsx`（**加变体**，不要在页面里重设） |
| 一个屏幕特有的布局（栏宽、缩进） | 该屏幕的 `nsh/src/screens/**/*.tsx` 里的「布局常量」区 |
| 图标 | `nsh/src/ui/icons/*.svg` + 在 `nsh/src/ui/icon.tsx` 的 `GLYPHS` 注册 |

⚠️ **不要用内联 `fontSize: 13` 这种方式绕过字号档位**。桌面端刚清理过一遍这件事
（见 `theme.scss` 的「字号等级」一节：组件里不许再写 px 字号）。
nsh 端如果一时没有档位，先在 `tokens.ts` 加一个常量，再引用。

### ④ 验

见 [00 §4](00-index.md#4-验收方式每批出口都跑这一套)。核心是两件事：

- **自动**：`nsh check` + `nsh build` + `nsh test` 三道绿；
- **肉眼**：真窗口截图，逐条回答 DoD 七问。

⚠️ **无头用例证明不了颜色和间距**。`nsh test` 里断言 `app.waitFor("文字")` 只说明那段文字在树上，
不说明它是 12px 还是 13px、是不是次要色。**外观只能看截图。**

---

## 2. 真值提取脚本

下面三段 PowerShell 放在 `nsh/scripts/` 之外，**用完即删**（它们是临时工具，不进仓库）。
需要时直接拷到 `temp/` 下跑。

### 2.1 把一个 scss 选择器的全部声明打出来

```powershell
# 用法：.\selector.ps1 -File 'src/ui/pages/chat/components/message/message-bubble.scss' -Selector '.message-bubble'
param([string]$File, [string]$Selector)
$lines = Get-Content $File
$start = ($lines | Select-String -SimpleMatch $Selector | Select-Object -First 1).LineNumber
if (-not $start) { Write-Output "not found: $Selector"; exit 1 }
# 从选择器行往下打 60 行（够覆盖一个块的声明）
$lines[($start - 1)..([Math]::Min($start + 59, $lines.Count - 1))] |
  ForEach-Object -Begin { $i = $start } -Process { "{0,4}: {1}" -f $i, $_; $i++ }
```

局限：只按行数截，不认花括号配对。深层嵌套时把 60 调大。

### 2.2 把桌面端所有 `@keyframes` 打成一张表（查动效时用）

```powershell
$root = 'C:\code\virlen\virlen-app\src\ui'
Get-ChildItem -Path $root -Recurse -Filter *.scss | ForEach-Object {
  $file = $_.FullName
  Select-String -Path $file -Pattern '@keyframes\s+([\w-]+)' -AllMatches | ForEach-Object {
    foreach ($m in $_.Matches) {
      [pscustomobject]@{ Name = $m.Groups[1].Value; File = $file.Replace($root, ''); Line = $_.LineNumber }
    }
  }
} | Sort-Object Name | Format-Table -AutoSize
```

输出就是 [05 动效](05-motion.md) §2 那张表的来源。

### 2.3 从一个图标组件里抽 `d`（搬图标时用）

```powershell
# 用法：.\svgd.ps1 -File 'src/ui/components/icons/SearchSvg.tsx'
param([string]$File)
$text = Get-Content $File -Raw
# ⚠️ 只匹配 d="..."：先用 \sd= 锚定属性名，否则会误吃到 p-id="12866" 这类别的属性
[regex]::Matches($text, '\sd="([^"]+)"') | ForEach-Object {
  Write-Output ("len=" + $_.Groups[1].Value.Length)
  Write-Output $_.Groups[1].Value
}
```

这条踩过坑（`08 §8.33`）：第一次用 `/d="([^"]+)"/` 匹配，第一个命中的是 `p-id="12866"`，
生成的 SVG 是个空图形。**必须用 `\sd=` 锚定**。

---

## 3. 三个必须遵守的框架纪律

这三条在 nsh 里错了**不会报错**，只会表现成「没生效」。每一条都有人踩过。

### 3.1 组件体只跑一次 —— 值是快照

```tsx
// ❌ 错：variant 被冻在第一次的值上，后来变了不重算
const look = LOOK[props.variant ?? 'flat']

// ✅ 对：写成函数，让属性表达式在每次重算时现读
const lookOf = () => LOOK[props.variant ?? 'flat']
```

这是 `nsh/src/ui/card.tsx` 文件头记的坑：`option → selected` 不换色，且**不报任何错**。

同理：**不要 destructure props**（`const { label } = props` 拿到的是快照）。

### 3.2 分支用 `<If when={…}>`，不要用三元

```tsx
// ❌ 错：值一变，整块子树重插（内插的 TextView 从头解析，选中与滚动位置一起丢）
{hasText() ? <TextView markdown={text()} /> : null}

// ✅ 对：只在真翻的时候换分支，里面继续按属性更新
<If when={hasText()}>
  <TextView markdown={text()} />
</If>
```

**这条对流式上屏是硬要求**：`text()` 每 33ms 变一次，用三元就是每帧重插一次。
详见 `nsh/README.md` 纪律 7 与 [12 §2](12-reasoning-and-stream.md)。

⚠️ 反向的坑：**输入框绝对不能放进任何会因自己输入而重算的绑定里**。
原生 `Input` 会被换掉，表现为「每敲一个字就丢焦点，只有第一个字符落上」
（`nsh/DESIGN.md` §3 两张 ⚠️、`08 §8.9`、`08 §8.18`）。

### 3.3 颜色只认类名和 `token()`，不认 `var(--x)`

```tsx
// ❌ 错：nsh 按颜色解析样式值，var(...) 是非法值 → 静默丢弃（只留一行 warning）
style={{ color: 'var(--muted-foreground)' }}

// ✅ 对：静态外观走类名
class="text-muted-foreground"

// ✅ 对：类名表达不了的（图标 tintColor、描边色、光标色）走 token()
style={{ tintColor: color('muted-foreground') }}
```

来源：`nsh/src/ui/tokens.ts` 文件头。

---

## 4. 怎么判断「这个差异值不值得改」

不是所有差异都要改。按这三条筛：

1. **用户会看到吗？** —— 一个 `border-radius: 6px` vs `8px` 在 2px 描边上几乎看不出，
   但同样的差值在 40px 高的按钮上很明显。**看不出的记进「小差异」，不改**。
2. **改它会不会牵连别的屏？** —— 改 `RADIUS` 影响全站（要走 B1 批）；
   改一个屏幕的内距只影响那一屏（可以随批做）。
3. **改了会不会破坏已有用例？** —— 尺寸变化可能让 `app.press` 的落点变化。
   改完先跑一遍 `nsh test`，红了就看是用例假设错了还是改动错了 —— **不要为了让用例过而改用例**。

反例：`BUBBLE_MAX_WIDTH = 660` 与桌面端的 `max-width: 90%` 是两个口径。
桌面端靠「列表本身有内距 + 90%」收窄，nsh 端靠固定像素。**这类「机制不同」的差异，
只要最终视觉宽度接近就算对齐**，把口径记进「小差异」即可，不要为了「用同一个数」去改机制。

---

## 5. 写文档时的三个要求

改造不是一次做完的，这套文档会被反复引用。写的时候：

1. **给数值不给形容**。写「`padding: 8px 10px`」不写「内边距较小」。
2. **给行号指向**。写「`message-bubble.scss:190`」不写「气泡的 scss 里」。
   行号会漂，但比「某个文件里」好得多；漂了就顺手改。
3. **给反例**。写「不要用 `var(--x)`」时，同时写清为什么（会被静默丢弃）。
   只写「不要」的纪律，下一个人一定会破。

---

## 6. 术语

| 术语 | 含义 |
|---|---|
| **桌面端** | `src/` 下的 Tauri 前端（React + MobX + SCSS），非本仓库的 Rust 侧 |
| **NSH 端 / 本端** | `nsh/` 下的独立工程（TSX + 少量 Rust，`ext/virlen-nsh-native`） |
| **控件层** | `nsh/src/ui/` 的 18 个组件，页面只 import 它们，不直接用 `nsh/base` |
| **真值** | 桌面端源码里的那个具体数值 + 出处文件:行 |
| **DoD 七问** | 圆角 / 字号 / 间距 / 对齐 / 颜色 / 状态 / 动效，见 [00 §4.3](00-index.md#43-每篇的-dod-七问) |
| **A / B / C 类** | 外观差距 / 实现方式差距 / 功能差距，见 [00 §2](00-index.md#2-三类差距施工顺序的依据) |
| **B1–B6** | 六批施工顺序，见 [00 §3](00-index.md#3-施工顺序六批) |
