/**
 * 工作目录文件面板的数据层：**读取（文本 / 媒体 / 文档预览 / 3D 模型）/ 保存文本**。
 *
 * 四条口径：
 * 1. **用户本人的文件操作不做安全校验**（2026-12-25 用户定，§11.150）：黑白名单 + 工作目录限制是给 AI
 *    工具用的；侧边栏打开的文件是用户本人在看 / 在改，读 / 写 / 监听都只做「绝对路径原样、相对
 *    路径按工作目录展开」（`resolvePanelPath`），不再走 `securityService.resolveSafePath`；
 * 2. **文本走 Rust**：`read_file_with_hash` 带编码嗅探（UTF-8 / GBK / UTF-16…），
 *    前端的 `TextDecoder` 做不到；媒体走 plugin-fs 读字节，再交给 `<img>` / `<audio>` / `<video>`；
 * 3. **保存前比对磁盘 hash**：面板里的内容可能是几分钟前读的，期间编辑器 / AI / 终端都可能改过它 ——
 *    不一致就报冲突，而不是把别人的改动覆盖掉；
 * 4. **监听正在看的那个文件**（`watchWorkspaceFile`）：只管「磁盘变了」这件事，怎么合并进编辑器
 *    由面板决定（干净 → 最小编辑刷进去；脏 → 黄条，不覆盖）。
 *
 * 文档类的两种读法（`pdf` 与 Office 其余六种不同）：
 * - `pdf`：读**字节**，面板交给 pdfjs 按页栅格化（Core 只做纯 Rust，不做 PDF 渲染）；
 * - `docx`/`doc`/`pptx`/`ppt`/`xlsx`/`xls`：调 Rust `cmd_preview_document` 拿**结构化内容**
 *   （Markdown / 每张表的网格）—— 与 `parse_document` 同一份抽取（铁律 1）。
 *
 * 3D 模型（glb / gltf / obj …）走字节：解析全在前端 three 里（`workspace-file/model-loaders.ts`），
 * 这一层只负责读字节 + 体积上限，不预读也不解释格式。
 */
import { invoke } from '@tauri-apps/api/core'
import * as tauriFs from '@tauri-apps/plugin-fs'
import { securityService } from '@/services/security-service'
import { computeContentHash10 } from '@/infrastructure/tools/file/common'
import { mimeOf, previewKindOf, type MediaPreviewKind } from '@/domain/files/preview'
import type { MergedBounds } from '@/domain/files/sheet-spans'

/** 文本上限：再大就不是「看一眼改两行」，Monaco 也会开始卡 */
export const MAX_TEXT_BYTES = 2 * 1024 * 1024

/** 媒体上限：整份读进内存再转 blob URL，太大直接把 webview 拖死 */
export const MAX_MEDIA_BYTES = 64 * 1024 * 1024

/**
 * 模型上限：与媒体同一个数字，但**单独一个常量**（两边的理由不同）：模型是真的要把
 * 全部顶点 / 索引 / 贴图解到显存里，100MB 的 glb 打开一次就能把 WebGL 上下文弄崩。
 */
export const MAX_MODEL_BYTES = 64 * 1024 * 1024

/** 文档预览上限（MB）：与 Rust `doc_parse::MAX_DOC_BYTES` 同值（50），只用于文案 */
const MAX_PREVIEW_BYTES = 50

/** 失败原因（面板据此给本地化文案；`blocked` 直接显示原始原因） */
export type WorkspaceFileErrorCode =
  | 'too-large'
  | 'not-found'
  | 'not-file'
  | 'conflict'
  | 'binary'
  /** 文档能打开，但里面没有可预览的内容（空工作簿 / 纯图文稿） */
  | 'no-text'
  /** 解析失败（文件损坏 / 加密 / 扩展名与实际格式不符） */
  | 'preview-failed'
  | 'blocked'

export class WorkspaceFileError extends Error {
  constructor(
    readonly code: WorkspaceFileErrorCode,
    message: string,
  ) {
    super(message)
    this.name = 'WorkspaceFileError'
  }
}

/** Rust `stat_path` 的返回（不存在时为 null） */
interface PathStat {
  exists: boolean
  is_file: boolean
  size: number
}

/** Rust `read_file_with_hash` 的返回 */
interface FileReadResult {
  content: string
  hash10: string
  line_count: number
  byte_size: number
}

