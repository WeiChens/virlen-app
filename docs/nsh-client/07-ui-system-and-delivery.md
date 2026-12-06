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
- 不做托盘 / 多窗口 / 自绘标题栏（`nsh.json` 的 `window` 用默认值即可）。
- 不做系统通知（需要 `capabilities.notifications`，二期一并考虑）。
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
