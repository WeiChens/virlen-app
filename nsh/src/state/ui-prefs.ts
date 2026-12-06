// 界面偏好（侧栏宽度与收起态）：存在 nsh 的设备级键值存储（`Storage`，跨启动保留、上限 5MB）。
//
// 为什么不写进 core 的 settings：那份是 CLI / 桌面端 / NSH 共用的模型与 Provider 配置（§8.2），
// 把某一端的外观塞进去，别的端下次读到的就是不认识的键。桌面端把侧栏宽度放在浏览器侧存储，
// nsh 的对等物就是 `Storage`（不是数据根下的文件：这点偏好够不上一个 JSON 的维护成本）。

import { Storage } from 'nsh'
import { HOST_SIDEBAR_DEFAULT_WIDTH, clampHostSidebarWidth } from '../domain/layout'

/** `Storage` 只有字符串键值，值是一份 JSON。 */
const KEY = 'host.sidebar'

export interface UiPrefs {
  /** 侧栏宽度（点）：读回来时已夹在 180–500 */
  sidebarWidth: number
  /** 侧栏收起（收起不写宽度 0：宽度与收起是两件事，再展开要回到原宽度） */
  sidebarCollapsed: boolean
}

export const DEFAULT_PREFS: UiPrefs = {
  sidebarWidth: HOST_SIDEBAR_DEFAULT_WIDTH,
  sidebarCollapsed: false,
}

/** 把存下来的原文收成一份可用的偏好：坏字段各自回默认，不搞「整份作废」。 */
export function normalizePrefs(raw: string | null): UiPrefs {
  if (!raw) return DEFAULT_PREFS
  let parsed: unknown
  try {
    parsed = JSON.parse(raw)
  } catch {
    return DEFAULT_PREFS
  }
  if (!parsed || typeof parsed !== 'object') return DEFAULT_PREFS
  const record = parsed as Record<string, unknown>
  const width = record.sidebarWidth
  return {
    sidebarWidth:
      typeof width === 'number' ? clampHostSidebarWidth(width) : DEFAULT_PREFS.sidebarWidth,
    sidebarCollapsed: record.sidebarCollapsed === true,
  }
}

/** 读偏好：没有 / 坏了都回默认（一份外观偏好不该挡住对话）。 */
export async function loadPrefs(): Promise<UiPrefs> {
  try {
    return normalizePrefs(await Storage.getItem(KEY))
  } catch {
    return DEFAULT_PREFS
  }
}

/**
 * 写偏好：拖完一次、收起一次各写一次，不在拖动过程中写。
 *
 * 失败向上抛：调用方决定要不要说（界面把这次失败当成「只是没记住」，不打断对话）。
 */
export async function savePrefs(prefs: UiPrefs): Promise<void> {
  await Storage.setItem(KEY, JSON.stringify(prefs))
}
