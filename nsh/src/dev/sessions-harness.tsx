// 开发用外壳（不在 App 的模块图里，`nsh build` 不会打包它）。
//
// 目的：让两屏在**真机之前**也有可点的断言 —— 列表的取值函数、行内点击、返回、
// 消息正文渲染、工具卡的折叠/展开、输入区的 Enter/组合/离线。这些坏掉都只表现为
// 「界面不对」，类型检查与 build 看不出来。
//
// 它不复用 `App.tsx` 的编排：那里的入口条件耦合了 `ConnectionStore` 的在线态。
// M5 起下面挂了一条**内存链路**（`createMemoryPair`）当电脑端 ——
// `send` / `cancel` 真的会有应答，`message.added` 也真的会推回来，
// 于是「输入 → 流尾 → 定稿」这条路径在无头环境里能整段跑通。

import { mount, platform, signal, View, windowSize } from 'nsh'
import { Window } from 'nsh/desktop'
import {
  createMemoryPair,
  type MessageDTO,
  type SendParams,
  type SessionSummaryDTO,
} from '../shared/remote/index'
import { openEndpoint } from '../shared/endpoint'
import { ChatScreen } from '../screens/chat'
import { SessionsScreen } from '../screens/sessions'
import { Shell } from '../screens/shell'
import { ChatStore } from '../state/chat'
import { InteractionsStore } from '../state/interactions'
import { SessionsStore } from '../state/sessions'
import { layoutFor, sidebarWidthFor } from '../domain/layout'

const TOOL_OUTPUT = '第一行输出\n第二行输出\n第三行输出'

/** 每个会话的假窗口（顺序即电脑侧给的顺序）。 */
const WINDOWS: Record<string, MessageDTO[]> = {
  busy: [
    { id: 'u1', role: 'user', text: '看看 a.ts 写了什么', createdAt: 1 },
    {
      id: 't1',
      role: 'tool',
      toolName: 'read_file',
      toolArgs: 'src/a.ts',
      toolArgsFull: '{\n  "path": "src/a.ts"\n}',
      text: TOOL_OUTPUT,
      createdAt: 2,
    },
    { id: 'a1', role: 'assistant', text: '它导出的是 `useThing`。', createdAt: 3 },
  ],
  pinned: [{ id: 'u2', role: 'user', text: '另一个会话的问题', createdAt: 4 }],
  offline: [],
}

const sessions = new SessionsStore()
sessions.sessions.set([
  // 顺序照电脑侧给的：置顶那条排第一，即使它更旧（客户端不许重排）
  { id: 'pinned', title: '  ', updatedAt: Date.now() - 3 * 60_000, pinned: true },
  { id: 'busy', title: '正在跑的会话', updatedAt: Date.now() - 60_000, working: true },
  // 链路断开时的样子（发送只挡不丢草案），M5 的输入区用例要用
  { id: 'offline', title: '离线的会话', updatedAt: Date.now() - 120_000 },
])
sessions.loaded.set(true)

const chat = new ChatStore()
const interactions = new InteractionsStore()

/** 假电脑端：只实现外壳会碰到的那四个方法。 */
const [hostTransport, guestTransport] = createMemoryPair()
const host = openEndpoint(hostTransport)
let serverSeq = 0
/** 外壳充当电脑端时收到的应答（用例可断言载荷）。 */
const answers: unknown[] = []
host.endpoint.handle('host.session.subscribe', () => ({ ok: true }))
host.endpoint.handle('host.session.messages', () => ({
  messages: [],
  hasMore: false,
  cursor: null,
}))
host.endpoint.handle('host.session.send', (params) => {
  const p = params as SendParams
  serverSeq += 1
  const messageId = `srv-${serverSeq}`
  // 先推再说：让「乐观行收口」走真实的推送路径（与真电脑端同序）
  host.endpoint.emit('host.event.message.added', {
    sessionId: p.sessionId,
    message: { id: messageId, role: 'user', text: p.text, createdAt: Date.now() },
  })
  return { messageId }
})
host.endpoint.handle('host.session.cancel', () => ({ ok: true }))
host.endpoint.handle('host.interaction.list', () => ({ interactions: [] }))
host.endpoint.handle('host.interaction.answer', (params) => {
  answers.push(params)
  return { accepted: true }
})
const guest = openEndpoint(guestTransport)
chat.attach(guest)
interactions.attach(guest)

// 四张卡片：提问、高风险授权、终端内确认、会话未知的全局卡片。
// 顺序即插入顺序（卡片区按它渲染）。
host.endpoint.emit('host.event.interaction.requested', {
  interaction: {
    interactionId: 'c1',
    sessionId: 'busy',
    kind: 'choice',
    createdAt: 1,
    tier: 'low',
    question: '先改哪一处？',
    options: ['甲', '乙'],
  },
})
host.endpoint.emit('host.event.interaction.requested', {
  interaction: {
    interactionId: 'h1',
    sessionId: 'busy',
    kind: 'authorization',
    createdAt: 2,
    tier: 'high',
    title: '高风险命令',
    desc: 'rm -rf build && pnpm build',
    permName: 'terminal.normal.execute',
    risk: 'dangerous',
  },
})
host.endpoint.emit('host.event.interaction.requested', {
  interaction: {
    interactionId: 't1',
    sessionId: 'busy',
    kind: 'authorization',
    createdAt: 3,
    tier: 'low',
    presentation: 'terminal',
    title: '终端内确认',
    desc: 'npm run test',
  },
})
host.endpoint.emit('host.event.interaction.requested', {
  interaction: {
    interactionId: 'g1',
    sessionId: '',
    kind: 'choice',
    createdAt: 4,
    tier: 'low',
    question: '电脑上有个全局提问',
  },
})

function Harness() {
  const page = signal<'sessions' | 'chat'>('sessions')
  const current = (): SessionSummaryDTO | undefined => {
    const id = sessions.currentId()
    return id ? sessions.sessions().find((item) => item.id === id) : undefined
  }
  const online = (): boolean => current()?.id !== 'offline'
  // 与 App.tsx 同一份判据（`domain/layout.ts`）：用例里的双栏就是页面上的双栏
  const split = (): boolean => layoutFor(platform.desktop, windowSize().width) === 'two-column'

  const list = () => (
    <SessionsScreen
      store={sessions}
      interactions={interactions}
      subtitle="已连接 · 测试电脑 · 链路正常"
      selectedId={split() ? () => sessions.currentId() : undefined}
      onOpen={(session) => {
        sessions.open(session.id)
        // 外壳代替电脑端：给这个会话一份假窗口 + 一份假运行态
        chat.sessionId.set(session.id)
        chat.messages.set(WINDOWS[session.id] ?? [])
        chat.runtimeKnown.set(true)
        chat.runtime.set({ working: session.id === 'busy' })
        page.set('chat')
      }}
      onDisconnect={() => undefined}
    />
  )

  const conversation = () =>
    current() ? (
      <ChatScreen
        store={chat}
        interactions={interactions}
        session={current()!}
        online={online}
        onBack={() => {
          sessions.close()
          page.set('sessions')
        }}
      />
    ) : null

  return (
    <View class="flex-1 bg-background">
      <Shell
        split={split}
        sidebarWidth={() => sidebarWidthFor(windowSize().width)}
        onChatPage={() => page() === 'chat'}
        list={list}
        chat={conversation}
      />
    </View>
  )
}

mount(() => (
  <Window id="main">{Harness}</Window>
))
