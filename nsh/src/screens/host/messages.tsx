// 本机模式的消息流：与桌面端同形 —— 用户的右对齐品牌气泡、助手的左侧灰气泡、工具卡（浅黄、可展开）。
//
// 行模型不在这里：切行（连续工具合成一组、空正文不占行）在 `domain/message-rows.ts` ——
// 这里只负责摆控件。
//
// 两条 `List` 纪律（别改成"顺手"写法）：
// 1. 行内不放状态（单元格会被回收）：展开态按行 key 存在外面；
// 2. 分支用**反应式条件**而不是组件体里的 `if` —— 组件体只跑一次，早返回会把单元格的类型冻在
//    第一次拿到的数据上。两种反应式条件的区别要分清：`{cond() ? <A/> : null}` 在值一变时是
//    **整块重插**，`<If when={…}>` 只在这一格真翻的时候换分支。流式期间每 33ms 变一次的东西
//    （正文 / 思考）必须用后者，否则 `TextView` 每帧从头解析、选中与滚动位置一起丢。
//
// 滚动跟随不在这里：交给 `List` 的核心（`maintainVisibleContentPosition`）逐帧比较内容高度 ——
// 贴底时跟、上翻后不拽人。本端只用 `onScroll` 维护「贴底」一个判据，决定「回到最新」出不出现。

import {
  Clipboard,
  Image,
  List,
  Scroll,
  Text,
  View,
  createAnimatedValue,
  computed,
  effect,
  reduceMotion,
  signal,
  untracked,
  windowSize,
} from 'nsh'
import type { ListRef } from 'nsh'
import { Dialog, TextView } from 'nsh/base'
import type { TextViewCodeActionEvent } from 'nsh/base'
import { formatDuration, timeFormat } from '../../copied/time'
import { copy } from '../../domain/copy'
import { hasAnsi } from '../../domain/ansi'
import { fenced } from '../../domain/markdown'
import { keepSoftBreaks } from '../../domain/soft-break'
import {
  buildRows,
  systemLabel,
  toolGroupView,
  toolView,
  type ChatRow,
} from '../../domain/message-rows'
import {
  toMessageDTOs,
  toolInputOf,
  imagesOf,
  isInterrupted,
  isStreamingUi,
  reasoningElapsedOf,
  reasoningOf,
  summaryView,
} from '../../domain/host-messages'
import { toolDiff, type DiffHunk, type DiffLine, type ToolDiff } from '../../domain/tool-diff'
import type { MessageDTO } from '../../domain/host-dto'
import type { HostMessageDTO } from '../../domain/host-messages'
import type { HostStore } from '../../state/host'
import { Button, ContextMenu, EmptyState, Icon, IconButton, type MenuAction } from '../../ui'
import { AnsiText } from '../../ui/ansi-text'
import { markdownStyles } from '../../ui/markdown'
import { BLINK_KEYFRAMES, BLINK_MS, DURATION, PULSE_KEYFRAMES, PULSE_MS } from '../../ui/motion'
import {
  LINE,
  MONO_FONT,
  RADIUS,
  RADIUS_MD,
  RADIUS_SM,
  color,
  font,
  lineHeightOf,
  rgbaOf,
} from '../../ui/tokens'
import { HostInteractionCards } from './interactions'

/**
 * 气泡列的最大宽度：桌面端 `.message-body { max-width: 90% }`（相对消息列）。
 *
 * 以前是固定 660：1200 窗口下比桌面端窄约 150，且窄窗口不会自动收。
 * 改成百分比后与桌面端同构 —— 窄窗自然收、宽窗跟着放。
 */
const BUBBLE_MAX_WIDTH = '90%' as const

/** 气泡圆角：桌面端 `.message-bubble` 的 `16px 4px 16px 16px` / `4px 16px 16px 16px`
 * （大圆 16，指向说话人的那只角是 4）。本端 `RADIUS`(10) 是控件档，不是气泡档。 */
const BUBBLE_RADIUS = 16

/**
 * 消息列的左缘 = 行内距 20 + 气泡列 `margin-left` 8 = **28**
 * （桌面端全仓最重要的一条对齐线：气泡 / 思考块 / 工具卡都对在 28）。
 */
const ROW_PADDING_H = 20
const BUBBLE_INSET = 8

/** diff 的展示上限：它是逐行 `Text`，几千行会把单元格撑爆（省略的总是尾部）。 */
const DIFF_MAX_LINES = 200

/**
 * 气泡里图片的尺寸上限（桌面端 `.message-image { min-width: 80; max-height: 210 }`）。
 *
 * 不写死宽高：`<Image>` 在**不被拉满**的容器里按原图尺寸排（B4 探针实测，`src/dev/ui-probe`），
 * 所以「等比 + 高不过 210」就是桌面端那套规则本身。
 */
const IMAGE_MAX_HEIGHT = 210
const IMAGE_MIN_WIDTH = 80

/** 消息动作条里的那颗图标按钮（桌面端 `.action-btn { 20×20 }`、字形 13）。 */
const ACTION_SIZE = 20
const ACTION_ICON = 13

/**
 * 工具卡状态点（桌面端 `.tool-call-point { 8×8 }`，`translateY(-2px)` 对齐基线）。
 * 失败是**方**的（`border-radius: 20%`）—— 不只是颜色，形状也变了。
 */
const STATUS_DOT = 8

/**
 * 「贴底」判据（点）：与 `List` 的跟随阈值同一档。
 *
 * 差这么多以内就算用户在看最新 —— 不要求像素级贴底，否则流式期间会反复在「贴底 / 不贴底」之间抖。
 */
const NEAR_BOTTOM = 80

/**
 * 「回到最新」浮在列表右下角（桌面端 `.back-to-latest`：36×36 圆钮 + 1pt 描边 + 小投影）。
 *
 * 它是**浮层**，不占布局高度：以前是一条 32pt 恒高的横条，出现 / 消失都在挤列表视口。
 */
const JUMP_BUTTON_SIZE = 36

/**
 * 右侧锚点列表（桌面端 `.msg-anchor-list`）：一列小点，每个点一条**用户消息**，点了滚过去。
 *
 * 只留 **12 个点**：一条长对话里几十条用户消息时，点挤在一起就失去「一眼看出聊了几轮」
 * 的意义 —— 超了按等距抽样，首尾一定留着。
 */
const ANCHOR_MAX = 12
const ANCHOR_WIDTH = 6
const ANCHOR_HEIGHT = 10
const ANCHOR_ACTIVE_HEIGHT = 12
const ANCHOR_GAP = 6
/** 容器上下内距（桌面端 `padding: 8px 6px`）。 */
const ANCHOR_PADDING_Y = 8

/** 图片预览的画布上限（窗口最小 1000×600，还要留出对话框的边距）。 */
const VIEWER_WIDTH = 840
const VIEWER_HEIGHT = 520

/**
 * 超长用户消息的折叠（桌面端 `message-bubble.tsx` 的 `COLLAPSE_TRIGGER_RATIO` + scss 的 `40vh`）：
 * 自然高度超过 **0.7 × 窗高**才折叠，折叠后只留 **0.4 × 窗高**。
 *
 * 为什么按窗高而不是固定像素：桌面端用的是 `vh` —— 窗口拉大，能看的行数不变。
 * 只有**用户消息**折叠（助手的长回答是内容本身，折叠它等于藏答案；桌面端也这么分）。
 */
const COLLAPSE_TRIGGER_RATIO = 0.7
const COLLAPSE_KEEP_RATIO = 0.4

/** 折叠态底部的渐隐高度（桌面端 `.is-collapsed::after { height: 100px }`）。 */
const COLLAPSE_FADE = 100

/**
 * 代码块的复制动作：内置 `copy`（复制后自己显示一会儿对勾），文案走 `copy`。
 *
 * 用 `computed` 而不是函数：它是个会传给原生 `TextView` 的数组，每次渲染新建一份会让
 * 每個可见代码块重建（滚动时白烧渲染）；`computed` 只在语言变了才重算。
 */
const codeActions = computed((): { id: string; label: string }[] => [
  { id: 'copy', label: copy.copyCode },
  // `id` 是应用自己的：回来走 `onCodeBlockAction`，框架不管这颗按钮干什么（全屏在 `CodeViewer`）
  { id: 'expand', label: copy.codeFullscreen },
])

/**
 * 全屏代码的目标（`null` = 没开）。
 *
 * ⚠️ 这是**模块级**而不是 props：5 处 `TextView` 分散在 `Bubble` / `ReasoningBlock` /
 * `SystemRow` / `ToolDetail` 四个组件里，逐层透传只是把「页面级的一件事」拄五遍。
 * （`ImageViewer` 走 props 是因为只有气泡一处用它。）
 */
const codeViewer = signal<{ language: string | null; code: string } | null>(null)

/** 点代码块右上角的全屏键 → 记下这块代码（其余动作交给 `TextView` 自己，比如内置 copy）。 */
function openCodeBlock(event: TextViewCodeActionEvent): void {
  if (event.id !== 'expand') return
  codeViewer.set({ language: event.code.language ?? null, code: event.code.code })
}

/**
 * 消息流尾部的待应答卡（桌面端把它挂在消息列表 footer，跟着对话滚）。
 *
 * 为什么要单独一个组件、而不是在 `footer` 里直接写条件：`{cond() ? <A/> : null}` 在值一变时
 * **整块重插**，而这里重插意味着用户刚选的选项与展开的高危原文全部丢掉（那些存在卡片自己的
 * signal 里）；`<If>` 只在这一格真翻的时候换分支。这一层还兼着「消息流本体不读 `interactions`」：
 * 读在它里面，就不会因为一张新卡到达而把整个列表（连同滚动位置）重插。
 */
