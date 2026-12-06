// 工具卡的「这次到底改了什么」：把 `edit_file` / `write_file` 的入参折成一份行级 diff。
//
// 为什么不做完整的 LCS diff：成本（算法 + 结果难解释）不值 —— 这里只做
// **首尾公共行折叠 + 中间逐行配对**：中间同一位置上相同的行留成 `keep`，不同的位置一删一增。
// 代价写在明处：中间每处改动都会带上它的「对面」（未改的行如果不是成对出现，也会被拆成删/增）
// —— 宁可少显示几行上下文，也不假装做了真正的行对齐。
//
// ⚠️ 只画**能确定**的东西：
// - `write_file` 是整份覆盖，旧内容不在入参里 → 全部按「新增」画，不假装知道旧文件长什么样；
// - 拿不到 `content` / `edits` 就返回 `null`（调用方按「没有 diff」处理，不猜）。
//
// 行号口径：`oldLine` / `newLine` 都是 1 起的**片段行号**（不是文件里的绝对行号 ——
// 入参里没有 `oldStartLine`，编一个绝对行号就是假话）。

/** 一行的角色：没动 / 新增 / 删除。 */
export type DiffLineKind = 'keep' | 'add' | 'del'

export interface DiffLine {
  kind: DiffLineKind
  text: string
  /** 这行在**旧**文本片段里的行号（1 起；`add` 没有）。 */
  oldLine?: number
  /** 这行在**新**文本片段里的行号（1 起；`del` 没有）。 */
  newLine?: number
}

export interface DiffHunk {
  lines: DiffLine[]
  /** 新增 / 删除的行数（`keep` 不算）。 */
  added: number
  removed: number
}

export interface ToolDiff {
  /** 入参里的文件路径（有就给：多段改动时用户要靠它确认改的是哪个文件）。 */
  path?: string
  hunks: DiffHunk[]
}

/** 出 diff 的两个工具。其余工具的入参照旧按 JSON 原文展示。 */
const DIFF_TOOLS = new Set(['edit_file', 'write_file'])

export function isDiffTool(name: string | undefined): boolean {
  return name !== undefined && DIFF_TOOLS.has(name)
}

/**
 * 工具入参 → 要画的 diff；不是改文件的工具、或入参里没有可画的内容 → `null`。
 *
 * `name` 走 `MessageDTO.toolName`（引擎里由 `toolCallId` 反查得到），拿不到就是 `undefined` ——
 * 那时按「不是 diff 工具」处理：显示 JSON 原文至少是事实，猜一个 diff 不是。
 */
export function toolDiff(name: string | undefined, input: unknown): ToolDiff | null {
  if (!isDiffTool(name)) return null
  const record = asRecord(input)
  if (!record) return null
  const hunks = (name === 'write_file' ? writeHunks(record) : editHunks(record)).filter(
    (hunk) => hunk.lines.length > 0,
  )
  if (hunks.length === 0) return null
  const path = typeof record.path === 'string' && record.path.trim() ? record.path.trim() : undefined
  return path ? { path, hunks } : { hunks }
}

/** `write_file`：入参里只有新内容 → 全部按新增画（旧内容不可知，见文件头）。 */
function writeHunks(record: Record<string, unknown>): DiffHunk[] {
  if (typeof record.content !== 'string') return []
  return [diffLines('', record.content)]
}

/**
 * `edit_file`：`edits[]`（当前契约，一次调用可改多处）或老的顶层 `old_string` / `new_string`。
 *
 * 每处改动各占一块：它们在文件里并不相邻，拼成一份会伪造出中间那些没显示的行。
 */
