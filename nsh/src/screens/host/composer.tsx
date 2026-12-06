// 本机模式的输入区：与桌面端同形 —— 一条带边框的圆角容器，里面是多行输入 + 发送/停止。
//
// 草稿按**会话**存在 store 里（`HostStore.drafts`，与桌面端 `getSessionInput(sessionId)` 同口径）：
// 切换会话不丢自己那格字，也不会把上一个会话没发出去的字带到下一个会话里去。
// 发送失败要把原文放回输入框 —— 用户敲的字不能因为一次失败就没了。

import { Image, Picker, Text, View, effect, keymap, signal, untracked } from 'nsh'
import type { InputRef } from 'nsh'
import { copy } from '../../domain/copy'
import { WELCOME_DRAFT_KEY, type HostQueuedMessage, type HostQuickInput, type HostStore } from '../../state/host'
import { Button, IconButton, TextField } from '../../ui'
import { RADIUS, color } from '../../ui/tokens'

/** 一行的高度与六行的上限（再多就内部滚动，不把消息区挤没）。 */
const MIN_HEIGHT = 40
const MAX_HEIGHT = 168

export interface HostComposerProps {
  store: HostStore
  /**
   * 切到另一格草稿后要不要把焦点送回输入区（主区在对话面板时才要）。
   * 检索 / Provider 面板自己要用键盘，别抢。
   */
  focusOnSwitch?: boolean
}

export function HostComposer(props: HostComposerProps) {
  const composing = signal(false)
  const height = signal(MIN_HEIGHT)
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
      for (const image of picked) {
        const before = props.store.pendingImages().length
        const bytes = new Uint8Array(await image.file.arrayBuffer())
        await props.store.attachImage({ name: image.file.name, type: image.file.type, bytes })
        const added = props.store.pendingImages()
        if (added.length > before) {
          previews.set({
            ...previews(),
            [added[added.length - 1].url]: URL.createObjectURL(image.file),
          })
        }
      }
    } catch (e) {
      // 没授予 picker 能力 / 平台没有选择器：说清卡在哪一步，不要静默失败
      props.store.error.set(`${copy.hostImageFailed}：${String(e)}`)
    }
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

  return (
    <View style={{ paddingHorizontal: 20, paddingTop: 6, paddingBottom: 10 }}>
      <View style={{ width: '100%', maxWidth: 900, alignSelf: 'center', gap: 4 }}>
        {/* 排队：引擎对同一会话的第二次 send 恒失败，所以忙时按 Enter 是「排队」而不是报错 */}
        {queue().length > 0 ? (
          <View testID="host-queue" style={{ gap: 2 }}>
            <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
              {copy.hostQueueTitle(queue().length)}
            </Text>
            {queue().map((item, index) => (
              <View style={{ flexDirection: 'row', alignItems: 'center', gap: 4 }}>
                <Text class="text-foreground" style={{ flex: 1, fontSize: 12, numberOfLines: 1 }}>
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
        {props.store.pendingImages().length > 0 ? (
          <View
            style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}
            testID="host-pending-images"
          >
            {props.store.pendingImages().map((item) => (
              <View style={{ flexDirection: 'row', alignItems: 'center', gap: 2 }}>
                {previews()[item.url] ? (
                  <Image
                    src={previews()[item.url]}
                    style={{ width: 56, height: 56, borderRadius: RADIUS }}
                  />
                ) : (
                  <View class="bg-muted" style={{ width: 56, height: 56, borderRadius: RADIUS }} />
                )}
                {/* 多张时 testID 重复：用例只选一张，`host-image-remove` 取第一张 */}
                <IconButton
                  testID="host-image-remove"
                  name="close"
                  label={copy.hostImageRemove}
                  size={24}
                  onPress={() => removePending(item.url)}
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
          style={{
            flexDirection: 'row',
            alignItems: 'flex-end',
            gap: 8,
            padding: 6,
            borderWidth: 1,
            borderColor: color('border'),
            borderRadius: RADIUS + 2,
            backgroundColor: color('card'),
          }}
        >
          <View style={{ flex: 1 }}>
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
              onComposition={(active) => composing.set(active)}
              onContentHeight={(next) => height.set(Math.min(Math.max(next, MIN_HEIGHT), MAX_HEIGHT))}
            />
          </View>
          <Button
            testID="host-image-add"
            label={copy.hostImageAdd}
            variant="ghost"
            size="sm"
            onPress={() => void pickImages()}
          />
          <Button
            testID="host-send"
            label={working() ? copy.hostQueueSend : copy.send}
            icon="send"
            variant="primary"
            onPress={send}
          />
          {/* 忙时发送**不能**把停止键顶掉：两颗都是用户此刻可能真要做的动作 */}
          {working() ? (
            <Button
              testID="host-stop"
              label={copy.stop}
              icon="stop"
              variant="danger"
              onPress={() => props.store.cancel()}
            />
          ) : null}
        </View>
        <Text class="text-muted-foreground" style={{ fontSize: 11, textAlign: 'center' }}>
          {copy.hostComposerHint(keymap.label('mod+p'), keymap.label('mod+n'))}
        </Text>
      </View>
    </View>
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
