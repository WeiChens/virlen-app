// 正文里的**单个换行**要真的换行 —— 桌面端 `.md-p { white-space: pre-wrap }` 把 Markdown 的
// 软换行原样画成换行，本端框架按 CommonMark 把它并成一个空格（`src/dev/ui-probe.test.tsx`
// 的「软换行」用例钉住了这条，也钉住了「行尾两个空格真的换行」）。
//
// 为什么在 `domain/` 预处理：`TextView` 的 `MarkdownOptions` 没有 soft-break 开关
// （只有 math / html / alerts / links / images / frontmatter / mdx / streaming），
// 硬换行是唯一能表达换行的通道。
//
// 只给**纯段落续行**加：相邻两行都不带缩进、也不是块的开头（标题 / 列表 / 表格 / 引用 /
// 围栏代码 / 分隔线）。这些地方的换行另有语义，动了就是改坏原文（模型给的多行代码最常见）。
//
// 还剩两处不覆盖，本端仍会并入一行（桌面端会换行）：引用块内的段落、松散列表项里的段落 ——
// 它们的行都带缩进或 `>` 前缀，与「围栏里的代码」长得一样，靠行首判断分不开。

/** 围栏开 / 闭（` ``` ` 与 `~~~`，允许 0–3 空格缩进，CommonMark 的口径）。 */
const FENCE_OPEN = /^ {0,3}(`{3,}|~{3,})/
const FENCE_CLOSE = /^ {0,3}(`{3,}|~{3,})[ \t]*$/

/** 块的开头：标题 / 引用 / 列表 / 表格 / HTML / 链接定义。 */
const BLOCK_START = /^ {0,3}(?:#{1,6}(?:[ \t]|$)|>|[-*+][ \t]|\d{1,9}[.)][ \t]|\||<|\[[^\]]*\]:)/

/** 分隔线（`---` / `***` / `___`）与 setext 下划线（`===`）：整行只有这些字符，
 *  一个 `-` 也算（它是空列表项或 setext 下划线，两种读法都不是段落）。 */
const RULE = /^ {0,3}[-=*_+][-=*_+ \t]*$/

/** 行尾已经是硬换行（两个空格 / 反斜杠）：不重复加，函数因此是幂等的。 */
const ALREADY_BROKEN = /(?: {2,}|\\)$/

/** 一行算不算「纯段落续行」：不带缩进、不是块的开头、不是空行。 */
function isPlainLine(line: string): boolean {
  if (line.trim() === '') return false
  // 带缩进的是别人的续行（列表项的后续行、缩进代码、围栏内的代码），一律不碰
  if (line.startsWith(' ') || line.startsWith('\t')) return false
  return !RULE.test(line) && !BLOCK_START.test(line)
}

/**
 * 把「纯段落里的单个换行」变成硬换行（行尾补两个空格）。
 *
 * ⚠️ 只给 `TextView` 的 `markdown` 用；**不要**套在 `fenced()` 的产物上（整块是代码，没有段落）。
 */
export function keepSoftBreaks(source: string): string {
  if (!source.includes('\n')) return source

  const lines = source.split('\n')
  // `\r` 留在行尾本身（`\r\n` 换行要原样还回去），判块只看去掉 `\r` 的那一截
  const text = (line: string): string => (line.endsWith('\r') ? line.slice(0, -1) : line)

  const plain: boolean[] = []
  let fence: { marker: string; size: number } | null = null
  for (const line of lines) {
    const body = text(line)
    if (fence) {
      const close = FENCE_CLOSE.exec(body)
      if (close && close[1][0] === fence.marker && close[1].length >= fence.size) fence = null
      plain.push(false)
      continue
    }
    const open = FENCE_OPEN.exec(body)
    if (open) {
      fence = { marker: open[1][0], size: open[1].length }
      plain.push(false)
      continue
    }
    plain.push(isPlainLine(body))
  }

  const out = lines.map((line, i) => {
    if (!plain[i] || !plain[i + 1]) return line
    const cr = line.endsWith('\r') ? '\r' : ''
    const body = cr ? line.slice(0, -1) : line
    return ALREADY_BROKEN.test(body) ? line : `${body}  ${cr}`
  })
  return out.join('\n')
}
