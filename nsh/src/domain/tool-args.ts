// 工具入参的两种呈现 —— 拷贝自 `virlen-remote` 0.8.0 的 `protocol/tool-args.ts`。
//
// ⚠️ 与桌面端 `tool-call/primary-path.ts` 是同一套判据（键名以 core 的
// `tool_defs/definitions.json` 为准）：改这里等于改两端的卡片文案。
//
// 三条纪律：**按工具名取键** / **拿不到就不猜**（返回 `undefined`，界面只显示工具名）/
// **摘要只给主参数**（`write_file.content` 这类正文绝不进折叠态）。
// 两级共用同一个 `shortenPath` 回调：同一份路径不能在折叠态与展开态显示成两个样子。

/** 折叠态一行的长度上限。 */
export const TOOL_ARGS_MAX = 160

/**
 * 展开区（入参全文 / 工具输出）的长度上限 —— 超出走**中间省略**。
 *
 * 两头留、中间挖：结论都在两头（开头是命令，结尾是报错 / 汇总）。
 */
export const TOOL_DETAIL_MAX = 5000

/** 各工具的主参数键名（只列与兜底顺序不同的那些；其余走 `path` 通用规则）。 */
const PRIMARY_KEYS: Record<string, readonly string[]> = {
  read_file: ['path', 'paths'],
  delete_file: ['path', 'paths'],
  mkdir: ['path', 'paths'],
  execute_script: ['file_path'],
  search_knowledge_base: ['query'],
  list_knowledge_base_documents: ['knowledge_base_id'],
  get_knowledge_base_document: ['document_id', 'knowledge_base_id'],
  write_to_knowledge_base: ['document_name'],
  delete_knowledge_base_document: ['document_id', 'knowledge_base_id'],
  web_search: ['query'],
  web_fetch: ['url'],
  read_skill_source: ['name'],
  read_messages: ['message_id'],
  list_messages: ['keyword'],
  user_choice: ['question'],
}

/** 未知工具的兜底键序（`path` 在 `query` 之前，与桌面 `DefaultMessage` 一致）。 */
const FALLBACK_KEYS = [
  'command',
  'path',
  'paths',
  'file_path',
  'url',
  'query',
  'keyword',
  'name',
  'document_name',
  'document_id',
  'knowledge_base_id',
  'message_id',
  'question',
]

/** 路径类键名（这些键的值要过 `shortenPath`，其余原样）。 */
const PATH_KEYS = new Set(['path', 'paths', 'file_path', 'source', 'destination'])

export interface ToolArgsSummaryOptions {
  /** 路径缩短回调（桌面卡片同一口径）；不传 = 原样显示。 */
  shortenPath?: (path: string) => string
  maxLength?: number
}

/**
 * 一行入参摘要；没有可显示的内容时返回 `undefined`。
 *
 * 入参可能是 JSON 字符串（引擎透传 / 老数据）：解不开就**不给摘要**（半截 JSON 是噪音）。
 */
export function summarizeToolArgs(
  name: string,
  input: unknown,
  options: ToolArgsSummaryOptions = {},
): string | undefined {
  const max = options.maxLength ?? TOOL_ARGS_MAX
  const record = asRecord(input)
  if (!record) {
    if (typeof input === 'string' && looksLikeJson(input)) return undefined
    const text = scalarText(input)
    return text ? clip(collapse(text), max) : undefined
  }

  const short = options.shortenPath ?? ((path: string) => path)
  const text = summarize(name, record, short)
  return text ? clip(collapse(text), max) : undefined
}

function summarize(
  name: string,
  rec: Record<string, unknown>,
  short: (path: string) => string,
): string | undefined {
  switch (name) {
    // 命令就是这件事本身（tips 留给桌面卡片）
    case 'execute_command':
      return scalarText(rec.command)

    case 'copy_move_file': {
      const source = pathText(rec.source, short)
      const dest = pathText(rec.destination, short)
      if (!source && !dest) return undefined
      if (source && dest) return `${source} → ${dest}`
      return source || dest
    }

    // 与桌面 `SearchTextInFileMessage` 同一句式：「在 X 中搜索 Y」
    case 'search_text_in_files':
    case 'search_files_by_name': {
      const root = pathText(rec.path, short)
      const query = scalarText(rec.query)
      if (root && query) return `在 ${root} 中搜索 ${query}`
      return query ?? root
    }

    case 'read_file': {
      const paths = pathList(rec, short)
      if (!paths) return undefined
      const range = readRange(rec)
      return range ? `${paths} ${range}` : paths
    }

    case 'write_file': {
      const path = pathText(rec.path, short)
      if (!path) return undefined
      const lines = typeof rec.content === 'string' ? countLines(rec.content) : 0
      return lines > 0 ? `${path} · 写入 ${lines} 行` : path
    }

    case 'edit_file': {
      const path = pathText(rec.path, short)
      const stat = editStat(rec)
      if (!path) return stat
      return stat ? `${path} · ${stat}` : path
    }

    case 'todo_write': {
      const todos = rec.todos
      if (Array.isArray(todos)) return `更新了 ${todos.length} 项任务`
      return undefined
    }

    default:
      break
  }

  const keys = PRIMARY_KEYS[name] ?? FALLBACK_KEYS
  for (const key of keys) {
    const value = rec[key]
    if (Array.isArray(value)) {
      const list = listText(value, short)
      if (list) return list
      continue
    }
    const text = pathOrScalar(key, value, short)
    if (text) return text
  }

  return objectFallback(rec, short)
}

