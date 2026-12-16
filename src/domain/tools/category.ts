/**
 * tool-category — 工具分类定义，用于 Agent 编辑器中按组批量勾选/取消。
 *
 * 分类 id 与实现目录一一对应（`infrastructure/tools/<id>/`）；新增工具时同步更新此处与实现目录。
 */

/** 工具分类 */
export interface ToolCategory {
  id: string
  label: string
  toolNames: string[]
}

/** 所有内置工具的分类映射 */
export const TOOL_CATEGORIES: ToolCategory[] = [
  {
    id: 'file',
    label: '文件操作',
    toolNames: [
      'read_file',
      'write_file',
      'edit_file',
      'delete_file',
      'copy_move_file',
      'list_files',
      'file_info',
      'mkdir',
      'parse_document',
      // 交付物：把一个已经存在的文件「交给用户」（右侧面板打开，不复制内容）
      'present',
    ],
  },
  {
    id: 'search',
    label: '搜索',
    toolNames: [
      'search_files_by_name',
      'search_text_in_files',
    ],
  },
  {
    id: 'execute',
    label: '代码执行',
    toolNames: [
      'execute_command',
      'execute_script',
    ],
  },
  {
    id: 'service',
    label: '后台服务',
    toolNames: [
      'start_background_service',
      'get_background_service',
      'kill_background_service',
      'list_background_services',
    ],
  },
  {
    // MCP **资源**（外部服务器声明的可读数据）。动态的 `mcp__<server>__<tool>` 不在任何
    // 静态分类里 —— 它们由设置页在运行期增删，分组在编辑器内单独计算（domain/tools/grouping.ts）。
    id: 'mcp',
    label: 'MCP 资源',
    toolNames: ['list_mcp_resources', 'read_mcp_resource'],
  },
  {
    id: 'knowledge_base',
    label: '知识库',
    toolNames: [
      'search_knowledge_base',
      'list_knowledge_bases',
      'list_knowledge_base_documents',
      'get_knowledge_base_document',
      'write_to_knowledge_base',
      'delete_knowledge_base_document',
    ],
  },
  {
    id: 'web',
    label: '网络',
    toolNames: [
      'web_search',
      'web_fetch',
    ],
  },
  {
    id: 'vision',
    label: '视觉',
    toolNames: [
      'vision_analyze',
    ],
  },
  {
    id: 'skill',
    label: '技能',
    toolNames: [
      'list_skills',
      'read_skill_source',
    ],
  },
  {
    id: 'system',
    label: '系统',
    toolNames: [
      'get_current_time',
      'user_choice',
    ],
  },
  {
    id: 'plan',
    label: '任务规划',
    toolNames: [
      'todo_write',
    ],
  },
  {
    id: 'chat',
    label: '会话消息',
    toolNames: [
      'list_messages',
      'read_messages',
    ],
  },
  {
    id: 'memory',
    label: '长期记忆',
    toolNames: [
      'memory_search',
      'memory_recall',
      'memory_write',
    ],
  },
]

/** 工具名 → 分类 ID 的快速查找 Map */
const toolToCategoryMap = new Map<string, string>()
for (const cat of TOOL_CATEGORIES) {
  for (const name of cat.toolNames) {
    toolToCategoryMap.set(name, cat.id)
  }
}

/** 根据工具名获取分类 ID */
export function getCategoryId(toolName: string): string | undefined {
  return toolToCategoryMap.get(toolName)
}

/**
 * 是不是内置工具名（静态分类表里的 39 个 —— 动态 MCP 工具不在表里，它们是运行期定义）。
 *
 * 用途：MCP 工具改名迁移白名单时绝不能改写内置名字（同名 MCP 工具会被冲突判定扣下，
 * 白名单里的同名条目只能是指向内置工具）。
 */
export function isBuiltinToolName(name: string): boolean {
  return toolToCategoryMap.has(name)
}

/** 获取工具名所属的分类 */
export function getCategoryByToolName(toolName: string): ToolCategory | undefined {
  const catId = toolToCategoryMap.get(toolName)
  return TOOL_CATEGORIES.find((c) => c.id === catId)
}
