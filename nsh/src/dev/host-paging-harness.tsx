// 开发用外壳（不在 App 的模块图里，`nsh build` 不会打包它）。
//
// 目的：在真窗口之前钉住「长会话只取尾部窗口 + 往上加载更早」这一段 —— 开会话只回一页，
// 顶部那枚「加载更早的消息」点一下补一页，到底后它自己消失。
//
// 真引擎在无头环境是空库（没有几千条消息可翻），所以这里用替身喂两页。

import { mount, View } from 'nsh'
import { HostScreen } from '../screens/host'
import { HostStore } from '../state/host'
import type { HostEngine } from 'virlen-nsh-native'

/**
 * 尾部窗口：开会话时只回这一页（真实长会话的形状）。
 *
 * 前面那 40 条填充不是装饰：内容必须比视口高得多，否则 `onLoadMoreAtStart` 会在一开屏就
 * 自动补页（短内容里起点与终点重合），用例就看不到「点顶部那枚」这一步了。
 */
const FILLER = Array.from({ length: 40 }, (_, index) => ({
  id: `f${index}`,
  role: index % 2 === 0 ? 'user' : 'assistant',
  content: `填充第 ${index + 1} 条\n第二行让每行高一点`,
  timestamp: index + 1,
}))
const TAIL = [
  ...FILLER,
  { id: 'm3', role: 'user', content: '最新的一条', timestamp: 100 },
  { id: 'm4', role: 'assistant', content: '最新的回复', timestamp: 101 },
]

/** 更早的一页：只有一页，取完就到底。 */
const OLDER = [
  { id: 'm1', role: 'user', content: '很早的一条', timestamp: 1 },
  { id: 'm2', role: 'assistant', content: '很早的回复', timestamp: 2 },
]

const sessionView = (): Record<string, unknown> => ({
  id: 's1',
  title: '长会话',
  createdAt: 1,
  updatedAt: 2,
  workspace: '/w',
  model: 'm1',
  providerId: 'p1',
  providerName: 'DeepSeek',
  working: false,
})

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
  sessions: async () =>
    JSON.stringify({ ok: true, sessions: [sessionView()] }),
  openSession: async () =>
    JSON.stringify({
      ok: true,
      session: sessionView(),
      messages: TAIL,
      hasMore: true,
      oldestRowid: 3,
    }),
  // 游标不再被检查：只有一页，回完就到底（`hasMore: false`）
  olderMessages: async () =>
    JSON.stringify({ ok: true, messages: OLDER, hasMore: false, oldestRowid: 1 }),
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
