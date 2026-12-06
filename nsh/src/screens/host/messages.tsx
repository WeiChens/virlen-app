// 本机模式的消息流：与桌面端同形 —— 用户的右对齐品牌气泡、助手的左侧灰气泡、工具卡（浅黄、可展开）。
//
// 行模型不在这里：切行（连续工具合成一组、空正文不占行）在 `domain/message-rows.ts`，
// 与客端会话页共用同一套判据 —— 这里只负责摆控件。
//
// 两条 `List` 纪律（与客端会话页一致，别改成"顺手"写法）：
// 1. 行内不放状态（单元格会被回收）：展开态按行 key 存在外面；
// 2. 分支用**反应式条件**（`{cond() ? <A/> : null}`）而不是组件体里的 `if` ——
//    组件体只跑一次，早返回会把单元格的类型冻在第一次拿到的数据上。

import { Image, List, Text, View, effect, untracked } from 'nsh'
import type { ListRef } from 'nsh'
import { TextView } from 'nsh/base'
import { copy } from '../../domain/copy'
import { fenced } from '../../domain/markdown'
import { buildRows, systemLabel, tailSignature, toolGroupView, toolView, type ChatRow } from '../../domain/message-rows'
import { toMessageDTOs, toolInputOf, imagesOf, summaryView } from '../../domain/host-messages'
import { toolDiff, type DiffHunk, type DiffLine, type ToolDiff } from '../../domain/tool-diff'
import type { MessageDTO } from '../../shared/remote/index'
import type { HostMessageDTO } from '../../domain/host-messages'
import type { HostStore } from '../../state/host'
import { EmptyState, Icon } from '../../ui'
import { MONO_FONT, RADIUS, color } from '../../ui/tokens'

/** 单条气泡的最大宽度：一行正文在 1280 上不读到串行（桌面端是 90% 且列表封顶）。 */
const BUBBLE_MAX_WIDTH = 660

/** diff 的展示上限：它是逐行 `Text`，几千行会把单元格撑爆（省略的总是尾部）。 */
const DIFF_MAX_LINES = 200

/** 气泡里图片的边长（正方形缩略：原图比例在点开前不重要，一排整齐更好读）。 */
const IMAGE_SIDE = 168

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
  let lastTail = ''
  /** 上一次已经滚过去的跳转目标：流式追加会让下面的 effect 反复跑，不能每次都重滚。 */
  let lastJump: { sessionId: string; messageId: string } | null = null

  const rows = (): ChatRow[] => buildRows(toMessageDTOs(store.messages()))

  // 换会话：不管上一段读到哪儿，都从最新一条开始看
  effect(() => {
    const id = store.current()?.id ?? null
    if (!id || id === lastSession) return
    lastSession = id
    untracked(() => list?.scrollToEnd({ animated: false }))
  })

  // 尾部有新内容（新消息 / 流式长出来）：只在贴底时跟随，上翻看历史时不拽人
  effect(() => {
    const signature = tailSignature(rows())
    if (signature === lastTail) return
    lastTail = signature
    untracked(() => list?.scrollToEnd({ animated: false }))
  })

  // 从检索结果跳过来：滚到那一条（居中），并留着目标让那一行高亮。
  effect(() => {
    const jump = store.jump()
    if (!jump || jump.sessionId !== (store.current()?.id ?? null)) return
    if (lastJump && lastJump.messageId === jump.messageId) return
    lastJump = jump
    const index = rows().findIndex((row) =>
      row.kind === 'message'
        ? row.message.id === jump.messageId
        : row.messages.some((message) => message.id === jump.messageId),
    )
    if (index < 0) return
    untracked(() => list?.scrollToIndex({ index, animated: false, viewPosition: 0.5 }))
  })

  return (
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
        />
      )}
    />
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
        <Bubble message={() => message()!} mine={true} imageUrl={props.imageUrl} />
      ) : null}
      {role() === 'assistant' && message() ? (
        <Bubble message={() => message()!} mine={false} imageUrl={props.imageUrl} />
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
}) {
  const text = (): string => props.message().text
  const images = (): readonly string[] => imagesOf(props.message())
  return (
    <View style={{ flexDirection: 'row', justifyContent: props.mine ? 'flex-end' : 'flex-start' }}>
      <View
        class={props.mine ? 'bg-primary' : 'bg-muted'}
        style={{
          maxWidth: BUBBLE_MAX_WIDTH,
          paddingHorizontal: 12,
          paddingVertical: 8,
          gap: 6,
          borderRadius: RADIUS + 4,
          borderTopLeftRadius: props.mine ? RADIUS + 4 : 4,
          borderTopRightRadius: props.mine ? 4 : RADIUS + 4,
        }}
      >
        {images().length > 0 ? (
          <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>
            {images().map((ref) => (
              <MessageImage url={props.imageUrl(ref)} />
            ))}
          </View>
        ) : null}
        {text() ? (
          <TextView
            markdown={text()}
            selectable={true}
            // 品牌底上的正文必须是前景色：TextView 不认父级 class，只能从 root 分段给
            styles={{ root: { fontSize: 14, color: color(props.mine ? 'primary-foreground' : 'foreground') } }}
          />
        ) : null}
      </View>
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
function MessageImage(props: { url: string | null }) {
  return (
    <View style={{ width: IMAGE_SIDE, height: IMAGE_SIDE }}>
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
          <TextView markdown={fenced(props.message().text)} selectable={true} codeBlockLanguageLabel={false} />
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
