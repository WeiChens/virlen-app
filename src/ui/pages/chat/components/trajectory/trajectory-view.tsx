/**
 * 轨迹视图（容器）：工具栏 + 概览条 + 记录表 + 检查器。
 *
 * 只读地看待一段会话：**不改任何消息、不写库**，与聊天视图共享同一份 `messages`
 * （因此流式回答在轨迹里也会实时长出来）。
 *
 * 状态都是「视图自己的」：折叠了哪些轮、是否藏工具行、概览模式、选区、选中记录、抽屉宽度。
 * 切会话时全部重置 —— 这些状态语义上都属于「正在看的这段会话」。
 */
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { Message } from '@/types'
import {
  buildTimeline,
  buildTrajectory,
  flattenTrajectory,
  hasTimelineTime,
  searchRecords,
  summarizeTrajectory,
  timelineFocusIndexes,
  type TrajectoryRecord,
  type TrajectoryTimelineMode,
} from '@/domain/trajectory'
import { t } from '@/ui/i18n'
import { TrajectoryInspector } from './trajectory-inspector'
import { groupTitle } from './labels'
import { TrajectoryStats } from './trajectory-stats'
import { TrajectoryTable } from './trajectory-table'
import { TrajectoryTimeline } from './trajectory-timeline'
import { TrajectoryToolbar } from './trajectory-toolbar'
import { useSessionUsage } from './use-session-usage'
import './style.scss'

export interface TrajectoryViewProps {
  /** 当前会话 id（切会话时重置视图状态） */
  sessionId: string
  /** 会话系统提示词（顶部那条 `系统` 行） */
  systemPrompt?: string | null
  /** 会话工具白名单（`undefined` = 全部）；检查器「工具」页据此过滤目录 */
  allowedTools?: readonly string[]
  /** 已加载的消息（会话顺序，与聊天视图同一份） */
  messages: Message[]
  /** 是否还有更早的历史可回补 */
  hasMoreOlder: boolean
  /** 回补一页更早的历史 */
  onLoadOlder: () => Promise<void> | void
  /** 跳回聊天并定位到某条消息 */
  onJumpToMessage: (messageId: string) => void
  /** 退出轨迹视图 */
  onClose: () => void
}

/** 检查器宽度范围（与 CSS 的 min/max 对齐） */
const INSPECTOR_MIN_WIDTH = 320
const INSPECTOR_MAX_WIDTH = 720
const INSPECTOR_DEFAULT_WIDTH = 400
const INSPECTOR_STORAGE_KEY = 'virlen.trajectory.inspectorWidth'

/**
 * 流式期间轨迹模型的最小重建间隔。
 *
 * `messages` 在流式期间每帧换新引用（`chat-messages` 的 rAF 合批只把它压到帧率），
 * 而 `buildTrajectory` + `buildTimeline` + `summarizeTrajectory` + `searchRecords` 是四次
 * **O(全量消息)** 的构建 —— 直接接 `messages` 就是「每帧重建整份轨迹」。轨迹是只读的旁路视图，
 * 200ms 一次的刷新肉眼没有差别。
 */
const TRAJECTORY_STREAM_THROTTLE_MS = 200

/**
 * 流式期间的「入参节流」：非流式直通（零额外渲染），流式时最多每 `intervalMs` 才换一次引用。
 *
 * 口径：只认**尾部那条在流式**（引擎总是往尾部追加）。非流式、或流刚定稿时都直接返回入参，
 * 所以切会话 / 定稿那一帧是即时的，单测（全部为非流式消息）行为与改动前完全一致。
 */
