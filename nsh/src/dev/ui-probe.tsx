// 控件层的两个运行时假设（不在 App 的模块图里，不打包）。
//
// 这两条都**不会**在类型检查或构建里暴露，坏掉只表现为「颜色不对」：
// 1. `class` 的表达式重算后**真的**会改变外观（`flat → tool`）；
// 2. theme.json 里的自定义语义色（`accent` / `tool` / `warning-soft` …）能当作类名用。
//
// 之所以要钉住第 1 条：控件层把变体写成 `lookOf()` 这种函数（`ui/button.tsx` / `ui/card.tsx`
// 的头注释），前提就是「属性表达式重算 = 外观跟着变」。若哪天它不成立，
// 表现是「选中了但底色不变」，而没有任何报错。

import { Image, mount, signal, Text, View } from 'nsh'
import { TextView } from 'nsh/base'
import { Window } from 'nsh/desktop'

/** 16×16 纯红 PNG：`<Image>` 的「不给宽高」行为要一张真字节的图才测得出来。 */
const PNG_DATA_URL =
  'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAABAAAAAQCAYAAAAf8/9hAAAAGUlEQVR42mP4z8DwnxLMMGrAqAGjBgwXAwAwxP4QisZM5QAAAABJRU5ErkJggg=='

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
      {/* 带 alpha 的 token（`#f1f1f3e5`）：助手气泡底色就它 —— 8 位十六进制能不能当类名用，
          坏了只表现为「气泡透明」，所以钉一条。 */}
      <View testID="assistant-bubble" class="bg-assistant-bubble">
        <Text>assistant</Text>
      </View>
      {/* 气泡里的图片只给上限（`maxHeight` / `maxWidth`）、不给宽高：能不能按原比例自适应
          决定「图片条」怎么写。坏掉的表现是「图没了」或「图撑破气泡」，都不报错。 */}
      <Image
        testID="image-natural"
        src={PNG_DATA_URL}
        style={{ maxHeight: 210, maxWidth: '100%' }}
      />
      {/* 只给上限 + 不拉伸（`alignSelf: flex-start`）：拿自然尺寸的关键是不是「被拉满」 */}
      <Image
        testID="image-fit"
        src={PNG_DATA_URL}
        style={{ maxHeight: 210, maxWidth: '100%', alignSelf: 'flex-start' }}
      />
      {/* 显式比例 + 只给高（拿到原图尺寸之后的气泡图写法） */}
      <Image
        testID="image-ratio"
        src={PNG_DATA_URL}
        style={{ height: 210, aspectRatio: "1/1", alignSelf: 'flex-start' }}
      />
      {/* 悬停显形：`group` + 子元素 `group-hover:opacity-100` —— 消息动作条与工具卡箭头都靠它。
          `List` 回收单元格，行里不能建 signal，所以「悬停才出现」只能走这条class 路。 */}
      <View testID="hover-group" class="group" style={{ padding: 8 }}>
        <View testID="hover-child" class="opacity-0 group-hover:opacity-100" style={{ padding: 4 }}>
          <Text>actions</Text>
        </View>
      </View>
      {/* `style` 里的表达式会不会跟着 signal 重算 —— 长正文折叠的 `maxHeight` / `overflow`
          全押在它上面（值随「展开态」与窗高变）。坏掉的表现是「点了显示更多但高度不变」，
          不报错、也不影响 `class`（那是另一条通道，上面已钉）。 */}
      <View testID="style-live" style={{ height: flip() ? 40 : 10 }} />
      {/* 软换行（13 篇 §9 第 12 条）：桌面端 `.md-p { white-space: pre-wrap }` 把正文里的
          单个换行保留成换行，本端框架按 CommonMark 并成空格 —— `domain/soft-break.ts` 就是
          为补这一条而生的预处理，所以「哪种写法才算换行」必须钉死，否则它改的是空气。
          三个都只给宽不给高：高度就是行数 × 22。 */}
      <View testID="md-soft" style={{ width: 300 }}>
        <TextView markdown={'第一行\n第二行\n第三行'} styles={{ root: { fontSize: 14, lineHeight: 22 } }} />
      </View>
      <View testID="md-hard-space" style={{ width: 300 }}>
        <TextView
          markdown={'第一行  \n第二行  \n第三行'}
          styles={{ root: { fontSize: 14, lineHeight: 22 } }}
        />
      </View>
      <View testID="md-hard-slash" style={{ width: 300 }}>
        <TextView
          markdown={'第一行\\\n第二行\\\n第三行'}
          styles={{ root: { fontSize: 14, lineHeight: 22 } }}
        />
      </View>
    </View>
  )
}

mount(() => (
  <Window id="main">{Probe}</Window>
))
