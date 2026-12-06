// 布局判据（M7 §6）：双栏 / 单列与侧栏两档宽度。
//
// 这些数字不写进 `App.tsx` 的 JSX 里是有意的 —— 它们是**产品决定**，要能被断言，
// 也要在文档（DESIGN.md）里与用例里是同一组数。

import { expect, test } from 'nsh/test'
import {
  clampHostSidebarWidth,
  HOST_SIDEBAR_DEFAULT_WIDTH,
  HOST_SIDEBAR_MAX_WIDTH,
  HOST_SIDEBAR_MIN_WIDTH,
  layoutFor,
  sidebarWidthFor,
  SIDEBAR_NARROW,
  SIDEBAR_WIDE,
  SIDEBAR_WIDE_FROM,
  SPLIT_MIN_WIDTH,
} from './layout'

test('只有「桌面 + 够宽」才双栏', () => {
  expect(layoutFor(true, 1280)).toBe('two-column')
  expect(layoutFor(true, SPLIT_MIN_WIDTH)).toBe('two-column')
  // 差 1pt 就退回单列：手机上并排等于两边都看不清
  expect(layoutFor(true, SPLIT_MIN_WIDTH - 1)).toBe('single')
  expect(layoutFor(true, 390)).toBe('single')
})

test('手机上永远是单列（平板也算单列）', () => {
  expect(layoutFor(false, 390)).toBe('single')
  expect(layoutFor(false, 834)).toBe('single')
  expect(layoutFor(false, 1280)).toBe('single')
})

test('侧栏两档宽度：窄窗收一档，给正文留位置', () => {
  expect(sidebarWidthFor(SIDEBAR_WIDE_FROM)).toBe(SIDEBAR_WIDE)
  expect(sidebarWidthFor(1280)).toBe(SIDEBAR_WIDE)
  expect(sidebarWidthFor(SIDEBAR_WIDE_FROM - 1)).toBe(SIDEBAR_NARROW)
  expect(sidebarWidthFor(SPLIT_MIN_WIDTH)).toBe(SIDEBAR_NARROW)
})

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
