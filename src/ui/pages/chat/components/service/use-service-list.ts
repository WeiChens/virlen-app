/**
 * useServiceList — 后台服务的轮询（ChatView 的**唯一数据源**：tab 上的运行中徽标与「后台服务」视图共用这一份）。
 *
 * 两种范围（P4）：`sessionId` 是字符串 = 本会话（已选中会话时的口径）；`null` = **全局**
 *（新对话页的「后台服务」tab —— 列出所有会话的服务，每行自带 `sessionId` 归属）。
 * 两者节奏一致，只换查询命令。
 *
 * `active=false` 时也有慢轮询（5s，只给 tab 徽标看「还有东西在跑吗」）；`fast=true`（后台服务视图正在看）
 * 时切到 1s：运行时长 / 未读字符 / 谁刚死掉都要跟得上。
 *
 * `fast` 进**依赖**：一打开视图就重建循环、立即拉一帧 —— 否则要等上一个 5s 定时器到点才切节奏，
 * 用户看到的是 5s 前的旧数据（与「面板打开 1s」的口径不符）。
 *
 * 为什么不订阅事件：服务的状态变化点分散在读任务 / 等待任务 / 工具 / 面板四处，其中「进程自己退出」
 * 发生在常驻任务里（那里拿不到工具上下文的 sink），为它拉一条跨 crate 的事件通道不划算 ——
 * 单会话条目上限 8 条，一次轮询就是一帧 IPC。节奏：
 * - 后台服务视图打开 1s（用户正看着：运行时长 / 未读字符 / 谁刚死掉都要跟得上）；
 * - 只看 tab 徽标 5s（只为那个数字）；
 * - 窗口不可见（切托盘 / 最小化）时**不发请求**，只保留节奏 —— 没人看着就不花这个 IPC。
 */
import { useCallback, useEffect, useRef, useState } from 'react'
import {
  listAllBackgroundServices,
  listBackgroundServices,
  type BackgroundServiceInfo,
} from '@/infrastructure/backgroundService'

/** 「后台服务」视图打开时的刷新间隔（ms） */
const FAST_MS = 1000
/** 只留入口时的刷新间隔（ms） */
const SLOW_MS = 5000

export interface ServiceListState {
  services: BackgroundServiceInfo[]
  /** 立刻对一次账（视图里终止完服务后调用，不等下一个 tick） */
  refresh: () => Promise<void>
}

export function useServiceList(
  sessionId: string | null,
  fast: boolean,
  active = true,
): ServiceListState {
  const [services, setServices] = useState<BackgroundServiceInfo[]>([])
  // `sessionRef` 让 `refresh`（终止后立刻对账）读到最新会话，而不必因为换会话重建回调
  const sessionRef = useRef(sessionId)
  sessionRef.current = sessionId

  const refresh = useCallback(async () => {
    const sid = sessionRef.current
    const rows = sid
      ? await listBackgroundServices(sid)
      : await listAllBackgroundServices()
    setServices(rows)
  }, [])

  // 换会话先清空：否则徽标会短暂显示上一个会话的数字（不能跟 `active` 挂钩 —— 切回标签会白一下）
  useEffect(() => {
    setServices([])
  }, [sessionId])

  useEffect(() => {
    if (!active) return
    let alive = true
    let timer: ReturnType<typeof setTimeout> | undefined

    const tick = async () => {
      if (document.visibilityState !== 'hidden') {
        const rows = sessionId
          ? await listBackgroundServices(sessionId)
          : await listAllBackgroundServices()
        if (!alive) return
        setServices(rows)
      }
      timer = setTimeout(tick, fast ? FAST_MS : SLOW_MS)
    }

    timer = setTimeout(tick, 0)
    return () => {
      alive = false
      if (timer) clearTimeout(timer)
    }
  }, [sessionId, active, fast])

  return { services, refresh }
}
