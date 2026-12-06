// 开发用外壳（不在 App 的模块图里，`nsh build` 不会打包它）。
//
// 目的：让桌面骨架的「侧栏换会话 / 搜索 / 分组 / 改名 / 删除」在真窗口之前也有可点的断言。
// 真引擎在无头环境是空库（没有三条会话可点），所以这里用替身引擎喂三条。

import { mount, View } from 'nsh'
import { HostScreen } from '../screens/host'
import { HostStore } from '../state/host'
import type { HostEngine } from 'virlen-nsh-native'

interface FakeSession {
  id: string
  title: string
  createdAt: number
  updatedAt: number
  workspace?: string
  pinned?: boolean
  archived?: boolean
}

const HOUR = 60 * 60 * 1000
const DAY = 24 * HOUR
const NOW = Date.now()

// 三条分别落在「今天 / 更早」：分档判据本身由 `domain/session-group.test.ts` 钉，
// 这里只保证「跨组」这个形态稳定（不依赖跑用例时是几点）。
let sessions: FakeSession[] = [
  { id: 's2', title: '会话二', createdAt: 2, updatedAt: NOW - HOUR, workspace: 'E:\\code\\virlen' },
  // 空会话：工作目录面板要能真的改它（已有消息的会话只给解释 + 「新建对话」）
  { id: 's3', title: '空会话', createdAt: 3, updatedAt: NOW - 2 * HOUR, workspace: 'E:\\code\\virlen' },
  { id: 's1', title: '会话一', createdAt: 1, updatedAt: NOW - 30 * DAY, workspace: 'E:\\notes' },
]

const TEXTS: Record<string, string> = {
  s1: '这是会话一的消息',
  s2: '这是会话二的消息',
}

/** 一条图片引用（形状合法：64 位小写 hex + 扩展名，与 `attachment::parse_ref` 同一套判据）。 */
const IMAGE_REF = `attachment://${'a'.repeat(64)}.png`
/** 16×16 纯红 PNG（真 PNG 字节）：真窗口里一眼能看出图到底画没画出来。 */
const PNG_DATA_URL =
  'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAGUlEQVR42mP4z8DwnxLMMGrAqAGjBgwXAwAwxP4QisZM5QAAAABJRU5ErkJggg=='

/** 会话二的正文：用户 / 助手 / 工具 / 助手，用来在真窗口前看清三类气泡与工具卡。 */
function messagesOf(sessionId: string): unknown[] {
  // 空会话：一条消息都没有（工作目录只在会话开始前可改，见 `host.rs`）
  if (sessionId === 's3') return []
  if (sessionId !== 's2') {
    return [
      { id: 'm-s1', role: 'user', content: TEXTS.s1, timestamp: NOW },
      // 带图的消息：气泡里要真的出一张图（`readAttachment` 给出 data URL 后）
      {
        id: 'img-s1',
        role: 'user',
        content: [
          { type: 'text', text: '这张图是什么' },
          { type: 'image_url', image_url: { url: IMAGE_REF, detail: 'auto' } },
        ],
        timestamp: NOW + 1,
      },
    ]
  }
  return [
    { id: 'u2', role: 'user', content: TEXTS.s2, timestamp: NOW },
    {
      id: 'a2',
      role: 'assistant',
      content: '我先查一下当前时间。',
      toolCalls: [{ id: 'call-1', name: 'get_current_time', input: { timezone: 'Asia/Shanghai' } }],
      timestamp: NOW + 100,
    },
    {
      id: 't2',
      role: 'tool',
      content: '2026-06-12 15:14:42',
      toolCallId: 'call-1',
      timestamp: NOW + 200,
    },
    { id: 'a3', role: 'assistant', content: '现在是 **下午 3:14:42**。', timestamp: NOW + 300 },
    // 改文件的工具卡（diff 展开态）：中间改一行 + 尾部插一行，首尾都还有上下文
    {
      id: 'a4',
      role: 'assistant',
      content: '这一行我改一下。',
      toolCalls: [
        {
          id: 'call-2',
          name: 'edit_file',
          input: {
            path: 'src/agent/loop.rs',
            edits: [
              {
                old_string: 'fn step() {\n    let total = 0;\n    done();\n}',
                new_string: 'fn step() {\n    let mut total = 0;\n    done();\n    retry();\n}',
              },
            ],
            expected_hash: 'ab12cd34ef',
          },
        },
      ],
      timestamp: NOW + 400,
    },
    {
      id: 't3',
      role: 'tool',
      content: '已更新 src/agent/loop.rs（hash10: 9f8e7d6c5b）',
      toolCallId: 'call-2',
      timestamp: NOW + 500,
    },
  ]
}

const summary = (): Record<string, unknown> => ({
  ok: true,
  dbPath: 'x.db',
  demo: false,
  workspace: '/w',
  providerName: 'DeepSeek',
  model: 'm1',
})

/**
 * 压缩回包（`done`）：摘要消息的形状照真引擎（`role:'summary'` + `uiData.compressMode/contextTokens`）。
 *
 * 正文故意写长：用例要能看出「折叠态只给一行预览」（第二行在折叠时不该出现在树上）。
 */
function compressReply(): Record<string, unknown> {
  return {
    ok: true,
    outcome: 'done',
    mode: 'ai',
    beforeText: '90k',
    beforePercent: 45,
    afterText: '12.5k',
    afterPercent: 6,
    omittedChars: 0,
    messageCount: 7,
    elapsedMs: 1200,
    usageText: '3k',
    estimated: false,
    message: {
      id: 'sum-1',
      role: 'summary',
      content: `这是一段很长的压缩摘要：${'细节'.repeat(60)}\n第二行：模型压缩后仍记得的关键决定`,
      timestamp: NOW + 900,
      uiData: { compressMode: 'ai', contextTokens: 12500 },
    },
  }
}

