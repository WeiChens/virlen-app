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
├── nsh.json                      # capabilities 留空（Rust 侧网络不受 capabilities 约束）
├── App.tsx                       # mount(<Window id="main"><DebugConnect/></Window>)
├── tsconfig.json
├── scripts/
│   ├── sync-remote.mjs           # 从 ../../node_modules/virlen-remote/src 同步
│   └── assert-isolation.mjs      # M0 的隔离护栏
├── src/
│   ├── shared/remote/            # ★ vendored（文件头带版本戳）
│   │   ├── index.ts
│   │   ├── VERSION
│   │   ├── protocol/{frame,errors,ids,identity,pairing,answer,hello,
│   │   │              message-actions,message-files,agents,compress,
│   │   │              tool-args,api,endpoint,host}.ts
│   │   └── transport/{types,transfer-tier,ice}.ts
│   ├── shared/transport/rtc.ts   # ★ Rust 类的 TS 适配（Transport 接口）
│   ├── shared/endpoint.ts        # openEndpoint(transport) → Endpoint + caller/subscriber
│   └── ui/debug-connect.tsx      # 临时表单：配对串 + 连接按钮 + 帧日志
└── ext/virlen-webrtc/
    ├── Cargo.toml                # webrtc / tokio / reqwest / serde / futures
    └── src/
        ├── lib.rs                # #[native_module] 注册
        ├── signaling.rs          # ★ join / events(SSE) / signal / status
        ├── ice.rs                # ★ GET base/ice → IceServer 列表
        ├── peer.rs               # ★ guest 角色 PeerConnection + DataChannel
        └── transport.rs          # ★ 对外类：state / buffered / send / close / 回调
```

### vendoring 清单

搬：`protocol/*` 全部 15 个文件、`transport/{types,transfer-tier,ice,memory}.ts`。

**不搬**（并写清理由，避免下次有人“顺手补齐”）：

| 文件 | 不搬的理由 |
|---|---|
| `transport/rtc.ts` | 浏览器 `RTCPeerConnection`；本端由 Rust 实现同语义 |
| `transport/signaling.ts` | 浏览器 `EventSource`；本端由 Rust 实现同语义（§6.1 逐字） |
| `transport/ice.ts` | **搬**（纯逻辑：`sanitizeIceServers` / `parseIceText` / `formatIceServers` 给设置页用）；只有 `fetchIceServers` 的实现在 Rust |
| `transport/broadcast.ts` | 依赖 `BroadcastChannel`（同源跨 tab），NSH 无对应物 |
| `transport/memory.ts` | **搬**（零依赖，只用 `queueMicrotask`）—— 它就是 M1b 与后续所有用例的假链路；`nsh/` 没有 `package.json`，不能靠 devDependency 拿它 |
| `transport/link-kind.ts` | 依赖 `getStats()` |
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
