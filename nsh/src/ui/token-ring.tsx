// Token 占用环（桌面端 `.token-ring`，15 篇 §3.5 / 02 篇 §2.2）。
//
// 为什么用 Canvas 而不是拼 View：桌面端是 SVG + `strokeDashoffset`，本端框架没有 SVG 元素，
// 而 `Canvas` 的 `arc` + `lineCap` 能一对一表达同一件事（圆头端帽、满环切 butt、渐变描边），
// 且它按「draw 读过哪些 signal」重画 —— 占用变了环跟着变，不需要自己管重绘。
//
// 数据与判据都不在这里：占用多少、能不能压、为什么不能压全是引擎（Rust）算好的。
// 这里只按三档阈值换颜色（分界与桌面端 `ringColor` 逐字一致：>60% 黄、>80% 红）。
//
// 环的尺寸 / 线宽 / 端帽补偿也都照抄桌面端（30×30、线宽 4）：
// 换数值前先核 `src/ui/pages/chat/components/input/token-ring.tsx`。

import { Canvas, createAnimatedValue, effect, reduceMotion, Text, View } from 'nsh'
import type { JSX } from 'nsh'
import { Button as BaseButton, Tooltip } from 'nsh/base'
import { copy } from '../domain/copy'
import { RING_SIZE, RING_STROKE, ringSweep, ringTint } from '../domain/token-ring'
import { RING_BREATH_KEYFRAMES, RING_SPIN_KEYFRAMES, RING_SPIN_TIMING } from './motion'
import { RADIUS_SM, SHADOW_TOOLTIP, color, font, rgbaOf } from './tokens'

/** 环的直径 / 线宽（口径在 `domain/token-ring.ts`，与桌面端同一组数）。 */
const SIZE = RING_SIZE
const STROKE = RING_STROKE
/** 线宽中线所在的半径：描边压在线宽中央，所以减一个线宽再取半。 */
const RADIUS = (SIZE - STROKE) / 2

export interface TokenRingProps {
  /**
   * 占用比例（0..1）。
   *
   * ⚠️ 必须是**取值函数**：`Canvas` 只在 `draw` 读到的 signal 变化时重画，
   * 传一个数字进来时父组件重渲染不会让它重画（环会停在旧占用上）。
   */
  ratioOf: () => number
  /** 压缩中：环慢慢转起来（桌面端 `.compacting`） */
  compacting: boolean
  /** 说明的第一行：「90k / 200k tokens（45%）」（口径与压缩面板同一份） */
  usage: string
  onPress: () => void
  testID?: string
}

export function TokenRing(props: TokenRingProps) {
  /** 压缩中那一轮的旋转 / 呼吸（两条值都循环；减动效时都不跑，环仍在）。 */
  const spin = createAnimatedValue(0)
  const breath = createAnimatedValue(1)
  let spinning = false

  effect(() => {
    const on = props.compacting
    // 只在真的翻的时候动：effect 会因其它依赖重跑，重复 `keyframes` 会把动画从头再来一遍
    if (on === spinning) return
    spinning = on
    if (!on) {
      // 归位：无限循环的动画不会自己结束，不归位的话压缩完了环还在转
      spin.set(0)
      breath.set(1)
      return
    }
    if (reduceMotion()) return
    void spin.keyframes(RING_SPIN_KEYFRAMES, RING_SPIN_TIMING)
    void breath.keyframes(RING_BREATH_KEYFRAMES, RING_SPIN_TIMING)
  })

  return (
    <BaseButton
      testID={props.testID}
      accessibilityLabel={tipLabel(props)}
      tooltip={ringTooltip(props)}
      onPress={props.onPress}
      style={{
        width: SIZE,
        height: SIZE,
        borderRadius: SIZE / 2,
        alignItems: 'center',
        justifyContent: 'center',
        // 常驻 70%：它是「看一眼占用」的辅助信息，不该与发送键抢注意力（桌面端 `opacity: .7`）
        opacity: 0.7,
      }}
      hoverStyle={{ opacity: 1, transform: [{ scale: 1.08 }] }}
      activeStyle={{ transform: [{ scale: 0.96 }] }}
      // 桌面端 `:focus-visible { outline: 2px solid var(--accent-color); outline-offset: 2px }`：
      // 键盘用户要能看见焦点停在环上（它现在是可点的）
      focusVisibleStyle={{
        outlineWidth: 2,
        outlineColor: color('primary'),
        outlineOffset: 2,
        borderRadius: SIZE / 2,
      }}
    >
      {/* 旋转 / 呼吸都绑动画值（数值即角度）：原生跑，不进 JS 也不重画 Canvas */}
      <View style={{ transform: [{ rotate: spin }, { scale: breath }] }}>
        <Canvas
          testID={props.testID ? `${props.testID}-canvas` : undefined}
          style={{ width: SIZE, height: SIZE }}
          draw={(cx) => {
            const center = SIZE / 2
            const ratio = Math.max(0, Math.min(props.ratioOf(), 1))

            // 轨道：整圆。`border` 与桌面端 `--border-color` 同一档
            cx.lineWidth = STROKE
            cx.strokeStyle = color('border')
            cx.beginPath()
            cx.arc(center, center, RADIUS, 0, Math.PI * 2, false)
            cx.stroke()

            const sweep = ringSweep(ratio, SIZE, STROKE)
            if (sweep <= 0) return
            // 斜向渐变（同一颜色两档透明度）做出液体光泽：桌面端用 `linearGradient` + `stopOpacity`
            const tint = ringTint(ratio)
            const gradient = cx.createLinearGradient(0, SIZE, SIZE, 0)
            gradient.addColorStop(0, rgbaOf(tint, 0.5))
            gradient.addColorStop(1, rgbaOf(tint, 1))
            cx.strokeStyle = gradient
            cx.lineCap = ratio >= 1 ? 'butt' : 'round'
            cx.beginPath()
            cx.arc(center, center, RADIUS, -Math.PI / 2, -Math.PI / 2 + sweep, false)
            cx.stroke()
          }}
        />
      </View>
    </BaseButton>
  )
}

/** 屏幕阅读器读的那一句（桌面端 `aria-label` 与 tooltip 同文）。 */
function tipLabel(props: TokenRingProps): string {
  return `${props.usage} · ${props.compacting ? copy.hostRingCompacting : copy.hostRingCompress}`
}

/**
 * tooltip：两行（占用 / 接下来点它会做什么）。
 *
 * 为什么不复用 `tooltipBubble`：那个固定 `placement="bottom"`（给工具栏顶部那些按钮），
 * 而输入区贴着窗口底 —— 气泡必须往上弹，否则会被钳回来盖住输入框。
 */
function ringTooltip(props: TokenRingProps): JSX.Element {
  return (
    <Tooltip
      class="bg-tooltip-bg"
      placement="top"
      delay={500}
      style={{
        paddingHorizontal: 8,
        paddingVertical: 4,
        borderRadius: RADIUS_SM,
        boxShadow: SHADOW_TOOLTIP,
      }}
    >
      <View style={{ gap: 2 }}>
        <Text class="text-tooltip-foreground" style={{ fontSize: font('sm'), numberOfLines: 1 }}>
          {props.usage}
        </Text>
        <Text class="text-tooltip-foreground" style={{ fontSize: font('sm'), numberOfLines: 1 }}>
          {props.compacting ? copy.hostRingCompacting : copy.hostRingCompress}
        </Text>
      </View>
    </Tooltip>
  )
}
