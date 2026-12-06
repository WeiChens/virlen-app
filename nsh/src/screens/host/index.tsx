// 本机模式的桌面骨架（S0 第 2 步的界面形态）：标题栏 + 侧栏（会话）+ 主区（对话）。
//
// 与桌面端 `chat-view` 的分工一样：左栏只放「有哪些会话」与出口，主区放工具栏、消息流、
// 输入区。与客端的 `Shell` 不是一份东西 —— 那边是「手机连电脑」的两种自适应骨架（单列 / 双栏），
// 这里就是桌面端本身，侧栏常驻。
//
// 一期的取舍：没有侧栏拖宽、没有右侧面板、没有欢迎页的推荐问题；这些都要新的状态与用例，
// 与「先把桌面形态立起来」不是一件事。

import { Text, View, signal } from 'nsh'
import { copy } from '../../domain/copy'
import type { HostSession, HostStore } from '../../state/host'
import { Banner, Button, Card, EmptyState, TextField, TitleBar } from '../../ui'
import { color } from '../../ui/tokens'
import { HostComposer } from './composer'
import { HostMessages } from './messages'
import { HostModelPanel } from './model-panel'
import { HostProviderPanel } from './provider-panel'
import { HostSidebar } from './sidebar'

/** 侧栏宽度：与桌面端 `getStoredWidth()` 的默认值（260）同一个数。 */
const SIDEBAR_WIDTH = 260

/** 主区三种形态：对话 / 模型清单 / Provider 设置（没有弹出层控件，就在同一屏内切）。 */
type Panel = 'chat' | 'models' | 'providers'

export interface HostScreenProps {
  store: HostStore
  /** 回配对 / 客端页（本机模式是首页之后，这是唯一的出口）。 */
  onOpenConnect: () => void
  onOpenDiagnostics: () => void
}

export function HostScreen(props: HostScreenProps) {
  const store = props.store
  /** 主区形态：模型清单与 Provider 设置都占满主区（原因见文件头）。 */
  const panel = signal<Panel>('chat')
  /** 工具卡的展开态按行 key 记（行内不留状态：`List` 会回收单元格）。 */
  const expandedKeys = signal<ReadonlySet<string>>(new Set<string>())
  /** 正在改名的会话（`null` = 没有改名条）。 */
  const renaming = signal<HostSession | null>(null)

  const isExpanded = (key: string): boolean => expandedKeys().has(key)
  const toggle = (key: string): void => {
    const next = new Set(expandedKeys())
    if (next.has(key)) next.delete(key)
    else next.add(key)
    expandedKeys.set(next)
  }

  const openSession = (session: HostSession): void => {
    expandedKeys.set(new Set())
    renaming.set(null)
    panel.set('chat')
    void store.openSession(session.id)
  }

  const newSession = (): void => {
    expandedKeys.set(new Set())
    renaming.set(null)
    panel.set('chat')
    void store.openSession(null)
  }

  const showPanel = (next: Panel): void => {
    if (panel() === next) {
      panel.set('chat')
      return
    }
    panel.set(next)
    if (next === 'models') void store.loadCatalog()
    if (next === 'providers') {
      // 目录只拉一次；清单每次都拉（别处的写操作也可能改过 `providers`）
      void store.loadProviderCatalog()
      void store.loadProviders()
    }
  }

  /** 工具栏标题：当前会话名；没选中就是「新对话」（桌面端同样的口径）。 */
  const title = (): string => {
    const current = store.current()
    if (!current) return copy.hostWelcomeTitle
    return current.title || copy.untitledSession
  }

  /** 模型按钮的字：有会话就显示**这个会话**的模型（端级默认在面板里看）。 */
  const modelLabel = (): string => store.current()?.model || store.info()?.model || copy.hostModels

  return (
    <View class="flex-1 bg-background" testID="host-screen">
      <TitleBar title={copy.appName} />
      <View style={{ flex: 1, flexDirection: 'row' }}>
        <HostSidebar
          store={store}
          width={SIDEBAR_WIDTH}
          currentId={() => store.current()?.id ?? null}
          onOpen={openSession}
          onNewSession={newSession}
          onRename={(session) => renaming.set(session)}
          onOpenConnect={props.onOpenConnect}
          onOpenDiagnostics={props.onOpenDiagnostics}
        />

        <View style={{ flex: 1 }} testID="host-main">
          <View
            class="bg-background"
            style={{
              height: 44,
              flexDirection: 'row',
              alignItems: 'center',
              gap: 8,
              paddingHorizontal: 16,
              borderBottomWidth: 1,
              borderColor: color('border'),
            }}
          >
            <Text
              testID="host-title"
              class="text-foreground"
              style={{ flex: 1, fontSize: 14, fontWeight: 600, numberOfLines: 1 }}
            >
              {title()}
            </Text>
            <Button
              testID="host-models"
              label={modelLabel()}
              size="sm"
              variant={panel() === 'models' ? 'secondary' : 'ghost'}
              onPress={() => showPanel('models')}
            />
            <Button
              testID="host-settings"
              label={copy.hostSettings}
              size="sm"
              variant={panel() === 'providers' ? 'secondary' : 'ghost'}
              onPress={() => showPanel('providers')}
            />
          </View>

          {/* 改名条：输入框写成独立组件、且父绑定不读它的 signal —— 否则每敲一个字就重插原生 Input */}
          {renaming() ? (
            <RenameBar
              store={store}
              session={renaming()!}
              onDone={() => renaming.set(null)}
            />
          ) : null}

          {/* 演示模式：说清「回复不出网」，并给一条通向真模型的路（配置 Provider；里面也有导入） */}
          {store.info()?.demo ? (
            <Banner
              text={copy.hostDemoNotice}
              variant="info"
              animateIn={false}
              testID="host-demo"
              action={{
                label: copy.hostConfigureProvider,
                onPress: () => showPanel('providers'),
              }}
            />
          ) : null}
          {store.notice() ? (
            <Banner
              text={store.notice() ?? ''}
              variant="info"
              animateIn={false}
              testID="host-notice"
              action={{ label: copy.dismiss, onPress: () => store.clearNotice() }}
            />
          ) : null}
          {store.error() ? (
            <Banner
              text={store.error() ?? ''}
              variant="error"
              testID="host-error"
              action={{ label: copy.dismiss, onPress: () => store.clearError() }}
            />
          ) : null}

          {/* 待应答的审批：AI 就卡在它上面等着，放在消息之上、且不随面板切换消失 */}
          {store.interactions().length > 0 ? (
            <View style={{ paddingHorizontal: 20, paddingVertical: 8, gap: 8 }}>
              {store.interactions().map((item) => (
                <Card variant="tool" padding="sm">
                  <View style={{ gap: 4 }}>
                    <Text class="text-foreground" style={{ fontSize: 13, fontWeight: 600 }}>
                      {copy.hostApproval} · {item.type}
                    </Text>
                    <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                      {previewOf(item.data)}
                    </Text>
                    <View style={{ flexDirection: 'row', gap: 8 }}>
                      <Button
                        label={copy.allow}
                        size="sm"
                        variant="primary"
                        onPress={() => void store.answer(item.requestId, { value: '允许' })}
                      />
                      <Button
                        label={copy.deny}
                        size="sm"
                        variant="danger"
                        onPress={() => void store.answer(item.requestId, { value: '拒绝' })}
                      />
                    </View>
                  </View>
                </Card>
              ))}
            </View>
          ) : null}

          {store.status() !== 'ready' ? (
            <EmptyState
              title={store.status() === 'error' ? copy.hostEngineError : copy.hostOpening}
            />
          ) : panel() === 'providers' ? null : panel() === 'models' ? (
            <HostModelPanel store={store} onOpenProviders={() => panel.set('providers')} />
          ) : store.current() ? (
            <HostMessages
              store={store}
              isExpanded={isExpanded}
              onToggle={toggle}
            />
          ) : (
            <View style={{ flex: 1, alignItems: 'center', justifyContent: 'center', gap: 6 }}>
              <Text class="text-foreground" style={{ fontSize: 20, fontWeight: 600 }}>
                {copy.appName}
              </Text>
              <Text class="text-muted-foreground" style={{ fontSize: 13 }}>
                {copy.hostWelcomeHint}
              </Text>
            </View>
          )}

          {/*
           * Provider 面板单独一个绑定：绑定重算是**整块重插**（见 provider-panel.tsx 文件头）。
           * 跟上面那串挤在一起的话，任何使 `store.current()` 变动的事（后台一轮跑完、切会话）
           * 都会把正在填的表单连同密钥一起换掉。
           */}
          {store.status() === 'ready' && panel() === 'providers' ? (
            <HostProviderPanel store={store} />
          ) : null}

          {store.status() === 'ready' ? <HostComposer store={store} /> : null}
        </View>
      </View>
    </View>
  )
}

