# 06 · 图标：65 个 SVG 的抽取管线与命名

> **批**：B1（地基）· **落点**：`nsh/src/ui/icons/*.svg`、`nsh/src/ui/icon.tsx`
>
> 这是**「看着不是同一个应用」的第一大原因**。
> 桌面端有 65 个图标组件，NSH 端只有 8 个。屏幕上近一半的信息 —— 侧栏的会话图标、工具栏的五颗按钮、
> 设置抽屉的 17 个分组、菜单里的动作、工具卡的状态 —— 在 nsh 端都变成了**文字**。
>
> 文字代替图标不会「错」，但会让界面看起来像「另一个产品的低配版」。

---

## 1. 现状

### 1.1 桌面端：65 个图标组件

`src/ui/components/icons/`（前面 `probe` 脚本数出来的 65 个）：

```
AboutSvg      AddSvg        AgentSvg      AiChatSvg     AlertSvg      AppLogoSvg
AppLogoSvgOld ArrowRightSvg CloseSvg      CloseThickSvg CodeSvg       CollapsedSvg
CompassSvg    CopySvg       DeleteSvg     DragSvg       DropDownSvg   EditSvg
ExitFullScreenSvg ExportSvg   FileTypeIcon  FolderSvg    FullScreenSvg GitSvg
GlobeSvg      GraphSvg      HideRightSideBarSvg HideSideBarSvg HistorySvg LockSvg
McpSvg        MessageSvg    MoreSvg       OpenExternalSvg PanelRightSvg PhoneSvg
PinSvg        pwdHide       pwdShow       QuickInputSvg QuoteSvg      RefreshSvg
ReloadSvg     RemoveSvg     SaveSvg       SearchSvg     SendSvg       ServerSvg
SettingSvg    ShowSideBarSvg SkillSvg     SplitScreenSvg StatsSvg     StopSvg
StorageSvg    SystemSvg     TerminalSvg   ThinkSvg      TodoListSvg   ToolSvg
TrajectorySvg UndoSvg       UserSvg       WinMaxSvg     WinMinSvg
```

其中 `FileTypeIcon` 是**一个图标选择器**（按文件扩展名返回不同图标，内含几十条 path），
`AppLogoSvgOld` 是废弃版本，`WinMax`/`WinMin` 是窗口按钮（nsh 用 `windowControl` 由系统画，不需要）。

其余约 59 个是**同一个家族的单色 SVG**（`fill` 由 `currentColor` 或 `fill` prop 给）。

### 1.2 NSH 端：8 个 → **44 个**（B1 已搬 36 个；B10/B11 再 +2 = 46）

`nsh/src/ui/icons/`（B1 之前 8 个）：

```
back.svg  check.svg  close.svg  expand.svg  panel.svg  send.svg  stop.svg  think.svg
```

其中只有 `think.svg` 是从桌面端**原样抽出**的（`08 §8.33` 记了抽取过程）；
其余 7 个是「同族 24 画布的描边图标」（自己画的）。

**B1 批次新增 36 个**（全部从 `src/ui/components/icons/` 原样抽 `d`，抽取管线就是 §2.4 那张映射表）：

```
add  agent  alert  arrow-right  chat  chevron-down  chevron-right  code  compass
copy  delete  drag  edit  folder  globe  history  info  lock  mcp  message  more
panel-left  phone  pin  quick-input  quote  refresh  reload  search  settings
skill  stats  storage  system  tool  user
```

→ `GLYPHS` 从 8 变 44，`IconName` 由 `keyof typeof GLYPHS` 自动扩展（[§5](06-icons.md)）。
**页面还没换过去**：把文字按钮换成图标属于 B3–B6 的逐屏工作，本节只负责把「有图标可用」这件事做满。

**B10 / B11 追加 2 个**（同一条管线）：

```
file  image
```

- `file`（B10 侧栏文件树：非目录条目）—— 同族 24 画布的描边图标；
- `image`（B11 输入区「添加图片」）—— 桌面端 `.image-btn` 里的内联 svg（1024 填充），
  替掉原来借用的 `add`（`+` 在工具栏里已经代表「新建」，与「传图」不是一件事）。

