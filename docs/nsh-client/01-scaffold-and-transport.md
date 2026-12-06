# M1 — 工程骨架 + 协议层 vendoring + 传输层（RTC in Rust）

> 已拍板：**走门 B**（`webrtc-rs` 的 nshm crate）。本步因此拆成两个可独立验证的半程：
> **M1a 纯 Rust**（能连上、能收发帧，`cargo test` 绿）→ **M1b 接上 TSX**（`nsh check/build/test` 绿）。
> M1a 不通过就不要做 M1b。

## 1. 目标与验收

**一句话**：NSH 端拿到一条与手机端**完全同构**的 RTC 链路（guest 角色），上层协议层一行不改。

验收（四条）：

1. **M1a**：`cargo test` 里连真实的 `virlen.cn` 信令 + 一台开着手机控制的桌面端，走完 join → offer/answer → ICE → DataChannel `open`，并收发一个自定义帧。
2. **M1a**：被顶号能收到 `kicked` 事件，且**不**进入任何重连路径。
3. **M1b**：`nsh run` 起 UI，点「连接」后日志出现 `[remote] recv hello`。
4. **M1b**：`nsh test` 里用 `MemoryTransport` 造假 host，走完一次 `host.session.list`。

## 2. 前置

- Rust 工具链（`cargo --version`）、`nsh --version`。
- 一台开着「手机控制」并已生成配对二维码的 `virlen-app`（M0 联调用）。
- `docs/nshm.md`（nshm crate 结构与「导出类给 TSX」的注册 API）。
- 参照实现三份：`virlen-remote/src/transport/{rtc,signaling,ice}.ts`（TS 版语义唯一源）、`virlen-mobile/src/api/transport.ts`（guest 角色怎么接）。

## 3. 为什么是门 B（决策记录）

| | 门 A（局域网 WS） | 门 B（RTC in Rust） |
|---|---|---|
| 需求 | 需桌面端加一个局域网监听 | 桌面端零改动 |
| 跨网 | 不可用（要端口映射） | 开箱可用（信令 + TURN） |
| 与手机端一致 | 另立一条链路 | 完全同构，同一信令、同一角色、同一 ICE |
| 成本 | 4–8 人日 | 20–32 人日 |

拍板理由：**不引入第二条链路**。门 A 会让「链路」这个唯一硬缺口变成两套实现 + 两个桌面端分支，长期成本高于一次把 RTC 做进 Rust。

## 4. 范围

**做**
- 在**仓库根**执行 `nsh init nsh --template ts`，app 目录 = `nsh/`（独立工程，见 [M0](00-repo-layout-and-isolation.md)）+ 目录骨架。
- `nsh/src/shared/remote/`：virlen-remote 协议层 vendoring + 同步脚本。
- `nsh/ext/virlen-webrtc/`：nshm crate，实现 **信令（HTTP + SSE 客户端）+ WebRTC DataChannel（guest）**，对外导出一个与 `Transport` 同形的类。
- `nsh/src/shared/transport/rtc.ts`：把 Rust 类包成 `Transport`（7 个成员），并接上 `Endpoint`。

**不做**
- 不做 hello / 能力协商 / 凭证（M2）。
- 不做 ICE 自定义 UI（用服务端下发的那一份即可；自定义 ICE 是设置项，二期）。
- 不做链路类型统计（`classifyLinkKind` / `getStats` 面板）。
- 不做门 A（局域网 WS）——如果要留，作为二期降级路径单独做。
- 不碰 `virlen-remote` 的任何语义，**只搬不改**；Rust 侧只做「同语义的另一份实现」（跨实现镜像，见 §6）。

## 5. 落点（文件）

> ⚠️ 本套文档里所有 `src/` `ext/` `theme.json` 等相对路径，均指 **`nsh/` 之下**，不是仓库根的 `src/`。二者严禁互引（见 [M0](00-repo-layout-and-isolation.md)）。

