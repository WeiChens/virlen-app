// 右侧抽屉（设置这类「全局、与当前会话无关」的面板）：底座是 `nsh/base` 的 `Sheet`。
//
// 与主区面板的分工：面板切的是「主区看什么」（会话级），抽屉是**盖在主区上**的模态层 ——
// 遮罩吃掉点击、Esc / 点遮罩关闭、焦点困在面板内且关闭后还回原处，全由 `Sheet` 保证。
// 与桌面端 `settings-view` 同形：右侧贴边、默认 680 宽、左侧一列分组导航（见 `NavTabs`）。
//
// ⚠️ `Sheet` 自己**不带外观**（与 `Dialog` 同一口径）：描边、底色、宽度、头部都得在这里给。
// 不给 `popupStyle` 的宽度时它是内容宽 —— 右侧抽屉会缩成一条。
//
// 动效不自绘：面板从右滑入、遮罩淡入是 `Sheet` 的原生过渡（减动效时直接落位，见 DESIGN.md §5）。

import { Text, View } from 'nsh'
import type { JSX } from 'nsh'
import { Sheet } from 'nsh/base'
import { IconButton } from './icon-button'
import { color, font, shadowDrawer } from './tokens'

export interface DrawerProps {
  open: boolean
  /** 开合（Esc、点遮罩、关闭键都会走到这里）；`open` 由调用方持有。 */
  onOpenChange?: (open: boolean) => void
  /** 真关了（含滑出结束）：受控时把 `open` 放下来。 */
  onClose?: () => void
  /** 标题：屏幕阅读器把它当对话框的名字。 */
  title: string
  /** 关闭键的屏幕阅读器文案（没有文字的按钮不能只靠图标）。 */
  closeLabel: string
  /** 面板宽度（点）；默认 680，与桌面端设置面板同宽。 */
  width?: number
  /**
   * 顶边内缩（点）：标题栏高（桌面端面板从 `top: 30px` 起，窗口按钮不被盖住）。
   * 不给就铺满整窗。
   */
  topInset?: number
  testID?: string
  children?: JSX.Element
}

export function Drawer(props: DrawerProps) {
  return (
    <Sheet
      open={props.open}
      onOpenChange={(event) => props.onOpenChange?.(event.open)}
      onClose={() => props.onClose?.()}
      side="right"
      accessibilityLabel={props.title}
      // 遮罩用 token（暗色档更深：50% → 70%，见 02 篇 §3 第 10 条）
      backdropStyle={{ backgroundColor: color('overlay') }}
      popupClass="bg-background"
      popupStyle={{
        width: props.width ?? 680,
        maxWidth: '100%',
        ...(props.topInset ? { top: props.topInset } : {}),
        borderLeftWidth: 1,
        borderLeftColor: color('border'),
        // 带方向的投影：向左侧投，暗示「从右边推进来」
        boxShadow: shadowDrawer(),
      }}
    >
      {/* 面板是一列：头部固定，内容区自己滚（滚动归调用方，因为每个抽屉的列宽不同）。
           testID 挂在这里而不是 `Sheet` 上：`Sheet` 的这一层不是可查询的视图。 */}
      <View testID={props.testID} style={{ flex: 1 }}>
        <View
          style={{
            flexDirection: 'row',
            alignItems: 'center',
            gap: 8,
            paddingHorizontal: 16,
            paddingVertical: 10,
            borderBottomWidth: 1,
            borderBottomColor: color('border'),
          }}
        >
          <Text
            testID={props.testID ? `${props.testID}-title` : undefined}
            class="text-foreground"
            style={{ flex: 1, fontSize: font('lg'), fontWeight: 600, numberOfLines: 1 }}
          >
            {props.title}
          </Text>
          <IconButton
            testID={props.testID ? `${props.testID}-close` : undefined}
            name="close"
            label={props.closeLabel}
            size={28}
            onPress={() => props.onOpenChange?.(false)}
          />
        </View>
        {props.children}
      </View>
    </Sheet>
  )
}