export interface LoadedTextFile {
  kind: 'text'
  content: string
  hash10: string
  byteSize: number
  lineCount: number
}

export interface LoadedMediaFile {
  kind: MediaPreviewKind
  /** 原样字节：面板自己造 blob URL（卸载时负责 revoke） */
  bytes: Uint8Array
  mime: string
  byteSize: number
}

/** PDF：原样字节交给 pdfjs（面板按页栅格化，不自己造 URL） */
export interface LoadedPdfFile {
  kind: 'pdf'
  bytes: Uint8Array
  byteSize: number
}

/** 3D 模型：原样字节交给 three 的加载器（面板不预读、不自己造 URL） */
export interface LoadedModelFile {
  kind: 'model'
  bytes: Uint8Array
  byteSize: number
  /**
   * 磁盘上的**绝对路径**（解析后的面板路径）：`model-view` 拿它去同目录找模型引用的贴图
   * （`workspace-file/model-textures.ts`）—— 面板只拿到一个文件的字节，贴图往往是旁边的另一个文件。
   */
  path: string
}

/** 一张工作表的网格（与 Rust `PreviewSheetDto` 同形） */
export interface DocumentPreviewSheet {
  name: string
  /** 已切分的格子（行 / 列受 Rust 侧上限约束） */
  rows: string[][]
  /** 真实行数 */
  rowCount: number
  /** 真实最大列数 */
  colCount: number
  /** 合并区域（整张表的 0-based 坐标，未按物化上限裁剪） */
  merges: MergedBounds[]
}

/** Rust `cmd_preview_document` 的返回（与 `DocumentPreviewDto` 同形） */
export interface DocumentPreview {
  /** 小写扩展名（`docx` / `pptx` / `xlsx` …） */
  kind: string
  /** 文稿 / 演示的 Markdown 正文（表格类为空串） */
  text: string
  /** 正文的**全文**字符数（不是 `text.length`） */
  charCount: number
  /** 正文是否被长度上限截断 */
  truncated: boolean
  /** 表格类：每张工作表一份网格（文稿 / 演示为空数组） */
  sheets: DocumentPreviewSheet[]
  byteSize: number
}

/** 文稿 / 演示（正文由 Rust 抽成 Markdown） */
export interface LoadedDocumentFile {
  kind: 'document'
  preview: DocumentPreview
}

/** 表格（每张工作表一份网格） */
export interface LoadedSheetFile {
  kind: 'sheet'
  preview: DocumentPreview
}

export interface LoadedOtherFile {
  kind: 'other'
  byteSize: number
}

export type LoadedWorkspaceFile =
  | LoadedTextFile
  | LoadedMediaFile
  | LoadedPdfFile
  | LoadedModelFile
  | LoadedDocumentFile
  | LoadedSheetFile
  | LoadedOtherFile

function nameOf(path: string): string {
  return path.replace(/\\/g, '/').split('/').pop() || path
}

function messageOf(error: unknown): string {
  if (typeof error === 'string') return error
  if (error instanceof Error) return error.message
  return String(error)
}

/**
 * 面板自己的路径解析：**不做黑白名单 / 工作目录校验**（2026-12-25 用户定，§11.150）。
 *
 * 黑白名单 + 工作目录限制是给 AI 工具用的；侧边栏打开的文件是用户本人的查看 / 编辑，
 * 不该被那套限制拦住 —— 绝对路径原样用，相对路径按会话工作目录展开（与 `resolveSafePath`
 * 的拼接口径一致，只是不查权限）。
 */
async function resolvePanelPath(inputPath: string, sessionId?: string): Promise<string> {
  if (
    inputPath &&
    (inputPath.startsWith('/') ||
      inputPath.startsWith('\\') ||
      /^[A-Za-z]:/.test(inputPath))
  ) {
    return inputPath
  }
  const workspace = await securityService.getWorkspace(sessionId)
  if (!workspace) {
    throw new Error('workspace 是必填参数')
  }
  if (!inputPath) return workspace
  return (
    workspace +
    (workspace.endsWith('/') || workspace.endsWith('\\') ? '' : '/') +
    inputPath.replace(/\\/g, '/')
  )
}

