// 待应答卡的**外框与头行**（16 篇 §3.2 / §3.3）：桌面端 `.inline-interaction-card` 那一套尺寸。
//
// 为什么单独一帧：桌面端这张卡的结构是「头 `padding 8` / 体 `0 10 8`」，两点都**不是四边统一**的内距，
// 而 `Card` 控件只有「四边一样」的档位。硬塞进 `Card` 会让头行跟着 12 内外一起缩 ——
// 一张卡的高度就是这么被撑起来的。
//
// 数字来自 `src/ui/pages/chat/components/inline-interactions/style.scss`：
// 圆角 6 / 1px 描边 / 头 8 与 gap 6 / 体 `0 10 8` / 左缘 20 + 10 = 30 / 最小宽 `min(100%, 400)`。
//
// ⚠️ 这份外观**客端也在用**（`screens/chat/index.tsx`）：改这里等于两端一起变，
// 所以横向内距写在卡上（`marginHorizontal: 10`），由各端的外层再给剩下的 20。

import { Text, View } from 'nsh'
import type { JSX } from 'nsh'
import { font, color } from '../../ui/tokens'

/** 卡相对外层的横向内缩（桌面端 `margin-left: 10`）。 */
const CARD_INSET = 10

/** 卡与卡的间距（桌面端 `.inline-interactions { gap: 6 }`）。 */
export const CARD_GAP = 6

/** 卡的最小宽（桌面端 `min-width: min(100%, 400px)`；窄屏上 320 也够放一行动作）。 */
const CARD_MIN_WIDTH = 320

/** 卡片圆角（桌面端 6：它是「对话尾巴」，不是一块面板）。 */
export const CARD_RADIUS = 6

export interface InteractionFrameProps {
  testID?: string
  /** 高危：左边框转红（桌面端 `.is-auth.is-dangerous { border-left-color: error }`）。 */
  dangerous?: boolean
  children?: JSX.Element
}

/** 卡片外框：底色 `secondary`、1px 描边、圆角 6、宽度按内容。 */
export function InteractionFrame(props: InteractionFrameProps) {
  return (
    <View
      testID={props.testID}
      class="bg-secondary"
      style={{
        marginLeft: CARD_INSET,
        marginRight: CARD_INSET,
        marginBottom: CARD_GAP,
        // 不写这条就会被父级拉伸到整行宽（桌面端是 `width: fit-content`）
        alignSelf: 'flex-start',
        minWidth: CARD_MIN_WIDTH,
        maxWidth: '100%',
        borderWidth: 1,
        borderColor: color(props.dangerous ? 'destructive' : 'border'),
        borderRadius: CARD_RADIUS,
        // 头行 / 代码块都贴圆角，不让子元素画出框外
        overflow: 'hidden',
      }}
    >
      {props.children}
    </View>
  )
}

export interface InteractionHeadProps {
  /** 类型徽标（「授权」「提问」…）。 */
  label: string
  /** 授权类：徽标走琥珀底（桌面端 `.is-auth`）。 */
  auth?: boolean
  /** 一句话摘要（13pt 主文字色，占满剩余宽度）。 */
  summary: string
  /** 权限 key / 「不使用沙盒」这类靠右的次要信息（11pt）。 */
  perm?: string
  /** 徽标行后面的状态标（高危 / 全局 / 多选）。 */
  badges?: JSX.Element
  /** 展开 / 收起（给了才画那颗 18×18 的键）。 */
  onToggle?: () => void
  /** 展开键的 testID（用例与 `app.press` 的落点）。 */
  toggleTestID?: string
  expanded?: boolean
  testID?: string
}

/**
 * 卡头：类型徽标 + 摘要 + 权限 key + 展开键（桌面端 `.inline-interaction-head`）。
 *
 * 头行是**一行**：摘要省略而不是换行 —— 这是「一张卡只占 3~4 行」的前提。
 */
export function InteractionHead(props: InteractionHeadProps) {
  return (
    <View
      testID={props.testID}
      style={{
        flexDirection: 'row',
        alignItems: 'center',
        gap: 6,
        padding: 8,
      }}
    >
      {/* 类型徽标：11pt + 0.36em 圆角；授权是琥珀底（桌面端 `--tag-bg` / `is-auth` 两档） */}
      <View
        class={props.auth ? 'bg-warning-soft' : 'bg-muted'}
        style={{ borderRadius: 4, paddingHorizontal: 6, paddingVertical: 0 }}
      >
        <Text
          class={props.auth ? 'text-warning-strong' : 'text-primary'}
          style={{ fontSize: font('xs') }}
        >
          {props.label}
        </Text>
      </View>
      {props.badges}
      <Text
        class="text-foreground"
        style={{ flex: 1, minWidth: 0, fontSize: font('md'), numberOfLines: 1 }}
      >
        {props.summary}
      </Text>
      {props.perm ? (
        <Text class="text-muted-foreground" style={{ fontSize: font('xs'), numberOfLines: 1 }}>
          {props.perm}
        </Text>
      ) : null}
      {props.onToggle ? (
        <View
          testID={props.toggleTestID}
          role="button"
          accessibilityLabel={props.expanded ? '收起' : '展开'}
          onPress={props.onToggle}
          hoverStyle={{ backgroundColor: color('accent') }}
          style={{
            width: 18,
            height: 18,
            borderRadius: 4,
            alignItems: 'center',
            justifyContent: 'center',
          }}
        >
          <Text class="text-muted-foreground" style={{ fontSize: font('2xs') }}>
            {props.expanded ? '▾' : '▸'}
          </Text>
        </View>
      ) : null}
    </View>
  )
}

/** 卡体：内距 `0 10 8`（桌面端 `.inline-interaction-body`）。 */
export function InteractionBody(props: { children?: JSX.Element }) {
  return (
    <View style={{ paddingLeft: 10, paddingRight: 10, paddingBottom: 8, gap: 6 }}>
      {props.children}
    </View>
  )
}
