// 本机模式的消息流：与桌面端同形 —— 用户的右对齐品牌气泡、助手的左侧灰气泡、工具卡（浅黄、可展开）。
//
// 行模型不在这里：切行（连续工具合成一组、空正文不占行）在 `domain/message-rows.ts`，
// 与客端会话页共用同一套判据 —— 这里只负责摆控件。
//
// 两条 `List` 纪律（与客端会话页一致，别改成"顺手"写法）：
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
  Text,
  View,
  createAnimatedValue,
  effect,
  reduceMotion,
  signal,
  untracked,
} from 'nsh'
import type { ListRef } from 'nsh'
import { Dialog, TextView } from 'nsh/base'
import { formatDuration } from '../../copied/time'
import { copy } from '../../domain/copy'
import { fenced } from '../../domain/markdown'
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
  reasoningElapsedOf,
  reasoningOf,
  summaryView,
} from '../../domain/host-messages'
import { toolDiff, type DiffHunk, type DiffLine, type ToolDiff } from '../../domain/tool-diff'
import type { MessageDTO } from '../../shared/remote/index'
import type { HostMessageDTO } from '../../domain/host-messages'
import type { HostStore } from '../../state/host'
import { Button, EmptyState, Icon } from '../../ui'
import { PULSE_KEYFRAMES, PULSE_MS } from '../../ui/motion'
import { MONO_FONT, RADIUS, color } from '../../ui/tokens'

/** 单条气泡的最大宽度：一行正文在 1280 上不读到串行（桌面端是 90% 且列表封顶）。 */
const BUBBLE_MAX_WIDTH = 660

/** diff 的展示上限：它是逐行 `Text`，几千行会把单元格撑爆（省略的总是尾部）。 */
const DIFF_MAX_LINES = 200

/** 气泡里图片的边长（正方形缩略：原图比例在点开前不重要，一排整齐更好读）。 */
const IMAGE_SIDE = 168

/**
 * 「贴底」判据（点）：与 `List` 的跟随阈值同一档。
 *
 * 差这么多以内就算用户在看最新 —— 不要求像素级贴底，否则流式期间会反复在「贴底 / 不贴底」之间抖。
 */
const NEAR_BOTTOM = 80

/**
 * 「回到最新」那一条的**恒定**高度：出现 / 消失不改列表视口 ——
 * 否则用户刚往上滚一点，视口就被挤矮，正在读的那行跟着跳。
 */
const JUMP_BAR_HEIGHT = 32

/** 图片预览的画布上限（窗口最小 1000×600，还要留出对话框的边距）。 */
const VIEWER_WIDTH = 840
const VIEWER_HEIGHT = 520

