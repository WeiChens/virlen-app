// 工具输出的 ANSI 转义处理（B9）：把 `\x1b[31m` 这类切成带色的段，其余序列剥掉。
//
// 为什么要它：命令输出（cargo / git / npm）带 SGR 颜色，原样塞进代码块就是「一串看不见的
// 控制字符 + `[31m` 这样的字面量」。桌面端用 xterm 渲染整屏，本端不做终端 —— 只做
// 19 篇 B1 说的「简化版」：**剥序列 + 按颜色分段**，没有光标、没有交互、不支持背景色。
//
// ⚠️ 这里只产出**语义颜色名**（`AnsiColor`），到 token 的映射在 `ui/ansi-text.tsx`：
// 本文件不许出现十六进制（十六进制只允许出现在 theme.json）。

/** 16 色语义名（前 8 个是基础色，`bright-` 是高亮档）。 */
export type AnsiColor =
  | 'black'
  | 'red'
  | 'green'
  | 'yellow'
  | 'blue'
  | 'magenta'
  | 'cyan'
  | 'white'
  | 'bright-black'
  | 'bright-red'
  | 'bright-green'
  | 'bright-yellow'
  | 'bright-blue'
  | 'bright-magenta'
  | 'bright-cyan'
  | 'bright-white'

/** 一段同样式的文本。`color` 为 null = 用代码块的默认字色。 */
export interface AnsiSpan {
  readonly text: string
  readonly color: AnsiColor | null
  readonly bold: boolean
  readonly dim: boolean
  readonly underline: boolean
}

interface Style {
  color: AnsiColor | null
  bold: boolean
  dim: boolean
  underline: boolean
}

const PLAIN: Style = { color: null, bold: false, dim: false, underline: false }

const BASE_COLORS: readonly AnsiColor[] = [
  'black',
  'red',
  'green',
  'yellow',
  'blue',
  'magenta',
  'cyan',
  'white',
]

const BRIGHT_COLORS: readonly AnsiColor[] = [
  'bright-black',
  'bright-red',
  'bright-green',
  'bright-yellow',
  'bright-blue',
  'bright-magenta',
  'bright-cyan',
  'bright-white',
]

/** 有没有转义（调用点据此决定走 ANSI 渲染还是原样交给 `TextView`）。 */
export function hasAnsi(text: string): boolean {
  return text.includes('\x1b')
}

/** 只剥不留色（日志、搜索、比较用）。 */
export function stripAnsi(text: string): string {
  return ansiSpans(text)
    .map((span) => span.text)
    .join('')
}

/**
 * 切成同一样式的段。
 *
 * 三件事一起做（顺序就是文本扫描顺序）：
 * 1. SGR（`\x1b[...m`）改当前样式；其它 CSI（光标 / 清屏）、OSC（超链接 / 标题）整段丢掉；
 * 2. 其余 C0 控制字符丢掉（`\t` 留，它是对齐用的）；
 * 3. `\r` 按终端语义处理：**回到行首重画** —— 丢掉本行已经攒下的内容（`cargo` 的进度条、
 *    npm 的百分比都是这么刷的），`\r\n` 只是换行、不丢内容。
 */
export function ansiSpans(text: string): readonly AnsiSpan[] {
  const spans: AnsiSpan[] = []
  let style: Style = PLAIN

  const push = (chunk: string): void => {
    if (!chunk) return
    const last = spans[spans.length - 1]
    if (last && sameStyle(last, style)) {
      spans[spans.length - 1] = { ...last, text: last.text + chunk }
      return
    }
    spans.push({ text: chunk, ...style })
  }

  /** 丢掉当前行已画的内容（保留换行本身）。 */
  const rewindLine = (): void => {
    while (spans.length > 0) {
      const last = spans[spans.length - 1]
      const start = last.text.lastIndexOf('\n')
      if (start >= 0) {
        spans[spans.length - 1] = { ...last, text: last.text.slice(0, start + 1) }
        return
      }
      spans.pop()
    }
  }

  let i = 0
  while (i < text.length) {
    const ch = text[i]
    if (ch === '\x1b') {
      const escape = readEscape(text, i)
      if (!escape) {
        // 半截序列（被截断的输出）：后面的都当转义体，停在这里比吐垃圾字符好
        break
      }
      if (escape.sgr) style = applySgr(style, escape.params)
      i = escape.end
      continue
    }
    if (ch === '\r') {
      if (text[i + 1] === '\n') {
        push('\n')
        i += 2
        continue
      }
      rewindLine()
      i += 1
      continue
    }
    if (ch === '\n' || ch === '\t') {
      push(ch)
      i += 1
      continue
    }
    if (ch < ' ' || ch === '\x7f') {
      i += 1
      continue
    }
    push(ch)
    i += 1
  }
  return spans
}

function sameStyle(span: AnsiSpan, style: Style): boolean {
  return (
    span.color === style.color &&
    span.bold === style.bold &&
    span.dim === style.dim &&
    span.underline === style.underline
  )
}

/**
 * 读一个转义序列：`\x1b[` 起头的 CSI、`\x1b]` 起头的 OSC、其余双字符转义。
 * 返回 `end`（序列后第一个字符的下标）与，仅当是 SGR 时给的 `params`。
 */
