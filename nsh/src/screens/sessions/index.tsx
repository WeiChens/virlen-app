// 会话列表（M3，M7 换成控件层）：一个 `List`，行里只读数据（回收安全 —— 行内任何展开/选中态都得放 signal）。
//
// 顺序完全照电脑侧给的，一个字都不重排（理由见 `state/sessions.ts` 文件头）：
// 于是「置顶的老会话」排第一是正常的，别在这里加 sort。
//
// 桌面双栏时它是左栏（`selectedId` 有值 → 高亮当前会话）；手机上它是整页（没有「当前」的概念）。

import { List, Text, View } from 'nsh'
import type { SessionSummaryDTO } from '../../shared/remote/index'
import { timeFormat } from '../../copied/time'
import { copy } from '../../domain/copy'
import { sessionTitle } from '../../domain/session-view'
import type { InteractionsStore } from '../../state/interactions'
import type { SessionsStore } from '../../state/sessions'
import { AppBar, Badge, Banner, Button, Card, EmptyState, Screen } from '../../ui'
import { InteractionCards } from '../interactions'

export interface SessionsScreenProps {
  store: SessionsStore
  /** 待应答交互：本页只画**全局**卡片（不属于任何会话的那种）。 */
  interactions: InteractionsStore
  /** 顶部一句话：连的是哪台电脑、链路如何（App 组装，屏幕本身不认识连接状态机）。 */
  subtitle: string
  /** 桌面双栏：当前打开的会话 id（高亮那一行）。手机上传 `undefined`。 */
  selectedId?: () => string | null
  onOpen: (session: SessionSummaryDTO) => void
  onDisconnect: () => void
}

export function SessionsScreen(props: SessionsScreenProps) {
  const { store, onOpen, onDisconnect } = props
  const selected = (): string | null => props.selectedId?.() ?? null
  return (
    <Screen testID="screen-sessions">
      <AppBar
        title={copy.sessionsTitle}
        subtitle={props.subtitle}
        trailing={<Button label={copy.disconnect} size="sm" variant="ghost" onPress={onDisconnect} />}
      />

      {/* 全局卡片（`sessionId === ''`）：会话未知的授权只在电脑上等着时，这里是唯一的入口 */}
      <InteractionCards
        store={props.interactions}
        entries={() => props.interactions.visibleFor(null)}
        notice={() => props.interactions.notice()}
      />

      {store.error() ? (
        <Banner
          variant="error"
          text={store.error()!}
          action={{ label: copy.retry, onPress: () => void store.refresh() }}
          testID="sessions-error"
        />
      ) : null}

      {store.sessions().length === 0 ? (
        // 没拉到之前说「还没有会话」是不成立的结论：两者必须分开
        <EmptyState title={store.loaded() ? copy.noSessions : copy.loadingSessions} />
      ) : (
        <List
          class="flex-1"
          each={store.sessions()}
          keyExtractor={(item) => item.id}
          children={(item) => <SessionRow session={item} selected={selected} onOpen={onOpen} />}
        />
      )}
    </Screen>
  )
}

/**
 * 一行会话。
 *
 * 入参是 `List` 给的**取值函数**而不是值：单元格会被回收给另一条数据，
 * 传值就只画了第一次那条（滚动时看到「行没变、内容串了」就是这个原因）。
 */
function SessionRow(props: {
  session: () => SessionSummaryDTO
  selected: () => string | null
  onOpen: (session: SessionSummaryDTO) => void
}) {
  const isSelected = (): boolean => props.selected() === props.session().id
  return (
    <Card
      variant={isSelected() ? 'selected' : 'plain'}
      padding="none"
      onPress={() => props.onOpen(props.session())}
    >
      <View
        style={{ flexDirection: 'row', alignItems: 'center', gap: 12, paddingHorizontal: 12, paddingVertical: 10 }}
      >
        <View style={{ flex: 1, gap: 2 }}>
          <Text class="text-foreground" style={{ fontSize: 14, numberOfLines: 1 }}>
            {sessionTitle(props.session())}
          </Text>
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {timeFormat(props.session().updatedAt)}
          </Text>
        </View>
        {props.session().working ? (
          // 「工作中」用电脑侧权威的 working，不用本地推测；圆点本身没有文字，靠 accessibilityLabel 说清
          <Text class="text-primary" style={{ fontSize: 12 }} accessibilityLabel={copy.working}>
            ●
          </Text>
        ) : null}
        {props.session().pinned ? <Badge label={copy.pinned} /> : null}
      </View>
    </Card>
  )
}
