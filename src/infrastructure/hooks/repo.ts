/**
 * Hook 插件的 Tauri 命令封装（infrastructure）。
 *
 * ⚠️ **配置的唯一持久化在 Rust**（`app_settings.hooks` + `<data_dir>/hooks/*.ts`）：
 * 前端不缓存清单、不写 localStorage，也不用 `SettingsStore` —— 否则同一个键有两个写者。
 * 与 MCP 的差别：改完**不需要 reload 也不需要事件**，引擎每次请求都从库里读清单、脚本按 mtime 失效。
 *
 * 非 Tauri 环境（浏览器 dev / vitest）全部降级为空实现：设置页能渲染，但显示「不可用」。
 */
import { invoke } from '@tauri-apps/api/core'
import type {
  HookManifest,
  HookScript,
  HookScriptCheckResult,
  HookScriptWriteResult,
  HooksListResult,
} from '@/domain/hooks'

/** 是否在 Tauri 环境（与本仓库其它 infra 同一判据） */
function isTauriEnv(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

export interface HooksRepo {
  /** 有没有真实后端（非 Tauri → false，设置页显示不可用而不是假装空列表） */
  isAvailable(): boolean
  /** 清单 + 插件目录 + 挂载点与超时上下界（一次 IPC） */
  list(): Promise<HooksListResult>
  /** 新增 / 编辑（以 id 为身份，整条覆盖；后端会校验） */
  upsert(manifest: HookManifest): Promise<{ ok: boolean; id: string }>
  /** 删除（脚本走回收站语义） */
  remove(id: string): Promise<{ ok: boolean; scriptRemoved: boolean }>
  setEnabled(id: string, enabled: boolean): Promise<{ ok: boolean }>
  /** 读脚本正文（不存在时 `exists=false`、内容为空；`legacy=true` 表示来自旧版 `.js`） */
  readScript(id: string): Promise<HookScript>
  /** 写脚本正文（`id` 必须已存在；**编译不过不会落盘**，返回 `ok=false` + 诊断） */
  writeScript(id: string, content: string): Promise<HookScriptWriteResult>
  /** 只校验不写盘（保存前想先看诊断时用） */
  checkScript(content: string): Promise<HookScriptCheckResult>
}

const EMPTY_LIST: HooksListResult = {
  hooks: [],
  dir: '',
  knownHooks: [],
  limits: { minTimeoutMs: 10, maxTimeoutMs: 2000, defaultTimeoutMs: 200 },
}

const tauriRepo: HooksRepo = {
  isAvailable: () => true,
  list: () => invoke<HooksListResult>('cmd_hooks_list'),
  upsert: (manifest) => invoke('cmd_hooks_upsert', { manifest }),
  remove: (id) => invoke('cmd_hooks_remove', { id }),
  setEnabled: (id, enabled) => invoke('cmd_hooks_set_enabled', { id, enabled }),
  readScript: (id) => invoke<HookScript>('cmd_hooks_read_script', { id }),
  writeScript: (id, content) =>
    invoke<HookScriptWriteResult>('cmd_hooks_write_script', { id, content }),
  checkScript: (content) =>
    invoke<HookScriptCheckResult>('cmd_hooks_check_script', { content }),
}

const noopRepo: HooksRepo = {
  isAvailable: () => false,
  list: async () => EMPTY_LIST,
  upsert: async (manifest) => ({ ok: false, id: manifest.id }),
  remove: async () => ({ ok: false, scriptRemoved: false }),
  setEnabled: async () => ({ ok: false }),
  readScript: async () => ({ path: '', exists: false, content: '' }),
  writeScript: async () => ({ ok: false, saved: false, path: '', diagnostics: [] }),
  checkScript: async () => ({ ok: false, diagnostics: [], jsBytes: 0 }),
}

export const hooksRepo: HooksRepo = {
  isAvailable: () => (isTauriEnv() ? tauriRepo.isAvailable() : false),
  list: () => (isTauriEnv() ? tauriRepo.list() : noopRepo.list()),
  upsert: (manifest) =>
    isTauriEnv() ? tauriRepo.upsert(manifest) : noopRepo.upsert(manifest),
  remove: (id) => (isTauriEnv() ? tauriRepo.remove(id) : noopRepo.remove(id)),
  setEnabled: (id, enabled) =>
    isTauriEnv() ? tauriRepo.setEnabled(id, enabled) : noopRepo.setEnabled(id, enabled),
  readScript: (id) =>
    isTauriEnv() ? tauriRepo.readScript(id) : noopRepo.readScript(id),
  writeScript: (id, content) =>
    isTauriEnv() ? tauriRepo.writeScript(id, content) : noopRepo.writeScript(id, content),
  checkScript: (content) =>
    isTauriEnv() ? tauriRepo.checkScript(content) : noopRepo.checkScript(content),
}