/** 按扩展名判定打开方式，并读回内容（文本 → 字符串，媒体 → 字节） */
export async function loadWorkspaceFile(
  path: string,
  sessionId?: string,
): Promise<LoadedWorkspaceFile> {
  const fullPath = await resolvePanelPath(path, sessionId)
  const stat = await invoke<PathStat | null>('stat_path', { path: fullPath })

  if (!stat?.exists) {
    throw new WorkspaceFileError('not-found', `文件不存在：${fullPath}`)
  }
  if (!stat.is_file) {
    throw new WorkspaceFileError('not-file', `不是文件：${fullPath}`)
  }

  const name = nameOf(fullPath)
  const kind = previewKindOf(name)

  if (kind === 'text') {
    if (stat.size > MAX_TEXT_BYTES) {
      throw new WorkspaceFileError('too-large', '文本文件超过 2 MB')
    }
    try {
      const result = await invoke<FileReadResult>('read_file_with_hash', {
        path: fullPath,
      })
      return {
        kind: 'text',
        content: result.content,
        hash10: result.hash10,
        byteSize: result.byte_size,
        lineCount: result.line_count,
      }
    } catch (error) {
      // Rust 侧对二进制 / 未知编码会拒绝：这不是「打不开」，是「这篇不该在编辑器里打开」
      throw new WorkspaceFileError('binary', messageOf(error))
    }
  }

  if (kind === 'other') {
    return { kind: 'other', byteSize: stat.size }
  }

  // 文档 / 表格：正文由 Rust 抽（与 `parse_document` 同一份抽取），前端只负责画。
  // 大小上限在 Rust 侧（`doc_parse::MAX_DOC_BYTES`），这里不再叠一层不同的数字
  if (kind === 'document' || kind === 'sheet') {
    return { kind, preview: await loadDocumentPreview(fullPath) }
  }

  // 模型先单独判一次体积：两者数字相同，但模型超限时用户需要看到「模型过大」
  // （否则会被下面那条通用的「文件超过 64 MB」盖掉）
  if (kind === 'model' && stat.size > MAX_MODEL_BYTES) {
    throw new WorkspaceFileError('too-large', '模型文件超过 64 MB')
  }

  if (stat.size > MAX_MEDIA_BYTES) {
    throw new WorkspaceFileError('too-large', '文件超过 64 MB')
  }

  const bytes = await tauriFs.readFile(fullPath)
  if (kind === 'pdf') {
    return { kind, bytes, byteSize: stat.size }
  }
  if (kind === 'model') {
    return { kind, bytes, byteSize: stat.size, path: fullPath }
  }
  return {
    kind,
    bytes,
    mime: mimeOf(name),
    byteSize: stat.size,
  }
}

/**
 * 拖放进来的路径里哪些能当文件标签打开（目录 / 已不存在的路径挑出来）。
 *
 * 只问 `stat_path`（一条一次）：目录 / 已不存在的路径在这里挑出来交给调用方提示，不静默消失。
 * 问不到（非 Tauri 环境 / 路径怪）时按文件处理：交给面板去说「文件不存在」。
 */
export async function splitDroppedPaths(
  paths: readonly string[],
): Promise<{ files: string[]; skipped: string[] }> {
  const files: string[] = []
  const skipped: string[] = []
  for (const path of paths) {
    let stat: PathStat | null = null
    try {
      stat = await invoke<PathStat | null>('stat_path', { path })
    } catch {
      stat = null
    }
    if (stat && (!stat.exists || !stat.is_file)) skipped.push(path)
    else files.push(path)
  }
  return { files, skipped }
}

/** `cmd_preview_document` 失败时的结构化原因（与 Rust `PreviewErrorDto` 同形） */
interface PreviewErrorDto {
  kind: 'unsupported' | 'too_large' | 'no_text' | 'backend' | 'internal'
  ext: string
  limit?: number | null
}

/** 解析后的绝对路径 → 文档预览（形状见 [`DocumentPreview`]） */
async function loadDocumentPreview(fullPath: string): Promise<DocumentPreview> {
  try {
    return await invoke<DocumentPreview>('cmd_preview_document', { path: fullPath })
  } catch (error) {
    const reason = error as Partial<PreviewErrorDto> | string
    const code =
      typeof reason === 'string' ? undefined : (reason as PreviewErrorDto).kind
    switch (code) {
      case 'too_large':
        throw new WorkspaceFileError('too-large', `文档超过 ${MAX_PREVIEW_BYTES} MB`)
      case 'no_text':
        throw new WorkspaceFileError('no-text', `文档里没有可预览的内容：${fullPath}`)
      default:
        // 结构化的 `backend` / `internal` / `unsupported`，以及 invoke 直接抛的字符串：
        // 一律当「解析失败」，原文放进 message 便于排查
        throw new WorkspaceFileError('preview-failed', messageOf(error))
    }
  }
}

