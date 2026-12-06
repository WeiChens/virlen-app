// 传输层与协议层的接缝：一条 `Transport` → `Endpoint` → 带类型的 caller / events。
//
// 与手机端同构（`virlen-mobile/src/api/transport.ts` + `store/connection.ts`）：
// 差别只在 Transport 由 Rust 提供（`shared/transport/rtc.ts`），协议层一行不改。
//
// ⚠️ 方法名与事件名的唯一源是 vendored 的 `remote/protocol/api.ts`（与桌面端同一份）。
// 不要在这里另写一份「方法表」；要调用新方法时签名自然从 `HostApi` 上取到。

import { Endpoint, createCaller, createSubscriber } from './remote/index'
import type { HostApi, HostEvents, Transport, TypedCaller, TypedSubscriber } from './remote/index'

export interface RemoteEndpoint {
  readonly endpoint: Endpoint
  /** 我调电脑端：`caller.call('host.session.list', {})` */
  readonly caller: TypedCaller<HostApi>
  /** 我订阅电脑端推的事件：`events.subscribe('host.event.stream', …)` */
  readonly events: TypedSubscriber<HostEvents>
  dispose(): void
}

export interface OpenEndpointOptions {
  /**
   * 协议层默认超时。缺省走上游的 10 秒；hello 协商后会按电脑端下发调整
   * （见 `Endpoint` 的 `setTimeout` 语义与 `docs/nsh-client/02`）。
   */
  defaultTimeoutMs?: number
}

/** 把一条传输接成可用的协议端点。链路本身由调用方 `start()`（RTC 需要）。 */
export function openEndpoint(transport: Transport, options: OpenEndpointOptions = {}): RemoteEndpoint {
  const endpoint = new Endpoint({
    transport,
    ...(options.defaultTimeoutMs !== undefined ? { defaultTimeoutMs: options.defaultTimeoutMs } : {}),
  })
  return {
    endpoint,
    caller: createCaller<HostApi>(endpoint),
    events: createSubscriber<HostEvents>(endpoint),
    dispose: () => endpoint.dispose(),
  }
}
