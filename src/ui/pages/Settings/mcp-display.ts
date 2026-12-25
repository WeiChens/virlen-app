/**
 * mcp-display — MCP 设置页（列表卡片 + 编辑弹窗）共用的**展示辅助**（纯函数）。
 *
 * 单独成文件的原因：列表（`mcp-settings.tsx`）与弹窗（`mcp-edit-modal.tsx`）两处都要用，
 * 而弹窗是列表的子组件 —— 两边互相 import 会成环。
 * 这里的 `t()` / `tpl()` 也在 `tests/ui/mcp-i18n-keys.test.ts` 的扫描名单里（新增文案别漏翻）。
 */
import { t, tpl } from '@/ui/i18n'
import type { McpServerConfig, McpServerStatus } from '@/domain/mcp'

/** 运行态 → 一行完整文案（弹窗「运行状态」用） */
export function stateLabel(status: McpServerStatus | undefined): string {
  if (!status) return t('正在连接…')
  switch (status.state) {
    case 'ready':
      return tpl('已连接 · $__count__ 个工具', { count: status.toolCount })
    case 'connecting':
      return t('正在连接…')
    case 'backoff':
      return tpl('重连中（$__current__/$__max__）', {
        current: status.attempt ?? 0,
        max: status.maxAttempts ?? 0,
      })
    case 'failed':
    case 'error':
      return t('连接失败')
    default:
      return t('已禁用')
  }
}

/**
 * 状态胶囊里的短文案：**不带工具数**。
 * 卡片底部已经有「x/y 工具启用」，胶囊里再说一遍会让 220px 宽的卡片放不下。
 */
export function capsuleLabel(status: McpServerStatus | undefined): string {
  if (!status) return t('正在连接…')
  switch (status.state) {
    case 'ready':
      return t('已连接')
    case 'connecting':
      return t('正在连接…')
    case 'backoff':
      return tpl('重连中（$__current__/$__max__）', {
        current: status.attempt ?? 0,
        max: status.maxAttempts ?? 0,
      })
    case 'failed':
    case 'error':
      return t('连接失败')
    default:
      return t('已禁用')
  }
}

/** 过渡态（连接中 / 退避重连）：胶囊里的圆点会呼吸，终态保持静止 */
export function isPendingState(status: McpServerStatus | undefined): boolean {
  return status?.state === 'connecting' || status?.state === 'backoff'
}

/** 完整启动命令行 / URL（诊断里要看全：参数被截断就没法拿它去终端里复现） */
export function commandLine(config: McpServerConfig): string {
  if (config.transport === 'http') return config.url ?? ''
  return [config.command ?? '', ...(config.args ?? [])].join(' ')
}

/**
 * 卡片底部的「工具数」一行。
 *
 * - 已连上（`allTools` 有内容）：`已启用 / 服务器提供的总数`；
 *   `enabledTools` 为 `undefined` = 不限制（白名单语义「全部」），此时启用数就是总数；
 * - 没连上但配置里已有白名单：只报白名单条数（总得连上才知道）；
 * - 其余：`全部工具`（默认不限制）。
 */
export function toolCountText(
  config: McpServerConfig,
  status: McpServerStatus | undefined,
): string {
  const total = status?.allTools?.length ?? 0
  if (total > 0) {
    const enabled =
      config.enabledTools === undefined
        ? total
        : Math.min(status?.toolCount ?? status?.tools.length ?? 0, total)
    return tpl('$__enabled__/$__total__ 工具启用', { enabled, total })
  }
  if (config.enabledTools !== undefined) {
    return tpl('$__count__ 个工具', { count: config.enabledTools.length })
  }
  return t('全部工具')
}
