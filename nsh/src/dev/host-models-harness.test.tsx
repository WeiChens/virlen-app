// 模型选择的 UI 面：气泡画得出来、停用的 Provider 不进清单、点一个模型后标题行与提示条都跟着换。
//
// 引擎是替身（见 `host-models-harness.tsx` 文件头）：真引擎在本机无配置时目录是空的。
//
// 形状变更（B15）：点模型按钮不再开主区面板，而是向上弹的**气泡**（桌面端 `ModelSwitcher` 同形）。
// 推理强度与 Provider 管理仍在主区面板 —— 气泡底部那个入口（`host-model-more`）过去。

import { expect, open, test } from 'nsh/test'

/** 桌面尺寸（1200×800，同 `nsh.json`）：本机模式是桌面端本身，无头默认的 390×844 会挤掉工具栏。 */
const DESKTOP = { width: 1200, height: 800 }

test('本机模式：模型气泡 → 点另一个模型 → 标题行与提示条都换掉', async () => {
  const app = await open('./host-models-harness.tsx', DESKTOP)
  await app.waitFor('id:host-models', { timeout: 30_000 })

  const texts = (): string => app.texts().join('\n')
  expect(texts()).toContain('DeepSeek · m1')

  await app.press('id:host-models')
  await app.waitFor('id:host-model-popover', { timeout: 10_000 })
  // 这一家的两个模型都在；**停用的那家不进清单**（气泡的清单是 `enabled` 过滤后的）
  await app.waitFor('id:host-model-pick-p1-m2', { timeout: 10_000 })
  expect(texts()).toContain('m1')
  expect(texts()).not.toContain('openCode')
  expect(texts()).toContain('模型设置与推理强度')

  await app.press('id:host-model-pick-p1-m2')

  const deadline = Date.now() + 10_000
  while (!texts().includes('已切换到 DeepSeek · m2') && Date.now() < deadline) {
    await app.wait(50)
  }
  expect(texts()).toContain('已切换到 DeepSeek · m2')
  expect(texts()).toContain('DeepSeek · m2')
  // 选完就收：气泡不是常驻面板
  expect(app.count('id:host-model-popover')).toBe(0)
}, 60_000)

test('本机模式：气泡里换模型只改这个会话；推理强度仍从气泡入口进主区面板', async () => {
  const app = await open('./host-models-harness.tsx', DESKTOP)
  await app.waitFor('id:host-new-session', { timeout: 30_000 })

  // 先建一个会话：有会话时选模型走 `setSessionModel`（桌面端的模型是会话级的）
  await app.press('id:host-new-session')
  await app.press('id:host-models')
  await app.waitFor('id:host-model-pick-p1-m2', { timeout: 10_000 })

  const texts = (): string => app.texts().join('\n')
  const until = async (needle: string): Promise<void> => {
    const deadline = Date.now() + 10_000
    while (!texts().includes(needle) && Date.now() < deadline) {
      await app.wait(50)
    }
  }

  await app.press('id:host-model-pick-p1-m2')
  await until('这个会话已切换到 DeepSeek · m2')
  expect(texts()).toContain('这个会话已切换到 DeepSeek · m2')
  // 侧栏底部那行是**端级**模型：会话级切换不能把它一起改了
  expect(texts()).toContain('DeepSeek · m1')

  // 推理强度还在主区面板：气泡底部那个入口把它送过去（顺带确认面板的「作用域」说明）
  await app.press('id:host-models')
  await app.waitFor('id:host-model-more', { timeout: 10_000 })
  await app.press('id:host-model-more')
  await app.waitFor('id:host-model-panel', { timeout: 10_000 })
  expect(texts()).toContain('当前会话')

  // 强度：同一屏，点一下即写会话；「默认」那一档回退到 Provider 默认值
  await app.press('id:host-effort-high')
  await until('推理强度：high')
  expect(texts()).toContain('推理强度：high')

  await app.press('id:host-effort-default')
  await until('推理强度：跟随模型服务默认')
  expect(texts()).toContain('推理强度：跟随模型服务默认')
}, 60_000)

// 键盘是这个气泡的全部手感（桌面端下拉靠它）：检索过滤 → ↑↓ 移光标 → Enter 选中，
// Escape 直接关。
//
// ⚠️ **「点外面关闭」不在这条用例里**：探针实测它在无头里不生效、真机生效（`nsh/base` 的
// `Popover` 自带 `closeOnPressOutside`）。拿它当无头判据会让 CI 永远红。
test('模型气泡：检索过滤 + ↑↓ 与 Enter 选中 + × 清词 + Escape 关', async () => {
  const app = await open('./host-models-harness.tsx', DESKTOP)
  await app.waitFor('id:host-models', { timeout: 30_000 })
  await app.press('id:host-models')
  await app.waitFor('id:host-model-pick-p1-m1', { timeout: 10_000 })

  // 检索：只剩 m2（供应商名同样命中，见 domain/model-options 的口径）
  await app.type('id:host-model-search', 'm2')
  await app.wait(80)
  expect(app.count('id:host-model-pick-p1-m1')).toBe(0)
  expect(app.count('id:host-model-pick-p1-m2')).toBe(1)

  // 光标落在第一条匹配上：↓ 再 ↑ 回到它，Enter 选中
  await app.keyboard.press('down')
  await app.keyboard.press('up')
  await app.keyboard.press('enter')
  const texts = (): string => app.texts().join('\n')
  const deadline = Date.now() + 10_000
  while (!texts().includes('已切换到 DeepSeek · m2') && Date.now() < deadline) {
    await app.wait(50)
  }
  expect(texts()).toContain('已切换到 DeepSeek · m2')
  expect(app.count('id:host-model-popover')).toBe(0)

  // Escape 直接关；桌面端是「第一下清词、再按才关」—— **本端做不了**：探针实测框架的 Popover
  // 在 keymap 之前消费 Escape（`closeOnEscape` 只能控制关不关，不能把键放行）。清词用 × 按钮。
  await app.press('id:host-models')
  await app.waitFor('id:host-model-search', { timeout: 10_000 })
  await app.type('id:host-model-search', 'm1')
  await app.wait(80)
  expect(app.count('id:host-model-pick-p1-m2')).toBe(0)
  // × 清词：两项都回来
  await app.press('id:host-model-search-clear')
  await app.wait(80)
  expect(app.count('id:host-model-pick-p1-m2')).toBe(1)
  await app.keyboard.press('escape')
  // 关闭带退出过渡（`onClose` 在它之后）：给足一帧以上的时间
  await app.wait(400)
  expect(app.count('id:host-model-popover')).toBe(0)
}, 60_000)
