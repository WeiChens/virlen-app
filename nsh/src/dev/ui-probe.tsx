// 控件层的两个运行时假设（不在 App 的模块图里，不打包）。
//
// 这两条都**不会**在类型检查或构建里暴露，坏掉只表现为「颜色不对」：
// 1. `class` 的表达式重算后**真的**会改变外观（`flat → tool`）；
// 2. theme.json 里的自定义语义色（`accent` / `tool` / `warning-soft` …）能当作类名用。
//
// 之所以要钉住第 1 条：控件层把变体写成 `lookOf()` 这种函数（`ui/button.tsx` / `ui/card.tsx`
// 的头注释），前提就是「属性表达式重算 = 外观跟着变」。若哪天它不成立，
// 表现是「选中了但底色不变」，而没有任何报错。

import { mount, signal, Text, View } from 'nsh'
import { Window } from 'nsh/desktop'

function Probe() {
  const flip = signal(false)
  return (
    <View class="flex-1 bg-background">
      <View testID="toggle" onPress={() => flip.set(!flip())}>
        <Text>toggle</Text>
      </View>
      <View testID="by-class" class={flip() ? 'bg-tool' : 'bg-card'}>
        <Text>class</Text>
      </View>
      <View testID="accent" class="bg-accent">
        <Text>accent</Text>
      </View>
      <View testID="warning" class="bg-warning-soft">
        <Text>warning</Text>
      </View>
    </View>
  )
}

mount(() => (
  <Window id="main">{Probe}</Window>
))
