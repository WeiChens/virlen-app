// 会话页（M4，M7 换成控件层）：消息窗口 → `List`，正文一律 `TextView`（Markdown），工具调用成卡可展开。
//
// 三条与滚动有关的纪律（都在下面用 plain 变量 / signal 显式记着，别改成"顺手滚动"）：
// 1. **跟随尾部只在用户本来就在底部时生效** —— 否则上翻历史看一半会被新消息拽到底（§11.82）；
// 2. **回补是前置**，回补后用 `measureScrollPosition` + `scrollToIndex` 把阅读位置钉回原处 ——
//    只置 `hasMore` 不恢复位置，表现就是"加载更早的消息，屏幕跳到一条不相干的旧消息"；
// 3. 展开态放在**行 key 的集合**里（行内不留状态）：`List` 的单元格会被回收给另一条数据，
//    行内 state 会跟着单元格跑到别的行上去。

import { List, Text, View, effect, signal, untracked } from 'nsh'
import type { ListRef, ScrollEvent } from 'nsh'
import { TextView } from 'nsh/base'
import type { MessageDTO, RuntimeDTO, SessionSummaryDTO } from '../../shared/remote/index'
import { timeFormat } from '../../copied/time'
import { copy } from '../../domain/copy'
import { hasAnsi } from '../../domain/ansi'
import { fenced } from '../../domain/markdown'
import {
  systemLabel,
  tailSignature,
  toolGroupView,
  toolView,
  type ChatRow,
} from '../../domain/message-rows'
import { sessionTitle } from '../../domain/session-view'
import type { ChatStore } from '../../state/chat'
import type { InteractionsStore } from '../../state/interactions'
import { AnsiText } from '../../ui/ansi-text'
import { AppBar, Banner, Button, Card, Icon, Screen } from '../../ui'
import { color } from '../../ui/tokens'
import { InteractionCards } from '../interactions'
import { Composer } from './composer'
import { RuntimeBanners } from './runtime-banner'
import { StreamingTail } from './streaming-tail'

/** 距底多少点以内算「还在底部」（跟随时用；太小会因一两像素的抖动丢跟随）。 */
const FOLLOW_SLOP = 48

export interface ChatScreenProps {
  store: ChatStore
  /** 待应答交互（全局注册表，按本会话 + 全局过滤后渲染）。 */
  interactions: InteractionsStore
  session: SessionSummaryDTO
  /** 链路是否可用（断链时只挡发送、不清草稿）。 */
  online: () => boolean
  onBack: () => void
}

