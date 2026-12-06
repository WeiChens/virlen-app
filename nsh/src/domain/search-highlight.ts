// 检索命中的片段高亮（P1-4）：把引擎给的片段切成「普通 / 命中」交替的段，交给 `Text` 的嵌套 span 上色。
//
// 只做**定位**，不改文本：片段是 core 按「首个命中位置」截好的（`MessageSearchItem.text`），
// 这里再截一次，用户看到的上下文就跟库里对不上（见 08 §8.15 的口径）。
//
// 按**码点逐个折叠**比较（`char.toLowerCase()`），不折叠整串再 `indexOf`：整串折叠会改变长度
// （`'İ'.toLowerCase()` 是 2 个码点），拿折叠串的下标去切原文会歪位甚至丢字。

/** 一段文本：`hit` 为真的那几段高亮显示。 */
export interface HighlightSegment {
  text: string
  hit: boolean
}

/**
 * 切段：大小写不敏感，命中之间不重叠（`aaaa` 搜 `aa` → 一段命中 + 两段普通）。
 *
 * 关键词为空（含纯空白）或正文为空时不做任何切分 —— 空关键词不是「命中全部」。
 */
export function highlightSegments(text: string, query: string): HighlightSegment[] {
  if (!text) return []
  const needle = [...query.trim()]
  if (needle.length === 0) return [{ text, hit: false }]

  const chars = [...text]
  const segments: HighlightSegment[] = []
  let from = 0
  let index = 0
  while (index + needle.length <= chars.length) {
    if (!matchesAt(chars, index, needle)) {
      index += 1
      continue
    }
    if (index > from) segments.push({ text: chars.slice(from, index).join(''), hit: false })
    segments.push({ text: chars.slice(index, index + needle.length).join(''), hit: true })
    index += needle.length
    from = index
  }
  // 尾部剩下的普通段（`from === chars.length` 说明正文正好以命中结束）
  if (from < chars.length) segments.push({ text: chars.slice(from).join(''), hit: false })
  return segments
}

/** 从 `at` 起是否命中：逐码点比小写，长度天然对齐。 */
function matchesAt(chars: readonly string[], at: number, needle: readonly string[]): boolean {
  for (let i = 0; i < needle.length; i += 1) {
    if (chars[at + i].toLowerCase() !== needle[i].toLowerCase()) return false
  }
  return true
}
