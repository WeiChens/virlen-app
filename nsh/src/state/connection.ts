// 连接状态机（登录 + 链路健康度）—— 对齐 `virlen-mobile/src/store/connection.ts`。
//
// 两种「状态」刻意分开：
// - `status` 是**登录结果**（未连接 / 连接中 / 已上线 / 出错）；
// - `link` 是**当前链路的健康度**（open / connecting / closed）。
// 掉线不把用户踢回登录态（会话与消息还在内存里），只是暂时收不到 —— 只有重连次数用尽
// 或电脑端硬拒绝才回登录态。
//
// 本端删掉了手机端的 `chatStore` / `filesStore` / `linkStore` / `resolveIceFor` 接线（M2 不做那些），
// 保留：配对串 → hello → 凭证两处落盘 → 掉线退避重连 → 被顶号不重连。
//
// ⚠️ 「链路已死」只有一个收口（`noteLinkDead`）：状态上报的 closed、宽限看门狗到点，
// 都走它。两条路径各自排重连，就会出现「说重连 3 次、实际试了 7 次」。

import { signal } from 'nsh'
import {
  MESSAGES_DETAIL_CAPABILITY,
  PROTOCOL_VERSION,
  BridgeError,
  createCaller,
  roomFor,
  type HelloResult,
  type HostApi,
  type Transport,
  type TransportState,
} from '../shared/remote/index'
import { openEndpoint, type RemoteEndpoint } from '../shared/endpoint'
import { NshRtcTransport } from '../shared/transport/rtc'
import {
  HARD_DENIALS,
  classifyConnectError,
  describeConnectError,
  type ConnectErrorReason,
} from '../domain/connection-copy'
import { loadDevices, saveDevices, upsertDevice, type DeviceRecord } from './devices'
import { loadIdentity, type MobileIdentity } from './identity'

export type ConnectionStatus = 'idle' | 'connecting' | 'online' | 'error'
export type LinkState = 'open' | 'connecting' | 'closed'

export interface ConnectionState {
  status: ConnectionStatus
  targetName?: string
  device?: { id: string; name: string }
  capabilities: string[]
  link: LinkState
  reconnecting?: { attempt: number; total: number }
  error?: { reason: ConnectErrorReason; message: string }
}

export interface ConnectOptions {
  /** 电脑设备 key（`dk-…`）。 */
  hostKey: string
  /** 电脑显示名（连接期间展示用；连上后以电脑自报的为准）。 */
  deviceName: string
  /** 一次性配对票据，或已配对设备的授权凭证。 */
  token: string
  /** 信令基址，如 `https://virlen.cn/api/rtc/`。 */
  signalUrl: string
  /** 信令房间号；缺省用 `roomFor(hostKey)` 派生（不要自己拼 `virlen:`）。 */
  room?: string
  /**
   * 本次手上是**一次性配对票据**（现场配对）。
   *
   * 为什么必须显式传：电脑端在这种情形下要弹窗等人点确认才回 hello，握手得给到 60 秒；
   * 已配对设备凭凭证直连，保持 4 秒快速失败（否则「电脑不在线」要等一分钟才说出口）。
   *
   * ⚠️ 不要用令牌前缀（`pr-`）判分支：共享包明确不校验前缀。
   */
  pairing?: boolean
  /** 一次性的注入（用例 / 联调）：不参与重连。生产不传，由 `makeTransport` 造。 */
  transport?: Transport
  /** 内部：`reconnect` = 掉线后的重建尝试（失败不回登录态）。 */
  mode?: 'connect' | 'reconnect'
}

/** 超时与退避。默认值照抄手机端；可注入是给用例用的（不用等 17 秒才验到 dropped）。 */
export interface ConnectionTiming {
  /** 已配对设备直连的 hello 超时。 */
  helloTimeoutMs: number
  /** 现场配对（电脑端要弹窗）的 hello 超时。 */
  pairingHelloTimeoutMs: number
  /** 链路建立（信令 + ICE）超时。 */
  linkTimeoutMs: number
  /** 自动重连的退避间隔：第 N 项 = 第 N 次尝试前的等待。 */
  reconnectDelays: number[]
  /** 链路 `connecting` 后的宽限期：到点仍未回到 open → 按死链路处理。 */
  graceMs: number
}

export const DEFAULT_TIMING: ConnectionTiming = {
  helloTimeoutMs: 4000,
  pairingHelloTimeoutMs: 60_000,
  linkTimeoutMs: 15_000,
  reconnectDelays: [2000, 5000, 10_000],
  graceMs: 8000,
}

