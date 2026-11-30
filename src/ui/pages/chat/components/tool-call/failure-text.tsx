/**
 * 工具失败的界面文案 —— `uiData.errorKind` 的**唯一**映射表（前端侧）。
 *
 * 契约（与 Rust `native_tools/presenter.rs` 对）：失败结果一定带 `uiData.errorKind`
 * （工具侧 `ToolFailure::new(code, ..)` 落库），界面按当前语言重建文案；`content` 是给模型看的
 * 固定英文，**只作技术细节**展示，不再当唯一文案 —— 否则中文界面里失败卡片只有一句英文。
 *
 * 三个出口：
 * - `failureReason(ui, opts?)`：只出「一句话原因」（折叠行、卡片抬头用），分不了类返回 `null`；
 * - `failureDetail(content)`：原文细节（空串表示没有）；
 * - `FailureBody`：失败卡片正文 = 原因抬头 + 原文细节（信息一条不丢，见 `docs/agents/12-commands.md`）。
 *
 * ⚠️ 新增 `errorKind` 时**必须**在这里补一条：`src/tests/ui/tool-failure-text.test.tsx` 会把
 * Rust 侧所有 `ToolFailure::new("...")` 的码与这里的 `case` 逐一对表，漏一个就红。
 */
import { t, tpl } from '@/ui/i18n'
import { formatSize } from '@/infrastructure/tools/file/common'

/** 失败侧 `uiData`（各工具按需带字段，这里一律按「可能没有」处理） */
type FailureUi = Record<string, any> | undefined

const str = (v: unknown): string => (typeof v === 'string' ? v.trim() : '')
const num = (v: unknown): number | null =>
  typeof v === 'number' && Number.isFinite(v) ? v : null

/** 路径类字段：文件工具用 `path`，脚本 / 读取类还可能是 `file_path` */
function pathOf(ui: FailureUi): string {
  return str(ui?.path) || str(ui?.file_path)
}

/** `not_found` 里被找的那个东西叫什么（服务卡片传「后台服务」，其余留空） */
export interface FailureReasonOpts {
  /** 被查找对象的称呼（如「后台服务」）；不给则用泛称「目标」 */
  subject?: string
}

/**
 * `uiData.errorKind` → 界面语言的一句话原因。
 *
 * 返回 `null` 表示分不了类（旧消息没有 `uiData` / 不认识的码 / 压根没有 `errorKind`）——
 * 调用方此时照旧显示模型侧原文。
 */
