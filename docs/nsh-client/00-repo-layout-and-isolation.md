# M0 — 落地位置与代码隔离（`/nsh` 独立工程）

> 这一步不写业务代码，只定**边界**。做错的代价是后面半年都在拆依赖。
> 结论先说：`/nsh` 与 `/src`（Tauri 前端）**零引用、零共享构建、零共享包**；需要相同逻辑的，**拷一份进来**并写明来源。

## 1. 目标与验收

**一句话**：`/nsh` 是一个自成一体的 NSH 工程，删掉整个 `/src` 与 `/src-tauri` 它仍然能构建、测试、打包。

验收（四条硬检查，进 CI）：

1. `grep -r "from '@/" nsh/` → 0 命中（不引用 Tauri 侧的路径别名）。
2. `grep -rE "\b(mobx|react|@tauri-apps|three|xterm|monaco)" nsh/src` → 0 命中（不引用 Web 生态）。
3. 根 `pnpm test` / `pnpm build` 的行为与加 `/nsh` **之前完全一致**（不因新目录变慢、变红）。
4. `nsh check && nsh build && nsh test` 在 `nsh/` 下独立通过。

## 2. 布局

```text
virlen-app/                     ← 仓库根（pnpm + Tauri 工程，行为不变）
├── src/                        Tauri 前端（React + MobX + SCSS）—— NSH 端**不引用**
├── src-tauri/                  Rust 宿主 + virlen-core —— NSH 端**不引用**
├── docs/nsh-client/            ← 本套文档
└── nsh/                        ★ NSH 端独立工程（新）
    ├── nsh.json                NSH 工程根（app 的根 = 这个目录）
    ├── App.tsx                 入口：mount(<Window id="main">…)
    ├── tsconfig.json           只覆盖 nsh/（不 extends 根 tsconfig）
    ├── .gitignore              .nsh/  target/  dist/
    ├── README.md               如何跑、如何升级 vendored 协议层
    ├── scripts/
    │   ├── sync-remote.mjs     从 node_modules/virlen-remote 同步协议层
    │   ├── remote-index.template.txt  vendored 层的 barrel 模板（手写，非上游）
    │   └── assert-isolation.mjs  ★ 隔离护栏（§5）
    ├── src/                    （M1 起逐步填）
    │   ├── env.d.ts            ★ 补 NSH 缺的全局类型（Crypto），见 M1 §9
    │   ├── shared/remote/      ★ vendored（勿手改，带版本戳）
    │   ├── shared/transport/   自家传输适配
    │   ├── shared/endpoint.ts  Endpoint + 带类型的 caller/events
    │   ├── domain/  state/  ui/  screens/
    │   └── copied/             ★ 从 /src 拷来的逻辑（带来源戳，见 §4）
    ├── tests/                  纯逻辑测试（*.test.ts，nsh test 扫）
    ├── theme.json              token 值（从 src/ui/styles/theme.scss 抄数值）
    └── ext/virlen-nsh-native/  ★ app 自带的 nshm crate（`nsh init --template mixed` 生成，
                                不是文档早期写的 ext/virlen-webrtc，见 M1 §9）
```

**`nsh/` 里不要出现 `package.json`**：根 `pnpm-workspace.yaml` 存在（虽然只配 `allowBuilds`），放一个 package.json 会让 pnpm 有把它当包解析的机会。NSH 不需要它 —— `tsconfig.json` 足够编辑器工作。

## 3. 为什么根工程不会被打扰（已实测，不是假设）

| 工具 | 配置 | 是否扫到 `nsh/` |
|---|---|---|
| `tsc`（`pnpm build` 第一步） | 根 `tsconfig.json`：`"include": ["src"]` + `"rootDir": "./src"` | **不扫**。若把 `nsh/` 加进 include，两套 JSX 运行时（`react-jsx` vs NSH 编译器）会立刻互殴 |
| `vitest` | `include: ['src/tests/**/*.test.ts(x)']` | **不扫**。NSH 的 `*.test.tsx` 用 `nsh/test`，被 vitest 捡到必红 |
| `vite` | 入口 `index.html` → `src/main.ts` | **不扫**（不在模块图里） |
| 根 `Cargo` workspace | `src-tauri/Cargo.toml` 的 `[workspace]` | **不扫**（`nsh/ext/*` 不在其目录树内） |

两处**可选**的 1 行配套（要改的是桌面端配置，故单独列出，需你点头）：

- `vite.config.ts` 的 `server.watch.ignored` 加 `'**/nsh/**'`：只影响 dev 时的文件监听（省掉无意义的 chokidar 事件）。
- 根 `.gitignore` 加 `nsh/.nsh/`、`nsh/target/`、`nsh/dist/`：NSH 的生成物（类型声明、构建产物）不该进版本库。