→ `GLYPHS` 共 46 个。

### 1.2.1 抽取时踩到的两个坑（下批再抽时先看这两条）

1. **JSX 注释会把抽取带偏**：`GlobeSvg.tsx` 里有一段被 `//` 注掉的旧 `<svg>`，
   贪婪匹配 `(?s)<svg\b[^>]*>(.*)</svg>` 于是从注释里那个 `<svg` 一路吃到真的 `</svg>`。
   做法：先剥 `{/* … */}` 与整行 `//`，再取 body；必要时**手写那一个文件**（globe 就是手写的）。
2. **「颜色一律写 black」会把 `mask` 抽坏**：`StorageSvg` 用 `mask` 挖窄带，
   里面 `#fff`／`#000` 分别是「留」与「挖」。把两者都换成 black，图形就整块消失了。
   → 有 `mask`／`clipPath` 的图标要**逐个看**，`#fff` 保留。

### 1.3 后果

| 位置 | 桌面端 | NSH 端 |
|---|---|---|
| 标题栏 | logo + 三个窗口按钮（系统画） | ✅ 有 |
| 侧栏「新会话」 | `AddSvg`（+ 号） | 纯文字「新会话」 |
| 侧栏会话行 | `MessageSvg` / 各类型图标 | 无图标 |
| 侧栏拖宽握柄 | `DragSvg` | 一条 1pt 线（`08 §8.17`） |
| 工具栏五颗按钮 | 图标 + tooltip | 文字按钮 |
| 视图 tab（对话/轨迹） | `AiChatSvg` / `TrajectorySvg` | 无 tab 条 |
| 输入区工具条 | `AddSvg` `QuickInputSvg` `SendSvg` `StopSvg` | 「添加图片」文字 + send/stop 图标 ✅ |
| 消息动作 | `CopySvg` `EditSvg` `DeleteSvg` `QuoteSvg` | 右键菜单纯文字 |
| 工具卡状态 | 圆点（CSS 画的） | ✅ `check` / `close` 图标 |
| 设置抽屉 17 组 | 每组一枚图标 | 纯文字（`nsh/DESIGN.md` §7 偏差 20 记过） |
| 思考块 | `ThinkSvg` | ✅ 已搬 |
| 菜单项 | 部分带图标 | 纯文字 |

**要搬的最小集合**（做完「看得出来是同一个应用」所需的）：**约 30 个**。

---

## 2. 抽取管线

`think.svg` 已经跑通过一次，照这个流程做其余的。

### 2.1 单个抽取（手工，用于三五个）

```powershell
# 1. 看源文件长什么样
Get-Content 'src/ui/components/icons/SearchSvg.tsx' -TotalCount 30
```

典型源文件长这样：

```tsx
export default function SearchSvg(props: { fill?: string }) {
  return (
    <svg width="1em" height="1em" viewBox="0 0 24 24" fill={props.fill ?? 'currentColor'}>
      <path d="M10 2a8 8 0 1 0 ..." />
      <path d="M21 21l-4.35-4.35" stroke="currentColor" strokeWidth="2" fill="none" />
    </svg>
  )
}
```

**三种情况，处理不同**：

| 情况 | 特征 | 怎么转 |
|---|---|---|
| **单色填充**（多数） | 只有 `fill` / `d` | 直接把所有 `d` 拼进一个 `<path>`，`fill="currentColor"` 换成 `fill="black"`（见 §2.3） |
| **混合描边** | 有 `stroke` + `strokeWidth` + `fill="none"` | 逐条 path 保留属性，`stroke` 换成 `black` |
| **多色**（`AppLogoSvg`、`FileTypeIcon`） | 有具体色值 | **不要搬**（品牌 logo 用位图，文件类型图标不做，见 §6） |

### 2.2 单个抽取（脚本）

