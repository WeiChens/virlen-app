/**
 * 列表派生数据的「结构快照」—— 把 `use-virtual-list` 里原本每帧全量跑的 5 趟派生合并成
 * 1 趟 O(n) **指针**扫描，结构没变时把上一次的结果原样返回（引用相等）。
 *
 * 背景（性能体检 §11.120）：流式期间 `ChatMessages` 每帧 `setMessages([...session.messages])`
 * —— 数组换新引用，**元素对象除尾部那条外全部不变**。而原先这五项都以 `messages` 为依赖，
 * 于是一个 token 一拍就要重跑：
 *
 * | 派生 | 每帧成本（3000 条 / 500 条 user） |
 * |---|---|
 * | `toolResultById` | 新建 3000 项 Map |
 * | `buildRows` | O(n) + 新建全部行对象 |
 * | `buildRowIndexMap` | O(n) 数组 + fill |
 * | `userMessages` | O(n) filter |
 * | `localUserSig` | 把 500 个 user id 拼成一个字符串（每帧新建 ~18KB） |
 *
 * 语义上这些全是「**结构**派生」：正文增长（流式 token）不改变任何一项。
 *
 * ## 三条不变式（改本模块前先读）
 *
 * 1. **结构未变 → 返回上一次的同一份对象**。下游 `useMemo` / `memo` 与虚拟库的 `count`
 *    跟着白嫖；`toolResultsFor` 也因此不再每帧换引用（它的依赖就是 `toolResultById`）。
 * 2. **结构指纹是消息对象的纯函数**，按对象身份缓存在 WeakMap：新消息付一次计算，
 *    之后每帧只付一次指针比较。
 * 3. `role: 'tool' | 'user'` 的消息**对象身份一变就算结构变化**。`toolResultById` 与
 *    `userMessages` 会把这些对象**按引用**交给下游（气泡 memo、`toolResultsFor` 的结果数组），
 *    只比指纹会把旧对象留在缓存里 —— 那是「气泡里显示上一版工具输出 / 旧正文」的经典缺陷。
 *    流式增长的永远是 assistant，所以这条不会把高频路径重新打穿。
 * 4. **消息对象必须不可变**（`updateSessionMessage` 等更新路径都是 `{...msg, ...patch}`）。
 *    指纹按对象身份缓存，就地改 `content` / `toolCalls` / `role` 会让指纹变脏 —— 那时「结构变了」
 *    就检测不出来。要加就地修改，先把本缓存改成按字段版本号失效。
 */
import type { Message } from '@/types'
import {
  messageHasAttachmentBlocks,
  messageHasBody,
} from '@/utils/messageContent'
import { buildRowIndexMap, buildRows, type ListRow } from './rows'

/**
 * 一条消息里「影响行模型 / 锚点」的结构特征（**不含正文**）。
 *
 * 判据来源（改 `rows.ts` 的切行规则时同步看这里）：
 * - `id` —— 行 key（`one` 行的 key 就是消息 id）
 * - `role` —— tool 不占行、`vision_image` 永不渲染、user 是锚点
 * - `toolCallIds` —— 工具段「≥2 次调用才成组」与 `toolResultsFor` 的取值键
 * - `hasBody` —— 带正文的 assistant 会让工具段收口（正文是看得见的边界）
 * - `hasAttachment` —— 带引用 / 图片 / 文件 / 技能块的不并入工具组
 * - `toolCallId` —— tool 结果回填的是哪个调用
 *
 * `messageHasVisibleContent` = `hasBody || hasAttachment`，故不单列。
 */
interface StructureProfile {
  id: string
  role: Message['role']
  /** toolCalls 的 id 序列（`null` = 没有 toolCalls） */
  toolCallIds: string[] | null
  toolCallId: string | null
  hasBody: boolean
  hasAttachment: boolean
}

/** 一组「结构派生」（字段与改造前 `use-virtual-list` 里的同名变量逐一对应） */
export interface ListDerived {
  rows: ListRow[]
  /** 消息下标 → 行下标（长度 = messages.length） */
  rowIndexOfMessage: number[]
  /** toolCallId → 结果消息 */
  toolResultById: Map<string, Message>
  /** 本地已加载的用户消息（按会话顺序） */
  userMessages: Message[]
  /** 本地 user 消息 id 序列的签名（`anchorUsers` 的依赖） */
  localUserSig: string
}

