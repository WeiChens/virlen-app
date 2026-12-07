// 开发用外壳（不在 App 的模块图里，`nsh build` 不会打包它）。
//
// 目的：让桌面骨架的「侧栏换会话 / 搜索 / 分组 / 改名 / 删除」在真窗口之前也有可点的断言。
// 真引擎在无头环境是空库（没有三条会话可点），所以这里用替身引擎喂三条。

import { Storage, mount, View } from 'nsh'
import { HostScreen } from '../screens/host'
import type { NotificationSink } from '../screens/host/notifier'
import { HostStore } from '../state/host'
import { installScrollbarTheme } from '../ui/scrollbar'
import type { HostEngine } from 'virlen-nsh-native'

// 与 `App.tsx` 同一套全局外观：滚动条主题是进程级的，不装的话截图里看到的是平台默认粗灰条
installScrollbarTheme()

interface FakeSession {
  id: string
  title: string
  createdAt: number
  updatedAt: number
  workspace?: string
  pinned?: boolean
  archived?: boolean
}

const DAY = 24 * 60 * 60 * 1000
/**
 * 夹具的「现在」：**当天零点过一分**，不用 `Date.now()`。
 *
 * 原先是「现在减 1 小时」，凌晨跑用例时会落进「昨天」——分组标题的断言就成了
 * 按墙上时钟才失败的假红（已撞上一次）。钉在当天开头既保证落在「今天」这一档，
 * 也不会差出一个未来时间（最坏差几十秒）。
 */
const TODAY_START = new Date(new Date().setHours(0, 0, 0, 0)).getTime()
const NOW = TODAY_START + 60_000

// 三条分别落在「今天 / 更早」：分档判据本身由 `domain/session-group.test.ts` 钉，
// 这里只保证「跨组」这个形态稳定（不依赖跑用例时是几点）。
let sessions: FakeSession[] = [
  { id: 's2', title: '会话二', createdAt: 2, updatedAt: NOW, workspace: 'E:\\code\\virlen' },
  // 空会话：工作目录面板要能真的改它（已有消息的会话只给解释 + 「新建对话」）
  { id: 's3', title: '空会话', createdAt: 3, updatedAt: TODAY_START, workspace: 'E:\\code\\virlen' },
  // 超长正文：只有一条用户消息 —— 折叠判据要一条超过 0.7 × 窗高的正文，
  // 且不能挤在会话二里（那边一堆用例靠「这是会话二的消息」在屏上）
  { id: 's4', title: '长消息会话', createdAt: 4, updatedAt: NOW, workspace: 'E:\\logs' },
  { id: 's1', title: '会话一', createdAt: 1, updatedAt: NOW - 30 * DAY, workspace: 'E:\\notes' },
]

const TEXTS: Record<string, string> = {
  s1: '这是会话一的消息',
  s2: '这是会话二的消息',
}

/** 「转移到新对话」造出来的会话 → 它的消息（真引擎落库，见 `host.rs::transfer_summary`）。 */
const transferredMessages = new Map<string, unknown[]>()
let transferSeq = 0

/** 一条图片引用（形状合法：64 位小写 hex + 扩展名，与 `attachment::parse_ref` 同一套判据）。 */
const IMAGE_REF = `attachment://${'a'.repeat(64)}.png`
/** 16×16 纯红 PNG（真 PNG 字节）：真窗口里一眼能看出图到底画没画出来。 */
const PNG_DATA_URL =
  'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAGUlEQVR42mP4z8DwnxLMMGrAqAGjBgwXAwAwxP4QisZM5QAAAABJRU5ErkJggg=='

