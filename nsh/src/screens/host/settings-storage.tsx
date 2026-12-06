// 存储（设置 → 存储）：库与附件的占用 + 三个维护动作。
//
// 数字全由 Rust 的 `DbMaintenance` 算（`db_stats`，与桌面端同一份口径）；本端只负责排版与确认。
// 「整理数据库」（VACUUM）独占连接、可能要几十秒，**必须**先过一道确认框：截图里那一排按钮
// 最右边那颗要是点了就开始，误触代价太大。

import { Text, View, signal } from 'nsh'
// 弹层用底座那个（与 `sidebar.tsx` 的删除确认框同一份）：`ui/` 没再包一层，这里不另造
import { Dialog } from 'nsh/base'
import { copy } from '../../domain/copy'
import { formatBytes } from '../../domain/host-settings'
import type { HostStorageStats, HostStore } from '../../state/host'
import { Button, Card } from '../../ui'

export function HostStorageGroup(props: { store: HostStore }) {
  const store = props.store
  const confirming = signal(false)

  const stats = (): HostStorageStats | null => store.storage()
  const busy = (): '' | 'checkpoint' | 'vacuum' | 'gc' => store.storageBusy()

  /** 总占用 = 库三件（主库 / WAL / SHM）+ 附件目录。 */
  const total = (): number => {
    const value = stats()
    if (!value) return 0
    return (
      Number(value.dbBytes) +
      Number(value.walBytes) +
      Number(value.shmBytes) +
      Number(value.attachmentsBytes)
    )
  }

  const run = (action: 'checkpoint' | 'vacuum' | 'gc'): void => {
    void store.runStorage(action)
  }

  return (
    <Card variant="flat" padding="sm">
      <View style={{ gap: 10 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <Text class="text-foreground" style={{ flex: 1, fontSize: 13, fontWeight: 600 }}>
            {copy.hostSettingsStorage}
          </Text>
          <Button
            testID="host-storage-refresh"
            label={copy.hostSettingsReload}
            size="sm"
            variant="ghost"
            disabled={busy() !== ''}
            onPress={() => void store.loadStorage()}
          />
        </View>

        {stats() ? (
          <View style={{ gap: 6 }}>
            <StatRow
              testID="host-storage-total"
              label={copy.hostStorageTotal}
              value={formatBytes(total())}
              strong={true}
            />
            <StatRow label={copy.hostStorageDb} value={formatBytes(stats()!.dbBytes)} />
            <StatRow label={copy.hostStorageWal} value={formatBytes(stats()!.walBytes)} />
            <StatRow
              label={copy.hostStorageReclaimable}
              value={copy.hostStoragePages(
                Number(stats()!.freelistPages),
                formatBytes(Number(stats()!.freelistPages) * Number(stats()!.pageSize)),
              )}
            />
            <StatRow
              label={copy.hostStorageAttachments}
              value={copy.hostStorageFiles(
                Number(stats()!.attachmentsFiles),
                formatBytes(Number(stats()!.attachmentsBytes)),
              )}
            />
            <StatRow label={copy.hostStorageSessions} value={String(stats()!.sessionCount)} />
            <StatRow label={copy.hostStorageMessages} value={String(stats()!.messageCount)} />
          </View>
        ) : (
          <Text testID="host-storage-empty" class="text-muted-foreground" style={{ fontSize: 11 }}>
            {copy.hostStorageUnavailable}
          </Text>
        )}

        <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
          {copy.hostStorageHint}
        </Text>

        <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>
          <Button
            testID="host-storage-checkpoint"
            label={busy() === 'checkpoint' ? copy.hostStorageBusyAction : copy.hostStorageCheckpoint}
            size="sm"
            variant="secondary"
            disabled={busy() !== '' || !stats()}
            onPress={() => run('checkpoint')}
          />
          <Button
            testID="host-storage-gc"
            label={busy() === 'gc' ? copy.hostStorageBusyAction : copy.hostStorageGc}
            size="sm"
            variant="secondary"
            disabled={busy() !== '' || !stats()}
            onPress={() => run('gc')}
          />
          <Button
            testID="host-storage-vacuum"
            label={busy() === 'vacuum' ? copy.hostStorageBusyAction : copy.hostStorageVacuum}
            size="sm"
            variant="primary"
            disabled={busy() !== '' || !stats()}
            onPress={() => confirming.set(true)}
          />
        </View>
      </View>

      <Dialog
        testID="host-storage-confirm"
        open={confirming()}
        animation="fade"
        onOpenChange={(next) => {
          if (!next) confirming.set(false)
        }}
        // 弹层默认从左上角排（`Dialog` 自己不带外观）：撑满 + 双向居中由这里给
        style={{ height: '100%', alignItems: 'center', justifyContent: 'center' }}
        backdropClass="bg-black/40"
      >
        <Card variant="flat" padding="md">
          <View style={{ width: 340, gap: 12 }}>
            <Text class="text-foreground" style={{ fontSize: 14, fontWeight: 600 }}>
              {copy.hostStorageVacuum}
            </Text>
            <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
              {copy.hostStorageHint}
            </Text>
            <View style={{ flexDirection: 'row', justifyContent: 'flex-end', gap: 8 }}>
              <Button
                testID="host-storage-cancel"
                label={copy.cancel}
                size="sm"
                variant="ghost"
                onPress={() => confirming.set(false)}
              />
              <Button
                testID="host-storage-confirm-run"
                label={copy.hostStorageVacuum}
                size="sm"
                variant="primary"
                onPress={() => {
                  confirming.set(false)
                  run('vacuum')
                }}
              />
            </View>
          </View>
        </Card>
      </Dialog>
    </Card>
  )
}

/** 一行「指标 → 值」。 */
function StatRow(props: {
  label: string
  value: string
  strong?: boolean
  testID?: string
}) {
  return (
    <View
      testID={props.testID}
      style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}
    >
      <Text class="text-muted-foreground" style={{ flex: 1, fontSize: 12 }}>
        {props.label}
      </Text>
      <Text
        class="text-foreground"
        style={{ fontSize: props.strong ? 14 : 12, fontWeight: props.strong ? 600 : 400 }}
      >
        {props.value}
      </Text>
    </View>
  )
}
