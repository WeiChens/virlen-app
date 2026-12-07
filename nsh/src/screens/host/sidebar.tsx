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
//
// B3（08 篇）对齐的口径全在下面这几个数上：头区 `padding: 12` + 底边 1px；搜索框 26 高胶囊；
// 分组头固定 32 高、图标/箭头同格、计数是胶囊；会话行是**两行**（12pt 标题 + 10pt 时间）、
// 内距 `4 8` + 行距 3；状态标记同一时刻只放一枚（等回答优先于在忙）。

import { List, Text, View, createAnimatedValue, effect, reduceMotion, signal } from 'nsh'
import type { InputRef } from 'nsh'
import { Dialog } from 'nsh/base'
import { timeFormat } from '../../copied/time'
import { copy } from '../../domain/copy'
import { bucketOf, filterSessions, groupSessions, type SessionBucket } from '../../domain/session-group'
import { HostFileTree } from './file-tree'
import type { HostSession, HostStore } from '../../state/host'
import { Badge, Button, ContextMenu, EmptyState, Icon, TextField, type MenuAction } from '../../ui'
import {
  DOT_PULSE_MS,
  DOT_PULSE_OPACITY,
  RIPPLE_MS,
  RIPPLE_OPACITY,
  RIPPLE_SCALE,
} from '../../ui/motion'
import { RADIUS_MD, RADIUS_SM, color, font, rgbaOf } from '../../ui/tokens'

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
  | { key: string; kind: 'header'; bucket: SessionBucket; count: number; expanded: boolean }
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
  /**
   * 折叠起来的分组（桌面端分组头可折叠）。
   *
   * 折叠是**这一栏的视图状态**，不进 store：换页面再回来该记得，但它不是会话数据。
   * 桌面端的收起/展开用 `grid-template-rows: 1fr → 0fr` 做高度过渡；本端没有那条路
   * （`Collapsible` 会把整组塞进一个高度盒子里，`List` 的虚拟化就没了），所以直接换行数据。
   */
  const collapsed = signal<ReadonlySet<SessionBucket>>(new Set<SessionBucket>())

  /** 底部那行状态：演示模式说人话，有配置就说「Provider · model」。 */
  const statusLine = (): string => {
    const info = store.info()
    if (!info) return ''
    if (info.demo) return copy.hostDemoShort
    return copy.hostModelLine(info.providerName || copy.hostTitle, info.model)
  }

  const toggleGroup = (bucket: SessionBucket): void => {
    const next = new Set(collapsed())
    if (next.has(bucket)) next.delete(bucket)
    else next.add(bucket)
    collapsed.set(next)
  }

  // 分组在绑定求值时算：`Date.now()` 不响应式 → 跨零点不会自动重排（与桌面端同一取舍，
  // 且任何会话活动都会重算）。组标题也作为行，空组不出现；折叠的组只留标题。
  const items = (): SidebarItem[] => {
    const filtered = filterSessions(store.sessions(), query(), { showArchived: showArchived() })
    const out: SidebarItem[] = []
    for (const group of groupSessions(filtered, Date.now())) {
      const expanded = !collapsed().has(group.bucket)
      out.push({
        key: `h-${group.bucket}`,
        kind: 'header',
        bucket: group.bucket,
        count: group.sessions.length,
        expanded,
      })
      if (!expanded) continue
      for (const session of group.sessions) {
        out.push({ key: session.id, kind: 'session', session })
      }
    }
    return out
  }

  const archivedCount = (): number => store.sessions().filter((session) => session.archived).length

  /**
   * 这一条会话是不是**在等用户回答**（有待应答的审批 / 提问）。
   *
   * 桌面的「等你回答」琥珀点就是这个语义：引擎卡在那张卡上等，用户看侧栏就该知道
   * 是哪一条在等 —— 否则十几条会话里根本找不到是哪一条卡住了。
   */
  const waitingFor = (sessionId: string): boolean =>
    store.interactions().some((item) => item.sessionId === sessionId)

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

  // 行里的取值器：`item()` 给的是「当前这一格现在是谁」——对同一个函数调两次
  // 不会保留 TypeScript 的类型收窄，所以收窄必须在函数体内完成（也才真的每次重读）。
  const rowOf = (item: () => SidebarItem): SidebarItem => item()
  const sessionOf = (item: () => SidebarItem): HostSession => {
    const row = item()
    return row.kind === 'session' ? row.session : EMPTY_SESSION
  }

  return (
    <View
      testID="host-sidebar"
      // 侧栏底是 `sidebar` 角色（亮 #f9fafb / 暗 #242432，桌面端 `--sidebar-bg`）
      class="bg-sidebar"
      // 宽度由外层 `ResizablePanel` 给（拖动在核心做）：这里只要求填满那一格
      style={{
        flex: 1,
        borderRightWidth: 1,
        borderColor: color('border'),
      }}
    >
      {/* 头区：桌面端 `.sidebar-header` 就是 `padding: 12` + 一条底边 */}
      <View style={{ padding: 12, borderBottomWidth: 1, borderColor: color('border') }}>
        <Button
          testID="host-new-session"
          label={copy.hostNewSession}
          icon="add"
          variant="primary"
          size="md"
          radius={10}
          elevated={true}
          stretch={true}
          onPress={props.onNewSession}
        />
      </View>

      {/* 搜索框：26 高胶囊 + 前置放大镜（桌面端 `.sidebar-search`，外面留 10 的边） */}
      <View style={{ paddingHorizontal: 10, paddingTop: 8, paddingBottom: 8 }}>
        <TextField
          testID="host-session-search"
          variant="compact"
          value={query()}
          placeholder={copy.hostSearchPlaceholder}
          leading={<Icon name="search" size={13} color={color('muted-foreground')} />}
          inputRef={props.searchInputRef}
          stretch={true}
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
          /* 桌面端 `.session-list` 的内距是 `8px 4px`：左右 4 而不是 8 ——
             会话行自己还带 8（组内 20），差这一档会让整栏看起来「更缩进」 */
          contentClass="px-1 py-2"
          testID="host-session-list"
          each={items()}
          keyExtractor={(item) => item.key}
          children={(item) =>
            rowOf(item).kind === 'header' ? (
              <GroupHeader
                item={() => rowOf(item)}
                hasActive={() => {
                  const row = rowOf(item)
                  if (row.kind !== 'header' || !props.currentId()) return false
                  const current = store.sessions().find((session) => session.id === props.currentId())
                  return !!current && !current.archived && bucketOf(current.updatedAt, Date.now()) === row.bucket
                }}
                onToggle={() => {
                  const row = rowOf(item)
                  if (row.kind === 'header') toggleGroup(row.bucket)
                }}
              />
            ) : (
              <SessionRow
                session={() => sessionOf(item)}
                currentId={props.currentId}
                waiting={() => waitingFor(sessionOf(item).id)}
                onOpen={props.onOpen}
                actions={() => actionsFor(sessionOf(item))}
              />
            )
          }
        />
      )}

      {/* 工作目录文件树（19 D1 的「将来」）：只读 + 懒加载，展开态在 store 里。
          「没有会话就不画」由这里判：组件里提前 `return null` 的话，它一旦先渲染成空，
          后面换出会话时不会再被重跑（无头用例冲过一次）。 */}
      {props.currentId() ? <HostFileTree store={store} sessionId={props.currentId} /> : null}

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
          style={{ fontSize: font('xs'), numberOfLines: 1 }}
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
            borderRadius: RADIUS_MD,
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
 * 分组头（桌面端 `.session-group-header`）：固定 32 高、内距 `3 6`、圆角 6。
 *
 * 箭头与计数是它的两个硬口径：
 * - 箭头**恒在**（展开朝下、折叠朝右，`transform` 转 90° + 200ms 过渡）。桌面端是
 *   「图标与箭头同格叠两层、悬停换箭头」——那需要逐行 hover 信号，而 `List` 会回收单元格
 *   （行里不许建 signal），所以这里只留箭头：它同时是「可折叠」的提示。
 * - 计数是胶囊（11pt / 底 `accent` / 圆角 10 / 内距 `1 7` / 最小宽 20）。
 *
 * 组内有当前会话时，左侧有 3×14 的主色竖条（桌面端 `::before`），底是 `accent-strong`。
 */