/** 会话二的正文：用户 / 助手 / 工具 / 助手，用来在真窗口前看清三类气泡与工具卡。 */
function messagesOf(sessionId: string): unknown[] {
  // 「转移到新对话」造出来的会话：替身的库里没有它们，单独记一份
  const moved = transferredMessages.get(sessionId)
  if (moved) return moved
  // 空会话：一条消息都没有（工作目录只在会话开始前可改，见 `host.rs`）
  if (sessionId === 's3') return []
  // 超长用户消息：200 行 × 22pt 行高 ≈ 4400pt，远过 0.7 × 800 = 560 的折叠线
  if (sessionId === 's4') {
    const long = Array.from(
      { length: 200 },
      (_, i) => `第 ${i + 1} 行：这是一条超长用户消息的正文，用来量折叠。`,
    ).join('\n')
    return [{ id: 'u4-long', role: 'user', content: long, timestamp: NOW }]
  }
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
      // 失败的工具调用：状态点是**方**的（不只是变色，形状也变）—— 14 篇 DoD 额外检查里的那条
      { id: 't-err-s1', role: 'tool', content: '命令失败：exit 1', timestamp: NOW + 2, isError: true },
      // 崩在轮次中途的那条（`ui_data.interrupted` = `repair_tail` 修过，`streaming` 还没清）：
      // 「已中断」小标要常显、而且不能当成还在流式（见 11 篇 §6 状态 ④）
      {
        id: 'a-s1-interrupted',
        role: 'assistant',
        content: '我把文件读到一半，进程就退出了。',
        timestamp: NOW + 3,
        streaming: true,
        uiData: { interrupted: true },
      },
    ]
  }
  return [
    { id: 'u2', role: 'user', content: TEXTS.s2, timestamp: NOW },
    {
      id: 'a2',
      role: 'assistant',
      content: '我先查一下当前时间。',
      // 思考类模型：只有思考没有正文时也必须占一行（否则界面看着像卡死）
      reasoningContent: '先看一下时间。\n再决定要不要改文件。',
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
    // 清单工具（14 §6 第一条）：展开就是一张勾选清单
    {
      id: 'a6',
      role: 'assistant',
      content: '按三步改：',
      toolCalls: [
        {
          id: 'call-3',
          name: 'todo_write',
          input: {
            todos: [
              { content: '读一遍 loop.rs 的循环体', status: 'completed' },
              { content: '把 total 改成可变并重试', status: 'in_progress' },
              { content: '跑一次 cargo test', status: 'pending' },
            ],
          },
        },
      ],
      timestamp: NOW + 550,
    },
    {
      id: 't4',
      role: 'tool',
      content: '已更新 3 项任务',
      toolCallId: 'call-3',
      timestamp: NOW + 560,
    },
    // Markdown 排版样例（13 篇）：代码块 / 行内代码 / 引用 / 表格 / 列表 / 分隔线。
    // 这些在真窗口一直没被看过 —— `TextView` 的 `styles.*` 落不到宿主视图上，只能看图。
    {
      id: 'a5',
      role: 'assistant',
      content: [
        '改完了，思路是**先读再写**：',
        '',
        '```rust',
        'fn step() -> Result<()> {',
        '    let mut sum = 0;',
        '    for item in items.iter() {',
        '        sum += item.cost();',
        '    }',
        '    Ok(())',
        '}',
        '```',
        '',
        '> 注意 `sum` 改成可变，否则编译不过。',
        '',
        '| 项 | 值 |',
        '| --- | --- |',
        '| 行数 | 8 |',
        '| 改动 | 2 处 |',
        '',
        '- 先读 `loop.rs`',
        '- 再改两行',
        '',
        '---',
        '',
        '完事。',
        // 单个换行的段落（桌面端 `white-space: pre-wrap` 会真的换行；框架会并成空格）：
        // 真机图里要能看出这是两行，无头里看 `texts()` 是不是带 `\n`（见 13 篇 §9 第 12 条）
        '顺手把 clippy 也跑一遍。',
      ].join('\n'),
      timestamp: NOW + 600,
    },
    // 带 ANSI 的命令输出（B9）：真窗口里要看出颜色（粗体黄 / 绿 / 红）；
    // 无头里能钉的是「转义不露头」与「`\r` 重画只留最后一次」。行尾故意带两段进度。
    // 位置在 `a4` 之前：这一组不能当最后一条助手正文（通知正文取的就是那一条）。
    {
      id: 'a7',
      role: 'assistant',
      content: '跑一下 clippy：',
      toolCalls: [
        { id: 'call-4', name: 'execute_command', input: { command: 'cargo clippy --all-targets' } },
      ],
      timestamp: NOW + 350,
    },
    {
      id: 't5',
      role: 'tool',
      content:
        '\x1b[1m\x1b[33mwarning\x1b[0m: unused variable: `total`\n' +
        '  \x1b[34m-->\x1b[0m src/agent/loop.rs:12:9\n' +
        '\x1b[32m   Compiling\x1b[0m virlen-core v0.1.0\n' +
        '   10%\r  100%\n' +
        '\x1b[31merror\x1b[0m: could not compile `virlen-core`',
      toolCallId: 'call-4',
      timestamp: NOW + 360,
    },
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
                // 夹具故意叫 `total`（与上面那条 Markdown 样例的 `sum` 不同名）：
                // 「展开后不再摊入参 JSON」那条用例靠它区分「diff 里的增行」与「样例正文」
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
  dataDir: 'C:\\Users\\x\\AppData\\Roaming\\JianWeichen.virlen',
  shared: true,
  demo: false,
  workspace: '/w',
  providerName: 'DeepSeek',
  model: 'm1',
})

