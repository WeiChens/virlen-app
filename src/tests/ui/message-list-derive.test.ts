// @vitest-environment node
/**
 * 列表「结构派生」的用例（`message-list/derive.ts`）。
 *
 * 守两件相反的事，缺一层就会静默坏掉：
 * 1. **该省的**：流式期间 `messages` 每帧换引用（元素对象除尾部那条外全部不变），派生必须
 *    返回**同一份对象** —— 否则一个 token 一拍就把 Map / 行模型 / 行下标 / 签名全量重算
 *    （§11.120 的原始缺陷）。
 * 2. **该算的**：结构真的变了（新增消息 / 正文从空到非空影响工具段收口 / tool·user 消息对象
 *    被替换）必须重算 —— 为了省而漏算的典型症状是「工具组该收起还展开」或「气泡里显示上
 *    一版工具输出」。
 *
 * ⚠️ 用例里 `head` 必须**同一份对象**复用：真实链路（`setMessages([...session.messages])`）
 * 只是数组换新引用，元素对象除被 patch 的那条外不变。每条消息都新建对象的话，`user` / `tool`
 * 的「对象身份敏感」规则（见 derive.ts 不变式 3）会先把一切判成结构变化。
 */
import { describe, expect, it } from 'vitest'
import type { Message, MessageContent, ToolUseContent } from '@/types'
import { createListDeriver } from '@/ui/pages/chat/components/message/message-list/derive'

const tc = (id: string, name = 'read_file'): ToolUseContent => ({
  type: 'tool_use',
  id,
  name,
  input: {},
})

const assistant = (
  id: string,
  toolCalls: ToolUseContent[] | undefined,
  content: MessageContent = '',
): Message => ({ id, role: 'assistant', content, toolCalls, timestamp: 0 })

const user = (id: string, text: string): Message => ({
  id,
  role: 'user',
  content: text,
  timestamp: 0,
})

const toolResult = (id: string, toolCallId: string, text: string): Message => ({
  id,
  role: 'tool',
  content: text,
  toolCallId,
  timestamp: 0,
})

/** 一段「一条提问 + 两条并行工具调用」的会话骨架（≥2 次调用才会成组） */
const head = (): Message[] => [
  user('u1', '跑两个工具'),
  assistant('a1', [tc('t1'), tc('t2')]),
  toolResult('r1', 't1', '结果一'),
  toolResult('r2', 't2', '结果二'),
]

describe('createListDeriver：结构未变时复用同一份派生', () => {
  it('尾部 assistant 正文增长（数组 / 尾部对象换新）→ 返回同一份对象', () => {
    const deriver = createListDeriver()
    const base = head()
    // 第一帧已经有正文（从空壳到首个 token 的那一次是结构变化：`hasBody` 翻转 →
    // 前一个工具段不再算尾段，见下面 tail 收口的用例）
    const first = deriver.resolve([...base, assistant('a2', undefined, '你')], true)

    // 流式的典型形态：数组换新，只有尾部那条换了对象（正文变长）
    const second = deriver.resolve([...base, assistant('a2', undefined, '你好')], true)
    expect(second).toBe(first)

    const third = deriver.resolve([...base, assistant('a2', undefined, '你好，世界')], true)
    expect(third).toBe(first)
    // 行模型 / 行下标 / 结果表 / 用户消息都是同一份
    expect(third.rows).toBe(first.rows)
    expect(third.rowIndexOfMessage).toBe(first.rowIndexOfMessage)
    expect(third.toolResultById).toBe(first.toolResultById)
    expect(third.userMessages).toBe(first.userMessages)
    expect(third.localUserSig).toBe('u1')
  })

  it('数组换引用但元素完全相同（同步回 UI / 撤回前插）→ 返回同一份对象', () => {
    const deriver = createListDeriver()
    const messages = head()
    const first = deriver.resolve(messages, true)
    expect(deriver.resolve([...messages], true)).toBe(first)
    expect(deriver.resolve([...messages], true)).toBe(first)
  })

  it('空会话连续 resolve → 同一份对象', () => {
    const deriver = createListDeriver()
    const first = deriver.resolve([], true)
    expect(first.rows).toEqual([])
    expect(deriver.resolve([], true)).toBe(first)
  })
})

