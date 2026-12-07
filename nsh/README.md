# Virlen NSH —— 本机（桌面）模式的 Virlen 客户端

Virlen（未霖）的第二个前端：与 Tauri 桌面端**同形**的桌面客户端，**引擎、会话库、工具执行全在当前进程**
（`virlen-core` 直接链进来）。目标是把界面做到与桌面端 1:1，后续用它平替 Tauri 宿主。

> 2026-10：**「连电脑」的客端已整体移除**（WebRTC 信令 / RTC 传输 / 配对 / 远端会话与消息 / vendored
> 协议层都删了，含 4 个 Rust 模块与约 40 个 TS 文件），见 [`docs/nsh-client/08-host-spike.md`](../docs/nsh-client/08-host-spike.md) §8.36。
> 那套代码的价值留在文档里（`docs/nsh-client/01`–`07`），代码只留本机一条路。
> 同时本端不再引用 `virlen-remote` 的协议层：本机模式要的 DTO 与两个格式化函数**拷贝**进
> `src/domain/{host-dto,answer,tool-args}.ts`（拷贝即分叉，见下「纪律」）。

## 现在是什么样

- **首页就是对话**：侧栏（会话表 + 文件树 + 状态行）+ 主区（工具栏 / 消息流 / 输入区），自绘标题栏。
- **配置**：顶栏「设置」→ 右侧抽屉（通用（语言 / 主题 / 主题色 / 字号）/ 数据根 / 安全 / 请求与上下文 / 图片 / 记忆 / 搜索源 / 沙盒规则 /
  模型服务 / 聊天 / 快捷输入 / 存储 / 关于）。也可以从桌面端配置**只读导入**（`import_settings`）。
- **模型与会话**：模型与推理强度是**会话级**的；Provider 可增删改、拉模型清单、验证连接（清单只给尾号掩码）。
- **对话能力**：流式（正文 + 思考按帧长出）、工具卡（展开 / `edit_file` 行级 diff / ANSI 输出 / todo 清单）、
  图片附件（字节落附件目录，库里只存引用）、模型切换（输入区那颗按钮向上弹气泡：检索 / 分组 / ↑↓ 与 Enter）、
  手动压缩（输入区占用环：点它压一次 / 右键选方式 / 压缩中再点 = 取消）、
  系统通知（窗口不在前台时）、忙时排队、
  历史分页（贴顶自动回补）、跨会话检索（翻页 / 角色过滤 / 片段高亮）、草稿与光标按会话保存。
- **快捷键**：`mod+n` 新会话 · `mod+p` 检索 · `mod+b` 收起侧栏 · `mod+k` 侧栏搜索 · `escape` 逐级退
  （键位表在 [`DESIGN.md`](DESIGN.md) §8，唯一源）。
- **托盘**：关闭按钮藏到托盘不退出，再次启动召回同一窗口；`nsh package --target windows` 出安装包
  （Inno Setup 6 需装在默认位置；per-user、未签名）。

## 为什么是独立工程

`nsh/` 与仓库根的 `src/`（Tauri 前端）、`src-tauri/`（Rust 宿主）**零引用**：

- 根 `tsconfig.json` 的 `include` 只含 `src`、`vitest` 只扫 `src/tests`、`vite` 入口是 `index.html` → NSH 的文件不会进这些工具；
- 反过来，`nsh/` 也不 import 根工程的任何东西。需要相同逻辑时**拷一份**并标来源（`src/copied/`）；
- 删掉整个 `src/` 与 `src-tauri/`（`virlen-core` 除外 —— 它是引擎本体），`nsh/` 仍能 `check` / `build` / `test` / `run`。

护栏：`node scripts/assert-isolation.mjs`（CI 必跑，`nsh test` 之前跑一遍）。

## 目录

```text
nsh/
├── nsh.json                 app 根（"theme" 指 theme.json）
├── App.tsx                  入口：mount(<Window id="main">…)，只有本机一页
├── DESIGN.md                设计系统：token 表 / 控件表 / 键位表 / 动效清单 / 已知偏差
├── theme.json               设计令牌（light/dark；值抄自桌面端 src/ui/styles/theme.scss）
├── tsconfig.json            只覆盖 nsh/（.nsh/tsconfig.json 由 nsh 生成，别手改）
├── scripts/
│   ├── assert-isolation.mjs 隔离护栏
│   └── test-windows.mjs     真机门禁（`--target windows` 跑指定用例，已知环境差异豁免）
├── src/
│   ├── copied/              从 /src 拷来的逻辑（带来源戳，拷贝即分叉）
│   ├── domain/              纯函数：行拼装 / 运行态视图 / 交互文案 / 工具 diff / 工具入参格式 /
│   │                        协议 DTO 副本（host-dto · answer · tool-args）/ 会话分组 / 文案
│   ├── state/               应用状态：host（本机引擎 + 会话 + 消息 + 队列）/ file-tree / ui-prefs
│   ├── desktop/             桌面外壳：托盘 / 关闭 = 藏托盘 / 再次启动（`shell.ts`）
│   ├── ui/                  控件层：title-bar / button / icon-button / icon(+svg) / card / badge /
│   │                        banner / empty-state / text-field / menu / drawer / segmented / settings-form /
│   │                        toggle / nav-tabs / toast / markdown / motion / tokens
│   ├── dev/                 无头 UI 用例的入口（不在 App 的模块图里，不打包）
│   └── screens/             host（sidebar / messages / composer / 各面板 / 设置抽屉）/ interactions（卡片）
└── ext/virlen-nsh-native/   app 自带的 Rust（nshm）：本机引擎宿主 + 设置面
    ├── src/host.rs          常驻 runtime + 会话库 + 事件回投 + 全部命令
    ├── src/host_settings.rs 设置快照 / 校验 / 夹取（纯函数，用例直接靶在它上面）
    └── src/core_spike.rs    宿主可行性 spike（`core-spike` feature）
```

## 跑

```sh
nsh check        # cargo check + tsc（唯一的类型检查）
nsh build        # 打包器的错误（check 看不到 View 里的文本）
nsh test         # 先 cargo test，再 *.test.tsx（无头）；当前 317 例
nsh run          # 真窗口；--target ios / android / web / macos / linux / windows
nsh package --target windows   # 产物在 .nsh/out（含 Virlen-setup.exe；Inno Setup 6 需在默认位置）
```

首次 `check` / `test` 会编译 nsh-core 与宿主，一分钟以上；之后复用。

### feature `core-spike`

`ext/virlen-nsh-native` 的 `core-spike` feature **默认开着**：它把 `src-tauri/virlen-core` 链进来，
**本机模式本身就在它下面**（关掉它等于关掉本端）。代价很实在 —— 依赖图从 ~60 个 crate 涨到
**413 个**，首次 `nsh check` 要 1m 以上，debug 产物多 ~90MB，而且 `ort` / `office_oxide` /
`allocator-api2` / `quasivision` 必须钉在 App 用过的版本（否则 nsh 的 shim 工作区会解析到新版直接编不过）。

## 纪律

1. **跨目录 import 一律打回**，改为拷贝 + 来源戳（`copied/*.ts` 的文件头）。
2. **拷贝即分叉**：`copied/` 与 `domain/host-dto.ts`（协议 DTO 副本）不随上游同步，
   承认它分叉比假装同步安全。DTO 字段要加时先核桌面端 / `virlen-remote` 同名类型。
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
