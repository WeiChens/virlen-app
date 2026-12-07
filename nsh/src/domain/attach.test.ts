// 拖拽 / 粘贴进来的本地文件：`file:` URL → 路径、图片判定的纯逻辑（没有 IO）。
//
// 这两条直接决定「拖一张图进来会不会被当成非图片丢掉」，所以按平台形态逐条钉住：
// Windows 盘符 / Unix 绝对路径 / UNC，以及带空格的百分号编码。

import { expect, test } from 'nsh/test'
import { extensionOf, fileNameOf, fileUriToPath, isImagePath } from './attach'

test('file: URL → Windows 盘符路径（百分号编码解开、斜杠换成反斜杠）', () => {
  expect(fileUriToPath('file:///C:/Users/a/my%20pic.png')).toBe('C:\\Users\\a\\my pic.png')
  // 大小写照原样留着（路径在 Windows 上不区分大小写，但显示要照用户的名字）
  expect(fileUriToPath('file:///C:/a/b.PNG')).toBe('C:\\a\\b.PNG')
})

test('file: URL → Unix 绝对路径与 UNC；不是 file: 的一律 null', () => {
  expect(fileUriToPath('file:///home/a/b.png')).toBe('/home/a/b.png')
  expect(fileUriToPath('file://server/share/b.png')).toBe('\\\\server\\share\\b.png')
  expect(fileUriToPath('https://example.com/a.png')).toBe(null)
  expect(fileUriToPath('C:/a/b.png')).toBe(null)
})

test('图片判定只看扩展名（大小写不敏感，无扩展名不算）', () => {
  expect(isImagePath('C:\\a\\b.PNG')).toBe(true)
  expect(isImagePath('C:\\a\\b.jpeg')).toBe(true)
  expect(isImagePath('C:\\a\\b.txt')).toBe(false)
  expect(isImagePath('C:\\a\\noext')).toBe(false)
  expect(extensionOf('C:\\a\\b.png')).toBe('png')
  expect(extensionOf('C:\\a\\noext')).toBe('')
  expect(fileNameOf('C:\\a\\b.png')).toBe('b.png')
  expect(fileNameOf('/home/a/b.png')).toBe('b.png')
})
