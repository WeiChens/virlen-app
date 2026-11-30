import { t, tpl } from '@/ui/i18n'
import { toShortPath } from '@/utils/common'
import { chatState, sessionStore, settingsState } from '@/ui/store'
import { formatSize } from '@/infrastructure/tools/file/common'
import CodeBlock from '../message/code-block'
import { IToolCallMessage, ToolMessageProps } from './IToolCallMessage'
import { failureReason, FailureBody } from './failure-text'

/**
 * 把语言无关的目录树 uiData 渲染成本地化树状文本。
 *
 * 三处事实（`nodes` 树 / `totalItems` 总数 / `truncated` 是否被预算截断）都从同一份快照出：
 * 文本末尾那句「仅显示前 N 项（共 M 项）」就是 `truncated` + `maxItems` + `totalItems`，
 * 不再像以前那样只存在于模型侧文本里。
 *
 * ⚠️ 框线字符（`├──` / `└──` / `│`）**只在这里画**：模型侧文本（Rust `render_tree`）用 2 空格
 * 缩进，实测 600 项时纯缩进 ~3625 token 而框线树 ~6584（换 ASCII 也一样贵），但 `uiData.nodes`
 * 本身不带任何连接符 —— 所以界面可以随便用框线，模型一个 token 不为它付。
 */
function renderTree(ui: any): string {
  const lines: string[] = [String(ui.rootPath ?? '')]
  const walk = (nodes: any[], prefix: string) => {
    nodes.forEach((node, i) => {
      const isLast = i === nodes.length - 1
      const connector = isLast ? '└── ' : '├── '
      const nextPrefix = prefix + (isLast ? '    ' : '│   ')
      const sizeStr =
        !node.isDir && node.size != null ? `  (${formatSize(node.size)})` : ''
      const elidedStr = node.elided ? `  ${t('# 内部省略')}` : ''
      lines.push(
        `${prefix}${connector}${node.name}${node.isDir ? '/' : ''}${sizeStr}${elidedStr}`,
      )
      if (Array.isArray(node.children) && node.children.length > 0) {
        walk(node.children, nextPrefix)
      }
    })
  }
  walk(Array.isArray(ui.nodes) ? ui.nodes : [], '')
  lines.push('')
  lines.push(
    ui.truncated
      ? tpl('⚠️ 文件数量超过限制，仅显示前 $__max__ 项（共 $__total__ 项）', {
        max: ui.maxItems ?? 0,
        total: ui.totalItems ?? 0,
      })
      : tpl('总计 $__count__ 项', { count: ui.totalItems ?? 0 }),
  )
  return lines.join('\n')
}

class ListFilesMessage implements IToolCallMessage {
  getToolName(): string {
    return 'list_files'
  }
  getToolLabel(_type: string): string {
    return t('查看文件列表')
  }
  getShortText(props: ToolMessageProps): string | React.ReactNode {
    try {
      let input = props.useContent.input as any
      if (typeof input === 'object') {
        input = input.path || '.'
      }
      const workspace =
        sessionStore.getSession(chatState.value.currentSessionId)?.workspace ||
        settingsState.value.defaultWorkspace
      const shortPath = toShortPath(`${input}`, workspace)
      // 失败（目录不存在 / 不在允许范围 / 被取消）：折叠行说原因，而不是「找到 0 项」
      const reason = props.message?.isError
        ? failureReason(props.message.uiData as any)
        : null
      const count = reason ? null : props.message?.uiData?.count
      return (
        <div className="tool-short-row">
          <span className="tool-short-em">{shortPath}</span>
          {reason ? (
            <span className="tool-short-muted">{reason}</span>
          ) : (
            count != null && (
              <span className="tool-short-muted">
                {tpl('找到 $__count__ 项', { count })}
              </span>
            )
          )}
        </div>
      )
    } catch {
      return t('解析异常')
    }
  }
  getExpandView(props: ToolMessageProps): React.ReactNode {
    if (!props.expand) {
      return <></>
    }
    if (props.message?.isError) {
      return (
        <FailureBody
          ui={props.message.uiData as any}
          content={props.message.content}
        />
      )
    }
    try {
      const ui = props.message?.uiData as any
      // 有结构化目录树 → UI 侧本地化渲染；旧数据无 uiData → 回退模型侧文本
      const text =
        ui && Array.isArray(ui.nodes)
          ? renderTree(ui)
          : (props.message?.content as string)
      return (
        <CodeBlock
          style={{ marginLeft: 30 }}
          width={'80%'}
          maxHeight={600}
          showLineNumbers={false}>
          {text as unknown as React.ReactNode}
        </CodeBlock>
      )
    } catch {
      return <div className="error">{t('解析异常')}</div>
    }
  }
  diyWrapper(): boolean {
    return true
  }
}

export default ListFilesMessage
