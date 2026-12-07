// 拖拽 / 粘贴进来的**本地文件** → 引擎能吃的路径与判定（纯函数，可单测）。
//
// 一个本地文件在 nsh 上到本端手上有两种形态，处理路径完全不同：
// - `File`（剪贴板里的截图 / 网页上复制的图）：自带字节，直接 `arrayBuffer()`；
// - `file:` URL（文件管理器里拖进来 / 复制的）：**只有路径**，字节要按路径读
//   （由原生模块 `attach_image_path` 读，见 ext/virlen-nsh-native/src/host.rs）。
// 这里只做「URI → 路径」与「是不是图片」两件纯事，IO 由调用方给。

/** 能发出去的图片扩展名（与 core `attachment.rs` 的 `EXT_MIME` 同一份口径，小写不带点）。 */
const IMAGE_EXTENSIONS = new Set(['png', 'jpg', 'jpeg', 'webp', 'gif', 'bmp', 'avif', 'svg'])

/**
 * `file:` URL → 本机路径；不是 `file:` 的返回 `null`。
 *
 * 三种形态都要认（拖拽给的就是这些）：
 * - `file:///C:/a/b.png` → `C:\a\b.png`（Windows 盘符，`files` 里也会带）
 * - `file:///home/a/b.png` → `/home/a/b.png`（Unix 绝对路径，前导 `/` 要留住）
 * - `file://server/share/b.png` → `\\server\share\b.png`（UNC）
 *
 * 百分号编码在这里解（`%20` → 空格）：路径里带空格的文件名拖进来时就是编码过的。
 */
export function fileUriToPath(uri: string): string | null {
  const raw = uri.trim()
  if (!/^file:\/\//i.test(raw)) return null
  let rest = raw.slice('file://'.length)
  rest = safeDecode(rest)
  if (!rest) return null
  const drive = /^\/?([A-Za-z]):[\\/](.*)$/.exec(rest)
  if (drive) return `${drive[1].toUpperCase()}:\\${drive[2].replace(/\//g, '\\')}`
  // 前导 `/`：Unix 绝对路径（`file:///home/...` 的 rest 是 `/home/...`）
  if (rest.startsWith('/')) return rest
  // 剩下的是主机名开头的 UNC（`server/share/x`）
  const parts = rest.split('/')
  if (parts.length < 2) return null
  return `\\\\${parts.join('\\')}`
}

/** 路径里的文件名（`C:\a\b.png` → `b.png`）；认不出分隔符就当整串是名字。 */
export function fileNameOf(path: string): string {
  const parts = path.split(/[\\/]+/)
  return parts[parts.length - 1] || path
}

/** 扩展名（小写、不带点）；没有扩展名返回 `''`。 */
export function extensionOf(path: string): string {
  const name = fileNameOf(path)
  const dot = name.lastIndexOf('.')
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : ''
}

/** 这个路径是不是本端能发的图片（只认扩展名：内容校验在 Rust 侧落盘时再做一次）。 */
export function isImagePath(path: string): boolean {
  return IMAGE_EXTENSIONS.has(extensionOf(path))
}

/** `decodeURIComponent` 遇到坏编码会抛：抛了就按原串用（宁可读到「名字带 %」的文件，也别整个失败）。 */
function safeDecode(text: string): string {
  try {
    return decodeURIComponent(text)
  } catch {
    return text
  }
}
