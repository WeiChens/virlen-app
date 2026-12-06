# M2 — 连接状态机 + hello/能力协商 + 凭证落盘 + 重连

> 本步把「连接」做成一个可被界面依赖的状态机。做完之后 M3 起只需要读 `connection.state`。

## 1. 目标与验收

**一句话**：填一次配对串 → 上线；杀掉链路 → 自动重连（3 次退避）；被踢/凭证吊销 → 明确告诉我们该「重新配对」还是「稍后重试」。

验收：

1. 首次配对（一次性票据）→ `status: 'online'`，且本地多出 `{hostId, deviceId, grantToken, signalUrl}` 一条设备记录。
2. 关掉 NSH 进程重开 → 用凭证直连，**不再需要配对串**，且 hello 超时按 4s 快速失败（不是 60s）。
3. 桌面端「移除设备」后重连 → `error.reason === 'revoked'`（说人话：需要重新配对）。
4. `nsh test`：用假 transport 覆盖 `offline / timeout / denied / revoked / ticket-expired / dropped` 六条分支各一例。

## 2. 前置

- M1 的 `openEndpoint()` 与 `Transport`（门 B：Rust RTC）可用，且 M1a 的「被顶号 / SSE 取消 / 候选缓存」三条已通过。
- `src/shared/remote` 里有 `parsePairingPayload` / `roomFor` / `negotiate` / `intersectCapabilities`。

## 3. 范围

**做**
- `ConnectionStore`（signals，不是 MobX）：`status` / `targetName` / `device` / `capabilities` / `link` / `reconnecting` / `error`。
- 配对串解析 → 连接目标（三种输入：URL、`vrp1:` 混淆层、旧明文 JSON）。
- hello 握手 + 能力交集 + `grant` 落盘（两处）。
- 断线重连（3 次退避）+ 被顶号不重连。
- 设备记录读写（`fs/promises` + `process.dataDir`）。

**不做**
- 不做会话/消息（M3/M4）。本步上线后界面只有一个「已连接 · 设备名 · 链路类型」。
- 不做 ICE 自定义 UI（手机端 `api/ice.ts` 那套）—— 门 B 的传输自己管 ICE，先用服务端下发的那一份。
- 不做 `linkStore` 的「选中候选对」统计面板（`getStats` 只在 RTC 端有意义）。
- 不做审计、设备重命名、多设备切换（一期只有一台当前设备）。

## 4. 数据契约（逐字对齐，不可自创）

### hello 入参

```ts
HelloParams = {
  protocolVersion: number            // = PROTOCOL_VERSION（共享包常量，不要写死）
  client: { platform: string; appVersion: string }
  capabilities: string[]
  token?: string                    // 一次性票据（首次配对）或 grant（已配对）
  mobileKey?: string                // 本机设备 key（mk-…）
  mobileName?: string
  streamMode?: 'full' | 'delta'     // ★ 必须显式传 'delta'
}
```

⚠️ `streamMode` **必须显式声明**：服务端不猜，不传就每帧发整段正文（O(n²)）。这条在 M4 才有观感差异，但漏在这里以后没人会回头补。

### hello 应答

```ts
HelloResult = {
  protocolVersion: number
  host: { platform: string; appVersion: string }
  capabilities: string[]            // ★ 电脑侧 ACL 能力集（当前实现直接回它，不做交集）
  paired: boolean
  deviceName: string
  deviceId?: string                 // 电脑设备 key（`dk-…`），房间号来源
  grant?: GrantRecord               // 含首次配对新签发的那条
}
```

**`grant` 必须同时写进两处**（主仓库 §5.9 真机缺陷，别只写一处）：

1. 设备记录里的 `grantToken`（下次连选用谁）；
2. **本次连接的重连参数** —— 手机端把它存在 `connection.ts` 的 `lastOptions.token`。
   只写设备记录、重连参数仍留一次性票据 → 之后每次重连都拿**已作废的票**握手 → 电脑端判 `ticket-expired` → 用户看到「二维码已过期」而设备列表里那台机器明明还在。

