// 十六进制颜色的规范化：主题色输入的**唯一**一处实现。
//
// 为什么单独成文件：设置表单（提交前校验）、主题派生（算色阶）、Rust 侧（落库校验）三处都要
// 同一个口径；Rust 那份是 `host_settings.rs::normalize_accent`，与这里逐字对齐
// （两边对同一个输入给出不同写法，端之间切换时同一个色会被当成两个值）。

/**
 * 规范化用户输入：支持 `#rgb` / `#rrggbb`（`#` 可省）→ `#rrggbb` 小写；不是合法颜色返回 `null`。
 * 空串也是 `null`（空串在设置里表示「恢复默认色」，不是「一个叫空的颜色」）。
 */
export function normalizeHex(input: string): string | null {
  const raw = input.trim().replace(/^#/, '').toLowerCase()
  if (/^[0-9a-f]{3}$/.test(raw)) {
    return `#${raw[0]}${raw[0]}${raw[1]}${raw[1]}${raw[2]}${raw[2]}`
  }
  if (/^[0-9a-f]{6}$/.test(raw)) return `#${raw}`
  return null
}
