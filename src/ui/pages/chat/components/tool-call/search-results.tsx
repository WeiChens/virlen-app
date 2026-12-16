/**
 * 搜索结果卡片（`search_files_by_name` / `search_text_in_files` 共用）—— 展开视图的小零件。
 *
 * 两份 uiData 都是「结构化的命中清单」，界面只拿它们渲染，**不再贴模型侧英文原文**
 *（旧消息没有 `uiData.items` 时才回落 `content`）。命中行可点：交给 `tool-file-open-service`
 * 在右侧面板打开该文件（与文件树双击同一条链路）；没有宿主则退到编辑器（与文件卡片同源）。
 *
 * 路径 / 命中行 / 截断 / 总数全部来自 `uiData`：模型侧的英文句子不再参与排版。
 */
import { t, tpl } from '@/ui/i18n'
import { showToast } from '@/ui/components/shared/Toast'
import { toAbsolutePath } from '@/utils/common'
import { editorService } from '@/services/editor-service'
import { openFileInPanel } from '@/services/tool-file-open-service'

/** 行号徽标（等宽，右对齐；没有行号就不渲染） */
export function LineBadge({ line }: { line?: number }) {
  if (typeof line !== 'number' || !Number.isFinite(line)) return null
  return <span className="tool-search-line">{line}</span>
}

/**
 * 在右侧面板打开文件（宿主登记时）；没有宿主则退到编辑器（与文件卡片「编辑器打开」同源）。
 *
 * 面板打开不了（没宿主）时把 `line` 一并交给编辑器（与 `ReadFileMessage` 的「编辑器打开」同口径，
 * 命中行能直接落到那一行）；编辑器也没配置（`openFile` 返回 `ok: false` 而不抛）时给一句 toast，
 * 不然用户点了没有任何反馈。
 */
export function openSearchHit(
  path: string,
  workspace?: string,
  line?: number,
): void {
  if (!path) return
  const target = toAbsolutePath(path, workspace)
  if (openFileInPanel(target)) return
  void editorService
    .openFile(
      typeof line === 'number' && Number.isFinite(line)
        ? { filePath: target, line }
        : { filePath: target },
    )
    .then((result) => {
      if (!result?.ok) showToast(t('打开失败'))
    })
    .catch(() => showToast(t('打开失败')))
}

/**
 * 复制纯文本：`navigator.clipboard.writeText` 优先，失败退 `execCommand`（两者都不可用
 * 才提示失败）。不引 utils/clipboard：那支是给图片字节用的重模块，这里只要一段纯文本。
 */
export function copySearchText(text: string): void {
  if (!text) return
  const changed = () => showToast(t('已复制到剪贴板'))
  const fallback = () => {
    let textarea: HTMLTextAreaElement | null = null
    try {
      textarea = document.createElement('textarea')
      textarea.value = text
      textarea.style.position = 'fixed'
      textarea.style.top = '-1000px'
      textarea.style.opacity = '0'
      document.body.appendChild(textarea)
      textarea.select()
      const ok = document.execCommand('copy')
      if (ok) changed()
      else showToast(t('复制失败'))
    } catch {
      showToast(t('复制失败'))
    } finally {
      // 抛异常时也不能把临时节点漏在 DOM 里
      textarea?.remove()
    }
  }
  if (navigator.clipboard?.writeText) {
    navigator.clipboard.writeText(text).then(changed).catch(fallback)
  } else {
    fallback()
  }
}

/** 截断提示语（`truncated` 时才显示）：`⚠️ 结果已截断，仅显示前 N 项（共 M 项）` */
export function truncatedNote(
  truncated: boolean | undefined,
  shown: number,
  total: number,
): string {
  if (truncated !== true) return ''
  return tpl('⚠️ 结果已截断，仅显示前 $__shown__ 项（共 $__total__ 项）', {
    shown,
    total,
  })
}
