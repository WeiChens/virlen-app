// 品牌标（标题栏与欢迎态共用）：logo 资源只有这一处引用。
//
// 它是位图而不是 `Icon` 里那套 SVG：这是品牌图，不走 `tintColor`，深浅色都同一张。
//
// 只有欢迎态开入场动效（桌面端 `welcome-logo-show`：scale 0.8 → 1.1 → 1 + 淡入 500ms）。
// 标题栏那个**不要**开：窗口条每开一次窗就闪一下，比不动更吵。

import { Image } from 'nsh'
import { logoInMotion } from './motion'
import logo from './icons/logo.png'

export interface LogoProps {
  /** 边长（点）。 */
  size: number
  /** 入场动效（只在欢迎态开，见文件头）。 */
  animateIn?: boolean
}

export function Logo(props: LogoProps) {
  const motion = props.animateIn ? logoInMotion() : null
  return (
    <Image
      src={logo}
      style={{ width: props.size, height: props.size, ...(motion ? motion.style : {}) }}
    />
  )
}
