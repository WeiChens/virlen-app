// 连接失败的语义与文案（**单一源**）：`ConnectErrorReason` 的定义也在这里 ——
// 它天然是一张「原因 → 用户该做什么」的表，把它和文案拆到两个文件只会让它漂成两套。
//
// 每条文案都要求能回答「我现在该做什么」：笼统一句「被拒绝」会让用户反复点连接，
// 而真正需要的是去电脑前重新出配对串。

import { BridgeError } from '../shared/remote/index'

/**
 * 失败原因。
 *
 * 分这么细的理由：这几种情况用户要做的**动作完全不同** ——
 * 凭证过期要重新配对、被移除要重新配对并等电脑确认、配对串过期只要重新生成、
 * 被顶号**不能重连**、电脑不在线则稍后再试。
 */
export type ConnectErrorReason =
  | 'offline'
  | 'timeout'
  | 'denied'
  | 'expired'
  | 'revoked'
  | 'ticket-expired'
  | 'replaced'
  /** 链路中断后自动重连次数用尽（已退回登录态）。 */
  | 'dropped'
  | 'version'
  | 'unknown'

/**
 * 「硬拒绝」：再重连也不会变好，必须回到登录态并让用户重新配对 / 升级。
 *
 * 与之相对的是「软失败」（超时 / 电脑离线 / 链路错）—— 那些继续退避才是对的，
 * 把用户踢回去反而是打扰。
 */
export const HARD_DENIALS: ReadonlySet<ConnectErrorReason> = new Set<ConnectErrorReason>([
  'revoked',
  'expired',
  'ticket-expired',
  'replaced',
  'denied',
])

/** 把任意抛出物归类成 `ConnectErrorReason`（与手机端 `classifyError` 同判据）。 */
export function classifyConnectError(err: unknown): ConnectErrorReason {
  if (err instanceof BridgeError) {
    if (err.code === 'E_REPLACED') return 'replaced'
    if (err.code === 'E_DENIED') {
      // 电脑端的拒因（`data.reason`）：能区分就不要退化成笼统的「被拒」
      const detail = (err.data as { reason?: unknown } | undefined)?.reason
      if (detail === 'expired') return 'expired'
      if (detail === 'revoked') return 'revoked'
      if (detail === 'ticket-expired') return 'ticket-expired'
      return 'denied'
    }
    if (err.code === 'E_TIMEOUT') return 'timeout'
    if (err.code === 'E_UNSUPPORTED') return 'version'
    if (err.code === 'E_TRANSPORT') return 'offline'
    return 'unknown'
  }
  // 非 BridgeError：多为链路建立失败（信令异常 / 协商失败）→ 归为不在线
  return 'offline'
}

/** 错误 → 用户可读文案。涉及凭证的三种必须出现「配对」（否则用户只会反复点连接）。 */
export function describeConnectError(err: unknown, reason: ConnectErrorReason): string {
  switch (reason) {
    case 'offline':
      return '电脑不在线（电脑上没有运行 Virlen，或没有开启手机控制）'
    case 'timeout':
      return '连接超时：电脑没有响应'
    case 'version':
      return '协议版本不匹配，请升级客户端（或电脑端 Virlen）'
    case 'replaced':
      return '该电脑已被另一台设备接管连接'
    case 'dropped':
      return '与电脑的连接已中断，自动重连 3 次仍未恢复。可以点「重试」，或在电脑上重新生成配对串。'
    case 'expired':
      return '授权凭证已过期（最长 90 天），请在电脑上重新配对'
    case 'revoked':
      return '这台设备已被电脑端移除，请重新配对并由电脑确认'
    case 'ticket-expired':
      return '配对串已过期，请在电脑上重新生成'
    case 'denied':
      return err instanceof Error && err.message ? err.message : '电脑端拒绝了本次连接'
    default:
      return err instanceof Error && err.message ? err.message : '连接失败'
  }
}

/**
 * 连接状态的一句话（登录页与会话列表顶部共用）。
 *
 * 只取展示需要的字段：这里的入参是**结构**而不是 `ConnectionState`，
 * 免得 `domain/` 反过来依赖 `state/` 的类型（本文件是被 `state/connection.ts` 引用的那一侧）。
 */
export interface ConnectionSnapshot {
  status: 'idle' | 'connecting' | 'online' | 'error'
  link: 'open' | 'connecting' | 'closed'
  targetName?: string
  device?: { name: string }
  reconnecting?: { attempt: number; total: number }
  error?: { message: string }
}

export function describeConnection(current: ConnectionSnapshot): string {
  if (current.status === 'connecting') return '正在连接…'
  if (current.status === 'online') {
    if (current.reconnecting) {
      return `正在重连 ${current.reconnecting.attempt}/${current.reconnecting.total}…`
    }
    const name = current.device ? current.device.name : current.targetName
    // 链路的健康度与「登录态」是两件事：掉线时不弹回登录页，但要说清楚现在收不到东西
    const link = current.link === 'open' ? '链路正常' : '链路中断'
    return `已连接 · ${name} · ${link}`
  }
  if (current.status === 'error') return current.error ? current.error.message : '连接失败'
  return '未连接'
}
