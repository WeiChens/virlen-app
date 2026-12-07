# Virlen NSH —— Virlen 的 NSH 客户端（guest 端 + 本机模式）

Virlen（未霖）的第二个前端：和手机端一样，是**连到桌面端**（`virlen-app` Tauri 宿主）的 guest。
它不是桌面端的替代品，也不复用桌面端的 UI：桌面端那 68.9k 行 React + MobX + SCSS 在这里全部作废。

> 「NSH 当宿主（替换 Tauri）」的前置未知项已单独验过：`virlen-core` 未改一行就能在 nsh 进程内跑完
> 一轮引擎（工具 / SQLite / 事件回投全通），见 [`docs/nsh-client/08-host-spike.md`](../docs/nsh-client/08-host-spike.md)。
> 第 1 步（「引擎 + 会话」最小闭环）已落地为**本机模式**：现在是**首页**（一开就是对话），引擎、库、事件全在
> 当前进程（见 08 §8）。那段代码在本 crate 的 `core-spike` feature 下（默认**开**，见下方「跑」）。
> 配置来源：演示条上的「导入桌面端配置」—— 只读复制桌面端数据根里的白名单键，空表才写（见 08 §8.6）。
> 导入之后顶栏「模型」还能换（清单不回传密钥，见 08 §8.7）。
> 界面按「和 Tauri 客户端同形」做：自绘标题栏 + 左侧栏 + 主区（气泡 / 工具卡 / 输入区），见 08 §8.8。
> 配置不再只能靠导入：顶栏「设置」→ Provider 面板可以加一家 / 改密钥 / 删一家（清单只给尾号掩码，
> 还可以拉模型列表与验证连接），见 08 §8.9。
> 模型与推理强度是**会话级**的（与桌面端同口径）：模型面板里换完只影响当前会话，端级默认只决定新会话，
> 见 08 §8.10。
> 侧栏可以搜索、按时间分组，并能改名 / 删除会话（入口在侧栏底部，删除两段确认），见 08 §8.11；
> 还可以置顶（单独一组在最上）与归档（默认收起来，可开关找回），见 08 §8.12。
> 侧栏本身可拖宽（180–500）/ 可收起，宽度与收起态跨启动保留（`Storage` 的 `host.sidebar`），见 08 §8.13。
> 输入草稿按会话分开存（切走再切回不丢，也不串到别的会话），光标也一起记住、切回来接着改，见 08 §8.14 / §8.18。
> 消息可以检索（工具栏「搜索」→ 跨会话 / 当前会话），点一条命中就跳到那个会话的那条消息上，见 08 §8.15；
> 检索还能翻页（底部「加载更多」）、按角色过滤（全部 / 我 / AI / 工具），命中片段会高亮，见 08 §8.20。
> 主区那几块都能用快捷键到：`mod+n` 新会话 · `mod+p` 检索 · `mod+b` 收起侧栏 · `mod+k` 侧栏搜索 ·
> `escape` 逐级退（键位表在 [`DESIGN.md`](DESIGN.md) §8），见 08 §8.16。
> 改文件的工具卡（`edit_file` / `write_file`）展开后是**行级 diff**（增/删两档底色、等宽、行号），见 08 §8.19。
> 输入框可以带图（「添加图片」→ 缩略图 → 发送），气泡里的历史图也会直接显示（字节落附件目录，库里只存引用），见 08 §8.21。
> 上下文档了可以手动压缩（工具栏「压缩」→ 当前占用 + 两种方式：AI 摘要 / 正文压缩）：旧消息不删、
> 只往末尾追加一条摘要，之后发给模型的就只剩它；摘要卡在消息流里是折叠的，点开才看全文，见 08 §8.22。
> 会话的工作目录可以选（工具栏「目录」→ 手填绝对路径或点「最近用过」）：它是工具的沙盒根，
> 也决定系统提示词里的路径与项目规则从哪来 —— 所以只在会话开始前（0 条消息）能改，见 08 §8.23。
> 窗口不在前台时，一轮跑完或审批卡到达会发一条系统通知（点它切回那个会话）；开发宿主里通知恒不可用，
> **装好的本端已验**到 Windows 通知历史库里有实体（标题 / 正文 / `launch=run:<sessionId>`），见 08 §8.24 / §8.26。
> 托盘常驻（菜单「显示主窗口 / 退出」）：**关闭按钮不再退出，而是藏到托盘**，引擎与正在跑的一轮继续；
> 再次启动会直接把窗口叫回来（同一 pid / 同一 hwnd）；托盘图标已目视确认，见 08 §8.25 / §8.26。
> 安装包：`nsh package --target windows` 会出 `Virlen-setup.exe`（Inno Setup 6 装在**默认位置**即可；
> per-user、**未签名**），已静默装过一次并手验，见 08 §8.26。