```powershell
# 用法：.\extract.ps1 -File 'src/ui/components/icons/SearchSvg.tsx' -Out 'nsh/src/ui/icons/search.svg'
param([string]$File, [string]$Out)
$text = Get-Content $File -Raw

# ① 取 viewBox（没有就按 24 画布兜底）
$vb = if ($text -match 'viewBox="([^"]+)"') { $Matches[1] } else { '0 0 24 24' }

# ② 取所有 path：d 属性 + 是否描边
# ⚠️ \sd= 锚定属性名，否则会误匹配 p-id="12866"（08 §8.33 踩过）
$paths = @()
foreach ($m in [regex]::Matches($text, '<path([^>]*)/?>')) {
  $attrs = $m.Groups[1].Value
  $d = if ($attrs -match '\sd="([^"]+)"') { $Matches[1] } else { $null }
  if (-not $d) { continue }
  $isStroke = $attrs -match 'stroke='
  $sw = if ($attrs -match 'strokeWidth="([^"]+)"') { $Matches[1] } else { '1.5' }
  $paths += [pscustomobject]@{ D = $d; Stroke = $isStroke; Width = $sw }
}

# ③ 生成（tintColor 需要 alpha 通道：填充色写黑色，描边色写黑色）
$body = ($paths | ForEach-Object {
  if ($_.Stroke) {
    '<path d="{0}" fill="none" stroke="black" stroke-width="{1}" stroke-linecap="round" stroke-linejoin="round"/>' -f $_.D, $_.Width
  } else {
    '<path d="{0}" fill="black"/>' -f $_.D
  }
}) -join "`n  "

$svg = @"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="$vb">
  $body
