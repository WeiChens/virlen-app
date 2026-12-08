// @vitest-environment node
/**
 * editorCommand.ts 工具函数测试
 *
 * 覆盖场景：
 * - buildEditorCommand 占位符替换（filePath / line / column）
 * - 未提供的 line / column 默认补 0
 * - 含空格、中文等特殊路径
 * - 空模板边界
 */
import { describe, it, expect } from 'vitest'
import { buildDirectoryTemplate, buildEditorCommand } from '@/domain/editor'
import { EDITOR_PRESETS } from '@/domain/editor'

describe('buildEditorCommand', () => {
  it('应替换 filePath 与 line 占位符', () => {
    const cmd = buildEditorCommand('code -g "${filePath}:${line}"', {
      filePath: 'C:/a/b.ts',
      line: 42,
    })
    expect(cmd).toBe('code -g "C:/a/b.ts:42"')
  })

  it('未提供的 line 默认补 0', () => {
    const cmd = buildEditorCommand('code -g "${filePath}:${line}"', {
      filePath: 'C:/a/b.ts',
    })
    expect(cmd).toBe('code -g "C:/a/b.ts:0"')
  })

  it('未提供的 column 默认补 0', () => {
    const cmd = buildEditorCommand('code -g "${filePath}:${line}:${column}"', {
      filePath: 'C:/a/b.ts',
    })
    expect(cmd).toBe('code -g "C:/a/b.ts:0:0"')
  })

  it('line 为 0 时不被覆盖', () => {
    const params = { filePath: 'C:/a/b.ts', line: 0 }
    buildEditorCommand('code -g "${filePath}:${line}"', params)
    expect(params.line).toBe(0)
  })

  it('支持仅 filePath 的模板（含空格/中文路径）', () => {
    const cmd = buildEditorCommand('code --reuse-window "${filePath}"', {
      filePath: 'C:/my project/含空格 中文.ts',
    })
    expect(cmd).toBe('code --reuse-window "C:/my project/含空格 中文.ts"')
  })

  it('支持自定义占位符（column 等）', () => {
    const cmd = buildEditorCommand(
      'open -a App --args ${filePath}:${column}',
      { filePath: '/x/y.ts', column: 8 },
    )
    expect(cmd).toBe('open -a App --args /x/y.ts:8')
  })

  it('空模板返回空字符串', () => {
    expect(buildEditorCommand('', { filePath: 'a.ts' })).toBe('')
  })

  it('无占位符模板原样返回', () => {
    expect(buildEditorCommand('notepad.exe', { filePath: 'a.ts' })).toBe(
      'notepad.exe',
    )
  })
})

/**
 * 目录的打开模板：只用可执行文件，不能让「定位到某行」的参数落到目录上
 *（`code -g "E:/repo:0"` 会把目录当成「第 0 行的文件」）。
 */
describe('buildDirectoryTemplate', () => {
  it('去掉 -g 与 :${line}，只留可执行文件 + filePath', () => {
    expect(buildDirectoryTemplate('code -g "${filePath}:${line}"')).toBe(
      'code "${filePath}"',
    )
  })

  it('列占位符（zed 风格）同样不带到目录上', () => {
    expect(
      buildDirectoryTemplate('zed "${filePath}:${line}:${column}"'),
    ).toBe('zed "${filePath}"')
  })

  it('带引号的可执行文件路径（含空格）保留完整路径', () => {
    expect(
      buildDirectoryTemplate(
        '"C:/Program Files/Microsoft VS Code/bin/code" -g "${filePath}:${line}"',
      ),
    ).toBe('"C:/Program Files/Microsoft VS Code/bin/code" "${filePath}"')
  })

  it('七家内置预设都只留下「<exe> "${filePath}"」', () => {
    for (const preset of EDITOR_PRESETS) {
      const tpl = buildDirectoryTemplate(preset.command)
      expect(tpl.endsWith(' "${filePath}"'), preset.name).toBe(true)
      // 定位类参数一个都不能留
      for (const flag of ['-g', '--line', '--column', 'Edit.GoTo']) {
        expect(tpl.includes(flag), `${preset.name} 残留 ${flag}`).toBe(false)
      }
    }
  })

  it('空模板 → 空字符串（不拼出一条只有引号的命令）', () => {
    expect(buildDirectoryTemplate('   ')).toBe('')
    expect(buildDirectoryTemplate('"未闭合')).toBe('')
  })
})