/**
 * 设置快照（与 `host_settings::snapshot` 同形）：`saveSettings` 把改动合并进来，
 * 界面就能看到「存完之后按引擎回来的值重置」。
 */
let hostSettings: Record<string, unknown> = {
  dataDir: 'C:\\Users\\x\\AppData\\Roaming\\JianWeichen.virlen',
  shared: true,
  desktopRunning: false,
  running: false,
  sandboxMode: 'on',
  allowEnvPrompt: true,
  permissions: [
    { name: 'terminal.normal.execute', decision: 'allow', default: 'allow' },
    { name: 'terminal.install.execute', decision: 'ask', default: 'ask' },
    { name: 'terminal.dangerous.execute', decision: 'ask', default: 'ask' },
    { name: 'script.execute', decision: 'ask', default: 'ask' },
    { name: 'terminal.background.execute', decision: 'ask', default: 'ask' },
    { name: 'sandbox.command.execute', decision: 'ask', default: 'ask' },
    { name: 'sandbox.script.execute', decision: 'ask', default: 'ask' },
  ],
  maxTokens: 8192,
  maxIterations: 5,
  maxToolRounds: 30,
  contextWindowTokens: 200_000,
  modelRequestRetryCount: 3,
  defaultWorkspace: '',
  imageMaxDimension: 1568,
  imageConvertFormat: 'jpeg',
  imageVisionAnalyzeOptimize: true,
  memoryEnabled: true,
  memoryNormalTopK: 20,
  memoryRedistillEnabled: true,
  theme: 'system',
  language: 'zh-CN',
  accentColor: '',
  fontSize: 'medium',
  hideToolCallThink: true,
  contextAutoCompress: false,
  contextAutoCompressThreshold: 100,
  notifyOnComplete: true,
  quickInputTemplates: [{ id: 'q1', text: '看看今天的新闻' }],
  sandboxRuleCount: 2,
  sandboxIgnoreRules: [
    {
      id: 'r1',
      name: '包管理器',
      enabled: true,
      kind: 'text',
      textMode: 'prefix',
      pattern: 'npm install',
      caseSensitive: false,
    },
    {
      id: 'r2',
      name: '回车确认',
      enabled: false,
      kind: 'regex',
      textMode: 'exact',
      pattern: '^yes$',
      caseSensitive: false,
    },
  ],
  searchProviderCount: 1,
  searchProviderReady: true,
  searchProviderName: 'Tavily',
  searchProviders: [
    {
      id: 's1',
      name: 'Tavily',
      type: 'tavily',
      enabled: true,
      baseUrl: '',
      hasKey: true,
      keyHint: '3456',
    },
  ],
  defaultSearchProviderId: 's1',
}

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

/** 引擎推事件的出口：替身自己攒 listener（`send` 里按内容推一条，见下）。 */
let eventListeners: Array<(line: string) => void> = []
const emit = (line: unknown): void => {
  const text = JSON.stringify(line)
  for (const listener of eventListeners) listener(text)
}