function GroupHeader(props: {
  item: () => SidebarItem
  hasActive: () => boolean
  onToggle: () => void
}) {
  const expanded = (): boolean => {
    const row = props.item()
    return row.kind === 'header' ? row.expanded : true
  }
  const count = (): number => {
    const row = props.item()
    return row.kind === 'header' ? row.count : 0
  }
  const label = (): string => {
    const row = props.item()
    return row.kind === 'header' ? bucketLabel(row.bucket) : ''
  }
  const bucket = (): string => {
    const row = props.item()
    return row.kind === 'header' ? row.bucket : 'none'
  }
  return (
    <View
      testID={`host-group-${bucket()}`}
      onPress={props.onToggle}
      class={props.hasActive() ? 'bg-accent-strong' : 'bg-transparent'}
      hoverStyle={{ backgroundColor: color('accent') }}
      style={{
        flexDirection: 'row',
        alignItems: 'center',
        gap: 6,
        height: 32,
        paddingHorizontal: 6,
        borderRadius: RADIUS_SM,
        // 竖条要按这一行定位（`position: absolute` 的包含块）
        position: 'relative',
        marginBottom: 2,
      }}
    >
      {props.hasActive() ? (
        <View
          style={{
            position: 'absolute',
            left: 0,
            top: 9,
            width: 3,
            height: 14,
            borderTopRightRadius: 2,
            borderBottomRightRadius: 2,
            backgroundColor: color('primary'),
          }}
        />
      ) : null}
      {/* 同格 14×14：箭头的旋转是一条 200ms 过渡，不做「换元素」（换元素会硬闪） */}
      <View
        style={{
          width: 14,
          height: 14,
          alignItems: 'center',
          justifyContent: 'center',
          transform: `rotate(${expanded() ? 0 : -90}deg)`,
          transitionProperty: 'transform',
          transitionDuration: 200,
        }}
      >
        <Icon name="chevron-down" size={14} color={color('muted-foreground')} />
      </View>
      <Text
        class="text-foreground"
        style={{ flex: 1, fontSize: font('sm'), fontWeight: 600, numberOfLines: 1 }}
      >
        {label()}
      </Text>
      <View
        style={{
          minWidth: 20,
          alignItems: 'center',
          paddingHorizontal: 7,
          paddingVertical: 1,
          borderRadius: 10,
          backgroundColor: color('accent'),
        }}
      >
        <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
          {String(count())}
        </Text>
      </View>
    </View>
  )
}

