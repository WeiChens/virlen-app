# NSH 端（桌面 / 本机模式）· 实施文档索引

> ⚠️ **2026-10 现状：客端（连电脑）已整体移除，nsh 只剩「本机模式」**（引擎、会话库、工具都在本进程）。
> 下面 `M0`–`M7` 那套是 **客端的历史记录**（踩过的坑与 nsh API 事实仍有用），对应代码已删；
> 本机模式的进展全在 [`08-host-spike.md`](08-host-spike.md)，移除清单见其 **§8.36**。
> 后续方向：与 Tauri 桌面端 1:1 对齐（[`ui-parity/`](ui-parity/00-index.md)），做到位再考虑平替。

> 目标：用 **NSH** 做一个**新增端**（原生客户端），通过现有 `virlen-remote` 协议连到正在运行的 Virlen 桌面端。
> **不删桌面端、不改引擎、不改协议**：`virlen-core` 一行不动，`virlen-remote` 一行不改（门 B 让协议层零改动复用），桌面端也不需要任何配合改动。
> 阶段定位：先做「能读、能发、能批」的远程客户端；「替换 Tauri 桌面宿主」是另一张盘，不在本索引的 M0–M7 里（评估 800–1400 人日）。
> 该路线的前置未知项（引擎能不能活在一个非 Tauri 的宿主进程）已单独验证完毕：见 [S0 宿主可行性 spike](08-host-spike.md) —— **技术上成立**，成本在宿主功能面。