/**
 * 本端声明的能力（一期子集，见 docs/nsh-client/02 §4）。
 *
 * ⚠️ 声明 ≠ 能用：入口显隐一律看**电脑端 hello 应答里有没有同一个名字**。
 * 这份清单只是「我会什么」的输入，不代表电脑端认。
 */
export const CLIENT_CAPABILITIES: readonly string[] = [
  'session.list',
  'session.send',
  'session.cancel',
  'session.resume',
  'interaction.answer',
  'stream.delta',
  MESSAGES_DETAIL_CAPABILITY,
]

export interface ConnectionStoreOptions {
  /** 数据根（`process.dataDir`）；null = 只存内存（web 目标 / 用例）。 */
  dataDir?: string | null
  timing?: Partial<ConnectionTiming>
  /** 造链路的工厂（默认 RTC）。用例据此注入内存链路。 */
  makeTransport?: (options: ConnectOptions, identity: MobileIdentity, dataDir: string | null) => Transport
  /**
   * 新链路就绪（hello 通过）后的钩子。
   *
   * M4 在这里接 `resync`：重连拿到的是**全新 Endpoint**，旧链路的所有订阅
   * （含 `host.session.subscribe`）都没了，必须重订阅 + 重拉运行态。
   */
  onEndpointReady?: (endpoint: RemoteEndpoint, hello: HelloResult) => void
}

function defaultMakeTransport(
  options: ConnectOptions,
  identity: MobileIdentity,
  dataDir: string | null,
): Transport {
  return new NshRtcTransport({
    baseUrl: options.signalUrl,
    // 房间号必须由电脑 key 派生（手机端踩过：拿 host-xxx 当房间名 → 服务端 404）
    room: options.room ?? roomFor(options.hostKey),
    dataDir,
    deviceKey: identity.deviceKey,
  })
}

function withTimeout<T>(promise: Promise<T>, ms: number): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new BridgeError('E_TIMEOUT', '链路建立超时')), ms)
    promise.then(
      (value) => {
        clearTimeout(timer)
        resolve(value)
      },
      (err) => {
        clearTimeout(timer)
        reject(err)
      },
    )
  })
}

export class ConnectionStore {
  readonly state = signal<ConnectionState>({ status: 'idle', capabilities: [], link: 'closed' })
  /** 已知电脑（`hostKey` 唯一）。M3 的设备列表读它。 */
  readonly devices = signal<DeviceRecord[]>([])

  private readonly timing: ConnectionTiming
  private readonly dataDir: string | null
  private readonly makeTransportImpl: NonNullable<ConnectionStoreOptions['makeTransport']>
  private readonly onEndpointReadyImpl?: ConnectionStoreOptions['onEndpointReady']

  private offLink: (() => void) | null = null
  private offError: (() => void) | null = null
  /** 本次连接是否被顶号：置位后**不再自动重连**（否则两台设备会互相顶来顶去）。 */
  private replaced = false
  private reconnectTimer: ReturnType<typeof setTimeout> | null = null
  private graceTimer: ReturnType<typeof setTimeout> | null = null
  private reconnectAttempt = 0
  /** 重连所需的最小信息（**不存 transport**：重建链路必须新建）。 */
  private lastOptions: ConnectOptions | null = null
  /** 本次 `connect()` 是否进行中（避免与「链路 open」重复发 hello）。 */
  private connecting = false
  private active: { transport: Transport; endpoint: RemoteEndpoint } | null = null
  private identity: MobileIdentity | null = null
  private devicesLoaded = false

  constructor(options: ConnectionStoreOptions = {}) {
    this.timing = { ...DEFAULT_TIMING, ...options.timing }
    this.dataDir = options.dataDir ?? null
    this.makeTransportImpl = options.makeTransport ?? defaultMakeTransport
    this.onEndpointReadyImpl = options.onEndpointReady
  }

