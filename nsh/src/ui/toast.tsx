// 一次性提示（18 篇 §3.3）：桌面端 `.toast-view` —— 屏幕正中、1.5s 自散、`pointer-events: none`。
//
// 为什么要有它：本端的「已复制」「已取消」这类**确认**原来走 `Banner`（主区顶部一条），
// 得手动点「知道了」才消失 —— 那是错误的语义。Banner 留给「要认真读的错误」（不自动消失）。
//
// 形状照桌面端：内距 8 / 圆角 5 / 白底（暗色是深底）/ 14pt / 窄投影 / 居中。
// 入场 300ms（透明度 0→1 + scale 0→1）；**出场不做**（要做就得「延迟卸载」一层状态机，
// 见 18 篇 §4 第 2 条，记在小差异里）。
//
// ⚠️ 全屏那层必须 `pointerEvents: 'none'`：否则它把整窗的点击都吃了 —— 表现是
// 「界面忽然点不动」，而且只在提示出现的那 1.6 秒里点不动，极难排查。

import { Text, View, createMotion, signal } from 'nsh'
import { LAYER } from './layers'
import { SHADOW_SM, font } from './tokens'
import { EASING } from './motion'

/** 一次性提示的默认存活时间（桌面端约 1.5s；留 100ms 给读写）。 */
const TOAST_MS = 1600

/** 当前这条提示（`null` = 不显示）。同一时刻只有一条：新的顶掉旧的。 */
const toastText = signal<string | null>(null)
let timer: ReturnType<typeof setTimeout> | null = null

/** 弹一条会自己消失的提示。 */
export function showToast(text: string, duration = TOAST_MS): void {
  toastText.set(text)
  if (timer) clearTimeout(timer)
  timer = setTimeout(() => {
    toastText.set(null)
    timer = null
  }, duration)
}

/** 供用例 / 页面读当前提示（正常路径不需要）。 */
export function currentToast(): string | null {
  return toastText()
}

/**
 * 提示的宿主：挂在本机模式的**页面根**上（`screens/host/index.tsx`），全窗一层透明容器 + 正中的一块。
 *
 * 挂根而不是挂某个面板：提示可能在任一面板里产生（检索 / 模型 / 压缩 / 目录），切面板不该把它弄丢。
 */
export function ToastHost() {
  return (
    <View
      style={{
        // ⚠️ **必须在 `style` 里**（`pointerEvents` 属于 `ViewStyle`）：写成外层属性时
        // 类型不过，而写成 `pointer-events` 的话会被静默丢 —— 两种错法都是「整窗忽然点不动」
        pointerEvents: 'none',
        position: 'absolute',
        top: 0,
        left: 0,
        right: 0,
        bottom: 0,
        alignItems: 'center',
        justifyContent: 'center',
        zIndex: LAYER.toast,
      }}
    >
      {toastText() === null ? null : <ToastBox text={toastText() ?? ''} />}
    </View>
  )
}

/** 提示本体：单独一个组件，好让入场动效跟着「出现」跑一次（而不是页面的生命周期）。 */
function ToastBox(props: { text: string }) {
  // `scale` 一起跟着入场：桌面端是 `scaleX(0) → 1`，本端用等比 scale 近似
  // （`keyframes` 的 `scaleX` 键还没在类型里确认过，见 18 篇小差异）
  const motion = createMotion({
    enter: {
      keyframes: { opacity: [0, 1], scale: [0, 1] },
      duration: 300,
      easing: EASING.out,
    },
  })
  return (
    <View
      testID="toast"
      accessible={true}
      accessibilityLabel={props.text}
      class="bg-popover"
      style={{
        padding: 8,
        // 桌面端 toast 的圆角是 5（不在圆角阶梯里：它比「行内代码」还小一档）
        borderRadius: 5,
        boxShadow: SHADOW_SM,
        maxWidth: '90%',
        ...motion.style,
      }}
    >
      <Text style={{ fontSize: font('base'), numberOfLines: 3 }}>{props.text}</Text>
    </View>
  )
}