### 本端声明的能力（一期子集）

```ts
const CLIENT_CAPABILITIES = [
  'session.list', 'session.send', 'session.cancel', 'session.resume',
  'interaction.answer',
  'stream.delta',
  MESSAGES_DETAIL_CAPABILITY,   // 'session.messages.detail' → 两阶段加载（M4）
]
```

二期再追加：`session.create/rename/pin/delete`、`session.model`、`session.workspace`、`session.context`、`session.compress`、`COMPRESS_MODE_CAPABILITY`、`SESSION_AGENT_CAPABILITY`、`MESSAGE_QUOTE_CAPABILITY`、`MESSAGE_DELETE_CAPABILITY`、`MESSAGE_DETAIL_CAPABILITY`、`MESSAGE_FILE_CAPABILITY`、四个 `FILE_*_CAPABILITY`。

> 纪律：**声明 ≠ 能用**。任何入口的显隐都看「hello 应答里有没有同一个名字」，不看本端声明。

### 状态与错误

```ts
type ConnectionStatus = 'idle' | 'connecting' | 'online' | 'error'
type LinkState = 'open' | 'connecting' | 'closed'
type ConnectErrorReason =
  | 'offline' | 'timeout' | 'denied' | 'expired' | 'revoked'
  | 'ticket-expired' | 'replaced' | 'dropped' | 'version' | 'unknown'
```

### 超时与退避（照抄手机端，别自创）

| 常量 | 值 | 含义 |
|---|---|---|
| `HELLO_TIMEOUT_MS` | 4000 | 已配对设备直连；失败即「电脑不在线」 |
| `PAIRING_HELLO_TIMEOUT_MS` | 60000 | 现场配对：电脑端会弹窗等人点确认 |
| `LINK_TIMEOUT_MS` | 15000 | 链路建立总超时 |
| `RECONNECT_DELAYS` | `[2000, 5000, 10000]` | 3 次后退回登录页（`dropped`） |
| `Endpoint.defaultTimeoutMs` | 10000 | 单次 RPC |

## 5. 落点（文件）

> 均在 `nsh/` 之下（`nsh/src/...`），不是仓库根的 `src/`（见 [M0](00-repo-layout-and-isolation.md)）。

```text
src/
├── shared/remote/…                 # 已就位（M1）
├── state/
│   ├── connection.ts               # ★ 本步主体：状态机（对齐 virlen-mobile/src/store/connection.ts）
│   ├── devices.ts                  # 设备记录（key/id/name/lastSeen/grantToken）
│   └── persist.ts                  # fs/promises JSON 读写（process.dataDir）
└── domain/
    └── connection-copy.ts          # 每个 ConnectErrorReason → 中文文案（单一源）
```

**参考实现**：`E:\code\virlen\virlen-mobile\src\store\connection.ts`（838 行）。
本端要**删掉**的部分：`chatStore` / `filesStore` / `linkStore` 的接线、`resolveIceFor`、`createTransport` 的 Broadcast 分支。预计落到 250–320 行。

## 6. 实现要点

