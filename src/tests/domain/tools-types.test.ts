// @vitest-environment node
/**
 * Tool Types 测试 — 工具相关类型和类
 *
 * 覆盖场景：
 * - UserInteractionRequired 构造和属性
 * - ToolResult 结构
 * - ToolDefinition 结构
 * - ToolParameterProperty 结构
 */
import { describe, it, expect } from 'vitest'
import {
  UserInteractionRequired,
} from '@/domain/tools/types'
import type {
  ToolDefinition,
  ToolResult,
  ToolParameterProperty,
} from '@/domain/tools/types'

describe('UserInteractionRequired', () => {
  it('应正确存储 interactionType 和 interactionData', () => {
    const ui = new UserInteractionRequired('command_confirm', {
      command: 'rm -rf /',
      description: '确认删除',
    })
    expect(ui.interactionType).toBe('command_confirm')
    expect(ui.interactionData.command).toBe('rm -rf /')
    expect(ui.interactionData.description).toBe('确认删除')
  })

  it('interactionData 应为空对象当未传数据时', () => {
    const ui = new UserInteractionRequired('user_choice', {})
    expect(ui.interactionType).toBe('user_choice')
    expect(ui.interactionData).toEqual({})
  })

  it('应支持 instanceof 检测', () => {
    const ui = new UserInteractionRequired('test', {})
    expect(ui).toBeInstanceOf(UserInteractionRequired)
  })
})

describe('ToolDefinition 类型结构', () => {
  it('应能构建有效的 ToolDefinition', () => {
    const def: ToolDefinition = {
      name: 'read_file',
      description: '读取文件内容',
      parameters: {
        type: 'object',
        properties: {
          path: {
            type: 'string',
            description: '文件路径',
          },
        },
        required: ['path'],
      },
    }
    expect(def.name).toBe('read_file')
    expect(def.parameters.required).toContain('path')
    expect(def.parameters.properties.path.description).toBe('文件路径')
  })

  it('label 为可选项', () => {
    const def: ToolDefinition = {
      name: 'no_label',
      description: 'A tool without label',
      parameters: {
        type: 'object',
        properties: {},
        required: [],
      },
    }
    expect(def.label).toBeUndefined()
  })

  it('支持带 enum 的参数属性', () => {
    const prop: ToolParameterProperty = {
      type: 'string',
      description: '模式选择',
      enum: ['auto', 'manual'],
    }
    expect(prop.enum).toHaveLength(2)
    expect(prop.enum).toContain('auto')
  })

  it('支持带默认值的参数', () => {
    const prop: ToolParameterProperty = {
      type: 'number',
      description: '温度参数',
      default: 0.7,
    }
    expect(prop.default).toBe(0.7)
  })
})

describe('ToolResult 类型结构', () => {
  it('应能构建 ToolResult（带 uiData）', () => {
    const result: ToolResult = {
      content: '文件已创建',
      uiData: { filePath: '/path/to/file.ts' },
    }
    expect(result.content).toBe('文件已创建')
    expect(result.uiData!.filePath).toBe('/path/to/file.ts')
  })

  it('应能构建 ToolResult（不带 uiData）', () => {
    const result: ToolResult = {
      content: '操作成功',
    }
    expect(result.content).toBe('操作成功')
    expect(result.uiData).toBeUndefined()
  })
})