/**
 * 改名条：主区工具栏下面的一条输入行。
 *
 * 写成真组件（不是页内一段函数返回的子树）且内部自己管 `draft`：父绑定只读 `renaming()`，
 * 输入过程中不会重算 —— 否则原生 `Input` 会被整块重插，只剩第一个字符（§8.9 那个坑）。
 */
function RenameBar(props: { store: HostStore; session: HostSession; onDone: () => void }) {
  const draft = signal(props.session.title ?? '')
  const busy = signal(false)
  const submit = async (): Promise<void> => {
    if (busy()) return
    busy.set(true)
    const ok = await props.store.renameSession(props.session.id, draft())
    busy.set(false)
    if (ok) props.onDone()
  }
  return (
    <View
      testID="host-rename-bar"
      style={{
        flexDirection: 'row',
        alignItems: 'center',
        gap: 8,
        paddingHorizontal: 16,
        paddingVertical: 8,
        borderBottomWidth: 1,
        borderColor: color('border'),
      }}
    >
      <TextField
        testID="host-rename-input"
        value={draft()}
        stretch={true}
        submitBehavior="submit"
        placeholder={copy.hostRenamePlaceholder}
        onChange={(value) => draft.set(value)}
        onSubmit={() => void submit()}
      />
      <Button
        testID="host-rename-save"
        label={copy.hostRenameSave}
        size="sm"
        variant="primary"
        disabled={busy()}
        onPress={() => void submit()}
      />
      <Button
        testID="host-rename-cancel"
        label={copy.cancel}
        size="sm"
        variant="ghost"
        onPress={props.onDone}
      />
    </View>
  )
}

/** 审批卡的正文预览：`data` 的形状由引擎决定，这里只保证「有内容可核对」。 */
function previewOf(data: unknown): string {
  if (typeof data === 'string') return data
  if (data && typeof data === 'object') {
    const record = data as Record<string, unknown>
    for (const key of ['command', 'question', 'description', 'reason', 'text']) {
      const value = record[key]
      if (typeof value === 'string' && value.trim()) return value
    }
    return JSON.stringify(data)
  }
  return ''
}