function readEscape(
  text: string,
  start: number,
): { end: number; sgr: boolean; params: readonly number[] } | null {
  const next = text[start + 1]
  if (next === '[') {
    // CSI：参数字节 0x30–0x3F，中间字节 0x20–0x2F，终止字节 0x40–0x7E
    let i = start + 2
    while (i < text.length && text[i] >= '0' && text[i] <= '?') i += 1
    const paramEnd = i
    while (i < text.length && text[i] >= ' ' && text[i] <= '/') i += 1
    const final = text[i]
    if (final === undefined || final < '@' || final > '~') return null
    const sgr = final === 'm'
    return {
      end: i + 1,
      sgr,
      params: sgr ? parseParams(text.slice(start + 2, paramEnd)) : [],
    }
  }
  if (next === ']') {
    // OSC：到 BEL 或 ST（`\x1b\`）为止；超链接 / 窗口标题都归这类
    let i = start + 2
    while (i < text.length) {
      if (text[i] === '\x07') return { end: i + 1, sgr: false, params: [] }
      if (text[i] === '\x1b' && text[i + 1] === '\\') return { end: i + 2, sgr: false, params: [] }
      i += 1
    }
    return null
  }
  if (next === undefined) return null
  return { end: start + 2, sgr: false, params: [] }
}

/** `1;31` → `[1, 31]`；空段当 0（`\x1b[m` 就是 reset）。 */
function parseParams(raw: string): readonly number[] {
  if (raw === '') return [0]
  return raw.split(';').map((piece) => {
    const value = Number.parseInt(piece, 10)
    return Number.isFinite(value) ? value : 0
  })
}

function applySgr(style: Style, params: readonly number[]): Style {
  let next: Style = { ...style }
  for (let i = 0; i < params.length; i += 1) {
    const code = params[i]
    if (code === 0) next = { ...PLAIN }
    else if (code === 1) next.bold = true
    else if (code === 2) next.dim = true
    else if (code === 4) next.underline = true
    else if (code === 22) {
      next.bold = false
      next.dim = false
    } else if (code === 24) next.underline = false
    else if (code === 39) next.color = null
    else if (code >= 30 && code <= 37) next.color = BASE_COLORS[code - 30]
    else if (code >= 90 && code <= 97) next.color = BRIGHT_COLORS[code - 90]
    else if (code === 38) {
      // 扩展色：38;5;n（256 色）或 38;2;r;g;b（真彩）
      const mode = params[i + 1]
      if (mode === 5) {
        const index = params[i + 2]
        if (index !== undefined) next.color = colorOf256(index)
        i += 2
      } else if (mode === 2) {
        const [r, g, b] = [params[i + 2], params[i + 3], params[i + 4]]
        if (r !== undefined && g !== undefined && b !== undefined) next.color = colorOfRgb(r, g, b)
        i += 4
      }
    }
    // 背景色（40–47 / 100–107 / 48 / 49）、斜体 / 闪烁 / 反显一律忽略：
    // 本端在代码块里画字，没有「终端格」
  }
  return next
}

/** 256 色 → 16 色语义名。0–15 一一对应，其余按最近的颜色家族近似。 */
function colorOf256(index: number): AnsiColor {
  if (index >= 0 && index < 8) return BASE_COLORS[index]
  if (index >= 8 && index < 16) return BRIGHT_COLORS[index - 8]
  if (index >= 16 && index < 232) {
    const cube = index - 16
    const steps = [0, 95, 135, 175, 215, 255]
    return colorOfRgb(
      steps[Math.floor(cube / 36)],
      steps[Math.floor(cube / 6) % 6],
      steps[cube % 6],
    )
  }
  // 232–255 是 24 级灰阶
  const gray = 8 + (index - 232) * 10
  return colorOfRgb(gray, gray, gray)
}

/**
 * 真彩 / 立方色 → 16 色语义名。
 *
 * 学 xterm 逐通道算是另一件事（要 16 个 RGB 常量，而那属于 theme.json）：这里只按
 * 「哪个通道压得住」归到最接近的家族 —— 命令输出里的颜色本来就是给人看的，不是精确色差。
 */
function colorOfRgb(r: number, g: number, b: number): AnsiColor {
  const max = Math.max(r, g, b)
  const min = Math.min(r, g, b)
  const bright = max > 200
  const pick = (name: AnsiColor): AnsiColor => (bright ? BRIGHT_COLORS[BASE_COLORS.indexOf(name)] : name)
  if (max - min < 40) {
    // 灰阶：暗归 black、中归 white、亮归 bright-white
    if (max < 70) return 'black'
    return max < 190 ? 'white' : 'bright-white'
  }
  const high = (value: number): boolean => value >= max * 0.75
  const low = (value: number): boolean => value <= max * 0.5
  if (high(r) && high(g) && low(b)) return pick('yellow')
  if (high(r) && high(b) && low(g)) return pick('magenta')
  if (high(g) && high(b) && low(r)) return pick('cyan')
  if (high(r) && high(g) && high(b)) return pick('white')
  if (max === r) return pick('red')
  if (max === g) return pick('green')
  return pick('blue')
}