/**
 * 一行会话：**两行式**（桌面端 `.session-item` / `.session-info`）。
 *
 * 第一行是图标 18 + 标题 12（单行省略）+ 状态标记；第二行是时间 10（次要色，`margin-top: 2`）。
 * 行内距 `4 8`、圆角 8、行距 3 —— 这才是侧栏看起来「密但清楚」的原因。
 *
 * ⚠️ 标题那层必须有 `minWidth: 0` 且标题自己收缩：长标题会把置顶 / 状态标记顶出可视区
 * （桌面端为此专门写了三行注释）。
 *
 * 入参是 `List` 给的**取值函数**：单元格会被回收成另一条会话，传值就只画第一次那条。
 */
function SessionRow(props: {
  session: () => HostSession
  currentId: () => string | null
  waiting: () => boolean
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
          class={selected() ? 'bg-accent-strong' : 'bg-transparent'}
          onPress={() => props.onOpen(props.session())}
          style={{
            flexDirection: 'row',
            alignItems: 'center',
            gap: 8,
            // 组内缩进：桌面端 `.session-group .session-item { padding-left: 20px }`
            // （行内距由 `4px 8px` 覆盖左值）—— 少这一档，行图标就与分组头的箭头挤在同一列
            paddingLeft: 20,
            paddingRight: 8,
            paddingVertical: 4,
            borderRadius: RADIUS_MD,
            marginBottom: 3,
          }}
          hoverStyle={{ backgroundColor: color('accent') }}
          activeStyle={{ opacity: 0.85 }}
        >
          <Icon name="chat" size={18} color={color('muted-foreground')} />
          <View style={{ flex: 1, minWidth: 0 }}>
            <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6, minWidth: 0 }}>
              <Text
                class={selected() ? 'text-primary' : 'text-foreground'}
                style={{ flexShrink: 1, fontSize: font('sm'), numberOfLines: 1 }}
              >
                {session().title || copy.untitledSession}
              </Text>
              {/* 置顶：标题行右侧一枚 12pt 主色钉（桌面端 `PinSvg`；旧版这里是 6pt 圆点） */}
              {session().pinned ? <Icon name="pin" size={12} color={color('primary')} /> : null}
              {session().archived ? <Badge label={copy.hostArchivedBadge} /> : null}
              {/* 状态槽固定 14 宽：出现 / 消失不推挤标题 */}
              <SessionFlag working={() => session().working === true} waiting={props.waiting} />
            </View>
            <Text
              class="text-muted-foreground"
              style={{ fontSize: font('2xs'), marginTop: 2, numberOfLines: 1 }}
            >
              {timeFormat(session().updatedAt)}
              {session().workspace ? ` · ${session().workspace}` : ''}
            </Text>
          </View>
        </View>
      }
    />
  )
}