  /**
   * 尝试连接。**返回是否成功**（同时写状态，供界面渲染）。
   * 失败不抛出 —— 登录页按状态渲染即可。
   */
  async connect(options: ConnectOptions): Promise<boolean> {
    const isReconnect = options.mode === 'reconnect'
    this.clearReconnectTimer()
    this.closeActive()
    // 被顶号的标记只对上一次连接有意义：主动重连时清零
    this.replaced = false
    this.connecting = true
    if (isReconnect) {
      this.setState({ link: 'connecting' })
    } else {
      this.reconnectAttempt = 0
      this.setState({
        status: 'connecting',
        targetName: options.deviceName,
        capabilities: [],
        link: 'connecting',
        reconnecting: undefined,
        error: undefined,
      })
    }

    let transport: Transport | null = null
    let endpoint: RemoteEndpoint | null = null
    try {
      const identity = await this.identityOrLoad()
      await this.ensureDevices()
      transport = options.transport ?? this.makeTransportImpl(options, identity, this.dataDir)
      endpoint = openEndpoint(transport, { defaultTimeoutMs: 10_000 })

      this.offLink = transport.onStateChange((state) => this.onLinkState(state))
      // 致命错误（被顶号）单独一条通道：它的后果与「掉线」相反（不能重连）
      this.offError = transport.onError?.((err) => this.onLinkError(err)) ?? null

      // 1) 启动链路（RTC：加入信令房间 + 协商）
      await Promise.resolve(transport.start?.())
      // 2) 等链路真正可用（DataChannel open），否则 hello 会因 E_TRANSPORT 直接失败
      await withTimeout(
        transport.whenReady ? transport.whenReady() : Promise.resolve(),
        this.timing.linkTimeoutMs,
      )

      // 现场配对：电脑端要弹窗等人点，给足 60 秒
      const helloTimeout = options.pairing
        ? this.timing.pairingHelloTimeoutMs
        : this.timing.helloTimeoutMs
      const hello = await this.handshake(endpoint, identity, options.token, helloTimeout)

      this.active = { transport, endpoint: endpoint }

      /*
       * 本次之后该用哪个令牌 —— **电脑端回传的凭证优先**。
       *
       * ⚠️ 只写设备记录、重连参数仍留一次性票据是本项目踩过的真机缺陷：
       * 票据在配对那一刻就被电脑端消费掉了，于是「列表里点得进去（用 grant）、
       * 自动重连永远失败（用死票）」，界面上却是「配对串已过期」而设备明明还在。
       */
      const reconnectToken = hello.grant?.token ?? options.token
      const hostKey = hello.deviceId || options.hostKey
      const previous = this.devices().find((record) => record.hostKey === hostKey)
      const deviceName = hello.deviceName || options.deviceName
      await this.saveDevice({
        hostKey,
        // 存电脑自报的名字（不是用户改的别名 —— 二期有 alias 时也不混）
        name: deviceName,
        grant: reconnectToken,
        signalUrl: options.signalUrl,
        room: options.room ?? roomFor(options.hostKey),
        ...(hello.grant ? { issuedAt: hello.grant.issuedAt, expiresAt: hello.grant.expiresAt } : {}),
        lastConnectedAt: Date.now(),
      })

      this.reconnectAttempt = 0
      /*
       * 注入的 transport 不能用于重连（用例专用），故不记住重连参数。
       * `pairing` 也是**一次性**的：重连走已签发的凭证，电脑端不再弹窗，
       * 不该把 60 秒的等待带进重连。
       */
      this.lastOptions = options.transport
        ? null
        : { ...options, token: reconnectToken, mode: 'connect', pairing: false }

      this.setState({
        status: 'online',
        device: { id: hostKey, name: previous?.name || deviceName },
        capabilities: hello.capabilities,
        link: 'open',
        reconnecting: undefined,
        error: undefined,
      })
      this.onEndpointReadyImpl?.(endpoint, hello)
      return true
    } catch (err) {
      /*
       * ⚠️ 顺序关键：**先退订，再关链路**。
       * `transport.close()` 会上报 `closed`，回调若还挂着，这一次「失败的重连尝试」
       * 就会被当成「又掉线了一次」→ 重连计数多记一次。
       */
      this.offLink?.()
      this.offLink = null
      this.offError?.()
      this.offError = null
      endpoint?.dispose()
      transport?.close()

      const reason = classifyConnectError(err)
      if (isReconnect) {
        if (HARD_DENIALS.has(reason)) {
          this.failHard(reason, err)
          return false
        }
        // 软失败：不把用户踢回登录态，由退避继续或等手动重连
        this.setState({ link: 'closed' })
        return false
      }
      this.setState({
        status: 'error',
        targetName: options.deviceName,
        capabilities: [],
        link: 'closed',
        error: { reason, message: describeConnectError(err, reason) },
      })
      return false
    } finally {
      this.connecting = false
    }
  }

