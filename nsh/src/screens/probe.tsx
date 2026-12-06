// 诊断页（M1 的探针搬进来的）：Rust 后台线程的事件经引擎线程 post 回 TSX 的回调。
//
// 它是**回归护栏**而不是产品页面：WebRTC 链路就是这个形状（std::thread → channel →
// 引擎线程 → Callback::post），哪天 nsh 升级改了 Callback 的语义，这里会先红。
// 界面上从连接页底部「诊断」进入。

import { signal, Text, View } from 'nsh'
import { Probe } from 'virlen-nsh-native'
import { copy } from '../domain/copy'
import { AppBar, Button, IconButton, Screen } from '../ui'

const probe = new Probe()

export interface ProbeScreenProps {
  /** 有返回入口时才显示「返回」（M3 起它是二级页，不是死胡同）。 */
  onBack?: () => void
}

export function ProbeScreen(props: ProbeScreenProps) {
  // 组件只跑一次：`[]` 是初值，之后只由 onLine 的回调写入
  const lines = signal<string[]>([])
  probe.onLine((line) => lines.update((all) => [...all, line]))

  return (
    <Screen testID="screen-diagnostics">
      <AppBar
        title={copy.diagnosticsTitle}
        leading={
          props.onBack ? (
            <IconButton name="back" label={copy.back} onPress={props.onBack} />
          ) : undefined
        }
      />
      <View style={{ flex: 1, padding: 20, gap: 12 }}>
        <Text class="text-muted-foreground">{copy.probeLines(lines().length)}</Text>
        <View style={{ flexDirection: 'row', gap: 8 }}>
          <Button label="Start" size="sm" onPress={() => void probe.start()} />
          <Button label="Stop" size="sm" variant="ghost" onPress={() => probe.stop()} />
        </View>
        <Text class="text-foreground">{lines().join('\n') || copy.probeEmpty}</Text>
      </View>
    </Screen>
  )
}
