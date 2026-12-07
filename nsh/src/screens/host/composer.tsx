// 本机模式的输入区：与桌面端同形 —— 一个 12 圆角的大容器，里面自上而下是
// 「附件条 / 文本域 / 工具条」，容器上方浮着波浪字（15 篇 §3.1 / §4）。
//
// 草稿按**会话**存在 store 里（`HostStore.drafts`，与桌面端 `getSessionInput(sessionId)` 同口径）：
// 切换会话不丢自己那格字，也不会把上一个会话没发出去的字带到下一个会话里去。
// 发送失败要把原文放回输入框 —— 用户敲的字不能因为一次失败就没了。

import { Image, Picker, Text, View, createAnimatedValue, effect, reduceMotion, signal, untracked } from 'nsh'
import { Button as BaseButton } from 'nsh/base'
import type { InputRef, PasteEvent } from 'nsh'
import { fileNameOf, fileUriToPath, isImagePath } from '../../domain/attach'
import { copy } from '../../domain/copy'
import {
  WELCOME_DRAFT_KEY,
  type HostCompressMode,
  type HostContext,
  type HostQueuedMessage,
  type HostQuickInput,
  type HostStore,
} from '../../state/host'
import { Button, ContextMenu, Icon, IconButton, Popover, TextField, TokenRing, tooltipBubble } from '../../ui'
import type { MenuAction } from '../../ui'
import { DURATION, WAVE_KEYFRAMES, waveTiming } from '../../ui/motion'
import { BORDER_WIDTH_THICK, RADIUS_MD, RADIUS_SM, RADIUS_XL, color, font, rgbaOf } from '../../ui/tokens'
import { HostModelPicker } from './model-picker'

/**
 * 文本域的静止高与上限（桌面端 `textarea { min-height: 67; max-height: 400 }`）。
 *
 * 上限收成 200：桌面端窗口高 800 时 400 是半屏，而本端消息区与输入区在**同一列**里，
 * 400 会把消息区挤没（15 篇 §3.2 的取舍）。
 */
const MIN_HEIGHT = 67
const MAX_HEIGHT = 200

/** 输入容器：圆角 12 + 内距 `6 6 6 12`（左宽右窄，桌面端 `.input-wrapper`）。 */
const INPUT_RADIUS = RADIUS_XL

/** 发送 / 停止键：**48×36**、圆角 8、图标 18（桌面端 `.send-btn`）。 */
const SEND_WIDTH = 48
const SEND_HEIGHT = 36
const SEND_RADIUS = RADIUS_MD
const SEND_ICON = 18

/** 工具条里的「添加图片」按钮（桌面端 `.image-btn { 28×28 }`，图标 15）。 */
const TOOL_BUTTON = 28
const TOOL_ICON = 15

/** 待发图缩略：**64×64**、圆角 8、1px 描边；移除键 18 圆形、悬停才出现。 */
const THUMB = 64
const THUMB_RADIUS = RADIUS_MD
const THUMB_REMOVE = 18

export interface HostComposerProps {
  store: HostStore
  /**
   * 切到另一格草稿后要不要把焦点送回输入区（主区在对话面板时才要）。
   * 检索 / Provider 面板自己要用键盘，别抢。
   */
  focusOnSwitch?: boolean
  /**
   * 「模型设置与推理强度」—— 模型气泡底部那个入口开的**主区面板**（推理强度与 Provider
   * 管理都在那儿）。模型本身在气泡里选，不再绕主区。
   */
  onOpenModels?: () => void
}

