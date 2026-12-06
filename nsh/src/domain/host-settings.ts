// 设置面板的纯逻辑：草稿 ↔ 只含改动的 patch，以及权限名的中文标签。
//
// 为什么「哪些键真的改了」在这里算：保存只该写改过的键（共库时另一个进程刚改的键不能被顶掉），
// 而「改没改」是纯比较 —— 放界面里就会变成每个字段各判断一次，漏一个就每次保存都覆盖它。
//
// 数字字段在草稿里是**字符串**：输入框里打了一半（`"32"`、`""`）也是合法状态，只有提交时才判。
// 非法值不猜、不夹取：报给界面让它说清哪一项不对（夹取是 Rust 的事，界面再夹一次就是第三份区间）。

import type { HostPermissionDecision, HostSettings, HostSettingsPatch } from '../state/host'

/** 面板上的草稿（只有真正可写的字段）。 */
export interface HostSettingsDraft {
  sandboxMode: HostSettings['sandboxMode']
  allowEnvPrompt: boolean
  permissions: Record<string, HostPermissionDecision>
  maxTokens: string
  maxIterations: string
  maxToolRounds: string
  contextWindowTokens: string
  modelRequestRetryCount: string
  defaultWorkspace: string
  imageMaxDimension: number
  imageConvertFormat: string
  imageVisionAnalyzeOptimize: boolean
  memoryEnabled: boolean
  memoryNormalTopK: string
  memoryRedistillEnabled: boolean
  theme: HostSettings['theme']
  hideToolCallThink: boolean
  contextAutoCompress: boolean
  contextAutoCompressThreshold: string
  notifyOnComplete: boolean
}

/** 一次提交的结果：`invalid` 非空就别发（整次拒绝，不做「写一半」）。 */
export interface HostSettingsCommit {
  patch: HostSettingsPatch
  changed: number
  invalid: string[]
}

/**
 * 字节数 → 人话（B / KB / MB / GB / TB）。
 *
 * 存储组要用；放这里而不是组件里：主区与设置抽屉共用同一种口径（桌面端 `storage-settings`
 * 也是同一套单位），两处各写一份就会出现「 1.0 MB 」与「 1024 KB 」。
 */
export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  let value = bytes
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit += 1
  }
  return `${value.toFixed(unit === 0 ? 0 : 1)} ${units[unit]}`
}

/** 权限名的中文标签（名字是跨端契约，标签只属于本端）。 */
const PERMISSION_LABELS: Record<string, { label: string; hint: string }> = {
  'terminal.normal.execute': {
    label: '终端正常命令',
    hint: '安全命令（git status / ls 等）',
  },
  'terminal.install.execute': {
    label: '终端安装命令',
    hint: '安装类命令（npm / pip / cargo 等）',
  },
  'terminal.dangerous.execute': {
    label: '终端危险命令',
    hint: '删除 / 修改系统这类高危命令',
  },
  'script.execute': { label: '脚本执行', hint: '创建并执行脚本文件' },
  'terminal.background.execute': {
    label: '后台服务启动',
    hint: '常驻进程（npm run dev / vite / 文件监听）',
  },
  'sandbox.command.execute': {
    label: '沙盒脱壳·命令',
    hint: 'AI 申请「不使用沙盒」执行命令；与命令风险权限取更严格者',
  },
  'sandbox.script.execute': {
    label: '沙盒脱壳·脚本',
    hint: 'AI 申请「不使用沙盒」执行脚本；与脚本权限取更严格者',
  },
}

/** 权限中文名（认不出来的名字原样显示 —— 至少能看出是哪条，而不是一片空白）。 */
export function permissionLabel(name: string): string {
  return PERMISSION_LABELS[name]?.label ?? name
}

export function permissionHint(name: string): string {
  return PERMISSION_LABELS[name]?.hint ?? ''
}

/** 快照 → 草稿（数字转成输入框里的文本）。 */
export function draftOf(settings: HostSettings): HostSettingsDraft {
  const permissions: Record<string, HostPermissionDecision> = {}
  for (const item of settings.permissions) permissions[item.name] = item.decision
  return {
    sandboxMode: settings.sandboxMode,
    allowEnvPrompt: settings.allowEnvPrompt,
    permissions,
    maxTokens: String(settings.maxTokens),
    maxIterations: String(settings.maxIterations),
    maxToolRounds: String(settings.maxToolRounds),
    contextWindowTokens: String(settings.contextWindowTokens),
    modelRequestRetryCount: String(settings.modelRequestRetryCount),
    defaultWorkspace: settings.defaultWorkspace,
    imageMaxDimension: settings.imageMaxDimension,
    imageConvertFormat: settings.imageConvertFormat,
    imageVisionAnalyzeOptimize: settings.imageVisionAnalyzeOptimize,
    memoryEnabled: settings.memoryEnabled,
    memoryNormalTopK: String(settings.memoryNormalTopK),
    memoryRedistillEnabled: settings.memoryRedistillEnabled,
    theme: settings.theme,
    hideToolCallThink: settings.hideToolCallThink,
    contextAutoCompress: settings.contextAutoCompress,
    contextAutoCompressThreshold: String(settings.contextAutoCompressThreshold),
    notifyOnComplete: settings.notifyOnComplete,
  }
}