function editHunks(record: Record<string, unknown>): DiffHunk[] {
  const raw: unknown[] = Array.isArray(record.edits)
    ? record.edits
    : [{ old_string: record.old_string, new_string: record.new_string }]
  const hunks: DiffHunk[] = []
  for (const item of raw) {
    const edit = asRecord(item)
    if (!edit) continue
    const before = typeof edit.old_string === 'string' ? edit.old_string : ''
    const after = typeof edit.new_string === 'string' ? edit.new_string : ''
    // 两边都空 = 这次编辑什么也没改，不占一块位置
    if (!before && !after) continue
    hunks.push(diffLines(before, after))
  }
  return hunks
}

/**
 * 两段文本的逐行差异。
 *
 * 步骤：① 从头吃掉完全相同的行（首）；② 从尾吃掉完全相同的行（尾，不与首重叠）；
 * ③ 中间逐行配对 —— 同一位置相同则 `keep`，否则一删一增，多出来的一侧各自收尾。
 */
export function diffLines(oldText: string, newText: string): DiffHunk {
  const before = splitLines(oldText)
  const after = splitLines(newText)

  let head = 0
  while (head < before.length && head < after.length && before[head] === after[head]) head++

  let tail = 0
  while (
    tail < before.length - head &&
    tail < after.length - head &&
    before[before.length - 1 - tail] === after[after.length - 1 - tail]
  ) {
    tail++
  }

  const lines: DiffLine[] = []
  for (let i = 0; i < head; i++) {
    lines.push({ kind: 'keep', text: before[i], oldLine: i + 1, newLine: i + 1 })
  }

  const midOld = before.slice(head, before.length - tail)
  const midNew = after.slice(head, after.length - tail)
  let a = 0
  let b = 0
  while (a < midOld.length || b < midNew.length) {
    if (a < midOld.length && b < midNew.length && midOld[a] === midNew[b]) {
      lines.push({ kind: 'keep', text: midOld[a], oldLine: head + a + 1, newLine: head + b + 1 })
      a++
      b++
    } else if (a < midOld.length && b < midNew.length) {
      lines.push({ kind: 'del', text: midOld[a], oldLine: head + a + 1 })
      lines.push({ kind: 'add', text: midNew[b], newLine: head + b + 1 })
      a++
      b++
    } else if (a < midOld.length) {
      lines.push({ kind: 'del', text: midOld[a], oldLine: head + a + 1 })
      a++
    } else {
      lines.push({ kind: 'add', text: midNew[b], newLine: head + b + 1 })
      b++
    }
  }

  for (let i = 0; i < tail; i++) {
    const oldIndex = before.length - tail + i
    const newIndex = after.length - tail + i
    lines.push({ kind: 'keep', text: before[oldIndex], oldLine: oldIndex + 1, newLine: newIndex + 1 })
  }

  let added = 0
  let removed = 0
  for (const line of lines) {
    if (line.kind === 'add') added++
    else if (line.kind === 'del') removed++
  }
  return { lines, added, removed }
}

/**
 * 文本 → 行：LF 归一，末尾那一个换行不算多一行（与 `tool-args.ts::countLines` 同口径）。
 *
 * 只去掉**一个**末尾空行：`"a\n\n"` 是「a 加一个空行」两行，不是一行。
 */
function splitLines(text: string): string[] {
  const body = text.replace(/\r\n?/g, '\n')
  if (!body) return []
  const lines = body.split('\n')
  if (lines[lines.length - 1] === '') lines.pop()
  return lines
}

/** 对象视图；入参可能是 JSON 字符串（引擎透传 / 老数据），解不开就是 `undefined`。 */
function asRecord(value: unknown): Record<string, unknown> | undefined {
  if (value && typeof value === 'object' && !Array.isArray(value)) {
    return value as Record<string, unknown>
  }
  if (typeof value !== 'string') return undefined
  const trimmed = value.trim()
  if (!trimmed.startsWith('{')) return undefined
  try {
    const parsed: unknown = JSON.parse(trimmed)
    return parsed && typeof parsed === 'object' && !Array.isArray(parsed)
      ? (parsed as Record<string, unknown>)
      : undefined
  } catch {
    return undefined
  }
}