```text
virlen-app/nsh/                   # ★ app 根，与仓库根的 src/ 无关
├── nsh.json                      # capabilities 留空（Rust native code 不受 capabilities 约束）
├── App.tsx                       # 入口（M1 阶段是探针页，M2 起换 DebugConnect）
├── tsconfig.json                 # exclude: scripts / ext / .nsh
├── theme.json                    # 设计令牌（light/dark，值抄自桌面端 theme.scss）
├── scripts/
│   ├── sync-remote.mjs           # 从 ../../node_modules/virlen-remote/src 同步
│   ├── remote-index.template.txt # barrel 模板（上游 index.ts 会把 rtc/signaling 一并导出）
│   └── assert-isolation.mjs      # M0 的隔离护栏
├── src/
│   ├── env.d.ts                  # ✅ 补 NSH 缺的全局类型（Crypto）
│   ├── shared/remote/            # ✅ ★ vendored（VERSION + 每个文件头带版本戳）
│   │   ├── index.ts              # 手写 barrel（不是上游那份）
│   │   ├── VERSION
│   │   ├── protocol/*.ts         # 16 个，含 files.ts（早期清单漏了它）
│   │   └── transport/{types,ice,memory}.ts
│   ├── shared/transport/rtc.ts   # ✅ Rust 类的 TS 适配（Transport 接口）
│   ├── shared/endpoint.ts        # ✅ openEndpoint(transport) → Endpoint + caller/events
│   ├── copied/time.ts            # ✅ 从 src/utils/time.ts 拷来的两条时间口径
│   ├── domain/copy.ts            # ✅ 一期中文文案常量
│   └── ui/debug-connect.tsx      # ☐ 临时表单：配对串 + 连接按钮 + 帧日志
├── tests/                         # ✅ endpoint.test.ts + rtc-transport.test.ts
└── ext/virlen-nsh-native/        # ★ app 自带的 nshm crate
    ├── Cargo.toml                # nsh-core / nsh-base / webrtc 0.21 / reqwest / tokio
    └── src/
        ├── lib.rs                # ✅ #[native_module] 注册
        ├── probe.rs              # ✅ 跨线程回投的验证（M1 的未知项）
        ├── signaling.rs          # ✅ join / events(SSE) / signal / status
        ├── ice.rs                # ✅ GET base/ice → IceServer 列表
        ├── peer.rs               # ✅ guest 角色连接 + DataChannel（状态机）
        └── transport.rs          # ✅ 对外类：state / buffered / send / close / 回调
```

✅ = 已落地，☐ = 待做。

### vendoring 清单

搬：`protocol/*` 全部 **16** 个文件（含早期清单漏掉的 `files.ts` —— 它被 `api.ts` / `endpoint.ts` 引用，不搬就编不过）、`transport/{types,ice,memory}.ts`。

**不搬**（并写清理由，避免下次有人“顺手补齐”）：

| 文件 | 不搬的理由 |
|---|---|
| `transport/rtc.ts` | 浏览器 `RTCPeerConnection`；本端由 Rust 实现同语义 |
| `transport/signaling.ts` | 浏览器 `EventSource`；本端由 Rust 实现同语义（§6.1 逐字） |
| `transport/ice.ts` | **搬**（纯逻辑：`sanitizeIceServers` / `parseIceText` / `formatIceServers` 给设置页用）；只有 `fetchIceServers` 的实现在 Rust |
| `transport/broadcast.ts` | 依赖 `BroadcastChannel`（同源跨 tab），NSH 无对应物 |
| `transport/memory.ts` | **搬**（零依赖，只用 `queueMicrotask`）—— 它就是 M1b 与后续所有用例的假链路；`nsh/` 没有 `package.json`，不能靠 devDependency 拿它 |
| `transport/link-kind.ts` | 依赖 `getStats()` |
| `transport/transfer-tier.ts` | 它 `import type { LinkKind } from './link-kind'` —— 少了 link-kind 就编译不过；链路档位是二期，届时把 `LinkKind` 的类型一起搬 |
| `testing/mock-host.ts` | 依赖 BroadcastTransport；本端用 `MemoryTransport` 自建假 host |

## 6. 实现要点（M1a：Rust 侧，逐字对齐 TS 版）

### 6.1 信令 HTTP 形状（**必须逐字**，服务端已在线，不能试错）

```text
POST {base}join      {"room": "virlen:<hostKey>", "role": "guest",
                      "deviceKey": "mk-…", "clientName": "Virlen NSH"}
                 →  200 {"id": "<selfId>", "room": "...", "role": "guest",
                         "peers":[{"id","role"}], "hostOnline": true}
                 →  !2xx 读 body 里的 detail 拼进错误（TS 侧 `readErrorDetail` 同口径）
                     hostOnline === false 且 requireHostOnline → 直接判「电脑不在线」，不要挤进房间

GET  {base}events?room=<enc>&id=<enc>     ← SSE，`data:` 行是 JSON
                 →  {"type":"peers","peers":[{"id","role"}]}
                 →  {"type":"peer-joined","peer":{"id","role"}}
                 →  {"type":"peer-left","id"}
                 →  {"type":"signal","from","data"}
                 →  {"type":"kicked","reason"?}

POST {base}signal    {"room","from","to","data"}     // 失败**忽略**（ICE 会重试，不回流错误）

POST {base}status    {"rooms":["virlen:<hostKey>"]} → {"rooms":[{"room","hostOnline"}]}
```

