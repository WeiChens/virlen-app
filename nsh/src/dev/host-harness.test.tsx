// 本机模式的 UI 面：页面真的能画出来、新建会话真的能点、发出去的消息真的能上屏。
//
// 只验「界面上看得见的事实」。引擎与库都是真的（无头 runner 下 dataDir 为 null → 临时目录），
// 没有模型配置时走演示 Provider（见 src/dev/host-harness.tsx 文件头）。

import { expect, open, test } from 'nsh/test'

/** 桌面尺寸（1200×800，同 `nsh.json`）：本机模式是桌面端本身，无头默认的 390×844 会挤掉工具栏。 */
const DESKTOP = { width: 1200, height: 800 }

test('本机模式页面：新建会话 → 输入 → 发送 → 工具卡与正文出现', async () => {
  const app = await open('./host-harness.tsx', DESKTOP)

  // 打开数据根是异步的：等「新会话」出现（它是 ready 之后才画的）
  await app.waitFor('id:host-new-session', { timeout: 30_000 })

  // 没配置时页顶必须有「演示模式」与一条通向真模型的路。入口点进去是设置抽屉的
  // 「模型服务」组：目录（模板 / 协议）由 Rust 侧的 `provider_catalog.json` 给，清单是空的（无头环境是空库）。
  // 只断言入口在，不真保存：真保存会写本机库（用系统临时目录），而「保存 → 重建引擎」
  // 那段由 `state/host.test.ts` 与 `dev/host-providers-harness.test.tsx` 各管一段。
  await app.waitFor('id:host-demo', { timeout: 10_000 })
  expect(app.texts().join('\n')).toContain('配置 Provider')

  await app.press('text:配置 Provider')
  await app.waitFor('id:host-provider-panel', { timeout: 10_000 })
  expect(app.texts().join('\n')).toContain('还没有配置 Provider')
  // 模板与协议来自 Rust 的 `provider_catalog.json`（面板里的表单才画它们）
  await app.press('id:host-provider-add')
  await app.waitFor('id:host-provider-template-deepseek', { timeout: 10_000 })
  expect(app.texts().join('\n')).toContain('Anthropic')
  await app.press('id:host-provider-cancel')

  // 抽屉是模态层：先关掉，否则下面的侧栏点不到
  await app.press('id:host-settings-drawer-close')
  await app.waitUntil(() => app.count('id:host-settings-drawer') === 0, { timeout: 10_000 })

  await app.press('id:host-new-session')
  await app.waitFor('id:host-input', { timeout: 10_000 })

  await app.type('id:host-input', '现在几点？')
  await app.press('id:host-send')

  // 工具卡头是工具名本身：说明引擎真的调度了 get_current_time（不是界面假造的）
  await app.waitFor('text:get_current_time', { timeout: 60_000 })

  const texts = (): string => app.texts().join('\n')
  const deadline = Date.now() + 60_000
  while (!texts().includes('工具已经跑完了') && Date.now() < deadline) {
    await app.wait(100)
  }
  expect(texts()).toContain('现在几点？')
  expect(texts()).toContain('工具已经跑完了')
}, 150_000)