/**
 * 通知出口替身：写进 app storage（用例用 `app.storage()` 读回来）。
 *
 * 无头里 `Notifications` 恒为 `unavailable`、`show()` 恒 `false`（实测，见 08 §8.24），
 * 不换掉这个出口就什么都观察不到。
 */
async function logNotification(entry: Record<string, unknown>): Promise<void> {
  const raw = await Storage.getItem('notify-log')
  const list = raw ? (JSON.parse(raw) as unknown[]) : []
  list.push(entry)
  await Storage.setItem('notify-log', JSON.stringify(list))
}

const notifications: NotificationSink = {
  ensure: async () => {},
  show: async (options) => {
    await logNotification({ kind: 'show', ...options })
    return true
  },
  close: async (id) => {
    await logNotification({ kind: 'close', id })
  },
  // 点通知在页面里的接线很薄（`sessionOf` 由 HostNotifier 的单测钉），这里没有「真的点一下」的入口
  onPress: () => () => {},
}

/**
 * 工作区文件树的夹具（侧栏 B10 / 19 D1）。
 *
 * 四种状态各给一条：能展开的目录（`src` → `src/dev`）、空目录（`docs`）、
 * 读不到的目录（`broken` 不在表里 → 回 `ok:false`）、文件（按扩展名出图标）。
 * 真列盘的排序 / `..` / 错误文案由 `host.rs` 的单测钉，这里只管「点了会发生什么」。
 */
const FILE_TREE: Record<string, { name: string; isDir: boolean; size: number }[]> = {
  '': [
    { name: 'src', isDir: true, size: 0 },
    { name: 'docs', isDir: true, size: 0 },
    { name: 'broken', isDir: true, size: 0 },
    { name: 'README.md', isDir: false, size: 1024 },
    { name: 'package.json', isDir: false, size: 320 },
  ],
  src: [
    { name: 'dev', isDir: true, size: 0 },
    { name: 'ui', isDir: true, size: 0 },
    { name: 'app.tsx', isDir: false, size: 2048 },
  ],
  'src/dev': [{ name: 'shots.test.tsx', isDir: false, size: 900 }],
  'src/ui': [{ name: 'tokens.ts', isDir: false, size: 512 }],
  docs: [],
}