/** 比较用的路径键：统一分隔符 + 小写（Windows / macOS 大小写不敏感） */
function pathKey(path: string): string {
  return path.replace(/\\/g, '/').toLowerCase()
}

/** 父目录（保留原分隔符：路径要原样交给系统 API） */
function parentDirOf(path: string): string {
  const index = Math.max(path.lastIndexOf('/'), path.lastIndexOf('\\'))
  // 顶层（`/a.txt`、`E:/a.txt`）没有可用的父目录 → 交给调用方退回监听文件本身
  return index > 0 ? path.slice(0, index) : ''
}

/**
 * 监听**单个文件**的变化（只用于面板里「正在看的那个文件」）。
 *
 * 三个关键选择：
 * 1. **盯父目录而不是文件本身**：编辑器 / git / 脚本保存常是「写临时文件 + rename」，
 *    inotify 跟的是 inode，文件被替换后原来那只 watch 不再有任何事件（Linux / macOS 上是真事）。
 *    目录事件再按文件名过滤 —— VS Code 也是这么做的。
 * 2. **非递归**：只关心同目录里这一个文件的落盘，不订阅整棵工作区。
 * 3. **`delayMs` 交给插件在 Rust 侧防抖**：一次保存常冒出 2~4 个事件（写入 / 重命名 / 属性），
 *    这里再叠一层只会让刷新更迟钝。
 *
 * 返回取消函数；监听失败（权限 / 目录不存在）由调用方决定是否降级 —— 面板的选择是
 * 「退回手动刷新」，功能不受影响。
 */
export async function watchWorkspaceFile(
  path: string,
  onChange: () => void,
  sessionId?: string,
): Promise<() => void> {
  const fullPath = await resolvePanelPath(path, sessionId)
  const target = pathKey(fullPath)
  const dir = parentDirOf(fullPath)

  return await tauriFs.watch(
    dir || fullPath,
    (event) => {
      for (const changed of event.paths) {
        // 只认这个文件本身：同一轮保存里目录也会出事件，不能拿它当「内容变了」
        if (pathKey(String(changed)) === target) {
          onChange()
          return
        }
      }
    },
    { delayMs: 300 },
  )
}

/**
 * 保存文本：先确认磁盘那版还是我们读的那版（hash 相同），再整文件写入。
 *
 * ⚠️ 写入走 plugin-fs（UTF-8）。原文件若是 GBK 等编码，保存后编码会变成 UTF-8 ——
 * 内容不变、字节变化；这是「在应用内编辑」与「保持原编码」之间必须选一个的地方。
 */
export async function saveWorkspaceText(
  path: string,
  content: string,
  baselineHash: string,
  sessionId?: string,
): Promise<{ hash10: string; lineCount: number; byteSize: number }> {
  const fullPath = await resolvePanelPath(path, sessionId)

  let currentHash: string
  try {
    const current = await invoke<FileReadResult>('read_file_with_hash', {
      path: fullPath,
    })
    currentHash = current.hash10
  } catch {
    // 读不到（被删 / 被锁 / 变成二进制）→ 不能盖写
    throw new WorkspaceFileError('conflict', '文件已无法读取，可能已被移走或改动')
  }
  if (currentHash !== baselineHash) {
    throw new WorkspaceFileError('conflict', '文件已被其他程序修改')
  }

  await tauriFs.writeTextFile(fullPath, content)

  const normalized = content.replace(/\r\n/g, '\n')
  return {
    hash10: await computeContentHash10(content),
    // 与 Rust `read_file` 的 `.lines().count()` 同口径（末尾换行不再多算一行）：
    // `split('\n')` 会多出尾部空段 → 保存后行号 +1、刷新又变回去
    lineCount: normalized === '' ? 0 : normalized.replace(/\n$/, '').split('\n').length,
    byteSize: new TextEncoder().encode(content).length,
  }
}