1. **`pairing` 必须显式传布尔值**，不要用票据前缀（`pr-`）判分支。共享包明确不校验前缀；靠前缀判 = 埋一个「上游改前缀 → 静默退回 4 秒超时」的坑。
2. **新 Endpoint = 订阅全失效**。重连拿到的是全新 `Endpoint`，旧链路的所有订阅（含 `host.session.subscribe`）都没了。M2 在这里只留一个 `onEndpointReady` 钩子（空实现 + TODO），M4 接 `resync`。
3. **被顶号（`E_REPLACED`）走 `Transport.onError`，不进 `onStateChange`** —— 它要的直接后果与掉线相反：掉线重连，顶号**绝不重连**，只提示「已在另一台设备上打开」。
4. **`link: 'closed'` 不把用户踢回登录页**。分层：`status` 是登录结果，`link` 是链路健康度。掉线时保留内存里的会话（M4 的缓存）并显示「正在重连 1/3」。
5. **设备记录落盘**：写 `process.dataDir` 下的 `devices.json`（`fs/promises`，先写 `.tmp` 再改名，避免半截文件）。不要用明文放 `grantToken` 到日志。
6. **配对串解析要能吃三种输入**（`parsePairingPayload` 已实现）：`https://virlen.cn/mobile?t=…`、`vrp1:…`、旧明文 JSON。输入框一次粘贴即可，不要自己做正则。
7. **`room` 一律用 `roomFor(hostId)` 派生**，不要自己拼 `virlen:` 前缀字符串（手机端踩过：拿 `host-xxx` 当房间名 → 服务端 404 → 显示「电脑不在线」而电脑其实在线）。
8. **`deviceId` 可能缺席**（旧电脑端）：缺席时用配对串里的 `host` 兜底，并在设置页标「目标设备待确认」。

## 7. 验收用例（`nsh test`）

```tsx
// src/state/connection.test.ts —— 全部用 MemoryTransport + 假 host handler
1) 现场配对：host.hello 回 { paired:true, deviceId:'dk-1', grant:{…} } → status online
   断言 devices.json 里 grantToken 与 lastOptions.token 同一值
2) ticket-expired：host.hello 抛 BridgeError('E_UNAUTHORIZED',{reason:'ticket-expired'})
   → error.reason === 'ticket-expired'，且不进入重连
3) 掉线三次：transport 依次 closed ×3 → reconnecting.attempt 走到 3 → error.reason === 'dropped'
4) 顶号：onError(new BridgeError('E_REPLACED')) → error.reason === 'replaced' 且 RECONNECT_DELAYS 一个定时器都没起
5) 版本不匹配：host 回 protocolVersion+1 → error.reason === 'version'
```

## 8. 风险与退出条件

| 风险 | 应对 |
|---|---|
| 电脑端 hello 不做能力交集（现状） | 本端用 `intersectCapabilities(local, remote)` 自己算，别假设 remote 就是交集 |
| 移动端回前台时 DataChannel 已被回收，但状态还停在 `open` | 订阅 `mobile.event.visibility`（协议已有）：回前台立即探活，探不通直接走 `noteLinkDead()` |
| `process.dataDir` 在 iOS/Android 上的行为与桌面不同 | 一期只保证桌面 + Android；iOS 上用 `fs/promises` 的沙盒目录，M7 打包时实测 |
| 重连期间用户点了发送 | 发送统一走 `connection.endpoint`，无 endpoint 时直接回「未连接」并保留输入框草稿（M5 落） |

## 9. 落地情况（2026-10）

已落地，`nsh test` 实测 **7 个用例全绿**（`src/state/connection.test.ts`）：

| # | 用例 | 结论 |
|---|---|---|
| 1 | 现场配对 → online | `devices()` 的 `grant` 与 `getLastOptions().token` **同一值**；`pairing` 已置 false |
| 2 | `ticket-expired` | `error.reason === 'ticket-expired'`，`reconnecting` 未置（硬拒绝不退避） |
| 3 | `revoked` | 同上（补充用例，覆盖 `data.reason` 的另一种） |
| 4 | 掉线三次 | `reconnecting.attempt` 走完 3 次 → `error.reason === 'dropped'`，且 `lastOptions` 已清 |
| 5 | 被顶号 | `replaced`，等 80ms 后仍无 `reconnecting`（一个定时器都没起） |
| 6 | `protocolVersion + 1` | `version` |
| 7 | 链路建立失败 | `offline` |

文件（均在 `nsh/src/` 下，与 §5 的计划一致）：