方案与分步实施计划见 [`docs/nsh-client/`](../docs/nsh-client/README.md)。

## 为什么是独立工程

`nsh/` 与仓库根的 `src/`（Tauri 前端）、`src-tauri/`（Rust 宿主）**零引用**：

- 根 `tsconfig.json` 的 `include` 只含 `src`、`vitest` 只扫 `src/tests`、`vite` 入口是 `index.html` → NSH 的文件不会进这些工具；
- 反过来，`nsh/` 也不 import 根工程的任何东西。需要相同逻辑时**拷一份**并标来源（`src/copied/`）；
- 删掉整个 `src/` 与 `src-tauri/`，`nsh/` 仍然能 `check` / `build` / `test` / `run`。

护栏：`node scripts/assert-isolation.mjs`（CI 必跑，`nsh test` 之前跑一遍）。

## 目录

```text
nsh/
├── nsh.json                 app 根（"theme" 指 theme.json；Rust 侧网络不受 capabilities 约束）
├── App.tsx                  入口：mount(<Window id="main">…)
├── DESIGN.md                设计系统：token 表 / 控件表 / 自适应 / 动效清单 / 已知偏差
├── theme.json               设计令牌（light/dark；值抄自桌面端 src/ui/styles/theme.scss）
├── tsconfig.json            只覆盖 nsh/（.nsh/tsconfig.json 由 nsh 生成，别手改）
├── scripts/
│   ├── sync-remote.mjs      virlen-remote 协议层同步（vendored）
│   ├── remote-index.template.ts  vendored 层的 barrel 模板（手写，非上游）
│   └── assert-isolation.mjs 隔离护栏
├── src/
│   ├── shared/remote/       ★ vendored 协议层（勿手改，带版本戳）
│   ├── shared/transport/    Transport 的 Rust 适配（M1b）
│   ├── copied/              从 /src 拷来的逻辑（带来源戳，拷贝即分叉）
│   ├── domain/              纯函数：行拼装 / delta 对齐 / 窗口运算 / 运行态视图 / Enter 判定 / 交互文案 / 会话入口 / 侧栏分组与搜索 / 文案
│   ├── state/               应用状态：connection / sessions / chat（含发送与运行态）/ interactions（待应答）/ host（本机模式）/ ui-prefs（侧栏宽度与收起态）/ devices / identity / persist
│   ├── desktop/             桌面外壳：托盘 / 关闭 = 藏托盘 / 再次启动（`shell.ts`，P2-10）
│   ├── ui/                  控件层：screen / app-bar / title-bar（窗口标题栏）/ button / icon-button / icon(+svg) / card / badge / banner / empty-state / text-field / motion / tokens
│   ├── dev/                 无头 UI 用例的入口（不在 App 的模块图里，不打包；带一条内存链路当电脑端）
│   └── screens/             connect / sessions / chat（composer、runtime-banner、streaming-tail）/ interactions（卡片）/ host（本机模式：sidebar / messages / composer / model-panel / provider-panel / search-panel）/ probe / shell（单列与双栏骨架）
└── ext/virlen-nsh-native/   app 自带的 Rust（nshm）：信令 + WebRTC DataChannel + 本机引擎宿主
    ├── src/                  probe / signaling / ice / peer / transport / host（常驻宿主）
    ├── src/core_spike.rs     宿主可行性 spike（feature core-spike：core 链进来跑一轮引擎）
    └── src/e2e/              本地假信令服务 + 端到端用例（仅 test 编入）
```

## 跑

```sh
nsh check        # cargo check + tsc（唯一的类型检查）
nsh build        # 打包器的错误（check 看不到 View 里的文本）
nsh test         # 先 cargo test，再 *.test.tsx（无头）
nsh run          # 真窗口；--target ios / android / web / macos / linux / windows
nsh package --target windows   # 产物在 .nsh/out（含 Virlen-setup.exe；Inno Setup 6 需在默认位置，见 08 §8.26）
```

首次 `check` / `test` 会编译 nsh-core 与宿主，一分钟以上；之后复用。

