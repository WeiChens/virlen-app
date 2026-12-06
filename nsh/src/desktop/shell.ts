// 桌面宿主的三件事（P2-10）：托盘 · 关闭窗口的语义 · 「再次启动」把窗口叫回来。
//
// 为什么单独一层：托盘与二次启动都要求**非渲染期**的窗口句柄与平台事件
// （`currentWindow()` 只能在渲染期读，在事件回调里调用会抛，实测见 08 §8.25），
// `App.tsx` 与 `HostScreen` 都不该知道这些细节。出口做成可注入，是为了在无头里钉住
// 「托盘没起来时关闭必须真退出」这条兜底 —— 否则窗口藏了就再也找不回来。

import { Application, Tray, Window, isAvailable } from 'nsh/desktop'
import type { MenuItem, TrayOptions, WindowRef } from 'nsh/desktop'
import { copy } from '../domain/copy'

/** 托盘出口：真实实现走系统托盘，用例注入替身。 */
export interface TraySink {
  set(options: TrayOptions | null): void
}

export const systemTray: TraySink = {
  set(options) {
    Tray.set(options)
  },
}

/** 平台事件：只需要「又启动了一次」与「退出」两件。 */
export interface DesktopEvents {
  /** 用户再次启动（或从 Dock / 任务栏点开）本应用：把已有窗口叫回来。返回取消订阅。 */
  reopen(listener: () => void): () => void
  quit(): void
}

/**
 * `secondInstance` 不单独订阅：文档写明「一次后续启动会**先**报 `reopen`」
 * （nsh desktop.d.ts），两处都接只会把同一个动作做两遍。
 */
export const systemDesktopEvents: DesktopEvents = {
  reopen: (listener) => Application.on('reopen', listener),
  quit: () => Application.quit(),
}

/**
 * 主窗口句柄：由 `<Window ref>` 存下来。
 *
 * `currentWindow()` 只在渲染期有效；拿不到 ref 时退回 `Window.get('main')`
 * （窗口已开、ref 还没回调的那一帧）。
 */
let mainWindow: WindowRef | null = null

export function attachMainWindow(ref: WindowRef): void {
  mainWindow = ref
}

function mainWindowRef(): WindowRef | null {
  if (mainWindow) return mainWindow
  try {
    return Window.get('main')
  } catch {
    return null
  }
}

/** 显示并聚焦主窗口：托盘点击 / 再次启动 / 点通知都走这里。 */
export function showMainWindow(): void {
  const ref = mainWindowRef()
  if (!ref) return
  try {
    ref.show()
    ref.focus()
  } catch {
    // 窗口已关闭 / 平台没有窗口：没有可召回的东西，不是业务错误
  }
}

/** 隐藏主窗口（关闭按钮 → 托盘）。 */
export function hideMainWindow(): void {
  const ref = mainWindowRef()
  if (!ref) return
  try {
    ref.hide()
  } catch {
    // 同上
  }
}

export interface MainWindowActions {
  /** 显示并聚焦。 */
  show(): void
  hide(): void
}

/** 托盘菜单：与桌面端同形（显示主窗口 / 分隔 / 退出）。「状态」项不做 —— 本端没有跨会话未读。 */
export function trayOptions(actions: { show(): void; quit(): void }): TrayOptions {
  const menu: MenuItem[] = [
    { label: copy.trayShow, onSelect: actions.show },
    { type: 'separator' },
    { label: copy.trayQuit, onSelect: actions.quit },
  ]
  return { tooltip: copy.appName, menu, onClick: () => actions.show() }
}

export interface DesktopShellDeps {
  tray: TraySink
  events: DesktopEvents
  window: MainWindowActions
  /** 这个平台有没有托盘与窗口能力（`isAvailable`）：无头 / 手机上为 `false`。 */
  supported(): boolean
}

export class DesktopShell {
  private stops: (() => void)[] = []
  private started = false
  /** 托盘真的设置成功了吗：`Tray.set` 抛错就是没起来，关闭按钮的兜底靠它。 */
  private trayUp = false

  constructor(private readonly deps: DesktopShellDeps) {}

  /** 起托盘 + 订阅「再次启动」；返回收尾函数（重复调用只起一次）。 */
  start(): () => void {
    if (this.started) return () => {}
    this.started = true
    // 托盘不来也不能挡住应用：失败就不拦关闭（见 `closeRequested`）
    if (this.deps.supported()) {
      try {
        this.deps.tray.set(trayOptions({ show: () => this.show(), quit: () => this.quit() }))
        this.trayUp = true
      } catch {
        this.trayUp = false
      }
    }
    this.stops.push(this.deps.events.reopen(() => this.show()))
    return () => this.dispose()
  }

  /**
   * 关闭按钮：托盘在 → 藏起来继续跑（与桌面端 `closeToTray` 默认一致）；
   * 托盘没起来 → 真退出。**不能**在托盘失败时还隐藏：窗口一藏就没有召回路径了。
   */
  closeRequested(): void {
    if (!this.trayUp) {
      this.quit()
      return
    }
    this.deps.window.hide()
  }

  show(): void {
    this.deps.window.show()
  }

  quit(): void {
    this.deps.events.quit()
  }

  private dispose(): void {
    for (const stop of this.stops) stop()
    this.stops = []
    if (this.trayUp) {
      try {
        this.deps.tray.set(null)
      } catch {
        // 收不掉一个托盘图标不值得打扰用户
      }
      this.trayUp = false
    }
    this.started = false
  }
}

/** 真实的那一份：托盘 / 平台事件 / 主窗口 / `isAvailable`。 */
export function systemDesktopShell(): DesktopShell {
  return new DesktopShell({
    tray: systemTray,
    events: systemDesktopEvents,
    window: { show: showMainWindow, hide: hideMainWindow },
    supported: () => isAvailable,
  })
}
