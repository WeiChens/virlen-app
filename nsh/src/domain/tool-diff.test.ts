// 工具卡 diff 的判据（08 §8.19）：只钉「纯函数算出来的行与行号」，不涉界面。
//
// 这一层错了在界面上只表现为「diff 看起来像那么回事但不对」—— 没有报错，
// 所以每条口径都要有用例：首尾折叠、中间配对、行号归属、以及「不知道就不画」。

import { expect, test } from 'nsh/test'
import { diffLines, isDiffTool, toolDiff, type DiffLine } from './tool-diff'

/** 一行压成 `角色+文本`（`+a` / `-b` / ` a`），断言只看形状。 */
function shape(lines: readonly DiffLine[]): string[] {
  return lines.map((line) => `${line.kind === 'keep' ? ' ' : line.kind === 'add' ? '+' : '-'}${line.text}`)
}

test('纯新增：旧文本为空 → 全部是新增，行号从 1 起', () => {
  const hunk = diffLines('', 'a\nb\nc')
  expect(shape(hunk.lines)).toMatchObject(['+a', '+b', '+c'])
  expect(hunk.added).toBe(3)
  expect(hunk.removed).toBe(0)
  expect(hunk.lines[0].newLine).toBe(1)
  expect(hunk.lines[0].oldLine).toBe(undefined)
})

test('纯删除：新文本为空 → 全部是删除，行号留在旧文本一侧', () => {
  const hunk = diffLines('a\nb', '')
  expect(shape(hunk.lines)).toMatchObject(['-a', '-b'])
  expect(hunk.removed).toBe(2)
  expect(hunk.lines[1].oldLine).toBe(2)
  expect(hunk.lines[1].newLine).toBe(undefined)
})

test('中间改一行：首尾折叠成 keep，中间一删一增，行号两侧各自跟到底', () => {
  // 真实场景：把一个函数体里的 return 改掉，上下文两行都没动
  const hunk = diffLines('function f() {\n  return 1\n}', 'function f() {\n  return 2\n}')
  expect(shape(hunk.lines)).toMatchObject([
    ' function f() {',
    '-  return 1',
    '+  return 2',
    ' }',
  ])
  expect(hunk.added).toBe(1)
  expect(hunk.removed).toBe(1)
  // 末行 keep 的旧/新行号都是第 3 行（首行 + 一对改动之后）
  const last = hunk.lines[hunk.lines.length - 1]
  expect(last.oldLine).toBe(3)
  expect(last.newLine).toBe(3)
})

test('无公共前后缀：整段换掉，一行都不折叠', () => {
  const hunk = diffLines('a\nb', 'x\ny')
  expect(shape(hunk.lines)).toMatchObject(['-a', '+x', '-b', '+y'])
  expect(hunk.lines.some((line) => line.kind === 'keep')).toBe(false)
})

test('中间插入一行：新增夹在上下文之间，上下都还是 keep', () => {
  const hunk = diffLines('a\nb\nc', 'a\nX\nb\nc')
  expect(shape(hunk.lines)).toMatchObject([' a', '+X', ' b', ' c'])
  expect(hunk.added).toBe(1)
  expect(hunk.removed).toBe(0)
  const added = hunk.lines[1]
  expect(added.newLine).toBe(2)
  expect(added.oldLine).toBe(undefined)
  // 上下文行两侧行号各跟各的（插了一行之后新侧往后错一位）
  expect(hunk.lines[2].oldLine).toBe(2)
  expect(hunk.lines[2].newLine).toBe(3)
})

test('末尾换行不算多一行（与 countLines 同口径），CRLF 归一', () => {
  const hunk = diffLines('a\r\nb\r\n', 'a\r\nb\r\nc\r\n')
  expect(shape(hunk.lines)).toMatchObject([' a', ' b', '+c'])
  expect(hunk.added).toBe(1)
})

test('edit_file 多处改动 → 每处各一块（不拼成一份，否则会伪造中间的行）', () => {
  const diff = toolDiff('edit_file', {
    path: 'src/a.ts',
    edits: [
      { old_string: 'x', new_string: 'y' },
      { old_string: 'p\nq', new_string: 'p\nq\nr' },
    ],
    expected_hash: 'abc',
  })
  expect(diff === null).toBe(false)
  expect(diff!.path).toBe('src/a.ts')
  expect(diff!.hunks.length).toBe(2)
  // 第二处改动自带它自己的上下文，不与第一处拼在一起
  expect(shape(diff!.hunks[1].lines)).toMatchObject([' p', ' q', '+r'])
})

test('write_file → 整份按新增画（旧内容不在入参里），路径取入参的 path', () => {
  const diff = toolDiff('write_file', { path: 'notes.md', content: '# 标题\n正文' })
  expect(diff === null).toBe(false)
  expect(diff!.path).toBe('notes.md')
  expect(diff!.hunks.length).toBe(1)
  expect(shape(diff!.hunks[0].lines)).toMatchObject(['+# 标题', '+正文'])
})

test('不该画 diff 的情形一律 null（不知道就不画，别猜）', () => {
  expect(toolDiff('read_file', { path: 'a.ts' })).toBe(null)
  expect(toolDiff(undefined, { path: 'a.ts' })).toBe(null)
  expect(toolDiff('edit_file', { path: 'a.ts' })).toBe(null) // 没有 edits
  expect(toolDiff('edit_file', { path: 'a.ts', edits: [{ old_string: '', new_string: '' }] })).toBe(null)
  expect(toolDiff('write_file', { path: 'a.ts', content: '' })).toBe(null)
  expect(isDiffTool('edit_file')).toBe(true)
  expect(isDiffTool('read_file')).toBe(false)
})

test('入参是 JSON 字符串也认（老数据 / 引擎透传），坏 JSON 不抛', () => {
  const diff = toolDiff('edit_file', '{"path":"a.ts","edits":[{"old_string":"a","new_string":"b"}]}')
  expect(diff === null).toBe(false)
  expect(shape(diff!.hunks[0].lines)).toMatchObject(['-a', '+b'])
  expect(toolDiff('edit_file', '{"path":')).toBe(null)
})
