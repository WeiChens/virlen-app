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
