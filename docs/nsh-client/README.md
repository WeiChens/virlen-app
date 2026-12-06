# NSH 端（第二个客户端）· 实施文档索引

> 目标：用 **NSH** 做一个**新增端**（原生客户端），通过现有 `virlen-remote` 协议连到正在运行的 Virlen 桌面端。
> **不删桌面端、不改引擎、不改协议**：`virlen-core` 一行不动，`virlen-remote` 一行不改（门 B 让协议层零改动复用），桌面端也不需要任何配合改动。
> 阶段定位：先做「能读、能发、能批」的远程客户端；「替换 Tauri 桌面宿主」是另一个量级的事，不在本索引范围（评估见上讨论）。

## 一、先说清楚四件事

1. **不覆盖 Tauri**。NSH 端与 Tauri 桌面端、Web 手机端（`virlen-mobile`）是**三个客户端**，共用同一份协议。协议单一源仍是 `virlen-remote`（对应主仓库铁律③：跨实现镜像，改一处必须同步）。
2. **唯一硬缺口是链路**。`RtcTransport` 依赖浏览器 `RTCPeerConnection`，NSH TSX **没有**（`EventSource` 也没有）。但 NSH 的 TSX **有** `fetch` / `WebSocket` / `AbortController` / `ReadableStream` / `TextEncoder` / `setTimeout` / `crypto`（实测 `nsh/.nsh/types/nsh/globals.d.ts`，nsh 0.8.1）—— 所以只有链路这一处要进 Rust，协议层可**零改动** vendored（只补了一个 `Crypto` 类型声明，见 M1 §9.3）。
3. **代码全部放 `/nsh`，与 `/src`、`/src-tauri` 零引用**。需要相同逻辑就**拷一份**进 `nsh/src/copied/` 并标来源（“拷贝即分叉”），不打穿目录的 import。详见 [M0](00-repo-layout-and-isolation.md)。
4. **对不上的先不做**。3D / 终端镜像 / 文件域 / diff / 压缩 / 记忆知识库这些「没有协议下行或没有渲染能力」的能力，本索引**明确列为不做**，不要在执行时被顺手加进来。

## 二、文档清单（一步一个）

| # | 文档 | 产出 | 人日 |
|---|---|---|---|
| M0 | [落地位置与代码隔离（`/nsh`）](00-repo-layout-and-isolation.md) | 独立工程 + 护栏脚本；根工程零影响 | 1–2 |
| M1 | [工程骨架 + 协议层 + 传输层（RTC in Rust）](01-scaffold-and-transport.md) | 能收发一条真实帧（M1a Rust）→ 接上 TSX（M1b） | 20–32 |
| M2 | [连接状态机 + 配对 + 凭证 + 重连](02-connection-and-pairing.md) | 填一次配对串 → 上线 / 自动重连 | 6–9（✅ 已落地） |
| M3 | [会话列表 + 进入默认会话](03-session-list.md) | 列表与落点 | 3–5（✅ 已落地） |
| M4 | [消息流（两阶段/分页/行拼装/delta）](04-message-stream.md) | 能读完整的对话 | 18–28（✅ 已落地） |
| M5 | [发送 + 取消 + 运行态](05-send-and-runtime.md) | 能发、能停、看得见在干什么 | 8–12（✅ 已落地） |
| M6 | [待应答交互与审批](06-interaction-approval.md) | 不卡住 AI | 8–12（✅ 已落地） |
| M7 | [UI 系统 + 自适应 + 打包交付](07-ui-system-and-delivery.md) | 可安装包 + 设计验收 | 12–18 |
| | | **合计** | **76–118 人日** |

> 区间下限对应「熟悉本项目、`webrtc-rs` 与浏览器一次互通、无返工」；上限包含中文输入法、跨尺寸与打包签名的返工。RTC 已经含在 M1 里（不再像初版那样单列）。

**性价比排序的依据**：M3 只花 3–5 人日就换来「打开就能看」，M6 花 8–12 人日换来「AI 不会卡死」—— 这两个是单位成本收益最高的；M4 最贵但不可省（它就是产品本体）；M7 的花费几乎全在验收而不在功能。

## 三、不实现清单（一期全期）

