// 本机模式的左栏（桌面端侧栏的同形）：新建对话 + 搜索 + 按时间分组的会话表 + 底部状态与出口。
//
// 会话级动作（置顶 / 归档 / 重命名 / 删除）在**行的右键菜单**里，不在底部铺一排按钮：
// 动作属于那一行，铺在底部就得先选中再说，既多一步也占掉列表高度。
// 右键只能靠鼠标发现，所以底部另留一颗「会话操作」（同一份菜单、可上键盘、用例点得到）。
//
// 与客端的 `screens/sessions` 不是一份东西：那边是「连另一台电脑」的会话窗口（有链路、
// 有断开），这里是本机引擎直读的会话表。共用的是视觉口径（行高、字号、选中态）——所以
// 两处的行都写成「标题 + 时间 + 状态点」，不各造一套。
//
// 选中态读 `store.current()`：`List` 会回收单元格，行里只能读 signal，不能把 id 存进闭包。
//
// 分组与搜索的判据都在 `domain/session-group.ts`（纯函数，有用例）：这里只把它们拼成
// `List` 的行 —— 组标题也是一行（同一个 `List` 才有统一的回收与滚动）。

import { List, Text, View, signal } from 'nsh'
import type { InputRef } from 'nsh'
import { Dialog } from 'nsh/base'
import { timeFormat } from '../../copied/time'
import { copy } from '../../domain/copy'
import { filterSessions, groupSessions, type SessionBucket } from '../../domain/session-group'
import type { HostSession, HostStore } from '../../state/host'
import { Badge, Button, ContextMenu, EmptyState, TextField, type MenuAction } from '../../ui'
import { RADIUS, color } from '../../ui/tokens'

export interface HostSidebarProps {
  store: HostStore
  /** 当前会话 id（`null` = 停在欢迎态）。 */
  currentId: () => string | null
  onOpen: (session: HostSession) => void
  onNewSession: () => void
  onRename: (session: HostSession) => void
  /** 搜索框的 ref：主区要能用快捷键把焦点送进来（`mod+k`，见 `screens/host/index.tsx`）。 */
  searchInputRef?: (node: InputRef) => void
  /** 回配对 / 客端页。 */
  onOpenConnect: () => void
  onOpenDiagnostics: () => void
}

/** `List` 的一行：组标题或会话（同一个 List 才有统一的回收与滚动）。 */
type SidebarItem =
  | { key: string; kind: 'header'; bucket: SessionBucket; count: number }
  | { key: string; kind: 'session'; session: HostSession }

function bucketLabel(bucket: SessionBucket): string {
  if (bucket === 'pinned') return copy.hostGroupPinned
  if (bucket === 'today') return copy.hostGroupToday
  if (bucket === 'yesterday') return copy.hostGroupYesterday
  if (bucket === 'week') return copy.hostGroupWeek
  return copy.hostGroupEarlier
}