</svg>
"@
Set-Content -Path $Out -Value $svg -Encoding utf8
Write-Output "wrote $Out  ($($paths.Count) paths, viewBox=$vb)"
```

### 2.3 为什么填充色写 `black`

nsh 的 `Icon` 用 `<Image>` 渲染 SVG，并用 `tintColor` 给整张图着色。
**`tintColor` 是按 alpha 遮罩上色**：SVG 里不透明的地方被染成 `tintColor`，透明的地方保持透明。

所以：

- **填充图标**写 `fill="black"`（任意不透明色都行，黑最直观）；
- **描边图标**写 `stroke="black"` + `fill="none"`；
- ⚠️ **不要写 `fill="currentColor"`** —— nsh 不是浏览器，`currentColor` 没有意义，会渲染成黑色或透明（取决于实现），
  而且 `tintColor` 会失效。

这是 `think.svg` 的做法（`nsh/src/ui/icons/think.svg`，1024 画布，单个 path，`fill="black"` 之类）。

### 2.4 批量抽取

要搬 30 个时，写一个映射表跑循环：

```powershell
$map = [ordered]@{
  'AddSvg'        = 'add'
  'CloseSvg'      = 'close'          # 注意：nsh 已有 close.svg，比对后决定覆盖还是保留
  'SearchSvg'     = 'search'
  'SettingSvg'    = 'settings'
  'FolderSvg'     = 'folder'
  'MessageSvg'    = 'message'
  'SendSvg'       = 'send'           # 已有
  'StopSvg'       = 'stop'           # 已有
  'ThinkSvg'      = 'think'          # 已有
  'CopySvg'       = 'copy'
  'EditSvg'       = 'edit'
  'DeleteSvg'     = 'delete'
  'MoreSvg'       = 'more'
  'DropDownSvg'   = 'chevron-down'
  'CollapsedSvg'  = 'chevron-right'
  'PinSvg'        = 'pin'
  'ArchiveSvg?'   = 'archive'        # 桌面端用哪个？先在 sidebar 里搜
  'RefreshSvg'    = 'refresh'
  'ReloadSvg'     = 'reload'
  'StatsSvg'      = 'stats'
  'HistorySvg'    = 'history'
  'QuoteSvg'      = 'quote'
  'UserSvg'       = 'user'
  'AiChatSvg'     = 'chat'
  'SystemSvg'     = 'system'
  'CodeSvg'       = 'code'
  'LockSvg'       = 'lock'
  'StorageSvg'    = 'storage'
  'GlobeSvg'      = 'globe'
  'QuickInputSvg' = 'quick-input'
  'PinSvg'        = 'pin'
  'AlertSvg'      = 'alert'
  'InfoSvg?'      = 'info'
}
```

⚠️ **命名规矩**：新名字用 **kebab-case 的语义名**（`chevron-down`），不用组件名（`drop-down-svg`）。
理由：`IconName` 类型会被页面当「语义」用（`<Icon name="search" />`），而 `XxxSvg` 是实现细节。

---

## 3. 要搬的清单（按批）

### 3.1 B1（地基）—— 先把管线跑通，搬 8 个

| 新名 | 源组件 | 用在哪 |
|---|---|---|
| `search` | `SearchSvg` | 侧栏搜索框前缀、检索面板 |
| `add` | `AddSvg` | 侧栏「新会话」 |
| `settings` | `SettingSvg` | 工具栏、设置抽屉 |
| `folder` | `FolderSvg` | 工作目录、设置「存储」 |
| `more` | `MoreSvg` | 行尾「更多」 |
| `chevron-down` | `DropDownSvg` | 折叠箭头（现在用 `expand` 旋转，语义不够） |
| `chevron-right` | `CollapsedSvg` | 树形展开 |
| `copy` | `CopySvg` | 消息动作 |

> 搬完这 8 个，`GLYPHS` 从 8 变 16 —— 侧栏与工具栏的「文字按钮」就能开始逐个换成图标。

### 3.2 B3（骨架）—— 侧栏与工具栏要的

| 新名 | 源组件 | 用在哪 |
|---|---|---|
| `chat` | `AiChatSvg` | 会话行、视图 tab |
| `pin` | `PinSvg` | 置顶标记 |
| `archive` | （先在 `sidebar/index.tsx` 里搜归档用的哪个） | 归档标记 |
| `edit` | `EditSvg` | 重命名 |
| `delete` | `DeleteSvg` | 删除 |
| `refresh` | `RefreshSvg` | 重启引擎 / 重试 |
| `panel-left` | `ShowSideBarSvg` / `HideSideBarSvg` | 侧栏开关（现在用 `panel`） |
| `drag` | `DragSvg` | 拖宽握柄（`08 §8.17` 现在是一条线） |
| `history` | `HistorySvg` | 归档区 |

### 3.3 B4/B5（内容与交互）—— 消息与输入区要的

| 新名 | 源组件 | 用在哪 |
|---|---|---|
| `quote` | `QuoteSvg` | 引用条 |
| `user` | `UserSvg` | 用户消息角色 |
| `alert` | `AlertSvg` | 错误条 |
| `info` | （找 `AboutSvg` 或新画） | 提示条 |
| `code` | `CodeSvg` | 代码块复制 / 语言标 |
| `quick-input` | `QuickInputSvg` | 快捷输入 |
| `lock` | `LockSvg` | 权限 / 风险 |
| `storage` | `StorageSvg` | 存储设置 |
| `system` | `SystemSvg` | 设置「通用」 |
| `tool` | `ToolSvg` | 工具卡 |
| `stats` | `StatsSvg` | 上下文占用 |
| `compass` | `CompassSvg` | 工作目录 |

### 3.4 B6（设置）—— 抽屉 17 组各一枚

设置分组图标与桌面端 `settings-view.tsx` 一一对应：

| 分组 | 桌面端图标 |
|---|---|
| 通用 | `SystemSvg` |
| 代码 | `CodeSvg` |
| 聊天 | `MessageSvg` |
| 浏览器 | `GlobeSvg` |
| 存储 | `StorageSvg` |
| Agent | `AgentSvg` |
| 模型服务 | `SettingSvg` |
| 安全 | `LockSvg` |
| 手机控制 | `PhoneSvg` |
| 技能 | `FolderSvg` |
| MCP | `McpSvg` |
| Hook 插件 | `ToolSvg` |
| 快捷输入 | `QuickInputSvg` |
| 搜索引擎 | `SearchSvg` |
| 知识库 | `FolderSvg` |
| 记忆 | `PinSvg` |
| 关于 | `AboutSvg` |

→ NSH 端只有 12 组（[17](17-settings.md)），需要 **9 个不重复的图标**（`Folder` 复用两次）。

### 3.5 不搬

| 组件 | 为什么 |
|---|---|
| `AppLogoSvg` / `AppLogoSvgOld` | 品牌 logo 用位图（`logo.png` 已有），且是多色的 |
| `FileTypeIcon` | 内含几十条按扩展名分派的 path，属于「工作区文件树」功能，C 类 |
| `WinMaxSvg` / `WinMinSvg` / `CloseSvg`（窗口用） | nsh 用 `windowControl` 由系统画，自己画会丢贴靠布局（`07`） |
| `TerminalSvg` `GitSvg` `GraphSvg` `Browser*` `TrajectorySvg` `SkillSvg` `McpSvg`(除设置外) `ServerSvg` `SplitScreenSvg` `UndoSvg` `SaveSvg` `ExportSvg` `CompassSvg`(若不做) `ExitFullScreenSvg` `FullScreenSvg` `OpenExternalSvg` `DragSvg`(若不做) | 对应功能是 C 类，见 [19](19-unreachable.md) |

---

## 4. 尺寸与着色规矩

### 4.1 尺寸

桌面端的图标**尺寸由 CSS 给**（`.control svg { width: 16px }`），SVG 本身是 `1em`。
归纳出的档位：

| 尺寸 | 用在哪 |
|---|---|
| **10–12px** | 极小标记（折叠箭头 12、工具点里的勾） |
| **13–14px** | 消息动作、工具卡状态、下拉箭头、思考图标 |
| **15–16px** | **最常见**：工具栏按钮、按钮内图标、搜索框前缀、设置导航 |
| **18px** | 侧栏会话行、`toggle-sidebar-btn`、关闭键 |
| **20px** | 标题栏 logo |
| **24px** | 标题栏应用标、设置导航（`nav-item svg`） |

NSH 端 `Icon` 的 `size` 默认 16，`Button` 按尺寸给 14 / 16 —— **基本对**。
需要补的：`14`（消息动作）、`18`（会话行）。

### 4.2 着色

nsh 的 `Icon` 已经支持 `color` prop（走 `tintColor`）。规矩：

- **不要写死颜色**，一律传 `color('token名')`（见 [02](02-tokens.md) 的 `color()` 口径）；
- **不要用 `opacity` 表达次要**：桌面端次要图标是换颜色（`--text-secondary`），不是半透明。
  半透明在深底上会「发灰发光」，看着脏；
- 危险图标（删除）用 `danger` / `destructive`。

### 4.3 与文字的垂直对齐

⚠️ **这是换图标后最常见的「说不出来哪里不对」**。

SVG 的 `viewBox` 里图形未必居中（很多 24 画布的图标图形占 18×18，四周留 3 的空）。
当图标与文字同一行时，若用 `alignItems: 'center'`，**图标的视觉重心会略偏高或偏低**。

处理办法（按优先级）：

1. **先看桌面端怎么对的**：`display: flex; align-items: center` —— 桌面端也没做微调，
   因为它的图标库本身画得居中。所以**照搬 SVG 就够了**，别自己加 `translateY`。
2. 如果换完明显偏，**改 SVG 的 `viewBox`**（裁掉多余留白），而不是在每个用得着的地方加偏移。
3. 唯一例外：纯几何图形（窗口的最小化/最大化）由 `View` 画而不是 SVG（`07` 已有做法）。

---

## 5. `icon.tsx` 的改造

现状 49 行，`GLYPHS` 是 `Record<string, ImageAsset>`，`IconName` 是 8 个字面量的联合。

改造要点：

```tsx
// 1. 保持「显式列出」而不是动态 import：
//    动态 import 在 nsh 的打包器里能不能成不确定，而且显式列表让「有哪些图标」一目了然。
import add from './icons/add.svg'
import archive from './icons/archive.svg'
// ……

