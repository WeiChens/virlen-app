/**
 * 流式 Markdown 的「前缀冻结」切分。
 *
 * 背景（DevTools trace）：流式回复期间每帧都要 reconcile 整篇文档的元素树（长回复数千节点）→ 主线程
 * 98% 占满，其中 68% 在 React render。对策：切成 [已定稿前缀] + [正在增长的尾部]，前缀用 memo 渲染，内容
 * 不变时 React 整棵跳过 reconcile，每帧只重建尾部那一小块。
 *
 * 安全策略（宁可少拆，不可拆错）：只在**空行**处切分且围栏代码块已闭合；边界两侧都不能是列表 / 引用 /
 * 表格（这类块内部换行不代表块边界）；尾部首行不能是缩进代码块；前缀需达 `MIN_STABLE_PREFIX`（短文档拆分
 * 收益为负）。取**最靠后**的合法候选点让尾部尽可能小，前缀不含作为分隔的那个空行。无法安全拆分时返回
 * `['', content]`，退化为整篇一次性渲染。
 *
 * 拆分只在 streaming=true 期间发生；消息结束时整篇渲染，因此**最终结果与不拆分完全一致**。
 *
 * ⚡ 增量扫描（`createPrefixSplitter`）：上面那套策略每帧都要跑一次，早先的实现每帧 `content.split('\n')`
 * 再从行数组 `slice().join()` 拼出两段 —— 30KB 回复 ≈ 1500 行，每帧造数千个字符串对象 × 60fps，
 * 是渲染侧唯一的 O(全文)/帧 成本。现在改为：
 *  1. 只扫**新增的完整行**（偏移游标 `scanned`）；
 *  2. 分界点一旦成立就不会失效（内容只追加），所以保留最后一个，不再每帧重挑；
 *  3. 前缀 / 尾部用 `slice` 取（V8 的 sliced string 是 O(1) 视图），不再 join。
 * 每帧成本从「与全文成正比」降到「与新增字节成正比」。
 *
 * 会**失效**的候选点只有一个：尾部那行还没写完时定下的（`tailFirst.complete === false`）—— 它下一帧可能
 * 长成 `- item` 或缩进代码块而不再合法。所以分界点分两级：
 *  - `validCut`：尾行当时已完整 → 永久成立；
 *  - `tentativeCut`：尾行未写完 → 暂定，游标不前移，下一帧用更长的行重判；判不通过就撤销并**回退到
 *    `validCut`**（等价于一次性实现里「取最靠后的合法候选」）。
 * 少了这个回退就会把分界点整个丢掉，表现为尾部本该正常冻结却整篇重渲染。
 *
 * 内容被整体替换（换消息 / 缩短）时 `startsWith` 校验不通过 → 重置后整体重扫，语义与一次性调用一致。
 */

/** 前缀小于该长度时不拆分 */
export const MIN_STABLE_PREFIX = 320

/** 列表项 / 引用 / 表格行：这些是「容器块」，其内部换行不等于块边界 */
const LIST_OR_CONTAINER = /^\s*(?:[-*+]|\d+[.)])\s|^\s*>|^\s*\|/

/** 缩进代码块（≥4 空格 / Tab） */
const INDENTED_CODE = /^(?: {4,}|\t)/

