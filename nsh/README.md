# Virlen NSH —— Virlen 的 NSH 客户端（guest 端）

Virlen（未霖）的第二个前端：和手机端一样，是**连到桌面端**（`virlen-app` Tauri 宿主）的 guest。
它不是桌面端的替代品，也不复用桌面端的 UI：桌面端那 68.9k 行 React + MobX + SCSS 在这里全部作废。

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
│   ├── domain/              纯函数：行拼装 / delta 对齐 / 窗口运算 / 运行态视图 / Enter 判定 / 交互文案 / 会话入口 / 文案
│   ├── state/               应用状态：connection / sessions / chat（含发送与运行态）/ interactions（待应答）/ devices / identity / persist
│   ├── ui/                  app 自己的控件层
│   ├── dev/                 无头 UI 用例的入口（不在 App 的模块图里，不打包；带一条内存链路当电脑端）
│   └── screens/             connect / sessions / chat（composer、runtime-banner、streaming-tail）/ interactions（卡片）/ probe
└── ext/virlen-nsh-native/   app 自带的 Rust（nshm）：信令 + WebRTC DataChannel
    ├── src/                  probe / signaling / ice / peer / transport
    └── src/e2e/              本地假信令服务 + 端到端用例（仅 test 编入）
```

## 跑

```sh
nsh check        # cargo check + tsc（唯一的类型检查）
nsh build        # 打包器的错误（check 看不到 View 里的文本）
nsh test         # 先 cargo test，再 *.test.tsx（无头）
nsh run          # 真窗口；--target ios / android / web / macos / linux / windows
```

首次 `check` / `test` 会编译 nsh-core 与宿主，一分钟以上；之后复用。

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
