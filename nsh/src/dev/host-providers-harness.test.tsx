// Provider 面板的 UI 面：加一家（模板 → 字段 → 拉模型 → 验证 → 保存）后演示模式消失、清单多一行；
// 删一家要两段确认（第一次点只改文案）。
//
// 引擎是替身（见 host-providers-harness.tsx 文件头）：真引擎的配置在本机库里，
// 而这里要钉的是「表单 → 入参 → 回包 → 清单」这一段界面接线。

import { expect, open, test } from 'nsh/test'

// 桌面尺寸（1200×800，同 `nsh.json`）：本机模式是桌面端本身，
// 无头默认的 390×844 会把工具栏挤到只剩前几颗按钮（§8.13 那个坑）。
const DESKTOP = { width: 1200, height: 800 }

test('Provider 面板：加一家 → 离开演示模式；删一家 → 两段确认', async () => {
  const app = await open('./host-providers-harness.tsx', DESKTOP)
  await app.waitFor('id:host-settings', { timeout: 30_000 })
  await app.waitFor('id:host-demo', { timeout: 10_000 })

  const texts = (): string => app.texts().join('\n')

  // 顶栏「设置」→ 抽屉 → 左列「模型服务」→ 清单（没有 Provider 时是空态）
  await app.press('id:host-settings')
  await app.waitFor('id:host-settings-nav-providers', { timeout: 10_000 })
  await app.press('id:host-settings-nav-providers')
  await app.waitFor('id:host-provider-panel', { timeout: 10_000 })
  expect(texts()).toContain('还没有配置 Provider')

  // 新增：模板 → 名称 / 地址 / 密钥 → 拉模型 → 验证 → 保存
  await app.press('id:host-provider-add')
  await app.waitFor('id:host-provider-name', { timeout: 10_000 })
  await app.press('id:host-provider-template-custom')
  // 模板会先把名字填成「自定义」—— 输入是接在光标后的，先清空再敲
  await app.clear('id:host-provider-name')
  await app.press('id:host-provider-type-anthropic')
  await app.type('id:host-provider-name', 'MyLocal')
  await app.type('id:host-provider-base-url', 'http://127.0.0.1:8080/v1')
  await app.type('id:host-provider-key', 'sk-test-1234')

  await app.press('id:host-provider-fetch')
  await app.waitUntil(() => texts().includes('已获取 2 个模型'), { timeout: 10_000 })
  await app.press('id:host-provider-verify')
  await app.waitUntil(() => texts().includes('连接可用'), { timeout: 10_000 })
  expect(texts()).toContain('pong')

  await app.press('id:host-provider-save')
  await app.waitUntil(() => texts().includes('已保存 MyLocal'), { timeout: 10_000 })

  // 清单里看得见：名称 / 协议 / 模型数 / 密钥尾号；演示条消失（有可用的 Provider 了）
  expect(texts()).toContain('MyLocal')
  expect(texts()).toContain('anthropic')
  expect(texts()).toContain('2 个模型')
  expect(texts()).toContain('…1234')
  expect(app.count('id:host-demo')).toBe(0)

  // 删除是破坏性的：第一次点只改文案
  await app.press('id:host-provider-delete-prov-1')
  await app.waitUntil(() => texts().includes('再点一次删除'), { timeout: 10_000 })
  expect(app.count('id:host-provider-delete-prov-1')).toBe(1)

  await app.press('id:host-provider-delete-prov-1')
  await app.waitUntil(() => texts().includes('已删除 MyLocal'), { timeout: 10_000 })
  await app.waitUntil(() => app.count('id:host-provider-delete-prov-1') === 0, { timeout: 10_000 })
  expect(texts()).toContain('还没有配置 Provider')
}, 90_000)
