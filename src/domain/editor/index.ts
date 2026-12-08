/**
 * editor — 打开编辑器领域层：模板占位符替换 + 跨平台命令启动
 * （选哪个编辑器由 services/editor-service.ts 负责）。
 *
 * 模板示例：`code -g "${filePath}:${line}"`。
 */
import { Command } from '@tauri-apps/plugin-shell'
import type { EditorCommandParams, SpawnResult } from './types'
import { getPlatform } from '@/utils/common'

export type {
  EditorCommandParams,
  SpawnResult,
  EditorOpenConfig,
  EditorPreset,
} from './types'
export { EDITOR_PRESETS } from './config'


/**
 * 目录的打开模板：只保留模板里的**可执行文件**，丢掉「定位到某行」的那套参数。
 *
 * 预设的模板都是给**文件**写的（`code -g "${filePath}:${line}"`、`zed "${filePath}:${line}:${column}"`）：
 * 拿目录去套会变成 `code -g "E:/repo:0"` —— 目录被当成「第 0 行的文件」，Zed 这类
 * `path:line:column` 写法更直接失效。目录只需要 `<exe> "${filePath}"`。
 *
 * 只取第一个词（可带引号的可执行文件路径）而不是去拆各个编译器的参数：
 * 七家预设的定位参数各不相同（`-g` / `--line` / `/Command`），逐个拆迟早漏一个。
 */
export function buildDirectoryTemplate(template: string): string {
  const exe = firstToken(template)
  return exe ? `${exe} "\${filePath}"` : ''
}

/** 模板里的第一个词（可执行文件）：支持 `"C:/Program Files/.../code" -g ...` 这种带引号的路径 */
function firstToken(template: string): string {
  const s = template.trim()
  if (!s) return ''
  if (s.startsWith('"')) {
    const end = s.indexOf('"', 1)
    return end > 0 ? s.slice(0, end + 1) : ''
  }
  return s.split(/\s+/)[0]
}

/**
 * 将模板中的 ${xxx} 占位符替换为实际参数；line / column 缺省补 0（定位到首行）。
 * @example buildEditorCommand('code -g "${filePath}:${line}"', { filePath: 'C:/a/b.ts', line: 42 })
 *          // → 'code -g "C:/a/b.ts:42"'
 */
export function buildEditorCommand(
  template: string,
  params: EditorCommandParams,
): string {
  if (!params.line) {
    params.line = 0
  }
  if (!params.column) {
    params.column = 0
  }
  return template.replace(/\$\{(\w+)\}/g, (match, name: string) => {
    const val = params[name]
    return val !== undefined ? String(val) : match
  })
}

/** 用 shell 启动编辑器命令（fire-and-forget，不等待退出）：Windows → PowerShell，macOS/Linux → bash -c。 */
export async function spawnEditorCommand(
  template: string,
  params: EditorCommandParams,
): Promise<SpawnResult> {
  const command = buildEditorCommand(template, params)
  const trimmed = command.trim()
  if (!trimmed) {
    return { ok: false, command, message: 'empty command' }
  }

  const platform = await getPlatform()
  try {
    if (platform === 'windows') {
      await Command.create('powershell', [
        '-NoProfile',
        '-Command',
        trimmed,
      ]).spawn()
    } else {
      await Command.create('bash', ['-c', trimmed]).spawn()
    }
    return { ok: true, command }
  } catch (e: any) {
    return { ok: false, command, message: e?.message ?? String(e) }
  }
}