/**
 * 状态标记（桌面端 `.session-status`）：同一时刻**只放一枚** —— 等回答优先于在忙。
 *
 * 「在忙」是两个叠在一起的循环动效（桌面端 `dotPulse` + `ringRipple`）：里圈 6pt 圆点
 * 呼吸（透明度 1 → 0.6 → 1），外圈 14pt 的环扩散并淡出，都是 1500ms 无限。
 *
 * 为什么动效挂在**恒挂载**的组件上、由 `working()` 驱动开关，而不是「在忙才挂」：
 * `List` 会回收单元格，挂载 / 卸载不跟着数据走；恒挂着才能保证切走时动画真的停掉
 * （开着「减少动效」时不动，但静态圆点仍然看得见）。
 */
function SessionFlag(props: { working: () => boolean; waiting: () => boolean }) {
  const breathe = createAnimatedValue(1)
  const ringScale = createAnimatedValue(0.8)
  const ringOpacity = createAnimatedValue(0.6)
  let running = false
  effect(() => {
    if (!props.working()) {
      running = false
      breathe.set(1)
      ringScale.set(0.8)
      ringOpacity.set(0.6)
      return
    }
    if (running || reduceMotion()) return
    running = true
    void breathe.keyframes(DOT_PULSE_OPACITY, {
      duration: DOT_PULSE_MS,
      iterations: 'infinite',
      easing: 'easeInOut',
    })
    void ringScale.keyframes(RIPPLE_SCALE, {
      duration: RIPPLE_MS,
      iterations: 'infinite',
      easing: 'easeOut',
    })
    void ringOpacity.keyframes(RIPPLE_OPACITY, {
      duration: RIPPLE_MS,
      iterations: 'infinite',
      easing: 'easeOut',
    })
  })
  return (
    <View
      style={{ width: 14, height: 14, alignItems: 'center', justifyContent: 'center' }}
      /* 只在真有标记时给屏幕阅读器一个名字（空槽位不该被念成「工作中」） */
      accessibilityLabel={
        props.waiting() ? copy.hostWaitingAnswer : props.working() ? copy.working : undefined
      }
    >
      {/* 等回答：7pt 琥珀点（桌面端 `#f59e0b` + 一圈微光） */}
      {props.waiting() ? (
        <View
          style={{
            width: 7,
            height: 7,
            borderRadius: 3.5,
            backgroundColor: color('warning'),
            boxShadow: `0 0 4px ${rgbaOf('warning', 0.55)}`,
          }}
        />
      ) : null}
      {!props.waiting() && props.working() ? (
        <View style={{ width: 14, height: 14, alignItems: 'center', justifyContent: 'center' }}>
          {/* 涟漪环：绝对定位在 14×14 的中心，扩散时不被布局挤动 */}
          <View
            style={{
              position: 'absolute',
              width: 14,
              height: 14,
              borderRadius: 7,
              borderWidth: 1,
              borderColor: color('primary'),
              transform: [{ scale: ringScale }],
              opacity: ringOpacity,
            }}
          />
          <View
            style={{
              width: 6,
              height: 6,
              borderRadius: 3,
              backgroundColor: color('primary'),
              opacity: breathe,
            }}
          />
        </View>
      ) : null}
    </View>
  )
}