`base` 归一化：末尾补 `/`（`normalizeBase`）。`room` 一律用 `roomFor(hostKey)` **派生**，不要自己拼 `virlen:` 字符串。

### 6.2 SSE 客户端（Rust）

- `reqwest` + `bytes_stream`，按行拆，只认 `data:` 前缀行，其余（`event:` / 注释 / 空行）跳过。
- **必须可取消**：一个 `CancellationToken`，`close()` 与「改 ICE 换实例」都要真断，不能只丢句柄（TS 侧这条踩过：僵尸 SSE 会让上层一直以为服务还在）。
- `onerror` 语义：流异常即报错，由上层决定重连 —— **不要在 Rust 里自己重连**（重连的账只在 M2 的 `ConnectionStore` 记一处，否则用户看到「说重连 3 次、实际试了 7 次」）。

### 6.3 ICE / TURN

```text
GET {base}ice → 数组，或 {"servers":[...]}     // 元素 {urls: string|string[], username?, credential?}
```

用 Rust 侧同等的清洗（坏条目丢掉而不是整体失败：少一个服务器只是连通性变差，抛错则完全不可用）。

### 6.4 guest 角色与协商

- **host 发 offer，guest 应答**（与 `rtc.ts` 注释一致）。
- 事件顺序：`join()` → 等 `peer-joined`（或 `peers` 里已有 peer）→ 收 offer → `setRemoteDescription` → `createAnswer` → `setLocalDescription` → 经 `signal` 回传 → trickle ICE candidate 双向直传。
- **早到的 candidate 要缓存**（TS 侧 `pendingCandidates`）：`setRemoteDescription` 之前到达的 candidate 一律先存，之后补 add。
- 状态映射：`connected → open`；`failed | closed → closed`；`disconnected → connecting`（等重连，不是关闭）。
- `kicked` → `onError(E_REPLACED)` 且置 `replaced` 位，此后一切重建/重连都无意义。

### 6.5 对外类的形状（TS 适配层要的东西）

| 成员 | 说明 |
|---|---|
| `state()` | `'connecting' \| 'open' \| 'closed'` |
| `bufferedAmount()` | 未发出字节数 —— DataChannel 的 `send()` 不阻塞，接收慢会静默堆到爆内存；**不要恒返 0** |
| `send(bytes)` | 一帧（成帧在 TS 侧 `frame.ts` 做，Rust 只搬字节） |
| `close()` | 关 DataChannel + PeerConnection + SSE |
| `onMessage(cb)` / `onStateChange(cb)` / `onError(cb)` | 回调注册，返回取消函数 |
| `whenReady()` / `start()` | 与 TS 接口同义 |

> nshm 导出类的**具体注册宏与类型映射以 `docs/nshm.md` + `.nsh/types` 为准**。落地第一步先做一个 20 行的「Rust 类被 TSX `new` 出来 + 回调能回到 TSX」的样例，跑通再展开 —— 这是本步唯一的未知项，早暴露比晚暴露便宜。

### 6.6 成帧留在 TS

`frame.ts`（二进制头 + `Reassembler`）已经是两端共用的纯逻辑，**不要搬进 Rust**：搬一次就是两份实现，改一处必然漏一处。

## 7. 验收用例

### M1a（`cargo test`）

```rust
1) signaling: 用 wiremock/自建 axum 假服务，断言 join/signal/status 的请求体字段与解析
2) sse: 假服务推 5 条事件，断言 peers/peer-joined/peer-left/signal/kicked 分发正确
3) ice: 两种响应形状（数组 / {servers}）+ 坏条目清洗
4) peer: 两个本地 PeerConnection 直连（no ICE servers，host/guest 各一），互通 1 帧
5) cancelled sse: close() 后不再有回调（用计数断言）
```

### M1b（`nsh test`）

```tsx
// src/shared/endpoint.test.ts —— MemoryTransport + 假 HostDataSource
// host.session.list 返回 { sessions: [{ id:'s1', title:'t', updatedAt:1 }] }；断言解析与错误路径
```

