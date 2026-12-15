/**
 * ServicesView — 「后台服务」视图（与对话 / 轨迹同一层级的第三种 tab 内容）。
 *
 * 布局：左侧终端输出（选中那一行）+ 右侧服务列表（运行中 / 已结束两组，条数挂组头）。
 * 终端本体换成桩（真实终端语义在 `service-terminal.test.tsx`），这里钉住视图自己的五件事：
 * 1. **默认选谁**：第一条运行中的服务（没有就第一条已结束），选中行有 `is-selected`；
 * 2. **点行切换**左侧终端、**行内终止**调到行自己的会话并触发 refresh（不切选中）；
 * 3. **两种范围**：本会话（`仅本对话`、不标归属）/ 新对话页全局（`全部对话`、每行标归属会话、
 *    终端与终止都带行自己的会话 id）；空列表两处占位文案；
 * 4. **外部聚焦**（工具卡片「打开终端」）：nonce 变了才重新选中 —— 同一份 focus 重渲染不能把
 *    用户自己点的行拽回去；选中的行消失时回落到第一条运行中；
 * 5. **信息分层**：列表行只留速览信息（服务 ID / 进程交给终端头部），终止是带 aria-label 的图标按钮。
 */
import { afterEach, beforeEach, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import type { Session } from '@/types'

import ServicesView, {
  type ServiceFocusRequest,
} from '@/ui/pages/chat/components/service/ServicesView'
import type { BackgroundServiceInfo } from '@/infrastructure/backgroundService'
import { killBackgroundService } from '@/infrastructure/backgroundService'
import { showToast } from '@/ui/components/shared/Toast'
import { sessionStore } from '@/ui/store'

vi.mock('@/infrastructure/backgroundService', () => ({
  listBackgroundServices: vi.fn(),
  listAllBackgroundServices: vi.fn(),
  killBackgroundService: vi.fn(),
  readServiceConsole: vi.fn(),
  writeServiceConsole: vi.fn(),
  resizeServiceConsole: vi.fn(),
}))
vi.mock('@/ui/components/shared/Toast', () => ({ showToast: vi.fn() }))

/** 终端本体换桩：只记「中间正在看哪一条 / 归属会话 / 是否激活」 */
vi.mock('@/ui/pages/chat/components/service/ServiceTerminal', () => ({
  default: (props: {
    sessionId: string
    serviceId: string
    sessionLabel?: string
    active: boolean
  }) => (
    <div
      className="stub-terminal"
      data-service={`${props.sessionId}:${props.serviceId}`}
      data-session-label={props.sessionLabel ?? ''}
      data-active={String(props.active)}
    />
  ),
}))

;(globalThis as unknown as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT =
  true

function svc(over: Partial<BackgroundServiceInfo> = {}): BackgroundServiceInfo {
  return {
    id: 'svc_1',
    name: 'dev',
    cmd: 'npm run dev',
    status: 'running',
    returnCode: null,
    killed: false,
    pid: 1234,
    startedAt: Date.now() - 70_000,
    uptimeMs: 70_000,
    uptime: '1m10s',
    sandbox: 'write_isolation',
    unreadChars: 0,
    terminal: true,
    interactive: true,
    ...over,
  }
}

function makeSession(id: string, title: string): Session {
  const now = Date.now()
  return {
    id,
    title,
    messages: [],
    providerConfigId: 'p1',
    modelId: 'm1',
    systemPrompt: '',
    params: { temperature: 0, topP: 1, maxTokens: 0, stream: true },
    createdAt: now,
    updatedAt: now,
    pinned: false,
    tags: [],
    workspace: '',
  }
}

interface ViewProps {
  sessionId: string | null
  services: BackgroundServiceInfo[]
  refresh?: () => Promise<void>
  focus?: ServiceFocusRequest | null
}

let root: ReturnType<typeof createRoot> | null = null

function renderView(props: ViewProps) {
  if (!root) {
    const host = document.createElement('div')
    document.body.appendChild(host)
    root = createRoot(host)
  }
  const refresh = props.refresh ?? vi.fn(() => Promise.resolve())
  act(() => {
    root!.render(
      <ServicesView
        sessionId={props.sessionId}
        services={props.services}
        refresh={refresh}
        focus={props.focus ?? null}
      />,
    )
  })
  return refresh
}

/** 等异步动作（终止 → toast → refresh）的 promise 链跑完 */
async function flush() {
  await act(async () => {
    await new Promise((r) => setTimeout(r, 0))
  })
}

const rows = () => [...document.querySelectorAll<HTMLElement>('.service-row')]
const terminal = () =>
  document.querySelector<HTMLElement>('.stub-terminal')?.dataset.service ?? ''
const selectedName = () =>
  document.querySelector<HTMLElement>('.service-row.is-selected .service-row-name')
    ?.textContent ?? ''
function rowByName(name: string): HTMLElement {
  const row = rows().find(
    (el) => el.querySelector('.service-row-name')?.textContent === name,
  )
  if (!row) throw new Error(`row not found: ${name}`)
  return row
}

beforeEach(() => {
  document.body.innerHTML = ''
  vi.mocked(killBackgroundService).mockReset()
  vi.mocked(showToast).mockClear()
})

afterEach(() => {
  if (root) act(() => root!.unmount())
  root = null
  document.body.innerHTML = ''
})

it('空列表：列表侧说「暂无后台服务」，终端侧也说清「启动后会出现在这里」，不画底部说明', () => {
  renderView({ sessionId: 's1', services: [] })

  expect(text('.services-list')).toContain('暂无后台服务')
  expect(text('.services-main')).toContain('AI 启动的后台服务会显示在这里')
  expect(document.querySelector('.stub-terminal')).toBeNull()
  expect(document.querySelector('.services-side-foot')).toBeNull()
})

it('布局：终端主区在左、服务列表在右（DOM 顺序与视觉一致，列表是最后的 aside）', () => {
  renderView({ sessionId: 's1', services: [svc()] })

  const view = document.querySelector<HTMLElement>('.services-view')!
  expect([...view.children].map((el) => el.className)).toEqual([
    'services-main',
    'services-side',
  ])
  expect(view.lastElementChild!.tagName).toBe('ASIDE')
})

it('列表行只留速览信息：状态 / 命令 / 时长 / 未读；服务 ID 与进程交给终端头部，不再重复', () => {
  renderView({
    sessionId: 's1',
    services: [
      svc({ id: 'svc_1', name: 'dev', uptime: '2m3s', unreadChars: 42 }),
    ],
  })

  const row = rowByName('dev')
  expect(row.querySelector('.service-status')!.textContent).toBe('运行中')
  expect(row.querySelector('.service-row-cmd')!.textContent).toContain(
    '$ npm run dev',
  )
  expect(row.querySelector('.service-row-meta')!.textContent).toContain('已运行 2m3s')
  expect(row.querySelector('.service-row-unread')!.textContent).toBe('未读输出 42 字符')
  expect(row.textContent).not.toContain('服务 ID')
  expect(row.textContent).not.toContain('进程')
  // 有服务才出现底部说明
  expect(document.querySelector('.services-side-foot')).not.toBeNull()
})

it('行内终止是图标按钮：aria-label / title 说全终止哪个服务', () => {
  renderView({ sessionId: 's1', services: [svc({ id: 'svc_1', name: 'dev' })] })

  const btn = rowByName('dev').querySelector<HTMLButtonElement>('.service-kill-btn')!
  expect(btn.textContent).toBe('■')
  expect(btn.getAttribute('aria-label')).toBe('终止 dev')
  expect(btn.getAttribute('title')).toBe('终止 dev')
})

it('分组：运行中 / 已结束两组，条数挂组头；默认选中第一条运行中的服务', () => {
  renderView({
    sessionId: 's1',
    services: [
      svc({ id: 'svc_1', name: 'dev' }),
      svc({
        id: 'svc_2',
        name: 'build',
        status: 'exited',
        killed: true,
        returnCode: 1,
      }),
    ],
  })

  const groups = [...document.querySelectorAll<HTMLElement>('.services-group-title')]
  expect(groups.map((g) => g.textContent)).toEqual(['运行中1', '已结束1'])
  expect(rows().map((r) => r.querySelector('.service-row-name')!.textContent)).toEqual([
    'dev',
    'build',
  ])
  expect(selectedName()).toBe('dev')
  expect(terminal()).toBe('s1:svc_1')
  // 行内终止只在运行中的那一行出现
  expect(rowByName('dev').querySelector('.service-kill-btn')).not.toBeNull()
  expect(rowByName('build').querySelector('.service-kill-btn')).toBeNull()
  // 退出码挂在已结束那一行的元信息里
  expect(rowByName('build').textContent).toContain('退出码 1')
})

it('点右侧行 = 切换左侧终端（同一时刻只有一行选中）', () => {
  renderView({
    sessionId: 's1',
    services: [
      svc({ id: 'svc_1', name: 'dev' }),
      svc({ id: 'svc_2', name: 'api', cmd: 'npm run api' }),
    ],
  })

  act(() => {
    rowByName('api').click()
  })
  expect(selectedName()).toBe('api')
  expect(terminal()).toBe('s1:svc_2')
  expect(document.querySelectorAll('.service-row.is-selected')).toHaveLength(1)
})

it('本会话视图：范围是「仅本对话」，行上不标归属会话', () => {
  renderView({ sessionId: 's1', services: [svc()] })

  expect(text('.service-scope')).toBe('仅本对话')
  expect(document.querySelector('.service-row-session')).toBeNull()
  expect(terminal()).toBe('s1:svc_1')
  expect(document.querySelector<HTMLElement>('.stub-terminal')!.dataset.sessionLabel).toBe('')
})

it('全局视图（新对话页）：范围是「全部对话」，每行标归属会话，终端 / 终止带行自己的会话 id', () => {
  sessionStore.saveSession(makeSession('s-other', '另一个会话'))
  renderView({
    sessionId: null,
    services: [
      svc({ id: 'svc_9', name: 'worker', sessionId: 's-other' }),
    ],
  })

  expect(text('.service-scope')).toBe('全部对话')
  expect(document.querySelector('.service-row-session')!.textContent).toBe(
    '对话：另一个会话',
  )
  expect(terminal()).toBe('s-other:svc_9')
  expect(document.querySelector<HTMLElement>('.stub-terminal')!.dataset.sessionLabel).toBe(
    '另一个会话',
  )
})

it('行内终止：直接调 Rust（不确认）+ toast + refresh；点终止不切换选中', async () => {
  const refresh = vi.fn(() => Promise.resolve())
  vi.mocked(killBackgroundService).mockResolvedValue(
    svc({ id: 'svc_2', name: 'api', status: 'exited', killed: true, returnCode: null }),
  )
  renderView({
    sessionId: 's1',
    services: [
      svc({ id: 'svc_1', name: 'dev' }),
      svc({ id: 'svc_2', name: 'api' }),
    ],
    refresh,
  })

  await act(async () => {
    rowByName('api').querySelector<HTMLButtonElement>('.service-kill-btn')!.click()
    await Promise.resolve()
    await Promise.resolve()
  })
  await flush()

  expect(killBackgroundService).toHaveBeenCalledWith('s1', 'svc_2')
  expect(showToast).toHaveBeenCalledWith('已终止 api')
  expect(refresh).toHaveBeenCalledTimes(1)
  // 点的是「终止」而不是「切换」：选中仍是原来的 dev
  expect(selectedName()).toBe('dev')
})

it('全局视图的终止打行自己的会话 id（不能拿「当前会话」硬套）', async () => {
  sessionStore.saveSession(makeSession('s-other', '另一个会话'))
  vi.mocked(killBackgroundService).mockResolvedValue(
    svc({ id: 'svc_9', name: 'worker', sessionId: 's-other', status: 'exited' }),
  )
  renderView({
    sessionId: null,
    services: [svc({ id: 'svc_9', name: 'worker', sessionId: 's-other' })],
  })

  await act(async () => {
    rowByName('worker').querySelector<HTMLButtonElement>('.service-kill-btn')!.click()
    await Promise.resolve()
    await Promise.resolve()
  })
  await flush()

  expect(killBackgroundService).toHaveBeenCalledWith('s-other', 'svc_9')
})

it('外部聚焦（打开终端）：nonce 变了才生效；同一份 focus 重渲染不把用户选的行拽回去', () => {
  const services = [
    svc({ id: 'svc_1', name: 'dev' }),
    svc({ id: 'svc_2', name: 'api' }),
  ]
  const focus: ServiceFocusRequest = { sessionId: 's1', serviceId: 'svc_2', nonce: 1 }
  renderView({ sessionId: 's1', services, focus })
  expect(selectedName()).toBe('api')

  // 用户自己点了 dev
  act(() => {
    rowByName('dev').click()
  })
  expect(selectedName()).toBe('dev')

  // 父组件重渲染，focus 还是同一份（nonce 没变）→ 不能把用户拽回 api
  renderView({ sessionId: 's1', services, focus: { ...focus } })
  expect(selectedName()).toBe('dev')

  // 工具卡片再点一次「打开终端」：nonce 变了 → 重新聚焦
  renderView({
    sessionId: 's1',
    services,
    focus: { sessionId: 's1', serviceId: 'svc_2', nonce: 2 },
  })
  expect(selectedName()).toBe('api')
})

it('选中的服务从列表里消失（被 AI 清理）：回落到第一条运行中的服务，不停在空白上', () => {
  const dev = svc({ id: 'svc_1', name: 'dev' })
  const api = svc({ id: 'svc_2', name: 'api' })
  renderView({ sessionId: 's1', services: [dev, api] })

  act(() => {
    rowByName('api').click()
  })
  expect(terminal()).toBe('s1:svc_2')

  renderView({ sessionId: 's1', services: [dev] })
  expect(selectedName()).toBe('dev')
  expect(terminal()).toBe('s1:svc_1')
})

function text(selector: string): string {
  return document.querySelector(selector)?.textContent?.trim() ?? ''
}
