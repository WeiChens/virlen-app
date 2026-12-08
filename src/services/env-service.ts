/** env-service — 获取系统环境信息（Rust get_env_info）并格式化为提示词文本。 */

import { invoke } from '@tauri-apps/api/core'

/** Rust 返回的原始数据 */
interface EnvInfo {
  os: string
  os_version: string
  cwd: string
  tools: { name: string; version: string }[]
}

let _envInfo: EnvInfo | undefined = undefined
/**
 * 在飞请求（单飞）。
 *
 * 预热与首次组装提示词可能同时调用：不单飞就会各发一次 IPC，而 Rust 那一侧每条 IPC 都可能
 * 真的要 spawn 十几个进程去探工具版本。
 */
let _envInfoLoading: Promise<EnvInfo> | undefined = undefined

/** 取环境信息（进程内缓存 + 单飞；失败不缓存，下次重试） */
function loadEnvInfo(): Promise<EnvInfo> {
  if (_envInfo) return Promise.resolve(_envInfo)
  if (!_envInfoLoading) {
    _envInfoLoading = invoke<EnvInfo>('get_env_info')
      .then((info) => {
        _envInfo = info
        return info
      })
      .finally(() => {
        // Rust 侧有 24h 落盘缓存，重试很便宜；不在失败上留一个永久的 rejected promise
        _envInfoLoading = undefined
      })
  }
  return _envInfoLoading
}

/**
 * 获取系统环境提示词。输出形如：
 * # Current Environment
 * - OS: {name} {version}
 * - Current working directory: {path}
 * - {工具名}:{版本}
 */
export async function getEnvPrompt(workingDirectory?: string): Promise<string> {
  try {
    const info = await loadEnvInfo()
    return formatEnvInfo(info, workingDirectory)
  } catch {
    // Rust 命令不可用时（如浏览器开发模式），返回降级信息
    return formatFallbackEnv()
  }
}

function formatEnvInfo(info: EnvInfo, workingDirectory?: string): string {
  const lines: string[] = ['# Current Environment']

  const osDisplay = info.os_version ? `${info.os} ${info.os_version}` : info.os
  lines.push(`- OS: ${osDisplay}`)

  lines.push(`- Current working directory: ${workingDirectory || info.cwd}`)

  for (const tool of info.tools) {
    lines.push(`- ${tool.name}:${tool.version}`)
  }

  return lines.join('\n')
}

/** 浏览器降级：获取基本 JS 环境信息 */
function formatFallbackEnv(): string {
  const lines: string[] = ['# Current Environment']

  const ua = navigator.userAgent
  if (ua.includes('Windows')) lines.push('- OS: Windows (browser)')
  else if (ua.includes('Macintosh')) lines.push('- OS: macOS (browser)')
  else if (ua.includes('Linux')) lines.push('- OS: Linux (browser)')
  else lines.push('- OS: Unknown')

  lines.push(`- Current working directory: N/A (browser mode)`)

  return lines.join('\n')
}

/**
 * 预热环境信息 —— **不阻塞启动**。
 *
 * 为什么不能 await：Rust 侧要 spawn 十几个子进程探工具版本（本机实测串行 ≈ 1.6s）。它早先是
 * `main.ts` 阶段 1 里的一个 step，等于把首帧一起推迟；现在只在首帧之后预热，首次建会话组装
 * 提示词时 `getEnvPrompt` 会等同一个在飞请求（见 `loadEnvInfo` 的单飞）。
 */
export function initEvnService(): void {
  void loadEnvInfo().catch(() => {})
}