| 域 | 为什么不做 |
|---|---|
| 工作目录文件（浏览/下载/上传/编辑） | 4 个 `host.file.*` RPC + 分块 base64 + 预览分类 + mtime 冲突校验，手机端为它写了约 40KB；收益低于成本 |
| 3D 模型查看器 | `three.js`（本项目 155KB 代码）在 NSH 无 WebGL 替代；`Shader` 是 WGSL 全屏盒，不是 3D 场景 |
| 终端镜像 / 用户终端 | 无终端控件；自研 VT 渲染是另立子系统 |
| 左右对比 diff | 一期工具卡片只显示 `text` 原文；二期的 `DiffView` 是现成的，成本在数据侧不在渲染 |
| 上下文压缩 | 不可逆 + `COMPRESS_MIN_RATIO` 判据 + 二次确认，低频 |
| 模型切换 / Agent 选择 / 新建会话 / 改名 / 置顶 / 删除 | 都是写操作，各自要二次确认与能力名分支；二期成组做 |
| 引用条（`quotes`）/ 文件引用（`files`）发送 | 需要额外能力名与两套 UI 契约 |
| 记忆 / 知识库 / RAG / git / 埋点面板 | 协议根本没有下行 |
| 二维码扫描 | NSH 无摄像头 API；一期粘贴配对串 |
| 多语言 | 一期中文；文案集中在 `copy.ts`，二期接 `nsh/i18n` |
| 系统通知 / 托盘 / 多窗口 | 二期按需（`capabilities.notifications` / `nsh/desktop`） |

## 四、架构（一句话版）

```
virlen-app/
├── src/          Tauri 前端（React + MobX + SCSS）—— NSH 端不引用
├── src-tauri/    Rust 宿主 + virlen-core —— NSH 端不引用
└── nsh/          ★ NSH 端独立工程（app 根 = 这个目录）
    ├── nsh.json / App.tsx / theme.json / tsconfig.json
    ├── scripts/  sync-remote.mjs · assert-isolation.mjs
    ├── src/
    │   ├── screens/          connect（登录）/ sessions（列表）/ chat（会话 + composer / 运行态）/ interactions（卡片）/ probe
    │   ├── dev/              无头 UI 用例的入口（不打包）：sessions-harness（内存链路充当电脑端）
    │   ├── ui/               M7 的设计系统（token + 9 个控件）
    │   ├── state/            signals：connection / sessions / chat（M4+M5）/ interactions（M6）
    │   ├── domain/           纯函数：行拼装、delta 对齐、运行态视图、Enter 判定、交互文案、文案
    │   ├── copied/           从 /src 拷来的逻辑（带来源戳）
    │   └── shared/
    │       ├── remote/       ★ vendored virlen-remote（协议层，勿手改）
    │       ├── transport/rtc.ts  ★ 把 Rust 类包成 Transport（7 个成员）
    │       └── endpoint.ts   Endpoint 装配
    └── ext/virlen-nsh-native/    ★ nshm（Rust；`nsh init --template mixed` 生成的名字）
        ├── probe.rs        跨线程回投的验证（已跑通）
        ├── signaling.rs    join / events(SSE) / signal / status
        ├── ice.rs          GET base/ice
        ├── peer.rs         guest 角色 PeerConnection + DataChannel
        ├── transport.rs    对外类 `RtcTransport`（TS 的 Transport 适配）
        └── e2e/            本地假信令服务 + 端到端用例（`#[cfg(test)]`）
          │
          ▼  DataChannel（帧字节）
     电脑端 virlen-app（不改协议、不改代码）
          host.session.* / host.interaction.* / host.event.*
