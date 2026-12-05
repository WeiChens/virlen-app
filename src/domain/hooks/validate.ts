/**
 * 保存前的就地校验（只为「不用往返一趟后端就给出提示」）。
 *
 * ⚠️ 权威实现是 Rust `HookManifest::validate`：真正的拦截在 `cmd_hooks_upsert` 里做，这里放过去
 * 也存不下来。所以本文件只拦**一定错**的情况（空 id / 非法字符 / 越界），不做任何「猜意图」的纠正 ——
 * 两份规则一旦开始各自演化，界面就会开始允许后端拒绝的东西。
 *
 * 错误返回 i18n 键 + 占位符变量（不是拼好的句子）：领域层不该替 UI 决定语言。
 */
import type { HookLimits, HookManifest, HookPointInfo } from './types'

/** `id` 同时是脚本文件名，因此只允许这些字符（Rust 侧同口径） */
export const HOOK_ID_PATTERN = /^[A-Za-z0-9_-]{1,64}$/

export interface HookValidationError {
  /** i18n 键（中文即 key），可含 `$__name__` 占位符 */
  key: string
  params?: Record<string, string | number>
  /**
   * 出错字段 —— 编辑器按它把用户送到出错的那一页 / 那个输入框。
   *
   * 三条规则当前都落在「基本信息」里，但这不该由 UI 猜（过去靠错误文案反推字段，
   * 一改文案就静默失配）：字段是规则的一部分，跟 key 一起给出。
   */
  field: HookValidationField
}

/** 出错字段（与编辑器「基本信息」里的控件一一对应） */
export type HookValidationField = 'id' | 'hooks' | 'timeout'

/** 返回错误（`null` = 合规） */
export function validateHookManifest(
  manifest: HookManifest,
  limits: HookLimits,
  knownHooks: HookPointInfo[],
): HookValidationError | null {
  if (!HOOK_ID_PATTERN.test(manifest.id)) {
    return {
      key: '插件 id 只能包含字母、数字、- 和 _，长度 1–64（它同时是脚本文件名）',
      field: 'id',
    }
  }
  // 没有挂载点的插件永远不会被调用 —— 与后端同一条：保存那一刻就拦住，而不是让它静静地躺在列表里
  if (manifest.hooks.length === 0) {
    return { key: '至少选择一个挂载点', field: 'hooks' }
  }
  const available = knownHooks.map((point) => point.hook)
  const unknown = manifest.hooks.find(
    (hook) => available.length > 0 && !available.includes(hook),
  )
  if (unknown) {
    return {
      key: '挂载点不存在，可用：$__hooks__',
      params: { hooks: available.join(' / ') },
      field: 'hooks',
    }
  }
  if (
    !Number.isFinite(manifest.timeoutMs) ||
    manifest.timeoutMs < limits.minTimeoutMs ||
    manifest.timeoutMs > limits.maxTimeoutMs
  ) {
    return {
      key: '超时必须落在 $__min__–$__max__ ms',
      params: { min: limits.minTimeoutMs, max: limits.maxTimeoutMs },
      field: 'timeout',
    }
  }
  return null
}
