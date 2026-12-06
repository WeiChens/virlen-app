// 把 Rust 的 `RtcTransport`（`virlen-nsh-native`）包成 `virlen-remote` 的 `Transport`。
//
// 为什么需要这一层：Rust 类的方法名与 `Transport` 差两处 ——
//   · `state` 在 Rust 侧是 `string`，契约要求 `'connecting' | 'open' | 'closed'`；
//   · `onXxx` 在 Rust 侧返回**注册句柄**（number），契约要求返回**取消函数**，
//     且允许多个订阅者（`Endpoint` 只订阅一次，但契约不限制）。
// 所以这里维护 Set 分发，Rust 侧只注册一个转发器。
//
// ⚠️ 语义唯一源仍是 `virlen-remote/src/transport/rtc.ts`：状态映射、`E_REPLACED`
// 的「不能重连」口径都在那边，这里只做形状转换，不重新解释。

import { RtcTransport as NativeRtcTransport } from 'virlen-nsh-native'
import { BridgeError } from '../remote/index'
import type { ErrorCode, Transport, TransportState } from '../remote/index'

export interface NshRtcTransportOptions {
  /** 信令基址，如 `https://virlen.cn/api/rtc/`（末尾斜杠可有可无）。 */
  baseUrl: string
  /** 房间号，**必须**由 `roomFor(电脑 key)` 派生（不要自己拼 `virlen:`）。 */
  room: string
  /** 持久化目录（TSX 的 `process.dataDir`）：设备 key 落在这里。 */
  dataDir?: string | null
  /**
   * 设备 key（`mk-…`）。
   *
   * ⚠️ 唯一源是 `state/identity.ts`：同一个 key 既用于信令、也用于 `host.hello` 的
   * `mobileKey`。两边各生成一份，电脑端就会把同一台设备记成两台。
   */
  deviceKey?: string | null
}

export class NshRtcTransport implements Transport {
  private readonly native: NativeRtcTransport
  private currentState: TransportState = 'connecting'
  private readonly messageListeners = new Set<(bytes: Uint8Array) => void>()
  private readonly stateListeners = new Set<(state: TransportState) => void>()
  private readonly errorListeners = new Set<(error: Error) => void>()

  constructor(options: NshRtcTransportOptions) {
    this.native = new NativeRtcTransport(
      options.baseUrl,
      options.room,
      options.dataDir ?? null,
      options.deviceKey ?? null,
    )

    // 注册一次，向内分发（Rust 侧回调只在引擎线程上被 post）
    this.native.onStateChange((state) => {
      this.currentState = state as TransportState
      for (const listener of [...this.stateListeners]) listener(this.currentState)
    })
    this.native.onMessage((bytes) => {
      for (const listener of [...this.messageListeners]) listener(bytes)
    })
    this.native.onError((code, message) => {
      // 用协议层的 BridgeError（有 code 字段）：上层靠 `code === 'E_REPLACED'` 决定「不重连」
      const error = new BridgeError(code as ErrorCode, message)
      for (const listener of [...this.errorListeners]) listener(error)
    })
  }

  get state(): TransportState {
    return this.currentState
  }

  get bufferedAmount(): number {
    return this.native.bufferedAmount
  }

  /** 加入信令房间并开始协商。重复调用无副作用（Rust 侧幂等）。 */
  start(): void {
    // Rust 的 `start()` 是 async fn（返回 Promise），但它的语义是「起后台任务」，
    // 立刻 resolve —— 这里不 await，链路可用性由 `whenReady` / 状态回调表达。
    void this.native.start()
  }

  whenReady(): Promise<void> {
    return this.native.whenReady()
  }

  send(bytes: Uint8Array): void {
    this.native.send(bytes)
  }

  close(): void {
    this.native.close()
  }

  onMessage(listener: (bytes: Uint8Array) => void): () => void {
    this.messageListeners.add(listener)
    return () => {
      this.messageListeners.delete(listener)
    }
  }

  onStateChange(listener: (state: TransportState) => void): () => void {
    this.stateListeners.add(listener)
    return () => {
      this.stateListeners.delete(listener)
    }
  }

  onError(listener: (error: Error) => void): () => void {
    this.errorListeners.add(listener)
    return () => {
      this.errorListeners.delete(listener)
    }
  }
}