  /** 断开并回到登录态（用户主动）。清掉重连信息，否则下一次抖动会「自动连回去」。 */
  disconnect(): void {
    this.lastOptions = null
    this.reconnectAttempt = 0
    this.clearReconnectTimer()
    this.clearGraceTimer()
    this.closeActive()
    this.setState({ status: 'idle', capabilities: [], link: 'closed', reconnecting: undefined, error: undefined })
  }

  /** 手动重连（复用已保存的设备信息，**不是**重新配对）。 */
  async reconnectNow(): Promise<void> {
    const options = this.lastOptions
    if (!options) return
    this.reconnectAttempt = 0
    this.clearReconnectTimer()
    const ok = await this.connect({ ...options, mode: 'reconnect' })
    if (!ok) this.scheduleReconnect()
  }

  /** 测试与「重连按钮可用性」的判据：没有它就没法重连。 */
  getLastOptions(): ConnectOptions | null {
    return this.lastOptions
  }

  /** 读出已保存的设备（首页「用已保存的设备连接」需要它，不必等到 connect）。 */
  async loadSavedDevices(): Promise<DeviceRecord[]> {
    return this.ensureDevices()
  }

  /** 从错误态回到可重试的 idle。 */
  clearError(): void {
    if (this.state().status === 'error') {
      this.setState({ status: 'idle', capabilities: [], link: 'closed', error: undefined })
    }
  }

  /* ───────────────────────── 内部 ───────────────────────── */

  /**
   * 发一次 `host.hello`。
   *
   * 抽成一处是为了让「首次连接」与「重连」用同一份报文：少一处手写差异，
   * 就少一个「重连时参数不对」的坑。
   */
  private async handshake(
    endpoint: RemoteEndpoint,
    identity: MobileIdentity,
    token: string,
    timeoutMs: number,
  ): Promise<HelloResult> {
    const hello = await endpoint.caller.call(
      'host.hello',
      {
        protocolVersion: PROTOCOL_VERSION,
        client: { platform: process.platform, appVersion: '0.1.0' },
        capabilities: [...CLIENT_CAPABILITIES],
        token,
        mobileKey: identity.deviceKey,
        mobileName: identity.name,
        /** 必须显式声明：不传就每帧发整段正文（O(n²)），M4 才有观感差异但那时没人回头补。 */
        streamMode: 'delta',
      },
      timeoutMs,
    )
    /*
     * 主版本不匹配 = 不要试图兼容（共享包 `negotiate` 同口径）。
     * 缺字段视为旧电脑端：真正的兜底是后续调用拿 `E_UNSUPPORTED`，这里不能凭缺席就拒绝。
     */
    if (typeof hello.protocolVersion === 'number' && hello.protocolVersion !== PROTOCOL_VERSION) {
      throw new BridgeError(
        'E_UNSUPPORTED',
        `协议版本不匹配：电脑端 ${hello.protocolVersion}，本端 ${PROTOCOL_VERSION}`,
      )
    }
    return hello
  }

  private onLinkState(state: TransportState): void {
    // 被顶号：后续状态变化不再参与任何决策 —— 重连会去抢别人的线
    if (this.replaced) return
    const current = this.state()
    if (state === 'open') {
      this.reconnectAttempt = 0
      this.clearReconnectTimer()
      this.clearGraceTimer()
      if (current.link !== 'open' || current.reconnecting) {
        this.setState({ link: 'open', reconnecting: undefined })
      }
      return
    }
    const link: LinkState = state === 'connecting' ? 'connecting' : 'closed'
    if (current.link !== link) this.setState({ link })
    if (current.status !== 'online') return
    if (state === 'closed') {
      // 链路闭死 → 只能重建（Transport 没有 reconnect）
      this.noteLinkDead()
      return
    }
    // `connecting`（`disconnected` 的映射）先只起看门狗：它常常自己会好，
    // 而等到底都没好就是个死链路
    this.armGraceTimer()
  }

  /**
   * 链路级错误。目前只有一种需要特殊处理：**被顶号**（`E_REPLACED`）。
   *
   * 它与掉线的动作完全相反 —— 掉线要退避重连，被顶号绝不能：重连会把刚接入的那台
   * 顶掉，两台设备就会来回抢（服务端是「后来者优先」）。
   */
  private onLinkError(err: unknown): void {
    if (!(err instanceof BridgeError) || err.code !== 'E_REPLACED') return
    this.replaced = true
    this.failHard('replaced', err)
  }

