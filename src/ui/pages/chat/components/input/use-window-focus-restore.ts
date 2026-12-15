/**
 * 切窗回来把焦点还给输入框。
 *
 * 现象：光标在聊天输入框里，切到别的窗口再切回来，焦点（光标）就没了，直接敲字没有落点。
 * 根因在宿主：Windows 的 WebView2 在窗口失活后会把 webview 里的焦点丢掉，重新激活时不一定
 * 自己还（普通 Chromium 窗口会自己还）。见 §11.131。
 *
 * 口径：
 * 1. **只还「离开窗口那一刻自己在焦点上」的那份焦点**（`armed`）—— 原本焦点在侧栏 / 终端 /
 *    设置页就不抢；
 * 2. ⚠️ **`armed` 只由 `focusin` 的 target 判定**，不去问 `document.hasFocus()`，也不用
 *    「`blur` 之后下一拍看 `activeElement` 落在哪」那种猜法：WebView2 里 `hasFocus()` 在窗口
 *    失焦后不一定变，而失活那一刻 `activeElement` 也不一定是 `body`（可能是 `documentElement`
 *    或空）—— 两种猜法都会把「切窗失焦」误判成「页面内挪走了焦点」，于是再也不还（v1/v3 就
 *    栽在这里）。`focusin` 只会在真控件拿到焦点时来，判断干净；
 * 3. **两条触发耳朵**：DOM 的 `window focus` 与 Tauri 窗口焦点事件（`onFocusChanged`）——
 *    webview 子窗口没拿到键盘焦点时 Chromium 不派发 `window focus`，谁到谁触发；
 * 4. **还焦点要重试一段时间**（`RESTORE_DELAYS_MS`）：WebView2 的窗口激活是异步的，同步
 *    `focus()` 会被随后的激活流程顶回 `body`，所以按 0/16/60/150/300/600ms 反复确认；
 *    期间只要有真控件拿到焦点（弹窗 / 另一个输入框 / 用户点了别处）就收手；
 * 5. DOM 焦点确实落回输入框之后，再请后端补一次**原生键盘焦点**（`cmd_focus_main_webview`）：
 *    「OS 键盘焦点在哪个窗口上」前端看不见，只能后端查（带闸，不会抢子 webview 的焦点；
 *    后端自己在窗口焦点事件上也会做一次，这里是 DOM 那条先到的兜底）。
 */
import { useEffect, useRef, type RefObject } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { isTauriAvailable } from '@/services/rust-engine'

/** 确认焦点的重试节奏（ms）：WebView2 激活是异步的，一拍不够（同步那一拍在 restore 里已经做了） */
const RESTORE_DELAYS_MS = [16, 60, 150, 300, 600]
/**
 * 「抢回」窗口（ms）：**刚把焦点还给输入框之后**这么久以内，焦点若被宿主/Chromium
 * 挪到别的控件上，抢回来。
 * 真机日志（2026-12-15）：还焦点后 **~9ms**，焦点就被 focusin 到侧栏的「用量统计」按钮（无点击、
 * 无按键）—— 那是窗口激活时宿主那一侧的焦点恢复行为，不是用户干的。不抢回来的话，
 * 用户切回来敲的字全落在按钮上（空格/回车甚至会把按钮按下去）。
 */
const GRAB_BACK_MS = 1200

