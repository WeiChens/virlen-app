// 窗口标题栏（自绘）：与桌面端 `WindowLayout` 的顶条同形 —— 品牌色 30pt + logo + 应用名 + 右侧窗口按钮。
//
// 为什么要自绘：`Window` 的 `titleBar: { style: 'hidden' }` 之后系统标题栏不再画，
// 右侧那三颗按钮就得由 app 提供。这里不调任何窗口命令：`desktop={{ windowControl }}`
// 让一个普通 View **就是**系统按钮（Windows 11 的贴靠布局也在），拖动同理走 `windowDrag`
// —— 双击最大化、拖到屏幕边缘贴靠都由平台处理，自己实现只会少功能。

import { Image, Text, View } from 'nsh'
import { windowState } from 'nsh/desktop'
import type { JSX } from 'nsh'
import { copy } from '../domain/copy'
import { Icon } from './icon'
import { color } from './tokens'
import logo from './icons/logo.png'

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
      class="bg-primary"
      desktop={{ windowDrag: true }}
      style={{
        height: TITLE_BAR_HEIGHT,
        flexDirection: 'row',
        alignItems: 'center',
        paddingLeft: 8,
      }}
    >
      <View style={{ flex: 1, flexDirection: 'row', alignItems: 'center', gap: 6 }}>
        <Image src={logo} style={{ width: 16, height: 16 }} />
        <Text
          class="text-primary-foreground"
          style={{ fontSize: 12, fontWeight: 600, numberOfLines: 1 }}
        >
          {props.title}
        </Text>
      </View>
      <View style={{ flexDirection: 'row' }}>
        <WindowButton
          control="minimize"
          label={copy.windowMinimize}
          glyph={<View style={{ width: 10, height: 1, backgroundColor: color('primary-foreground') }} />}
        />
        <WindowButton
          control="maximize"
          label={copy.windowMaximize}
          glyph={
            <View style={{ width: 10, height: 10, alignItems: 'center', justifyContent: 'center' }}>
              {maximized() ? (
                <View
                  style={{
                    width: 8,
                    height: 8,
                    borderWidth: 1,
                    borderColor: color('primary-foreground'),
                    borderRadius: 1,
                    position: 'absolute',
                    right: 0,
                    top: 0,
                  }}
                />
              ) : null}
              <View
                style={{
                  width: 8,
                  height: 8,
                  borderWidth: 1,
                  borderColor: color('primary-foreground'),
                  borderRadius: 1,
                }}
              />
            </View>
          }
        />
        <WindowButton
          control="close"
          label={copy.windowClose}
          danger={true}
          glyph={<Icon name="close" size={10} color={color('primary-foreground')} />}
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
}

/**
 * 一颗系统窗口按钮。
 *
 * 点击行为由平台执行（`windowControl`），这里**不挂 onPress**：挂了反而会和平台各做一次。
 * 悬停底色走 `hoverStyle`（原生状态样式，不经过 JS）——`bar-hover` 是品牌底上的半透明白。
 */
function WindowButton(props: WindowButtonProps) {
  return (
    <View
      testID={`window-${props.control}`}
      desktop={{ windowControl: props.control }}
      accessibilityLabel={props.label}
      role="button"
      style={{ width: 34, height: TITLE_BAR_HEIGHT, alignItems: 'center', justifyContent: 'center' }}
      hoverStyle={{
        backgroundColor: color(props.danger ? 'bar-close-hover' : 'bar-hover'),
      }}
    >
      {props.glyph}
    </View>
  )
}