function useStreamThrottledMessages(
  messages: Message[],
  intervalMs: number = TRAJECTORY_STREAM_THROTTLE_MS,
): Message[] {
  const streaming =
    messages.length > 0 && messages[messages.length - 1]?.streaming === true
  /** 最新一份入参：定时器回调里读它（闭包里的 messages 是排期那一刻的） */
  const latestRef = useRef(messages)
  latestRef.current = messages
  /** 流式期间给下游看的快照 */
  const [snapshot, setSnapshot] = useState(messages)

  useEffect(() => {
    if (!streaming) {
      // 非流式：对齐一次快照（下次进入流式时不会先拿到旧内容）。不是高频路径。
      setSnapshot(latestRef.current)
      return
    }
    // 进入流式的第一帧先对齐（前沿），之后按**固定节拍**推进：
    // ⚠️ 定时器绝不能跟着 `messages` 重建（那就是 debounce：帧比 200ms 密时永远不触发）。
    setSnapshot(latestRef.current)
    // 同一引用重复 set 会被 React 直接丢弃，所以固定节拍不带来额外渲染
    const timer = setInterval(
      () => setSnapshot(latestRef.current),
      intervalMs,
    )
    return () => clearInterval(timer)
    // messages 不进依赖：它每帧都变，进依赖就等于每帧重建定时器（见上）。
    // 最新值一律经 latestRef 读取。
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [streaming, intervalMs])

  return streaming ? snapshot : messages
}

function storedInspectorWidth(): number {
  try {
    const raw = localStorage.getItem(INSPECTOR_STORAGE_KEY)
    const value = raw === null ? NaN : Number(raw)
    if (Number.isFinite(value)) {
      return Math.min(INSPECTOR_MAX_WIDTH, Math.max(INSPECTOR_MIN_WIDTH, value))
    }
  } catch {
    // 隐私模式 / 无 localStorage：用默认值
  }
  return INSPECTOR_DEFAULT_WIDTH
}

/** 在轨迹里定位一条记录（时间轴 / 搜索跳转要拿它所属的轮与分组） */
function locateByIndex(
  turns: ReturnType<typeof buildTrajectory>,
  index: number,
): { turnKey: string; groupLabel: string; record: TrajectoryRecord } | null {
  for (const turn of turns) {
    for (const group of turn.groups) {
      for (const record of group.records) {
        if (record.index === index) {
          return { turnKey: turn.key, groupLabel: groupTitle(group.title), record }
        }
      }
    }
  }
  return null
}

/** 按稳定 key 定位记录（选中 / 待滚到目标的唯一口径） */
function locateByKey(
  turns: ReturnType<typeof buildTrajectory>,
  key: string,
): { turnKey: string; groupLabel: string; record: TrajectoryRecord } | null {
  for (const turn of turns) {
    for (const group of turn.groups) {
      for (const record of group.records) {
        if (record.key === key) {
          return { turnKey: turn.key, groupLabel: groupTitle(group.title), record }
        }
      }
    }
  }
  return null
}

export function TrajectoryView({
  sessionId,
  systemPrompt,
  allowedTools,
  messages,
  hasMoreOlder,
  onLoadOlder,
  onJumpToMessage,
  onClose,
}: TrajectoryViewProps) {
  const [collapsedTurns, setCollapsedTurns] = useState<ReadonlySet<string>>(
    () => new Set(),
  )
  const [hideToolRecords, setHideToolRecords] = useState(false)
  const [mode, setMode] = useState<TrajectoryTimelineMode>('sequence')
  const [range, setRange] = useState<{ start: number; end: number } | null>(null)
  /** 选中的记录 key（不是行号：向前回补历史后行号会重新编号） */
  const [selectedKey, setSelectedKey] = useState<string | null>(null)
  const [query, setQuery] = useState('')
  const [matchCursor, setMatchCursor] = useState(0)
  const [scrollTarget, setScrollTarget] = useState<{ key: string; nonce: number } | null>(
    null,
  )
  const [loadingOlder, setLoadingOlder] = useState(false)
  const [inspectorWidth, setInspectorWidth] = useState(storedInspectorWidth)
  /** 拖拽时要拿最新的宽度（onUp 的闭包拿不到 setState 后的值） */
  const inspectorWidthRef = useRef(inspectorWidth)
  inspectorWidthRef.current = inspectorWidth
  /** 正在拖拽时的收尾函数：组件卸载时也要把 window 上的监听摘掉，否则会漏在那 */
  const stopResizeRef = useRef<(() => void) | null>(null)
  const nonceRef = useRef(0)
  /** 视口内第一条记录（由表格上报，回补历史后用它把视口锚回原处） */
  const anchorKeyRef = useRef<string | null>(null)
  /** 「滚到尾部」请求序号：首次打开 / 切会话时 +1 */
  const [scrollToEndNonce, setScrollToEndNonce] = useState(0)

  // 切会话：视图状态全部回到默认（否则上一段会话的折叠/选区会像幽灵一样留着）
  useEffect(() => {
    setCollapsedTurns(new Set())
    setHideToolRecords(false)
    setMode('sequence')
    setRange(null)
    setSelectedKey(null)
    setQuery('')
    setScrollTarget(null)
    anchorKeyRef.current = null
    setScrollToEndNonce((nonce) => nonce + 1)
  }, [sessionId])

  // 请求事实的刷新指纹：一次请求完成时 assistant 占位消息的**长度与时间戳都不变**，
  // 只有 usage / streaming 会变 —— 而账本正是在那一刻写入的。
  const lastMessage = messages.length > 0 ? messages[messages.length - 1] : undefined
  const usageRevision = `${messages.length}:${lastMessage?.timestamp ?? 0}:${
    lastMessage?.usage?.totalTokens ?? 0
  }:${lastMessage?.streaming === true ? 1 : 0}`
  const usage = useSessionUsage(sessionId, usageRevision)

  // 轨迹模型只在「消息结构变化」时需要重建；流式正文每帧都在长，按节拍喂给它（见 hook 注释）。
  const buildMessages = useStreamThrottledMessages(messages)

  const turns = useMemo(
    () => buildTrajectory({ messages: buildMessages, systemPrompt, usage: usage.facts }),
    [buildMessages, systemPrompt, usage.facts],
  )
  const flat = useMemo(
    () => flattenTrajectory(turns, { collapsedTurns, hideToolRecords }),
    [turns, collapsedTurns, hideToolRecords],
  )
  const timelineModel = useMemo(() => buildTimeline(turns, mode), [turns, mode])
  const timelineAvailable = useMemo(() => hasTimelineTime(turns), [turns])
  const focusIndexes = useMemo(
    () => timelineFocusIndexes(timelineModel, range),
    [timelineModel, range],
  )
  const matchIndexes = useMemo(() => searchRecords(turns, query), [turns, query])
  const matchList = useMemo(
    () => (matchIndexes === null ? [] : [...matchIndexes].sort((a, b) => a - b)),
    [matchIndexes],
  )
  const windowStats = useMemo(() => summarizeTrajectory(turns), [turns])

  // 查询变化后命中游标归零（否则「下一个」会从上一次的旧位置继续）
  useEffect(() => {
    setMatchCursor(0)
  }, [query])

  const located = useMemo(
    () => (selectedKey === null ? null : locateByKey(turns, selectedKey)),
    [turns, selectedKey],
  )

  /** 滚动（并必要时展开轮次 / 取消隐藏工具行）到某条记录 */
  const focusRecord = useCallback(
    (key: string, options: { scroll?: boolean; select?: boolean } = {}) => {
      const { scroll = true, select = true } = options
      const found = locateByKey(turns, key)
      if (!found) return
      setCollapsedTurns((current) => {
        if (!current.has(found.turnKey)) return current
        const next = new Set(current)
        next.delete(found.turnKey)
        return next
      })
      if (found.record.kind === 'tool') setHideToolRecords(false)
      if (select) setSelectedKey(key)
      // 点击行本身不需要滚动（行就在眼前）；只有从概览跳过来才需要
      if (!scroll) return
      nonceRef.current += 1
      setScrollTarget({ key, nonce: nonceRef.current })
    },
    [turns],
  )

  const jumpToMatch = useCallback(
    (delta: number) => {
      if (matchList.length === 0) return
      const next = (matchCursor + delta + matchList.length) % matchList.length
      setMatchCursor(next)
      const found = locateByIndex(turns, matchList[next])
      if (!found) return
      // 搜索只负责「滚到哪里」：不弹检查器（否则每按一下都要关一次抽屉）
      focusRecord(found.record.key, { select: false })
    },
    [focusRecord, matchCursor, matchList, turns],
  )

  const allCollapsibleTurns = useMemo(
    () => turns.filter((turn) => turn.groups.length > 0).map((turn) => turn.key),
    [turns],
  )
  const allTurnsCollapsed =
    allCollapsibleTurns.length > 0 &&
    allCollapsibleTurns.every((key) => collapsedTurns.has(key))

  const toggleAllTurns = useCallback(() => {
    setCollapsedTurns(
      allTurnsCollapsed ? new Set() : new Set(allCollapsibleTurns),
    )
  }, [allTurnsCollapsed, allCollapsibleTurns])

  const toggleTurn = useCallback((turnKey: string) => {
    setCollapsedTurns((current) => {
      const next = new Set(current)
      if (next.has(turnKey)) next.delete(turnKey)
      else next.add(turnKey)
      return next
    })
  }, [])

  const loadOlder = useCallback(async () => {
    if (loadingOlder || !hasMoreOlder) return
    setLoadingOlder(true)
    // 先记住视口顶部那条记录：回补是**前插**，不锚定的话用户会莫名其妙被抬高几十行
    const anchor = anchorKeyRef.current
    try {
      await onLoadOlder()
    } finally {
      setLoadingOlder(false)
    }
    if (anchor) {
      nonceRef.current += 1
      setScrollTarget({ key: anchor, nonce: nonceRef.current })
    }
  }, [hasMoreOlder, loadingOlder, onLoadOlder])

  // 卸载时把拖拽的收尾做掉（否则监听留在 window 上，下一次鼠标移动还会去改一个已不存在的面板）
  useEffect(() => () => stopResizeRef.current?.(), [])

  // Esc：先收检查器，再退出轨迹
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      const target = event.target as HTMLElement | null
      const typing =
        target !== null &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.isContentEditable)
      if (typing && selectedKey !== null) {
        setSelectedKey(null)
        return
      }
      if (typing) return
      if (selectedKey !== null) setSelectedKey(null)
      else onClose()
    }
    document.addEventListener('keydown', onKeyDown)
    return () => document.removeEventListener('keydown', onKeyDown)
  }, [onClose, selectedKey])

  /**
   * 拖拽检查器左边缘调宽（向右拖变宽，左侧才是内容区）。
   *
   * ⚠️ 按下与移动必须是**同一族事件**：`pointerdown` 上 `preventDefault()` 会让浏览器
   * 抑制整段按压期间的兼容 mouse 事件（mousedown / mousemove / mouseup），只留 pointer 一族。
   * 混用 mousemove 的症状就是「按住拖不动，松手后跟着鼠标跑」—— 松手才恢复 mousemove，
   * 而那时监听还挂着；下一次 click 的 mouseup 才把它摘掉。
   */
  const startResize = useCallback((event: React.PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return
    event.preventDefault()
    stopResizeRef.current?.()
    const startX = event.clientX
    // 读 ref 而不是闭包里的 state：useCallback 的依赖是空的，闭包里的宽度永远是挂载那一帧的值
    const startWidth = inspectorWidthRef.current
    // 指针拖到表格上方时别顺手选中一片文字
    document.body.style.cursor = 'col-resize'
    document.body.style.userSelect = 'none'

    const onMove = (moveEvent: PointerEvent): void => {
      const next = Math.min(
        INSPECTOR_MAX_WIDTH,
        Math.max(INSPECTOR_MIN_WIDTH, startWidth + (startX - moveEvent.clientX)),
      )
      setInspectorWidth(next)
    }
    const stop = (): void => {
      window.removeEventListener('pointermove', onMove)
      window.removeEventListener('pointerup', stop)
      window.removeEventListener('pointercancel', stop)
      document.body.style.cursor = ''
      document.body.style.userSelect = ''
      stopResizeRef.current = null
      // 只在松手时写一次：拖拽期间每帧写 localStorage 是同步 IO，会掉帧
      try {
        localStorage.setItem(
          INSPECTOR_STORAGE_KEY,
          String(Math.round(inspectorWidthRef.current)),
        )
      } catch {
        // 隐私模式下写不进去：宽度只在本次会话内有效
      }
    }
    stopResizeRef.current = stop
    window.addEventListener('pointermove', onMove)
    window.addEventListener('pointerup', stop)
    window.addEventListener('pointercancel', stop)
  }, [])

  return (
    <div className="trajectory-view">
      <TrajectoryToolbar
        allTurnsCollapsed={allTurnsCollapsed}
        onToggleAllTurns={toggleAllTurns}
        hideToolRecords={hideToolRecords}
        onToggleToolRecords={() => setHideToolRecords((value) => !value)}
        mode={mode}
        onModeChange={(next) => {
          setMode(next)
          // 两种模式的坐标系不同（序号 vs 毫秒），切模式必须丢掉旧选区
          setRange(null)
        }}
        timeDisabled={!timelineAvailable}
        query={query}
        onQueryChange={setQuery}
        matchCount={matchIndexes === null ? null : matchIndexes.size}
        onPrevMatch={() => jumpToMatch(-1)}
        onNextMatch={() => jumpToMatch(1)}
      />

      <TrajectoryStats
        // 切会话重置展开态（否则新会话一进来就是展开的，上一段的阅读位置也会带过来）
        key={sessionId}
        ledger={usage.ledger}
        window={windowStats}
        loading={usage.loading}
      />

      <TrajectoryTimeline
        // 切会话重置缩放（zoom 是概览条自己的状态，不重置会带着上一段的放大倍率进来）
        // 加前缀：同一父节点下 TrajectoryStats 也在用 sessionId 当 key，裸 id 会撞车
        key={`timeline:${sessionId}`}
        model={timelineModel}
        mode={mode}
        range={range}
        selectedKey={selectedKey}
        onSelectRecord={focusRecord}
        onRangeChange={setRange}
      />

      <div className="trajectory-view__body">
        {turns.length === 0 ? (
          <div className="trajectory-view__empty">
            {t('此对话还没有可显示的记录')}
          </div>
        ) : (
          <TrajectoryTable
            rows={flat.rows}
            recordRowIndexByKey={flat.recordRowIndexByKey}
            matchIndexes={matchIndexes}
            focusIndexes={focusIndexes}
            selectedKey={selectedKey}
            onSelect={(record) => focusRecord(record.key, { scroll: false })}
            onToggleTurn={toggleTurn}
            scrollTarget={scrollTarget}
            anchorKeyRef={anchorKeyRef}
            scrollToEndNonce={scrollToEndNonce}
            hasMoreOlder={hasMoreOlder}
            loadingOlder={loadingOlder}
            onLoadOlder={() => {
              void loadOlder()
            }}
          />
        )}

        <TrajectoryInspector
          record={located?.record ?? null}
          groupLabel={located?.groupLabel}
          width={inspectorWidth}
          allowedTools={allowedTools}
          onClose={() => setSelectedKey(null)}
          onResizeStart={startResize}
          onJumpToConversation={onJumpToMessage}
        />
      </div>
    </div>
  )
}
