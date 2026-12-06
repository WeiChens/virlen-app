// 本机模式的左栏（桌面端侧栏的同形）：新建对话 + 会话列表 + 底部状态与出口。
//
// 与客端的 `screens/sessions` 不是一份东西：那边是「连另一台电脑」的会话窗口（有链路、
// 有断开），这里是本机引擎直读的会话表。共用的是视觉口径（行高、字号、选中态）——所以
// 两处的行都写成「标题 + 时间 + 状态点」，不各造一套。
//
// 选中态读 `store.current()`：`List` 会回收单元格，行里只能读 signal，不能把 id 存进闭包。

import { List, Text, View } from 'nsh'
import { timeFormat } from '../../copied/time'
import { copy } from '../../domain/copy'
import type { HostSession, HostStore } from '../../state/host'
import { Button, EmptyState } from '../../ui'
import { RADIUS, color } from '../../ui/tokens'

export interface HostSidebarProps {
  store: HostStore
  width: number
  /** 当前会话 id（`null` = 停在欢迎态）。 */
  currentId: () => string | null
  onOpen: (session: HostSession) => void
  onNewSession: () => void
  /** 回配对 / 客端页。 */
  onOpenConnect: () => void
  onOpenDiagnostics: () => void
}

export function HostSidebar(props: HostSidebarProps) {
  const store = props.store
  /** 底部那行状态：演示模式说人话，有配置就说「Provider · model」。 */
  const statusLine = (): string => {
    const info = store.info()
    if (!info) return ''
    if (info.demo) return copy.hostDemoShort
    return copy.hostModelLine(info.providerName || copy.hostTitle, info.model)
  }

  return (
    <View
      testID="host-sidebar"
      class="bg-card"
      style={{
        width: props.width,
        borderRightWidth: 1,
        borderColor: color('border'),
      }}
    >
      <View style={{ padding: 10 }}>
        <Button
          testID="host-new-session"
          label={copy.hostNewSession}
          variant="primary"
          stretch={true}
          onPress={props.onNewSession}
        />
      </View>

      <List
        class="flex-1"
        contentClass="px-2 pb-2"
        each={store.sessions()}
        keyExtractor={(session) => session.id}
        empty={<EmptyState title={copy.hostNoSessions} />}
        children={(session) => (
          <SessionRow session={session} currentId={props.currentId} onOpen={props.onOpen} />
        )}
      />

      <View
        style={{
          paddingHorizontal: 10,
          paddingVertical: 8,
          gap: 6,
          borderTopWidth: 1,
          borderColor: color('border'),
        }}
      >
        <Text
          testID="host-model-line"
          class="text-muted-foreground"
          style={{ fontSize: 11, numberOfLines: 1 }}
        >
          {statusLine()}
        </Text>
        <View style={{ flexDirection: 'row', gap: 6 }}>
          <Button
            testID="host-open-connect"
            label={copy.hostConnectDesktop}
            size="sm"
            variant="ghost"
            onPress={props.onOpenConnect}
          />
          <Button
            testID="host-open-diagnostics"
            label={copy.diagnostics}
            size="sm"
            variant="ghost"
            onPress={props.onOpenDiagnostics}
          />
        </View>
      </View>
    </View>
  )
}

/**
 * 一行会话。
 *
 * 入参是 `List` 给的**取值函数**：单元格会被回收成另一条会话，传值就只画第一次那条。
 */
function SessionRow(props: {
  session: () => HostSession
  currentId: () => string | null
  onOpen: (session: HostSession) => void
}) {
  const selected = (): boolean => props.currentId() === props.session().id
  const session = (): HostSession => props.session()
  return (
    <View
      class={selected() ? 'bg-accent' : 'bg-transparent'}
      onPress={() => props.onOpen(props.session())}
      style={{ paddingHorizontal: 10, paddingVertical: 8, gap: 2, borderRadius: RADIUS }}
      hoverStyle={{ backgroundColor: color('accent') }}
      activeStyle={{ opacity: 0.85 }}
    >
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
        <Text
          class="text-foreground"
          style={{ flex: 1, fontSize: 13, numberOfLines: 1 }}
        >
          {session().title || copy.untitledSession}
        </Text>
        {session().working ? (
          <View
            accessibilityLabel={copy.working}
            style={{ width: 6, height: 6, borderRadius: 3, backgroundColor: color('success') }}
          />
        ) : null}
      </View>
      <Text class="text-muted-foreground" style={{ fontSize: 11, numberOfLines: 1 }}>
        {timeFormat(session().updatedAt)}
        {session().workspace ? ` · ${session().workspace}` : ''}
      </Text>
    </View>
  )
}