```text
state/persist.ts            fs/promises（process.dataDir）下的 JSON 读写：先 .tmp 再 rename
state/identity.ts           设备身份（mk-…）—— 设备 key 的**唯一源**
state/devices.ts            设备记录（hostKey/name/grant/room/lastConnectedAt…）
state/connection.ts         ★ 状态机（connect / 断线退避 / 顶号 / failHard）
state/connection.test.ts    七条分支
```

### 9.1 与本文的偏差

1. **`ConnectionStore` 用工厂注入链路**（`makeTransport(options, identity, dataDir)`）而不是 `options.transport`。
   原因：注入的 transport 不能重建，而「掉线三次」必须让每次重连拿到**新**链路。
   `options.transport` 仍保留（一次性失败用例），但那种情况下 `lastOptions = null`（不重连）—— 与手机端同口径。
2. **退避与超时可注入**（`timing`），默认值照抄 §4 的表格。不可注入就得在用例里真等 17 秒。
3. **版本校验放在握手处**：`hello.protocolVersion` 是数字且不等于 `PROTOCOL_VERSION` → 抛 `E_UNSUPPORTED`。
   缺字段当作旧电脑端（不能凭缺席就拒绝，真正的兜底是后续调用的 `E_UNSUPPORTED`）。手机端没这一步，
   本文例 5 要求它，所以落在 `handshake()` 里。
4. **不做 `reverify`**（链路代际更替后的重新授权）：本端 Rust 链路断开时会报 `closed` → 走退避重连，
   而重连本身会重发 hello。真正需要 `reverify` 的是「同一次 connect 内链路被透明重建」，一期不会发生（M5 再看）。
5. **错误码用 `E_DENIED` + `data.reason`**（本文 §7 例 2 早期写的是 `E_UNAUTHORIZED`，共享包里没有这个 code）。
6. `onEndpointReady(endpoint, hello)` 钩子已留（构造参数），M4 在那里接 resync。

### 9.2 设备 key 的唯一源（跨层纠错）

手机端只有一份 key（localStorage）；本端一开始有两份：Rust 侧信令自己生成 `mk-…` 写文件，
TSX 侧 hello 另生成一份。后果是电脑端把同一台设备记成两台，而且「移除这台」只移除得掉一份。
现在：**TSX 的 `state/identity.ts` 是唯一源**，经 `new RtcTransport(base, room, dataDir, deviceKey)` 传给 Rust；
只传 `null` 时 Rust 才退回本机文件（见 01 §9.8 的修正）。

### 9.3 登录页（可手验的最小形态）

`src/screens/connect.tsx`（默认页）+ `src/screens/probe.tsx`（诊断页，M1 的探针搬过来的）。
登录页只有三件东西：配对串输入框、已配对电脑列表（点一下就用 grant 直连）、状态一句话。
`App.tsx` 用一个 `signal` 在两页之间切（`nsh build` 与 `App.test.tsx` 均已验）。

两个落地细节：

- **`Input` 在 `nsh/base` 而不是 `nsh`**（Gallery 示例同此）；`onChange` 的载荷是 `{ value }`。
- 颜色 token 是 `destructive`（不是我一开始写的 `danger`）：`nsh build` 会对未知 class 告警。

于是真机手验只剩：电脑端开「手机控制」→ 复制配对串 → 本端粘进输入框 → 点「连接」。
看到 `已连接 · 设备名 · 链路正常` 之后再看日志里的 `[remote] recv hello`。

### 9.4 隔离护栏的口径修正

原护栏用正则匹配 import 字面里的 `/src/`，结果 `App.tsx` 引入**自己的** `./src/state/connection`
就被判成「越界到 Tauri 前端」。已改成**解析后的路径**：以 `dirname(file)` 为基解开相对路径，
只要离开 `nsh/` 就算越界（与具体目标无关）。并按临时越界文件验证过：
`import ... from '../../src/utils/time'` 与 `@/services/foo` 都会被拦住。