function InteractionsFooter(props: { store: HostStore }) {
  return (
    <If when={props.store.interactions().length > 0}>
      {/* 左右 20 与消息列对齐；下边 8 + 每张卡自己的 `marginBottom 6` = 桌面端的 14 */}
      <View style={{ paddingHorizontal: 20, paddingTop: 4, paddingBottom: 8 }}>
        <HostInteractionCards store={props.store} />
      </View>
    </If>
  )
}

export interface HostMessagesProps {
  store: HostStore
  /** 展开态（按行 key）：存在页面里，行列回收与面板开关都不会把它弄丢。 */
  isExpanded: (key: string) => boolean
  onToggle: (key: string) => void
}

export function HostMessages(props: HostMessagesProps) {
  const store = props.store
  let list: ListRef | null = null
  let lastSession: string | null = null
  /** 上一次已经滚过去的跳转目标：流式追加会让下面的 effect 反复跑，不能每次都重滚。 */
  let lastJump: { sessionId: string; messageId: string } | null = null
  /**
   * 视口是不是贴着底（只用来决定「回到最新」出不出现）。
   *
   * 跟随本身不靠它：`List` 的 `maintainVisibleContentPosition` 逐帧比较内容高度，
   * 贴底时自动跟、上翻后保持读者位置（比在 JS 里无条件 `scrollToEnd` 准）。
   */
  const atBottom = signal(true)
  /** 正在放大的那张图（`null` = 没开预览） */
  const viewer = signal<string | null>(null)

  /**
   * 视口顶端落在第几行 —— 锚点高亮用（`List.measureScrollPosition` 直接给）。
   *
   * ⚠️ 不自己维护「行偏移表」：`List` 会回收单元格、行高要实测，而那份表一旦与 `List`
   * 自己的估算差一点，高亮就会指错行。底座既然给得出 `{ index, offset }`，就不要另算一份。
   */
  const firstVisible = signal(Number.POSITIVE_INFINITY)
  /** 同一帧里多次 `onScroll` 只量最后一次（量是异步的，不排队）。 */
  let measuring = false
  const measureVisible = (): void => {
    if (measuring || !list) return
    measuring = true
    void list
      .measureScrollPosition()
      .then((position) => {
        measuring = false
        if (position) firstVisible.set(position.index)
      })
      .catch(() => {
        measuring = false
      })
  }

  /**
   * **长正文的自然高度表**（消息 id → 见过的最大高度）—— 折叠判据的唯一来源。
   *
   * 为什么在页面层：`TextView` 没有内容高回调（B4 结论），只能包一层量 `onLayout`；
   * 而量到的值要存到能触发重渲染的地方，行里不许建 signal（`List` 回收单元格）。
   *
   * 为什么取**最大**值：折叠态 `onLayout` 报的是被 `maxHeight` 裁过的高度 ——
   * 取 max 才是单调收敛的（自然高度先量到一次，之后再也降不下去），否则会「越量越小」：
   * 量到 40vh → 不超阈值 → 展开 → 又超 → 折叠，自己跟自己打。
   */
  const heights = signal<ReadonlyMap<string, number>>(new Map())
  const reportHeight = (id: string, height: number): void => {
    const current = heights()
    if (height <= (current.get(id) ?? 0)) return
    const next = new Map(current)
    next.set(id, height)
    heights.set(next)
  }
  /** 这条正文是不是长到该折叠（比的是**当前**窗高：窗口缩放后判据跟着变）。 */
  const overflowing = (id: string): boolean =>
    (heights().get(id) ?? 0) > windowSize().height * COLLAPSE_TRIGGER_RATIO
  /** 折叠后的高度上限。 */
  const collapseLimit = (): number => windowSize().height * COLLAPSE_KEEP_RATIO

  const rows = (): ChatRow[] => buildRows(toMessageDTOs(store.messages()))

  /** 锚点（用户消息行）：超过 12 条按等距抽样，首尾保留。 */
  const anchors = (): readonly { index: number; id: string }[] => {
    const all = rows().flatMap((row, index) =>
      row.kind === 'message' && row.message.role === 'user' ? [{ index, id: row.message.id }] : [],
    )
    if (all.length <= ANCHOR_MAX) return all
    const step = (all.length - 1) / (ANCHOR_MAX - 1)
    return Array.from({ length: ANCHOR_MAX }, (_, i) => all[Math.round(i * step)])
  }

  /** 当前高亮的锚点：「最后一条已经进入视口」的用户消息。 */
  const activeAnchor = (): string | null => {
    const all = anchors()
    const last = all[all.length - 1]
    if (!last) return null
    // 贴底（打开会话 / 跟进最新）→ 直接给最后一条：
    // `measureScrollPosition` 给的是视口**顶端**的行，而一屏能装下好几条短消息时，
    // 「顶端行」会把高亮留在很早的一条上（桌面端是 IntersectionObserver 取最后可见）
    if (atBottom()) return last.id
    let active: string | null = null
    for (const anchor of all) {
      if (anchor.index > firstVisible()) break
      active = anchor.id
    }
    // 还没量过（+∞，刚打开会话）时也落到最后一条
    return active ?? last.id
  }

  // 换会话：不管上一段读到哪儿，都从最新一条开始看
  effect(() => {
    const id = store.current()?.id ?? null
    if (!id || id === lastSession) return
    lastSession = id
    atBottom.set(true)
    // 换了会话就是一段新内容：上一段的位置不能拿来当高亮（回到「不知道」= 底部）
    firstVisible.set(Number.POSITIVE_INFINITY)
    untracked(() => list?.scrollToEnd({ animated: false }))
  })

  // 从检索结果跳过来：滚到那一条（居中），并留着目标让那一行高亮。
  effect(() => {
    const jump = store.jump()
    if (!jump || jump.sessionId !== (store.current()?.id ?? null)) return
    if (lastJump && lastJump.messageId === jump.messageId) return
    const index = rows().findIndex((row) =>
      row.kind === 'message'
        ? row.message.id === jump.messageId
        : row.messages.some((message) => message.id === jump.messageId),
    )
    // 目标在更早的历史里（窗口只有尾部）：往上补页，补到了这个 effect 会因 `messages` 变化重跑
    if (index < 0) {
      void store.ensureMessageLoaded(jump.sessionId, jump.messageId)
      return
    }
    lastJump = jump
    untracked(() => list?.scrollToIndex({ index, animated: false, viewPosition: 0.5 }))
  })

  /** 复制一条的正文：成功给一句提示条，失败如实报错（不编「已复制」）。 */
  const copyMessage = (text: string): void => {
    if (!text.trim()) return
    void Clipboard.writeText(text)
      .then((result) => {
        // `requested` = 平台不回报结果（Linux / 终端）：不编一句失败
        if (result === 'failed') {
          store.error.set(copy.copyFailed)
          return
        }
        store.notice.set(copy.hostCopied)
      })
      .catch((e) => store.error.set(`${copy.copyFailed}：${String(e)}`))
  }

  /**
   * 把一条用户消息放回输入框（改完自己再发）。
   *
   * 本端没有「删掉这条及其之后的回合」的引擎能力，所以**原消息保留** —— 文案要说清这一点，
   * 不能让用户以为它被取代了。
   */
  const editMessage = (text: string): void => {
    const sessionId = store.current()?.id
    if (!sessionId) return
    store.setDraft(sessionId, text)
    store.notice.set(copy.hostEditFilled)
  }

  return (
    // `position: relative`：下面「回到最新」是绝对定位的浮层，包含块必须是这一层
    <View class="flex-1" style={{ position: 'relative' }}>
      <List
        class="flex-1"
        testID="host-messages"
        ref={(node) => {
          list = node
        }}
        each={rows()}
        keyExtractor={(row) => row.key}
        initialScrollAtEnd={true}
        /* 贴底跟随（流式正文 / 新行）；上翻后不拽人。阈值与 `NEAR_BOTTOM` 同一档 */
        maintainVisibleContentPosition={{ autoscrollToBottomThreshold: NEAR_BOTTOM }}
        /* 贴顶自动回补：`List` 只在「重新靠近起点」时再触发，滚动位置由上面那条保住 */
        onLoadMoreAtStart={() => void store.loadOlderMessages()}
        /* 顶部那一枚只在还有历史时出现；也是自动回补的显式入口（手感不对时不用靠滑） */
        header={() =>
          store.hasOlder() ? (
            <View style={{ paddingHorizontal: 20, paddingTop: 8, alignItems: 'center' }}>
              <Button
                testID="host-load-older"
                label={store.loadingOlder() ? copy.hostLoadingOlder : copy.hostLoadOlder}
                size="sm"
                variant="ghost"
                disabled={store.loadingOlder()}
                onPress={() => void store.loadOlderMessages()}
              />
            </View>
          ) : (
            /* 没有更早的历史就给一块空视图（`ListSlot` 不接受 null，同 footer） */
            <View />
          )
        }
        onScroll={(event) => {
          const distance = event.contentSize.height - (event.offset.y + event.size.height)
          const next = distance <= NEAR_BOTTOM
          if (next !== atBottom()) atBottom.set(next)
          measureVisible()
        }}
        empty={<EmptyState title={copy.hostNoMessages} hint={copy.hostEmptyHint} />}
        /* 「AI 正在…」不在 footer 里：它是输入区上方的波浪浮层（15 篇 §4.1）——
           放在这里会跟着列表滚，用户上翻看历史时信号就滚出视野了。
           待应答卡相反：**就该**跟着正文滚（桌面端 `.inline-interactions` 同样挂在消息流尾部），
           这样「AI 卡在等什么」与「上文说到哪」在同一屏。 */
        footer={<InteractionsFooter store={store} />}
        children={(row) => (
          <Row
            row={row}
            isExpanded={props.isExpanded}
            onToggle={props.onToggle}
            jumpId={() => store.jump()?.messageId ?? null}
            imageUrl={(ref) => store.attachmentUrl(ref)}
            onCopyMessage={copyMessage}
            onEditMessage={editMessage}
            onTransferSummary={(messageId) => void store.transferSummary(messageId)}
            onOpenImage={(url) => viewer.set(url)}
            overflowing={overflowing}
            collapseLimit={collapseLimit}
            onMeasure={reportHeight}
          />
        )}
      />
      {/*
       * 右侧锚点列表：只在两条以上用户消息时出现（一个点没有「跳」的意义）。
       *
       * 「居中」按**实际点数**算而不是按 12 个 —— 只有 3 条用户消息时，
       * 按 12 算会把整列顶到视口上三分之一去。
       */}
      {anchors().length > 1 ? (
        <View
          testID="host-anchors"
          style={{
            position: 'absolute',
            right: 10,
            top: '50%',
            marginTop:
              -(
                anchors().length * (ANCHOR_HEIGHT + ANCHOR_GAP) -
                ANCHOR_GAP +
                ANCHOR_PADDING_Y * 2
              ) / 2,
            zIndex: 15,
            paddingVertical: ANCHOR_PADDING_Y,
            paddingHorizontal: 6,
            borderRadius: 12,
            alignItems: 'center',
            gap: ANCHOR_GAP,
            // ⚠️ 桌面端 `color-mix(--bg-primary 70%)` 里的 `--bg-primary` 是**页面底色**（白），
            // 不是品牌色 —— 写成 `primary` 会让整列变成紫条，点在上面根本看不出来
            backgroundColor: rgbaOf('background', 0.7),
            backdropFilter: 'blur(4px)',
            borderWidth: 1,
            borderColor: color('border'),
            boxShadow: '0 2px 8px rgba(0,0,0,0.06)',
          }}
        >
          {anchors().map((anchor, order) => (
            <View
              testID={`host-anchor-${anchor.id}`}
              role="button"
              accessibilityLabel={copy.hostAnchorJump(order + 1)}
              onPress={() =>
                list?.scrollToIndex({ index: anchor.index, animated: true, viewPosition: 0.2 })
              }
              // 桌面端 `.msg-anchor-dot`：悬停 = 放大 1.8 + 底色转主色 + 一圈光晕
              hoverStyle={{
                transform: [{ scale: 1.8 }],
                borderColor: color('primary'),
                backgroundColor: color('primary'),
                boxShadow: `0 0 6px ${rgbaOf('primary', 0.4)}`,
              }}
              activeStyle={{ opacity: 0.85 }}
              style={{
                width: ANCHOR_WIDTH,
                // 当前项 6×12 + 上下 2 + 主色实心，其余 6×10 白底描边（桌面端 `&.active`）。
                // 高度直接读值而不靠缩放：点只有 6pt 宽，缩放会连宽度一起变
                height: activeAnchor() === anchor.id ? ANCHOR_ACTIVE_HEIGHT : ANCHOR_HEIGHT,
                marginVertical: activeAnchor() === anchor.id ? 2 : 0,
                borderRadius: 3,
                borderWidth: 1,
                borderColor:
                  activeAnchor() === anchor.id ? color('primary') : color('muted-foreground'),
                backgroundColor:
                  activeAnchor() === anchor.id ? color('primary') : color('background'),
                transitionProperty: 'all',
                transitionDuration: 150,
              }}
            />
          ))}
        </View>
      ) : null}
      {/*
       * 恒定高度：出现 / 消失不改列表视口（浮层，不参与布局）
       *
       * `bottom: 16` 贴的是列表底边；输入区在列表外面，所以不会被它盖住。
       *
       * ⚠️ 有全屏浮层（图片 / 代码块）时不渲染：`Dialog` 的遮罩盖不住**同级**的
       * 绝对定位浮层（真机截图看得到底下一颗圆钮亮在遮罩上），只能自己让位。
       */}
      {atBottom() || viewer() !== null || codeViewer() !== null ? null : (
        <View
          testID="host-jump-latest"
          role="button"
          accessibilityLabel={copy.hostJumpLatest}
          onPress={() => list?.scrollToEnd({ animated: true })}
          class="bg-primary-fg-opacity"
          hoverStyle={{ borderColor: color('primary') }}
          activeStyle={{ opacity: 0.85 }}
          style={{
            position: 'absolute',
            right: 16,
            bottom: 16,
            width: JUMP_BUTTON_SIZE,
            height: JUMP_BUTTON_SIZE,
            borderRadius: JUMP_BUTTON_SIZE / 2,
            alignItems: 'center',
            justifyContent: 'center',
            borderWidth: 1,
            borderColor: color('border'),
            boxShadow: `0 2px 8px ${rgbaOf('foreground', 0.12)}`,
            // 桌面端 `.scroll-to-bottom-btn` 是**半透明 + 背景模糊**（`--primary-fg-opacity` 50%
            // + `backdrop-filter: blur(4px)`）：用底底色时深色档的圆盘与页面同色，只剩一个描边飘在那里
            backdropFilter: 'blur(4px)',
          }}
        >
          <Icon name="chevron-down" size={18} color={color('muted-foreground')} />
        </View>
      )}
      <ImageViewer url={() => viewer()} onClose={() => viewer.set(null)} />
      <CodeViewer />
    </View>
  )
}

