// @vitest-environment node
/**
 * 工具契约一致性测试（机制 C）
 *
 * **权威源**：`src-tauri/virlen-core/src/agent/tool_defs/definitions.json`
 *   - Rust 侧 `agent::tool_defs` 用 `include_str!` 引用**同一份文件**
 *   - 前端：Tauri 走 `cmd_list_tool_definitions`；浏览器 dev / vitest 直读本文件
 *
 * 前端已经**没有执行器**（39 个工具全是 Rust 原生实现，`agent:tool-request` 桥已移除），
 * 所以这里守两条线：
 *   1. 契约本身完整（三平台各 39 个、schema 结构齐全、平台描述确实区分、不含 label）；
 *   2. 前端真能取到契约 + 每个工具都有 i18n 文案（走真实适配器与真实 toolsInit）。
 *
 * ⚠️ 「契约 ↔ 实现名单一致」这条守卫已搬到 Rust（`native_tools/mod.rs` 的单测：原生表与
 * definitions.json 双向比对 + 数量相等），因为实现就在那边；这里不再跨语言拷一份静态对账。
 */
import { describe, expect, it, vi } from 'vitest'
import DEFINITIONS_RAW from '../../../src-tauri/virlen-core/src/agent/tool_defs/definitions.json?raw'
import {
  PLATFORM_KEYS,
  definitionsForPlatform,
  isUsableDefinitionsFile,
  type ToolDefinitionsFile,
} from '@/domain/tools/definitions'

const FILE = JSON.parse(DEFINITIONS_RAW) as ToolDefinitionsFile
const EXPECTED_TOOLS = 39

/** 用真实适配器（走内嵌契约分支）+ 真实 toolsInit 组装一个干净的注册中心 */
async function freshRegistry() {
  vi.resetModules()
  const { toolRegistry, setToolDefinitionsLoader } = await import('@/domain/tools')
  const { loadToolDefinitions } = await import(
    '@/infrastructure/tools/definitions-source'
  )
  setToolDefinitionsLoader(loadToolDefinitions)
  const { toolsInit } = await import('@/infrastructure/tools')
  await toolsInit()
  return toolRegistry
}

describe('工具契约（权威源结构）', () => {
  it('文件可用，且三平台各 39 个工具', () => {
    expect(isUsableDefinitionsFile(FILE)).toBe(true)
    for (const platform of PLATFORM_KEYS) {
      expect(FILE.variants[platform], `缺少平台 ${platform}`).toHaveLength(
        EXPECTED_TOOLS,
      )
    }
  })

  it('每个定义都有 name / description / object schema', () => {
    for (const platform of PLATFORM_KEYS) {
      for (const def of FILE.variants[platform]) {
        expect(def.name, '工具缺少 name').toBeTruthy()
        expect(def.description, `${def.name} 缺少 description`).toBeTruthy()
        expect(def.parameters?.type, `${def.name} 的 parameters.type`).toBe('object')
        expect(
          def.parameters?.properties,
          `${def.name} 缺少 parameters.properties`,
        ).toBeTruthy()
      }
    }
  })

  it('三平台工具集合一致，且平台相关描述确实不同', () => {
    const names = (p: string) =>
      definitionsForPlatform(FILE, p)
        .map((d) => d.name)
        .sort()
        .join(',')
    expect(names('windows')).toBe(names('linux'))
    expect(names('macos')).toBe(names('linux'))

    const desc = (p: string, name: string) =>
      definitionsForPlatform(FILE, p).find((d) => d.name === name)?.description
    expect(desc('windows', 'execute_command')).not.toBe(desc('linux', 'execute_command'))
  })

  it('契约不含 label（UI 文案属前端 i18n，进了契约会把英文界面顶成中文）', () => {
    for (const platform of PLATFORM_KEYS) {
      for (const def of FILE.variants[platform]) {
        expect(def.label, `${def.name} 不该带 label`).toBeUndefined()
      }
    }
  })
})

/**
 * 真实适配器 + 真实 toolsInit。
 *
 * ⚠️ **超时已放宽**：并行负载下实测从 ~2s 涨到 12s，会撞上 vitest 默认 5s 超时产生**假失败**
 * （单独跑全绿、复跑也全绿）。这里验的是「契约与前端能不能接上」，不是「多快能导入」。
 */
describe('契约 → 前端（真实适配器 + 真实 toolsInit）', { timeout: 30_000 }, () => {
  it('非 Tauri 环境也能取到内嵌契约的 39 个工具', async () => {
    const defs = await (await freshRegistry()).listDefinitions()
    expect(defs).toHaveLength(EXPECTED_TOOLS)
  })

  it('定义顺序以契约为准（相同平台两次读取顺序一致）', async () => {
    const registry = await freshRegistry()
    const first = (await registry.listDefinitions()).map((d) => d.name)
    const second = (await registry.listDefinitions()).map((d) => d.name)
    expect(first).toEqual(second)
    // 至少包含几个关键工具，防止契约文件被误清空后仍「长度对得上」
    expect(first).toContain('read_file')
    expect(first).toContain('execute_command')
    expect(first).toContain('todo_write')
    expect(first).toContain('memory_search')
    expect(first).toContain('parse_document')
    expect(first).toContain('present')
    expect(first).toContain('start_background_service')
    expect(first).toContain('list_background_services')
    expect(first).toContain('list_mcp_resources')
    expect(first).toContain('read_mcp_resource')
  })

  it('label 来自 label 注册表（i18n），且每个工具都有', async () => {
    const registry = await freshRegistry()
    const defs = await registry.listDefinitions()
    for (const def of defs) {
      expect(def.label, `${def.name} 缺少 label（labels.ts 应覆盖全部工具）`).toBeTruthy()
    }
  })
})
