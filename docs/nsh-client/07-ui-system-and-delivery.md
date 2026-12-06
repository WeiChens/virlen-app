# M7 — UI 系统 + 自适应 + 打包与验收

> 前六步的产物都是「能跑」，这一步让它「能用、能装、能交付」。
> 本步仍然**不新增功能**，只做设计系统、跨尺寸适配、打包与整体验收。

## 1. 目标与验收

**一句话**：一套 token + 一层 `ui` 控件 + 三种尺寸下的布局，产出可安装包。

验收：

1. 深/浅色两套截图，看不出「临时拼的」痕迹：圆角、字号、间距、对齐、状态四组逐项过。
2. 手机（390×844）、平板（834×1112）、桌面（1280×800）三种尺寸下都能完成「连上 → 看 → 发 → 审批」四件事。
3. `nsh package` 产出至少 Windows 安装包 + Android apk（若环境具备）。
4. 每个屏幕的**动效清单**写在 `DESIGN.md` 里，且逐条在真机/真窗口上确认过。

## 2. 前置

M1–M6 全绿。

## 3. 范围

**做**
- `nsh.json` 的 `theme`（token）+ `tailwind` 扩展。
- `src/ui/` 控件层（9 个，见 §5）。
- 手机 / 桌面两套布局骨架（平板归入手机单列 + 更宽内容列）。
- `DESIGN.md`：token 表 + 动效清单 + 文案表。
- `nsh package`（Windows / Android），`singleInstance`，`updater`（可选）。

**不做**
- 不做多语言（一期中文硬编码，但**所有文案集中在 `src/domain/copy.ts`**，二期接 `nsh/i18n` 只换数据源）。
- 不做多窗口（托盘与自绘标题栏已落地：S0 第 2 步 / P2-10，见 08 §8.8 / §8.25）。
- 系统通知已落地（P2-9，**不需要** `capabilities.notifications`，见 08 §8.24）。
- 不做「设置页」（一期把「换设备 / 断开 / 清凭证」放一个 sheet 里就够）。
- 不做 3D / 终端 / diff / 文件域（见 README 的不实现表）。

## 4. Token 映射（从现有 SCSS 提取，勿自造颜色）

现有桌面端的变量在 `src/ui/styles/theme.scss`（2,334 个 class、27k 行 SCSS 我们不搬，只搬**语义**）。一期只需要下面这一列，落地形式是 **`nsh/theme.json`**（抄数值，不抄 SCSS）：

| 现有变量 | NSH theme token | 用途 |
|---|---|---|
| `--bg-primary` | `background` | 页面底 |
| `--bg-secondary` | `muted` | 分区/侧栏底 |
| `--card-bg` / `--assistant-bubble-bg` | `card` | 卡片与助手气泡 |
| `--tool-bubble-bg` | `tool` | 工具卡片（现为 #fef9c3 浅黄，保留语义） |
| `--text-primary` | `foreground` | 主文字 |
| `--text-secondary` / `--text-tertiary` | `muted-foreground` | 次要文字 |
| `--border-color` / `--border-color-light` | `border` | 分隔线 |
| `--primary` / `--primary-fg` | `primary` / `primary-foreground` | 主按钮、发送 |
| `--hover-bg` / `--active-bg` | 用 `hover:` / `active:` 变体 | 交互态（**不新增 token**） |
| `--accent-warn` | `warning` | 高风险审批、压缩中 |
| 错误红 | `destructive` | 错误条、失败标记 |
| `--inline-code-bg` / `--inline-code-color` | `code` / `code-foreground` | 行内代码 |

写法约定：**页面与控件里不允许出现十六进制/RGBA 字面量**（数据色如用户头像除外）。缺的角色先加进 theme，再改页面。

## 5. `ui` 层控件（9 个，先建再写页面）

| 控件 | 变体 | 用在哪 |
|---|---|---|
| `Screen` | — | 安全区 + 背景 + 单列内容列（桌面加最大宽度） |
| `AppBar` | `title` / `back` / `trailing` | 会话页、卡片页 |
| `Button` | `primary` / `secondary` / `ghost` / `danger`，`size: sm\|md` | 全局 |
| `IconButton` | — | 返回、停止、展开 |
| `Icon` | 一套 SVG（不搬旧项目的 100+ 个 svg 组件，只搬本期用到的 6 个：back/stop/send/expand/check/close） | 全局 |
| `Card` | `flat` / `bubble` / `tool` | 消息行、工具卡片 |
| `Badge` | `neutral` / `warn` / `danger` / `success` | 工作中、风险等级、运行态 |
| `Banner` | `error` / `info` | 错误条、压缩中 |
| `EmptyState` | — | 无会话、无消息、未连接 |

