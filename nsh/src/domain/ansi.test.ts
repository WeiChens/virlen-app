// ANSI 解析的纯逻辑（没有 IO、没有渲染）：工具输出带不带色全靠它。
//
// 钉住的是「用户看得见的三件事」：转义不露头、颜色归到对的语义名、`\r` 重画不吃掉正文
// （cargo / npm 的进度条就靠最后这条，否则输出里会留下十几份半截进度行）。

import { expect, test } from 'nsh/test'
import { ansiSpans, hasAnsi, stripAnsi } from './ansi'

test('没有转义：一整段、默认色（调用点据此继续走 TextView）', () => {
  expect(hasAnsi('plain text')).toBe(false)
  expect(ansiSpans('plain text')).toEqual([
    { text: 'plain text', color: null, bold: false, dim: false, underline: false },
  ])
})

test('SGR 前色 + reset：切成两段，第二段回默认色', () => {
  const spans = ansiSpans('\x1b[31merror\x1b[0m: boom')
  expect(spans.map((span) => span.text)).toEqual(['error', ': boom'])
  expect(spans[0].color).toBe('red')
  expect(spans[1].color).toBe(null)
  expect(stripAnsi('\x1b[31merror\x1b[0m: boom')).toBe('error: boom')
})

test('粗体 / 变暗 / 下划线各自独立，22 / 24 能把它们关掉', () => {
  const spans = ansiSpans('\x1b[1mA\x1b[2mB\x1b[4mC\x1b[22mD\x1b[24mE')
  expect(spans.map((span) => span.text)).toEqual(['A', 'B', 'C', 'D', 'E'])
  expect(spans[0].bold).toBe(true)
  expect(spans[1].bold).toBe(true)
  expect(spans[1].dim).toBe(true)
  expect(spans[2].underline).toBe(true)
  // 22 同时清掉粗体与变暗（终端语义就是这一对一起关）
  expect(spans[3].bold).toBe(false)
  expect(spans[3].dim).toBe(false)
  expect(spans[3].underline).toBe(true)
  expect(spans[4].underline).toBe(false)
})

test('高亮档 90–97：亮红与普通红是两个语义名', () => {
  expect(ansiSpans('\x1b[31ma\x1b[91mb')[1].color).toBe('bright-red')
  expect(ansiSpans('\x1b[37ma\x1b[97mb')[1].color).toBe('bright-white')
})

test('非 SGR 的 CSI 与 OSC 整段剥掉（清屏 / 光标 / 超链接 / 窗口标题）', () => {
  expect(stripAnsi('\x1b[2J\x1b[1;1H重置完成')).toBe('重置完成')
  expect(stripAnsi('\x1b]8;;https://example.com\x07链接\x1b]8;;\x07')).toBe('链接')
  expect(stripAnsi('\x1b]0;标题\x07正文')).toBe('正文')
})

test('\\r 回行首重画：只留最后一次的内容；\\r\\n 只是换行', () => {
  expect(stripAnsi('50%\r100%')).toBe('100%')
  expect(stripAnsi('第一行\r\n第二行')).toBe('第一行\n第二行')
  // 跨段重画也要吃得掉（前一段是带色的）
  const spans = ansiSpans('\x1b[32m进度 10%\r\x1b[0m完成')
  expect(spans.map((span) => span.text).join('')).toBe('完成')
})

test('256 色与真彩近似到 16 色语义名', () => {
  expect(ansiSpans('\x1b[38;5;196mx')[0].color).toBe('bright-red')
  // 33 = 立方色里的 (0,135,255)：蓝通道打满 → bright-blue；25 = (0,95,175) 同一家族但不够亮
  expect(ansiSpans('\x1b[38;5;33mx')[0].color).toBe('bright-blue')
  expect(ansiSpans('\x1b[38;5;25mx')[0].color).toBe('blue')
  expect(ansiSpans('\x1b[38;5;244mx')[0].color).toBe('white')
  expect(ansiSpans('\x1b[38;2;0;128;0mx')[0].color).toBe('green')
})

test('背景色与其它修饰不影响前景（本端没有终端格）', () => {
  expect(ansiSpans('\x1b[41;32mok')[0].color).toBe('green')
  expect(ansiSpans('\x1b[3;4mx')[0].underline).toBe(true)
})

test('控制字符：制表符留、其它 C0 与 DEL 丢掉', () => {
  expect(stripAnsi('a\tb\x07c\x7f')).toBe('a\tbc')
})

test('半截序列（输出被截断）：停在转义前，不吐出 `[31` 这种垃圾', () => {
  expect(stripAnsi('ok\x1b[3')).toBe('ok')
})
