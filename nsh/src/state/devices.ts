// 设备记录：一台电脑一条，`grant`（授权凭证）是「下次不用重新配对」的全部依据。
//
// 与手机端 `store/devices.ts` 同口径的字段（少 alias / 头像等二期 UI 字段）：
// 名字存的是**电脑自报的名字**，用户改的别名是另一列（二期再加，混在一起会污染「事实」）。
//
// 落盘 `nsh-devices.json`；读到的坏记录逐条丢弃，不整体放弃（一条坏记录不该让人重配所有电脑）。

import { readJson, writeJson } from './persist'

const FILE = 'nsh-devices.json'

export interface DeviceRecord {
  /** 电脑设备 key（`dk-…`，旧电脑端可能是 `host-…`）。 */
  hostKey: string
  /** 电脑自报的名字。 */
  name: string
  /** 授权凭证（`gt-…`）。 */
  grant: string
  signalUrl?: string
  room?: string
  issuedAt?: number
  expiresAt?: number
  lastConnectedAt?: number
}

function isRecord(value: unknown): value is DeviceRecord {
  if (!value || typeof value !== 'object') return false
  const record = value as Partial<DeviceRecord>
  return (
    typeof record.hostKey === 'string' &&
    record.hostKey.length > 0 &&
    typeof record.grant === 'string' &&
    record.grant.length > 0
  )
}

export async function loadDevices(dataDir: string | null): Promise<DeviceRecord[]> {
  const raw = await readJson<unknown>(dataDir, FILE)
  if (!Array.isArray(raw)) return []
  return raw.filter(isRecord)
}

export async function saveDevices(dataDir: string | null, list: DeviceRecord[]): Promise<void> {
  await writeJson(dataDir, FILE, list)
}

/** 插入或替换（同 hostKey 只留一条），新的排在最前 —— 列表按「最近连接」排序的自然结果。 */
export function upsertDevice(list: readonly DeviceRecord[], next: DeviceRecord): DeviceRecord[] {
  return [next, ...list.filter((record) => record.hostKey !== next.hostKey)]
}

export function findDevice(list: readonly DeviceRecord[], hostKey: string): DeviceRecord | undefined {
  return list.find((record) => record.hostKey === hostKey)
}