export function ChatScreen(props: ChatScreenProps) {
  const { store } = props
  const expandedKeys = signal<ReadonlySet<string>>(new Set<string>())
  const follow = signal(true)

  // `List` 的 ref 只给滚动命令用，不参与渲染 → 用普通变量（放 signal 会白触发一轮）
  let list: ListRef | null = null
  let lastSession: string | null = null
  let lastTail = ''

  /**
   * 供渲染用的运行态：**没收到过事件**时用会话列表自带的 `working` 打底。
   *
   * 为何要这一层：`runtime` 的初值只是 `{ working:false }` 的形状，它不携带任何信息；
   * 直接信它，表现就是「电脑上明明在跑，进会话页却显示可以发送」（列表与它不同源）。
   */
  const runtimeOf = (): RuntimeDTO => {
    const runtime = store.runtime()
    return store.runtimeKnown() ? runtime : { ...runtime, working: props.session.working === true }
  }

  const isExpanded = (key: string): boolean => expandedKeys().has(key)
  const toggle = (key: string): void => {
    const next = new Set(expandedKeys())
    if (next.has(key)) next.delete(key)
    else next.add(key)
    expandedKeys.set(next)
  }

  // ① 换会话 / 首次拿到窗口：直接落到底（新会话从最新一条开始看）
  effect(() => {
    const sessionId = store.sessionId()
    const rows = store.rows()
    if (!sessionId || rows.length === 0) return
    if (sessionId === lastSession) return
    lastSession = sessionId
    follow.set(true)
    untracked(() => list?.scrollToEnd({ animated: false }))
  })

  // ② 尾部有新内容（新消息 / 流式长出来 / 末尾工具组变大）：只在跟随时落底
  effect(() => {
    const signature = `${tailSignature(store.rows())}\u0001${store.streaming()?.text.length ?? 0}`
    if (signature === lastTail) return
    lastTail = signature
    if (!follow()) return
    untracked(() => list?.scrollToEnd({ animated: false }))
  })

  const onScroll = (event: ScrollEvent): void => {
    const distance = event.contentSize.height - (event.offset.y + event.size.height)
    follow.set(distance <= FOLLOW_SLOP)
  }

  /**
   * 回补更早一页并**保持阅读位置**。
   *
   * 锚点用行 key（不是数组下标）：前置之后同一行往下移，`findIndex` 拿它的新下标再
   * `scrollToIndex(viewOffset: -offset)` 就把视口放回原处。拿不到 key（那一行被并进了
   * 更大的工具组）时退化为「原地加新增行数」—— 近似，但比跳到别处好。
   */
  const loadOlder = async (): Promise<void> => {
    if (store.loadingOlder() || !store.hasMore()) return
    const before = (await list?.measureScrollPosition()) ?? null
    const beforeRows = store.rows()
    const anchorKey = before ? beforeRows[before.index]?.key : undefined
    await store.loadOlder()
    if (!before) return
    const after = store.rows()
    let index = anchorKey ? after.findIndex((row) => row.key === anchorKey) : -1
    if (index < 0) index = before.index + (after.length - beforeRows.length)
    follow.set(false)
    untracked(() => list?.scrollToIndex({ index, viewOffset: -before.offset, animated: false }))
  }

  return (
    <Screen testID="screen-chat">
      <AppBar
        title={sessionTitle(props.session)}
        subtitle={`${timeFormat(props.session.updatedAt)}${store.loadingDetails() ? ` · ${copy.toolDeferred}` : ''}`}
        leading={<Button label={copy.back} icon="back" size="sm" variant="ghost" onPress={props.onBack} />}
      />

      {/* 待应答交互：本会话的 + 全局的。放在消息之上，因为 AI 就卡在它上面等着 */}
      <InteractionCards
        store={props.interactions}
        entries={() => props.interactions.visibleFor(props.session.id)}
        notice={() => props.interactions.notice()}
      />

      {store.error() ? (
        <Banner
          variant="error"
          text={store.error()!}
          action={{ label: copy.retry, onPress: () => void store.refresh() }}
          testID="chat-error"
        />
      ) : null}

      <RuntimeBanners runtime={runtimeOf} />

      {store.messages().length === 0 && store.pendingVisible().length === 0 && !store.streaming() ? (
        <Text class="text-muted-foreground" style={{ flex: 1, padding: 20, fontSize: 14 }}>
          {store.loading() ? copy.loadingMessages : copy.noMessages}
        </Text>
      ) : (
        <List
          class="flex-1"
          ref={(node) => {
            list = node
          }}
          each={store.rows()}
          keyExtractor={(row) => row.key}
          initialScrollAtEnd={true}
          onScroll={onScroll}
          onLoadMoreAtStart={() => void loadOlder()}
          loadMoreAtStartThreshold={1}
          // 桌面端没有「上拉」这个动作，给一个可点的入口（同时也是回补进度的提示位）
          header={() =>
            store.hasMore() ? (
              <View style={{ paddingHorizontal: 16, paddingVertical: 8 }} onPress={() => void loadOlder()}>
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  {store.loadingOlder() ? copy.loadingOlder : copy.loadOlder}
                </Text>
              </View>
            ) : (
              <View />
            )
          }
          footer={() => <StreamingTail store={store} runtime={runtimeOf} />}
          children={(row) => <Row row={row} isExpanded={isExpanded} onToggle={toggle} />}
        />
      )}

      <Composer store={store} runtime={runtimeOf} online={props.online} />
    </Screen>
  )
}

/**
 * 一行。
 *
 * `row` 是 `List` 给的**取值函数**：单元格会被回收给另一条数据，取值必须发生在绑定里
 * （传值就只画了第一次那条，滚动时看到「行没换、内容串了」就是这个原因）。
 */
function Row(props: {
  row: () => ChatRow
  isExpanded: (key: string) => boolean
  onToggle: (key: string) => void
}) {
  const message = (): MessageDTO | null => {
    const row = props.row()
    return row.kind === 'message' ? row.message : null
  }
  const group = (): readonly MessageDTO[] => {
    const row = props.row()
    return row.kind === 'tools' ? row.messages : []
  }
  const key = (): string => props.row().key
  /**
   * 单条工具调用也是一行 `kind:'message'`（只有 ≥2 条才成组）。
   *
   * ⚠️ 这里必须按 **role** 再分一次：走 `MessageCard` 会把工具输出正文直接摆出来 ——
   * 那正是「折叠态绝不放正文」要防的事，而它不会报任何错。
   */
  const isToolMessage = (): boolean => message()?.role === 'tool'

  return (
    <View style={{ paddingHorizontal: 16, paddingVertical: 6, gap: 4 }}>
      {isToolMessage() ? (
        <ToolCard
          message={() => message()!}
          expanded={() => props.isExpanded(key())}
          onToggle={() => props.onToggle(key())}
        />
      ) : null}
      {!isToolMessage() && message() ? <MessageCard message={() => message()!} /> : null}
      {group().length > 0 ? (
        <ToolGroup
          messages={group}
          expanded={() => props.isExpanded(key())}
          onToggle={() => props.onToggle(key())}
          isExpanded={props.isExpanded}
          onToggleMessage={props.onToggle}
        />
      ) : null}
    </View>
  )
}

