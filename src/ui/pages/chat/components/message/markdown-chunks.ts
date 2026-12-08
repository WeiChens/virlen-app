/**
 * markdown 增量切块（框架无关，纯逻辑）—— 流式正文「按块缓存」的地基。
 *
 * 背景（性能体检 §11.121）：`react-markdown` 每次收到新 children 都会把**整篇**重新
 * `parse → run → toJsxRuntime`。流式回复每帧都换 content，于是每帧成本 = O(全文长度)，
 * 长回复（20KB+）单帧几十毫秒、且越写越卡。旧的「前缀冻结」只是把它降成「分界点移动时 O(全文)」，
 * 列表 / 引用 / 表格一出现就退化成不切分（判定太保守），实测长回复仍然整篇重解析。
 *
 * 本模块只做一件事：把正文切成**块**序列。已闭合的块与后续追加内容无关，因此它的解析结果
 * 可以永久缓存（缓存与渲染在 `incremental-markdown.tsx`）。稳态下每帧只重新解析「还在长的尾块」。
 *
 * ── 正确性策略（两阶段，宁可少切不可切错）─────────────────────
 * ① 廉价行级规则给出候选切点：`safe`（可证明等价，免校验）/ `yes`（倾向可切）/ `verify`（有歧义）/ `no`。
 * ② 对 `yes` / `verify` 的候选点做**真正的等价性校验**：把
 *      「窗口文本整篇跑一遍管线」
 *    与「在切点分成两段各跑一遍后拼接」
 *    的顶层 hast 结构比对，不一致就不切。
 *
 * ⚠️ 校验必须跑**与渲染完全相同的管线**（remark + rehype）：
 * - 少了 `remark-gfm`：GFM 表格在 CommonMark 下只是普通段落 → 误判为等价，表格被切坏；
 * - 少了 rehype 侧的 `rehype-raw`：跨块的 raw HTML（`<details>` 开在前一块、闭在后一块）
 *   在整篇解析时会把中间内容**全部吞进标签**，只有到 hast 这一层才看得见差异；
 * - `allowDangerousHtml: true` 必须与 `react-markdown` 内部一致，否则 hast 结构本身就不同。
 *
 * ── 已知必须整篇解析的情况 ────────────────────────────────
 * 链接引用定义 `[label]: url` / 脚注定义 `[^label]: …`：定义可以写在文末而被前文引用，
 * 切开后前一块就拿不到定义 → 直接返回 `needsFullParse`（调用方退化为整篇渲染）。
 * AI 回复里出现「参考文献式」写法时那条消息没有加速，这是正确性优先的取舍。
 */
import { unified } from 'unified'
import remarkParse from 'remark-parse'
import remarkRehype from 'remark-rehype'

export interface Block {
  /** 稳定 key：只由块起始 offset 决定 —— 追加内容不会让已存在块的 key 变化 */
  key: string
  /** 块起始字符 offset */
  start: number
  /** 块结束字符 offset（不含） */
  end: number
  /** 块文本 */
  text: string
  /** 是否是「还在生长」的尾块 —— 它每帧都要重新解析 */
  open: boolean
}

export interface SplitResult {
  blocks: Block[]
  /** 是否检测到必须先整篇解析的结构（链接引用定义 / 脚注定义） */
  needsFullParse: boolean
  /** 降级原因（便于排查） */
  reason?: string
}

export interface SplitOptions {
  /** 与渲染层**完全一致**的 remark 插件（影响 markdown → mdast） */
  remarkPlugins?: readonly unknown[]
  /** 与渲染层**完全一致**的 rehype 插件（影响 mdast → hast，尤其 rehype-raw） */
  rehypePlugins?: readonly unknown[]
}

// ---------------------------------------------------------------------------
// 行级分类
// ---------------------------------------------------------------------------