export interface ListDeriver {
  /**
   * 取结构派生。`messages` 换引用但结构没变时返回**上一次的同一份对象**。
   * @param groupTools 是否启用工具组折叠（`settingsState.hideToolCallThink`）
   */
  resolve(messages: Message[], groupTools: boolean): ListDerived
  /** 切会话时调用：不再持有旧会话的消息对象（下次 resolve 走全量重算） */
  reset(): void
}

/**
 * 这些角色的消息对象会被下游**按引用**持有（见不变式 3）：身份一变必须重算。
 * 流式增长的 assistant 不在其中 —— 否则高频路径被重新打穿。
 */
function isIdentitySensitive(message: Message): boolean {
  return message.role === 'tool' || message.role === 'user'
}

/** 两个结构指纹是否等价（只有可能影响行模型 / 锚点的字段） */
function sameProfile(a: StructureProfile, b: StructureProfile): boolean {
  if (a === b) return true
  if (a.id !== b.id || a.role !== b.role) return false
  if (a.hasBody !== b.hasBody || a.hasAttachment !== b.hasAttachment) return false
  if (a.toolCallId !== b.toolCallId) return false
  const x = a.toolCallIds
  const y = b.toolCallIds
  if (x === y) return true
  if (!x || !y || x.length !== y.length) return false
  for (let i = 0; i < x.length; i++) if (x[i] !== y[i]) return false
  return true
}

export function createListDeriver(): ListDeriver {
  /** 消息对象 → 结构指纹（键是弱引用：消息被丢掉时缓存自然回收） */
  const profiles = new WeakMap<Message, StructureProfile>()
  /** 上一次 resolve 的入参（只用来做指针比较，不参与派生） */
  let prevMessages: readonly Message[] | null = null
  let prevProfiles: StructureProfile[] = []
  let prevGroupTools: boolean | null = null
  let cached: ListDerived | null = null

  function profileOf(message: Message): StructureProfile {
    const hit = profiles.get(message)
    if (hit) return hit
    const profile: StructureProfile = {
      id: message.id,
      role: message.role,
      toolCallIds: message.toolCalls?.map((tc) => tc.id) ?? null,
      toolCallId: message.toolCallId ?? null,
      hasBody: messageHasBody(message),
      hasAttachment: messageHasAttachmentBlocks(message.content),
    }
    profiles.set(message, profile)
    return profile
  }

  /** 全量重算（只在结构变化时走：新消息 / 工具结果到达 / 切会话 / 换折叠开关） */
  function compute(messages: Message[], groupTools: boolean): ListDerived {
    const rows = buildRows(messages, groupTools)
    const rowIndexOfMessage = buildRowIndexMap(messages, rows)
    // 一遍扫完两项（改造前是两趟 filter / 循环）
    const toolResultById = new Map<string, Message>()
    const userMessages: Message[] = []
    const userIds: string[] = []
    for (const message of messages) {
      if (message.role === 'tool') {
        if (message.toolCallId) toolResultById.set(message.toolCallId, message)
      } else if (message.role === 'user') {
        userMessages.push(message)
        userIds.push(message.id)
      }
    }
    return {
      rows,
      rowIndexOfMessage,
      toolResultById,
      userMessages,
      localUserSig: userIds.join('\u0001'),
    }
  }

  return {
    resolve(messages, groupTools) {
      const count = messages.length
      const prev = prevMessages
      if (cached && prev && prev.length === count && prevGroupTools === groupTools) {
        let structural = false
        for (let i = 0; i < count; i++) {
          const next = messages[i]
          const before = prev[i]
          // 稳态（流式期间除尾部那条以外全部命中）：一次指针比较
          if (next === before) continue
          const nextProfile = profileOf(next)
          const beforeProfile = prevProfiles[i]
          prevProfiles[i] = nextProfile
          // 见不变式 3：对象身份敏感的角色，换对象就算结构变化
          if (isIdentitySensitive(next) || isIdentitySensitive(before)) {
            structural = true
            break
          }
          if (!sameProfile(beforeProfile, nextProfile)) {
            structural = true
            break
          }
        }
        if (!structural) {
          // 数组换新引用、元素（或指纹）等价：沿用同一份派生
          prevMessages = messages
          return cached
        }
      }
      const derived = compute(messages, groupTools)
      prevMessages = messages
      prevProfiles = messages.map(profileOf)
      prevGroupTools = groupTools
      cached = derived
      return derived
    },

    reset() {
      prevMessages = null
      prevProfiles = []
      prevGroupTools = null
      cached = null
    },
  }
}
