/**
 * 切窗回来，把 DOM 焦点还给「离开窗口前最后聚焦的那个控件」——**全局版**（任意输入框 / 按钮 /
 * 可聚焦元素，不再只管聊天输入框）。
 *
 * 现象：在任意输入框里聚焦（设置页的输入框、聊天输入框……），切到别的窗口再切回来，焦点跑到
 * 侧栏的「用量统计」按钮上（= 页面里第一个可聚焦元素），接着敲的字全落在按钮上。
 *
 * 为什么是「抢回」而不是「别让它挪」（2026-12-15 真机日志 + wry 源码，§11.131 / §11.133）：
 * 1. 窗口重新激活时 Chromium 其实会把 DOM 焦点还给离开前的元素（真机日志：激活后 ~1ms
 *    `focusin` 回到原控件）；
 * 2. **紧接着（~7ms 后）** wry 给顶层窗口装的 subclass 收到 `WM_SETFOCUS | WM_ENTERSIZEMOVE`
 *    就调 WebView2 的 `ICoreWebView2Controller::MoveFocus(PROGRAMMATIC)`
 *    （`wry-0.55.1/src/webview2/mod.rs` 的 `parent_subclass_proc`）→ 焦点被挪到页面第一个
 *    可聚焦元素（聊天页是侧栏「用量统计」——`<ripple-button>` 不是标准元素、不可聚焦，
 *    它就是 DOM 里第一个真 `<button>`）。
 * 那是 wry 的代码、由顶层窗口的 `WM_SETFOCUS` 触发，删不掉 → 只能前端记着原控件、抢回来。
 *
 * 口径（与 §11.131 的「只认聊天 textarea」那版一致，只是目标从 textarea 扩成「最后聚焦的控件」）：
 * 1. `focusin` 记「最后聚焦的控件」（body / documentElement 不算）；
 * 2. **两条触发耳朵**：DOM 的 `window focus` 与 Tauri 窗口焦点事件（`onFocusChanged`）——
 *    webview 子窗口没拿到键盘焦点时 Chromium 不派发 `window focus`，谁到谁触发；
 * 3. **还焦点要重试一段时间**（`RESTORE_DELAYS_MS`）：WebView2 的窗口激活是异步的，同步
 *    `focus()` 会被随后的激活流程顶回 `body`，所以按 0/16/60/150/300/600ms 反复确认；
 * 4. **抢回窗口**：这次激活后 `GRAB_BACK_MS` 内，若用户没点鼠标、没敲键盘（`!pointed && !sawKey`）
 *    焦点却被挪到别的控件上 → 判成宿主干的，还给 `lastFocused`（最多 5 次防拉扯）；
 *    用户自己点了 / 敲了键 → 认账：`lastFocused` 换成新控件，本次收手；
 * 5. DOM 焦点确实落回控件之后，再请后端补一次**原生键盘焦点**（`cmd_focus_main_webview`）：
 *    「OS 键盘焦点在哪个窗口上」前端看不见，只能后端查（带闸，不会抢子 webview 的焦点；
 *    后端自己在窗口焦点事件上也会做一次，这里是 DOM 那条先到的兜底）。
 */
import { useEffect } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { isTauriAvailable } from '@/services/rust-engine'

/** 确认焦点的重试节奏（ms）：WebView2 激活是异步的，一拍不够（同步那一拍在 restore 里已经做了） */
const RESTORE_DELAYS_MS = [16, 60, 150, 300, 600]
/**
 * 「抢回窗口」（ms）：这次激活之后这么久以内，焦点若被宿主挪到别的控件上，抢回来。
 * 要盖住整个激活流程（宿主挪焦点发生在还焦点后 ~7ms，但激活本身可能拖到数百 ms）。
 */
const GRAB_BACK_MS = 1200
/** 同一次激活里最多抢回几次：防和宿主来回拉扯 */
const MAX_GRAB_BACK = 5

/** `focusin` 的 target 算不算「一个能还的控件」：body / documentElement 不算 */
function isControl(target: EventTarget | null): target is HTMLElement {
  return (
    target instanceof HTMLElement &&
    target !== document.body &&
    target !== document.documentElement
  )
}

/** 控件此刻还能不能聚焦：还在文档里 + 没被禁用 */
function canFocus(el: HTMLElement | null): el is HTMLElement {
  if (!el || !el.isConnected) return false
  return !(el as HTMLButtonElement).disabled
}

/**
 * 切窗回来把 DOM 焦点还给「离开前最后聚焦的控件」。挂在 App 上（全应用一份）。
 */