/** 一行：`row` 是 `List` 给的取值函数，取值必须发生在绑定里（单元格会回收）。 */
function Row(props: {
  row: () => ChatRow
  isExpanded: (key: string) => boolean
  onToggle: (key: string) => void
  /** 从检索结果跳过来的那条消息（命中行给一层底色，否则用户不知道落到了哪）。 */
  jumpId: () => string | null
  /** 附件引用 → `data:` URL（`null` = 还在拉 / 拉失败） */
  imageUrl: (ref: string) => string | null
  /** 复制这一条的正文（右键菜单里那颗） */
  onCopyMessage: (text: string) => void
  /** 把用户消息放回输入框（原文保留，不冒充「已删」） */
  onEditMessage: (text: string) => void
  /** 点开一张图（全屏预览） */
  onOpenImage: (url: string) => void
  /** 这条消息的正文长到需要折叠吗（页面层的测量表算出来的） */
  overflowing: (id: string) => boolean
  /** 折叠后的高度上限（0.4 × 窗高） */
  collapseLimit: () => number
  /** 量到一次自然高度就回报给页面层（取最大值，见 `HostMessages` 里那张表） */
  onMeasure: (id: string, height: number) => void
  /** 摘要卡右键菜单：「转移到新对话」（`messageId` 是压缩产物那条） */
  onTransferSummary: (messageId: string) => void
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
  const role = (): MessageDTO['role'] | null => message()?.role ?? null
  // 单条工具调用也是 `kind:'message'`：必须按 role 再分一次，否则输出正文会直接摊在折叠态里
  const isTool = (): boolean => role() === 'tool'
  const isUser = (): boolean => role() === 'user'
  const isSystem = (): boolean => role() === 'system'
  /** 这一行是不是检索跳转的落脚点（工具组里任何一条命中都算）。 */
  const jumped = (): boolean => {
    const id = props.jumpId()
    if (!id) return false
    const row = props.row()
    return row.kind === 'message'
      ? row.message.id === id
      : row.messages.some((message) => message.id === id)
  }

  /** 思考过程 / 正文各一把展开钥匙（同一行：消息 id + 后缀）。 */
  const reasoningKey = (): string => `${key()}:reasoning`
  /** 长正文的「显示更多」钥匙（同一行第三把；与工具卡 / 思考的展开互不相干）。 */
  const moreKey = (): string => `${key()}:more`

  return (
    <View
      class={jumped() ? 'bg-accent' : 'bg-transparent'}
      /* 行内距 `16 20`（桌面端 `.message-bubble`）：上下 16 才是「两条消息之间 32」的来源 */
      style={{ paddingHorizontal: ROW_PADDING_H, paddingVertical: 16 }}
    >
      {isTool() && message() ? (
        /* 工具卡：行内距已 20，这里再 8 才对到 28（**不要再写 28**，否则总 48） */
        <View style={{ marginLeft: BUBBLE_INSET }}>
          <ToolCard
            message={() => message()!}
            expanded={() => props.isExpanded(key())}
            onToggle={() => props.onToggle(key())}
          />
        </View>
      ) : null}
      {isUser() && message() ? (
        <Bubble
          message={() => message()!}
          mine={true}
          imageUrl={props.imageUrl}
          onCopyMessage={props.onCopyMessage}
          onEditMessage={props.onEditMessage}
          onOpenImage={props.onOpenImage}
          reasoningExpanded={() => props.isExpanded(reasoningKey())}
          onToggleReasoning={() => props.onToggle(reasoningKey())}
          overflowing={() => props.overflowing(message()!.id)}
          collapseLimit={props.collapseLimit}
          onMeasure={(height) => props.onMeasure(message()!.id, height)}
          moreExpanded={() => props.isExpanded(moreKey())}
          onToggleMore={() => props.onToggle(moreKey())}
        />
      ) : null}
      {role() === 'assistant' && message() ? (
        <Bubble
          message={() => message()!}
          mine={false}
          imageUrl={props.imageUrl}
          onCopyMessage={props.onCopyMessage}
          onEditMessage={props.onEditMessage}
          onOpenImage={props.onOpenImage}
          reasoningExpanded={() => props.isExpanded(reasoningKey())}
          onToggleReasoning={() => props.onToggle(reasoningKey())}
        />
      ) : null}
      {isSystem() && message() ? (
        <SystemRow
          message={() => message()!}
          expanded={() => props.isExpanded(key())}
          onToggle={() => props.onToggle(key())}
          onCopy={props.onCopyMessage}
          onTransfer={() => props.onTransferSummary(message()!.id)}
        />
      ) : null}
      {group().length > 0 ? (
        <View style={{ marginLeft: BUBBLE_INSET }}>
          <ToolGroup
            messages={group}
            expanded={() => props.isExpanded(key())}
            onToggle={() => props.onToggle(key())}
            isExpanded={props.isExpanded}
            onToggleMessage={props.onToggle}
          />
        </View>
      ) : null}
    </View>
  )
}

/** 用户 / 助手气泡。用户靠右且是品牌底，助手靠左是灰底（桌面端同一对形状）。 */
function Bubble(props: {
  message: () => MessageDTO
  mine: boolean
  /** 附件引用 → `data:` URL（`null` = 还在拉 / 拉失败） */
  imageUrl: (ref: string) => string | null
  onCopyMessage: (text: string) => void
  onEditMessage: (text: string) => void
  onOpenImage: (url: string) => void
  reasoningExpanded: () => boolean
  onToggleReasoning: () => void
  /**
   * 长正文折叠（**只有用户气泡传这四件**；助手的气泡没有）。
   *
   * 判据不在这里算：它靠页面层的测量表（行里不能建 signal），这里只负责「按结果画」。
   */
  overflowing?: () => boolean
  /** 折叠后的高度上限（0.4 × 窗高） */
  collapseLimit?: () => number
  /** 把量到的（可视）高度报上去；页面层取最大值，折叠态报小不会把自己拉小 */
  onMeasure?: (height: number) => void
  /** 「显示更多」的展开态（与工具卡 / 思考共用页面层那套 `isExpanded`） */
  moreExpanded?: () => boolean
  onToggleMore?: () => void
}) {
  const text = (): string => props.message().text
  const images = (): readonly string[] => imagesOf(props.message())
  const reasoning = (): string => reasoningOf(props.message())
  const streaming = (): boolean => isStreamingUi(props.message())
  /**
   * 这一轮在生成过程中被打断（库里的 `ui_data.pending` / `interrupted`）：正文保住了，
   * 但不是「还在跑」—— 光标不能一直闪，动作条要出来（否则连复制都点不到）。
   */
  const interrupted = (): boolean => isInterrupted(props.message())
  /**
   * 正文有没有东西可看（有没有非空白字符）。
   *
   * ⚠️ 它只当**开关**用（`<If when>`）。流式期间它每帧都变，拿它当普通 JS 条件
   * （`{cond() ? <TextView/> : null}`）就是每帧把子树重插一次：Markdown 从头解析、
   * 选中与滚动位置一起丢。`<If>` 只在真翻的时候换分支，里面继续按属性更新。
   *
   * 用 `\S` 而不是 `trim().length`：后者会为几十 KB 的正文每帧复制一份字符串。
   */
  const hasText = (): boolean => /\S/.test(text())
  /** 这一条在界面上有没有「泡」：只有思考的时候画一个空气泡就是一坨灰斑 */
  const hasBubble = (): boolean => hasText() || images().length > 0
  /** 正在思考：这一轮还在跑、正文还没开始（思考块摊开且竖线闪动） */
  const thinking = (): boolean => streaming() && !hasText()
  /**
   * 右键菜单：内置 `copy`（平台「复制选中」）留着，再补两条整条消息的动作。
   *
   * 为什么不用 `Menu.popup`：`TextView` 自己就有右键菜单（选中一小段要能只复制那一小段），
   * 在外层再弹一层会把它的入口抢掉。
   */
  const contextItems = () => [
    { id: 'copy' },
    { id: 'copyMessage', label: copy.copyMessage },
    ...(props.mine ? [{ id: 'editMessage', label: copy.editMessage }] : []),
  ]
  const onContextSelect = (event: { id: string }): void => {
    if (event.id === 'copyMessage') props.onCopyMessage(text())
    if (event.id === 'editMessage') props.onEditMessage(text())
  }
  /** 发送时间（动作条左侧那行；口径与侧栏 / 检索结果同一份 `timeFormat`）。 */
  const timeText = (): string => timeFormat(props.message().createdAt)
  /** 正文长到该折叠了吗（只看用户气泡：助手的长回答就是答案，不能藏）。 */
  const collapsible = (): boolean => props.overflowing !== undefined && props.overflowing()
  /** 折叠中（长正文 + 用户还没点「显示更多」） */
  const collapsed = (): boolean => collapsible() && !(props.moreExpanded?.() ?? false)
  const moreOpen = (): boolean => props.moreExpanded?.() ?? false

  return (
    /*
     * `group`：下面动作条的 `group-hover:opacity-100` 靠它显形。
     * 为什么不用 hover signal：`List` 回收单元格，行里不能建 signal（12 篇 §3.2 的结论）。
     */
    <View
      class="group"
      style={{ flexDirection: 'row', justifyContent: props.mine ? 'flex-end' : 'flex-start' }}
    >
      {/*
       * 气泡列：助手侧 `margin-left: 8` 把内容左缘推到 28（与工具卡 / 思考块同一列），
       * 用户侧 `margin-right: 18`（桌面端 `.user .message-content`）—— 右侧留出滚动条与呼吸。
       */}
      <View
        /*
         * 没有 `gap`：桌面端 `.message-body` 也是纯列排，间距由每个孩子自己的外边距给
         * （思考块下 4 / 「显示更多」上 2 / 动作条上 4）。以前这里是 `gap: 6`，于是这三处
         * 分别是 6 / 8 / 10，比桌面端各多 2–6pt。
         */
        style={{
          maxWidth: BUBBLE_MAX_WIDTH,
          marginLeft: props.mine ? 0 : BUBBLE_INSET,
          marginRight: props.mine ? 18 : 0,
        }}
      >
        {/*
          思考块在气泡**外面**（与桌面端同形：灰泡只装正文，思考是它上面的一段旁注）。
          `<If when>` 而不是 `{cond ? … : null}`：后者每帧重算就是每帧整块重插，
          而流式期间 `reasoning()` 每 33ms 变一次 —— 重插会把 `TextView` 每次从头解析。
        */}
        <If when={reasoning()}>
          <ReasoningBlock
            id={props.message().id}
            text={reasoning}
            thinking={thinking}
            elapsed={() => reasoningElapsedOf(props.message())}
            expanded={props.reasoningExpanded}
            onToggle={props.onToggleReasoning}
          />
        </If>
        <If when={hasBubble()}>
          {/*
           * 底色：用户是 `primary-fill`（桌面端 `--btn-bg-primary`；**不是** `primary` ——
           * 深色下 `primary` 亮得多），助手是 `assistant-bubble`（`#f1f1f3e5`，带一点透明）。
           * 内距两舋不同：用户 `8 12`、助手 `10 14`（桌面端就这样，助手需要更多呼吸）。
           */}
          <View
            testID={`host-msg-bubble-${props.message().id}`}
            class={props.mine ? 'bg-primary-fill' : 'bg-assistant-bubble'}
            /* 量高度（引擎拿不到内容高，见 `HostMessages` 里那张表）：没传 `onMeasure` 就没有这层回调 */
            onLayout={
              props.onMeasure ? (event) => props.onMeasure?.(event.bounds.size.height) : undefined
            }
            style={{
              paddingHorizontal: props.mine ? 12 : 14,
              paddingVertical: props.mine ? 8 : 10,
              gap: 6,
              borderRadius: BUBBLE_RADIUS,
              borderTopLeftRadius: props.mine ? BUBBLE_RADIUS : 4,
              borderTopRightRadius: props.mine ? 4 : BUBBLE_RADIUS,
              // 折叠：只留 0.4 × 窗高，并把自己变成渐隐遮罩的包含块
              maxHeight: collapsed() ? props.collapseLimit?.() : undefined,
              overflow: collapsed() ? 'hidden' : undefined,
              position: collapsed() ? 'relative' : undefined,
            }}
          >
            <If when={images().length > 0}>
              {/* 图片条：`gap: 8` + 上边 8，用户侧靠右（桌面端 `.message-images`）；
                  `alignItems: 'flex-start'` 是不被拉伸的关键 —— 否则图会被撑满整行。 */}
              <View
                style={{
                  flexDirection: 'row',
                  flexWrap: 'wrap',
                  alignItems: 'flex-start',
                  justifyContent: props.mine ? 'flex-end' : 'flex-start',
                  gap: 8,
                  marginTop: 8,
                }}
              >
                <Each of={images()} key={(ref) => ref}>
                  {(ref) => (
                    <MessageImage
                      url={props.imageUrl(ref())}
                      onPress={() => {
                        const url = props.imageUrl(ref())
                        if (url) props.onOpenImage(url)
                      }}
                    />
                  )}
                </Each>
              </View>
            </If>
            {/*
              正文：`markdown` 是**属性**绑定（只换值，不换元素），
              `options.streaming` 让它只重读「正在写的那一块」—— 这是流式每帧都便宜的关键。
            */}
            <If when={hasText()}>
              <TextView
                // 单个换行要画成换行（桌面端 `.md-p { white-space: pre-wrap }`）：框架会把它并成空格
                markdown={keepSoftBreaks(text())}
                selectable={true}
                options={{ streaming: streaming() }}
                contextMenu={contextItems()}
                onContextMenuSelect={onContextSelect}
                codeBlockActions={codeActions()}
                onCodeBlockAction={openCodeBlock}
                streamingCaret={streaming() ? <StreamingCaret /> : undefined}
                // 读数排版（段落 / 标题 / 代码块 / 表格 / 引用 / 列表）只在 `ui/markdown.ts` 一处给；
                // 品牌底上的正文必须是前景色：TextView 不认父级 class，只能从 root 给
                styles={markdownStyles({
                  size: font('base'),
                  lineRatio: LINE.body,
                  foreground: color(props.mine ? 'primary-foreground' : 'foreground'),
                })}
              />
            </If>
            {/*
             * 折叠态的底部渐隐（桌面端 `.is-collapsed::after { height: 100px }`）：
             * 从透明到气泡同色 —— 裁在行中间太生硬，压一层同色就看得出「后面还有」。
             * 绝对定位 + 不占布局：它只盖在正文上，不把气泡撑高。
             */}
            <If when={collapsed()}>
              <View
                testID={`host-msg-fade-${props.message().id}`}
                style={{
                  position: 'absolute',
                  left: 0,
                  right: 0,
                  bottom: 0,
                  height: COLLAPSE_FADE,
                  backgroundImage: `linear-gradient(to bottom, transparent, transparent, ${color(
                    'primary-fill',
                  )}, ${color('primary-fill')})`,
                }}
              />
            </If>
          </View>
        </If>
        {/*
         * 「显示更多 / 收起」（桌面端 `.message-content-more`）：长正文气泡**下方**右对齐的小按钮。
         *
         * `alignSelf: 'flex-end'` 不能省：气泡列是纵向拉伸的，不写就会被拉成整行宽，
         * 于是「右对齐」变成「贴着气泡左边」。
         */}
        <If when={collapsible()}>
          <View
            testID={`host-msg-more-${props.message().id}`}
            role="button"
            accessibilityLabel={moreOpen() ? copy.collapse : copy.hostShowMore}
            onPress={() => props.onToggleMore?.()}
            hoverStyle={{ backgroundColor: color('accent') }}
            style={{
              alignSelf: 'flex-end',
              flexDirection: 'row',
              alignItems: 'center',
              gap: 3,
              marginTop: 2,
              marginRight: 2,
              paddingHorizontal: 6,
              paddingVertical: 1,
              borderRadius: RADIUS_SM,
            }}
          >
            <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
              {moreOpen() ? copy.collapse : copy.hostShowMore}
            </Text>
            {/* 展开态同一个下箭头转上去（桌面端也是「不另做一个图标」） */}
            <View
              style={{
                transform: [{ rotate: moreOpen() ? '180deg' : '0deg' }],
                transitionProperty: 'transform',
                transitionDuration: DURATION.base,
              }}
            >
              <Icon name="chevron-down" size={12} color={color('muted-foreground')} />
            </View>
          </View>
        </If>
        {/*
         * 动作条（桌面端 `.message-actions`）：时间 + 复制（+ 用户消息的「编辑后重发」），
         * 左边一只**常显**的「已中断」小标。
         *
         * 三条口径：
         * ① 悬停显形只挂在**时间与按钮**那一层 —— 桌面端专门记过这个坑：`opacity` 挂在外层会把
         *    「已中断」一起藏掉，而它是这一轮的结果信息，应该常显；
         * ② 它占位置（与桌面端一样），否则悬停时整条消息会跳一下；
         * ③ 流式期间整条不出现（桌面端 `showActions = !streamingUi`）：正在写的时候没有
         *    「复制这一条」与「编辑后重发」的意义，多一行只是把正文往下推。
         */}
        <If when={!streaming()}>
          <View
            testID={`host-msg-actions-${props.message().id}`}
            style={{
              flexDirection: 'row',
              alignItems: 'center',
              // `marginRight: 'auto'`（小标上）靠它吃掉空余空间，把后面的按钮顶到最右
              justifyContent: 'flex-end',
              gap: 6,
              marginTop: 4,
              marginRight: 4,
            }}
          >
            <If when={interrupted()}>
              <View
                testID={`host-msg-interrupted-${props.message().id}`}
                class="bg-warning-soft"
                tooltip={copy.hostInterruptedHint}
                style={{ marginRight: 'auto', paddingHorizontal: 5, borderRadius: 3 }}
              >
                <Text
                  class="text-warning-strong"
                  style={{ fontSize: font('xs'), lineHeight: 16 }}
                >
                  {copy.hostInterrupted}
                </Text>
              </View>
            </If>
            <View
              testID={`host-msg-actions-hover-${props.message().id}`}
              class="opacity-0 group-hover:opacity-100"
              style={{
                flexDirection: 'row',
                alignItems: 'center',
                gap: 6,
                transitionProperty: 'opacity',
                transitionDuration: DURATION.base,
              }}
            >
              <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
                {timeText()}
              </Text>
              <IconButton
                testID={`host-msg-copy-${props.message().id}`}
                name="copy"
                label={copy.copyMessage}
                size={ACTION_SIZE}
                iconSize={ACTION_ICON}
                tooltip={copy.copyMessage}
                onPress={() => props.onCopyMessage(text())}
              />
              {props.mine ? (
                <IconButton
                  testID={`host-msg-edit-${props.message().id}`}
                  name="edit"
                  label={copy.editMessage}
                  size={ACTION_SIZE}
                  iconSize={ACTION_ICON}
                  tooltip={copy.editMessage}
                  onPress={() => props.onEditMessage(text())}
                />
              ) : null}
            </View>
          </View>
        </If>
      </View>
    </View>
  )
}

/**
 * 思考过程（思考类模型的 `reasoningContent`）—— 形状照桌面端的 `reasoning-block`：
 *
 * - 标题行在主色里（思考中改说「正在思考…」），右边是思考用时与展开箭头；
 * - 正文是次要色 + 左侧一条竖线；流式期间竖线闪动（「还在想」的唯一动态信号）；
 * - **正文还没开始就整段摊开**，正文一到就收成一行标题（点一下再展开）—— 这是桌面端的口径：
 *   思考本来就是「答案之前的那一段」，答案来了就该让位。
 *
 * 折叠态**不放预览行**：思考能有几万字，一行预览既读不出内容，流式里还会每帧跳一下。
 */
function ReasoningBlock(props: {
  text: () => string
  /** 消息 id：只用来挂 `testID`（用例要读标题行 / 箭头的 `opacity` 与位置） */
  id: string
  /** 这一轮还在跑、正文还没开始（标题说「正在思考…」、竖线闪动） */
  thinking: () => boolean
  /** 思考用时（毫秒；`null` = 引擎还没算出来） */
  elapsed: () => number | null
  expanded: () => boolean
  onToggle: () => void
}) {
  /**
   * 竖线的闪动：原生 keyframes（UI 线程逐帧算，不占 JS）。
   *
   * 只在「思考中」跑，退出时停回静止态 —— 否则每一条历史消息都挂着一个恒动的动画。
   * 开着「减少动效」时不动（静态竖线仍然看得见）。
   */
  const pulse = createAnimatedValue(1)
  let blinking = false
  effect(() => {
    if (!props.thinking()) {
      blinking = false
      pulse.set(1)
      return
    }
    if (blinking || reduceMotion()) return
    blinking = true
    void pulse.keyframes(PULSE_KEYFRAMES, { duration: PULSE_MS, iterations: 'infinite' })
  })
  /** 思考正文看不看得到：思考中恒摊开，之后看用户的展开态 */
  const showText = (): boolean => props.thinking() || props.expanded()
  const elapsedText = (): string => {
    const ms = props.elapsed()
    return ms === null ? '' : formatDuration(ms)
  }
  return (
    // 形状照桌面端的 `.reasoning-block`（padding 8/10、圆角 8、**无底色**、下外边距 4 对着气泡）+ `.reasoning-header`
    <View
      testID={`host-msg-reasoning-${props.id}`}
      style={{ paddingHorizontal: 10, paddingVertical: 8, gap: 4, marginBottom: 4 }}
    >
      <View
        testID={`host-msg-reasoning-header-${props.id}`}
        class="group"
        style={{ flexDirection: 'row', alignItems: 'center', gap: 4 }}
        // 思考中不给折叠（那时它就该在屏幕上）
        onPress={props.thinking() ? undefined : props.onToggle}
        activeStyle={props.thinking() ? undefined : { opacity: 0.85 }}
      >
        <Icon name="think" size={14} color={color('primary')} />
        <Text class="text-primary" style={{ fontSize: font('sm'), fontWeight: 500 }}>
          {props.thinking() ? copy.hostReasoningLive : copy.hostReasoning}
        </Text>
        {elapsedText() ? (
          <Text
            class="text-muted-foreground-weak"
            // `marginLeft: 2`：桌面端 `.reasoning-elapsed { margin-left: 2px }`（`gap: 4` 之外再加 2）
            style={{ fontSize: font('xs'), fontWeight: 400, marginLeft: 2 }}
          >
            {elapsedText()}
          </Text>
        ) : null}
        {/*
         * 箭头紧跟标题（不推到行尾）：桌面端的 `.reasoning-header` 就是这样一排左对齐。
         *
         * ⚠️ 显隐**不能按桌面端那个类名反推**：`.collapsed-icon.collapsed` 是「文本**展开**」时加上的
         * （`showReasoning ? 'collapsed' : ''`），所以真实规则与类名相反 ——
         * **展开态常显 `▾`，收起态 `opacity: 0`（悬停标题行才出现 `▸`）**。
         * 桌面端的 `opacity` 没有 transition（只有 `transform` 是 200ms），本端照此只过渡 `transform`。
         */}
        {props.thinking() ? null : (
          <View
            testID={`host-msg-reasoning-arrow-${props.id}`}
            class={props.expanded() ? '' : 'opacity-0 group-hover:opacity-100'}
            style={{
              transform: [{ rotate: props.expanded() ? '0deg' : '-90deg' }],
              transitionProperty: 'transform',
              transitionDuration: DURATION.shape,
            }}
          >
            <Icon name="expand" size={14} color={color('muted-foreground')} />
          </View>
        )}
      </View>
      <If when={showText()}>
        <View style={{ flexDirection: 'row', gap: 8 }}>
          {/*
            桌面端那条竖线：正文在它右边；静止时是次要色的 0.4，思考中换成主色并呼吸
            （颜色与透明度都跟 `thinking` 走，剪掉动画后仍是一条看得见的竖线）。
          */}
          <View
            style={{
              width: 2,
              borderRadius: 2,
              marginVertical: 6,
              backgroundColor: color(props.thinking() ? 'primary' : 'muted-foreground'),
              opacity: props.thinking() ? pulse : 0.4,
            }}
          />
          <View style={{ flex: 1 }}>
            {/*
             * 思考正文：12 / 行高 1.5 / 次要色，**整块 40% 不透明**。
             *
             * 最后一条是思考块最重要的视觉特征：它让读者一眼看出「这是旁注，不是答案」。
             * 桌面端按块（p / h / li）加、代码块例外；本端只能整块加（代码块也变淡）——
             * 记在 12 篇小差异第 1 条。
             */}
            <TextView
              markdown={keepSoftBreaks(props.text())}
              selectable={true}
              // 思考也是逐字到的：不开流式就会看到半截的 `**` / 未闭合的代码块
              options={{ streaming: props.thinking() }}
              streamingCaret={props.thinking() ? <StreamingCaret /> : undefined}
              codeBlockActions={codeActions()}
              styles={markdownStyles({
                size: font('sm'),
                lineRatio: LINE.reasoning,
                foreground: color('muted-foreground'),
                opacity: 0.4,
                // 思考里不铺引用 / 表格底色：一长段旁注里冒出两龃色斑比什么都显眼
                surfaces: false,
              })}
            />
          </View>
        </View>
      </If>
    </View>
  )
}

/**
 * 流式光标（桌面端 `.cursor-blink`：7×20 的主色小方块，1.2s 「亮 → 灭 → 亮」）。
 *
 * 位置交给 `TextView` 的 `streamingCaret`（框架给的口子，跟在最后一块的末尾）——
 * 自己往正文里插字符会让末尾每帧重新排版、还可能跳一下。
 * 减动效时常亮：不闪也仍能表达「还在输出」。
 */
function StreamingCaret() {
  const blink = createAnimatedValue(1)
  let running = false
  effect(() => {
    if (reduceMotion() || running) return
    running = true
    void blink.keyframes(BLINK_KEYFRAMES, { duration: BLINK_MS, iterations: 'infinite' })
  })
  return (
    <View
      testID="host-streaming-caret"
      style={{
        width: 7,
        height: 20,
        borderRadius: 1,
        marginLeft: 2,
        backgroundColor: color('primary'),
        opacity: blink,
      }}
    />
  )
}

/**
 * 气泡里的一张图（桌面端 `.message-image`：等比、高不过 210、最小宽 80、圆角 8、1px 描边）。
 *
 * 本端直传 `data:` URL（Rust 从库里把附件读出来，见 `HostStore.ensureAttachmentUrl`）；
 * 还没拉到时给一块占位，不把空白丢给用户。
 *
 * **不写宽高**：`<Image>` 在不被拉满的容器里按原图尺寸排（`src/dev/ui-probe` 钉着这条），
 * 所以「按原比例 + 高不过 210」就是桌面端那套规则本身，不必先拿到原图像素。
 * `{cond ? … : …}` 写在 JSX 里而不是组件体的 `if`：组件体只跑一次，早返回会把分支冻在第一次的取值上。
 */
function MessageImage(props: { url: string | null; onPress?: () => void }) {
  return (
    <View
      onPress={props.url ? props.onPress : undefined}
      activeStyle={props.url ? { opacity: 0.88 } : undefined}
      style={{ minWidth: IMAGE_MIN_WIDTH }}
    >
      {props.url ? (
        <Image
          testID="host-message-image"
          src={props.url}
          /* 桌面端图片加载完淡入 0.3s（`md-image-appear`）：直接砸出来太硬 */
          fadeDuration={300}
          style={{
            minWidth: IMAGE_MIN_WIDTH,
            maxHeight: IMAGE_MAX_HEIGHT,
            maxWidth: '100%',
            borderRadius: RADIUS_MD,
            borderWidth: 1,
            borderColor: color('border'),
            // `contain`：桌面端就是它 —— 留白比裁切好（截图裁掉一半就当不成证据）
            objectFit: 'contain',
          }}
        />
      ) : (
        <View
          class="bg-muted"
          style={{
            width: IMAGE_MIN_WIDTH,
            height: IMAGE_MIN_WIDTH,
            borderRadius: RADIUS_MD,
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
            {copy.hostImageUnavailable}
          </Text>
        </View>
      )}
    </View>
  )
}

/**
 * 图片预览（全屏对话框）：168pt 缩略只能看个大概，报错堆栈 / 截图要看得清。
 *
 * 画布固定上限 + `objectFit: contain`：不裁切、不放大到模糊（本端拿不到图片的原始像素尺寸，
 * 与其猜一个比例，不如等比装进一块固定的画布）。
 */
function ImageViewer(props: { url: () => string | null; onClose: () => void }) {
  return (
    <Dialog
      testID="host-image-viewer"
      open={props.url() !== null}
      onOpenChange={(event) => {
        if (!event.open) props.onClose()
      }}
      backdropClass="bg-black/60"
      /* 同 `CodeViewer`：popup 默认贴顶，铺满 + 居中才是桌面端那种「全屏看大图」 */
      style={{ flex: 1, alignItems: 'center', justifyContent: 'center' }}
    >
      <View style={{ gap: 8, alignItems: 'center' }}>
        {props.url() ? (
          <Image
            src={props.url()!}
            style={{
              width: VIEWER_WIDTH,
              height: VIEWER_HEIGHT,
              borderRadius: RADIUS,
              objectFit: 'contain',
            }}
          />
        ) : null}
        <Button label={copy.hostImageClose} size="sm" variant="secondary" onPress={props.onClose} />
      </View>
    </Dialog>
  )
}

/**
 * 代码块全屏（桌面端 `.code-block-fullscreen-layer`）：**重画**一遍，而不是把树上那块「提升」上来。
 *
 * 为什么不提升：nsh 的 `position: fixed` 是相对 root view 布局，元素位置得重排；
 * 而重画只是多一次 `TextView` 解析，语法高亮仍然是框架给的
 * （自己画就得自己实现高亮 —— 那是 19 A3 说的另一件事）。
 */
function CodeViewer() {
  const target = (): { language: string | null; code: string } | null => codeViewer()
  return (
    <Dialog
      testID="host-code-viewer"
      open={target() !== null}
      onOpenChange={(event) => {
        if (!event.open) codeViewer.set(null)
      }}
      backdropClass="bg-black/60"
      /* popup 默认是贴顶的 sheet 布局（`animation: "slide"`）：铺满窗口 + 居中，
         才是桌面端那种「全屏层」而不是一条从顶上拉下来的面板 */
      style={{ flex: 1, alignItems: 'center', justifyContent: 'center' }}
    >
      <View
        class="bg-background"
        style={{
          width: VIEWER_WIDTH,
          height: VIEWER_HEIGHT + 100,
          borderRadius: RADIUS,
          overflow: 'hidden',
        }}
      >
        {/* 头栅：语言标 + 关闭（桌面端全屏层顶那条，只是那里还有查找框） */}
        <View
          style={{
            flexDirection: 'row',
            alignItems: 'center',
            paddingHorizontal: 12,
            paddingVertical: 8,
            borderBottomWidth: 1,
            borderBottomColor: color('border'),
          }}
        >
          <Text class="text-muted-foreground" style={{ fontSize: font('sm'), fontWeight: 600 }}>
            {target()?.language ?? copy.codeFullscreen}
          </Text>
          <View style={{ flex: 1 }} />
          <IconButton
            testID="host-code-viewer-close"
            name="close"
            label={copy.windowClose}
            size={28}
            onPress={() => codeViewer.set(null)}
          />
        </View>
        <Scroll class="flex-1" testID="host-code-viewer-body">
          <View style={{ padding: 12 }}>
            <TextView
              markdown={fenced(target()?.code ?? '', target()?.language ?? undefined)}
              selectable={true}
              styles={markdownStyles({
                size: font('base'),
                lineRatio: LINE.body,
                foreground: color('foreground'),
              })}
            />
          </View>
        </Scroll>
      </View>
    </Dialog>
  )
}

/**
 * 系统消息（压缩产生的上下文摘要）：标签 + 正文，左对齐一张窄卡。
 *
 * 压缩产物**折叠**：正文压缩的产物可达数万字符，铺在列表里既没必要也会拖垮渲染
 * （桌面端同样是「一条紧凑提示条 + 点开看全文」）。判据是 `role:'summary'`，不是正文前缀
 * —— core 写的摘要没有 `[上下文摘要]` 那种前缀。
 */
function SystemRow(props: {
  message: () => MessageDTO
  expanded: () => boolean
  onToggle: () => void
  /** 复制全文（菜单里那颗；与气泡动作条同一个出口） */
  onCopy: (text: string) => void
  /** 转移到新对话（只对摘要卡有意义） */
  onTransfer: () => void
}) {
  const label = (): { tag: string; preview: string } => systemLabel(props.message())
  const summary = (): { tag: string; meta: string | null } | null =>
    (props.message() as HostMessageDTO).summary ? summaryView(props.message()) : null

  /**
   * 右键菜单（桌面端摘要消息也有「复制 / 转移到新对话」）：
   * 左键仍然是展开 / 收起，右键才是菜单 —— 两条入口互不吞。
   */
  const actions = (): readonly MenuAction[] => [
    { label: copy.copyMessage, onSelect: () => props.onCopy(props.message().text) },
    { label: copy.hostSummaryTransfer, onSelect: () => props.onTransfer() },
  ]

  const card = (
    <View
      class="bg-card"
      onPress={summary() ? props.onToggle : undefined}
      activeStyle={summary() ? { opacity: 0.9 } : undefined}
      style={{
        maxWidth: BUBBLE_MAX_WIDTH,
        paddingHorizontal: 12,
        paddingVertical: 8,
        gap: 4,
        borderWidth: 1,
        borderColor: color('border'),
        borderRadius: RADIUS + 4,
      }}
    >
      <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
        {summary()?.tag ?? label().tag}
      </Text>
      {summary()?.meta ? (
        <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
          {summary()?.meta ?? ''}
        </Text>
      ) : null}
      {/* 折叠态只给一行预览：全文要用户自己点开（与工具卡同一套展开态） */}
      {summary() && !props.expanded() ? (
        <Text class="text-muted-foreground" style={{ fontSize: font('md'), numberOfLines: 1 }}>
          {label().preview}
        </Text>
      ) : (
        <TextView
          markdown={keepSoftBreaks(props.message().text)}
          selectable={true}
          codeBlockActions={codeActions()}
          styles={markdownStyles({
            size: font('md'),
            lineRatio: LINE.body,
            foreground: color('foreground'),
          })}
        />
      )}
      {summary() ? (
        <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
          {props.expanded() ? copy.collapse : copy.expand}
        </Text>
      ) : null}
    </View>
  )

  // 摘要卡才给右键菜单（普通系统提示没有“可搬的东西”）
  return summary() ? (
    <ContextMenu
      testID={`host-summary-menu-${props.message().id}`}
      trigger={card}
      actions={actions}
    />
  ) : (
    card
  )
}

/**
 * 工具卡状态点（桌面端 `.tool-call-point`，8×8）：成功绿圆 / 失败红**方** / 进行中琥珀脉冲。
 *
 * 为什么不用 `check` / `close` 图标：工具调用很密，一行一个 13pt 的 `✓` / `✕` 会显得重复；
 * 8pt 的圆点足够表达「成 / 败 / 进行中」且不抢空间。
 * `marginTop: -2` 是桌面端的 `translateY(-2px)`：让圆点的视觉中心对齐文字基线。
 */
function StatusDot(props: { status: 'ok' | 'error'; pending: boolean; testID?: string }) {
  const tint = (): string =>
    props.status === 'error'
      ? color('destructive')
      : props.pending
        ? color('warning')
        : // 8pt 的小点上要用**亮**绿（桌面端 `--color-success #0fcd55`），
          // 墨绿 `success` 是「文字档」，在这个尺寸上会显成脏点
          color('success-bright')
  return (
    <View
      testID={props.testID}
      style={{
        width: STATUS_DOT,
        height: STATUS_DOT,
        borderRadius: props.status === 'error' ? 2 : STATUS_DOT / 2,
        backgroundColor: tint(),
        marginTop: -2,
        // 「还在跑」的唯一动态信号：与桌面端同一个 `pulse 1s`（原生动画，不占 JS）
        ...(props.pending && !reduceMotion()
          ? { animationName: 'pulse' as const, animationDuration: 1000, animationIterationCount: 'infinite' as const }
          : {}),
      }}
    />
  )
}

/**
 * 单条工具调用（桌面端 `.tool-call-message`）：**一行、无框、无底色**的聚合行，
 * 悬停才给一层 `accent` 底。展开后正文单独占一块（`.tool-call-expand-view`）。
 *
 * 方向性的一条：以前这里是一张浅黄卡片（`bg-tool`）。连做 10 次工具调用时，
 * 屏幕上就是一叠黄块（本端）对 10 行灰字（桌面端）—— 视觉噪音差一个量级。
 * `tool` token 保留（老版「整条 role=tool 气泡」的语义），但折叠行**不用它**。
 */
function ToolCard(props: {
  message: () => MessageDTO
  expanded: () => boolean
  onToggle: () => void
}) {
  const view = () => toolView(props.message())
  return (
    <View style={{ gap: 2 }}>
      <View
        testID={`host-tool-${props.message().id}`}
        role="button"
        accessibilityLabel={view().name ?? copy.toolFallbackName}
        hoverStyle={{ backgroundColor: color('accent') }}
        onPress={props.onToggle}
        style={{
          flexDirection: 'row',
          alignItems: 'center',
          gap: 8,
          paddingHorizontal: 12,
          // 桌面端 `padding: 3px 12px`：折叠行只有一行字，不需要上下呼吸
          paddingVertical: 3,
          borderRadius: RADIUS_SM,
          // `fit-content` 语义：不写 alignSelf 就会被拉成整行宽，悬停底会横跨整屏
          alignSelf: 'flex-start',
          maxWidth: '95%',
        }}
      >
        <StatusDot
          status={view().status}
          pending={view().deferred}
          testID={`host-tool-status-${props.message().id}`}
        />
        {/* 三段文字（桌面端的层次）：工具名 11 次要 / 入参摘要 10 次要 / 规模 11 三级 */}
        <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
          {view().name ?? copy.toolFallbackName}
        </Text>
        {view().args ? (
          <Text
            class="text-muted-foreground"
            style={{ fontSize: font('2xs'), numberOfLines: 1, flexShrink: 1 }}
          >
            {view().args}
          </Text>
        ) : null}
        {view().size ? (
          <Text class="text-muted-foreground-weak" style={{ fontSize: font('xs') }}>
            {view().size}
          </Text>
        ) : null}
        {/* 展开态：箭头转 180°（桌面端工具组同形；单卡桌面上没有它，留着是为了可发现性） */}
        <View
          style={{
            transform: [{ rotate: props.expanded() ? '180deg' : '0deg' }],
            transitionProperty: 'transform',
            transitionDuration: DURATION.shape,
          }}
        >
          <Icon name="chevron-down" size={12} color={color('muted-foreground-weak')} />
        </View>
      </View>
      <If when={props.expanded()}>
        <View
          class="bg-accent"
          style={{
            marginTop: 4,
            // 桌面端 `.tool-call-expand-view { padding: 7px 12px; margin: 4px 25px }`
            marginLeft: 25,
            paddingHorizontal: 12,
            paddingVertical: 7,
            borderRadius: RADIUS_SM,
            maxWidth: '95%',
          }}
        >
          <ToolDetail message={props.message} />
        </View>
      </If>
    </View>
  )
}

/**
 * 展开区。
 *
 * 三种「没东西」必须分开说：`deferred` 是「马上补」、`omitted` 是「按档位不下发」，
 * 都没有才是「这次调用没有输出」。
 */
function ToolDetail(props: { message: () => MessageDTO }) {
  const view = () => toolView(props.message())
  /**
   * 改文件的工具：展开后先看「改了哪几行」。
   *
   * 有 diff 时**不再画入参 JSON**：同一份 old/new 摆两遍只会互相挤（JSON 里还全是被转义的
   * `\n`），而路径与改动规模已经在折叠态那一行里。
   */
  const diff = (): ToolDiff | null => toolDiff(view().name ?? undefined, toolInputOf(props.message()))
  /** 这张卡的清单项（只有 `todo_write` 的入参里有）：空数组 = 不是清单工具，走通用形态。 */
  const todos = (): readonly TodoItem[] => todoItems(toolInputOf(props.message()))
  /** 展开区里的文本（入参 JSON / 输出）走同一套 Markdown 排版：等宽 13 + 深色代码块底。 */
  const textStyles = (): ReturnType<typeof markdownStyles> =>
    markdownStyles({ size: font('sm'), lineRatio: LINE.reasoning, foreground: color('foreground') })
  return (
    <View style={{ gap: 8 }}>
      {view().deferred ? (
        <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
          {copy.toolDeferred}
        </Text>
      ) : null}
      {diff() ? <ToolDiffBlock diff={diff()!} /> : todos().length > 0 ? (
        // 清单工具：展开就是一张勾选清单（引擎 `todos[]` 的直接投影，不重拼文本）
        <TodoList items={todos()} />
      ) : view().argsFull ? (
        <View style={{ gap: 4 }}>
          <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
            {copy.toolArgsTitle}
          </Text>
          <TextView
            markdown={fenced(view().argsFull!)}
            selectable={true}
            codeBlockLanguageLabel={false}
            codeBlockActions={codeActions()}
            styles={textStyles()}
          />
        </View>
      ) : null}
      {view().omitted ? (
        <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
          {copy.toolOmittedDetail}
        </Text>
      ) : null}
      {!view().omitted && props.message().text.trim() ? (
        <View style={{ gap: 4 }}>
          {todos().length > 0 ? (
            // 清单工具的听到的是引擎的一句回执（「已更新 3 项任务」）：套代码块会占掉
            // 半张卡的高度，而它本来就只是一句话（清单本身已经说清了改了什么）
            <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
              {props.message().text.trim()}
            </Text>
          ) : (
            <>
              <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
                {`${copy.toolOutputTitle}${view().meta ? ` · ${view().meta}` : ''}`}
              </Text>
              {hasAnsi(props.message().text) ? (
                // 命令输出带色（B9）：走 ANSI 渲染（外壳与代码块共用 `codeBlockSurface`）；
                // 没有转义的一律仍是 `TextView` —— 代码块动作 / 语言标签 / 选中都照旧
                <AnsiText
                  testID={`host-ansi-${props.message().id}`}
                  text={props.message().text}
                />
              ) : (
                <TextView
                  markdown={fenced(props.message().text)}
                  selectable={true}
                  codeBlockLanguageLabel={false}
                  codeBlockActions={codeActions()}
                  styles={textStyles()}
                />
              )}
            </>
          )}
        </View>
      ) : null}
      {!view().omitted && !props.message().text.trim() && !view().deferred ? (
        <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
          {copy.toolNoOutput}
        </Text>
      ) : null}
    </View>
  )
}

/**
 * `todo_write` 的一项（引擎 `todos[]` 里的形状）。
 *
 * 状态只认三档：认不出的值一律算 `pending` —— 编一个「已完成」比不显示更糟。
 */
interface TodoItem {
  content: string
  status: 'pending' | 'in_progress' | 'completed'
}

/** 入参 → 清单项（`unknown` → 结构化只在这里做一次）。 */
function todoItems(input: unknown): readonly TodoItem[] {
  const todos = (input as { todos?: unknown } | null)?.todos
  if (!Array.isArray(todos)) return []
  return todos.flatMap((item) => {
    const rec = item as { content?: unknown; status?: unknown } | null
    if (typeof rec?.content !== 'string') return []
    const status =
      rec.status === 'completed' || rec.status === 'in_progress' ? rec.status : 'pending'
    return [{ content: rec.content, status }]
  })
}

/**
 * 清单一张卡：状态点 + 文本。
 *
 * 三档靠**形状**区分而不只靠颜色（同工具状态点那条纪律）：完成是勾、进行中是实心圆、
 * 待办是空心圆；完成项再加删除线 —— 色弱用户也分得开。
 */
function TodoList(props: { items: readonly TodoItem[] }) {
  return (
    <View testID="host-tool-todos" style={{ gap: 4 }}>
      {props.items.map((item) => (
        <View style={{ flexDirection: 'row', alignItems: 'flex-start', gap: 6 }}>
          <View style={{ marginTop: 4 }}>
            {item.status === 'completed' ? (
              <Icon name="check" size={11} color={color('primary')} />
            ) : (
              <View
                style={{
                  width: 8,
                  height: 8,
                  borderRadius: 4,
                  // 进行中：实心；待办：空心描边
                  borderWidth: item.status === 'in_progress' ? 0 : 1,
                  borderColor: color('muted-foreground'),
                  backgroundColor:
                    item.status === 'in_progress' ? color('primary') : 'transparent',
                }}
              />
            )}
          </View>
          <Text
            class={item.status === 'completed' ? 'text-muted-foreground' : 'text-foreground'}
            style={{
              fontSize: font('sm'),
              flexShrink: 1,
              textDecorationLine: item.status === 'completed' ? 'line-through' : 'none',
            }}
          >
            {item.content}
          </Text>
        </View>
      ))}
    </View>
  )
}

/**
 * 工具卡的 diff 块（`edit_file` / `write_file`，见 `domain/tool-diff.ts`）。
 *
 * 单栏 unified：一行一条，增 / 删各一档底色，行号取「改完之后」的那侧
 * （删除行没有新行号，就用旧行号 —— 两列挤在卡片宽度里会更难读）。
 */
function ToolDiffBlock(props: { diff: ToolDiff }) {
  return (
    <View style={{ gap: 6 }}>
      <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
        {props.diff.path ? `${copy.toolDiffTitle} · ${props.diff.path}` : copy.toolDiffTitle}
      </Text>
      {props.diff.hunks.map((hunk, index) => (
        <View style={{ gap: 2 }}>
          {props.diff.hunks.length > 1 ? (
            <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
              {copy.toolDiffHunk(index + 1, props.diff.hunks.length, hunk.added, hunk.removed)}
            </Text>
          ) : null}
          <DiffHunkView hunk={hunk} />
        </View>
      ))}
      <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
        {copy.toolDiffLineHint}
      </Text>
    </View>
  )
}

/** 一块改动：行逐条画，超上限只画头部并如实说还有多少行。 */
function DiffHunkView(props: { hunk: DiffHunk }) {
  const shown = (): readonly DiffLine[] => props.hunk.lines.slice(0, DIFF_MAX_LINES)
  const hidden = (): number => Math.max(props.hunk.lines.length - DIFF_MAX_LINES, 0)
  return (
    <View class="bg-card" style={{ borderRadius: RADIUS, paddingVertical: 4 }}>
      {shown().map((line) => (
        <DiffRow line={line} />
      ))}
      {hidden() > 0 ? (
        <Text class="text-muted-foreground" style={{ fontSize: font('xs'), paddingHorizontal: 6, paddingTop: 2 }}>
          {copy.toolDiffMore(hidden())}
        </Text>
      ) : null}
    </View>
  )
}

/** 一行：行号 | 符号 + 正文（等宽，空行也占一行的高度）。 */
function DiffRow(props: { line: DiffLine }) {
  const sign = (): string => (props.line.kind === 'add' ? '+' : props.line.kind === 'del' ? '-' : ' ')
  const band = (): string =>
    props.line.kind === 'add' ? 'bg-diff-add' : props.line.kind === 'del' ? 'bg-diff-del' : 'bg-transparent'
  const tone = (): string =>
    props.line.kind === 'add'
      ? 'text-success'
      : props.line.kind === 'del'
        ? 'text-destructive'
        : 'text-foreground'
  const number = (): string => String(props.line.newLine ?? props.line.oldLine ?? '')
  return (
    <View class={band()} style={{ flexDirection: 'row', gap: 6, paddingHorizontal: 6 }}>
      <Text
        class="text-muted-foreground"
        style={{ fontSize: font('xs'), fontFamily: MONO_FONT, minWidth: 18, textAlign: 'right' }}
      >
        {number()}
      </Text>
      <Text class={tone()} style={{ fontSize: font('sm'), fontFamily: MONO_FONT, flex: 1 }}>
        {`${sign()}${props.line.text || ' '}`}
      </Text>
    </View>
  )
}

/** 连续工具调用（桌面端 `.tool-group`）：组头一行（标签 + 工具名预览 + 规模 + 箭头），展开后成员各一条。 */
function ToolGroup(props: {
  messages: () => readonly MessageDTO[]
  expanded: () => boolean
  onToggle: () => void
  isExpanded: (key: string) => boolean
  onToggleMessage: (key: string) => void
}) {
  const view = () => toolGroupView(props.messages())
  return (
    // 桌面端 `.tool-group { margin: 2px 8px 2px 28px; width: 93% }`（左缘 28 由行内距 + 8 已经给到）
    <View style={{ gap: 2, maxWidth: '93%' }}>
      <View
        testID="host-tool-group"
        role="button"
        accessibilityLabel={view().label}
        onPress={props.onToggle}
        hoverStyle={{ backgroundColor: color('accent') }}
        style={{
          flexDirection: 'row',
          alignItems: 'center',
          gap: 8,
          paddingHorizontal: 10,
          paddingVertical: 4,
          borderRadius: RADIUS_MD,
          alignSelf: 'flex-start',
          maxWidth: '82%',
        }}
      >
        <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
          {view().label}
          {view().size ? ` · ${view().size}` : ''}
        </Text>
        {/* 工具名预览：10pt 等宽、`accent` 底、圆角 5、内距 `1 6`（桌面端 `&__tools`） */}
        {view().names ? (
          <Text
            class="text-muted-foreground-weak"
            style={{
              fontFamily: MONO_FONT,
              fontSize: font('2xs'),
              backgroundColor: color('accent'),
              borderRadius: 5,
              paddingHorizontal: 6,
              paddingVertical: 1,
              numberOfLines: 1,
              maxWidth: 280,
              flexShrink: 1,
            }}
          >
            {view().names}
          </Text>
        ) : null}
        <View
          style={{
            transform: [{ rotate: props.expanded() ? '180deg' : '0deg' }],
            transitionProperty: 'transform',
            transitionDuration: DURATION.shape,
          }}
        >
          <Icon name="chevron-down" size={12} color={color('muted-foreground-weak')} />
        </View>
      </View>
      <If when={props.expanded()}>
        {/* 组体：`gap: 2` + 左边 1px 竖线（桌面端 `&__body`）；组内卡片去掉左外边距 */}
        <View style={{ marginTop: 2, gap: 2, borderLeftWidth: 1, borderLeftColor: color('border') }}>
          <Each of={props.messages()} key={(message) => message.id}>
            {(message) => (
              <ToolCard
                message={message}
                expanded={() => props.isExpanded(message().id)}
                onToggle={() => props.onToggleMessage(message().id)}
              />
            )}
          </Each>
        </View>
      </If>
    </View>
  )
}
