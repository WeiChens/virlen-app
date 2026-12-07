// 十六进制规范化的边界：设置表单（校验）、主题派生（算色阶）、Rust（落库校验）三处共用这一个口径。

import { expect, test } from 'nsh/test'
import { normalizeHex } from './hex-color'

test('六位：大小写归一、# 可省', () => {
  expect(normalizeHex('#4F46E5')).toBe('#4f46e5')
  expect(normalizeHex('4f46e5')).toBe('#4f46e5')
  expect(normalizeHex('  #4f46e5  ')).toBe('#4f46e5')
})

test('三位展开成六位', () => {
  expect(normalizeHex('#4f4')).toBe('#44ff44')
  expect(normalizeHex('abc')).toBe('#aabbcc')
})

test('空串 / 长度不对 / 非十六进制 → null（空串是“恢复默认”，不是一种颜色）', () => {
  expect(normalizeHex('')).toBe(null)
  expect(normalizeHex('   ')).toBe(null)
  expect(normalizeHex('#12345')).toBe(null)
  expect(normalizeHex('#1234567')).toBe(null)
  expect(normalizeHex('#gggggg')).toBe(null)
})
