// 窗口标题栏（自绘）：与桌面端 `WindowLayout` 的顶条**逐项同形**（B2 批验收口径见 07 篇）——
// 品牌色 30pt / 左内距 5 / logo 20 / 应用名 14-400 / 右侧三颗 30×30 系统按钮。
//
// 为什么要自绘：`Window` 的 `titleBar: { style: 'hidden' }` 之后系统标题栏不再画，
// 右侧那三颗按钮就得由 app 提供。这里不调任何窗口命令：`desktop={{ windowControl }}`
// 让一个普通 View **就是**系统按钮（Windows 11 的贴靠布局也在），拖动同理走 `windowDrag`
// —— 双击最大化、拖到屏幕边缘贴靠都由平台处理，自己实现只会少功能。

import { Text, View } from 'nsh'
import { windowState } from 'nsh/desktop'
import type { JSX } from 'nsh'
import { copy } from '../domain/copy'
import { Logo } from './logo'
import { color, font } from './tokens'

/** 与桌面端 `--window-top-bar-height` 同一个数：30。 */
export const TITLE_BAR_HEIGHT = 30

export interface TitleBarProps {
  /** 栏里显示的名字（桌面端显示 `appName`，不是窗口标题）。 */
  title: string
  testID?: string
}

export function TitleBar(props: TitleBarProps) {
  /** 最大化时那颗键画「还原」两格（与桌面端同一口径）；读窗口状态是响应式的，不轮询。 */
  const maximized = (): boolean => windowState()?.mode === 'maximized'
  return (
    <View
      testID={props.testID ?? 'title-bar'}
      // 标题栏底用 primary-bar（暗色档比 primary 更暗：白字对比度才够，见 02 篇 §3 第 7 条）
      class="bg-primary-bar"
      desktop={{ windowDrag: true }}
      style={{
        height: TITLE_BAR_HEIGHT,
        flexDirection: 'row',
        alignItems: 'center',
        paddingLeft: 5,
      }}
    >
      <View style={{ flex: 1, flexDirection: 'row', alignItems: 'center', gap: 3 }}>
        <Logo size={20} />
        <Text
          class="text-primary-foreground"
          style={{ fontSize: font('base'), fontWeight: 400, numberOfLines: 1 }}
        >
          {props.title}
        </Text>
      </View>
      <View style={{ flexDirection: 'row' }}>
        <WindowButton
          control="minimize"
          label={copy.windowMinimize}
          glyph={<MinimizeGlyph />}
        />
        <WindowButton
          control="maximize"
          label={copy.windowMaximize}
          glyph={<MaximizeGlyph maximized={maximized()} />}
        />
        <WindowButton
          control="close"
          label={copy.windowClose}
          danger={true}
          hoverRotate={90}
          glyph={<CloseGlyph />}
        />
      </View>
    </View>
  )
}

interface WindowButtonProps {
  control: 'minimize' | 'maximize' | 'close'
  label: string
  glyph: JSX.Element
  /** 关闭键：悬停是系统的红。单击先交给应用（P2-10）：托盘在时藏到托盘，不在时才退出。 */
  danger?: boolean
  /** 悬停时整颗按钮旋转的角度（桌面端 `.control:hover svg` 的形变）。 */
  hoverRotate?: number
}

/**
 * 一颗系统窗口按钮。
 *
 * 点击行为由平台执行（`windowControl`），这里**不挂 onPress**：挂了反而会和平台各做一次。
 * 悬停底色走 `hoverStyle`（原生状态样式，不经过 JS）——最小 / 最大化是 `primary-hover`
 * （桌面端还叠了 `brightness(.7)`，nsh 没有 `filter`，见 07 篇 §4 第 1 条）。
 *
 * 旋转写在**按钮自己**的 `hoverStyle` 里而不是字形上：30×30 的方框转 90° 形状不变，
 * 而子元素跟着父元素一起转 —— 这样不需要 hover 信号，也没有「悬停中断」的中间态。
 */
function WindowButton(props: WindowButtonProps) {
  return (
    <View
      testID={`window-${props.control}`}
      desktop={{ windowControl: props.control }}
      accessibilityLabel={props.label}
      role="button"
      style={{
        width: 30,
        height: TITLE_BAR_HEIGHT,
        alignItems: 'center',
        justifyContent: 'center',
        // 桌面端整颗按钮 `transition: .3s`：底色与形变共用这一条
        transitionProperty: 'background-color, transform',
        transitionDuration: 300,
      }}
      hoverStyle={{
        backgroundColor: color(props.danger ? 'bar-close-hover' : 'primary-hover'),
        transform: props.hoverRotate ? `rotate(${props.hoverRotate}deg)` : 'none',
      }}
    >
      {props.glyph}
    </View>
  )
}

// 三颗字形都是**自绘**的细线，不换 `Icon`（07 篇 §3.1）：桌面端那三颗是 16 画布里的图形，
// 墨迹只有 10–12pt、线宽 ~1pt；图标集是 24 画布的实心形，套上去会又粗又小。
// 颜色一律现取 `primary-foreground`（= `--primary-bar-fg`，本端没有色板切换，两者同值）。

/** 最小化：10 × 1 的横线（桌面端 `WinMinSvg` 的墨迹宽 12，这里取 10 与另两颗对齐）。 */
function MinimizeGlyph() {
  return <View style={{ width: 10, height: 1, backgroundColor: color('primary-foreground') }} />
}

/**
 * 最大化 / 还原：单格 10×10；最大化状态画两格（各 8×8，偏移 2）——Windows 的还原图标就是这个形。
 */
function MaximizeGlyph(props: { maximized: boolean }) {
  const box = (offset: { left?: number; right?: number; top?: number; bottom?: number }) => (
    <View
      style={{
        width: 8,
        height: 8,
        borderWidth: 1,
        borderColor: color('primary-foreground'),
        borderRadius: 1,
        position: 'absolute',
        ...offset,
      }}
    />
  )
  return (
    <View style={{ width: 10, height: 10 }}>
      {/* 不用 Fragment 简写：全仓从未用过它（是否支持未验），拆成两个三元最保险 */}
      {props.maximized ? box({ right: 0, top: 0 }) : null}
      {props.maximized ? (
        box({ left: 0, bottom: 0 })
      ) : (
        <View
          style={{
            width: 10,
            height: 10,
            borderWidth: 1,
            borderColor: color('primary-foreground'),
            borderRadius: 1,
          }}
        />
      )}
    </View>
  )
}

/** 关闭：两条 10pt 细线交叉成 ✕（桌面端 `.control svg` 的墨迹约 11）。 */
function CloseGlyph() {
  // 用绝对定位 + 固定偏移而不是 flex 居中：绝对子元素的静态位置在各布局引擎里不一致，
  // 这里只要“两条线中心重合”，4.5 = (10 - 1) / 2 就是唯一解。
  const line = (deg: number) => (
    <View
      style={{
        position: 'absolute',
        left: 0,
        top: 4.5,
        width: 10,
        height: 1,
        backgroundColor: color('primary-foreground'),
        transform: `rotate(${deg}deg)`,
      }}
    />
  )
  return (
    <View style={{ width: 10, height: 10 }}>
      {line(45)}
      {line(-45)}
    </View>
  )
}