/**
 * 图标表。名字是**语义**（kebab-case），不是实现（XxxSvg）。
 * 加一个图标 = 在这里加一行 + 在 icons/ 加一个 svg。
 */
const GLYPHS = {
  add, archive, back, chat, check, chevronDown: chevronDown, /* …… */
} as const

export type IconName = keyof typeof GLYPHS

export interface IconProps {
  name: IconName
  /** 边长（点）；默认 16。档位见 06-icons.md §4.1。 */
  size?: number
  /** 已解析的颜色（`color('foreground')`）；默认跟随正文。 */
  color?: string
  testID?: string
}
```

⚠️ **不做 `name: IconName | (string & {})` 这种放宽**：放宽之后 `name="serach"` 拼错也不报错，
表现为「一个看不见的空图标」，而 `nsh check` 是绿的就没人查。

⚠️ **`export type IconName = keyof typeof GLYPHS`** 比手写联合类型好：
加一行自动出现在类型里，不会「加了图标忘了加类型」。

---

## 6. 每个图标都要过的一关

搬进来之后，**逐个在真窗口看一遍**。三个检查：

1. **在 14px 下还看得清吗？** 有些 24 画布的图标线宽 1.5，缩到 14 会糊成一团。
   桌面端也有这个问题，但它用的尺寸档位更大（15–16）。→ 如果糊，就把那一处从 14 提到 16，**不要重画图标**。
2. **`tintColor` 有没有漏掉某条 path？** 混合了 `stroke` 与 `fill` 的图标，如果其中一条 path 既没 `fill` 也没 `stroke`，
   会按默认 `fill: black` 渲染 —— 于是那条 path **不跟随主题色**。表现：深色主题下某个局部一直是黑块。
3. **深浅两档都对吗？** 白色图标在浅色底上等于看不见。逐个在深色档截图确认。
   → ✅ 2026-10：`dark-messages` / `dark-settings` 两张图里侧栏、工具栏、设置导航、工具卡、文件树的图标
   全部跟着主题变浅（`--icon-color` 生效，没有黑块残留）。

---

## 7. DoD 七问

| # | 问题 | 怎么答 |
|---|---|---|
| 1–3 | 圆角 / 字号 / 间距 | 不适用 |
| 4 | **对齐** | ★ 图标与文字的垂直对齐（§4.3）；图标与容器左缘的距离（侧栏行 8、按钮内部居中） |
| 5 | **颜色** | ★ 逐个报「亮 `#xxx` / 暗 `#xxx`」，确认 `tintColor` 生效（不是黑色残留）。**每个图标都要在深色档看一遍** |
| 6 | **状态** | 图标在有悬停 / 按下 / 禁用 / 选中态的容器里，颜色跟着改了吗？（例：设置导航选中时图标要变主色） |
| 7 | 动效 | 只有折叠箭头有旋转（`transform: rotate`，0.2s）；其余图标无动效 |