```

状态层用 **signals**（不是 MobX / React state）：组件只跑一次，只有读信号的绑定重跑。**每条纪律都来自这个差异** —— 例如「展开状态放 `signal`、行内不留状态」不是风格，是 `List` 回收的正确性要求。

## 五、与主仓库纪律的对应

| 主仓库纪律 | 本索引的落点 |
|---|---|
| 铁律③「跨实现镜像 / 唯一源」 | `src/shared/remote/` 是 vendored 镜像：带版本戳 + 同步脚本，**禁止就地打补丁**（M1 §5） |
| §5.9「推送是变化驱动，不是状态驱动」 | 订阅门在哪、哪几个事件需要 `host.session.subscribe`，M3/M4 各自写明 |
| §5.9「凭证要同时写两处」 | M2 §4 明确要求 `grant` 落设备记录 **与** 重连参数 |
| §5.9「工具消息四个下行字段」 | M4 §6.4：折叠给摘要、展开才给 `toolArgsFull`、`omitted`≠`deferred` |
| §5.9「运行态由电脑侧权威」 | M5 §6.1：错误清理不在本地做 |
| §11.82「上翻回补」 | M4 §6.5：先记 `firstVisibleMessageId` 再追加 |
| 安全红线「写操作先校验」 | 本端所有写操作都走电脑侧独立校验（`confirm:true` / `confirmed:true`），客户端校验不算数（M6 §6.2） |
| 代码隔离（本轮新增要求） | `/nsh` 与 `/src`、`/src-tauri` 零引用；相同逻辑**拷到 `nsh/src/copied/` 并标来源**（“拷贝即分叉”）；护栏 `nsh/scripts/assert-isolation.mjs` 进 CI（M0 §5） |

## 六、已拍板的两件事（本轮决定，不再讨论）

| # | 决定 | 对文档的影响 |
|---|---|---|
| 1 | **链路走门 B**（`webrtc-rs` nshm，guest 角色），不做局域网 WS | M1 重写为「M1a Rust + M1b TSX」两半程；成本 5–10 → **20–32**；桌面端**零改动**；`capabilities` 不写 `"*"`（M7 §8） |
| 2 | **正文一律用 `TextView`**（Markdown），不做「先纯文本后 Markdown」的双阶段 | M4 §6.6；开销只做观测，不阻塞验收；真需要优化时按三档顺序（降帧率 → 未闭合代码块降级 → 双阶段） |

未拍板但不阻塞开工的：二期开哪些写操作（新建/改名/置顶/删除/模型切换）—— 它们共享同一套「二次确认 + 能力名分支」，建议打包成一组做。

## 七、实施状态（2026-10）

| 项 | 状态 | 验证 |
|---|---|---|
| M0 工程骨架 + 隔离护栏 + 同步脚本 + theme.json + 拷贝件 | ✅ | `node scripts/assert-isolation.mjs` → 通过；根 `tsc --noEmit` → 0 错误 |
| 协议层 vendoring（16 个 protocol + 3 个 transport） | ✅ | `nsh check` 通过（只补了 `Crypto` 类型声明） |
| `shared/endpoint.ts`（Endpoint + caller/events） | ✅ | `tests/endpoint.test.ts` 3 例（请求响应 / dispose 快失败 / 事件下发） |
| M1a 未知项：Rust 类 + 后台线程 + 回调回 TSX | ✅ | `probe.rs` + `App.test.tsx` 2 例（含重复 start 幂等） |
| M1a 主体：signaling / ice / peer / transport | ✅ | `cargo test` 本地直连 1 例（offer/answer + ICE + DataChannel 收发） |
| M1b：`shared/transport/rtc.ts` 接上 `Transport` | ✅ | `tests/rtc-transport.test.ts` 2 例（状态 / 幂等 / 订阅成对） |
| 端到端：本地假信令 + 真 `PeerConnection` | ✅ | `src/e2e/` 3 例（握手双向帧 / 顶号 / 无 host 快失败）；**顺带修了两处镜像偏差**（见 M1 §9.9） |
| M2：连接状态机 + 凭证两处落盘 + 退避重连 | ✅ | `state/connection.test.ts` 7 例（配对 / ticket-expired / revoked / dropped / replaced / version / offline） |
| 登录页（粘贴配对串 / 已保存设备 / 状态一句话） | ✅ | `App.test.tsx` 默认页断言；`nsh build` 无未知 class |
| M3：会话列表 + 自动进入默认会话 | ✅ | `session-entry` 8 例 + `sessions` 6 例 + UI 2 例（列表真的画出来、点一行进会话页、返回）；见 [M3 §9](03-session-list.md) |
| M4：消息流（两阶段 / 回补 / 行拼装 / delta） | ✅ | `stream-apply` 11 + `message-rows` 13 + `message-window` 6 + `chat` 8 + UI 1（工具卡折叠态不泄露输出）；见 [M4 §9](04-message-stream.md) |
| M5：发送 / 停止 / 运行态 | ✅ | `runtime-view` 12 + `composer` 6 + `chat-send` 8 + UI 4（Enter 发出 / 组合不污染草稿 / 离线保留草稿 / 停止态）；见 [M5 §9](05-send-and-runtime.md) |
| M6：待应答交互与审批 | ✅ | `interaction-view` 10 + `interactions` 13 + UI 4（全局卡片 / 高风险二次确认 / 终端无暂存 / 提问提交）；见 [M6 §9](06-interaction-approval.md) |
| 真机手验（真信令 + 桌面端） | ☐ | 需桌面端开「手机控制」与一台真实设备（唯一剩下的风险） |

`nsh test` 当前：**`134 tests: 134 passed`**（Rust 6 unit + 1 loopback + 127 TS/TSX）。
实施中的前提修正、webrtc-rs 0.21 的五个坑与 nsh-core 0.8.1 的差异都写在 [M1 §9](01-scaffold-and-transport.md)。
