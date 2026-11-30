// @vitest-environment node
/**
 * ToolRegistry 测试（机制 C：定义来自权威源，前端只注册 UI 文案）
 *
 * 覆盖：
 * - 定义 = **契约全量**（不再与执行器求交 —— 执行器全在 Rust），顺序以契约为准
 * - UI 文案（label）的补齐与惰性求值（切语言后跟着变）
 * - 定义缓存：只载入一次；`invalidateDefinitions` 后可重新载入
 * - 未注入加载器时报**可操作**的错误（而不是静默返回空表）
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  ToolRegistryImpl,
  setToolDefinitionsLoader,
} from '@/domain/tools'
import type { ResolvedToolDefinition } from '@/domain/tools/types'

/** 假契约：顺序为 alpha → beta → gamma（listDefinitions 必须按这个顺序返回） */
const contract: ResolvedToolDefinition[] = [
  {
    name: 'alpha',
    description: 'A',
    parameters: { type: 'object', properties: {}, required: [] },
  },
  {
    name: 'beta',
    description: 'B',
    parameters: { type: 'object', properties: {}, required: [] },
  },
  {
    name: 'gamma',
    description: 'G',
    parameters: { type: 'object', properties: {}, required: [] },
  },
]

function injectContract(defs: ResolvedToolDefinition[] = contract) {
  const loader = vi.fn(async () => defs)
  setToolDefinitionsLoader(loader)
  return loader
}

describe('ToolRegistryImpl（机制 C）', () => {
  let registry: ToolRegistryImpl

  beforeEach(() => {
    registry = new ToolRegistryImpl()
    injectContract()
  })

  it('listDefinitions 返回契约全量，顺序以契约为准', async () => {
    const defs = await registry.listDefinitions()
    expect(defs.map((d) => d.name)).toEqual(['alpha', 'beta', 'gamma'])
  })

  it('label 由注册表提供（契约里没有 label，UI 文案不进契约）', async () => {
    registry.registerLabel('alpha', () => '阿尔法')

    const defs = await registry.listDefinitions()
    expect(defs[0].label).toBe('阿尔法')
    expect(defs[1].label).toBeUndefined()
  })

  it('label 惰性求值：切换界面语言后卡片标题跟着变', async () => {
    let lang = 'zh'
    registry.registerLabel('alpha', () => (lang === 'zh' ? '读取文件' : 'Read file'))

    expect((await registry.listDefinitions())[0].label).toBe('读取文件')
    lang = 'en'
    expect((await registry.listDefinitions())[0].label).toBe('Read file')
  })

  it('unregisterLabel / clear', async () => {
    registry.registerLabel('alpha', () => '阿尔法')
    expect(registry.unregisterLabel('alpha')).toBe(true)
    expect((await registry.listDefinitions())[0].label).toBeUndefined()

    registry.registerLabel('beta', () => '贝塔')
    await registry.clear()
    expect((await registry.listDefinitions())[1].label).toBeUndefined()
  })

  it('定义只载入一次（缓存），invalidateDefinitions 后可重新载入', async () => {
    const loader = injectContract()
    await registry.listDefinitions()
    await registry.listDefinitions()
    expect(loader).toHaveBeenCalledTimes(1)

    registry.invalidateDefinitions()
    await registry.listDefinitions()
    expect(loader).toHaveBeenCalledTimes(2)
  })

  it('未注入加载器时给出可操作的报错', async () => {
    setToolDefinitionsLoader(null)
    await expect(registry.listDefinitions()).rejects.toThrow(/加载器未注入/)
  })
})
