// 开发用外壳（不在 App 的模块图里，`nsh build` 不会打包它）。
//
// 目的：让桌面骨架的「侧栏换会话」在真窗口之前也有可点的断言 —— 点另一行，标题与消息区都要跟着换。
// 真引擎在无头环境是空库（没有两条会话可点），所以这里用替身引擎喂两条。

import { mount, View } from 'nsh'
import { HostScreen } from '../screens/host'
import { HostStore } from '../state/host'
import type { HostEngine } from 'virlen-nsh-native'

interface FakeSession {
  id: string
  title: string
  createdAt: number
  updatedAt: number
}

const SESSIONS: FakeSession[] = [
  { id: 's1', title: '会话一', createdAt: 1, updatedAt: 1_700_000_000_000 },
  { id: 's2', title: '会话二', createdAt: 2, updatedAt: 1_700_000_100_000 },
]

const TEXTS: Record<string, string> = {
  s1: '这是会话一的消息',
  s2: '这是会话二的消息',
}

/** 会话二的正文：用户 / 助手 / 工具 / 助手，用来在真窗口前看清三类气泡与工具卡。 */
function messagesOf(sessionId: string): unknown[] {
  if (sessionId !== 's2') {
    return [{ id: 'm-s1', role: 'user', content: TEXTS.s1, timestamp: 1_700_000_000_000 }]
  }
  return [
    { id: 'u2', role: 'user', content: TEXTS.s2, timestamp: 1_700_000_100_000 },
    {
      id: 'a2',
      role: 'assistant',
      content: '我先查一下当前时间。',
      toolCalls: [{ id: 'call-1', name: 'get_current_time', input: { timezone: 'Asia/Shanghai' } }],
      timestamp: 1_700_000_100_100,
    },
    {
      id: 't2',
      role: 'tool',
      content: '2026-06-12 15:14:42',
      toolCallId: 'call-1',
      timestamp: 1_700_000_100_200,
    },
    { id: 'a3', role: 'assistant', content: '现在是 **下午 3:14:42**。', timestamp: 1_700_000_100_300 },
  ]
}

const engine = {
  ready: true,
  onEvent: () => 1,
  removeListener: () => {},
  open: async () =>
    JSON.stringify({
      ok: true,
      dbPath: 'x.db',
      demo: false,
      workspace: '/w',
      providerName: 'DeepSeek',
      model: 'm1',
    }),
  sessions: async () => JSON.stringify({ ok: true, sessions: SESSIONS }),
  openSession: async (sessionId: string | null) => {
    const session = SESSIONS.find((item) => item.id === sessionId) ?? SESSIONS[0]
    return JSON.stringify({
      ok: true,
      session,
      messages: messagesOf(session.id),
      working: false,
    })
  },
  send: async () => JSON.stringify({ ok: true }),
  cancel: () => JSON.stringify({ ok: true }),
  answer: async () => JSON.stringify({ ok: true }),
  importSettings: async () => JSON.stringify({ ok: true, demo: false }),
  models: async () => JSON.stringify({ ok: true, demo: false, current: null, providers: [] }),
  useModel: async () => JSON.stringify({ ok: true, model: 'm1' }),
} as unknown as HostEngine

const store = new HostStore({ engine })
void store.open()

function Harness() {
  return (
    <View class="flex-1">
      <HostScreen store={store} onOpenConnect={() => {}} onOpenDiagnostics={() => {}} />
    </View>
  )
}

mount(() => <Harness />)
