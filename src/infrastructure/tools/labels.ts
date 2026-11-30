/**
 * 工具的 **UI 文案**（i18n）—— 工具名 → 惰性文案。
 *
 * 为什么单独一份：工具定义来自 Rust 权威源（`agent/tool_defs/definitions.json`，**不含 label**：
 * Rust 不翻译，塞进契约会把英文界面顶成中文）；执行器也全在 Rust 侧（前端不再有 JS 执行器）。
 * 于是「给模型的定义」来自契约、「给界面的文案」来自这里，两者在 `toolRegistry.listDefinitions()`
 * 汇合 —— 这是前端唯一还需要维护的工具元数据。
 *
 * 惰性（`() => t(…)`）而不是直接存字符串：注册发生在启动时，存字符串会把当时的界面语言固化下来，
 * 之后切换语言卡片标题不会跟着变。
 */
import { t } from '@/ui/i18n'
import { toolRegistry } from '@/domain/tools'

/** 工具名 → 卡片标题文案（key 即中文，`t()` 负责翻译） */
export const TOOL_LABELS: Record<string, () => string> = {
  // chat
  list_messages: () => t('列出历史消息'),
  read_messages: () => t('读取历史消息'),
  // execute
  execute_command: () => t('执行命令'),
  execute_script: () => t('执行脚本'),
  // file
  copy_move_file: () => t('复制/移动文件'),
  delete_file: () => t('删除文件'),
  edit_file: () => t('编辑文件'),
  file_info: () => t('文件信息'),
  list_files: () => t('列出文件'),
  mkdir: () => t('创建目录'),
  parse_document: () => t('解析文档'),
  present: () => t('交付文件'),
  read_file: () => t('读取文件'),
  write_file: () => t('写入文件'),
  // knowledge-base
  delete_knowledge_base_document: () => t('删除文档'),
  get_knowledge_base_document: () => t('获取文档内容'),
  list_knowledge_base_documents: () => t('列出文档'),
  list_knowledge_bases: () => t('列出知识库'),
  search_knowledge_base: () => t('搜索知识库'),
  write_to_knowledge_base: () => t('写入知识库'),
  // mcp
  list_mcp_resources: () => t('列出 MCP 资源'),
  read_mcp_resource: () => t('读取 MCP 资源'),
  // memory
  memory_recall: () => t('读取记忆详情'),
  memory_search: () => t('检索记忆'),
  memory_write: () => t('写入记忆'),
  // plan
  todo_write: () => t('任务清单'),
  // search
  search_files_by_name: () => t('文件名搜索'),
  search_text_in_files: () => t('搜索关键字'),
  // service
  get_background_service: () => t('查看后台服务'),
  kill_background_service: () => t('终止后台服务'),
  list_background_services: () => t('列出后台服务'),
  start_background_service: () => t('启动后台服务'),
  // skill
  list_skills: () => t('查看技能列表'),
  read_skill_source: () => t('查看技能源代码'),
  // system
  get_current_time: () => t('获取当前时间'),
  user_choice: () => t('用户选择'),
  // vision / web
  vision_analyze: () => t('视觉分析'),
  web_fetch: () => t('网页抓取'),
  web_search: () => t('网络搜索'),
}

/** 注册全部 UI 文案（幂等；`toolsInit()` 调用） */
export function registerToolLabels(): void {
  for (const [name, label] of Object.entries(TOOL_LABELS)) {
    toolRegistry.registerLabel(name, label)
  }
}
