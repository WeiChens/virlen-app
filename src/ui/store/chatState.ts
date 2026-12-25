import RuntimeState from '@/utils/runtimeState'
import { defaultAutoContinue, type AutoContinueConfig } from '@/domain/chat/auto-continue'
export interface ModelInfo {
  providerConfigId: string
  modelId: string
}
export interface ChatStore {
  currentSessionId: string | null
  loading: boolean
  /** 工作状态描述文本（如"视觉分析中"、"正在工作中"），空字符串表示不显示 */
  loadingText: string
  error: string | null
  sidebarOpen: boolean
  selectModel: ModelInfo | null
  /** 无会话时选中的推理强度（创建会话时写入会话参数） */
  selectReasoningEffort: string
  /** 无会话时的 Agent ID */
  selectedAgentId: string
  /**
   * 无会话（新对话页）时攒下的自动继续配置：发第一条消息建会话时写进 `Session.autoContinue`
   * （与 `selectReasoningEffort` 同路），用后即复位成默认 —— 开着自动继续 = AI 可自动批准授权，
   * 不能让下一次「新对话」在用户没重新看的情况下沿用。
   */
  selectAutoContinue: AutoContinueConfig
  /** 无会话时的工作目录（由 Agent 快照或用户手动选择） */
  selectedWorkspace: string
}

const defaultChat: ChatStore = {
  currentSessionId: null,
  loading: false,
  loadingText: '',
  error: null,
  sidebarOpen: true,
  selectModel: { providerConfigId: '', modelId: '' },
  selectReasoningEffort: '',
  selectedAgentId: '',
  selectAutoContinue: defaultAutoContinue(),
  selectedWorkspace: '',
}

export const chatState = new RuntimeState(defaultChat)