const engine = {
  ready: true,
  onEvent: () => 1,
  removeListener: () => {},
  open: async () =>
    JSON.stringify({
      ok: true,
      dbPath: 'x.db',
      demo: false,
      workspace: '/w',
      providerName: 'DeepSeek',
      model: 'm1',
    }),
  sessions: async () => JSON.stringify({ ok: true, sessions }),
  openSession: async (sessionId: string | null) => {
    const session = sessions.find((item) => item.id === sessionId) ?? sessions[0]
    return JSON.stringify({
      ok: true,
      session,
      messages: messagesOf(session.id),
      working: false,
    })
  },
  send: async () => JSON.stringify({ ok: true }),
  // 图片：落盘与读回都给定值（真落盘由 `host.rs` / core 的单测钉）
  attachImage: async () => JSON.stringify({ ok: true, url: IMAGE_REF }),
  readAttachment: async () => JSON.stringify({ ok: true, dataUrl: PNG_DATA_URL }),
  cancel: () => JSON.stringify({ ok: true }),
  answer: async () => JSON.stringify({ ok: true }),
  importSettings: async () => JSON.stringify({ ok: true, demo: false }),
  models: async () => JSON.stringify({ ok: true, demo: false, current: null, providers: [] }),
  useModel: async () => JSON.stringify({ ok: true, model: 'm1' }),
  renameSession: async (sessionId: string, title: string) => {
    sessions = sessions.map((item) => (item.id === sessionId ? { ...item, title } : item))
    const session = sessions.find((item) => item.id === sessionId)!
    return JSON.stringify({ ...summary(), session })
  },
  // 工作目录：替身不做校验（绝对路径 / 目录存在 / 0 条消息都由 host.rs 的单测钉）
  setWorkspace: async (sessionId: string, workspace: string) => {
    sessions = sessions.map((item) =>
      item.id === sessionId ? { ...item, workspace } : item,
    )
    const session = sessions.find((item) => item.id === sessionId)!
    return JSON.stringify({ ...summary(), session })
  },
  deleteSession: async (sessionId: string) => {
    sessions = sessions.filter((item) => item.id !== sessionId)
    return JSON.stringify(summary())
  },
  updateSessionFlags: async (
    sessionId: string,
    pinned?: boolean | null,
    archived?: boolean | null,
  ) => {    sessions = sessions.map((item) =>
      item.id === sessionId
        ? {
            ...item,
            ...(pinned === null || pinned === undefined ? {} : { pinned }),
            ...(archived === null || archived === undefined ? {} : { archived }),
          }
        : item,
    )
    const session = sessions.find((item) => item.id === sessionId)!
    return JSON.stringify({ ...summary(), session })
  },
  // 检索：真引擎查的是库，替身给定三条固定命中（跨两个会话，工具那条在第二页），
  // UI 要钉的是「范围 / 角色切了没切、翻页是不是追加、点一条会去哪儿」，不是它怎么命中。
  searchMessages: async (query: string, sessionId?: string, role?: string, cursor?: string) => {
    const all = [
      {
        id: 'u2',
        sessionId: 's2',
        role: 'user',
        // 首条不带后缀：老用例按「精确等于 `命中：时间`」点它（`text:` 选择器按文本取）
        text: `命中：${query}`,
        timestamp: NOW,
        sessionTitle: '会话二',
        workspace: 'E:\\code\\virlen',
      },
      {
        id: 'm-s1',
        sessionId: 's1',
        role: 'assistant',
        text: `命中：${query}（会话一）`,
        timestamp: NOW - 30 * DAY,
        sessionTitle: '会话一',
        workspace: 'E:\\notes',
      },
      {
        id: 't-s1',
        sessionId: 's1',
        role: 'tool',
        text: `命中：${query}（工具）`,
        timestamp: NOW - 30 * DAY - 1,
        sessionTitle: '会话一',
        workspace: 'E:\\notes',
        toolName: 'read_file',
      },
    ]
      .filter((hit) => !sessionId || hit.sessionId === sessionId)
      .filter((hit) => !role || hit.role === role)
    // 一页两条：带游标才是第二页（真引擎是 keyset，这里只要回包形状一致）
    const items = cursor ? all.slice(2) : all.slice(0, 2)
    const hasMore = !cursor && all.length > 2
    return JSON.stringify({
      ok: true,
      items,
      hasMore,
      nextCursor: hasMore ? { timestamp: items[items.length - 1].timestamp, rowid: 2 } : null,
    })
  },
  // 压缩：占用固定给 45%（值得压）；结果恒为 `done`（真引擎的三种 outcome 由 host.rs 单测钉）
  context: async (sessionId: string) =>
    JSON.stringify({
      ok: true,
      sessionId,
      tokens: 90_000,
      tokensText: '90k',
      windowTokens: 200_000,
      windowText: '200k',
      percent: 45,
      canCompress: true,
      reason: null,
      mode: 'ai',
    }),
  compress: async () => JSON.stringify(compressReply()),
  cancelCompress: () => JSON.stringify({ ok: true, cancelled: true }),
} as unknown as HostEngine

const store = new HostStore({ engine })
void store.open()

function Harness() {
  return (
    <View class="flex-1">
      <HostScreen store={store} onOpenConnect={() => {}} onOpenDiagnostics={() => {}} />
    </View>
  )
}

mount(() => <Harness />)