export function failureReason(
  ui: FailureUi,
  opts: FailureReasonOpts = {},
): string | null {
  const kind = str(ui?.errorKind)
  if (!kind) return null
  const path = pathOf(ui)

  switch (kind) {
    // ---------- 参数 / 定位 ----------
    case 'invalid_argument': {
      const param = str(ui?.parameter)
      return param
        ? tpl('参数「$__name__」缺失或不合法', { name: param })
        : t('参数缺失或不合法')
    }
    case 'not_found': {
      if (path) return tpl('文件不存在：$__path__', { path })
      const id = str(ui?.id)
      if (id) {
        return opts.subject
          ? tpl('未找到该$__subject__（ID：$__id__）', {
              subject: opts.subject,
              id,
            })
          : tpl('未找到 ID 为 $__id__ 的目标', { id })
      }
      return t('未找到目标')
    }

    // ---------- 权限 / 沙盒 / 交互 ----------
    case 'denied':
      return t('用户拒绝了该操作')
    case 'cancelled':
      return t('已取消')
    case 'timeout':
      return t('执行超时')
    case 'permission_denied': {
      const permission = str(ui?.permission)
      return permission
        ? tpl('权限设置禁止该操作：$__permission__', { permission })
        : t('权限设置禁止该操作')
    }
    case 'path_not_allowed':
      return path
        ? tpl('路径不在允许的范围内：$__path__', { path })
        : t('路径不在允许的范围内')
    case 'sandbox_readonly':
      return t('沙箱为只读模式，不能以「不使用沙箱」方式执行')
    case 'interaction_failed':
      return t('审批交互失败')

    // ---------- 通用失败（细节留在原文里） ----------
    case 'read_failed':
      return t('读取失败')
    case 'write_failed':
      return t('写入失败')
    case 'edit_failed':
      return t('编辑失败')
    case 'delete_failed':
      return t('删除失败')
    case 'mkdir_failed':
      return t('创建目录失败')
    case 'list_failed':
      return t('获取列表失败')
    case 'search_failed':
      return t('搜索失败')
    case 'info_failed':
      return t('获取文件信息失败')
    case 'fetch_failed':
      return t('请求失败')
    case 'convert_failed':
      return t('内容转换失败')
    case 'config_failed':
      return t('配置有误')
    case 'run_failed':
      return t('命令执行失败')
    case 'spawn_failed':
      return t('进程启动失败')
    case 'internal':
    case 'internal_error':
      return t('内部错误')

    // ---------- 执行结果类 ----------
    case 'nonzero_exit': {
      const code = num(ui?.exitCode)
      return code != null
        ? tpl('命令以退出码 $__code__ 结束', { code })
        : t('命令非零退出')
    }
    case 'exited_nonzero': {
      const code = num(ui?.returnCode)
      return code != null
        ? tpl('服务启动后异常退出（退出码 $__code__）', { code })
        : t('服务启动后异常退出')
    }
    case 'terminated':
      return t('已终止')

    // ---------- 各分类特有 ----------
    case 'invalid_timezone': {
      const tz = str(ui?.timezone)
      return tz ? tpl('无效的时区: $__tz__', { tz }) : t('无效的时区')
    }
    case 'file_exists':
      return path
        ? tpl('脚本文件已存在，不能覆盖：$__path__', { path })
        : t('脚本文件已存在，不能覆盖')
    case 'nothing_presented':
      return t('没有可展示的文件')
    case 'rag_unavailable':
      return t('知识库服务未初始化')
    case 'capacity_exceeded':
      return t('后台服务数量已达上限')
    case 'name_conflict': {
      const id = str(ui?.existingId)
      const pid = num(ui?.existingPid)
      return id
        ? tpl('同名服务已在运行（ID：$__id__ · 进程 $__pid__）', {
            id,
            pid: pid ?? '',
          })
        : t('同名服务已在运行')
    }
    case 'models_missing':
      return t('端侧视觉模型未安装')
    case 'image_send_failed':
      return t('图片发送给模型失败')
    case 'analyze_failed':
      return t('图片分析失败')
    case 'binary_response':
      return t('响应不是文本内容')
    case 'no_provider':
      return t('未配置搜索源')

    // ---------- parse_document（一份文档失败不影响其它文档） ----------
    case 'unsupported': {
      const ext = str(ui?.fileType)
      return tpl('不支持的文档格式：$__ext__', { ext: ext ? `.${ext}` : '' })
    }
    case 'too_large':
      return tpl('文件过大（$__size__ > $__limit__）', {
        size: formatSize(num(ui?.byteSize) ?? 0),
        limit: formatSize(num(ui?.limit) ?? 0),
      })
    case 'no_text':
      return t('未提取到文本，可能是扫描件或纯图片文档')
    case 'sheet_not_found':
      return tpl('工作表「$__name__」不存在', { name: str(ui?.requestedSheet) })

    // ---------- todo_write ----------
    case 'todos_not_array':
      return t('待办列表格式不正确')
    case 'too_many_todos':
      return t('待办项过多')
    case 'no_valid_task':
      return t('没有有效的待办项')

    default:
      return null
  }
}

/** 模型侧原文（技术细节）：只接受字符串，空串表示没有 */
export function failureDetail(content: unknown): string {
  return typeof content === 'string' ? content.trim() : ''
}

/**
 * 这些码的原文**只是把同一件事重说一遍**（没有任何额外技术信息），不再重复贴：
 * - `invalid_timezone`：原句只有时区名，原因里已经有了；
 * - `denied` / `cancelled`：`[User denied …]` / `[User cancelled]` 是流程结论；
 * - `nonzero_exit` / `exited_nonzero` / `terminated`：结果本体是一块终端，报告就在输出区。
 *
 * 其余一律把原文一并给出（方案 A：信息一条不丢 —— `*_failed` 的技术原因、`invalid_argument`
 * 具体缺哪个参数，全在原文里）。
 */
const REASON_ONLY_KINDS = new Set([
  'invalid_timezone',
  'denied',
  'cancelled',
  'nonzero_exit',
  'exited_nonzero',
  'terminated',
])

/**
 * 失败卡片正文。
 *
 * - 有原因 + 有细节 → 「原因」抬头 + 灰色小字的原文细节；
 * - 只有原因（`REASON_ONLY_KINDS`，原文与原因重复）→ 只显示原因；
 * - 分不了类 → 与改造前完全一致：原文照旧（旧消息 / 未知码）。
 */
export function FailureBody({
  ui,
  content,
  showDetail,
}: {
  ui?: Record<string, any>
  content?: unknown
  /** 覆盖默认取舍（默认：除 `REASON_ONLY_KINDS` 外都带上原文细节） */
  showDetail?: boolean
}) {
  const reason = failureReason(ui)
  const raw = failureDetail(content)
  // 分不了类时原文是唯一文案，必须给；分得类时看该码是否还有技术细节要看
  const wantDetail = showDetail ?? !REASON_ONLY_KINDS.has(str(ui?.errorKind))
  const detail = wantDetail ? raw : ''
  if (!reason) {
    if (!raw) return <div className="error tool-failure">{t('执行失败')}</div>
    // 旧消息 / 未知码：保持改造前的渲染（原文直接进 .error）
    return <div className="error tool-failure">{raw}</div>
  }
  return (
    <div className="error tool-failure">
      <div className="tool-failure-reason">{reason}</div>
      {detail && <div className="tool-failure-detail">{detail}</div>}
    </div>
  )
}
