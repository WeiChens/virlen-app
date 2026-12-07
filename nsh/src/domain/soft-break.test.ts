// 软换行预处理（`domain/soft-break.ts`）：钉住「哪些换行该变、哪些一碰就改坏原文」。
//
// 这一层的坏法都是**静默**的：多插一个换行只是排版难看，少插一个就是「两句话黏成一行」，
// 而两者都过得了类型检查与构建。所以每条判据都写一个用例。

import { expect, test } from 'nsh/test'
import { keepSoftBreaks } from './soft-break'

test('段落里的单个换行 → 行尾两个空格（唯一真的会换行的写法）', () => {
  expect(keepSoftBreaks('先看一下时间。\n再决定要不要改文件。')).toBe(
    '先看一下时间。  \n再决定要不要改文件。',
  )
  // 三段两处，都加；最后一行没有下一行，不加
  expect(keepSoftBreaks('甲\n乙\n丙')).toBe('甲  \n乙  \n丙')
})

test('空行是段落边界：不跨段落加', () => {
  expect(keepSoftBreaks('甲\n乙\n\n丙\n丁')).toBe('甲  \n乙\n\n丙  \n丁')
  expect(keepSoftBreaks('甲\n\n乙')).toBe('甲\n\n乙')
})

test('围栏代码块里一个字都不动（含未闭合的）', () => {
  expect(keepSoftBreaks('```\na\nb\n```\nc\nd')).toBe('```\na\nb\n```\nc  \nd')
  // `~~~` 围栏、且围栏可以更长
  expect(keepSoftBreaks('~~~~\na\nb\n~~~~\nc\nd')).toBe('~~~~\na\nb\n~~~~\nc  \nd')
  // 流式到一半还没闭合：后面全是代码，不能按段落处理
  expect(keepSoftBreaks('```js\nconst a = 1\nconst b = 2')).toBe('```js\nconst a = 1\nconst b = 2')
})

test('块的开头不动：标题 / 列表 / 表格 / 引用 / 缩进续行 / 分隔线', () => {
  const source = [
    '## 标题',
    '正文',
    '- 列表项',
    '- 列表项二',
    '| a | b |',
    '| --- | --- |',
    '> 引用',
    '  缩进续行',
    '---',
    '1. 有序项',
  ].join('\n')
  expect(keepSoftBreaks(source)).toBe(source)
  // 单独一个 `-` / `--` 也是块（空列表项或 setext 下划线）：不能把它接到上一行里去
  expect(keepSoftBreaks('段落\n-')).toBe('段落\n-')
  expect(keepSoftBreaks('标题\n==')).toBe('标题\n==')
})

test('已经是硬换行（两个空格 / 反斜杠）不重复加 —— 函数幂等', () => {
  expect(keepSoftBreaks('甲  \n乙')).toBe('甲  \n乙')
  expect(keepSoftBreaks('甲\\\n乙')).toBe('甲\\\n乙')
  const once = keepSoftBreaks('甲\n乙\n丙')
  expect(keepSoftBreaks(once)).toBe(once)
})

test('CRLF 原样还回去（换行符不能被这张预处理吃掉一个字节）', () => {
  expect(keepSoftBreaks('甲\r\n乙')).toBe('甲  \r\n乙')
  expect(keepSoftBreaks('甲\r\n\r\n乙')).toBe('甲\r\n\r\n乙')
})

test('没有换行时原样返回（每条流式帧都会走这里，不做无用的切分）', () => {
  expect(keepSoftBreaks('只是一句话')).toBe('只是一句话')
  expect(keepSoftBreaks('')).toBe('')
})