export function HostComposer(props: HostComposerProps) {
  const composing = signal(false)
  const height = signal(MIN_HEIGHT)
  /** 模型气泡开着没（受控：选择 / Escape / 再点触发器都走这里） */
  const modelOpen = signal(false)
  /**
   * 有本地文件正拖在输入区上方：画一圈虚线（桌面端 `.input-wrapper::after`）。
   *
   * `onFileDragEnter` 只给路径与按文件名猜的 MIME，不读文件 —— 所以「拖进来」时**不做**任何 IO，
   * 只在 drop 时读。
   */
  const dropActive = signal(false)
  /** 待发图片的本机预览（key = 附件引用）：`blob:` URL，移除 / 发送成功后要 revoke。 */
  const previews = signal<Readonly<Record<string, string>>>({})
  /** 输入框 ref（普通变量：不参与渲染）：切草稿时用它下发光标。 */
  let input: InputRef | null = null
  /** 已经对哪一格草稿做过「聚焦 + 放回光标」：同一格只做一次，之后归原生。 */
  let restoredFor: string | null = null

  /** 草稿键：当前会话 id；欢迎页（还没建会话）用 `WELCOME_DRAFT_KEY` 那一格。 */
  const draftKey = (): string => props.store.current()?.id ?? WELCOME_DRAFT_KEY
  const draft = (): string => props.store.draftFor(draftKey())

  /**
   * 换到另一格草稿（换会话 / 欢迎页 ↔ 会话）时：把焦点送回输入区，并把上次的光标放回去。
   *
   * ⚠️ 用命令式 `setSelection` 而**不是**受控选区（`selectedRange`）一直喂：
   * 真窗口实测（08 §8.18）每帧把选区回灌给输入框会跟打字抢光标 —— 连打 10 个字被排成
   * `acjihgfedb`。只下发一次没有这个回路。
   *
   * 焦点也得送回来：点侧栏换会话之后键盘焦点在会话行上，不送回来的话「切回来接着改」
   * 根本不成立（用户还得再点一下输入框，而一点就把光标放到了点击处）。
   */
  effect(() => {
    const key = draftKey()
    if (key === restoredFor) return
    restoredFor = key
    // 只在这一轮取值：往后这格草稿怎么变（打字）都不重算、不抢光标
    untracked(() => {
      if (props.focusOnSwitch === false) return
      const text = props.store.draftFor(key)
      const cursor = Math.max(0, Math.min(props.store.draftCursorFor(key), text.length))
      input?.focus()
      if (cursor > 0) input?.setSelection(cursor)
    })
  })

  const send = (): void => {
    // 输入法组合期的 Enter 是选字，不是发送
    if (composing()) return
    const key = draftKey()
    const text = draft()
    const attachments = props.store.pendingImages().map((item) => item.url)
    // 只有图没字也算一条消息（与桌面端同口径）
    if (!text.trim() && attachments.length === 0) return
    const before = { text, cursor: props.store.draftCursorFor(key), height: height() }
    props.store.setDraft(key, '')
    height.set(MIN_HEIGHT)
    void props.store.send(text, attachments).then((ok) => {
      if (ok) {
        // 图已经发出去：预览 URL 没用了（不 revoke 会一直占着内存）
        clearPreviews()
        return
      }
      // 失败才还原；还原到**当前**那一格（发送可能顺手建了新会话），
      // 且只在用户没接着敲新字时（否则会把他刚敲的覆盖掉）
      const now = draftKey()
      if (props.store.draftFor(now).trim()) return
      props.store.setDraft(now, before.text)
      props.store.setDraftCursor(now, before.cursor)
      height.set(before.height)
    })
  }

  /** 清掉全部预览 URL（发送成功后调）。 */
  const clearPreviews = (): void => {
    for (const url of Object.values(previews())) URL.revokeObjectURL(url)
    previews.set({})
  }

  /** 选图：一张一张落盘（落盘成功才会多一条待发，预览 key 用它）。 */
  const pickImages = async (): Promise<void> => {
    try {
      const picked = await Picker.pickImages({ multiple: true, maxDimension: 1600, quality: 0.85 })
      for (const image of picked) await addFile(image.file)
    } catch (e) {
      // 没授予 picker 能力 / 平台没有选择器：说清卡在哪一步，不要静默失败
      props.store.error.set(`${copy.hostImageFailed}：${String(e)}`)
    }
  }

  /**
   * 把一个 `File` 收成待发图（picker 与粘贴共用）：它自带字节，`arrayBuffer()` 直接读。
   * 落盘没成功就不建预览（否则会出现一张点了取消的幽灵缩略图）。
   */
  const addFile = async (file: File): Promise<void> => {
    const before = props.store.pendingImages().length
    const bytes = new Uint8Array(await file.arrayBuffer())
    await props.store.attachImage({ name: file.name, type: file.type, bytes })
    const added = props.store.pendingImages()
    if (added.length === before) return
    previews.set({ ...previews(), [added[added.length - 1].url]: URL.createObjectURL(file) })
  }

  /**
   * 拖拽 / 粘贴进来的**本地文件**：按路径落成附件（字节由原生模块读，见 `host.ts::attachImagePath`）。
   *
   * 预览用附件引用换来的 `data:` URL（本端没有自定义协议，与历史图片同一条路）。
   * 非图片整批跳过但**报一次**：拖 5 个文件只要其中 3 张图时，剩下 2 张不该静默消失。
   */
  const addPaths = async (uris: readonly string[]): Promise<void> => {
    const skipped: string[] = []
    for (const uri of uris) {
      const path = fileUriToPath(uri)
      if (!path || !isImagePath(path)) {
        skipped.push(path ? fileNameOf(path) : uri)
        continue
      }
      const ref = await props.store.attachImagePath(path)
      if (!ref) continue
      await props.store.ensureAttachmentUrl(ref)
      const src = props.store.attachmentUrl(ref)
      if (src) previews.set({ ...previews(), [ref]: src })
    }
    if (skipped.length > 0) props.store.error.set(copy.hostDropNotImage(skipped.join('、')))
  }

  /**
   * 粘贴：剪贴板里的图**带字节**（截图、网页上复制的图），文件管理器里复制的文件**只有路径**。
   *
   * 两种都收；文本仍由输入框自己插入（`pasteBehavior` 默认），这里不拦。
   */
  const pasteFiles = async (e: PasteEvent): Promise<void> => {
    for (const file of e.files) await addFile(file)
    if (e.uris.length > 0) await addPaths(e.uris)
  }

  /** 移除一张待发图（预览一起 revoke）。 */
  const removePending = (url: string): void => {
    const preview = previews()[url]
    if (preview) URL.revokeObjectURL(preview)
    const next = { ...previews() }
    delete next[url]
    previews.set(next)
    props.store.removePendingImage(url)
  }

  const working = (): boolean => props.store.working()
  /** 当前会话排队的消息（切会话就看那个会话自己的）。 */
  const queue = (): readonly HostQueuedMessage[] =>
    props.store.queueFor(props.store.current()?.id ?? null)

  /** 快捷输入模板（设置 → 快捷输入配的那些）。 */
  const quickInputs = (): readonly HostQuickInput[] =>
    props.store.settings()?.quickInputTemplates ?? []

  /**
   * 点芯片填进输入框：空着就填入，已有字就换行接在后面。
   *
   * 不替换已有内容：用户可能已经写了一半，而芯片只是一个开头。
   */
  const fillFromTemplate = (text: string): void => {
    const key = draftKey()
    const current = props.store.draftFor(key)
    const next = current.trim() ? `${current.replace(/\s+$/, '')}\n${text}` : text
    props.store.setDraft(key, next)
    props.store.setDraftCursor(key, next.length)
    input?.focus()
    input?.setSelection(next.length)
  }

  /** 空输入（也没图）时发送键看起来就是不能点的（桌面端 `opacity: .5`）。 */
  const canSend = (): boolean => draft().trim().length > 0 || props.store.pendingImages().length > 0

  /** 模型按钮上那行字（桌面端是「Provider 小字 + 模型名」，与 `.model-switcher-trigger` 同构）。 */
  const modelName = (): string =>
    props.store.current()?.model || props.store.info()?.model || copy.hostModels
  const providerName = (): string => props.store.current()?.providerName ?? ''

  /**
   * 当前会话的上下文占用（引擎算好的 percent / tokens）。
   *
   * 归厉校验不能省：`context` 是全局一个 signal，切会话时上一个会话的值还会留一瞬（`openSession` 才清），
   * 不匹配就会把别的会话的占用画到这个会话上。
   */
  const contextInfo = (): HostContext | null => {
    const value = props.store.context()
    const session = props.store.current()
    return value && session && value.sessionId === session.id ? value : null
  }

  /**
   * 点环：压缩 / 压缩中取消（桌面端同一个按钮的两个语义）。
   *
   * 三道闸（正在回复 / 占用充裕 / 没有用量）都在引擎侧；本端只把「正在回复」先说一句 ——
   * 它回的是错误条，而那件事不是失败。
   */
  const runRing = (): void => {
    if (!props.store.current()) return
    if (props.store.compressing()) {
      props.store.cancelCompress()
      return
    }
    if (props.store.working()) {
      props.store.notice.set(copy.hostRingBusy)
      return
    }
    // 占用充裕 / 还没有用量：引擎回 `skipped` + 一句 reason，`compress()` 把它落成 notice
    void props.store.compress(contextInfo()?.mode ?? 'ai')
  }

  /** 环的右键菜单：临时指定这一种方式（桌面端口径，不改设置里的默认）。 */
  const ringActions = (): readonly MenuAction[] => {
    const settingMode = contextInfo()?.mode ?? 'ai'
    const modes: readonly HostCompressMode[] = ['ai', 'raw']
    return modes.map((mode) => ({
      label: `${mode === 'ai' ? copy.hostCompressModeAi : copy.hostCompressModeRaw}${
        mode === settingMode ? `（${copy.hostCompressDefault}）` : ''
      }`,
      // 压缩中不给切方式（会并发两次压缩；桌面端同样关掉右键）
      disabled: props.store.compressing(),
      onSelect: () => void props.store.compress(mode),
    }))
  }

  return (
    // `position: relative`：波浪字是绝对定位的浮层，不占布局（否则出现 / 消失会推一下消息区）
    <View
      testID="host-composer"
      style={{ paddingHorizontal: 10, paddingBottom: 6, position: 'relative' }}
      // 本地文件拖进来只画提示（enter 不读盘）；真正读文件在 drop 时做一次
      onFileDragEnter={() => dropActive.set(true)}
      onFileDragLeave={() => dropActive.set(false)}
      onFileDrop={(e) => {
        dropActive.set(false)
        void addPaths(e.uris)
      }}
    >
      {/*
       * 「AI 正在…」波浪字（桌面端 `.working-indicator`）：浮在容器上方 **18px**，跟着输入区跑。
       *
       * 从消息列表的 footer 搬过来不是为了好看：footer 里那行会跟着列表滚，
       * 用户上翻看历史时「还在跑」的信号就滚出视野了（15 篇 §4.1）。
       */}
      {working() ? <WorkingIndicator /> : null}
      <View style={{ width: '100%', gap: 4, marginTop: 10 }}>
        {/* 排队：引擎对同一会话的第二次 send 恒失败，所以忙时按 Enter 是「排队」而不是报错 */}
        {queue().length > 0 ? (
          <View testID="host-queue" style={{ gap: 2 }}>
            <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
              {copy.hostQueueTitle(queue().length)}
            </Text>
            {queue().map((item, index) => (
              <View style={{ flexDirection: 'row', alignItems: 'center', gap: 4 }}>
                <Text class="text-foreground" style={{ flex: 1, fontSize: font('sm'), numberOfLines: 1 }}>
                  {queuePreview(item)}
                </Text>
                <IconButton
                  testID="host-queue-remove"
                  name="close"
                  label={copy.hostQueueRemove}
                  size={22}
                  onPress={() => props.store.removeQueued(props.store.current()?.id ?? '', index)}
                />
              </View>
            ))}
          </View>
        ) : null}
        {/* 快捷输入芯片：设置里配的模板，点一下填进输入框 */}
        {quickInputs().length > 0 ? (
          <View
            testID="host-quick-input"
            style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}
          >
            {quickInputs().map((item) => (
              <Button
                testID={`host-quick-input-${item.id}`}
                label={chipLabel(item.text)}
                size="sm"
                variant="ghost"
                onPress={() => fillFromTemplate(item.text)}
              />
            ))}
          </View>
        ) : null}
        <View
          class="bg-input"
          style={{
            flexDirection: 'column',
            gap: 8,
            // 内距 `6 6 6 12`：左边多 6pt，让文字不贴到框上（桌面端 `.input-wrapper`）
            paddingTop: 6,
            paddingRight: 6,
            paddingBottom: 6,
            paddingLeft: 12,
            borderWidth: 1,
            // 描边**常驻可见**（桌面端 `.input-wrapper { border: 1px solid var(--border-color) }`）：
            // 只换颜色不换厚度，所以聚焦 / 悬停时内容不会跳 1pt
            borderColor: color('border'),
            borderRadius: INPUT_RADIUS,
            // 拖拽虚线与它同级绝对定位
            position: 'relative',
          }}
          // 桌面端 `.input-wrapper:focus-within, &:hover`：底变白 + 描边主色（两个状态同一个样子）。
          // 用原生状态样式（不跑 JS）：写进 signal 的话每敲一个字都要重算，
          // 而聚焦态属于外层 —— 重算会让原生 `Input` 重插（§8.9 / §8.18）
          focusWithinStyle={{ backgroundColor: color('background'), borderColor: color('primary') }}
          hoverStyle={{ backgroundColor: color('background'), borderColor: color('primary') }}
        >
          {/*
           * 拖拽悬停：一圈 **2px 虚线**（桌面端 `.input-wrapper::after`）。
           * 绝对定位 + `pointerEvents: none`：不吃点击，也不让内容跳 1pt。
           */}
          {dropActive() ? (
            <View
              testID="host-drop-hint"
              accessible={true}
              accessibilityLabel={copy.hostDropHint}
              style={{
                position: 'absolute',
                top: 0,
                right: 0,
                bottom: 0,
                left: 0,
                // 不吃点击：它盖在输入框上方，挡住就点不到输入区
                pointerEvents: 'none',
                borderWidth: BORDER_WIDTH_THICK,
                borderStyle: 'dashed',
                borderColor: color('primary'),
                borderRadius: INPUT_RADIUS,
                backgroundColor: rgbaOf('background', 0.5),
              }}
            />
          ) : null}
          {/*
           * 待发图片缩略条：桌面端 `.image-preview-strip` 是 `.input-wrapper` 的**第一个孩子**
           * （在文本域之前、左内距 12 里），不是容器外独立一排 —— 放在外面时缩略图和输入框
           * 像两块不相干的东西。`padding: 4px 0` 与桌面端一致。
           */}
          {props.store.pendingImages().length > 0 ? (
            <View
              style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 8, paddingVertical: 4 }}
              testID="host-pending-images"
            >
              {props.store.pendingImages().map((item) => (
                // `group` + `group-hover:opacity-100`：移除键悬停才出现（行里不建 signal）；
                // 键盘可达：按 Tab 进到那颗键时它必须看得见 → 它自己带 `focusVisibleStyle`
                <View class="group" style={{ width: THUMB, height: THUMB }}>
                  {previews()[item.url] ? (
                    <Image
                      src={previews()[item.url]}
                      style={{
                        width: THUMB,
                        height: THUMB,
                        borderRadius: THUMB_RADIUS,
                        borderWidth: 1,
                        borderColor: color('border'),
                        objectFit: 'cover',
                      }}
                    />
                  ) : (
                    <View
                      class="bg-muted"
                      style={{ width: THUMB, height: THUMB, borderRadius: THUMB_RADIUS }}
                    />
                  )}
                  {/* 多张时 testID 重复：用例只选一张，`host-image-remove` 取第一张 */}
                  <View
                    testID="host-image-remove"
                    role="button"
                    accessibilityLabel={copy.hostImageRemove}
                    onPress={() => removePending(item.url)}
                    class="bg-overlay opacity-0 group-hover:opacity-100"
                    style={{
                      position: 'absolute',
                      top: 2,
                      right: 2,
                      width: THUMB_REMOVE,
                      height: THUMB_REMOVE,
                      // 18 圆：半径取一半
                      borderRadius: THUMB_REMOVE / 2,
                      alignItems: 'center',
                      justifyContent: 'center',
                      transitionProperty: 'opacity',
                      transitionDuration: DURATION.fast,
                    }}
                  >
                    <Icon name="close" size={11} color={color('background')} />
                  </View>
                </View>
              ))}
            </View>
          ) : null}
          <TextField
            testID="host-input"
            variant="plain"
            value={draft()}
            placeholder={copy.hostSendPlaceholder}
            multiline={true}
            // Enter 提交、Shift+Enter 换行；组合期按 Enter 是选字，靠 onComposition 挡住
            submitBehavior="submit"
            height={height()}
            minHeight={MIN_HEIGHT}
            maxHeight={MAX_HEIGHT}
            inputRef={(node) => {
              input = node
            }}
            onChange={(value) => props.store.setDraft(draftKey(), value)}
            onSelectionChange={(start) => props.store.setDraftCursor(draftKey(), start)}
            onSubmit={() => send()}
            onPaste={(e) => void pasteFiles(e)}
            onComposition={(active) => composing.set(active)}
            onContentHeight={(next) => height.set(Math.min(Math.max(next, MIN_HEIGHT), MAX_HEIGHT))}
          />
          {/*
           * 工具条：桌面端是两块 —— 左 `.input-toolbar`（gap 8、`padding: 6 0 1`）、
           * 右 `.input-right`（gap 12、`margin-left: auto`）。间距差不是风格问题：
           * 左侧是「加东西」一类，右侧是「发出去」，两者贴得跟左侧自己一样近会读成一组。
           */}
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8, paddingTop: 6 }}>
            <AttachButton
              count={props.store.pendingImages().length}
              onPress={() => void pickImages()}
            />
            <Popover
              open={modelOpen()}
              onOpenChange={(next) => modelOpen.set(next)}
              placement="top"
              align="start"
              offset={6}
              trigger={
                <ModelButton model={modelName()} provider={providerName()} open={modelOpen()} />
              }
            >
              <HostModelPicker
                store={props.store}
                onPick={(providerId, modelId) => {
                  // 先关再切：切换是异步的，气泡干等会显得卡（失败由顶部错误条说）
                  modelOpen.set(false)
                  void props.store.setSessionModel(providerId, modelId)
                }}
                onOpenSettings={() => {
                  modelOpen.set(false)
                  props.onOpenModels?.()
                }}
              />
            </Popover>
            <View style={{ flex: 1 }} />
            <View style={{ flexDirection: 'row', alignItems: 'center', gap: 12 }}>
              {/*
               * token 占用环（桌面端 `.input-right` 里、发送键之前）。
               * 没有用量数据（刚建的会话）或百分比未知时不画：一个空环比没有更让人困惑。
               */}
              {contextInfo()?.percent != null ? (
                <ContextMenu
                  testID="host-token-ring-menu"
                  actions={ringActions}
                  trigger={
                    <TokenRing
                      testID="host-token-ring"
                      ratioOf={() => (contextInfo()?.percent ?? 0) / 100}
                      compacting={props.store.compressing()}
                      usage={copy.hostRingUsage(
                        contextInfo()?.tokensText ?? '-',
                        contextInfo()?.windowText ?? '-',
                        contextInfo()?.percent ?? 0,
                      )}
                      onPress={runRing}
                    />
                  }
                />
              ) : null}
              {/*
               * 发送键：**48×36 纯图标**（桌面端 `.send-btn`）。底是品牌色**本身**
               * （`.send-btn { background: var(--accent-color) }` = `--primary`），不是 `primary-fill`
               * —— 后者是气泡 / 标题栏那一档（桌面 `--btn-bg-primary`），深色下两者差一截。
               * 空输入时不可点且半透明 —— 否则「点了没反应」会让人以为卡住了。
               */}
              <View
                testID="host-send"
                role="button"
                accessibilityLabel={working() ? copy.hostQueueSend : copy.send}
                onPress={canSend() ? send : undefined}
                activeStyle={canSend() ? { opacity: 0.82 } : undefined}
                style={{
                  width: SEND_WIDTH,
                  height: SEND_HEIGHT,
                  borderRadius: SEND_RADIUS,
                  alignItems: 'center',
                  justifyContent: 'center',
                  opacity: canSend() ? 1 : 0.5,
                }}
                class="bg-primary"
              >
                <Icon name="send" size={SEND_ICON} color={color('primary-foreground')} />
              </View>
              {/* 忙时发送**不能**把停止键顶掉：两颗都是用户此刻可能真要做的动作 */}
              {working() ? (
                <View
                  testID="host-stop"
                  role="button"
                  accessibilityLabel={copy.stop}
                  onPress={() => props.store.cancel()}
                  activeStyle={{ opacity: 0.82 }}
                  class="bg-destructive"
                  style={{
                    width: SEND_WIDTH,
                    height: SEND_HEIGHT,
                    borderRadius: SEND_RADIUS,
                    alignItems: 'center',
                    justifyContent: 'center',
                  }}
                >
                  <Icon name="stop" size={SEND_ICON} color={color('destructive-foreground')} />
                </View>
              ) : null}
            </View>
          </View>
        </View>
      </View>
    </View>
  )
}