/** 一个键都不命中时的兜底：最多两个「键=值」。 */
function objectFallback(
  rec: Record<string, unknown>,
  short: (path: string) => string,
): string | undefined {
  const parts: string[] = []
  for (const key of Object.keys(rec)) {
    if (parts.length >= 2) break
    const value = rec[key]
    if (Array.isArray(value)) continue
    const text = pathOrScalar(key, value, short)
    if (text) parts.push(`${key}=${text}`)
  }
  return parts.length ? parts.join(' ') : undefined
}

function pathOrScalar(
  key: string,
  value: unknown,
  short: (path: string) => string,
): string | undefined {
  if (PATH_KEYS.has(key)) return pathText(value, short)
  return scalarText(value)
}

function pathText(value: unknown, short: (path: string) => string): string | undefined {
  if (typeof value !== 'string') return undefined
  const trimmed = value.trim()
  return trimmed ? short(trimmed) : undefined
}

/** 路径列表：首项 + `+N`（与桌面一样不铺开一串）。 */
function listText(values: readonly unknown[], short: (path: string) => string): string | undefined {
  const items: string[] = []
  for (const value of values) {
    const text = pathText(value, short)
    if (text) items.push(text)
  }
  if (items.length === 0) return undefined
  if (items.length === 1) return items[0]
  return `${items[0]} +${items.length - 1}`
}

/** `path` / `paths` 两种形状统一成一行（批量形态优先：那是真正的覆盖面）。 */
function pathList(rec: Record<string, unknown>, short: (path: string) => string): string | undefined {
  if (Array.isArray(rec.paths)) {
    const text = listText(rec.paths, short)
    if (text) return text
  }
  return pathText(rec.path, short)
}

function readRange(rec: Record<string, unknown>): string | undefined {
  const start = numberText(rec.start_line)
  if (!start) return undefined
  const max = numberText(rec.max_lines)
  return max ? `${start}-${start + max - 1}` : `${start}`
}

/** `edit_file` 的改动规模（与桌面 `EditFileMessage` 的降级分支同一条算法：按入参行数估）。 */
function editStat(rec: Record<string, unknown>): string | undefined {
  let del = 0
  let ins = 0
  const edits = Array.isArray(rec.edits)
    ? rec.edits
    : [{ old_string: rec.old_string, new_string: rec.new_string }]
  for (const edit of edits) {
    const item = asRecord(edit)
    if (!item) continue
    if (typeof item.old_string === 'string') del += countLines(item.old_string)
    if (typeof item.new_string === 'string') ins += countLines(item.new_string)
  }
  const parts: string[] = []
  if (del > 0) parts.push(`减少 ${del}行`)
  if (ins > 0) parts.push(`新增 ${ins}行`)
  return parts.length ? parts.join(',') : undefined
}

/** 行数（末尾空行不算）。 */
function countLines(text: string): number {
  const body = text.replace(/\n+$/, '')
  return body.trim() ? body.split('\n').length : 0
}

function scalarText(value: unknown): string | undefined {
  if (typeof value === 'string') return value.trim() || undefined
  if (typeof value === 'number' && Number.isFinite(value)) return String(value)
  if (typeof value === 'boolean') return String(value)
  return undefined
}

function numberText(value: unknown): number | undefined {
  const n = typeof value === 'string' ? Number(value) : value
  return typeof n === 'number' && Number.isInteger(n) && n > 0 ? n : undefined
}

