/**
 * session-workspace-service — 切换**已有会话**的工作目录（桌面端工作目录按钮的右键菜单）。
 *
 * 与 CLI `/cd <目录>` 是同一条 core 链路（`virlen-core::agent::workspace::switch_session_workspace`）：
 * 校验 / 规范化 / 改写系统提示词里「当前工作目录」那一行 / 落库失败回滚内存，全在 core。
 * 前端**不自己算**这些值（「什么算合法目录」「提示词要不要跟着改」只有一份实现）；下面的
 * `updateSession` 只负责让**内存**跟上（它顺带的那次 upsert 与 core 写的是同一份内容）。
 *
 * 提示词为什么还要在这里重组装一次：core 只改「当前工作目录」那一行，而项目规则（`AGENTS.md`）、
 * 技能、MCP 说明书都是**按目录取的快照**（建会话时组装一次）。换目录后若不重读，模型仍然拿着
 * 旧项目的规则 —— 这与 CLI `rebuild_system_prompt` 是同一件事，不做就是平台间行为分叉。
 * 用户手工改过提示词（`systemPromptManuallyEdited`）时**不重写**：那是他的文本，不是我们的快照。
 */
import { invoke } from '@tauri-apps/api/core'
import { agentStore, sessionStore } from '@/ui/store'
import { assembleAgentPrompt } from '@/services/agent-service'

/** 一次切换的结果（`from` 为空 = 会话原本没有记录工作目录） */
export interface WorkspaceSwitch {
  from: string | null
  to: string
  /** 是否真的换了目录（同一目录只算一次确认，不重写提示词、不动标签） */
  changed: boolean
}

/** Rust 侧的返回形状（`WorkspaceSwitchResult`，camelCase） */
interface SwitchResponse {
  from: string | null
  to: string
  changed: boolean
  systemPrompt: string
}

/**
 * 把会话切到 `path`（必须先由调用方确认「可以关掉旧目录的标签」）。
 *
 * 成功后会话的 `workspace` / `systemPrompt` 都会换成新值 —— 侧边栏目录树、`@` 补全、
 * Git 面板、下一次引擎请求（`resolveSecurityConfig` 每轮读会话）都跟着走这一份。
 */
export async function switchSessionWorkspace(
  sessionId: string,
  path: string,
): Promise<WorkspaceSwitch> {
  const raw = await invoke<SwitchResponse>('cmd_switch_session_workspace', {
    sessionId,
    path,
  })
  const session = sessionStore.getSession(sessionId)
  if (!session) {
    // 会话在切换途中被删掉：库那边已经落好了，界面这边没有可更新的对象
    return { from: raw.from, to: raw.to, changed: raw.changed }
  }

  let systemPrompt = raw.systemPrompt
  if (raw.changed && !session.systemPromptManuallyEdited) {
    const agent = session.agentId ? agentStore.getAgent(session.agentId) : undefined
    if (agent) {
      // 组装失败不该让「目录已经换好」这件事回滚：库已落盘，提示词退回 core 改好那一行
      systemPrompt = await assembleAgentPrompt(agent, raw.to).catch(
        () => raw.systemPrompt,
      )
    }
  }

  sessionStore.updateSession(sessionId, { workspace: raw.to, systemPrompt })
  return { from: raw.from, to: raw.to, changed: raw.changed }
}