/**
 * 模型切换入口（桌面端 `ModelSwitcher` 的触发器，位置就在输入区工具条左侧、图片按钮之后）。
 *
 * 外观照 `.model-switcher-trigger`：内距 `5 8 5 6`、圆角 6、1px 描边、白底，
 * 内容 = 「Provider 小字（xs 弱色）+ 模型名（sm/500）+ 箭头 10」，封顶 220。
 * 它只负责外观：开合是 `Popover` 的 `trigger` 语义（按一下 toggle），不要再给它 `onPress`。
 */
function ModelButton(props: { model: string; provider: string; open: boolean }) {
  return (
    <BaseButton
      testID="host-models"
      accessibilityLabel={copy.hostModels}
      style={{
        flexDirection: 'row',
        alignItems: 'center',
        gap: 4,
        paddingVertical: 5,
        paddingLeft: 6,
        paddingRight: 8,
        maxWidth: 220,
        borderRadius: RADIUS_SM,
        borderWidth: 1,
        // 选中 = 面板开着（桌面端 `.open`：主色描边 + `active-bg`）
        borderColor: color(props.open ? 'primary' : 'border'),
        backgroundColor: color(props.open ? 'accent-strong' : 'background'),
      }}
      hoverStyle={{ backgroundColor: color('accent'), borderColor: color('primary') }}
      activeStyle={{ opacity: 0.82 }}
    >
      {props.provider ? (
        <Text
          class="text-muted-foreground"
          style={{ fontSize: font('xs'), numberOfLines: 1, maxWidth: 80 }}
        >
          {props.provider}
        </Text>
      ) : null}
      <Text
        class="text-foreground"
        style={{ fontSize: font('sm'), fontWeight: 500, numberOfLines: 1 }}
      >
        {props.model}
      </Text>
      <Icon name="chevron-down" size={10} color={color('muted-foreground')} />
    </BaseButton>
  )
}

