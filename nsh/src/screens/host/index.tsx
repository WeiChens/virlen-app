// 本机模式的桌面骨架（S0 第 2 步的界面形态）：标题栏 + 侧栏（会话）+ 主区（对话）。
//
// 与桌面端 `chat-view` 的分工一样：左栏只放「有哪些会话」与出口，主区放工具栏、消息流、
// 输入区。与客端的 `Shell` 不是一份东西 —— 那边是「手机连电脑」的两种自适应骨架（单列 / 双栏），
// 这里就是桌面端本身，侧栏常驻（可拖宽 / 可收起，见 §8.13）。

import { Text, View, effect, keymap, signal, untracked } from 'nsh'
import type { InputRef } from 'nsh'
// 拖宽侧栏用的是 base 的布局原语（与 `List` / `Scroll` 同类，不是我们重包一层的那种控件）：
// 拖动由核心逐帧处理，不复回 JS（§8.13）
import { ResizablePanel, ResizablePanelGroup } from 'nsh/base'
// 窗口有没有拿到键盘焦点是做「要不要弹系统通知」的唯一判据（`windowState()` 在组件外读不到）
import { focusedWindow } from 'nsh/desktop'
// 主题是引擎级的（`setColorScheme`）：深浅色不经过我们自己那套 token 重算
import { setColorScheme } from 'nsh'
import { copy } from '../../domain/copy'
import { interactionHeadline } from '../../domain/interaction-view'
import { hostInteractionDTO } from '../../domain/host-interaction'
import { showMainWindow } from '../../desktop/shell'
import { shouldNotify } from '../../domain/host-notify'
import {
  HOST_SIDEBAR_MAX_WIDTH,
  HOST_SIDEBAR_MIN_WIDTH,
  clampHostSidebarWidth,
} from '../../domain/layout'
import type { HostSearchHit, HostSession, HostStore } from '../../state/host'
import { DEFAULT_PREFS, loadPrefs, savePrefs, type UiPrefs } from '../../state/ui-prefs'
import { Banner, Button, EmptyState, IconButton, Logo, TextField, ToastHost } from '../../ui'
import { showToast } from '../../ui/toast'
import { color, font } from '../../ui/tokens'
import { HostComposer } from './composer'
import { HostCompressPanel } from './compress-panel'
import { HostInteractionCards } from './interactions'
import { HostMessages } from './messages'
import { HostModelPanel } from './model-panel'
import { HostSearchPanel } from './search-panel'
import { HostSettingsSheet, type SettingsGroup } from './settings-sheet'
import { HostSidebar } from './sidebar'
import { HostWorkspacePanel } from './workspace-panel'
import { HostNotifier, systemNotifications, type NotificationSink } from './notifier'

/** 主区五种形态：对话 / 消息检索 / 模型清单 / 上下文压缩 / 工作目录（设置是右侧抽屉，不占主区）。 */
type Panel = 'chat' | 'search' | 'models' | 'compress' | 'workspace'

export interface HostScreenProps {
  store: HostStore
  /** 回配对 / 客端页（本机模式是首页之后，这是唯一的出口）。 */
  onOpenConnect: () => void
  onOpenDiagnostics: () => void
  /** 通知出口（用例注入替身；默认走系统通知，见 `notifier.ts` 文件头）。 */
  notifications?: NotificationSink
  /**
   * 窗口现在在不在前台（「要不要弹通知」的唯一判据）。
   *
   * 可注入是为了**能测**：`focusedWindow()` 在真机跑用例时窗口是有焦点的，
   * 「后台才弹」这条分支永远走不到；nsh 也没有窗口级 `blur()` 能让它失焦。
   * 与 `notifications` 同一个模式：平台事实从外面进来，页面只做判断。
   */
  foreground?: () => boolean
}

