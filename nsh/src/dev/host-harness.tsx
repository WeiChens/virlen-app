// 开发用外壳（不在 App 的模块图里，`nsh build` 不会打包它）。
//
// 目的：让本机模式的两屏在**真窗口之前**也有可点的断言 —— 新建会话、输入、发送、
// 工具卡出现、正文出现。这几处坏掉都只表现为「界面不动」，类型检查与 build 都看不出来。
//
// 它不模拟引擎：`HostStore` 内部就是真的 `HostEngine`（无头 runner 下 dataDir 为 null
// → Rust 侧用系统临时目录，见 docs/nsh-client/08 §4.6），没配置模型时走演示 Provider。

import { mount, View } from 'nsh'
import { HostScreen } from '../screens/host'
import { HostStore } from '../state/host'

const store = new HostStore({ dataDir: '' })
void store.open()

function Harness() {
  return (
    <View class="flex-1">
      <HostScreen store={store} onOpenConnect={() => {}} onOpenDiagnostics={() => {}} />
    </View>
  )
}

mount(() => <Harness />)