export function HostSidebar(props: HostSidebarProps) {
  const store = props.store
  /** 搜索词（只影响这一栏，不进 store：切到别的页面再回来保留与否不该由会话状态决定）。 */
  const query = signal('')
  /** 待删除的会话：非 `null` 就是确认框开着（菜单只负责叫它出来）。 */
  const deleting = signal<HostSession | null>(null)
  /** 底部那颗「会话操作」的菜单开合（受控：左键按钮不会自己开菜单，见 `ui/menu.tsx`）。 */
  const menuOpen = signal(false)
  /** 「显示已归档」：归档 = 收起来，默认不出现（与桌面端同口径）。 */
  const showArchived = signal(false)

  /** 底部那行状态：演示模式说人话，有配置就说「Provider · model」。 */
  const statusLine = (): string => {
    const info = store.info()
    if (!info) return ''
    if (info.demo) return copy.hostDemoShort
    return copy.hostModelLine(info.providerName || copy.hostTitle, info.model)
  }

  // 分组在绑定求值时算：`Date.now()` 不响应式 → 跨零点不会自动重排（与桌面端同一取舍，
  // 且任何会话活动都会重算）。组标题也作为行，空组不出现。
  const items = (): SidebarItem[] => {
    const filtered = filterSessions(store.sessions(), query(), { showArchived: showArchived() })
    const out: SidebarItem[] = []
    for (const group of groupSessions(filtered, Date.now())) {
      out.push({ key: `h-${group.bucket}`, kind: 'header', bucket: group.bucket, count: group.sessions.length })
      for (const session of group.sessions) {
        out.push({ key: session.id, kind: 'session', session })
      }
    }
    return out
  }

  const archivedCount = (): number => store.sessions().filter((session) => session.archived).length

  /**
   * 一条会话行的动作：与桌面端会话行右键菜单同一口径（置顶 / 归档 / 重命名 / 删除）。
   *
   * 写成**函数**而不是现成数组：菜单项在每次打开时重新造，行被回收成另一条会话后
   * 依然拿到当前那条的 `pinned` / `archived`。
   */
  const actionsFor = (session: HostSession): MenuAction[] => [
    {
      label: session.pinned ? copy.hostUnpin : copy.hostPin,
      onSelect: () => void store.setSessionFlags(session.id, { pinned: !session.pinned }),
    },
    {
      label: session.archived ? copy.hostUnarchive : copy.hostArchive,
      onSelect: () => void store.setSessionFlags(session.id, { archived: !session.archived }),
    },
    { label: copy.hostRename, onSelect: () => props.onRename(session) },
    // 删除不可逆：菜单只把确认框叫出来，真删在那层确认之后
    { label: copy.hostDelete, destructive: true, onSelect: () => deleting.set(session) },
  ]

  // 行里的两个取值器：`item()` 给的是「当前这一格现在是谁」——对同一个函数调两次
  // 不会保留 TypeScript 的类型收窄，所以收窄必须在函数体内完成（也才真的每次重读）。
  const headerLabel = (item: () => SidebarItem): string => {
    const row = item()
    return row.kind === 'header' ? bucketLabel(row.bucket) : ''
  }
  const headerCount = (item: () => SidebarItem): number => {
    const row = item()
    return row.kind === 'header' ? row.count : 0
  }
  const sessionOf = (item: () => SidebarItem): HostSession => {
    const row = item()
    return row.kind === 'session' ? row.session : EMPTY_SESSION
  }

  return (
    <View
      testID="host-sidebar"
      class="bg-card"
      // 宽度由外层 `ResizablePanel` 给（拖动在核心做）：这里只要求填满那一格
      style={{
        flex: 1,
        borderRightWidth: 1,
        borderColor: color('border'),
      }}
    >
      <View style={{ padding: 10, gap: 8 }}>
        <Button
          testID="host-new-session"
          label={copy.hostNewSession}
          variant="primary"
          stretch={true}
          onPress={props.onNewSession}
        />
        <TextField
          testID="host-session-search"
          value={query()}
          placeholder={copy.hostSearchPlaceholder}
          inputRef={props.searchInputRef}
          onChange={(value) => query.set(value)}
        />
      </View>

      {items().length === 0 ? (
        <View style={{ flex: 1, paddingHorizontal: 16, paddingTop: 8 }} testID="host-session-empty">
          <EmptyState
            title={query().trim() ? copy.hostSearchEmpty : copy.hostNoSessions}
            hint={query().trim() ? copy.hostSearchPlaceholder : undefined}
          />
        </View>
      ) : (
        <List
          class="flex-1"
          contentClass="px-2 pb-2"
          testID="host-session-list"
          each={items()}
          keyExtractor={(item) => item.key}
          children={(item) =>
            item().kind === 'header' ? (
              <View
                style={{
                  flexDirection: 'row',
                  alignItems: 'center',
                  paddingHorizontal: 10,
                  paddingTop: 10,
                  paddingBottom: 4,
                }}
              >
                <Text
                  class="text-muted-foreground"
                  style={{ flex: 1, fontSize: 11, fontWeight: 600, numberOfLines: 1 }}
                >
                  {headerLabel(item)}
                </Text>
                <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
                  {String(headerCount(item))}
                </Text>
              </View>
            ) : (
              <SessionRow
                session={() => sessionOf(item)}
                currentId={props.currentId}
                onOpen={props.onOpen}
                actions={() => actionsFor(sessionOf(item))}
              />
            )
          }
        />
      )}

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

        {/* 归档的会话默认收起来：有归档才有这个开关（不然就是一排永远用不上的控件） */}
        {archivedCount() > 0 || showArchived() ? (
          <Button
            testID="host-session-archived-toggle"
            label={
              showArchived() ? copy.hostHideArchived : copy.hostShowArchived(archivedCount())
            }
            size="sm"
            variant="ghost"
            onPress={() => showArchived.set(!showArchived())}
          />
        ) : null}

        {/*
         * 当前会话的动作：**一颗入口 + 同一份菜单**。
         *
         * 四条动作已经在行的右键菜单里（这里是同一份 `actionsFor`）：底部再铺四颗按钮
         * 就是同一个动作两套入口、还占掉列表的高度。但右键只能靠鼠标发现，且无头用例
         * 模拟不了右键 —— 所以留这一颗看得见、点得到、能上键盘的入口。
         */}
        {store.current() ? (
          <View style={{ flexDirection: 'row', gap: 6 }}>
            <ContextMenu
              testID="host-session-menu"
              open={menuOpen()}
              onOpenChange={(open) => menuOpen.set(open)}
              // 选了一项 / 点外面 / Esc：框架把它关了，信号得跟着放下来（否则下一下要点两次）
              onClose={() => menuOpen.set(false)}
              actions={() =>
                actionsFor(store.current()!).map((action) => ({
                  ...action,
                  onSelect: () => {
                    menuOpen.set(false)
                    action.onSelect()
                  },
                }))
              }trigger={
                <Button
                  testID="host-session-actions"
                  label={copy.hostSessionActions}
                  size="sm"
                  variant="ghost"
                  onPress={() => menuOpen.set(!menuOpen())}
                />
              }
            />
          </View>
        ) : null}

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

      {/*
       * 删除确认。写成侧栏根上一张独立的弹窗（不在 `List` 里）：行会被回收，
       * 确认框却要在会话被删掉之前一直开着。
       */}
      <Dialog
        testID="host-delete-dialog"
        open={deleting() !== null}
        onOpenChange={(event) => {
          if (!event.open) deleting.set(null)
        }}
        backdropClass="bg-black/40"
        // 弹层默认从左上角排（`Dialog` 自己不带外观）：撑满 + 双向居中由这里给
        style={{ height: '100%', alignItems: 'center', justifyContent: 'center' }}
      >
        <View
          class="bg-popover"
          style={{
            width: 340,
            padding: 16,
            gap: 10,
            borderRadius: RADIUS,
            borderWidth: 1,
            borderColor: color('border'),
          }}
        >
          <Text class="text-foreground" style={{ fontSize: 15, fontWeight: 600 }}>
            {copy.hostDeleteTitle}
          </Text>
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {copy.hostDeleteBody}
          </Text>
          <View style={{ flexDirection: 'row', justifyContent: 'flex-end', gap: 8 }}>
            <Button
              testID="host-delete-cancel"
              label={copy.cancel}
              size="sm"
              variant="ghost"
              onPress={() => deleting.set(null)}
            />
            <Button
              testID="host-delete-confirm"
              label={copy.hostDelete}
              size="sm"
              variant="danger"
              onPress={() => {
                const session = deleting()
                deleting.set(null)
                if (session) void store.deleteSession(session.id)
              }}
            />
          </View>
        </View>
      </Dialog>
    </View>
  )
}