/** 代码块的复制动作：内置 `copy`（复制后自己显示一会儿对勾），文案走 `copy`。 */
const CODE_ACTIONS = [{ id: 'copy', label: copy.copyCode }]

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

  const rows = (): ChatRow[] => buildRows(toMessageDTOs(store.messages()))

  // 换会话：不管上一段读到哪儿，都从最新一条开始看
  effect(() => {
    const id = store.current()?.id ?? null
    if (!id || id === lastSession) return
    lastSession = id
    atBottom.set(true)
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
    <View class="flex-1">
      <List
        class="flex-1"
        testID="host-messages"
        ref={(node) => {
          list = node
        }}
        each={rows()}
        keyExtractor={(row) => row.key}
        contentStyle={{ paddingVertical: 12 }}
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
        }}
        empty={<EmptyState title={copy.hostNoMessages} hint={copy.hostEmptyHint} />}
        footer={() =>
          store.working() ? (
            <View style={{ paddingHorizontal: 20, paddingVertical: 6 }}>
              <Text class="text-primary" style={{ fontSize: 12 }}>
                {copy.hostWorking}
              </Text>
            </View>
          ) : (
            <View />
          )
        }
        children={(row) => (
          <Row
            row={row}
            isExpanded={props.isExpanded}
            onToggle={props.onToggle}
            jumpId={() => store.jump()?.messageId ?? null}
            imageUrl={(ref) => store.attachmentUrl(ref)}
            onCopyMessage={copyMessage}
            onEditMessage={editMessage}
            onOpenImage={(url) => viewer.set(url)}
          />
        )}
      />
      {/* 恒定高度：出现 / 消失不改列表视口（否则正在读的那行会被顶走） */}
      <View style={{ height: JUMP_BAR_HEIGHT, alignItems: 'center', justifyContent: 'center' }}>
        {atBottom() ? null : (
          <Button
            testID="host-jump-latest"
            label={copy.hostJumpLatest}
            size="sm"
            variant="secondary"
            onPress={() => list?.scrollToEnd({ animated: true })}
          />
        )}
      </View>
      <ImageViewer url={() => viewer()} onClose={() => viewer.set(null)} />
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

  return (
    <View class={jumped() ? 'bg-accent' : 'bg-transparent'} style={{ paddingHorizontal: 20, paddingVertical: 5 }}>
      {isTool() && message() ? (
        <ToolCard
          message={() => message()!}
          expanded={() => props.isExpanded(key())}
          onToggle={() => props.onToggle(key())}
        />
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
        />
      ) : null}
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
}) {
  const text = (): string => props.message().text
  const images = (): readonly string[] => imagesOf(props.message())
  const reasoning = (): string => reasoningOf(props.message())
  const streaming = (): boolean => (props.message() as HostMessageDTO).streaming === true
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

  return (
    <View style={{ flexDirection: 'row', justifyContent: props.mine ? 'flex-end' : 'flex-start' }}>
      <View style={{ maxWidth: BUBBLE_MAX_WIDTH, gap: 6 }}>
        {/*
          思考块在气泡**外面**（与桌面端同形：灰泡只装正文，思考是它上面的一段旁注）。
          `<If when>` 而不是 `{cond ? … : null}`：后者每帧重算就是每帧整块重插，
          而流式期间 `reasoning()` 每 33ms 变一次 —— 重插会把 `TextView` 每次从头解析。
        */}
        <If when={reasoning()}>
          <ReasoningBlock
            text={reasoning}
            thinking={thinking}
            elapsed={() => reasoningElapsedOf(props.message())}
            expanded={props.reasoningExpanded}
            onToggle={props.onToggleReasoning}
          />
        </If>
        <If when={hasBubble()}>
          <View
            class={props.mine ? 'bg-primary' : 'bg-muted'}
            style={{
              paddingHorizontal: 12,
              paddingVertical: 8,
              gap: 6,
              borderRadius: RADIUS + 4,
              borderTopLeftRadius: props.mine ? RADIUS + 4 : 4,
              borderTopRightRadius: props.mine ? 4 : RADIUS + 4,
            }}
          >
            <If when={images().length > 0}>
              <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>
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
                markdown={text()}
                selectable={true}
                options={{ streaming: streaming() }}
                contextMenu={contextItems()}
                onContextMenuSelect={onContextSelect}
                codeBlockActions={CODE_ACTIONS}
                // 品牌底上的正文必须是前景色：TextView 不认父级 class，只能从 root 分段给
                styles={{ root: { fontSize: 14, color: color(props.mine ? 'primary-foreground' : 'foreground') } }}
              />
            </If>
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
    // 形状照桌面端的 `.reasoning-block`（padding 8/10、圆角 8、**无底色**）+ `.reasoning-header`
    <View style={{ paddingHorizontal: 10, paddingVertical: 8, gap: 4 }}>
      <View
        style={{ flexDirection: 'row', alignItems: 'center', gap: 4 }}
        // 思考中不给折叠（那时它就该在屏幕上）
        onPress={props.thinking() ? undefined : props.onToggle}
        activeStyle={props.thinking() ? undefined : { opacity: 0.85 }}
      >
        <Icon name="think" size={14} color={color('primary')} />
        <Text class="text-primary" style={{ fontSize: 12, fontWeight: 500 }}>
          {props.thinking() ? copy.hostReasoningLive : copy.hostReasoning}
        </Text>
        {elapsedText() ? (
          <Text class="text-muted-foreground" style={{ fontSize: 11, fontWeight: 400 }}>
            {elapsedText()}
          </Text>
        ) : null}
        {/* 箭头紧跟标题（不推到行尾）：桌面端的 `.reasoning-header` 就是这样一排左对齐 */}
        {props.thinking() ? null : (
          <View style={{ transform: [{ rotate: props.expanded() ? '0deg' : '-90deg' }] }}>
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
            <TextView
              markdown={props.text()}
              selectable={true}
              // 思考也是逐字到的：不开流式就会看到半截的 `**` / 未闭合的代码块
              options={{ streaming: props.thinking() }}
              codeBlockActions={CODE_ACTIONS}
              styles={{ root: { fontSize: 12, lineHeight: 18, color: color('muted-foreground') } }}
            />
          </View>
        </View>
      </If>
    </View>
  )
}

/**
 * 气泡里的一张图。
 *
 * 本端没有桌面端的自定义协议，历史图只能由 Rust 读出 `data:` URL（见 `HostStore.ensureAttachmentUrl`）；
 * 还没拉到时给一块占位，不把空白丢给用户。
 * `{cond ? … : …}` 写在 JSX 里而不是组件体的 `if`：组件体只跑一次，早返回会把分支冻在第一次的取值上。
 */
function MessageImage(props: { url: string | null; onPress?: () => void }) {
  return (
    <View
      style={{ width: IMAGE_SIDE, height: IMAGE_SIDE }}
      onPress={props.url ? props.onPress : undefined}
      activeStyle={props.url ? { opacity: 0.88 } : undefined}
    >
      {props.url ? (
        <Image
          testID="host-message-image"
          src={props.url}
          style={{ width: IMAGE_SIDE, height: IMAGE_SIDE, borderRadius: RADIUS }}
        />
      ) : (
        <View
          class="bg-muted"
          style={{
            width: IMAGE_SIDE,
            height: IMAGE_SIDE,
            borderRadius: RADIUS,
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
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
}) {
  const label = (): { tag: string; preview: string } => systemLabel(props.message())
  const summary = (): { tag: string; meta: string | null } | null =>
    (props.message() as HostMessageDTO).summary ? summaryView(props.message()) : null
  return (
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
      <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
        {summary()?.tag ?? label().tag}
      </Text>
      {summary()?.meta ? (
        <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
          {summary()?.meta ?? ''}
        </Text>
      ) : null}
      {/* 折叠态只给一行预览：全文要用户自己点开（与工具卡同一套展开态） */}
      {summary() && !props.expanded() ? (
        <Text class="text-muted-foreground" style={{ fontSize: 13, numberOfLines: 1 }}>
          {label().preview}
        </Text>
      ) : (
        <TextView
          markdown={props.message().text}
          selectable={true}
          codeBlockActions={CODE_ACTIONS}
          styles={{ root: { fontSize: 13 } }}
        />
      )}
      {summary() ? (
        <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
          {props.expanded() ? copy.collapse : copy.expand}
        </Text>
      ) : null}
    </View>
  )
}

/** 单条工具调用：折叠态只有「名字 + 入参摘要 + 规模」，点开才渲染入参详情与输出。 */
function ToolCard(props: {
  message: () => MessageDTO
  expanded: () => boolean
  onToggle: () => void
  /** 嵌在工具组里：底色换成卡片色，不然黄底套黄底看不出边界。 */
  nested?: boolean
}) {
  const view = () => toolView(props.message())
  return (
    <View
      class={props.nested ? 'bg-card' : 'bg-tool'}
      onPress={props.onToggle}
      style={{ paddingHorizontal: 10, paddingVertical: 8, gap: 4, borderRadius: RADIUS }}
      activeStyle={{ opacity: 0.9 }}
    >
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
        <Icon
          name={view().status === 'ok' ? 'check' : 'close'}
          size={13}
          color={view().status === 'ok' ? color('success') : color('destructive')}
        />
        <Text class="text-foreground" style={{ fontSize: 13, fontWeight: 600 }}>
          {view().name ?? copy.toolFallbackName}
        </Text>
        {view().size ? (
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {view().size}
          </Text>
        ) : null}
        <View style={{ flex: 1 }} />
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {props.expanded() ? copy.collapse : copy.expand}
        </Text>
      </View>
      {view().args && !props.expanded() ? (
        <Text class="text-muted-foreground" style={{ fontSize: 12, numberOfLines: 1 }}>
          {view().args}
        </Text>
      ) : null}
      {props.expanded() ? <ToolDetail message={props.message} /> : null}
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
  return (
    <View style={{ gap: 8 }}>
      {view().deferred ? (
        <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
          {copy.toolDeferred}
        </Text>
      ) : null}
      {diff() ? <ToolDiffBlock diff={diff()!} /> : view().argsFull ? (
        <View style={{ gap: 4 }}>
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {copy.toolArgsTitle}
          </Text>
          <TextView
            markdown={fenced(view().argsFull!)}
            selectable={true}
            codeBlockLanguageLabel={false}
            codeBlockActions={CODE_ACTIONS}
          />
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
          <TextView
            markdown={fenced(props.message().text)}
            selectable={true}
            codeBlockLanguageLabel={false}
            codeBlockActions={CODE_ACTIONS}
          />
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

/**
 * 工具卡的 diff 块（`edit_file` / `write_file`，见 `domain/tool-diff.ts`）。
 *
 * 单栏 unified：一行一条，增 / 删各一档底色，行号取「改完之后」的那侧
 * （删除行没有新行号，就用旧行号 —— 两列挤在卡片宽度里会更难读）。
 */
function ToolDiffBlock(props: { diff: ToolDiff }) {
  return (
    <View style={{ gap: 6 }}>
      <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
        {props.diff.path ? `${copy.toolDiffTitle} · ${props.diff.path}` : copy.toolDiffTitle}
      </Text>
      {props.diff.hunks.map((hunk, index) => (
        <View style={{ gap: 2 }}>
          {props.diff.hunks.length > 1 ? (
            <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
              {copy.toolDiffHunk(index + 1, props.diff.hunks.length, hunk.added, hunk.removed)}
            </Text>
          ) : null}
          <DiffHunkView hunk={hunk} />
        </View>
      ))}
      <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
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
        <Text class="text-muted-foreground" style={{ fontSize: 11, paddingHorizontal: 6, paddingTop: 2 }}>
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
        style={{ fontSize: 11, fontFamily: MONO_FONT, minWidth: 18, textAlign: 'right' }}
      >
        {number()}
      </Text>
      <Text class={tone()} style={{ fontSize: 12, fontFamily: MONO_FONT, flex: 1 }}>
        {`${sign()}${props.line.text || ' '}`}
      </Text>
    </View>
  )
}

/** 连续工具调用：先给一句「N 次工具调用」，展开后每条一张卡（各自展开态独立）。 */
function ToolGroup(props: {
  messages: () => readonly MessageDTO[]
  expanded: () => boolean
  onToggle: () => void
  isExpanded: (key: string) => boolean
  onToggleMessage: (key: string) => void
}) {
  const view = () => toolGroupView(props.messages())
  return (
    <View
      class="bg-tool"
      style={{ paddingHorizontal: 10, paddingVertical: 8, gap: 6, borderRadius: RADIUS }}
    >
      <View
        style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}
        onPress={props.onToggle}
        activeStyle={{ opacity: 0.9 }}
      >
        <Text class="text-foreground" style={{ fontSize: 13, fontWeight: 600 }}>
          {view().label}
        </Text>
        {view().size ? (
          <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
            {view().size}
          </Text>
        ) : null}
        <View style={{ flex: 1 }} />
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
              nested={true}
            />
          ))
        : null}
    </View>
  )
}
