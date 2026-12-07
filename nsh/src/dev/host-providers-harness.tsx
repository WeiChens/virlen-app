// 开发用外壳（不在 App 的模块图里，`nsh build` 不会打包它）。
//
// 目的：让「改 key / 加 Provider」在真窗口之前也有可点的断言 —— 新增一家（模板 → 填字段 →
// 拉模型 → 验证 → 保存）之后演示模式要消失、清单要多一行；删一家要两段确认。
//
// 这里用**有状态的替身引擎**：真引擎的配置在本机库里（无头环境是空表），而且「保存 → 重建引擎
// → 回包」这一整条要靠真库才跑得动；要验的是**界面这一层**（表单 → 入参 → 回包 → 清单），替身就够。

import { mount, View } from 'nsh'
import { HostScreen } from '../screens/host'
import { HostStore } from '../state/host'
import type { HostEngine } from 'virlen-nsh-native'

interface FakeProvider {
  id: string
  name: string
  templateName: string
  type: string
  baseUrl: string
  enabled: boolean
  hasKey: boolean
  keyHint: string
  models: string[]
  /** 只活在替身里：回包永远不带它（真引擎也不带） */
  apiKey: string
}

let list: FakeProvider[] = []
let current: { providerId: string; modelId: string } | null = null
let demo = true

/** 回包形状与 `summary_full` 一致（`ok` + summary + `providers` / `current`）。 */
function summary(): string {
  const picked = list.find((item) => item.id === current?.providerId)
  return JSON.stringify({
    ok: true,
    dbPath: 'x.db',
    demo,
    workspace: '/w',
    providerName: picked?.name ?? '',
    model: current?.modelId ?? 'demo',
    current,
    // 与真引擎同口径：清单里没有密钥原文
    providers: list.map(({ apiKey: _key, ...rest }) => rest),
  })
}

const engine = {
  ready: true,
  onEvent: () => 1,
  removeListener: () => {},
  open: async () =>
    JSON.stringify({
      ok: true,
      dbPath: 'x.db',
      demo: true,
      workspace: '/w',
      providerName: '',
      model: 'demo',
    }),
  sessions: async () => JSON.stringify({ ok: true, sessions: [] }),
  openSession: async () => JSON.stringify({ ok: true, session: { id: 's1' }, messages: [] }),
  send: async () => JSON.stringify({ ok: true }),
  cancel: () => JSON.stringify({ ok: true }),
  answer: async () => JSON.stringify({ ok: true }),
  importSettings: async () => JSON.stringify({ ok: false, error: '本机库已有配置，未覆盖' }),
  models: async () => JSON.stringify({ ok: true, demo, current, providers: [] }),
  useModel: async () => JSON.stringify({ ok: true, model: 'm1' }),
  providerCatalog: () =>
    JSON.stringify({
      ok: true,
      types: [
        { type: 'openai', label: 'OpenAI 兼容' },
        { type: 'anthropic', label: 'Anthropic' },
        { type: 'responses', label: 'OpenAI Responses' },
      ],
      templates: [
        { templateName: 'deepseek', label: 'DeepSeek', type: 'openai', baseUrl: 'https://api.deepseek.com' },
        { templateName: 'custom', label: '自定义', type: 'openai', baseUrl: '' },
      ],
    }),
  providers: async () => summary(),
  saveProvider: async (raw: string) => {
    const draft = JSON.parse(raw) as {
      id: string
      name: string
      templateName: string
      type: string
      baseUrl: string
      apiKey: string | null
      models: string[]
      enabled: boolean
    }
    if (!draft.baseUrl.trim()) return JSON.stringify({ ok: false, error: 'Base URL 不能为空' })
    const models = draft.models.map((model) => model.trim()).filter((model) => model.length > 0)
    if (draft.enabled && models.length === 0) {
      return JSON.stringify({
        ok: false,
        error: '启用中的 Provider 至少要有一个模型（可先点「获取模型列表」）',
      })
    }
    const index = list.findIndex((item) => item.id === draft.id)
    const old = index >= 0 ? list[index] : undefined
    const apiKey = draft.apiKey ?? old?.apiKey ?? ''
    const id = draft.id || `prov-${list.length + 1}`
    const next: FakeProvider = {
      id,
      name: draft.name.trim() || draft.type,
      templateName: draft.templateName,
      type: draft.type,
      baseUrl: draft.baseUrl,
      enabled: draft.enabled,
      hasKey: apiKey.trim().length > 0,
      keyHint: apiKey.trim().length > 3 ? `…${apiKey.trim().slice(-4)}` : '',
      models,
      apiKey,
    }
    if (index >= 0) list[index] = next
    else list.push(next)
    demo = false
    if (!current || !list.some((item) => item.id === current!.providerId)) {
      current = { providerId: id, modelId: models[0] ?? '' }
    }
    return summary()
  },
  deleteProvider: async (providerId: string) => {
    if (!list.some((item) => item.id === providerId)) {
      return JSON.stringify({ ok: false, error: '这个 Provider 不存在（可能已被删除）' })
    }
    list = list.filter((item) => item.id !== providerId)
    if (current?.providerId === providerId) {
      current = null
      demo = true
    }
    return summary()
  },
  fetchModels: async () => JSON.stringify({ ok: true, models: ['m9', 'm10'] }),
  verifyProvider: async () => JSON.stringify({ ok: true, text: 'pong' }),
  // 工具栏「设置」现在先到设置屏（模型服务是它里面的一个入口）：替身给一份最小快照
  settings: async () =>
    JSON.stringify({
      ok: true,
      settings: {
        dataDir: 'x',
        shared: false,
        desktopRunning: false,
        running: false,
        sandboxMode: 'on',
        allowEnvPrompt: true,
        permissions: [],
        maxTokens: 8192,
        maxIterations: 5,
        maxToolRounds: 30,
        contextWindowTokens: 200_000,
        modelRequestRetryCount: 3,
        defaultWorkspace: '',
        imageMaxDimension: 1568,
        imageConvertFormat: 'jpeg',
        imageVisionAnalyzeOptimize: true,
        memoryEnabled: true,
        memoryNormalTopK: 20,
        memoryRedistillEnabled: true,
        theme: 'system',
        language: 'zh-CN',
        accentColor: '',
        fontSize: 'medium',
        hideToolCallThink: true,
        contextAutoCompress: false,
        contextAutoCompressThreshold: 100,
        notifyOnComplete: true,
        quickInputTemplates: [],
        sandboxIgnoreRules: [],
        searchProviders: [],
        defaultSearchProviderId: '',
        sandboxRuleCount: 0,
        searchProviderCount: 0,
        searchProviderReady: false,
        searchProviderName: '',
      },
    }),
  saveSettings: async () => summary(),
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