### 带不带 `virlen-core`（feature `core-spike`）

`ext/virlen-nsh-native` 的 `core-spike` feature **默认开着**：它把 `src-tauri/virlen-core` 链进来，
用来验证「NSH 能不能当宿主」（见上面那份 spike 文档）。代价很实在——依赖图从 ~60 个 crate 涨到
**413 个**，`nsh check` 首次要 **1m 23s**，debug 产物多 ~90MB，而且 `ort` / `office_oxide` /
`allocator-api2` / `quasivision` 必须钉在 App 用过的版本（否则 nsh 的 shim 工作区会解析到新版直接编不过）。

只想跑客端时关掉它 —— 但**本机模式与它同一个 feature**，关掉要一并拆掉这几处（否则 TSX 拿不到 `HostEngine`）：

```sh
# ext/virlen-nsh-native/Cargo.toml → default = []
# 删：src/dev/core-spike.test.tsx、src/dev/host-harness{,.test}.tsx、src/dev/host-models-harness{,.test}.tsx、
#     src/dev/host-shell-harness{,.test}.tsx、src/dev/host-providers-harness{,.test}.tsx、src/state/host{,.test}.ts、
#     src/domain/host-messages.ts、src/screens/host/、ext/.../src/host.rs
# 改：App.tsx（host 页与 HostStore、Window 的 titleBar）、screens/connect.tsx（「本机模式」按钮）、
#     ui/index.ts（TitleBar 导出）、ui/title-bar.tsx
```

## 升级 vendored 协议层（`src/shared/remote/`）

唯一源是 npm 包 `virlen-remote`，不是 `/src`（桌面端也引这个包）。

```sh
# 仓库根
pnpm add virlen-remote@<新版>
# nsh/
node scripts/sync-remote.mjs     # 重新生成（先清空，避免上游删除的文件残留成幽灵实现）
nsh check                        # 协议层有 breaking change 时从这里暴露
```

**不要手改** `src/shared/remote/` 下的任何文件：`VERSION` 与每个文件的头戳由脚本写，
护栏会按 `VERSION` 校验每个文件 —— 改了就走不过隔离检查。

搬入范围（`scripts/sync-remote.mjs` 里有逐条理由）：`protocol/*` 全量 +
`transport/{types,memory,ice,transfer-tier}.ts`。
`rtc` / `signaling` 由 Rust 实现（TSX 没有 `RTCPeerConnection` / `EventSource`），
`broadcast` / `link-kind` / `testing/mock-host` 本端没有对应环境。

⚠️ barrel（`src/shared/remote/index.ts`）是 **由 `scripts/remote-index.template.txt` 生成的**：
要新导出什么，必须改模板 —— 只改 `index.ts` 会在下一次同步时被覆盖。

## 纪律

1. **跨目录 import 一律打回**，改为拷贝 + 来源戳（`copied/*.ts` 的文件头）。
2. **拷贝即分叉**：`copied/` 下的文件不随上游同步，承认它分叉比假装同步安全。
3. **不搬会变成第 N 份实现的逻辑**：消息折叠判据（已有三份）、虚拟列表（依赖 DOM 实测）。
4. `nsh/` 下不许出现 `package.json`（根 `pnpm-workspace.yaml` 会把它当候选包）。
5. 文案一期中文硬编码在 `src/domain/copy.ts`，不搬桌面端 223KB 的 i18n JSON。
6. **页面只 import `ui/`**，不直接用 `nsh/base` 的 `Button`，也不在页面里拼颜色 / 圆角；
   缺一个外观 → 先在 `ui/` 加变体。颜色只许写类名或 `color('token')`（**不许写 `var(--x)`**，
   它会被当成非法值静默丢弃 —— 见 `nsh/DESIGN.md` §1）。
7. **流式的开关用 `<If>`，不用三元**：`{cond() ? <A/> : null}` 在值一变时是**整块重插**
   （`TextView` 从头解析 Markdown、选中与滚动位置一起丢），只有 `<If when={…}>` 是「只在真翻的时候换分支」。
   流式期间每 33ms 变一次的东西（正文 / 思考）必须走后者；挤接口径只有一处：
   `domain/host-messages.ts` 的 `applyAssistantPatch`（引擎只回增量 `contentDelta` / `reasoningDelta`，
   定稿帧才给全文）。见 `docs/nsh-client/08-host-spike.md` §8.33。