纪律（NSH Coding Guides）：控件只接 `variant` / `size` / 状态 / slots，**不接颜色与圆角**；页面只 import `ui/`，不直接用 `nsh/base` 的控件，也不在页面里重设样式。缺一个外观 → 先在 `ui/` 加变体。

| 语义控件 | 必须用 NSH 的，不许自己拼 |
|---|---|
| 选择（换设备、选压缩方式） | `Select` |
| 长按/右键菜单 | `Menu` / `ContextMenu` |
| 底部面板（设置 sheet） | `Sheet` |
| 危险操作确认 | `AlertDialog` |
| 输入框 | `Input` |
| 列表 | `List`（M3/M4 已是） |

## 6. 自适应

| 尺寸 | 骨架 |
|---|---|
| 手机（<600） | 单列：会话列表与对话是两个页面，`NavStack` 返回手势 |
| 平板（600–1024） | 单列 + 内容最大宽度 720，会话列表仍为独立页 |
| 桌面（≥1024） | 双栏：左 260 会话列表（可折叠）+ 右对话；`platform.desktop` 分支 |

规则：
- 分支只用 `platform.desktop` 与 Tailwind 断点，**不要**在组件里读 `window.width` 做 if。
- 审批卡片在手机上走 `Sheet`（避免遮挡正文），桌面上走 `Overlay` 锚定在输入框上方。
- 键盘：`Esc` 关浮层；`Enter` 发送（IME 组合期除外）；`Tab` 顺序在自定义控件里手动保序（`ui` 控件必须带 role/name，否则屏幕阅读器读不出）。

## 7. 动效清单（写进 `DESIGN.md`，逐条上机确认）

| 状态变化 | 工具 | 令牌 |
|---|---|---|
| 发送按钮 → 停止按钮 | 图标切换 + `scale` 0.94→1 | `motion.press` |
| 新消息入流 | 淡入 120ms + 位移 6px | `motion.enter` |
| 流式正文追加 | **无动画**（每帧变，动画只会抖） | — |
| 工具卡片展开 | 高度动画（`Collapsible`） | `motion.expand` 220ms |
| 审批卡片出现 | 从 input 上方滑入 + 淡入 | `motion.enter` |
| 卡片被电脑处理 | 淡出 160ms + 高度收起 | `motion.exit` |
| 错误条 | 滑入，且不自动消失（要读） | `motion.enter` |
| 上滑回补 | **无动画**，保持滚动位置即静默 | — |
| 会话行按下 | `active:` 底色 | — |

必须遵守：读系统 `reduce motion` 时全部退化为瞬时切换。

## 8. 交付（打包）

`nsh/nsh.json` 关键键（app 根 = `nsh/`，与仓库根的 `package.json` / `tsconfig.json` 无任何关系）：

```json
{
  "name": "Virlen", "id": "cn.virlen.remote", "version": "0.1.0", "build": 1,
  "nsh": ">=0.5",
  "theme": "theme.json",
  "singleInstance": true,
  "window": { "title": "Virlen", "defaultSize": { "width": 1100, "height": 760 },
              "minSize": { "width": 380, "height": 560 } },
  "capabilities": {
    "network": { "hosts": ["virlen.cn", "*.virlen.cn"] }
  }
}
```

关于 `capabilities`（门 B 下已经很小）：

- RTC / 信令 / ICE 全在 `ext/virlen-webrtc` 这个 **nshm crate** 里，Rust 是 native code、走 app 的信任，**不受 `capabilities.network` 约束**（该门只管 TS 侧的 `fetch` / `websocket` / 图片 / `net.connect`）。
- 上表里那两条只是留给今后可能出现的**TS 侧**探活（如 `/status` 在线状态）—— 现在甚至可以不写。
- ⚠️ **不要写 `"*"`**。门 A（局域网 WS）才需要它；既然定了门 B，宽泛授权只是白送风险。

打包与验证：
- `nsh package --target windows` → 安装包 + 启动即连；
- `nsh package --target android` → 小屏真机跑一遍「连 / 看 / 发 / 批」；
- `nsh package --target web`（可选，用来给同事快速试用，不含本机存储能力）。
- `updater` 一期不配（版本还是 0.x，手工发）。

## 9. 整体验收（M1–M7 一次性过一遍）

| # | 场景 | 判据 |
|---|---|---|
| 1 | 全新设备首次配对 | 粘贴配对串 → 上线 < 60s（含电脑端确认） |
| 2 | 二次启动 | 免配对直连，< 3s 出会话列表 |
| 3 | 打开 2000 条会话 | 首屏 < 600ms，上滑回补不跳 |
| 4 | 发送并看流 | 正文逐字、工具行出现又消失、定稿无重复 |
| 5 | AI 提问 | 卡片可答，桌面端同步消失 |
| 6 | 高风险命令 | 未勾选不能允许；勾选后电脑端放行 |
| 7 | 拔网 / 关电脑 | 3 次退避后回登录页并说人话，不白屏 |
| 8 | 被顶号 | 明确提示，不自动重连 |
| 9 | 中文输入 | 拼音组合期 Enter 不发；粘贴大段不卡 |
| 10 | 深/浅色 + 三种尺寸 | 布局不破，字不裁，按钮不挤压 |

