// 模型面板的 UI 面：面板画得出来、停用的 Provider 逐个标明、点一个模型后标题行与提示条都跟着换。
//
// 引擎是替身（见 host-models-harness.tsx 文件头）：真引擎在本机无配置时目录是空的。

import { expect, open, test } from 'nsh/test'

test('本机模式：模型面板 → 点另一个模型 → 标题行与提示条都换掉', async () => {
  const app = await open('./host-models-harness.tsx')
  await app.waitFor('id:host-models', { timeout: 30_000 })

  const texts = (): string => app.texts().join('\n')
  expect(texts()).toContain('DeepSeek · m1')

  await app.press('id:host-models')
  await app.waitFor('id:host-model-p1-m2', { timeout: 10_000 })
  // 两家都要画出来，停用的那家要标明（否则用户会以为点了没反应）
  expect(texts()).toContain('openCode')
  expect(texts()).toContain('已停用')

  await app.press('id:host-model-p1-m2')

  const deadline = Date.now() + 10_000
  while (!texts().includes('已切换到 DeepSeek · m2') && Date.now() < deadline) {
    await app.wait(50)
  }
  expect(texts()).toContain('已切换到 DeepSeek · m2')
  expect(texts()).toContain('DeepSeek · m2')
}, 60_000)
