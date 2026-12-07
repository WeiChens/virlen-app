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
// 会话也是：`setSessionModel` / `setSessionEffort` 写的是**会话自己**那一行，端级默认不动。
let currentModel = 'm1'
let sessionModel = 'm1'
let sessionEffort = ''

const summary = (): Record<string, unknown> => ({
  ok: true,
  dbPath: 'x.db',
  demo: false,
  workspace: '/w',
  providerName: 'DeepSeek',
  model: currentModel,
})

/** 与 Rust 侧 `session_view` 同形：`effort` 是会话级原值，`effortEffective` 才是实际下发的。 */
const sessionView = (): Record<string, unknown> => ({
  id: 's1',
  title: '会话一',
  createdAt: 1,
  updatedAt: 2,
  workspace: '/w',
  model: sessionModel,
  providerId: 'p1',
  providerName: 'DeepSeek',
  effort: sessionEffort,
  effortEffective: sessionEffort || 'low',
  effortOptions: ['low', 'high'],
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
    JSON.stringify({
      ok: true,
      sessions: [
        { id: 's1', title: '会话一', createdAt: 1, updatedAt: 2, workspace: '/w', model: sessionModel },
      ],
    }),
  openSession: async () => JSON.stringify({ ok: true, session: sessionView(), messages: [] }),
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
        // 两家启用的（气泡按家分组）、一家停用的（不进清单）、一家没密钥的（项禁用 + 组头小标）
        {
          id: 'p2',
          name: 'openCode',
          type: 'openai',
          enabled: false,
          hasKey: true,
          models: ['x1'],
        },
        {
          id: 'p3',
          name: 'LongCat',
          type: 'openai',
          enabled: true,
          hasKey: true,
          models: ['deepseek-v3', 'kimi-k2'],
        },
        {
          id: 'p4',
          name: 'NoKey',
          type: 'openai',
          enabled: true,
          hasKey: false,
          models: ['ghost'],
        },
      ],
    }),
  useModel: async (_providerId: string, modelId: string) => {
    currentModel = modelId
    return JSON.stringify(summary())
  },
  setSessionModel: async (_sessionId: string, _providerId: string, modelId: string) => {
    sessionModel = modelId
    return JSON.stringify({ ...summary(), session: sessionView() })
  },
  setSessionEffort: async (_sessionId: string, effort: string) => {
    sessionEffort = effort
    return JSON.stringify({ ...summary(), session: sessionView() })
  },
  providers: async () => JSON.stringify({ ok: true, providers: [] }),
  // 侧栏文件树在 openSession 后会自己拉一页（本用例不看树，回空表就够）
  listFiles: async () => JSON.stringify({ ok: true, entries: [], total: 0 }),
  providerCatalog: () =>
    JSON.stringify({ ok: true, types: [], templates: [] }),
} as unknown as HostEngine

const store = new HostStore({ engine })
void store.open()

function Harness() {
  return (
    <View class="flex-1">
      <HostScreen store={store} />
    </View>
  )
}

mount(() => <Harness />)