手验（写进 PR 描述）：
- 桌面端开手机控制 → NSH 填配对串 → 日志 `[remote] recv hello`。
- 断开桌面端 → 300ms 内 `state: closed`，无未捕获异常。
- 同一房间第二台设备接入 → 第一台收到 `kicked`，提示「已在另一台设备上打开」，**不重连**。

## 8. 成本与风险

人日：**20–32**（其中 M1a 16–24，M1b 4–8）。

| 风险 | 影响 | 应对 |
|---|---|---|
| `webrtc-rs` 与浏览器互通细节（SDP munging、DTLS 握手、TURN 长连接） | 可能多花 5–10 人日调试 | 先做「两本地实例直连」再对真浏览器；抓 SDP 与浏览器逐段比对 |
| TURN 凭证来自服务端，可能有时效 | 长连接断后重连要重取 | 每次 `start()` 重取 ICE，不缓存到进程生命周期 |
| nshm 类导出 API 未知 | 可能卡住 M1b | 先做 20 行样例验证（§6.5） |
| 移动端后台会断 DataChannel | 掉线频繁 | M2 的重连退避 + 回前台立刻重连（`mobile.event.visibility` 已在协议里） |
| NSH `capabilities` 与 Rust 网络的关系 | 可能误以为要开 `network.hosts:"*"` | Rust 是 native code，走 app 的信任，**不受 `capabilities.network` 约束**（该门只管 TS 侧 `fetch` / `websocket` / 图片 / `net.connect`）；`nsh.json` 的 `capabilities` 本步留空 |

## 9. 落地偏差（2026-10 实施记录）

### 9.1 前提修正：NSH 的 TSX 环境**有**一套 Web 全局，缺的只有 RTC 与 EventSource

开工前以为「TSX 没有 Web API」，实测（`nsh/.nsh/types/nsh/globals.d.ts`，nsh 0.8.1）**不成立**：

| 有 | 没有 |
|---|---|
| `fetch` / `Request` / `Response` / `ReadableStream`、`WebSocket`、`AbortController`、`TextEncoder`/`TextDecoder`、`setTimeout`/`queueMicrotask`、`crypto.randomUUID`/`getRandomValues`、`URL`、`blob:` | **`RTCPeerConnection`**、**`EventSource`** |

三个后果：

1. **门 B 的判断反而更硬**：唯一的硬缺口就是 RTC（以及顺手用不上的 `EventSource`），不是「整个 Web 层」。
2. 协议层 **vendoring 零改动可编译**（`frame.ts` / `pairing.ts` / `files.ts` 里的 `TextEncoder`、`identity.ts` 里的 `crypto`、`endpoint.ts` 里的 `setTimeout` 全都现成）。
3. 门 A（局域网 WS）技术上可行（有 `WebSocket`），但**仍按已拍板走门 B** —— 理由是「不引入第二条链路」（§3），不是「做不到」。

### 9.2 命名与模板真实产物（与本文早期的猜测不同）

| 早期写法 | 实际 | 原因 |
|---|---|---|
| `nsh init nsh --template ts` | `--template mixed` | 本步就要一个 nshm crate，`mixed` 才是「TSX + `ext/<name>-native`」 |
| `ext/virlen-webrtc/` | `ext/virlen-nsh-native/` | crate 名由 `--name "Virlen NSH"` 派生（小写 + 连字符 + `-native`），specifier 也是它 |
| 手写空 `[workspace]` 自保 | 模板**已自带** | 无需额外动作 |

### 9.3 vendoring 的三处实际偏差

1. `protocol/files.ts`（25.1 KB）是早期清单漏掉的第 **16** 个文件，`api.ts` / `endpoint.ts` 引用它，必须搬。
2. `transfer-tier.ts` **没搬**：它 `import type { LinkKind } from './link-kind'`，而 link-kind 依赖 `getStats()` 的 RTC 类型 ——搬进来就是编译错误。链路档位是二期。
3. barrel `index.ts` **必须手写**：上游那份会把 `rtc` / `signaling` / `broadcast` / `link-kind` 一并导出，在本端全是编译错误。模板在 `scripts/remote-index.template.txt`。
   > 2026-10（M5）补：模板与生成物会**各自漂** —— `HelloResult` / `MESSAGES_DETAIL_CAPABILITY` 曾经只加在 `index.ts` 里，下一次 `sync-remote` 会把它们删掉（表现是 `nsh check` 报找不到导出）。加导出时**两份一起改**，改完再看一眼 `git diff` 里是否只有一份动了。