/** 用户 / 助手 / 系统消息。正文一律 `TextView`（Markdown），流式与定稿同一套渲染。 */
function MessageCard(props: { message: () => MessageDTO }) {
  const role = (): MessageDTO['role'] => props.message().role
  const text = (): string => props.message().text
  const roleLabel = (): string => {
    const current = role()
    if (current === 'user') return copy.roleUser
    if (current === 'system') return systemLabel(props.message()).tag
    return copy.roleAssistant
  }
  /** 一期只按文本显示的结构化字段（引用条 / 文件条是二期，但「有引用」不能装作没看见）。 */
  const extra = (): string => {
    const message = props.message()
    const parts: string[] = []
    const quotes = message.quotes?.length ?? 0
    const files = message.files?.length ?? 0
    if (quotes > 0) parts.push(copy.quoteCount(quotes))
    if (files > 0) parts.push(copy.fileCount(files))
    return parts.join(' · ')
  }

  return (
    <Card variant={role() === 'user' ? 'bubble' : 'flat'}>
      <View style={{ gap: 4 }}>
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {roleLabel()}
        </Text>
        {text().trim() ? <TextView markdown={text()} selectable={true} /> : null}
        {extra() ? (
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {extra()}
          </Text>
        ) : null}
      </View>
    </Card>
  )
}

/** 单条工具调用：折叠态只有「名字 + 入参摘要 + 规模」，点开才渲染入参详情与输出。 */
function ToolCard(props: {
  message: () => MessageDTO
  expanded: () => boolean
  onToggle: () => void
}) {
  const view = () => toolView(props.message())
  return (
    <Card variant="tool" onPress={props.onToggle}>
      <View style={{ gap: 4 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <Icon
            name={view().status === 'ok' ? 'check' : 'close'}
            size={14}
            color={view().status === 'ok' ? color('success') : color('destructive')}
          />
          <Text class="text-foreground" style={{ fontSize: 14 }}>
            {view().name ?? copy.toolFallbackName}
          </Text>
          {view().size ? (
            <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
              {view().size}
            </Text>
          ) : null}
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {props.expanded() ? copy.collapse : copy.expand}
          </Text>
        </View>
        {view().args ? (
          <Text class="text-muted-foreground" style={{ fontSize: 12, numberOfLines: 1 }}>
            {view().args}
          </Text>
        ) : null}
        {props.expanded() ? <ToolDetail message={props.message} /> : null}
      </View>
    </Card>
  )
}

/**
 * 展开区。
 *
 * 两种「没东西」必须分开说：`deferred` 是「马上补」（两阶段第一阶段），
 * `omitted` 是「按链路档位不下发」（要重开会话才拿回），都没有才是「这次调用没有输出」。
 */
function ToolDetail(props: { message: () => MessageDTO }) {
  const view = () => toolView(props.message())
  return (
    <View style={{ gap: 8 }}>
      {view().deferred ? (
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {copy.toolDeferred}
        </Text>
      ) : null}
      {view().argsFull ? (
        <View style={{ gap: 4 }}>
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {copy.toolArgsTitle}
          </Text>
          <TextView markdown={fenced(view().argsFull!)} selectable={true} codeBlockLanguageLabel={false} />
        </View>
      ) : null}
      {view().omitted ? (
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {copy.toolOmittedDetail}
        </Text>
      ) : null}
      {!view().omitted && props.message().text.trim() ? (
        <View style={{ gap: 4 }}>
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {`${copy.toolOutputTitle}${view().meta ? ` · ${view().meta}` : ''}`}
          </Text>
          {hasAnsi(props.message().text) ? (
            // 命令输出带色（B9）：两屏（本机 / 客端）同一套渲染，外壳与代码块共用
            <AnsiText testID={`chat-ansi-${props.message().id}`} text={props.message().text} />
          ) : (
            <TextView markdown={fenced(props.message().text)} selectable={true} codeBlockLanguageLabel={false} />
          )}
        </View>
      ) : null}
      {!view().omitted && !props.message().text.trim() && !view().deferred ? (
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {copy.toolNoOutput}
        </Text>
      ) : null}
    </View>
  )
}

/** 连续工具调用：折叠成一行，展开后每条一张卡（各自的展开态独立）。 */
function ToolGroup(props: {
  messages: () => readonly MessageDTO[]
  expanded: () => boolean
  onToggle: () => void
  isExpanded: (key: string) => boolean
  onToggleMessage: (key: string) => void
}) {
  const view = () => toolGroupView(props.messages())
  return (
    <Card variant="flat">
      <View style={{ gap: 4 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }} onPress={props.onToggle}>
          <Text class="text-foreground" style={{ fontSize: 14 }}>
            {view().label}
          </Text>
          {view().size ? (
            <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
              {view().size}
            </Text>
          ) : null}
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {props.expanded() ? copy.collapse : copy.expand}
          </Text>
        </View>
        {props.expanded()
          ? props.messages().map((message) => (
              <ToolCard
                message={() => message}
                expanded={() => props.isExpanded(message.id)}
                onToggle={() => props.onToggleMessage(message.id)}
              />
            ))
          : null}
      </View>
    </Card>
  )
}