/** 数字字段：空 / 非数字 / 非有限 → `null`（提交时报错，不猜）。 */
function numberField(raw: string): number | null {
  const text = raw.trim()
  if (!text) return null
  const value = Number(text)
  if (!Number.isFinite(value)) return null
  return Math.round(value)
}

/** 可写数字字段：`[patch 键, 草稿字段, 出错时的名字, 当前值]`。 */
type NumericField = [
  | 'maxTokens'
  | 'maxIterations'
  | 'maxToolRounds'
  | 'contextWindowTokens'
  | 'modelRequestRetryCount'
  | 'memoryNormalTopK'
  | 'contextAutoCompressThreshold',
  keyof HostSettingsDraft,
  string,
  number,
]

/**
 * 草稿 + 基准快照 → 只含**改动**的 patch。
 *
 * 数字按「解析后的值」比较：把 8192 改成 "8192 "（多个空格）不算改动，不该让保存亮起来。
 */
export function commitOf(draft: HostSettingsDraft, base: HostSettings): HostSettingsCommit {
  const patch: HostSettingsPatch = {}
  const invalid: string[] = []
  let changed = 0

  /** 非数字字段：值不同才进 patch（严格比较够用：全是布尔 / 枚举 / 字符串）。 */
  const decide = <K extends keyof HostSettingsPatch>(
    key: K,
    next: HostSettingsPatch[K],
    current: HostSettingsPatch[K],
  ): void => {
    if (next === current) return
    patch[key] = next
    changed += 1
  }

  decide('sandboxMode', draft.sandboxMode, base.sandboxMode)
  decide('allowEnvPrompt', draft.allowEnvPrompt, base.allowEnvPrompt)
  decide('defaultWorkspace', draft.defaultWorkspace.trim(), base.defaultWorkspace)
  decide('imageMaxDimension', draft.imageMaxDimension, base.imageMaxDimension)
  decide('imageConvertFormat', draft.imageConvertFormat, base.imageConvertFormat)
  decide(
    'imageVisionAnalyzeOptimize',
    draft.imageVisionAnalyzeOptimize,
    base.imageVisionAnalyzeOptimize,
  )
  decide('memoryEnabled', draft.memoryEnabled, base.memoryEnabled)
  decide('memoryRedistillEnabled', draft.memoryRedistillEnabled, base.memoryRedistillEnabled)
  decide('theme', draft.theme, base.theme)
  decide('hideToolCallThink', draft.hideToolCallThink, base.hideToolCallThink)
  decide('contextAutoCompress', draft.contextAutoCompress, base.contextAutoCompress)
  decide('notifyOnComplete', draft.notifyOnComplete, base.notifyOnComplete)

  const numeric: NumericField[] = [
    ['maxTokens', 'maxTokens', '单次回复长度', base.maxTokens],
    ['maxIterations', 'maxIterations', '验证轮数上限', base.maxIterations],
    ['maxToolRounds', 'maxToolRounds', '工具轮数上限', base.maxToolRounds],
    ['contextWindowTokens', 'contextWindowTokens', '上下文窗口', base.contextWindowTokens],
    [
      'modelRequestRetryCount',
      'modelRequestRetryCount',
      '请求失败重试次数',
      base.modelRequestRetryCount,
    ],
    ['memoryNormalTopK', 'memoryNormalTopK', '普通记忆注入条数', base.memoryNormalTopK],
    [
      'contextAutoCompressThreshold',
      'contextAutoCompressThreshold',
      '自动压缩阈值',
      base.contextAutoCompressThreshold,
    ],
  ]
  for (const [key, field, label, current] of numeric) {
    const value = numberField(draft[field] as string)
    if (value === null) {
      invalid.push(label)
      continue
    }
    if (value === current) continue
    patch[key] = value
    changed += 1
  }

  const permissionPatch: Record<string, HostPermissionDecision> = {}
  for (const item of base.permissions) {
    const next = draft.permissions[item.name]
    if (next && next !== item.decision) permissionPatch[item.name] = next
  }
  if (Object.keys(permissionPatch).length > 0) {
    patch.permissions = permissionPatch
    changed += 1
  }

  return { patch, changed, invalid }
}