另需一处环境补丁：`nsh/src/env.d.ts` 补 `interface Crypto`。NSH 的 globals 只有 `declare const Crypto: unknown`（**值**），而上游拿 `Crypto` 当**类型**用（`ids.ts:16` / `identity.ts:81`）。运行时两个方法都在，只缺类型；值与类型分属两个命名空间，同名不冲突 —— **不要因此改 vendored 文件**。

### 9.4 M1a 的未知项已解决：跨线程回投

`ext/virlen-nsh-native/src/probe.rs` + `App.test.tsx` 验证了真实形状（WebRTC 的 DataChannel 事件正是它）：

```text
std::thread（模拟 webrtc-rs 的 tokio 线程）
  → tokio::sync::mpsc::unbounded_channel   （只搬 String / 字节，Callback 是 Rc，非 Send）
  → 引擎线程的 async fn 里 await recv
  → Callback::post(line)                   （post 只允许在引擎线程调用）
  → TSX 回调 → signal 更新 → 重渲染
```

两条实现约束（后续 signaling / peer / transport 必须照办）：

- **回调存 `Vec<Option<Callback<..>>>`**：`Option` / `Vec` 实现了 `Trace`，`#[class]` 才会把回调报给 QuickJS 的收集器（捕获了实例也不会泄漏）；换成 `Rc<RefCell<Vec<_>>>` 就没这层保护。
- **注销用「索引 + `Option` 置 None」**，不重排：`Stop` 在 nsh 里的惯用法是 `id + retain`（见 `nsh-core/src/runtime/storage.rs`），重排会让已发出的句柄错位。

`nsh test` 实测：`5 tests: 5 passed`（2 例探针 + 3 例 endpoint 闭环）。

### 9.5 两条工具链坑

1. **`nsh` 的进度写 stderr**，PowerShell 的 `2>&1` 会把它变成 `RemoteException` 并让整条命令看起来 exit 1 —— 实际是成功。脚本里一律 `cmd /c "nsh test > log 2>&1"`，别用 PowerShell 重定向。
2. **`nsh test` 不做类型检查**（打包器只转译）：barrel 漏掉 `HostApi` / `HostEvents` 时 `nsh test` 全绿，`nsh check` 才报 `TS2305`。**两个都要跑**，与 SKILL 里「check 与 build 互相证明不了对方」是同一条。

### 9.6 本步已落地 vs 待做

- 已落地：M0 全部（目录/隔离护栏/同步脚本/theme.json/拷贝件）、协议层 vendoring、`shared/endpoint.ts`、探针、
  **`signaling.rs`（join + SSE + signal + status）、`ice.rs`、`peer.rs`（guest 侧 offer/answer/trickle）、
  `transport.rs`（对外类）**、`shared/transport/rtc.ts`（TS 适配层）、
  **`src/e2e/`（本地假信令 + 端到端用例，见 §9.9）**。
- 验证：`nsh test` → **`22 tests: 22 passed`**（Rust 6 unit + 1 loopback + 15 TSX）。
- 待做：**真机手验**（需桌面端开启手机控制 + 真实信令服务），以及 M2 之后的功能步（M2 本身已落地，见 02 §9）。

### 9.7 webrtc-rs 0.21.2 的五个坑（本地直连已踩过）

1. **API 换代，网上的 0.11 示例全用不上**：没有 `APIBuilder`，改 `PeerConnectionBuilder`
   + 实现 `PeerConnectionEventHandler` trait + 注入 `Runtime`。`DataChannel` 是 `poll()` **事件流**
   （单消费者，必须在 `spawn` 里消费，否则挡住 driver）。
2. **`RTCIceCandidateInit` 的 serde 是 snake_case**（`sdp_mid` / `username_fragment`），而浏览器/TS 端
   （`candidate.toJSON()`）是 camelCase（`sdpMid` / `usernameFragment`）。直接对拷会**静默丢字段**，
   只在多 m-line 的会话里才炸。故 `peer.rs` 自定义 `WireCandidate` 做双向转换 —— 这是本步最容易漏的一处。
3. **`RTCSessionDescription` 的 serde 恰好就是 `{ type, sdp }`**，与浏览器 `RTCSessionDescriptionInit`
   一致，可以直接与 TS 端互换，不需要转换层。