describe('createListDeriver：结构变了必须重算', () => {
  it('追加一条消息 → 新派生，行数 +1', () => {
    const deriver = createListDeriver()
    const messages = head()
    const first = deriver.resolve(messages, true)
    const second = deriver.resolve([...messages, assistant('a2', undefined, '好了')], true)
    expect(second).not.toBe(first)
    expect(second.rows.length).toBe(first.rows.length + 1)
    expect(second.rowIndexOfMessage.length).toBe(5)
  })

  it('尾部正文从空到非空 → 前面的工具段不再算尾段（tail 收口）', () => {
    const deriver = createListDeriver()
    const base = head()
    // 空壳 assistant：后面没有可见内容 → 工具段是「尾段」（默认展开）
    const openEnded = deriver.resolve([...base, assistant('a2', undefined, '')], true)
    expect(openEnded.rows[1]).toMatchObject({ kind: 'tools', tail: true })

    // 来了正文：同样是 5 条消息、只换了尾部那条，但结构真的变了
    const answered = deriver.resolve([...base, assistant('a2', undefined, '看完了')], true)
    expect(answered).not.toBe(openEnded)
    expect(answered.rows[1]).toMatchObject({ kind: 'tools', tail: false })
  })

  it('toolCalls 的 id 序列变化（条数不变）也算结构变化', () => {
    const deriver = createListDeriver()
    const messages = head()
    const first = deriver.resolve(messages, true)
    const second = deriver.resolve(
      [
        messages[0],
        assistant('a1', [tc('t1'), tc('t3')]),
        messages[2],
        messages[3],
      ],
      true,
    )
    expect(second).not.toBe(first)
  })

  it('切换「工具组折叠」开关 → 重算成新的行模型', () => {
    const deriver = createListDeriver()
    const messages = head()
    const grouped = deriver.resolve(messages, true)
    const flat = deriver.resolve(messages, false)
    expect(flat).not.toBe(grouped)
    // 关掉折叠：tool 结果也各占一行（4 条消息 = 4 行）
    expect(flat.rows.length).toBe(4)
    expect(grouped.rows.length).toBe(2)
  })

  it('reset 之后重新 resolve → 走全量重算（不返回旧对象）', () => {
    const deriver = createListDeriver()
    const messages = head()
    const first = deriver.resolve(messages, true)
    deriver.reset()
    const second = deriver.resolve(messages, true)
    expect(second).not.toBe(first)
    expect(second.rows).toEqual(first.rows)
  })
})

describe('createListDeriver：按引用交给下游的对象，被换掉后不许留在缓存里', () => {
  it('tool 结果消息对象被替换（同 id / 同 toolCallId）→ toolResultById 指向新对象', () => {
    const deriver = createListDeriver()
    const messages = head()
    const first = deriver.resolve(messages, true)
    expect(first.toolResultById.get('t1')).toBe(messages[2])

    // `addSessionMessage` 命中同 id 的 tool 消息时就是这样「换对象」的
    const replaced = [messages[0], messages[1], toolResult('r1', 't1', '结果一（补全）'), messages[3]]
    const second = deriver.resolve(replaced, true)
    expect(second).not.toBe(first)
    expect(second.toolResultById.get('t1')).toBe(replaced[2])
    expect(second.toolResultById.get('t1')?.content).toBe('结果一（补全）')
  })

  it('user 消息对象被替换（同 id）→ userMessages 指向新对象', () => {
    const deriver = createListDeriver()
    const messages = head()
    const first = deriver.resolve(messages, true)
    expect(first.userMessages[0]).toBe(messages[0])

    const edited: Message[] = [user('u1', '跑两个工具（改）'), ...messages.slice(1)]
    const second = deriver.resolve(edited, true)
    expect(second).not.toBe(first)
    expect(second.userMessages[0]).toBe(edited[0])
    expect(second.userMessages[0].content).toBe('跑两个工具（改）')
  })
})