const engine = {
  ready: true,
  onEvent: (listener: (line: string) => void) => {
    eventListeners.push(listener)
    return eventListeners.length
  },
  removeListener: () => {},
  open: async () =>
    JSON.stringify({
      ok: true,
      dbPath: 'x.db',
      dataDir: 'C:\\Users\\x\\AppData\\Roaming\\JianWeichen.virlen',
      shared: true,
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
  /**
   * 发一条：替身把「这一轮怎么结束」脚本化 —— 正文带「审批」/「提问」就推一张待应答的卡，
   * 否则推一轮结束。通知与交互卡用例要的就是这三条事件（真引擎的同类行为由 `host.rs` 钉）。
   */
  send: async (sessionId: string, text: string) => {
    setTimeout(() => {
      if (text.includes('审批')) {
        emit({
          kind: 'raw',
          name: 'agent:user-interaction-request',
          payload: {
            requestId: 'ask-1',
            sessionId,
            // 引擎真实的交互类型与载荷形状（见 `native_tools/execute/execute_command.rs`）
            type: 'confirm_command_native',
            data: {
              permName: 'terminal.normal.execute',
              title: '执行命令',
              subTitle: '写一个文件',
              desc: 'echo hi > a.txt',
              hint: '相对安全',
              risk: 'safe',
              toolCallId: 'call-2',
            },
          },
        })
        return
      }
      if (text.includes('提问')) {
        emit({
          kind: 'raw',
          name: 'agent:user-interaction-request',
          payload: {
            requestId: 'ask-2',
            sessionId,
            type: 'user_choice',
            data: { question: '选哪个方案？', options: ['方案 A', '方案 B'], multi: false },
          },
        })
        return
      }
      if (text.includes('排队')) {
        // 不推 run-end：模拟「这一轮还在跑」，用例看的是排队的界面
        return
      }
      if (text.includes('流式')) {
        // 一轮流的慢镜头：引擎真实节奏是 ~33ms 一帧、每帧只带增量
        //（`contentDelta` / `reasoningDelta`），这里拉成三拍以便用例在中间态断言。
        // **不推 run-end**：本替身的「库」里没有这条消息，`finishRun` 会按库重拉把它抹掉──
        // 几帧是否真的上了屏由这条用例验，收口（库为权威）由 `host.test.ts` 的真引擎用例验。
        const id = 'a-stream'
        const patch = (value: Record<string, unknown>): void => {
          emit({
            kind: 'event',
            sessionId,
            event: { type: 'assistant_message_updated', data: { messageId: id, patch: value } },
          })
        }
        emit({
          kind: 'event',
          sessionId,
          event: {
            type: 'assistant_message_created',
            data: { message: { id, role: 'assistant', content: '', timestamp: NOW, streaming: true } },
          },
        })
        patch({ reasoningDelta: '先读一下这段日志。', streaming: true })
        setTimeout(() => {
          patch({ reasoningDelta: '\n再确认崩溃点位置。', streaming: true })
        }, 700)
        setTimeout(() => {
          patch({ reasoningDelta: '', reasoningElapsedMs: 1200, streaming: true })
          patch({ contentDelta: '结论：', streaming: true })
        }, 1700)
        setTimeout(() => {
          patch({ contentDelta: '是超时重试把连接占满了。', streaming: true })
        }, 2700)
        return JSON.stringify({ ok: true })
      }
      emit({ kind: 'run-end', sessionId })
    }, 0)
    return JSON.stringify({ ok: true })
  },
  // 图片：落盘与读回都给定值（真落盘由 `host.rs` / core 的单测钉）
  attachImage: async () => JSON.stringify({ ok: true, url: IMAGE_REF }),
  readAttachment: async () => JSON.stringify({ ok: true, dataUrl: PNG_DATA_URL }),
  // 文件树：按夹具回包（`_sessionId` 不用：夹具不分会话）
  listFiles: async (_sessionId: string, path: string) => {
    const entries = FILE_TREE[path]
    if (!entries) return JSON.stringify({ ok: false, error: `目录不存在：/${path}` })
    return JSON.stringify({ ok: true, relPath: path, absPath: `/w/${path}`, entries })
  },
  cancel: () => JSON.stringify({ ok: true }),
  answer: async () => JSON.stringify({ ok: true }),
  importSettings: async () => JSON.stringify({ ok: true, demo: false }),
  models: async () => JSON.stringify({ ok: true, demo: false, current: null, providers: [] }),
  // 设置抽屉的「模型服务」组要这两条：替身只给空清单（表单与真实保存由 host-providers-harness 钉）
  providers: async () => JSON.stringify({ ok: true, providers: [] }),
  // 目录是**同步**回包（store 不 await 它），写成 async 会被当成坏回包
  providerCatalog: () => JSON.stringify({ ok: true, types: [], templates: [] }),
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
  // 压缩：三个会话给**三档**占用（s2 45% / s3 62% / s1 85%）—— 占用环的三档颜色都要能在真机上看到；
  // 面板用例继续用会话二，所以那一档仍是 45%。结果恒为 `done`（真引擎的三种 outcome 由 host.rs 单测钉）
  context: async (sessionId: string) => {
    const percent = sessionId === 's1' ? 85 : sessionId === 's3' ? 62 : 45
    const used = (200_000 * percent) / 100
    return JSON.stringify({
      ok: true,
      sessionId,
      tokens: used,
      tokensText: `${used / 1000}k`,
      windowTokens: 200_000,
      windowText: '200k',
      percent,
      canCompress: true,
      reason: null,
      mode: 'ai',
    })
  },
  compress: async () => JSON.stringify(compressReply()),
  /**
   * 转移到新对话：替身搬的是**最近一次压缩产物的形状**；真引擎按 id 从库里取
   * （`host.rs::transfer_summary`，包括「找不到就报错」那几条）。
   */
  transferSummary: async (sessionId: string, messageId: string) => {
    const source = sessions.find((item) => item.id === sessionId)
    if (!source) return JSON.stringify({ ok: false, error: '会话不存在（可能已被删除）' })
    if (messageId !== 'sum-1') {
      return JSON.stringify({ ok: false, error: '找不到这条摘要' })
    }
    transferSeq += 1
    const session: FakeSession = {
      ...source,
      id: `s-tr-${transferSeq}`,
      updatedAt: NOW,
      pinned: false,
      archived: false,
    }
    const copied = compressReply().message as Record<string, unknown>
    transferredMessages.set(session.id, [{ ...copied, id: `sum-tr-${transferSeq}` }])
    sessions = [session, ...sessions]
    return JSON.stringify({ ...summary(), session })
  },
  cancelCompress: () => JSON.stringify({ ok: true, cancelled: true }),
  // 设置：快照 / 写入（默认值、夹取、白名单都由 `host_settings.rs` 的单测钉）
  settings: async () => JSON.stringify({ ok: true, settings: hostSettings }),
  saveSettings: async (patch: string) => {
    const object = JSON.parse(patch) as Record<string, unknown>
    const nextPermissions = object.permissions as Record<string, string> | undefined
    delete object.permissions
    if (nextPermissions) {
      const list = hostSettings.permissions as { name: string; decision: string }[]
      hostSettings.permissions = list.map((item) =>
        nextPermissions[item.name] ? { ...item, decision: nextPermissions[item.name] } : item,
      )
    }
    hostSettings = { ...hostSettings, ...object }
    return JSON.stringify({ ...summary(), settings: hostSettings })
  },
  // 存储：数字固定（真实统计与维护动作用 `host.rs` + core 的单测钉，这里只验界面接线）
  dbStats: async () =>
    JSON.stringify({
      ok: true,
      stats: {
        dbBytes: 2 * 1024 * 1024,
        walBytes: 1024 * 1024,
        shmBytes: 32 * 1024,
        pageBytes: 2 * 1024 * 1024,
        pageSize: 4096,
        pageCount: 512,
        freelistPages: 10,
        autoVacuum: 0,
        journalSizeLimit: -1,
        sessionCount: 2,
        messageCount: 4,
        attachmentsBytes: 256 * 1024,
        attachmentsFiles: 1,
      },
    }),
  dbCheckpoint: async () =>
    JSON.stringify({ ok: true, result: { busy: false, beforeBytes: 3_145_728, afterBytes: 2_097_152 } }),
  dbMaintain: async () =>
    JSON.stringify({
      ok: true,
      result: {
        checkpoint: { busy: false, beforeBytes: 2_097_152, afterBytes: 2_097_152 },
        vacuumMs: 12,
        before: { dbBytes: 2 * 1024 * 1024, walBytes: 0, shmBytes: 32 * 1024 },
        after: {
          dbBytes: 1.5 * 1024 * 1024,
          walBytes: 0,
          shmBytes: 32 * 1024,
          pageBytes: 1.5 * 1024 * 1024,
          pageSize: 4096,
          pageCount: 384,
          freelistPages: 0,
          autoVacuum: 2,
          journalSizeLimit: -1,
          sessionCount: 2,
          messageCount: 4,
          attachmentsBytes: 256 * 1024,
          attachmentsFiles: 1,
        },
      },
    }),
  attachmentsGc: async () =>
    JSON.stringify({ ok: true, result: { removed: 1, removedParts: 0, freedBytes: 51_200, kept: 1 } }),
} as unknown as HostEngine

const store = new HostStore({ engine })
void store.open()

function Harness() {
  return (
    <View class="flex-1">
      <HostScreen
        store={store}
        notifications={notifications}
        // 「窗口在后台」：通知的两条用例只能这么验（真机跑时窗口有焦点，`focusedWindow()`
        // 回非 null，nsh 又没有窗口级 `blur()` 能让它失焦）。
        foreground={() => false}
      />
    </View>
  )
}

mount(() => <Harness />)