export function useWindowFocusRestore(): void {
  useEffect(() => {
    /** 最后聚焦的控件：`focusin` 持续更新（宿主挪焦点的那一拍不算） */
    let lastFocused: HTMLElement | null = isControl(document.activeElement)
      ? document.activeElement
      : null
    let timers: number[] = []
    let unlisten: (() => void) | null = null
    let disposed = false
    let askedNative = false

    // 一次「切回来」的现场（每次 restore 重置）
    let probing = false
    /** 这次切回来的时刻（`performance.now()`）：抢回窗口的起点 */
    let activateAt = Number.NEGATIVE_INFINITY
    /** 最近一次把 DOM 焦点还给 lastFocused 的时刻（重试每确认一拍就刷新） */
    let lastRestoredAt = Number.NEGATIVE_INFINITY
    let sawKey = false
    let sawInput = false
    /** 切回来之后第一个指针事件落在哪（区分「直接打」与「点了控件才打」） */
    let pointed = ''
    let attemptNo = 0
    let grabCount = 0
    /** 这次 restore 是否已记过「DOM 已回到控件」（只记第一条，不用来门任何东西） */
    let loggedRestore = false

    const stopRestore = () => {
      for (const id of timers) window.clearTimeout(id)
      timers = []
    }
    /** 请后端补一次原生键盘焦点（Rust 侧有闸：窗口没在前台 / 焦点已在子窗口上就不动） */
    const refocusNative = () => {
      if (!isTauriAvailable()) return
      // 诊断串：后端日志里能看到「前端这条耳朵响了没 / 响的时候 DOM 长什么样」
      const active = document.activeElement
      const diag = `active=${active ? active.tagName.toLowerCase() : 'null'} hasFocus=${document.hasFocus()}`
      void Promise.resolve(invoke('cmd_focus_main_webview', { diag })).catch(
        () => {},
      )
    }
    /** 诊断（只写后端日志）：切窗回来之后第一个 keydown / input 到底有没有到达页面 */
    const logDiag = (msg: string) => {
      if (!isTauriAvailable()) return
      void Promise.resolve(invoke('cmd_focus_diag', { msg })).catch(() => {})
    }
    /** 写日志用的元素描述（tagName + aria-label/placeholder/文本前 12 字） */
    const describe = (t: Element | null) => {
      if (!t) return 'null'
      const node = t as HTMLElement
      const tag = typeof node.tagName === 'string' ? node.tagName.toLowerCase() : '?'
      const label =
        node.getAttribute?.('aria-label') ??
        node.getAttribute?.('placeholder') ??
        node.textContent?.trim().slice(0, 12) ??
        ''
      return `${tag}${label ? `[${label}]` : ''}`
    }
    const onKey = (e: KeyboardEvent) => {
      if (!probing || sawKey) return
      sawKey = true
      const active = document.activeElement
      logDiag(
        `切回来第一个 keydown：key=${e.key} composing=${e.isComposing} 距触发=${Math.round(performance.now() - activateAt)}ms 之前指针=${pointed || '无'} active=${describe(active)} hasFocus=${document.hasFocus()}`,
      )
    }
    const onInput = (e: Event) => {
      if (!probing || sawInput) return
      sawInput = true
      logDiag(
        `切回来第一个 input：距触发=${Math.round(performance.now() - activateAt)}ms 之前指针=${pointed || '无'} 控件=${describe(e.target as Element | null)}`,
      )
    }
    const onPointer = (e: PointerEvent) => {
      if (!probing || pointed) return
      pointed = `${e.type}@${describe(e.target as Element | null)}`
    }
    /**
     * 焦点现在「空着」吗（没焦点 / body / documentElement）：空着才该把焦点还给 lastFocused。
     * 别的真控件拿着 → 不还（弹窗 / 另一个输入框 / 用户刚点了别处）。
     */
    const focusIsFree = () => {
      const active = document.activeElement
      return (
        !active ||
        active === document.body ||
        active === document.documentElement
      )
    }
    /**
     * 该不该把被挪走的焦点抢回 lastFocused：只在这次激活后的窗口内，且用户自己没动过
     * （没点鼠标、没敲键盘）—— 否则就是用户主动把焦点放到别处（弹窗 / 另一个输入框）。
     */
    const canGrabBack = () =>
      canFocus(lastFocused) &&
      !pointed &&
      !sawKey &&
      performance.now() - Math.max(activateAt, lastRestoredAt) < GRAB_BACK_MS

    /** 抢回一次；次数封顶，防与宿主来回拉扯 */
    const grabBack = (why: string) => {
      const target = lastFocused
      if (!canFocus(target)) return
      grabCount += 1
      if (grabCount > MAX_GRAB_BACK) {
        stopRestore()
        return
      }
      logDiag(`抢回焦点（${why}，第 ${grabCount} 次）`)
      target.focus({ preventScroll: true })
      if (document.activeElement === target)
        lastRestoredAt = performance.now()
    }

    /** 还一次：只在「焦点空着 / 被宿主挪到别处（抢回窗口内）」时下手 */
    const attempt = () => {
      attemptNo += 1
      const target = lastFocused
      if (disposed || !canFocus(target)) {
        stopRestore()
        return
      }
      const active = document.activeElement
      if (active !== target) {
        if (focusIsFree()) {
          target.focus({ preventScroll: true })
        } else if (canGrabBack()) {
          // 别的控件拿着焦点：刚切回来且用户没点没敲 → 宿主挪的（第一个可聚焦元素），抢回
          grabBack(describe(active))
        } else {
          // 用户自己挪走了焦点：这次切窗到此为止
          stopRestore()
          return
        }
      }
      if (document.activeElement === target) {
        if (!loggedRestore) {
          loggedRestore = true
          logDiag(`还焦点：DOM 已回到 ${describe(target)}（第 ${attemptNo} 拍）`)
        }
        lastRestoredAt = performance.now()
        if (!askedNative) {
          askedNative = true
          refocusNative()
        }
      }
    }
    const restore = (src: string) => {
      const target = lastFocused
      if (!canFocus(target)) {
        // 没有可还的控件（焦点本来就在空白处 / 目标已移除）：不抢，但留痕
        logDiag(`还焦点：跳过（没有可还的控件，源=${src}）`)
        return
      }
      stopRestore()
      askedNative = false
      probing = true
      activateAt = performance.now()
      sawKey = false
      sawInput = false
      pointed = ''
      attemptNo = 0
      grabCount = 0
      loggedRestore = false
      logDiag(`还焦点：开始（${describe(target)}，源=${src}）`)
      // 先同步还一次（DOM 的 window focus 时 Chromium 可能已经把焦点清掉了）
      attempt()
      for (const delay of RESTORE_DELAYS_MS) {
        timers.push(window.setTimeout(attempt, delay))
      }
    }
    /** 页面内焦点落到哪个控件上（`focusin` 带 target，不需要猜 activeElement） */
    const onFocusIn = (e: FocusEvent) => {
      const target = e.target
      // 无条件留痕（含控件自己）：要分清是「页内有人 .focus()」还是「宿主挪的」
      logDiag(`focusin：${describe(target as Element | null)}`)
      if (!isControl(target)) return
      if (target === lastFocused) return
      // 刚切回来、用户又没点没敲 → 宿主挪的（第一个可聚焦元素），抢回来
      if (probing && canGrabBack()) {
        grabBack(describe(target))
        return
      }
      // 用户自己 / 程序把焦点挪到新控件 → 记成新的「最后聚焦的控件」，本次还焦点收手
      lastFocused = target
      stopRestore()
    }

    document.addEventListener('focusin', onFocusIn)
    /** DOM 那条耳朵（包装一层是为了带上触发源，日志里能分清是哪条耳朵响的） */
    const onDomFocus = () => restore('dom')
    window.addEventListener('focus', onDomFocus)
    document.addEventListener('keydown', onKey, true)
    document.addEventListener('pointerdown', onPointer, true)
    document.addEventListener('input', onInput, true)

    // Tauri 窗口焦点事件：webview 子窗口没拿到键盘焦点时 DOM 的 window focus 不会来，靠这条
    try {
      const win = getCurrentWindow() as unknown as {
        onFocusChanged?: (
          cb: (e: { payload: boolean }) => void,
        ) => Promise<() => void>
      }
      if (typeof win?.onFocusChanged === 'function') {
        void win
          .onFocusChanged(({ payload }) => {
            if (payload) restore('tauri')
          })
          .then((fn) => {
            if (disposed) fn()
            else unlisten = fn
          })
          .catch(() => {})
      }
    } catch {
      // 拿不到窗口句柄（非 Tauri 环境）：只剩 DOM 那条路
    }

    return () => {
      disposed = true
      stopRestore()
      unlisten?.()
      document.removeEventListener('focusin', onFocusIn)
      window.removeEventListener('focus', onDomFocus)
      document.removeEventListener('keydown', onKey, true)
      document.removeEventListener('pointerdown', onPointer, true)
      document.removeEventListener('input', onInput, true)
    }
  }, [])
}
