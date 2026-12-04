/**
 * hook 插件的领域层（纯逻辑，无 I/O）：类型 + 校验 + 示例脚本。
 *
 * ```text
 * domain/hooks/
 * ├── types.ts     与 Rust `virlen_core::hooks` 逐字同形的清单 / 挂载点契约
 * ├── validate.ts  保存前的就地校验（**权威仍在 Rust**，这里只为免一趟往返的即时提示）
 * └── templates.ts 示例脚本（每个挂载点一个可用的最小例子）
 * ```
 */
export * from './types'
export * from './validate'
export * from './templates'