> `nsh/ext/virlen-webrtc/Cargo.toml` 建议自带一个空 `[workspace]` 表自保：cargo 会向父目录找 workspace root，仓库根虽然没有 `Cargo.toml`，但 `E:\code\virlen\` 这一层将来若出现 workspace，会把 crate 抢过去并报「not a member」。一行代价，省一次莫名报错。

## 4. 拷贝清单（copy-on-write，**不镜像**）

对比过：真正值得从 `/src` 搬的**只有两样**，因为桌面端那 68.9k 行 UI（React 组件 / MobX store / 27k 行 SCSS）在 NSH 里全部作废，而协议层的来源不是 `/src` 而是 npm 包。

| 类别 | 源 | 落到 | 处理方式 |
|---|---|---|---|
| **协议层** | `node_modules/virlen-remote/src/**` | `nsh/src/shared/remote/` | **vendored + 脚本同步**（唯一源在上游包，见 M1 §5） |
| **时间格式化** | `src/utils/time.ts` | `nsh/src/copied/time.ts` | 拷逻辑，把 `t()/tpl()` 换成 `nsh/src/domain/copy.ts` 里的常量字符串（一期中文硬编码） |
| **主题 token 值** | `src/ui/styles/theme.scss`（只抄数值） | `nsh/theme.json` | 抄 15 个角色的颜色，**不抄 SCSS**（映射表见 M7 §4） |
| **工具中文名** | `src/infrastructure/tools/labels.ts` | `nsh/src/copied/tool-labels.ts` | **二期**再拷（一期只显示工具名原文） |
| 文案口径 | `virlen-mobile/src/lib/messages.ts`（`runningToolLabel` 等） | `nsh/src/domain/copy.ts` | 参照而非拷包（`virlen-mobile` 不是 npm 包），只搬文案与截断规则 |

### 明确**不拷**的（会变成第 N 份实现，或依赖 DOM）

| 项 | 理由 |
|---|---|
| 消息折叠判据（`rows.ts` / `message-rows.ts` / Rust `visible.rs`） | 已经是**三份**实现，改一次要同步三处。NSH 端一期**不做折叠**（工具卡片"一行摘要 + 点开看全文"是交互，不是折叠判据），从根上避免第四份 |
| `use-virtual-list.ts` / 任何 `getBoundingClientRect` 逻辑 | 依赖 DOM 实测高度，NSH 用 `List` 的回收模型 |
| 全部 React 组件、MobX store、SCSS | 语义不兼容（组件只跑一次 + signals） |
| `src/bridge/**` | 那是**电脑侧 host** 的实现，NSH 端是 guest，方向相反 |
| `src/ui/i18n/**`（223KB en-US.json） | 一期中文硬编码；二期接 `nsh/i18n`（`locales/` 目录）时再统一，别先搬一份 JSON |

### 拷贝纪律（写在每个 `nsh/src/copied/*.ts` 文件头）

```ts
// copied from virlen-app/src/utils/time.ts @2026-10 — 一份快照，不随上游同步。
// 语义变更（时间分档 / 文案）需人判断是否跟随；纯格式化改动不必。
```

即：**拷贝即分叉**。承认它分叉，比假装它同步要安全 —— 假装同步的结果是没人知道哪份是对的。

## 5. 隔离护栏（`nsh/scripts/assert-isolation.mjs`）

扫 `nsh/src/**/*.{ts,tsx}` 与 `nsh/*.{ts,tsx,json}`，命中即失败（退出码 1，打文件名 + 行号）：

| 规则 | 拦的是 |
|---|---|
| `from '@/'`、`require('@/'` | 根 tsconfig 的路径别名（跨到 `src/`） |
| 相对 import **解析后离开 `nsh/`**（`resolve(dirname(file), spec)` → `relative(nsh/, target)` 以 `..` 开头） | 越界到 `src/` / `src-tauri/` / 仓库根任意位置 |
| `mobx`、`react`、`react-dom`、`@tauri-apps` | Web 生态依赖（NSH 无 npm UI） |
| `monaco`、`xterm`、`three`、`pdfjs`、`echarts` | 本期明确不实现的能力 |
| `nsh/src/shared/remote/` 下缺失版本戳 | 有人手改了 vendored 文件（§M1 §5） |
| `nsh/package.json` 存在 | 会把 `nsh/` 变成 pnpm 的候选包 |
| `nsh/src/**` 出现 `document.` / `window.` / `localStorage` | 无 DOM 环境 |

> ⚠️ 相对越界那条最初写成**匹配字面量 `/src/`**，于是 `App.tsx` 引入自己的 `./src/state/connection`
> 就被判成越界。护栏误报比没有护栏更糟（会被习惯性忽略），所以改成解路径：
> 只要离开 `nsh/` 就算越界，而 `./src/...` 是 nsh 自己的模块，合法。

接法：`nsh test` 之前跑一遍（`node scripts/assert-isolation.mjs && nsh test`），并作为 CI 的一个 job。它比"约定"贵 60 行，但能在第 3 个月拦住一次「顺手 import 了桌面端的工具函数」。

## 6. 成本

**1–2 人日**（建目录、写两个脚本、跑一次隔离检查、确认根工程零影响）。

## 7. 风险

| 风险 | 应对 |
|---|---|
| 有人图省事从 `/src` import 一个"就一个函数" | 护栏 + code review 唯一红线：**跨目录 import 一律打回，改为拷贝并标来源** |
| 拷贝后两端行为漂移（如时间分档） | 只在"语义必须一致"时用主仓库 § 引用交叉标注；纯展示差异允许不同，写进文件头 |
| `/nsh` 被误加进根 `tsconfig` include | 护栏加一条：读根 `tsconfig.json` 断言 `include` 不含 `nsh` |
