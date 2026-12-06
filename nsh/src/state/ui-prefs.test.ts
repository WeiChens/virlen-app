// 界面偏好的归一：坏值不能让界面打不开，越界宽度不能把正文挤没。
//
// 落盘那一侧（`Storage`）在真机 / 无头环境都要有设备上下文，所以这一组只钉纯函数；
// 「写进去再读回来」由 UI 用例（`dev/host-shell-harness.test.tsx` 的 `app.storage()`）覆盖。

import { expect, test } from 'nsh/test'
import {
  HOST_SIDEBAR_DEFAULT_WIDTH,
  HOST_SIDEBAR_MAX_WIDTH,
  HOST_SIDEBAR_MIN_WIDTH,
} from '../domain/layout'
import { DEFAULT_PREFS, normalizePrefs } from './ui-prefs'

test('归一：没有 / 不是 JSON / 不是对象 → 默认', () => {
  expect(normalizePrefs(null)).toEqual(DEFAULT_PREFS)
  expect(normalizePrefs('')).toEqual(DEFAULT_PREFS)
  expect(normalizePrefs('{不是 JSON')).toEqual(DEFAULT_PREFS)
  expect(normalizePrefs('42')).toEqual(DEFAULT_PREFS)
})

test('归一：宽度越界夹回、非数字回默认、收起只认 true', () => {
  expect(normalizePrefs('{"sidebarWidth":100}').sidebarWidth).toBe(HOST_SIDEBAR_MIN_WIDTH)
  expect(normalizePrefs('{"sidebarWidth":9999}').sidebarWidth).toBe(HOST_SIDEBAR_MAX_WIDTH)
  expect(normalizePrefs('{"sidebarWidth":"300"}').sidebarWidth).toBe(HOST_SIDEBAR_DEFAULT_WIDTH)
  expect(normalizePrefs('{"sidebarCollapsed":true}').sidebarCollapsed).toBe(true)
  // 「有值但不为 true」也要落到 false，不能沿用上一次的收起态
  expect(normalizePrefs('{"sidebarCollapsed":"yes"}').sidebarCollapsed).toBe(false)
})