export function useWindowFocusRestore(
  textareaRef: RefObject<HTMLTextAreaElement | null>,
  disabled = false,
): void {
  // 走 ref：disabled 变了不用重挂监听（挂载时元素已经定了）
  const disabledRef = useRef(disabled)
  disabledRef.current = disabled

  useEffect(() => {
    const el = textareaRef.current
    if (!el) return
    /**
     * 焦点该不该「回来时还给输入框」。
     * 初值要看挂载那一刻是否已经聚焦：输入框挂载即自动聚焦，而那一刻本监听还没挂上。
     */
    let armed = document.activeElement === el
    let timers: number[] = []
    let unlisten: (() => void) | null = null
    let disposed = false
    let askedNative = false

    const stopRestore = () => {
      for (const id of timers) window.clearTimeout(id)
      timers = []
    }
    /** 请后端补一次原生键盘焦点（Rust 侧有闸：窗口没在前台 / 焦点已在子窗口上就不动） */
    const refocusNative = () => {
      if (!isTauriAvailable()) return
      // 诊断串：后端日志里能看到「前端这条耳朵响了没 / 响的时候 DOM 长什么样」
      const active = document.activeElement
      const diag = `active=${active ? active.tagName.toLowerCase() : 'null'} hasFocus=${document.hasFocus()} connected=${el.isConnected}`
      void Promise.resolve(invoke('cmd_focus_main_webview', { diag })).catch(
        () => {},
      )
    }
    /** 诊断（只写后端日志）：切窗回来之后第一个 keydown / input 到底有没有到达页面 */
    const logDiag = (msg: string) => {
      if (!isTauriAvailable()) return
      void Promise.resolve(invoke('cmd_focus_diag', { msg })).catch(() => {})
    }
    let probing = false
    let sawKey = false
    let sawInput = false
    /** 这次 restore 的时刻（`performance.now()`）：键是切回来多久之后到的，是判定「空窗多长」的关键 */
    let restoreAt = 0
    /** 切回来之后第一个指针事件落在哪个元素上（区分「直接打」与「点了输入框才打」） */
    let pointed = ''
    let attemptNo = 0
    /** 最近一次成功把 DOM 焦点还给输入框的时刻：路「抢回」窗口的起点 */
    let lastRestoredAt = Number.NEGATIVE_INFINITY
    let grabCount = 0
    /** 这次 restore 是否已记过「DOM 已回到输入框」（只记第一条，不是用来门 armed 的） */
    let loggedRestore = false
    /** 写日志用的元素描述（tagName + aria-label/文本前 12 字）：能一眼看出是哪个控件 */
    const describe = (t: Element | null) => {
      if (!t) return 'null'
      const node = t as HTMLElement
      const tag = typeof node.tagName === 'string' ? node.tagName.toLowerCase() : '?'
      const label =
        node.getAttribute?.('aria-label') ??
        node.textContent?.trim().slice(0, 12) ??
        ''
      return `${tag}${label ? `[${label}]` : ''}`
    }
    const onKey = (e: KeyboardEvent) => {
      if (!probing || sawKey) return
      sawKey = true
      const active = document.activeElement
      logDiag(
        `切回来第一个 keydown：key=${e.key} composing=${e.isComposing} 距触发=${Math.round(performance.now() - restoreAt)}ms 之前指针=${pointed || '无'} active=${describe(active)} hasFocus=${document.hasFocus()}`,
      )
    }
    const onInput = () => {
      if (!probing || sawInput) return
      sawInput = true
      logDiag(
        `切回来第一个 input：距触发=${Math.round(performance.now() - restoreAt)}ms 之前指针=${pointed || '无'} value 长度=${el.value.length}`,
      )
    }
    const onPointer = (e: PointerEvent) => {
      if (!probing || pointed) return
      pointed = `${e.type}@${describe(e.target as Element | null)}`
    }
    /**
     * 焦点现在该不该给输入框：空 / body / documentElement / 已经是输入框 → 该给；
     * 别的真控件拿着 → 不该给（弹窗、另一个输入框、用户刚点了别处）。
     */
    const focusIsFree = () => {
      const active = document.activeElement
      return (
        !active ||
        active === el ||
        active === document.body ||
        active === document.documentElement
      )
    }
    /**
     * 该不该把被挪走的焦点抢回输入框：只在「刚还过焦点」的窗口内，且用户自己没动过
     *（没点鼠标、没敲键盘）—— 否则就是用户主动把焦点放到别处（弹窗 / 另一个输入框）。
     */
    const canGrabBack = () =>
      el.isConnected &&
      !disabledRef.current &&
      !pointed &&
      !sawKey &&
      performance.now() - lastRestoredAt < GRAB_BACK_MS

    /** 抢回一次；次数封顶，防止与宿主来回拉扯 */
    const grabBack = (why: string) => {
      grabCount += 1
      if (grabCount > 5) {
        armed = false
        return
      }
      logDiag(`抢回焦点（${why}，第 ${grabCount} 次）`)
      el.focus({ preventScroll: true })
      armed = document.activeElement === el
    }

    /** 还一次：只在「焦点空着 / 已经是输入框」时下手 */
    const attempt = () => {
      attemptNo += 1
      if (disposed || disabledRef.current || !el.isConnected) {
        stopRestore()
        return
      }
      if (!focusIsFree()) {
        // 别的控件拿着焦点：刚还过焦点且用户没动过（宿主挪的）→ 抢回；
        // 否则（用户点了别处 / 弹窗）不抢，这次切窗到此为止
        if (!canGrabBack()) {
          armed = false
          stopRestore()
          return
        }
        grabBack('拍上发现被挪走')
      }
      if (document.activeElement !== el) el.focus({ preventScroll: true })
      if (document.activeElement === el) {
        // ⚠️ 这里**不能**把 `armed` 清掉：它表示「用户把焦点留在输入框」这个事实，要一直
        // 保持到焦点真的被用户挪走（focusin 到别的控件）为止。真机日志（10:59:44）：
        // 清掉的后果是「切回来成功还一次 → 再切走切回，restore 直接跳过（armed=false），
        // 焦点落到 Chromium 恢复的那个按钮上，再也不还」。
        if (!loggedRestore) {
          loggedRestore = true
          logDiag(`还焦点：DOM 已回到输入框（第 ${attemptNo} 拍）`)
        }
        lastRestoredAt = performance.now()
        if (!askedNative) {
          askedNative = true
          refocusNative()
        }
      }
    }
    const restore = (src: string) => {
      if (disabledRef.current || !el.isConnected) return
      restoreAt = performance.now()
      if (!armed) {
        // 本来焦点就不在输入框（侧栏 / 终端 / 弹窗）：不抢，但要留痕 ——
        // 「用户说切回来打不了字、日志里却什么都没有」就是这条缺失造成的
        logDiag(`还焦点：跳过（armed=false，源=${src}）`)
        return
      }
      stopRestore()
      askedNative = false
      probing = true
      sawKey = false
      sawInput = false
      pointed = ''
      attemptNo = 0
      grabCount = 0
      loggedRestore = false
      logDiag(`还焦点：开始（源=${src}）`)
      // 先同步还一次（DOM 的 window focus 时 Chromium 已经把旧焦点清掉了）
      attempt()
      for (const delay of RESTORE_DELAYS_MS) {
        timers.push(window.setTimeout(attempt, delay))
      }
    }
    /** 页面内焦点落到哪个控件上（`focusin` 带 target，不需要猜 activeElement） */
    const onFocusIn = (e: FocusEvent) => {
      // 无条件留痕（含 textarea 自己）：用户报「切回来焦点跳到用量统计按钮」，
      // 要先分清是「页内有人 .focus()」还是「Chromium 自己挪的」
      logDiag(`focusin：${describe(e.target as Element | null)}`)
      if (e.target === el) {
        armed = true
        return
      }
      // 刚还过焦点、用户又没动过（没点、没敲）→ 宿主挪的，抢回来
      if (canGrabBack()) {
        grabBack(describe(e.target as Element | null))
        return
      }
      armed = false
    }

    document.addEventListener('focusin', onFocusIn)
    /** DOM 那条耳朵（包装一层是为了带上触发源，日志里能分清是哪条耳朵响的） */
    const onDomFocus = () => restore('dom')
    window.addEventListener('focus', onDomFocus)
    document.addEventListener('keydown', onKey, true)
    document.addEventListener('pointerdown', onPointer, true)
    el.addEventListener('input', onInput)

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
      el.removeEventListener('input', onInput)
    }
  }, [textareaRef])
}