性能观察项（记录数字，不设门槛，用于决定二期要不要做优化）：首屏时间、1000 条窗口内存、5k 字消息流式（`TextView` 每帧重解析）的单帧耗时与 CPU。

## 10. 风险与退出条件

| 风险 | 应对 |
|---|---|
| NSH 的 Windows 后端（Direct2D 自绘）中文字形/换行异常 | M7 第一件事就是三种字号 × 中英混排截图；异常则上报并考虑限制字号范围 |
| `TextView` markdown 每帧重解析开销 | 已拍板：不换方案，只带数字进报告；真需要优化时按 M4 §6.6 的三档顺序做 |
| 打包签名证书 / Android keystore 不在本机 | 明确记录为交付阻塞项，不用「先不签」糊过去 |
| TURN 中继画质/延迟在弱网下不如直连 | 登录页/设置页展示当前链路类型（直连/中继），让用户能判断而不是把卡归为 bug |

## 11. 落地情况（2026-10）

### 11.1 产物

| 文件 / 目录 | 内容 |
|---|---|
| [`nsh/DESIGN.md`](../../nsh/DESIGN.md) | token 表 · 控件表 · 自适应 · 动效清单 · 文案口径 · 已知偏差 |
| `nsh/theme.json` | 新增 `tool` / `warning*` / `success*` / `destructive-soft` / `destructive-foreground` / `code*`（值取自桌面端 `theme.scss`） |
| `nsh/src/ui/` | `screen` · `app-bar` · `button` · `icon-button` · `icon`(+6 个 SVG) · `card` · `badge` · `banner` · `empty-state` · `text-field` · `motion` · `tokens` · `index` |
| `nsh/src/domain/layout.ts` | 双栏判据（纯函数）+ 侧栏两档宽度 |
| `nsh/src/screens/shell.tsx` | 单列 / 双栏骨架（`App.tsx` 与无头用例**共用同一份**） |
| `nsh/src/dev/ui-probe.tsx` | 控件层的两条运行时假设（class 能变、语义色类存在） |
| `nsh/nsh.json` | `id` 改为 `cn.virlen.remote`；加 `nsh` / `singleInstance` / `window`（`1100×760`，最小 `380×560`） |

五个页面（登录 / 列表 / 会话 / 卡片 / 诊断）已全部改用 `ui/`：不再拿 nshm 的 `Badge`
当按钮（动作归 `Button`、状态归 `Badge`），不再用十六进制字面量与行内圆角/内距。

### 11.2 三个框架事实（不写下来一定会再踩）

1. **`var(--token)` 不是合法的样式值**。nsh 按颜色解析样式值，`var(...)` 被当作非法值
   **静默丢弃**（只在无头日志里留 `warn invalid value for style`），表现是「什么都没上色」。
   合法写法只有类名与 `token()`（已解析颜色）。
2. **组件体只跑一次，props 不是响应式的**。把 `props.variant` 先取成局部常量再进 JSX，
   值会冻在第一次：实测 `Card` 的 `option → selected` 不换底色，且不报任何错。
   一律写成 `lookOf()` 这种函数，让属性表达式每次现读。
3. **`class` 的表达式重算真的会改外观**（`flat → tool` 实测生效），`classList` 不存在。
   第 3 条是控件层的前提，`src/dev/ui-probe.test.tsx` 专门钉住它。

### 11.3 与计划的偏差（9 条）

1. **`motion.exit`（卡片淡出 160ms）没做**：卡片生命周期在 `state/interactions.ts`，
   要淡出就得让「电脑已处理」的卡片多留 160ms，还要防重连时复活 —— 收益不抵复杂度。
2. **工具卡展开无高度动画**：`Collapsible` 需要固定高度，而这里是任意长度的 Markdown。
3. **新消息逐行淡入没做**：`List` 回收单元格，动画会在往回滚时重播（比不做更差）。
4. **审批卡片仍内联，没走 Sheet / Overlay**：① 卡片区已有 280pt 封顶（M6 实测：盖住输入区
   就发不出去）；② Sheet 是模态，而 AI 卡住等审批时用户还要读上下文；③ 一次常连着来几张，
   模态会变成「关一张开一张」。计划里「避免遮挡正文」这个目的已由封顶 + 内部滚动达成。
5. **断点不用 Tailwind**：nsh 没有响应式前缀（`md:` 一类不生效），改为 `platform.desktop` +
   `windowSize()` + 纯函数 `layoutFor()`（用例可钉住）。
