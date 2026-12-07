// 本机侧栏宽度的夹取判据（产品数字，要能被断言）。

import { expect, test } from 'nsh/test'
import {
  clampHostSidebarWidth,
  HOST_SIDEBAR_DEFAULT_WIDTH,
  HOST_SIDEBAR_MAX_WIDTH,
  HOST_SIDEBAR_MIN_WIDTH,
} from './layout'

test('本机侧栏宽度夹在 180–500（存下来的越界值不能把正文挤没）', () => {
  expect(clampHostSidebarWidth(HOST_SIDEBAR_DEFAULT_WIDTH)).toBe(HOST_SIDEBAR_DEFAULT_WIDTH)
  expect(clampHostSidebarWidth(100)).toBe(HOST_SIDEBAR_MIN_WIDTH)
  expect(clampHostSidebarWidth(9000)).toBe(HOST_SIDEBAR_MAX_WIDTH)
  // 小数（缩放比 1.25 的屏幕上会出）取整，否则每一帧都要重排
  expect(clampHostSidebarWidth(311.6)).toBe(312)
  // 坏值（NaN / Infinity）回到默认：宁可回到 260，也不要一条 0 宽的侧栏
  expect(clampHostSidebarWidth(Number.NaN)).toBe(HOST_SIDEBAR_DEFAULT_WIDTH)
  expect(clampHostSidebarWidth(Number.POSITIVE_INFINITY)).toBe(HOST_SIDEBAR_DEFAULT_WIDTH)
})