> **另有一套文档：[UI 1:1 还原施工手册](ui-parity/00-index.md)（20 篇）**。
> 本文集回答「怎么做到这个功能」，那套回答「怎么把界面做成和 Tauri 桌面端看起来一样」：
> 逐屏对比、真值（含 `scss:行号`）、落地方案、DoD 七问与已知偏差。
> 两者不重复：本文的 `08-host-spike.md` 记「实测踩过的坑」，那套记「目标状态怎么达成」。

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
| M7 | [UI 系统 + 自适应 + 打包交付](07-ui-system-and-delivery.md) | 可安装包 + 设计验收 | 12–18（✅ 已落地；安装包已出并装过，见 S0 §8.26） |
| S0 | [宿主可行性 spike（core 链进 nshm）](08-host-spike.md) | 回答「能不能替换 Tauri」的前置问题 | 3–5（✅ 已完成，结论见该文） |
| | | **合计** | **76–118 人日**（不含替换路线：那条是另一张盘） |
| S1 | [后续实现计划（本机模式）](09-next-phases.md) | 快捷键 / 手柄 / 光标 / 检索补齐 / 工具卡 diff / 附件 / 压缩 / 工作目录 / 通知 等 12 项：逐项给出落点、已核实的 nsh API、验收与 DoD | 待排（各 0.5–8 天，见该文 §3） |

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
| 多窗口 | 二期按需（`nsh/desktop` 的 `Window.open`）；系统通知与托盘已落地（P2-9 / P2-10，见 08 §8.24 / §8.25） |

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
    │   ├── ui/               M7 的设计系统（token + 10 个控件 + 动效；见 nsh/DESIGN.md）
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
| M7：UI 系统 + 自适应 + 打包 | ✅ | token 补齐 + `ui/` 控件层 + 双栏/单列骨架（`layout` 3 + `ui-probe` 2 + UI 5）；Windows 产物已出，安装包已出并装过（S1 第 8 步）；见 [M7 §11](07-ui-system-and-delivery.md) |
| 真机手验（真信令 + 桌面端） | ☐ | 需桌面端开「手机控制」与一台真实设备（唯一剩下的风险） |
| S0 宿主可行性 spike | ✅ | `virlen-core` 未改一行，在 nsh 进程内跑完「引擎→工具→SQLite→事件回投」；代价（413 个 crate / 需钉 4 个版本 / debug +~90MB）见 [S0](08-host-spike.md) |
| S0 第 1 步：本机模式（引擎在进程内） | ✅ | `host.rs`（常驻 runtime + 会话库 + 9 个类方法）+ `state/host.ts` + `screens/host`；用例 5 例（store 4 + UI 1）；见 [S0 §8](08-host-spike.md) |
| S0 第 1 步续：配置来源（导入桌面端配置）+ 真模型验证 | ✅ | `HostEngine.importSettings`（只读源库 + 20 键白名单 + 空表才写）+ 演示条上一键导入；真出网跑完一轮（工具 + 正文 + 落库，11.8s）；见 [S0 §8.6](08-host-spike.md) |
| S0 第 1 步续：模型面板（导入之后还能换） | ✅ | `HostEngine.models` / `use_model`（清单**不含密钥**、当前值取实效值、写库后重建）+ 顶栏「模型」面板；顺带修「退回别家 Provider 时带错模型名」；用例 6 例；见 [S0 §8.7](08-host-spike.md) |
| S0 第 2 步：桌面骨架（与 Tauri 同形） | ✅ | 自绘标题栏（品牌底 + logo + 三个系统窗口按钮）+ 左侧栏（新会话 / 会话行 / 连接电脑与诊断）+ 主区（工具栏 / 气泡 / 工具卡 / 输入区）；默认落点改成首页；用例 165 例（新增骨架 1 + 欢迎态发送 2）；见 [S0 §8.8](08-host-spike.md) |
| S0 第 3 步：改 key / 加 Provider（脱离桌面端） | ✅ | `HostEngine.providerCatalog` / `providers` / `save_provider` / `delete_provider` / `fetch_models` / `verify_provider`（清单**只给尾号掩码**、`apiKey:null` = 不修改）+ 「设置」面板（模板 → 字段 → 拉模型 → 验证 → 保存；删除两段式）；用例 176 例（新增 store 4 + 面板 UI 1 + cargo 6）；见 [S0 §8.9](08-host-spike.md) |
| S0 第 4 步：会话级选模型 + 推理强度 | ✅ | `HostEngine.set_session_model` / `set_session_effort` + `run_turn` 改取**会话自己**记的连接（对不上才回退端级默认）；模型面板同步可切强度（第 0 档「默认」，与桌面端 `reasoning-effort-slider` 同口径）；用例 183 例（新增 store 3 + UI 1 + cargo 3）；见 [S0 §8.10](08-host-spike.md) |
| S0 第 5 步：侧栏补齐（搜索 / 分组 / 重命名 / 删除） | ✅ | `domain/session-group.ts`（本地日历日分档 + 搜索，纯函数有用例）+ 侧栏搜索框与组标题 + 主区改名条 + 两段式删除；顺带修 `openSession(已删 id)` 静默新建；用例 191 例（新增 domain 3 + store 2 + UI 2 + cargo 1）；见 [S0 §8.11](08-host-spike.md) |
| S0 第 6 步：置顶 / 归档 | ✅ | `HostEngine.update_session_flags`（`null` = 不改那一项）+ 置顶在界面侧单独成组（不改共用 SQL）+ 归档默认隐藏并可用「显示已归档（N）」找回；用例 196 例（新增 domain 2 + store 2 + UI 1）；见 [S0 §8.12](08-host-spike.md) |
| S0 第 7 步：侧栏拖宽 / 收起 | ✅ | `nsh/base` 的 `ResizablePanelGroup`（拖动在核心逐帧做）+ 面板 `visible=false` 收起 + 主区工具栏那颗开关 + `state/ui-prefs.ts` 把宽度 / 收起态存进 nsh `Storage`；用例 200 例（新增 domain 1 + prefs 2 + UI 1）；见 [S0 §8.13](08-host-spike.md) |
| S0 第 8 步：输入草稿按会话保存 | ✅ | `HostStore.drafts`（键 = 会话 id，欢迎页一格）+ 切会话不串台、删会话清草稿、发送失败还原到当前格；用例 202 例（新增 store 1 + UI 1）；见 [S0 §8.14](08-host-spike.md) |
| S0 第 9 步：消息检索 | ✅ | `HostEngine.search_messages` 转发 core 的 `SessionRepo::search_messages`（一页 40）+ 主区检索面板（全部会话 / 当前会话）+ 点命中跳到那个会话并高亮那一行；用例 205 例（新增 store 2 + UI 1）；同时把三条 host harness 的视口改成 1200×800；见 [S0 §8.15](08-host-spike.md) |
| S0 第 10 步：快捷键（P0-1） | ✅ | `keymap.bind` 四颗（`mod+n` 新会话 / `mod+p` 检索 / `mod+b` 侧栏 / `mod+k` 侧栏搜索）+ `escape` 逐级退（面板开着才绑，检索面板先清词再关）+ `TextField.inputRef` 透传 + 输入区提示改成 `keymap.label()` 拼；键位表在 [`nsh/DESIGN.md`](../../nsh/DESIGN.md) §8；用例 208 例（新增 UI 3）；见 [S0 §8.16](08-host-spike.md) |
| S0 第 11 步：侧栏握柄（P0-2） | ✅ | 拖宽带静止透明、悬停才显形（`handleThumbClass` + `handleClass` 上的 `group`）；真窗口两张截图验过，**无新增用例**（握柄是 class 不是元素，取不到 testID）；见 [S0 §8.17](08-host-spike.md) |
| S0 第 12 步：草稿光标（P0-3） | ✅ | `HostStore.drafts` 的值长成 `HostDraft { text, cursor }`（同一格，越界夹取、清字即清光标）+ `TextField.onSelectionChange` 透传 + 切到另一格草稿时 `InputRef.setSelection` **只下一次**并把焦点送回输入区（主区在面板上时不抢）；用例 210 例（新增 store 1 + UI 焦点 1）；光标位置本身无头环境测不了，真窗口验的（见 [S0 §8.18](08-host-spike.md)） |
| S1 第 1 步：工具卡 diff（P1-5） | ✅ | `domain/tool-diff.ts`（首尾折叠 + 中间逐行配对，不做 LCS）+ 展开态单栏 unified 块（`bg-diff-add` / `bg-diff-del` 行底 + `MONO_FONT` 等宽 + 行号）+ 有 diff 时不再摊入参 JSON；数据走本端 `HostMessageDTO.toolInput`（共享包不动）；用例 221 例（新增纯函数 10 + UI 1），真窗口截图核过配色；见 [S0 §8.19](08-host-spike.md) |
| S1 第 2 步：检索三项补齐（P1-4） | ✅ | `search_messages` 加 `cursor`（JSON，`{ timestamp, rowid }`）与 `nextCursor` 回包 + `HostStore.loadMoreSearch()`（沿用条件快照，换词即作废游标）+ 角色四段（全部 / 我 / AI / 工具）+ `domain/search-highlight.ts` 片段高亮（span 底色用 `color('search-hit')`）；用例 233 例（新增高亮 8 + 状态 2 + UI 1 + Rust 1）；Rust 与 TS 分两个提交（`eee3d41` + 界面）；见 [S0 §8.20](08-host-spike.md) |
| S1 第 3 步：图片附件（P1-6） | ✅ | core `AttachmentStore` 新增 pub `write` / `read_data_url`；宿主 `attach_image` / `read_attachment` / `send(…, attachments)`（引用拼进 content，块形状对齐桌面端 `buildUserContent`）+ 输入区「添加图片」与缩略图（`blob:` 预览、单张移除）+ 气泡里 168pt 缩略（`data:`，按附件名缓存）；用例 236 例（新增 store 1 + UI 1 + cargo 1）；见 [S0 §8.21](08-host-spike.md) |
| S1 第 4 步：手动压缩（P1-7） | ✅ | 宿主 `context` / `compress` / `cancelCompress`（闸全在 Rust：正在回复拒 · 占用 <40% 拒 · 并发压缩拒；`outcome` 分 `done` / `skipped` / `cancelled`，后两者不是失败）+ 主区第五屏（当前占用 / 两种方式 / 不可逆说明 / 压缩中可停止 / 结果行）+ `role:'summary'` 改**折叠卡**（点开才渲染全文；按 role 判，不靠 `[上下文摘要]` 前缀）；用例 245 例（新增 Rust 2 + 摘要投影 3 + 状态 3 + UI 1）；见 [S0 §8.22](08-host-spike.md) |
| S1 第 5 步：会话工作目录（P1-8） | ✅ | 宿主 `set_workspace`（展开 `~` / `%USERPROFILE%` → 绝对 → 存在且是目录 → canonical；**0 条消息才能改**，与桌面端 `WorkspaceDisplay` / CLI `resolve_workspace` 同语义）+ `run_turn` 改成按会话目录现建 `NativeToolSecurity`（端级那份只在会话没记目录时兜底）+ 空提示词按会话目录生成、换目录时只重写自动提示词 + 主区第六屏（当前目录 / 手填 / 最近用过 / 已开始则解释 + 新建对话）+ `workspaceExists` 说真话；用例 254 例（新增 Rust 3 + 最近目录 3 + 状态 2 + UI 1）；见 [S0 §8.23](08-host-spike.md) |
| S1 第 6 步：系统通知（P2-9） | ✅ | 判据 = **窗口不在前台**（`focusedWindow() === null`，与桌面端 `decide_remind` 同口径）+ 一轮结束 / 审批卡到达两种提醒 + 同会话同 id 替换、审批一条一 id 且回答后 `close` + 点通知切回那个会话 + 出口可注入（`NotificationSink`）；**两处前提被推翻**：`capabilities` 不写（不写=全放开，写了=白名单）、开发宿主里通知恒 `unavailable`（真弹只能等安装包）；用例 261 例（新增判据 3 + 通知器 2 + UI 2，状态 1 里加断言）；见 [S0 §8.24](08-host-spike.md) |
| S1 第 7 步：托盘与「再次启动」（P2-10） | ✅ | `desktop/shell.ts`：`Tray.set` 菜单「显示主窗口 / 退出」+ 左键点图标同显、关闭键**藏到托盘不退出**（`<Window closeOnPress={false}>` + `hide()`）、再次启动走 `Application.on('reopen')` → `show` + `focus`、点通知先叫回窗口；**兜底**：`isAvailable` 且 `Tray.set` 未抛错才拦关闭，否则直退出（`Tray.set` 无返回值，图标是否真的出现验不了）；用例 266 例（新增 shell 4 + App 1）；见 [S0 §8.25](08-host-spike.md) |
| S1 第 8 步：安装包（P2-11） | ✅ | Inno Setup 6.7.4 装到**默认位置**（`nsh` 只在 `PATH` / `ProgramFiles(x86)` / `ProgramFiles` / `LOCALAPPDATA` 找 `ISCC.exe`）→ `nsh package --target windows` 出 `Virlen-setup.exe`（27.7 MB，**未签名**）+ `Virlen.zip` + 目录；per-user 静默装到 `%LOCALAPPDATA%\Programs\Virlen` 并手验：关闭 = 藏托盘（进程仍在）· 再次启动 = 召回同一窗口 · 托盘图标（用户目视确认）· 系统通知（Windows 通知历史库里有 `cn.virlen.remote` 实体，`launch=run:<sessionId>`）；**无代码改动**（用例仍 266）；见 [S0 §8.26](08-host-spike.md) |
| S1 Batch 1：「不出错」那批 | ✅ | 审批卡三类（`confirm_command_native` / `confirm_mcp_call` / `user_choice`）走 `domain/host-interaction.ts` 适配、卡片实现只有客端那一份（改成结构类型）+ 高风险二次确认 + 暂存 + 终端内确认回命令正文；流式跟随交给 `List` 的 `maintainVisibleContentPosition`（上翻不拽人）+「回到最新」；`reasoningContent` 折叠块；代码块复制；消息右键动作（复制 / 编辑后重发）；忙时按会话排队（`run-end` 后自动放行）；图片点开全屏预览；用例 284 例（新增 11 交互适配 + 3 排队（store）+ 1 思考投影 + 3 UI：提问卡 / 思考块 / 排队）；见 [S0 §8.27](08-host-spike.md) |
| S1 Batch 2（其一）：数据同源（共库路径，默认关）+ 设置面 | ✅ | **当前默认独立数据根**（`App.tsx` 的 `SHARED_DATA_ROOT = false` → 用本机模式自己的 `process.dataDir`）；共库那条路已实现并在开关后面：`HostEngine::new(dataDir, shared)` 改数据根为零迁移共用，`open` 前探桌面端单实例互斥体 `JianWeichen.virlen-sim`（在跑就拒开，`VIRLEN_NSH_IGNORE_DESKTOP_RUNNING=1` 可跳，反方向只能靠面板红条提醒），导入源按模式选；设置面板（主区第七屏：数据根 / 安全（沙盒模式、环境信息、7 条权限三态）/ 请求与上下文 / 图片 / 记忆，搜索源与沙盒规则**只读状态**）：`settings()` 给**有效值快照**（缺键时就是引擎真会用的数）、`save_settings` 只写传入的键（白名单 + 夹取 + 枚举全在 Rust，回复中拒）；**踩坑**：写死 `shared:true`（后又接 `process.dataDir !== null` 推断）让用例直开用户真实库（1 GB，wal 被写了一次），开关必须是**常量**；用例 299 例（新增 Rust 6 + domain 6 + store 2 + UI 1）；见 [S0 §8.28](08-host-spike.md) |
| S1 Batch 2（其二）：消息分页 | ✅ | 开会话只取**尾部窗口**（60 条 + `hasMore` / `oldestRowid`）；新增 `older_messages(before_rowid)` 按 keyset 游标往上补；「补足到一屏」不在 Rust 做（行模型只有 `domain/message-rows.ts` 一份，store 用 `buildRows` 算：≥ 20 行且页边界对齐到 `user`，最多 5 页）+ 按 id 去重 + 切会话丢弃在途回包 + **一轮结束重拉不丢已加载历史**（以新窗口首条为界保留更早的）；UI：`onLoadMoreAtStart` 贴顶自动补 + 顶部 `host-load-older` 兜底；检索跳到很早的一条由 `ensureMessageLoaded` 翻页；用例 306 例（新增 Rust 1 + store 5 + UI 1）；见 [S0 §8.29](08-host-spike.md) |

`nsh test` 当前：**`306 tests: 306 passed`**（Rust 39 = `cargo test --lib` 38 + 集成 1；TS/TSX 267）。
实施中的前提修正、webrtc-rs 0.21 的五个坑与 nsh-core 0.8.1 的差异都写在 [M1 §9](01-scaffold-and-transport.md)。
