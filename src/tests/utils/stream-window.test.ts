/**
 * `utils/stream-window` —— 累积流窗口的边界口径。
 *
 * 重点是三件事：不超水位时**零拷贝**（返回同一对象）、超水位时按**行边界**裁且补 SGR 复位、
 * 反复裁剪后长度**收敛在上界内**（否则「裁了还在长」等于没裁）。
 */
import { describe, expect, it } from 'vitest'
import { clipStream, type StreamWindow } from '@/utils/stream-window'

const WIN: StreamWindow = { high: 1000, low: 500 }

/** 造一段「N 行、每行 lineLen 字符」的可读流 */
function lines(n: number, lineLen = 20, mark = 'x'): string {
  return Array.from({ length: n }, (_, i) => `${mark}${i}`.padEnd(lineLen, '.')).join('\n') + '\n'
}

describe('clipStream', () => {
  it('不超水位时原样返回同一个对象（零拷贝）', () => {
    const s = lines(5)
    expect(clipStream(s, WIN)).toBe(s)
  })

  it('超过高水位时裁到低水位附近，并按行边界对齐', () => {
    const s = lines(200) // 200 × 21 = 4200 字符
    const out = clipStream(s, WIN)
    expect(out.length).toBeLessThanOrEqual(WIN.low + 40)
    // 以 SGR 复位开头，且第一段必须是完整的一行（不是半行）
    expect(out.startsWith('\x1b[0m')).toBe(true)
    const first = out.slice('\x1b[0m'.length).split('\n')[0]
    expect(first.startsWith('x')).toBe(true)
    expect(first.endsWith('.')).toBe(true)
    // 尾部内容不丢
    expect(out.endsWith(s.slice(-10))).toBe(true)
  })

  it('没有换行可依时按字符位切（长行不会无限扫）', () => {
    const s = 'a'.repeat(5000)
    const out = clipStream(s, WIN)
    expect(out.startsWith('\x1b[0m')).toBe(true)
    expect(out.length).toBe(WIN.low + '\x1b[0m'.length)
  })

  it('不把代理对切成两半', () => {
    // from = len - low = 101 - 50 = 51，正好落在 emoji 的低代理上 → 往后推一位，从 b 开始
    const straddle = 'a'.repeat(50) + '😀' + 'b'.repeat(49)
    const out = clipStream(straddle, { high: 100, low: 50 })
    const body = out.slice('\x1b[0m'.length)
    // 孤立代理会让 encodeURIComponent 抛 URIError
    expect(() => encodeURIComponent(body)).not.toThrow()
    expect(body.startsWith('b')).toBe(true)

    // 整个代理对都在窗口内时不许被拆开
    const kept = 'a'.repeat(60) + '😀' + 'b'.repeat(39)
    const out2 = clipStream(kept, { high: 100, low: 50 })
    expect(out2).toContain('😀')
  })

  it('反复裁剪后长度收敛在高水位内（滞回生效）', () => {
    let stream = ''
    for (let i = 0; i < 500; i++) {
      stream = clipStream(stream + lines(10), WIN)
      expect(stream.length).toBeLessThanOrEqual(WIN.high)
    }
  })
})