export function HostScreen(props: HostScreenProps) {
  const store = props.store
  /** 主区形态：模型清单与上下文压缩都占满主区。 */
  const panel = signal<Panel>('chat')
  /** 设置抽屉开着吗（右侧抽屉，见 `settings-sheet.tsx`）。 */
  const settingsOpen = signal(false)
  /** 抽屉停在哪个分组（关掉再开还是上一次那页，与桌面端同一习惯）。 */
  const settingsGroup = signal<SettingsGroup>('data')
  /** 工具卡的展开态按行 key 记（行内不留状态：`List` 会回收单元格）。 */
  const expandedKeys = signal<ReadonlySet<string>>(new Set<string>())
  /** 正在改名的会话（`null` = 没有改名条）。 */
  const renaming = signal<HostSession | null>(null)
  /**
   * 侧栏宽度与收起态（存进 nsh 的 `Storage`，见 `state/ui-prefs.ts`）。
   *
   * 先给默认值再异步读：读存储不该挡住首帧，读出值到了就换（宽 260 → 上回拖到的宽度）。
   */
  const prefs = signal<UiPrefs>(DEFAULT_PREFS)
  void loadPrefs().then((loaded) => prefs.set(loaded))
  /** 侧栏搜索框的 ref（`mod+k` 把焦点送进去；普通变量：它不参与渲染）。 */
  let sidebarSearch: InputRef | null = null

  /**
   * 写偏好：先改 signal（界面立即跟手）再落盘。
   *
   * 落盘失败不往上抛：侧栏宽度存不下来不影响对话，把它变成弹窗只会挡住真正要报的错。
   */
  const savePrefsQuietly = (next: UiPrefs): void => {
    prefs.set(next)
    void savePrefs(next).catch(() => {})
  }

  const toggleSidebar = (): void => {
    savePrefsQuietly({ ...prefs(), sidebarCollapsed: !prefs().sidebarCollapsed })
  }

  /**
   * 展开态：工具卡与「正文折叠」按记录走；**思考块的默认值与设置相反**（`hideToolCallThink`）——
   * 关掉「隐藏思考过程」的人希望一进来就看到思考，而不是每条都去点一下。
   *
   * 所以这个集合对思考块是「例外」而非「白名单」：默认展开时，记在集合里表示被手动收起。
   */
  const isExpanded = (key: string): boolean => {
    const defaultOpen = key.endsWith(':reasoning') && store.settings()?.hideToolCallThink === false
    const toggled = expandedKeys().has(key)
    return defaultOpen ? !toggled : toggled
  }
  const toggle = (key: string): void => {
    const next = new Set(expandedKeys())
    if (next.has(key)) next.delete(key)
    else next.add(key)
    expandedKeys.set(next)
  }

  /**
   * `notice` → Toast：这类文案是「刚才那一下成功了」的**一次性确认**，
   * 不该占着主区一条 Banner 等用户去关（那是错误的语义，18 篇 §3.3）。
   *
   * 读一次就清掉（`untracked`）：否则同一句会被下一次重算再弹一遍。
   */
  effect(() => {
    const text = store.notice()
    if (!text) return
    showToast(text)
    untracked(() => store.clearNotice())
  })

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

  /** 点一条检索命中：回对话区，并把消息流滚到那一条（跳转细节在 store 里）。 */
  const openHit = (hit: HostSearchHit): void => {
    expandedKeys.set(new Set())
    renaming.set(null)
    panel.set('chat')
    void store.jumpToHit(hit)
  }

  // ==================== 系统通知（P2-9）====================

  const notifier = new HostNotifier(props.notifications ?? systemNotifications)
  /** 平台事实：默认读窗口焦点，用例可注入（见 `HostScreenProps.foreground`）。 */
  const readForeground = props.foreground ?? ((): boolean => focusedWindow() !== null)
  /**
   * 窗口现在在不在前台。
   *
   * 用普通变量 + 一条独立 effect 维护，而**不是**在通知 effect 里直接读 `focusedWindow()`：
   * 那是响应式的，读它会让「窗口失焦」这件与对话无关的事重跑通知逻辑，把上一轮再弹一遍。
   * （注入的固定函数不追踪任何信号，effect 只跑一次 —— 这正是用例想要的效果。）
   */
  let foreground = readForeground()
  effect(() => {
    foreground = readForeground()
  })

  /** 按 id 开会话（从通知进来）：窗口可能正藏在托盘里，先叫回来；列表里已删就什么都不做。 */
  const openSessionById = (sessionId: string): void => {
    showMainWindow()
    const session = store.sessions().find((item) => item.id === sessionId)
    if (session) openSession(session)
  }

  /** 一轮跑完 / 出错 → 一条提醒（`takeRunEnded` 读完即清：切页回来不补弹）。 */
  effect(() => {
    const ended = store.takeRunEnded()
    // 设置 → 聊天 → 完成通知：关掉就什么都不弹（审批卡是另一条路，不受它管）
    if (store.settings()?.notifyOnComplete === false) return
    if (!ended || !shouldNotify({ focused: foreground })) return
    void notifier.completed(ended)
  })

  /**
   * 外观：主题跟着设置走。
   *
   * 快照还没读到时什么都不做（默认跟随系统）：先把窗口刷成浅色再跳回深色，是肉眼可见的闪一下。
   */
  effect(() => {
    const theme = store.settings()?.theme
    if (theme) setColorScheme(theme)
  })

  /**
   * 启动就读一次设置：外观 / 完成通知 / 快捷输入 / 自动压缩都靠它 ——
   * 等用户点开设置才读的话，前三项在第一次打开前全是默认值。
   */
  effect(() => {
    if (store.status() !== 'ready' || store.settings()) return
    void store.loadSettings()
  })

  /**
   * 审批：**对账而不是事件** —— 列表里新出现的弹一条，消失的收掉那一条。
   *
   * 用对账的理由：卡片可能因为重拉 / 切会话整批换代，按「新增 / 消失」比对，重连与引擎
   * 重发都不会漏、也不会重复。不在展示范围内的审批压根不会进 `interactions`（见 store
   * 的 `applyRaw`），所以本端只提醒当前会话的那一张。
   */
  const announced = new Set<string>()
  effect(() => {
    const items = store.interactions()
    const alive = new Set(items.map((item) => item.requestId))
    for (const item of items) {
      if (announced.has(item.requestId)) continue
      announced.add(item.requestId)
      if (!shouldNotify({ focused: foreground })) continue
      void notifier.approval({
        requestId: item.requestId,
        sessionId: item.sessionId,
        title: store.current()?.title ?? '',
        // 说卡片**是什么**（「执行命令」/「终端内确认」/「AI 提问」），不把引擎的类型名抛给用户
        kind: interactionHeadline(hostInteractionDTO(item)).label,
      })
    }
    for (const id of [...announced]) {
      if (alive.has(id)) continue
      announced.delete(id)
      void notifier.closeApproval(id)
    }
  })

  // 点通知 → 打开那个会话（认不出来的 id 由通知器滤掉）。
  // 组件体只执行一次，所以监听不需要释放。
  notifier.onPress(openSessionById)

  const showPanel = (next: Panel): void => {
    if (panel() === next) {
      panel.set('chat')
      return
    }
    panel.set(next)
    if (next === 'models') void store.loadCatalog()
    // 压缩面板要现算的占用（另一个会话 / 刚发过消息 → 不读就会拿着一份旧数字）
    if (next === 'compress') void store.loadContext()
  }

  /**
   * 切设置分组（抽屉已开着时点左列）。
   *
   * 模型服务的目录只拉一次；清单每次都拉（别处的写操作也可能改过 `providers`）。
   */
  const selectSettingsGroup = (group: SettingsGroup): void => {
    settingsGroup.set(group)
    if (group === 'storage') void store.loadStorage()
    if (group !== 'providers') return
    void store.loadProviderCatalog()
    void store.loadProviders()
  }

  /** 开抽屉：设置每次都现读（共库时另一个进程随时可能改过同一张表）。 */
  const openSettings = (group: SettingsGroup): void => {
    selectSettingsGroup(group)
    settingsOpen.set(true)
    void store.loadSettings()
  }

  /** 工具栏标题：当前会话名；没选中就是「新对话」（桌面端同样的口径）。 */
  const title = (): string => {
    const current = store.current()
    if (!current) return copy.hostWelcomeTitle
    return current.title || copy.untitledSession
  }

  /** 模型按钮的字：有会话就显示**这个会话**的模型（端级默认在面板里看）。 */
  const modelLabel = (): string => store.current()?.model || store.info()?.model || copy.hostModels

  /**
   * 快捷键：在 `HostScreen` 的组件体里一次绑完 —— 它比侧栏与各面板活得久，
   * 不会随面板切换反复解绑重绑。键位表在 `DESIGN.md` §8（唯一源）。
   *
   * 四颗都用 `when: "always"`（输入框里也生效）：
   * - 本端输入框是**纯文本**（没有 Ctrl+B 粗体 / Ctrl+K 行内跳转这类含义），
   *   而 `mod+n/p/b/k` 也都不是打字、挪光标、删除、剪切复制粘贴类的键 —— 不会抢字；
   * - 反面：用 `notEditing` 会有个真陷阱 —— 侧栏收起后焦点仍留在**已隐藏的搜索框**里
   *   （macOS 上按按钮不移焦点），快捷键会一直失效到用户再去点别处。
   *
   * 真正需要让路的是 `escape`：**没开面板就不绑**，输入框里的 Esc（取消输入法组合）照旧。
   */
  keymap.bind('mod+n', () => newSession(), { when: 'always' })
  keymap.bind('mod+p', () => showPanel('search'), { when: 'always' })
  keymap.bind('mod+b', () => toggleSidebar(), { when: 'always' })
  keymap.bind(
    'mod+k',
    () => {
      // 收起时先展开：焦点要送到看得见的地方（实测同一轮就能聚焦，不必等下一帧）
      if (prefs().sidebarCollapsed) savePrefsQuietly({ ...prefs(), sidebarCollapsed: false })
      sidebarSearch?.focus()
    },
    { when: 'always' },
  )

  /**
   * 面板开着才绑 Escape（检索面板自己处理逐级退，模型 / Provider 只有「关」）。
   *
   * 用 `effect` 按 `panel()` 重绑：一直绑着的话，对话区的 Esc 会被吃掉（输入法组合期靠它取消）。
   */
  effect(() => {
    const open = panel()
    if (open === 'chat' || open === 'search') return
    return keymap.bind('escape', () => panel.set('chat'), { when: 'always' })
  })

  return (
    <View class="flex-1 bg-background" testID="host-screen" style={{ position: 'relative' }}>
      {/*
       * 窗口条不在这一层：它在 `App.tsx` 的根上（B3）—— 桌面端任何一页都有顶条，
       * 而它同时是整窗唯一的拖动区。本页只管「侧栏 + 主区」。
       */}
      {/*
       * 侧栏拖宽：`ResizablePanelGroup` 把拖动放在核心逐帧做（不回 JS），松手才 `onResize` 一次；
       * 收起不是「宽 0」，是面板 `visible=false` —— 那才是真不占位置（拖到 0 还留着一条可拖的带）。
       */}
      <ResizablePanelGroup
        axis="horizontal"
        class="flex-1"
        handleClass="bg-border group"
        handleAccessibilityLabel={copy.hostSidebarResize}
        /*
         * 手柄拇指（§8.13 只画了 1pt 细线，用户没理由知道那里能拖）：静止完全透明，
         * 指针进到这条带上才显形（`group` 在指示线上，拇指跟着它的 hover 亮）。
         * 用框架自带的拇指而不是 `renderHandle`：后者的插槽是**内容尺寸**且贴在顶边，
         * `flex: 1` 撑不开、`position: absolute` 会脱离指示线去对根容器定位（实测两轮）。
         */
        handleThumbClass="bg-muted-foreground rounded-full w-1 h-8 opacity-0 group-hover:opacity-40"
        onResize={(event) => {
          const width = event.sizes[0]
          if (typeof width === 'number') {
            savePrefsQuietly({ ...prefs(), sidebarWidth: clampHostSidebarWidth(width) })
          }
        }}
      >
        <ResizablePanel
          size={prefs().sidebarWidth}
          minSize={HOST_SIDEBAR_MIN_WIDTH}
          maxSize={HOST_SIDEBAR_MAX_WIDTH}
          visible={!prefs().sidebarCollapsed}
          testID="host-sidebar-panel"
        >
          <HostSidebar
            store={store}
            currentId={() => store.current()?.id ?? null}
            onOpen={openSession}
            onNewSession={newSession}
            onRename={(session) => renaming.set(session)}
            searchInputRef={(node) => {
              sidebarSearch = node
            }}
            onOpenConnect={props.onOpenConnect}
            onOpenDiagnostics={props.onOpenDiagnostics}
          />
        </ResizablePanel>

        <ResizablePanel>
          <View class="flex-1" testID="host-main">
            <View
              class="bg-background"
              style={{
                // 桌面端 `--chat-toolbar-h` 就是 42（内距 `0 8`、元素间 `gap: 8`）
                height: 42,
                flexDirection: 'row',
                alignItems: 'center',
                gap: 8,
                paddingHorizontal: 8,
                borderBottomWidth: 1,
                borderColor: color('border'),
              }}
            >
              {/* 收起后唯一能把它叫回来的入口：它在主区工具栏，平时一直在（桌面端 32×32 / 字形 18） */}
              <IconButton
                testID="host-sidebar-toggle"
                name="panel"
                label={prefs().sidebarCollapsed ? copy.hostSidebarShow : copy.hostSidebarHide}
                size={32}
                iconSize={18}
                tooltip={prefs().sidebarCollapsed ? copy.hostSidebarShow : copy.hostSidebarHide}
                onPress={toggleSidebar}
              />
              <Text
                testID="host-title"
                class="text-foreground"
                style={{ flex: 1, fontSize: font('base'), fontWeight: 600, numberOfLines: 1 }}
              >
                {title()}
              </Text>
              {/*
               * 会话级动作：没会话时连入口都不长出来（点开会是空面板）。
               *
               * 三档形状与桌面端对齐（09 §3.2）：**带数据的**（目录 / 模型）是
               * 「描边 + 文字」的 `outline`（桌面端 `.workspace-btn`：高 28 / 圆角 5 / 12pt），
               * **纯动作**（压缩 / 搜索 / 设置）是 28×28 图标按钮 + tooltip。
               */}
              {store.current() ? (
                <Button
                  testID="host-workspace"
                  label={copy.hostWorkspace}
                  icon="folder"
                  size="sm"
                  variant={panel() === 'workspace' ? 'secondary' : 'outline'}
                  onPress={() => showPanel('workspace')}
                />
              ) : null}
              {store.current() ? (
                <IconButton
                  testID="host-compress"
                  name="stats"
                  size={28}
                  label={copy.hostCompress}
                  tooltip={copy.hostCompress}
                  active={panel() === 'compress'}
                  onPress={() => showPanel('compress')}
                />
              ) : null}
              <IconButton
                testID="host-search"
                name="search"
                size={28}
                label={copy.hostSearch}
                tooltip={copy.hostSearch}
                active={panel() === 'search'}
                onPress={() => showPanel('search')}
              />
              <Button
                testID="host-models"
                label={modelLabel()}
                size="sm"
                variant={panel() === 'models' ? 'secondary' : 'outline'}
                onPress={() => showPanel('models')}
              />
              <IconButton
                testID="host-settings"
                name="settings"
                size={28}
                label={copy.hostSettings}
                tooltip={copy.hostSettings}
                active={settingsOpen()}
                onPress={() => {
                  if (settingsOpen()) settingsOpen.set(false)
                  else openSettings(settingsGroup())
                }}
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
                  onPress: () => openSettings('providers'),
                }}
              />
            ) : null}
            {/* “已复制 / 已放回输入框”这类**确认**走 Toast（屏幕正中、1.6s 自散，见本组件里的 effect）；
                Banner 只留给「要认真读、不自动消失」的错误（18 篇 §3.3） */}
            {store.error() ? (
              <Banner
                text={store.error() ?? ''}
                variant="error"
                testID="host-error"
                action={{ label: copy.dismiss, onPress: () => store.clearError() }}
              />
            ) : null}

            {/* 待应答的交互（命令 / 脚本、MCP、AI 提问三类）：AI 就卡在它上面等着。
                对话面板里它进消息流 footer（跟着正文滚、与桌面端同形，见 `messages.tsx` 的
                `InteractionsFooter`）；**其余四个面板里仍挂在这里** —— 用户去翻一眼模型清单 /
                检索 / 压缩 / 工作目录，回来还得能接着答，而那几个面板没有消息流可挂。
                两处不会同时出现（`panel()` 已经互斥），所以不存在“两张卡”。 */}
            {panel() !== 'chat' && store.interactions().length > 0 ? (
              <View style={{ paddingLeft: 20, paddingTop: 4, paddingBottom: 8 }}>
                <HostInteractionCards store={store} />
              </View>
            ) : null}

            {store.status() !== 'ready' ? (
              <EmptyState
                title={store.status() === 'error' ? copy.hostEngineError : copy.hostOpening}
              />
            ) : panel() === 'search' || panel() === 'compress' || panel() === 'workspace' ? null : panel() === 'models' ? (
              <HostModelPanel store={store} onOpenProviders={() => openSettings('providers')} />
            ) : store.current() ? (
              <HostMessages
                store={store}
                isExpanded={isExpanded}
                onToggle={toggle}
              />
            ) : (
              /*
               * 欢迎态（09 §3.4）：logo 56 + 0.5s 缩放入场，标题 22/600，副标题 14；
               * 整块上移 80（桌面端 `.welcome-layout` 的 `padding-bottom: 80`）—— 视觉重心略高于正中。
               */
              <View
                style={{ flex: 1, alignItems: 'center', justifyContent: 'center', gap: 24, paddingBottom: 80 }}
              >
                <Logo size={56} animateIn={true} />
                <View style={{ alignItems: 'center', gap: 8 }}>
                  <Text class="text-foreground" style={{ fontSize: font('4xl'), fontWeight: 600 }}>
                    {copy.appName}
                  </Text>
                  <Text class="text-muted-foreground" style={{ fontSize: font('base') }}>
                    {copy.hostWelcomeHint}
                  </Text>
                </View>
              </View>
            )}

            {/*
             * 检索面板单独一个绑定：它里面有输入框，挤在上面那串绑定里的话，
             * 任何使 `store.current()` 变动的事（切会话 / 一轮跑完）都会把输入框连同已输入的关键词重插（§8.9）。
             */}
            {store.status() === 'ready' && panel() === 'search' ? (
              <HostSearchPanel store={store} onOpen={openHit} onClose={() => panel.set('chat')} />
            ) : null}

            {/*
             * 设置抽屉：自己一块绑定（里面有一整张表单）。
             * `open` / `group` 传**取值函数**：在这里读成值，开关 / 切分组会把整张表单（连同草稿）重插。
             */}
            {store.status() === 'ready' ? (
              <HostSettingsSheet
                store={store}
                open={() => settingsOpen()}
                group={() => settingsGroup()}
                onGroup={selectSettingsGroup}
                onClose={() => settingsOpen.set(false)}
              />
            ) : null}

            {/* 压缩面板：与上面两组同理单独绑定（里面有按当前占用变禁用的按钮） */}
            {store.status() === 'ready' && panel() === 'compress' ? (
              <HostCompressPanel store={store} onClose={() => panel.set('chat')} />
            ) : null}

            {/*
             * 工作目录面板：里面有输入框，必须独立绑定（同在父级里的任何变动都会把它重插）。
             * 「新建对话」直接走本页的 `newSession`：它已经负责切回对话区与清跳转。
             */}
            {store.status() === 'ready' && panel() === 'workspace' ? (
              <HostWorkspacePanel
                store={store}
                onClose={() => panel.set('chat')}
                onNewSession={newSession}
              />
            ) : null}

            {/* 输入区一直在（与桌面端同）：面板开着的时候它也在下面，切会话时别把键盘从面板里抢走 */}
            {store.status() === 'ready' ? (
              <HostComposer store={store} focusOnSwitch={panel() === 'chat'} />
            ) : null}
          </View>
        </ResizablePanel>
      </ResizablePanelGroup>
      {/* 一次性提示的宿主：放在本页根上（本机模式是提示的唯一生产者；
          挂在 `App` 根上时无头用例的窗根不是 App，断言就什么都看不到） */}
      <ToastHost />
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
  // Esc = 取消（与页面里的约定一致：Esc 只退「最上一层」，不改数据）
  keymap.bind('escape', () => props.onDone(), { when: 'always' })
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
