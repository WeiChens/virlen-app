// 设置面板的纯逻辑用例：只提交改动过的键、非法数字不猜、权限增量。
//
// 这里刻意**不钉夹取**：区间是 Rust 的事（`host_settings::apply_patch`），本端把 999999 原样
// 交出去才是对的 —— 两边各夹一次就会出现「界面显示 200、库里是 200、用户以为自己填的是 500」。

import { expect, test } from 'nsh/test'
import { commitOf, draftOf, permissionHint, permissionLabel } from './host-settings'
import type { HostSettings } from '../state/host'

function baseSettings(): HostSettings {
  return {
    dataDir: 'C:\\Users\\x\\AppData\\Roaming\\JianWeichen.virlen',
    shared: true,
    desktopRunning: false,
    running: false,
    sandboxMode: 'on',
    allowEnvPrompt: true,
    permissions: [
      { name: 'terminal.normal.execute', decision: 'allow', default: 'allow' },
      { name: 'terminal.install.execute', decision: 'ask', default: 'ask' },
      { name: 'script.execute', decision: 'ask', default: 'ask' },
    ],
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
    sandboxRuleCount: 0,
    sandboxIgnoreRules: [],
    searchProviderCount: 0,
    searchProviderReady: false,
    searchProviderName: '',
    searchProviders: [],
    defaultSearchProviderId: '',
  }
}

test('设置草稿：没改动时提交为空（保存按钮不该亮）', () => {
  const base = baseSettings()
  const result = commitOf(draftOf(base), base)
  expect(result.changed).toBe(0)
  expect(Object.keys(result.patch).length).toBe(0)
  expect(result.invalid.length).toBe(0)
})

test('设置提交：只包含改动过的键（共库时不能把别处的改动顶掉）', () => {
  const base = baseSettings()
  const draft = draftOf(base)
  draft.sandboxMode = 'off'
  draft.maxTokens = '32768'
  draft.permissions['script.execute'] = 'deny'

  const result = commitOf(draft, base)
  expect(result.changed).toBe(3)
  expect(Object.keys(result.patch).sort()).toEqual(['maxTokens', 'permissions', 'sandboxMode'])
  expect(result.patch.sandboxMode).toBe('off')
  expect(result.patch.maxTokens).toBe(32768)
  // 权限只带改过的那一条（引擎按增量合并）
  expect(result.patch.permissions).toEqual({ 'script.execute': 'deny' })
  expect(result.invalid.length).toBe(0)
})

test('设置提交：数字带空格但值没变不算改动', () => {
  const base = baseSettings()
  const draft = draftOf(base)
  draft.maxTokens = ' 8192 '
  draft.contextWindowTokens = '200000'
  const result = commitOf(draft, base)
  expect(result.changed).toBe(0)
})

test('设置提交：填了非数字 → 该项不提交并报出名字（整次不写，不做一半）', () => {
  const base = baseSettings()
  const draft = draftOf(base)
  draft.maxTokens = 'abc'
  draft.maxIterations = ''
  const result = commitOf(draft, base)
  expect(result.invalid).toEqual(['单次回复长度', '验证轮数上限'])
  expect(result.patch.maxTokens).toBe(undefined)
})

test('设置提交：数值不在这里夹取（区间是 Rust 的一份）', () => {
  const base = baseSettings()
  const draft = draftOf(base)
  draft.maxToolRounds = '99999'
  const result = commitOf(draft, base)
  expect(result.patch.maxToolRounds).toBe(99999)
})

test('权限名有中文标签；认不出来的名字原样显示（不是一片空白）', () => {
  expect(permissionLabel('terminal.dangerous.execute')).toBe('终端危险命令')
  expect(permissionHint('terminal.dangerous.execute').length > 0).toBe(true)
  expect(permissionLabel('unknown.permission')).toBe('unknown.permission')
  expect(permissionHint('unknown.permission')).toBe('')
})