const FENCE_RE = /^ {0,3}(`{3,}|~{3,})/
const HEADING_RE = /^ {0,3}#{1,6}(\s|$)/
const LIST_ITEM_RE = /^ {0,3}([-*+]|\d{1,9}[.)])(\s|$)/
const QUOTE_RE = /^ {0,3}>/
const REF_DEF_RE = /^ {0,3}\[[^\]]+\]:\s*\S/
const FOOT_DEF_RE = /^ {0,3}\[\^[^\]]+\]:/
const THEMATIC_BREAK_RE = /^ {0,3}((\*[ \t]*){3,}|(-[ \t]*){3,}|(_[ \t]*){3,})$/
/** 块级 raw HTML 起始行（`<div>` / `</div>` / `<!--` …），会跨块影响 hast */
const HTML_START_RE = /^ {0,3}<(?:!--|\/?[A-Za-z])/
/** HTML 里的自闭合标签：不产生「未闭合区域」 */
const VOID_TAGS = new Set([
  'area',
  'base',
  'br',
  'col',
  'embed',
  'hr',
  'img',
  'input',
  'link',
  'meta',
  'param',
  'source',
  'track',
  'wbr',
])

type LineKind =
  | 'blank'
  | 'list'
  | 'quote'
  | 'heading'
  | 'fence'
  | 'hr'
  | 'html'
  | 'text'
  | 'indented'

function isBlank(line: string): boolean {
  return line.trim() === ''
}

function indentOf(line: string): number {
  let n = 0
  while (n < line.length && (line[n] === ' ' || line[n] === '\t')) n++
  return n
}

function kindOf(line: string): LineKind {
  if (isBlank(line)) return 'blank'
  if (indentOf(line) >= 4) return 'indented'
  if (HTML_START_RE.test(line)) return 'html'
  if (LIST_ITEM_RE.test(line)) return 'list'
  if (QUOTE_RE.test(line)) return 'quote'
  if (HEADING_RE.test(line)) return 'heading'
  if (FENCE_RE.test(line)) return 'fence'
  if (THEMATIC_BREAK_RE.test(line)) return 'hr'
  return 'text'
}

// ---------------------------------------------------------------------------
// raw HTML 区域扫描
// ---------------------------------------------------------------------------

/**
 * 扫「块级 raw HTML 区域」：返回每行是否处于某个尚未闭合的块级标签内部。
 *
 * 为什么必须做：`rehype-raw` 会把整棵树重新序列化后交给 parse5 再解析，一个没闭合的
 * `<div>` / `<details>` 会把它**后面的兄弟节点全部吞进去**。于是「整篇解析」与「分段解析」
 * 结果不同 —— 这种行绝不能当切点。
 *
 * ⚠️ CommonMark 的 HTML 块在空行处结束，但 rehype-raw 的吞并效果**不会**（实测
 * `<div>` + 空行 + 段落，整篇解析时段落仍在 div 里）。所以这里按标签栈一直跟踪到闭合。
 */
function scanRawHtmlRegions(lines: string[], inFenceLine: boolean[]): boolean[] {
  const inHtml = new Array<boolean>(lines.length).fill(false)
  const stack: string[] = []
  let inComment = false
  /** 当前是否处于一个 block 级 HTML 区域 */
  let active = false
  /** 区域内是否已经出现过空行 */
  let blankSeen = false
  /**
   * 跨行标签的残留。
   *
   * `<div` / `  class="a"` / `  data-x="1">` 这种开始标签折行的写法，单行正则永远匹配不到
   * 完整标签 —— 只看单行会认为「栈是空的」，在第一个空行就把区域关掉，于是把内容切成独立块，
   * 而整篇解析时 rehype-raw 会把它吞进 `<div>`。
   */
  let pending = ''

  for (let i = 0; i < lines.length; i++) {
    if (inFenceLine[i]) {
      // 围栏行不参与标签追踪（里面的 `<` 是代码），但**它自己可能就落在 HTML 区域内部** ——
      // 那也必须算在区域内，否则 `<details>` 里的代码块边界会被当成可切点。
      if (active) inHtml[i] = true
      continue
    }
    const line = lines[i]
    const blank = isBlank(line)

    if (inComment) {
      if (active) inHtml[i] = true
      if (line.includes('-->')) inComment = false
      continue
    }

    const startsHtml = HTML_START_RE.test(line)
    // 行首出现标签 → 开启一个 CommonMark HTML block（type 6/7）
    if (startsHtml && !active) {
      active = true
      blankSeen = false
    }
    // 区域内部 / 行首是标签 / 上一行有没写完的标签 —— 都要继续扫
    const scanning = active || pending !== ''
    if (!scanning) continue

    if (active) inHtml[i] = true
    if (blank) blankSeen = true

    // 把跨行的残留拼到行首一起扫，行内位置不影响判定
    const src = pending === '' ? line : pending + '\n' + line
    pending = ''

    let pos = 0
    for (;;) {
      const lt = src.indexOf('<', pos)
      if (lt === -1) break

      // 多行注释
      if (src.startsWith('<!--', lt)) {
        const end = src.indexOf('-->', lt + 4)
        if (end === -1) {
          inComment = true
          break
        }
        pos = end + 3
        continue
      }

      // 找标签结束的 `>`（跳过引号内的，属性值里常有 `>`）
      let gt = -1
      let quote = ''
      for (let k = lt + 1; k < src.length; k++) {
        const ch = src[k]
        if (quote !== '') {
          if (ch === quote) quote = ''
          continue
        }
        if (ch === '"' || ch === "'") {
          quote = ch
          continue
        }
        if (ch === '>') {
          gt = k
          break
        }
      }
      if (gt === -1) {
        // 标签还没写完（跨行） → 留到下一行
        pending = src.slice(lt)
        break
      }

      const raw = src.slice(lt, gt + 1)
      const m = /^<(\/?)([A-Za-z][A-Za-z0-9-]*)/.exec(raw)
      if (m) {
        const closing = m[1] === '/'
        const name = m[2].toLowerCase()
        // `/>` 自闭合；`<?` / `<!` 声明也当作不配对
        const selfClosing = /\/\s*>$/.test(raw) || raw.startsWith('<?') || raw.startsWith('<!')
        if (!VOID_TAGS.has(name) && !selfClosing) {
          if (closing) {
            const at = stack.lastIndexOf(name)
            if (at !== -1) stack.length = at // 容错：不匹配的闭合标签直接忽略
          } else {
            stack.push(name)
          }
        }
      }
      pos = gt + 1
    }

    // 区域结束的三个条件必须同时满足：
    //   1) CommonMark 的 HTML block 已在空行处结束；
    //   2) 所有标签已闭合（否则 rehype-raw 会继续吞并后续节点）；
    //   3) 没有写到一半的标签（跨行开始标签还没遇到 `>`）。
    if (blankSeen && stack.length === 0 && pending === '' && !inComment) active = false
  }

  return inHtml
}

// ---------------------------------------------------------------------------
// 等价性校验（只在可疑位置调用）
// ---------------------------------------------------------------------------

interface HNode {
  type: string
  [k: string]: unknown
}

/** 校验用的管线（与 `react-markdown` 的 `createProcessor` 逐字对齐） */
let _verifier: {
  id: string
  remark: readonly unknown[]
  rehype: readonly unknown[]
  parse: (doc: string) => unknown
  run: (tree: unknown) => HNode
} | null = null
let _verifierSeq = 0

function samePlugins(a: readonly unknown[], b: readonly unknown[]): boolean {
  if (a.length !== b.length) return false
  for (let i = 0; i < a.length; i++) if (a[i] !== b[i]) return false
  return true
}

/**
 * 取得（或创建）校验用管线。
 *
 * 顺序必须与 `react-markdown` 一致：
 *   `remarkParse → remarkPlugins → remarkRehype({allowDangerousHtml}) → rehypePlugins`
 */
function verifier(remarkPlugins: readonly unknown[], rehypePlugins: readonly unknown[]) {
  if (
    _verifier &&
    samePlugins(_verifier.remark, remarkPlugins) &&
    samePlugins(_verifier.rehype, rehypePlugins)
  ) {
    return _verifier
  }

  let proc = unified().use(remarkParse)
  if (remarkPlugins.length > 0) {
    proc = (proc as unknown as { use: (p: unknown) => typeof proc }).use(remarkPlugins)
  }
  proc = (proc as unknown as { use: (p: unknown, o?: unknown) => typeof proc }).use(
    remarkRehype,
    { allowDangerousHtml: true },
  )
  if (rehypePlugins.length > 0) {
    proc = (proc as unknown as { use: (p: unknown) => typeof proc }).use(rehypePlugins)
  }

  _verifier = {
    id: 'v' + ++_verifierSeq,
    remark: [...remarkPlugins],
    rehype: [...rehypePlugins],
    parse: (doc) => (proc.parse as unknown as (d: string) => unknown)(doc),
    run: (tree) => (proc.runSync as unknown as (t: unknown) => HNode)(tree),
  }
  return _verifier
}

/**
 * hast 结构指纹：忽略 position，只保留会影响渲染结果的字段。
 *
 * 为什么不比 mdast：`rehype-raw` 会把 raw HTML 重新解析进整棵树，跨块未闭合的标签在
 * 「整篇」与「分段」两种情况下结构不同，只有到 hast 这一层才看得见。
 */
function fingerprintHast(node: HNode): unknown {
  switch (node.type) {
    case 'root':
      return ['root', ((node.children as HNode[]) ?? []).map(fingerprintHast)]
    case 'text':
    case 'raw':
    case 'comment':
      return [node.type, node.value]
    case 'doctype':
      return ['doctype']
    case 'element': {
      const props = (node.properties as Record<string, unknown> | undefined) ?? {}
      const keys = Object.keys(props).sort()
      const pairs = keys.map((k) => [k, props[k] as unknown])
      return [
        'el',
        node.tagName,
        pairs,
        ((node.children as HNode[]) ?? []).map(fingerprintHast),
      ]
    }
    default:
      return [node.type]
  }
}

/**
 * 顶层节点结构（用于等价性比较）。
 *
 * 会丢掉「顶层纯空白文本节点」：`rehype-raw` 会把整棵树重新序列化再解析，块与块之间因此
 * 多出 `\n` 文本节点。它们**不在任何块级元素内部**，浏览器不会为它们生成盒子（不影响布局），
 * 而分段渲染天然无法与整篇一样 —— 把这类噪声算作差异会让校验永远不通过。
 *
 * ⚠️ 只在**顶层**放宽。元素内部的空白（尤其 `<pre>`）仍逐字比较。
 */
function topLevelHast(md: string, options: SplitOptions): unknown[] {
  const p = verifier(options.remarkPlugins ?? [], options.rehypePlugins ?? [])
  const tree = p.run(p.parse(md))
  const children = (tree.children as HNode[]) ?? []
  const out: unknown[] = []
  for (const n of children) {
    if (n.type === 'text' || n.type === 'raw') {
      // 顶层文本只会来自 raw HTML 块（markdown 段落总会被包进 <p>）。
      // 两侧边缘空白（典型是块尾多/少一个 \n）不产生盒子，比较时归一化掉。
      const v = String(n.value ?? '').trim()
      if (v !== '') out.push([n.type, v])
      continue
    }
    out.push(fingerprintHast(n))
  }
  return out
}

/**
 * 在切点处切分是否与「不切」等价？
 *
 * @param before 切点前面的文本（从上一个已接受切点开始 = 一个块）
 * @param after  切点后面的文本（到窗口末尾，让后续上下文参与判定）
 */
function isEquivalentSplit(before: string, after: string, options: SplitOptions): boolean {
  const whole = JSON.stringify(topLevelHast(before + after, options))
  const split = JSON.stringify([
    ...topLevelHast(before, options),
    ...topLevelHast(after, options),
  ])
  return whole === split
}

/** FNV-1a：把校验缓存 key 压到定长，避免长块文本常驻内存 */
function hashStr(s: string, seed: number): number {
  let h = seed
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i)
    h = Math.imul(h, 0x01000193)
  }
  return h >>> 0
}

/**
 * 校验结果缓存。
 *
 * 一个切点是否等价只取决于切点两侧的文本（前一块 + 后一段窗口），与更早的内容无关 →
 * 用这两段文本的哈希作 key 即可安全复用。流式追加时这段文本不变 → 命中率极高。
 *
 * ⚠️ key 必须带上校验器 id（插件集不同，语法就不同）。
 */
const splitVerdictCache = new Map<string, boolean>()

/** 文档切换 / 插件集变化时清空 */
export function resetSplitCache(): void {
  splitVerdictCache.clear()
}

// ---------------------------------------------------------------------------
// 主入口
// ---------------------------------------------------------------------------

export function splitBlocks(
  text: string,
  assumeOpenTail = true,
  options: SplitOptions = {},
): SplitResult {
  if (text === '') return { blocks: [], needsFullParse: false }

  const lines = text.split('\n')

  // ---- 行首 offset 表（只算一次）----
  const lineOffsets: number[] = new Array(lines.length)
  let acc = 0
  for (let i = 0; i < lines.length; i++) {
    lineOffsets[i] = acc
    acc += lines[i].length + 1
  }
  const offsetAt = (lineIdx: number) => (lineIdx < lines.length ? lineOffsets[lineIdx] : text.length)

  // ---- 阶段 0：病态结构探测 + 围栏状态扫描 ----
  /** 每行是否在围栏代码块内（含围栏行本身） */
  const inFenceLine: boolean[] = new Array(lines.length).fill(false)
  let fence: string | null = null
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i]
    const m = FENCE_RE.exec(line)
    if (fence) {
      inFenceLine[i] = true
      if (m && m[1][0] === fence[0] && m[1].length >= fence.length) fence = null
      continue
    }
    if (m) {
      fence = m[1]
      inFenceLine[i] = true
      continue
    }
    if (REF_DEF_RE.test(line) || FOOT_DEF_RE.test(line)) {
      return {
        blocks: [],
        needsFullParse: true,
        reason: '链接引用定义 / 脚注定义会跨块生效，必须整篇解析',
      }
    }
  }
  const hasOpenFenceAtEnd = fence !== null

  // ---- 阶段 0.5：raw HTML 区域（rehype-raw 会跨块吞并，绝不能在其中切）----
  const inHtmlLine = scanRawHtmlRegions(lines, inFenceLine)

  // ---- 阶段 1：候选切点（粗分类）----
  const candidateLines: number[] = []
  const candidateVerdicts: SplitVerdict[] = []
  for (let i = 1; i < lines.length; i++) {
    // 围栏代码块内部 / raw HTML 区域内部：绝不切
    if (inFenceLine[i - 1] && inFenceLine[i]) continue
    if (inHtmlLine[i - 1] && inHtmlLine[i]) continue
    const verdict = classifySplit(lines, i)
    if (verdict !== 'no') {
      candidateLines.push(i)
      candidateVerdicts.push(verdict)
    }
  }

  // ---- 阶段 2：对可疑切点做等价性校验 ----
  const cuts: number[] = [0]
  let lastAccepted = 0
  // verifier 只建一次：它的 id 参与校验缓存的 key
  const verifierId = verifier(options.remarkPlugins ?? [], options.rehypePlugins ?? []).id

  for (let c = 0; c < candidateLines.length; c++) {
    const cut = candidateLines[c]
    const verdict = candidateVerdicts[c]
    const cutOffset = offsetAt(cut)

    // `safe` 是可证明等价的切点，不必花 3 次管线去验证
    if (verdict === 'safe' || (verdict === 'yes' && !isSuspicious(lines, lastAccepted, cut))) {
      cuts.push(cut)
      lastAccepted = cut
      continue
    }

    // 窗口必须从「上一个已接受切点」开始，否则拿不到块边界信息；后面多看几行，让
    // 「懒续行 / 松散列表 / 未闭合 raw HTML」都参与判定。若窗口末尾还落在 raw HTML 区域里，
    // 就延长到该区域闭合之后，否则「整篇吞并 vs 分段不吞并」的差异会被窗口截断而看不出来。
    let windowEnd = Math.min(cut + 6, lines.length)
    while (windowEnd < lines.length && inHtmlLine[windowEnd - 1]) windowEnd++
    const before = text.slice(offsetAt(lastAccepted), cutOffset)
    const after = text.slice(cutOffset, offsetAt(windowEnd))

    const ck =
      verifierId +
      '\u0000' +
      before.length +
      ':' +
      hashStr(before, 0x811c9dc5) +
      '\u0000' +
      after.length +
      ':' +
      hashStr(after, 0x811c9dc5)

    let ok = splitVerdictCache.get(ck)
    if (ok === undefined) {
      ok = isEquivalentSplit(before, after, options)
      if (splitVerdictCache.size > 5000) splitVerdictCache.clear()
      splitVerdictCache.set(ck, ok)
    }

    if (ok) {
      cuts.push(cut)
      lastAccepted = cut
    }
  }

  // ---- 阶段 3：组装块 ----
  const blocks: Block[] = []
  for (let c = 0; c < cuts.length; c++) {
    const lineStart = cuts[c]
    const lineEnd = c + 1 < cuts.length ? cuts[c + 1] : lines.length
    const start = offsetAt(lineStart)
    const end = lineEnd < lines.length ? offsetAt(lineEnd) : text.length
    const chunk = text.slice(start, end)
    if (chunk.trim() === '') continue
    blocks.push({ key: `b${start}`, start, end, text: chunk, open: false })
  }

  // ---- 阶段 4：尾块标记（流式场景下最后一块可能还在生长）----
  //
  // 判据只有两条：末尾围栏没闭合，或最后一行还没换行（正文还在这一行上）。
  // 尾块必须每帧重新解析 —— 语义上唯一正确的选择（`**bo` 追加 `ld**` 必须变成加粗）。
  if (assumeOpenTail && blocks.length > 0) {
    const tailLine = lines[lines.length - 1] ?? ''
    const endsWithNewline = text.endsWith('\n')
    const lastIsOpen = hasOpenFenceAtEnd || (!endsWithNewline && !isBlank(tailLine))
    if (lastIsOpen) {
      const last = blocks[blocks.length - 1]
      blocks[blocks.length - 1] = { ...last, open: true }
    }
  }

  return { blocks, needsFullParse: false }
}

/**
 * 候选切点的分类结果。
 * - `safe`：可证明等价，直接切、**免校验**（只有有空白行分隔时才能判出来）
 * - `yes`：倾向可切，但还要过 `isSuspicious`
 * - `verify`：有歧义，交给解析器做等价性校验
 * - `no`：肯定不能切
 */
type SplitVerdict = 'safe' | 'yes' | 'verify' | 'no'

/** 往前找最近的**非空行**。空行本身不携带容器信息，跳过它才不会误判。 */
function nearestNonBlank(lines: string[], from: number): { kind: LineKind; indent: number } {
  // 回看上限：防止整篇都是空行时退化成 O(n)
  const stop = Math.max(0, from - 64)
  for (let i = from; i >= stop; i--) {
    const line = lines[i] ?? ''
    if (isBlank(line)) continue
    return { kind: kindOf(line), indent: indentOf(line) }
  }
  return { kind: 'blank', indent: 0 }
}

/**
 * 阶段 1：粗分类一个位置能否切块。
 *
 * 设计原则：拿不准就判 `verify` 而不是 `no` —— 交给解析器裁决。过度保守会让块变得巨大
 * （例如整篇成为一个块），反而失去优化意义；反过来判 `safe` 的必须**可证明**等价，
 * 一旦放过一个真需要校验的位置就会直接渲染出错（等价性校验是唯一兜底）。
 */
function classifySplit(lines: string[], index: number): SplitVerdict {
  const prev = lines[index - 1]
  const cur = lines[index]
  // 切在空白行上没有任何意义，只会切出「只有空格」的碎块（拼接时还得额外还原）
  if (isBlank(cur)) return 'no'

  const blankBefore = isBlank(prev)
  const prevKind = kindOf(prev)
  const curKind = kindOf(cur)

  // raw HTML 会跨块改写整棵树（`<details>` 开在前一块、闭在后一块），
  // 不能凭行级规则放行，一律交给解析器判。
  if (prevKind === 'html' || curKind === 'html') return 'verify'

  // ── 有空白行分隔 ──
  //
  // 空行会把上一个段落、列表项、引用块都**强制关掉**（CommonMark 的「空白行结束段落」规则）。
  // 所以「空行之后」几乎天然是块边界，唯一还能把后面内容吸进上一个容器的情况是：
  //   1) 后面是缩进内容（→ 列表项 / 引用的续行）
  //   2) 后面是同类容器（→ 松散列表 `- a` 空行 `- b`、多段引用）
  // 这两类才需要交给解析器，其余可以免校验。
  if (blankBefore) {
    if (curKind === 'indented') return 'verify'

    const near = nearestNonBlank(lines, index - 1)
    const curIndent = indentOf(cur)

    // 缩进的续行会回到上一个容器（`- a` 空行 `  b` 里 b 仍是列表项的段落）
    if (curIndent > 0 && (near.kind === 'list' || near.kind === 'indented' || near.indent > 0)) {
      return 'verify'
    }

    // 空行后重新开始列表：可能是**同一个松散列表**（`- a` 空行 `- b` 整篇里是一个 <ul>）
    if (curKind === 'list') {
      return near.kind === 'list' || near.indent > 0 ? 'verify' : 'safe'
    }

    // 空行后重新开始引用：多段引用的经典情形
    if (curKind === 'quote') {
      return near.kind === 'quote' ? 'verify' : 'safe'
    }

    // 其余（标题 / 围栏 / 分隔线 / 普通文本 / 表格行）：空行已经结束了上一个段落，
    // 又不在容器里，可以免校验直接切。
    return 'safe'
  }

  // ── 无空白行（紧邻）──
  // 上一行是普通文本 / 缩进内容 → 任意下一行都可能是它的续行（懒续行）
  if (prevKind === 'text' || prevKind === 'indented') return 'no'

  // 上一行是标题 / 围栏 / 分隔线（自包含）→ 后面任意行都可另起一块
  if (prevKind === 'heading' || prevKind === 'fence' || prevKind === 'hr') {
    if (curKind === 'indented') return 'no'
    return 'yes'
  }

  // 上一行是列表项 / 引用 → 后面紧跟的内容可能仍是它的一部分
  if (prevKind === 'list' || prevKind === 'quote') {
    if (curKind === 'heading' || curKind === 'fence' || curKind === 'hr') return 'yes'
    return 'no'
  }

  return 'no'
}

/** 这个切点是否涉及容易出错的容器结构 */
function isSuspicious(lines: string[], fromLine: number, cutLine: number): boolean {
  // 列表 / 引用 / 缩进内容 / 围栏代码块 / raw HTML 都可能产生懒续行、松散列表、
  // 缩进容器、跨块标签等等价性问题，必须校验。
  const lo = Math.max(fromLine, cutLine - 3)
  for (let i = lo; i <= cutLine; i++) {
    const k = kindOf(lines[i] ?? '')
    if (k === 'list' || k === 'quote' || k === 'indented' || k === 'fence' || k === 'html') {
      return true
    }
  }
  return false
}
