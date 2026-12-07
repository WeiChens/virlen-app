/**
 * 累积流窗口 —— 给「只增不减」的输出串一个尾部保留的上界。
 *
 * 为什么需要：终端输出在前端是一条不断变长的字符串（服务终端 / 用户终端 / 命令实时输出）。
 * **后端的上限只管它自己那份缓冲**（服务环形窗口 20 万字符、命令结果 1 MB）：客户端只要跟得上
 * 读取节奏，`from` 就永远落在窗口内、永远收不到 `reset`，于是前端这条串随运行时长无限增长
 * —— 这是 webview 内存的大头（§11.117）。加上这道界之后，单条流的内存是常数。
 *
 * 两条口径（改之前先读完）：
 * 1. **滞回**：只有超过 `high` 才裁，一次裁到 `low`。每帧都裁等于每帧一次全量复制
 *    （`slice` 会先把 ConsString flatten），高水位/低水位必须留出距离；
 * 2. **行边界 + SGR 复位**：被丢掉的头部可能停在半行 / 半条转义序列 / 某个颜色里，
 *    所以从最近的换行之后开始，并在开头补 `\x1b[0m` —— 否则第一行会错位、颜色会串到后面。
 *
 * 返回值与被裁时机的约定：裁剪时返回**新字符串**（`XtermTerminal` 的「前缀对不上」分支会
 * 因此整段重放窗口内容，正好抵消被裁掉的头）；不裁时返回**同一个对象**（零拷贝）。
 */

/** 一个窗口的两条水位（单位：JS 字符串长度，即 UTF-16 码元） */
export interface StreamWindow {
  /** 超过它就裁 */
  high: number
  /** 一次裁到多长（尾部保留） */
  low: number
}

/** 裁点之后找换行的最大扫描距离：长行（base64 / 压缩日志）时别白扫整个窗口 */
const MAX_LINE_SCAN = 8192

/** SGR 复位：让重放的窗口从一个干净的颜色状态开始 */
const SGR_RESET = '\x1b[0m'

/**
 * 终端面板（服务 / 用户终端）。20 万字符 ≈ xterm 的 2000 行回滚（2000 × 100 列）已经装不满，
 * 与 Rust 侧环形窗口同量级 —— 两边谁先丢都不影响「屏幕上看得见的那些」。
 */
export const TERMINAL_STREAM_WINDOW: StreamWindow = { high: 400_000, low: 200_000 }

/**
 * 命令实时输出（`execute_command` / `execute_script`）。后端结果上限是 1 MB，
 * 这里留同样的量级再放宽一半作滞回区。
 */
export const COMMAND_STREAM_WINDOW: StreamWindow = { high: 1_600_000, low: 1_000_000 }

/**
 * 超过 `high` 时返回尾部窗口；否则原样返回同一个字符串对象。
 *
 * ⚠️ 裁剪会改变正文（丢掉最前面的一段），调用方必须把它当成新的一帧流
 * （终端据此重放；命令卡片据此显示「更早的输出已被裁剪」提示）。
 */
export function clipStream(text: string, win: StreamWindow): string {
  if (text.length <= win.high) return text
  const from = Math.max(0, text.length - win.low)
  // 从窗口起点往后找最近的换行；找不到（或太远）就按字符位切
  const nl = text.indexOf('\n', from)
  let start = nl >= 0 && nl - from <= MAX_LINE_SCAN ? nl + 1 : from
  // 别把代理对切成两半（孤立半区会显示成 �）
  if (start > 0 && start < text.length) {
    const code = text.charCodeAt(start)
    if (code >= 0xdc00 && code <= 0xdfff) start += 1
  }
  return SGR_RESET + text.slice(start)
}
