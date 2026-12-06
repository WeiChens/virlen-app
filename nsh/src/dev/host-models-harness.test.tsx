// 模型面板的 UI 面：面板画得出来、停用的 Provider 逐个标明、点一个模型后标题行与提示条都跟着换。
//
// 引擎是替身（见 host-models-harness.tsx 文件头）：真引擎在本机无配置时目录是空的。

import { expect, open, test } from 'nsh/test'

/** 桌面尺寸（1200×800，同 `nsh.json`）：本机模式是桌面端本身，无头默认的 390×844 会挤掉工具栏。 */
const DESKTOP = { width: 1200, height: 800 }

test('本机模式：模型面板 → 点另一个模型 → 标题行与提示条都换掉', async () => {
  const app = await open('./host-models-harness.tsx', DESKTOP)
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

test('本机模式：有会话时换模型 / 强度 → 只改这个会话，端级默认不动', async () => {
  const app = await open('./host-models-harness.tsx', DESKTOP)
  await app.waitFor('id:host-new-session', { timeout: 30_000 })

  // 先建一个会话：有会话时选模型走 `setSessionModel`（桌面端的模型是会话级的）
  await app.press('id:host-new-session')
  await app.press('id:host-models')
  await app.waitFor('id:host-model-p1-m2', { timeout: 10_000 })

  const texts = (): string => app.texts().join('\n')
  const until = async (needle: string): Promise<void> => {
    const deadline = Date.now() + 10_000
    while (!texts().includes(needle) && Date.now() < deadline) {
      await app.wait(50)
    }
  }

  // 面板的说明要说清作用域（否则用户以为换的是全局默认）
  expect(texts()).toContain('当前会话')

  await app.press('id:host-model-p1-m2')
  await until('这个会话已切换到 DeepSeek · m2')
  expect(texts()).toContain('这个会话已切换到 DeepSeek · m2')
  // 侧栏底部那行是**端级**模型：会话级切换不能把它一起改了
  expect(texts()).toContain('DeepSeek · m1')

  // 强度：同一屏，点一下即写会话；「默认」那一档回退到 Provider 默认值
  await app.press('id:host-effort-high')
  await until('推理强度：high')
  expect(texts()).toContain('推理强度：high')

  await app.press('id:host-effort-default')
  await until('推理强度：跟随模型服务默认')
  expect(texts()).toContain('推理强度：跟随模型服务默认')
}, 60_000)