/** 对象视图；JSON 字符串也认（解析失败返回 `undefined`，不抛）。 */
function asRecord(input: unknown): Record<string, unknown> | undefined {
  if (input && typeof input === 'object' && !Array.isArray(input)) {
    return input as Record<string, unknown>
  }
  if (typeof input === 'string') {
    const trimmed = input.trim()
    if (!trimmed.startsWith('{')) return undefined
    try {
      const parsed = JSON.parse(trimmed)
      if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
        return parsed as Record<string, unknown>
      }
    } catch {
      return undefined
    }
  }
  return undefined
}

function looksLikeJson(text: string): boolean {
  const trimmed = text.trim()
  return trimmed.startsWith('{') || trimmed.startsWith('[')
}

/** 换行 / 连续空白压成单个空格：多行命令在行内摘要里必须是一行。 */
function collapse(text: string): string {
  return text.replace(/\s+/g, ' ').trim()
}

function clip(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max)}…` : text
}

/**
 * 中间省略 —— 头尾都留，挖掉中间；被省略的字符数写进正文
 * （`…（中间省略 N 字符）…` 是「这里少了东西」的唯一凭证，只看长度看不出来）。
 */
export function elideMiddle(text: string, max: number = TOOL_DETAIL_MAX): string {
  if (max <= 0) return ''
  if (text.length <= max) return text
  // 标记本身也要占额度：先按最坏情况留余量，末尾再兜一次硬截（结果绝不超上限）
  const keep = Math.max(2, max - MARKER_RESERVE)
  const headLength = Math.ceil(keep / 2)
  const head = text.slice(0, headLength)
  const tail = text.slice(text.length - (keep - headLength))
  const omitted = text.length - head.length - tail.length
  const result = `${head}\n\n${omittedMark(omitted)}\n\n${tail}`
  return result.length <= max ? result : result.slice(0, max)
}

const MARKER_RESERVE = 32

function omittedMark(omitted: number): string {
  return `…（中间省略 ${omitted} 字符）…`
}

export interface ToolArgsFormatOptions {
  /** 必须与 `summarizeToolArgs` 传的是**同一个**回调（否则折叠态与展开态路径不一致）。 */
  shortenPath?: (path: string) => string
  maxLength?: number
}

/**
 * 入参全文（展开区用）：两空格缩进的 JSON，路径按工作目录缩短，超长中间省略。
 *
 * 与摘要的取舍相反：这里允许出现正文（`write_file.content` 会原样出现），前提是用户**主动点开**。
 */
export function formatToolArgs(
  input: unknown,
  options: ToolArgsFormatOptions = {},
): string | undefined {
  const max = options.maxLength ?? TOOL_DETAIL_MAX
  const short = options.shortenPath ?? ((path: string) => path)
  const value = normalizeDetail(input)
  if (value === undefined || isEmptyDetail(value)) return undefined
  const text =
    typeof value === 'object'
      ? JSON.stringify(shortenPathValues(value, short), null, 2)
      : String(value)
  const trimmed = (text ?? '').trim()
  return trimmed ? elideMiddle(trimmed, max) : undefined
}

/** 归一化入参：JSON 字符串解开、普通文本原样、标量转文本；解不开的 JSON 原样给出（那是现场）。 */
function normalizeDetail(input: unknown): unknown {
  if (input === undefined || input === null) return undefined
  if (typeof input === 'string') {
    const trimmed = input.trim()
    if (!trimmed) return undefined
    if (!looksLikeJson(trimmed)) return trimmed
    try {
      return JSON.parse(trimmed)
    } catch {
      return trimmed
    }
  }
  if (typeof input === 'object') return input
  return scalarText(input)
}

/** 空入参（`{}` / `[]`）→ 没有可展示的东西（摆一个 `{}` 会让人以为漏显示了什么）。 */
function isEmptyDetail(value: unknown): boolean {
  if (Array.isArray(value)) return value.length === 0
  if (value && typeof value === 'object') return Object.keys(value as object).length === 0
  return false
}

/** 递归把路径键的值缩短（键名与 `PATH_KEYS` 同一份）。 */
function shortenPathValues(value: unknown, short: (path: string) => string): unknown {
  if (Array.isArray(value)) return value.map((item) => shortenPathValues(item, short))
  if (!value || typeof value !== 'object') return value
  const out: Record<string, unknown> = {}
  for (const [key, raw] of Object.entries(value as Record<string, unknown>)) {
    out[key] = PATH_KEYS.has(key) ? shortenPathValue(raw, short) : shortenPathValues(raw, short)
  }
  return out
}

function shortenPathValue(value: unknown, short: (path: string) => string): unknown {
  if (typeof value === 'string') return short(value)
  if (Array.isArray(value)) return value.map((item) => shortenPathValue(item, short))
  return shortenPathValues(value, short)
}
