// 品牌标（标题栏与欢迎态共用）：logo 资源只有这一处引用。
//
// 它是位图而不是 `Icon` 里那 7 个 SVG：这是品牌图，不跟 `tintColor` 走，深浅色都同一张。

import { Image } from 'nsh'
import logo from './icons/logo.png'

export interface LogoProps {
  /** 边长（点）。 */
  size: number
}

export function Logo(props: LogoProps) {
  return <Image src={logo} style={{ width: props.size, height: props.size }} />
}