6. **`ui/` 多了一个 `TextField`**（计划是 9 个）：输入框的外观原本在会话页与提问卡各写一遍。
7. **`Badge` 换成自绘**：nshm 的 `Badge` 带 `onPress`，被当按钮用了半个项目；现在它是纯状态。
8. **桌面侧栏不折叠**：只做两档宽度（280 / 220），窗口 < 700 时整页退回单列 —— 折叠按钮
   需要「布局状态」这个概念，一期没有设置页承载它。
9. **`capabilities.network` 没写**：RTC / 信令 / ICE 全在 nshm（原生，不受该门约束），
   TS 侧没有任何网络请求；按最小授权不声明（计划里也是「现在甚至可以不写」）。

### 11.4 打包实测（Windows）

**第一轮（M7，本机没装 Inno Setup）**：只写到 `.iss` 就停，退出码 1 —— 那次 1 是真的「没编译器」。

```
nsh package --target windows
✓ built the release runner for Windows (5m 34s)
✓ packaged .nsh\out\Virlen and .nsh\out\Virlen.zip
warn wrote .nsh\out\Virlen.iss but not the installer: install Inno Setup 6 …
```

**第二轮（P2-11，2026-10）**：把 Inno Setup 6.7.4 装到**默认位置**（`nsh` 按 `PATH` → `ProgramFiles(x86)` /
`ProgramFiles` / `LOCALAPPDATA` 找 `ISCC.exe`，装到别处等于没装），同一条命令出齐三个产物：

```
✓ built the release runner for Windows (9m 7s)
✓ packaged .nsh\out\Virlen and .nsh\out\Virlen.zip (1.1s)
✓ built the installer .nsh\out\Virlen-setup.exe (20.2s)
```

- 产物：`.nsh/out/Virlen/`（`Virlen.exe` 94.6 MB + `nsh/bundle.nshc` + `assets/`）· `.nsh/out/Virlen.zip`（38.8 MB）·
  `.nsh/out/Virlen-setup.exe`（27.7 MB）· `Virlen.iss`。
- **退出码不等于结果**：后台跑同一条命令时报过 exit 1，而四个 ✓ 全在、产物齐全 —— `nsh` 自己返回 0，
  是 PowerShell 5.1 的 `-Command` 把「原生命令写 stderr + `*>` 重定向」折成错误记录后报的 1。判成功看 ✓ 与产物。
- 装机：`/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /SP-` exit 0，per-user 落到 `%LOCALAPPDATA%\Programs\Virlen`，
  快捷方式带 `AppUserModelID=cn.virlen.remote`（通知 / 托盘的前提）。手验结果见 [`08` §8.26](08-host-spike.md)。
- **签名**：`Virlen-setup.exe` 未签名（没有代码签名证书），SmartScreen 会拦一次；不属于本项的验收面。
- Android：本机没有 SDK / keystore，未跑（`--target android` 需要设备与签名）。
- 链上 `virlen-core` 之后的体积与原生 DLL 口径见 [`08-host-spike.md`](08-host-spike.md) §3.1（exe 59 → 93 MB，且 `DirectML.dll` 不进包）。

### 11.5 用例（新增 10，总 144）

| 面 | 用例 |
|---|---|
| `domain/layout.test.ts`（3） | 只有「桌面 + ≥700」才双栏；手机/平板永远单列；侧栏两档宽度 |
| `dev/ui-probe.test.tsx`（2） | class 重算真的改外观；`accent` / `warning-soft` 能当类名用 |
| `dev/sessions-harness.test.tsx`（+5） | 桌面 1280 双栏（列表常驻 + 右栏对话 + 返回回空态）· 手机 390 单列翻页 · 拖窄到 660 退回单列 · 选项行选中前后底色不同 · `ui/Button` 仍是 `role=button` |

### 11.6 仍未验证（据实）

1. **真窗口从没跑过**：`nsh run` 需要人工看。三种字号 × 中英混排、深浅色两套截图、
   `TextView` 里中文长命令的折行 —— 全部未看（与 M4 §8 同一条手验项）。
2. **SVG 图标的 tint 只在无头环境验过**（模板色取自 `token()`）；Windows Direct2D 下的实际
   渲染（尤其深色档）没看过。
3. **「安装 → 启动即连」这条验收仍没走过**：安装包已出并真装过（§11.4 / 08 §8.26），但「连」要真信令 +
   真设备（第 5 条）；装好的这一份验的是本机模式（引擎在自己进程里）。
4. **深色档的取色**：`destructive` 在深色用 `color-mix` 派生（照搬桌面端），nsh 是否支持
   `color-mix` 未单独验证 —— 无头日志里没有对应的告警，但也没有截图。
5. 真机手验的唯一大风险未变：**真信令 + 真电脑端从未连过**（M2 遗留）。
