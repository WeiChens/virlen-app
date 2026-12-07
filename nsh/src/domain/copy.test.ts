// 文案层：中英两张表**逐键对齐**（TS 已强制，这里再钉「没有空值」与「真的能切」）。
//
// 为什么要钉这条：英文表是手写的，漏一条编译就会红；但**值是空串**编译是过的，
// 界面上就是一块空白 —— 那比漏翻更难发现。

import { expect, test } from 'nsh/test'
import { copy, hostLocale, setHostLocale } from './copy'
import { copyEn } from './copy-en'

test('英文表没有空值（空串在界面上就是一块空白，编译不会报）', () => {
  for (const [key, value] of Object.entries(copyEn)) {
    if (typeof value === 'string') {
      expect(`${key}: ${value.trim().length > 0}`).toBe(`${key}: true`)
    }
  }
})

test('切语言：copy 每次读取都按当前语言取（不是模块加载时定死）', () => {
  expect(hostLocale()).toBe('zh-CN')
  const zh = copy.hostTheme
  setHostLocale('en-US')
  expect(hostLocale()).toBe('en-US')
  const en = copy.hostTheme
  // 关键：同一个 key、同一个对象，两次读到的值不同 —— Proxy 没被缓存成加载时的中文
  expect(zh === en).toBe(false)
  expect(en).toBe('Theme')

  // 函数型文案也跟着切（英文要拼复数，不能只是查表）
  setHostLocale('zh-CN')
  expect(copy.minutesAgo(3)).toBe('3分钟前')
  setHostLocale('en-US')
  expect(copy.minutesAgo(3)).toBe('3 minutes ago')
  expect(copy.minutesAgo(1)).toBe('1 minute ago')

  setHostLocale('zh-CN')
  expect(copy.hostTheme).toBe('主题')
})
