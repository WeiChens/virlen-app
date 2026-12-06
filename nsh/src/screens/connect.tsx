// 登录页（M2 的可见形态，M7 换成控件层）：粘贴配对串 → 连接；已配对过就点设备直接连。
//
// 一期刻意只有这些：配对串输入、已保存设备、状态一句话。
// 会话列表从 M3 开始 —— 本页只负责「把链路连上」，之后不长在这里。

import { Text, View, signal } from 'nsh'
import { parsePairingPayload, roomOfPayload } from '../shared/remote/index'
import { describeConnection } from '../domain/connection-copy'
import { copy } from '../domain/copy'
import { ConnectionStore, type ConnectOptions } from '../state/connection'
import type { DeviceRecord } from '../state/devices'
import { Banner, Button, Screen, TextField } from '../ui'

/**
 * 配对串里没带 `signal` 时的缺省信令基址。
 *
 * 生产电脑端出码时都会带上；缺省值只是让手写的测试串也能跑（自建服务填自己的地址）。
 */
const DEFAULT_SIGNAL_URL = 'https://virlen.cn/api/rtc/'

export interface ConnectScreenProps {
  store: ConnectionStore
  onOpenDiagnostics: () => void
  /** 进本机模式（引擎跑在本进程里，不连电脑）。 */
  onOpenHost: () => void
}

export function ConnectScreen(props: ConnectScreenProps) {
  const { store, onOpenDiagnostics, onOpenHost } = props
  const draft = signal('')
  const localError = signal('')
  // 首页要显示已保存的电脑（否则「重开 app 不用重新配对」这条看不出来）
  void store.loadSavedDevices()

  const start = (options: ConnectOptions): void => {
    localError.set('')
    void store.connect(options)
  }

  const connectFromDraft = (): void => {
    const raw = draft()
    const payload = parsePairingPayload(raw)
    if (!payload) {
      localError.set(raw.trim() ? copy.pairingInvalid : copy.pairingMissing)
      return
    }
    start({
      hostKey: payload.host,
      deviceName: payload.name,
      token: payload.ticket,
      signalUrl: payload.signal ?? DEFAULT_SIGNAL_URL,
      room: roomOfPayload(payload),
      // 现场配对：电脑端会弹窗等人点确认，握手给 60 秒（timing 在 connection.ts）
      pairing: true,
    })
  }

  const connectSaved = (device: DeviceRecord): void => {
    start({
      hostKey: device.hostKey,
      deviceName: device.name,
      token: device.grant,
      signalUrl: device.signalUrl ?? DEFAULT_SIGNAL_URL,
      ...(device.room ? { room: device.room } : {}),
    })
  }

  const status = (): string => describeConnection(store.state())

  return (
    <Screen testID="screen-connect">
      <View style={{ flex: 1, padding: 24, gap: 16 }}>
        <View style={{ gap: 4 }}>
          <Text class="text-foreground" style={{ fontSize: 26, fontWeight: 700 }}>
            {copy.appName}
          </Text>
          <Text class="text-muted-foreground" style={{ fontSize: 14 }}>{copy.connectTagline}</Text>
        </View>

        <TextField
          testID="pairing-input"
          value={draft()}
          placeholder={copy.pairingPlaceholder}
          onChange={(value) => draft.set(value)}
          onSubmit={() => connectFromDraft()}
        />
        <View style={{ flexDirection: 'row' }}>
          <Button label={copy.connect} variant="primary" onPress={connectFromDraft} />
        </View>

        {/* 连接失败要能读（错误条不自动消失）；其它状态是一句话，用次要文字 */}
        {store.state().status === 'error' ? (
          <Banner variant="error" text={status()} testID="connect-error" />
        ) : (
          <Text class="text-muted-foreground" style={{ fontSize: 13 }}>{status()}</Text>
        )}

        {store.devices().length > 0 ? (
          <View style={{ gap: 8 }}>
            <Text class="text-muted-foreground" style={{ fontSize: 12 }}>{copy.savedDevices}</Text>
            {store.devices().map((device) => (
              <View style={{ flexDirection: 'row' }}>
                <Button label={device.name} onPress={() => connectSaved(device)} />
              </View>
            ))}
          </View>
        ) : null}

        {localError() ? <Banner variant="error" text={localError()} testID="connect-local-error" /> : null}

        <View style={{ flexDirection: 'row', gap: 8 }}>
          <Button label={copy.hostTitle} variant="ghost" size="sm" testID="open-host" onPress={onOpenHost} />
          <Button label={copy.diagnostics} variant="ghost" size="sm" onPress={onOpenDiagnostics} />
        </View>
      </View>
    </Screen>
  )
}
