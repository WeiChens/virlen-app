// 本端的设备身份（`mk-…`）：信令日志、电脑端「已绑定设备」列表都靠它。
//
// 首次运行生成一次，之后**持久不变**（取舍见 vendored 的 `protocol/identity.ts`：
// 拿不到可靠硬件指纹，随机生成 + 落盘是唯一同时满足「不重复」与「重来还是它」的做法）。
//
// ⚠️ 它是**设备 key 的唯一源**：Rust 侧信令用的 key 由这里经 transport 传入，
// 不要让它再自己生成一份 —— 两个 key 会让电脑端把同一台设备记成两台（见 transport.rs）。

import { newDeviceKey } from '../shared/remote/index'
import { readJson, writeJson } from './persist'

const FILE = 'nsh-identity.json'

export interface MobileIdentity {
  /** `mk-…`。 */
  deviceKey: string
  /** 电脑端列表里显示的名字。 */
  name: string
}

/** 读身份；没有或坏了就生成一份并落盘。 */
export async function loadIdentity(dataDir: string | null): Promise<MobileIdentity> {
  const saved = await readJson<MobileIdentity>(dataDir, FILE)
  if (saved && typeof saved.deviceKey === 'string' && saved.deviceKey.startsWith('mk-')) {
    return saved
  }
  const identity: MobileIdentity = { deviceKey: newDeviceKey('mobile'), name: 'Virlen NSH' }
  await writeJson(dataDir, FILE, identity)
  return identity
}