**额外检查**：
- 所有**文字按钮**里，凡是桌面端有图标的，逐个决定「换成图标 / 图标+文字 / 保持文字」，并说明理由；
- 至少保证这四处有图标：**侧栏新会话、工具栏五颗、输入区添加图片、设置抽屉九组**。

---

## 8. 小差异

| # | 桌面端 | NSH 端 | 为什么 |
|---|---|---|---|
| 1 | 65 个图标 | **46 个**（B1 已抽 36 个；B10/B11 再 +2） | 其余对应 C 类功能（终端、Git、浏览器、文件类型……） |
| 2 | `FileTypeIcon`（按扩展名分派，几十条 path） | 无 | 工作区文件树是 C 类 |
| 3 | `1em` 尺寸 + CSS 覆盖（可任意缩放不变糊） | 位图式 `Image` + `tintColor`（矢量，但按点算） | nsh 的 SVG 是矢量渲染，缩放不糊；差异只在「尺寸由谁定」 |
| 4 | 彩色图标（`AppLogoSvg`、`FileTypeIcon` 的部分） | 只支持单色 `tintColor` | `tintColor` 按 alpha 遮罩上色，多色图标会被压成一种颜色 |
| 5 | 部分图标有 `animation`（`git-entry-breathing`、`todo-status-spin`） | 不做 | 对应 C 类功能 |
| 6 | 24 画布的图标在 14px 下线宽变细 | 同上（照搬则一致） | 若某处看不清，**提尺寸不重画**（§6 第 1 条） |