/** 围栏代码块起始/结束标记（``` 或 ~~~，最多缩进 3 空格） */
const FENCE = /^\s{0,3}(`{3,}|~{3,})/

/** 换行符 charCode（`stablePrefixEnd` 逐字符回退用） */
const LF = 10

/** 未写完的尾行只取前这么多字符做行首模式判定（模式都锚在行首，够用即止） */
const PARTIAL_HEAD = 64

/**
 * 从 `from` 起找第一个非空行。
 *
 * `complete: false` 表示那行还没收到换行符（后面还会变长）→ 调用方要把据此定下的分界点当**暂定**处理。
 */
function firstNonEmptyFrom(
  content: string,
  from: number,
): { text: string; complete: boolean } | null {
  let pos = from
  for (;;) {
    if (pos >= content.length) return null
    const nl = content.indexOf('\n', pos)
    if (nl === -1) {
      // 尾行未写完：只取行首一小段判模式（避免每帧复制不断变长的整行）
      const head = content.slice(pos, Math.min(content.length, pos + PARTIAL_HEAD))
      return head.trim() === '' ? null : { text: head, complete: false }
    }
    const line = content.slice(pos, nl)
    if (line.trim() !== '') return { text: line, complete: true }
    pos = nl + 1
  }
}

/** 前缀在 `cut` 处的长度：往回吃掉分隔用的空行（与原实现的 `replace(/\n+$/, '')` 等价） */
function stablePrefixEnd(content: string, cut: number): number {
  let end = cut
  while (end > 0 && content.charCodeAt(end - 1) === LF) end--
  return end
}

/** 增量切分器（每个流式气泡持有一个，见 `markdown-renderer.tsx`） */
export interface PrefixSplitter {
  split(content: string): [prefix: string, tail: string]
}

export function createPrefixSplitter(): PrefixSplitter {
  /** 已扫过的偏移（行首对齐，且该行已完整收尾） */
  let scanned = 0
  /** 当前所处围栏标记（null = 不在围栏内） */
  let fence: string | null = null
  /** 上一个非空行（判断容器块） */
  let prevNonEmpty = ''
  /** 已确认的合法分界：分隔空行的起始偏移（-1 = 还没有） */
  let validCut = -1
  /** 已确认分界之后 tail 的首字符偏移 */
  let validTail = -1
  /** 暂定分界（尾行未写完）—— 总是位于 `validCut` 之后 */
  let tentativeCut = -1
  let tentativeTail = -1
  /** 上一帧的内容 —— 只用于「同一内容重复调用」快速返回 */
  let lastContent = ''
  let lastResult: [string, string] = ['', '']

  function reset(): void {
    scanned = 0
    fence = null
    prevNonEmpty = ''
    validCut = -1
    validTail = -1
    tentativeCut = -1
    tentativeTail = -1
  }

  /** 从 `scanned` 续扫新增的完整行 */
  function scan(content: string): void {
    let lineStart = scanned
    for (;;) {
      const nl = content.indexOf('\n', lineStart)
      // 尾行没写完：不推进游标，下一帧从同一行继续
      if (nl === -1) break
      const line = content.slice(lineStart, nl)
      const after = nl + 1

      const fenceMatch = FENCE.exec(line)
      if (fenceMatch) {
        const marker = fenceMatch[1]
        if (!fence) {
          fence = marker
        } else if (marker[0] === fence[0] && marker.length >= fence.length) {
          fence = null
        }
        prevNonEmpty = line
        lineStart = after
        continue
      }
      // 未闭合的围栏内部一律不切分
      if (fence) {
        lineStart = after
        continue
      }

      if (line.trim() !== '') {
        prevNonEmpty = line
        lineStart = after
        continue
      }

      // ---- 空行 → 候选分界点 = 下一非空行 ----
      const tailFirst = firstNonEmptyFrom(content, after)
      // 后面只剩空行：不会再有更晚的候选
      if (tailFirst === null) break

      const ok =
        !LIST_OR_CONTAINER.test(prevNonEmpty) &&
        !LIST_OR_CONTAINER.test(tailFirst.text) &&
        !INDENTED_CODE.test(tailFirst.text) &&
        stablePrefixEnd(content, lineStart) >= MIN_STABLE_PREFIX

      if (ok) {
        if (tailFirst.complete) {
          // 尾行已完整：这个分界永久成立，且比任何暂定分界都靠后
          validCut = lineStart
          validTail = after
          tentativeCut = -1
          tentativeTail = -1
        } else {
          tentativeCut = lineStart
          tentativeTail = after
        }
      } else if (tentativeCut === lineStart) {
        // 上一帧在这里暂定过，尾行长完才发现不合法 → 撤销，回退到已确认的那个分界
        tentativeCut = -1
        tentativeTail = -1
      }

      // 尾行还没写完：分界点只是暂定，游标不前移，下一帧用更长的行重判
      if (!tailFirst.complete) break
      lineStart = after
    }
    scanned = lineStart
  }

  function build(content: string): [string, string] {
    // 暂定分界总在已确认分界之后：优先用它（尾部最小），失效时自然回退到 valid
    const later = tentativeCut > validCut
    const cut = later ? tentativeCut : validCut
    const tailStart = later ? tentativeTail : validTail
    if (cut <= 0) return ['', content]
    const prefix = content.slice(0, stablePrefixEnd(content, cut))
    const tail = content.slice(tailStart)
    if (!prefix || tail.trim() === '') return ['', content]
    return [prefix, tail]
  }

  return {
    split(content: string): [string, string] {
      // 同一内容重复调用（StrictMode 双渲染 / 上层重复读取）：直接回上次结果
      if (content === lastContent) return lastResult
      // 内容不是「在上一份基础上追加」（换消息 / 被改写 / 缩短）→ 状态失效，整体重扫。
      // 只做一次 memcmp，不分配：比重新 split/join 便宜两个数量级。
      if (!content.startsWith(lastContent)) reset()
      scan(content)
      lastContent = content
      lastResult = build(content)
      return lastResult
    },
  }
}

/**
 * 一次性切分（无状态调用方 / 单测用）。
 *
 * 流式渲染请用 `createPrefixSplitter` 持有实例 —— 本函数每次都从零扫描。
 */
export function splitStablePrefix(content: string): [string, string] {
  return createPrefixSplitter().split(content)
}