/**
 * 「添加图片」按钮（桌面端 `.image-btn`）。
 *
 * 为什么不用 `IconButton`：桌面端这颗与工具栏动作**不是同一档** —— 它有常驻描边 + 白底，
 * 有图时换成主色描边 + 浅色底，右上角还挂一个数量角标。把这几档塞进 `IconButton` 会让
 * 全站工具栏按钮跟着换外观，而这颗只属于输入区。
 *
 * 桌面端 hover 时图标也变主色；这里图标跟着 `count` 走 —— 悬停变色只能靠 JS 状态，
 * 而输入区一重算就可能重插原生 `Input`（§8.9）。少这一点颜色比多一次重插划算。
 */
function AttachButton(props: { count: number; onPress: () => void }) {
  const has = (): boolean => props.count > 0
  return (
    <BaseButton
      testID="host-image-add"
      accessibilityLabel={copy.hostImageAdd}
      tooltip={tooltipBubble(copy.hostImageAdd)}
      onPress={props.onPress}
      style={{
        width: TOOL_BUTTON,
        height: TOOL_BUTTON,
        borderRadius: RADIUS_SM,
        alignItems: 'center',
        justifyContent: 'center',
        borderWidth: 1,
        borderColor: color(has() ? 'primary' : 'border'),
        backgroundColor: color(has() ? 'primary-soft' : 'background'),
        // 角标靠它定位（top / right 取负值，因此角标落在框外）
        position: 'relative',
      }}
      hoverStyle={{ backgroundColor: color('accent'), borderColor: color('primary') }}
      activeStyle={{ opacity: 0.82 }}
    >
      {/* 图标用桌面端 `.image-btn` 那张「图片」而不是「+」：`+` 在工具栏里已经代表「新建」 */}
      <Icon name="image" size={TOOL_ICON} color={color(has() ? 'primary' : 'muted-foreground')} />
      {has() ? (
        <View
          testID="host-image-count"
          class="bg-primary"
          style={{
            position: 'absolute',
            top: -5,
            right: -5,
            minWidth: 16,
            height: 16,
            paddingHorizontal: 3,
            borderRadius: 8,
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          <Text class="text-primary-foreground" style={{ fontSize: font('2xs'), fontWeight: 600 }}>
            {String(props.count)}
          </Text>
        </View>
      ) : null}
    </BaseButton>
  )
}

/**
 * 「AI 正在…」波浪字（桌面端 `.working-indicator`）：绝对定位在输入容器上方 18pt。
 *
 * 为什么按字切：每个字一条 `keyframes` 循环、相邻字相位差 80ms —— 桌面端就是这么做的，
 * 而 nsh 的 `keyframes` 有 `delay`（见 `ui/motion.ts` 的 `waveTiming`）。
 * 振幅只有 6pt：再大会把行高撑出跳动感。
 *
 * 文案超过 24 字时降级成静态 + 省略号：那时逐字建动画值不划算，看上去也只剩噪点。
 */
function WorkingIndicator() {
  const chars = (): readonly string[] => Array.from(copy.hostWorking)
  const long = (): boolean => chars().length > 24
  return (
    <View
      testID="host-working"
      accessible={true}
      accessibilityLabel={copy.hostWorking}
      style={{
        position: 'absolute',
        // 容器上方 18pt（桌面端 `top: -18`；本层没有上内距，所以往上让 8 正落在上边距里）
        top: -8,
        left: 12,
        flexDirection: 'row',
        alignItems: 'center',
        paddingTop: 4,
        paddingLeft: 14,
        paddingRight: 12,
        borderRadius: RADIUS_MD,
        // 不拦点击：它浮在消息区与输入区之间，挡住了就点不到列表底部的行
        pointerEvents: 'none',
        zIndex: 1,
      }}
    >
      {long() ? (
        <Text
          class="text-primary"
          style={{ fontSize: font('sm'), fontWeight: 600, numberOfLines: 1 }}
        >
          {copy.hostWorking}
        </Text>
      ) : (
        chars().map((char, index) => <WaveChar char={char} index={index} />)
      )}
    </View>
  )
}

/** 波浪字里的一字：自己的动画值 + 自己的相位（减动效时直接不跑，字仍在）。 */
function WaveChar(props: { char: string; index: number }) {
  const lift = createAnimatedValue(0)
  let started = false
  effect(() => {
    if (started || reduceMotion()) return
    started = true
    void lift.keyframes(WAVE_KEYFRAMES, waveTiming(props.index))
  })
  return (
    <Text
      style={{
        fontSize: font('sm'),
        fontWeight: 600,
        color: color('primary'),
        transform: [{ translateY: lift }],
      }}
    >
      {props.char}
    </Text>
  )
}

/** 芯片上的字：太长就截断（完整内容点进去就填进输入框了）。 */
function chipLabel(text: string): string {
  const flat = text.replace(/\s+/g, ' ').trim()
  return flat.length > 14 ? `${flat.slice(0, 14)}…` : flat
}

/** 队列里那条的一行预览：首行 + 图的数量（不画缩略图：预览 URL 已经 revoke 了）。 */
function queuePreview(item: HostQueuedMessage): string {
  const first = item.text.split('\n').find((line) => line.trim())?.trim() ?? ''
  const body = first.length > 60 ? `${first.slice(0, 60)}…` : first
  const images = item.attachments.length > 0 ? copy.hostQueueImages(item.attachments.length) : ''
  return [body, images].filter(Boolean).join(' · ')
}
