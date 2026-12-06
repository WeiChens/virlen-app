// 托盘 / 关闭语义 / 再次启动（P2-10）：出口全注入，判据在无头里钉住。
//
// 托盘图标到底有没有出现在通知区，无头里观察不到（`Tray.set` 没有返回值，见 08 §8.25），
// 所以这层只钉三件事：托盘设置成什么、什么条件下藏 / 退、再次启动叫回窗口。

import { expect, test } from 'nsh/test'
import type { MenuItem, TrayOptions } from 'nsh/desktop'
import { DesktopShell, type DesktopEvents, type TraySink } from './shell'

function fakeShell(options: { trayFails?: boolean; supported?: boolean } = {}) {
  const trayCalls: (TrayOptions | null)[] = []
  let reopen: (() => void) | null = null
  let quits = 0
  let shows = 0
  let hides = 0

  const tray: TraySink = {
    set(next) {
      // 只有「设置托盘」会失败；`null`（收掉）永远允许
      if (options.trayFails && next !== null) throw new Error('no tray')
      trayCalls.push(next)
    },
  }
  const events: DesktopEvents = {
    reopen(listener) {
      reopen = listener
      return () => {
        reopen = null
      }
    },
    quit() {
      quits += 1
    },
  }
  const shell = new DesktopShell({
    tray,
    events,
    window: {
      show: () => {
        shows += 1
      },
      hide: () => {
        hides += 1
      },
    },
    supported: () => options.supported ?? true,
  })
  return {
    shell,
    trayCalls,
    /** 第一次设置托盘时给的选项（没设置过就是 `undefined`）。 */
    trayOptions: () => trayCalls[0] ?? undefined,
    reopen: () => reopen?.(),
    quits: () => quits,
    shows: () => shows,
    hides: () => hides,
  }
}

/** 菜单项必须是「有 label 的普通项」才继续（类型上还有分隔 / null / false）。 */
function menuItem(options: TrayOptions | undefined, index: number): Extract<MenuItem, { label?: string }> {
  const entry = (options?.menu ?? [])[index]
  if (!entry || typeof entry !== 'object' || !('label' in entry)) {
    throw new Error(`托盘菜单第 ${index} 项不是普通项`)
  }
  return entry
}

test('托盘：菜单是「显示主窗口 / 分隔 / 退出」，点图标也把窗口叫回来', () => {
  const fake = fakeShell()
  const stop = fake.shell.start()

  const options = fake.trayOptions()
  expect(options?.tooltip).toBe('Virlen')
  expect(menuItem(options, 0).label).toBe('显示主窗口')
  expect((options?.menu ?? [])[1]).toEqual({ type: 'separator' })
  expect(menuItem(options, 2).label).toBe('退出 Virlen')

  // 左键点图标 / 选「显示主窗口」都等于把窗口叫回来
  options?.onClick?.({ bounds: null })
  menuItem(options, 0).onSelect?.()
  expect(fake.shows()).toBe(2)
  expect(fake.quits()).toBe(0)

  // 选「退出」才是真的结束进程
  menuItem(options, 2).onSelect?.()
  expect(fake.quits()).toBe(1)

  // 收尾把图标也收掉（不留一个点不动的托盘）
  stop()
  expect(fake.trayCalls[fake.trayCalls.length - 1]).toBeNull()
})

test('关闭：托盘在 → 只隐藏不退出；托盘抛错 → 真退出（不留藏起来的窗口）', () => {
  const up = fakeShell()
  up.shell.start()
  up.shell.closeRequested()
  expect(up.hides()).toBe(1)
  expect(up.quits()).toBe(0)

  // 托盘没起来：藏了就没处召回，必须走退出
  const down = fakeShell({ trayFails: true })
  down.shell.start()
  down.shell.closeRequested()
  expect(down.hides()).toBe(0)
  expect(down.quits()).toBe(1)
})

test('再次启动：reopen 把窗口叫回来（secondInstance 不另接，见 shell.ts）', () => {
  const fake = fakeShell()
  fake.shell.start()
  fake.reopen()
  expect(fake.shows()).toBe(1)
})

test('平台没有托盘能力（无头 / 手机）：不设托盘，关闭仍是退出', () => {
  const fake = fakeShell({ supported: false })
  fake.shell.start()
  expect(fake.trayCalls).toEqual([])
  fake.shell.closeRequested()
  expect(fake.hides()).toBe(0)
  expect(fake.quits()).toBe(1)
})