  /** 「链路已死」的唯一收口（状态上报的 closed、看门狗到点都走它）。 */
  private noteLinkDead(): void {
    if (this.replaced) return
    this.clearGraceTimer()
    const current = this.state()
    if (current.status !== 'online' || !this.lastOptions) return
    if (current.link !== 'closed') this.setState({ link: 'closed' })
    this.scheduleReconnect()
  }

  private armGraceTimer(): void {
    if (this.graceTimer || this.replaced) return
    this.graceTimer = setTimeout(() => {
      this.graceTimer = null
      const current = this.state()
      // 宽限期内已恢复（或已有人接手重连）就不插手
      if (current.link === 'open' || current.status !== 'online') return
      this.noteLinkDead()
    }, this.timing.graceMs)
  }

  private clearGraceTimer(): void {
    if (this.graceTimer) {
      clearTimeout(this.graceTimer)
      this.graceTimer = null
    }
  }

  private scheduleReconnect(): void {
    if (this.reconnectTimer) return
    // 已硬拒绝 / 已放弃 / 主动断开（lastOptions 为空）→ 不再排新的重连
    if (this.replaced || !this.lastOptions) return
    if (this.state().status !== 'online') return
    const delay = this.timing.reconnectDelays[this.reconnectAttempt]
    if (delay === undefined) {
      this.giveUpReconnecting()
      return
    }
    const attempt = this.reconnectAttempt + 1
    this.reconnectAttempt = attempt
    this.setState({ reconnecting: { attempt, total: this.timing.reconnectDelays.length } })
    this.reconnectTimer = setTimeout(() => {
      this.reconnectTimer = null
      const options = this.lastOptions
      if (!options) return
      if (this.state().status !== 'online') return
      void this.connect({ ...options, mode: 'reconnect' }).then((ok) => {
        if (!ok) this.scheduleReconnect()
      })
    }, delay)
  }

  /**
   * 自动重连次数用尽 → 回到登录态。
   *
   * 为何不是「留在原页给个重新连接按钮」：留在原地时界面还挂着会话与消息、看上去
   * 「还在连着」，而实际一个字节都发不出去 —— 那比退回去更容易让人误会。
   *
   * ⚠️ 这里**不动**设备记录：凭证还在本地，重连不需要重新配对。
   */
  private giveUpReconnecting(): void {
    this.clearReconnectTimer()
    this.clearGraceTimer()
    this.lastOptions = null
    this.reconnectAttempt = 0
    this.closeActive()
    this.setState({
      status: 'error',
      capabilities: [],
      link: 'closed',
      reconnecting: undefined,
      // reason 与具体错误无关：「重试次数用尽」本身就是结论
      error: { reason: 'dropped', message: describeConnectError(null, 'dropped') },
    })
  }

  /** 硬拒绝 / 不可恢复 → 回登录态并停止一切自动重连。 */
  private failHard(reason: ConnectErrorReason, err: unknown): void {
    this.clearReconnectTimer()
    this.clearGraceTimer()
    // 不再自动重连，也不保留重连参数（否则链路一抖又「偷偷连回去」）
    this.lastOptions = null
    this.reconnectAttempt = 0
    this.closeActive()
    this.setState({
      status: 'error',
      capabilities: [],
      link: 'closed',
      reconnecting: undefined,
      error: { reason, message: describeConnectError(err, reason) },
    })
  }

  private closeActive(): void {
    // 先退订旧链路的回调：`close()` 会引发状态变化，回调还挂着就会误判成「又掉线了」
    this.offLink?.()
    this.offLink = null
    this.offError?.()
    this.offError = null
    if (this.active) {
      this.active.endpoint.dispose()
      this.active.transport.close()
      this.active = null
    }
  }

  private clearReconnectTimer(): void {
    if (this.reconnectTimer) {
      clearTimeout(this.reconnectTimer)
      this.reconnectTimer = null
    }
  }

  private setState(patch: Partial<ConnectionState>): void {
    this.state.update((current) => ({ ...current, ...patch }))
  }

  private async identityOrLoad(): Promise<MobileIdentity> {
    if (!this.identity) this.identity = await loadIdentity(this.dataDir)
    return this.identity
  }

  private async ensureDevices(): Promise<DeviceRecord[]> {
    if (!this.devicesLoaded) {
      this.devices.set(await loadDevices(this.dataDir))
      this.devicesLoaded = true
    }
    return this.devices()
  }

  private async saveDevice(record: DeviceRecord): Promise<void> {
    const next = upsertDevice(this.devices(), record)
    this.devices.set(next)
    await saveDevices(this.dataDir, next)
  }
}