/** 组标题行被回收成会话行（或反过来）时的占位：`SessionRow` 只在 `session` 行上画。 */
const EMPTY_SESSION: HostSession = { id: '', title: '', createdAt: 0, updatedAt: 0 }

/**
 * 一行会话。
 *
 * 入参是 `List` 给的**取值函数**：单元格会被回收成另一条会话，传值就只画第一次那条。
 */
function SessionRow(props: {
  session: () => HostSession
  currentId: () => string | null
  onOpen: (session: HostSession) => void
  /** 右键菜单的动作（延迟到打开时取：行会被回收成另一条会话）。 */
  actions: () => readonly MenuAction[]
}) {
  const selected = (): boolean => props.currentId() === props.session().id
  const session = (): HostSession => props.session()
  return (
    <ContextMenu
      actions={props.actions}
      trigger={
        <View
          class={selected() ? 'bg-accent' : 'bg-transparent'}
          onPress={() => props.onOpen(props.session())}
          style={{ paddingHorizontal: 10, paddingVertical: 8, gap: 2, borderRadius: RADIUS }}
          hoverStyle={{ backgroundColor: color('accent') }}
          activeStyle={{ opacity: 0.85 }}
        >
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
            {session().pinned ? (
              <View
                accessibilityLabel={copy.hostPin}
                style={{ width: 6, height: 6, borderRadius: 3, backgroundColor: color('primary') }}
              />
            ) : null}
            <Text class="text-foreground" style={{ flex: 1, fontSize: 13, numberOfLines: 1 }}>
              {session().title || copy.untitledSession}
            </Text>
            {session().archived ? <Badge label={copy.hostArchivedBadge} /> : null}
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
      }
    />
  )
}
