// 开发用外壳（不在 App 的模块图里，`nsh build` 不会打包它）。
//
// 目的：让「模型面板」在真窗口之前也有可点的断言 —— 点另一个模型后，高亮与标题行都要真的换掉。
//
// 这里用**替身引擎**而不是真引擎：真引擎的模型目录来自本机库（无头环境是空表），面板永远只有空态；
// 要验「点一下 → 标题行换掉」必须喂一份目录。替身只在无头用例里活着，不打包。

import { mount, View } from 'nsh'
import { HostScreen } from '../screens/host'
import { HostStore } from '../state/host'
import type { HostEngine } from 'virlen-nsh-native'

// 替身是**有状态的**：`useModel` 之后 `models()` 的 `current` 跟着变（否则切完重新拉清单会把高亮退回去）。
let currentModel = 'm1'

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
  sessions: async () => JSON.stringify({ ok: true, sessions: [] }),
  openSession: async () => JSON.stringify({ ok: true, session: { id: 's1' }, messages: [] }),
  send: async () => JSON.stringify({ ok: true }),
  cancel: () => JSON.stringify({ ok: true }),
  answer: async () => JSON.stringify({ ok: true }),
  importSettings: async () => JSON.stringify({ ok: true, demo: false }),
  models: async () =>
    JSON.stringify({
      ok: true,
      demo: false,
      current: { providerId: 'p1', modelId: currentModel },
      providers: [
        { id: 'p1', name: 'DeepSeek', type: 'openai', enabled: true, hasKey: true, models: ['m1', 'm2'] },
        { id: 'p2', name: 'openCode', type: 'openai', enabled: false, hasKey: true, models: ['x1'] },
      ],
    }),
  useModel: async (_providerId: string, modelId: string) => {
    currentModel = modelId
    return JSON.stringify({
      ok: true,
      dbPath: 'x.db',
      demo: false,
      workspace: '/w',
      providerName: 'DeepSeek',
      model: modelId,
    })
  },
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
