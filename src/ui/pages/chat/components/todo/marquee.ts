/**
 * 任务名跑马灯的时长换算。
 *
 * 时长不能写死：溢出 20px 和溢出 400px 用同一个时长，前者一闪而过、后者像静止。
 * 因此按**距离**算时长（≈ 40px/s 的匀速阅读速度），再夹在 1.6s–8s：
 * 太短看不清结尾，太长用户会以为没动。挪出组件只是为了让这条口径可被单测钉住。
 */
export function marqueeDuration(shift: number): number {
  return Math.min(8, Math.max(1.6, -shift / 40))
}