4. **`bufferedAmount` 对应的是 `DataChannel::outstanding_bytes()`**（不是 `buffered_amount`）；
   `send` 收 `BytesMut`，`Vec<u8>` → `Uint8Array` 的转换由 nshm 自动完成。
5. **`default_runtime()` 每调一次都新建一个 runtime**，而 `PeerConnection` 的任务只跑在 build 时注入的
   那一个上 —— 必须进程内单例（`peer::rt()`），否则连接建得起来但不工作。

### 9.8 nsh-core 0.8.1 与源码树的差异

`nsh-core` **0.8.1 没有 `data_dir()` / `cache_dir()`**（那是 `nsh` main 分支新加的 API，见
`crates/nsh-core/src/app_dirs.rs`）。所以设备 key 的目录由 TSX 的 `process.dataDir` 传入：

```ts
new RtcTransport(baseUrl, room, process.dataDir) // 第三参可省（=" 不落盘"，每次进程重启换一个 key）
```

这也更符合 NSH 的设计：路径由 host 给，native 侧不自己猜。

> **2026-10 修正**：设备 key 的**唯一源改到 TSX**（`state/identity.ts` 的 `mk-…`）：同一个 key 既用于信令、
> 也用于 `host.hello` 的 `mobileKey`。两边各生成一份，电脑端就会把同一台设备记成两台，
> 「移除这台」也对不上。签名因此变为 `new RtcTransport(base, room, dataDir, deviceKey)` —— 只传前三个/或 `null`
> 时仍退回本机文件（探针与将来可能有的 host 侧控制台走那条路）。

### 9.9 端到端：本地假信令 + 真 PeerConnection（2026-10）

这一轮的目的是把「`signaling.rs` 只对着 TS 源码写、**从没连过任何服务端**」这条风险降下去。
做法不是等真机，而是在 `src/e2e/` 里按 **TS 客户端的契约**写一份假信令服务（`fake_signaling.rs`：
join / SSE(chunked) / signal / status / ice，含「同角色顶号 + kicked 时序 + hostOnline」），
再用**真实** `SignalingClient` + `run_guest` + 真 `PeerConnection` 跑通三条链路：

| 用例 | 验什么 |
|---|---|
| `guest_handshake_through_signaling` | join → offer/answer（trickle）→ DataChannel open → 双向一帧；且确实请求过 `/ice` |
| `second_guest_kicks_the_first` | 第二台进房 → 第一台收到 `E_REPLACED` **且收敛到 closed**（上层据此不重连） |
| `guest_without_host_fails_fast` | 房间无 host 时立即失败（不是先占位再等 15 秒） |

**顺带抓出两处镜像偏差**（都已修）：

1. **`peer_id` 只在 `join()` 写一次，SSE 事件里的对端变化没有回写** → host 角色必然踩到：
   join 时 guest 还不在，之后所有 `send`（包括 offer）静默 no-op。TS 侧 `setPeer` 改的就是字段。
   已改成共享槽 `Arc<Mutex<Option<String>>>` + 单一更新点 `set_peer()`（改槽与发事件必须同一处）。
2. **ICE 应答形状**：`ice.ts` 现行是 `{ iceServers: [...] }`，而 `ice.rs` 只认 `{ servers: [...] }`
   （一个不存在的形状）→ **静默拿到 `None`** → 降级成「仅本机候选」→ 跨网连不上且日志里一句错都没有。
   已抽成 `ice::parse()`（认 `iceServers` / `servers` / 裸数组），并加 3 个单测区分
   「没问到」（→ 保留旧缓存）与「服务端答了空」（→ 不用旧缓存）。

**测试基建的三个坑**（写假服务时踩的，值得记）：

1. **Windows 上 `accept()` 返回的 socket 继承 listener 的 nonblocking 模式**：不手动
   `set_nonblocking(false)` 就会读不到请求体 —— 表现为「join 时灵时不灵」，极难查。
2. **SSE 必须带 `transfer-encoding: chunked` 并真的按 chunk 写**：HTTP/1.1 下没有 `content-length`
   的响应默认按 chunked 解析。（我们的解析器会因为跳过非 `data:` 行而**碰巧**能读，但那只是巧合。）
3. **SSE 断开时只能给「仍在房间里」的人广播 `peer-left`**：被顶号的连接早已被移出房间，
   多推一条会让 host 拆掉刚为新 guest 建好的 pc，offer 永远发不出去。
