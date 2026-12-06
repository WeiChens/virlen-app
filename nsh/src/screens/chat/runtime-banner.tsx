// 运行态的横条（error / paused / compacting），M7 换成 ui/Banner。
//
// 只投影、不解释：`error` 的文案是电脑侧的原文（那边知道是余额、鉴权还是限流），
// 本端转述只会丢信息。何时消失也归电脑侧（它在下一次 send 时清）。

import { View } from 'nsh'
import type { RuntimeDTO } from '../../shared/remote/index'
import { runtimeBanners } from '../../domain/runtime-view'
import { Banner } from '../../ui'

export function RuntimeBanners(props: { runtime: () => RuntimeDTO }) {
  const banners = () => runtimeBanners(props.runtime())
  return (
    <View>
      {banners().map((banner) => (
        <Banner text={banner.text} variant={banner.kind === 'error' ? 'error' : 'info'} />
      ))}
    </View>
  )
}
