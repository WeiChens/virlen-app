// 模型气泡（桌面端 `ModelSwitcher` 的下拉内容，15 篇 §1 小差异第 3 条的落地）。
//
// 为什么要有这一层：模型按钮过去点开的是**主区面板**，理由是「一期没有通用弹层」。那个理由
// 已经不成立 —— `nsh/base` 的 `Popover` 自带锚点、点外关闭、Escape、进出场与「另一侧没空间就
// 翻转」。而模型切换是**高频、轻量**的动作，铺满主区太重。
//
// 键盘是这层的核心（桌面端下拉的全部手感）：
// - `Input` 的 `onKeyPress` 只报「typed text / Backspace / Enter」，**方向键没有通道**；
// - 所以用 `keymap.bind(…, { when: 'always', overFocused: true })` —— 探针实测：检索框聚焦时
//   ↑↓ / Enter **确实会到**这里，且输入框自己的 Enter 被抢走（不会顺手提交）；
// - 探针同时证实一条平台差异：**点外面关闭在无头里不生效、真机生效**。所以界面用例不要拿
//   「点外」当判据（见 `host-shell-harness` 里那条用例的注释）。
//
// 光标滚动用 `List` 的 `scrollToIndex`（原生按测量到的行高算），每按一格把光标行放到中间：
// 桌面端是「只滚到看得见」，本端这样写是因为**行高固定 30**，居中不会跳（相邻行差一格）。

import { Input } from 'nsh/base'
import { List, Text, View, effect, keymap, signal } from 'nsh'
import type { ListRef } from 'nsh'
import { copy } from '../../domain/copy'
import { filterModelOptions } from '../../domain/model-options'
import type { HostStore } from '../../state/host'
import { RADIUS_SM, color, font } from '../../ui'
import { Icon } from '../../ui/icon'

/** 每一行的高度（组头 / 模型 / 空态同一档）：`scrollToIndex` 与 `estimatedItemSize` 都按它。 */
const ROW_H = 30
/** 列表区高度（桌面端 `.model-dropdown` 的 `max-height: 380` 减去检索区与底部入口）。 */
const LIST_H = 300

interface PickerRow {
  key: string
  kind: 'group' | 'model' | 'empty'
  /** 组头是供应商名，模型行是模型名，空态是一句提示 */
  text: string
  providerId: string
  /** 模型行在 `flat` 里的下标（其余行 -1） */
  flatIndex: number
  /** 模型行：当前会话正在用的那个 */
  current: boolean
  /** 模型行：这家没配密钥（点了也会失败，与主区面板同一口径） */
  disabled: boolean
  /** 组头：这一家没配密钥（挂一个小标，省得点进去才发现） */
  noKey: boolean
}

export interface HostModelPickerProps {
  store: HostStore
  /** 选中一个模型（关气泡由父层做，父层才知道自己还开着别的什么） */
  onPick: (providerId: string, modelId: string) => void
  /** 「模型设置与推理强度」：主区面板还留着推理强度与 Provider 管理 */
  onOpenSettings: () => void
}

export function HostModelPicker(props: HostModelPickerProps) {
  const store = props.store
  const keyword = signal('')
  /** 键盘光标：`filtered().flat` 的下标，-1 = 无 */
  const cursor = signal(initialCursor())
  let list: ListRef | null = null

  // 组件体只跑一次 → 画面上的东西一律写成函数，让绑定重算时现读
  const providers = () => store.catalog().filter((provider) => provider.enabled)
  const filtered = () => filterModelOptions(providers(), keyword())

  const isCurrent = (providerId: string, model: string): boolean => {
    const session = store.current()
    if (session?.providerId) return session.providerId === providerId && session.model === model
    const selected = store.selected()
    return selected !== null && selected.providerId === providerId && selected.modelId === model
  }

  function initialCursor(): number {
    const session = store.current()
    const providerId = session?.providerId ?? store.selected()?.providerId ?? ''
    const model = session?.model ?? store.selected()?.modelId ?? ''
    if (!providerId) return -1
    const all = filterModelOptions(
      store.catalog().filter((provider) => provider.enabled),
      '',
    ).flat
    return all.findIndex((option) => option.providerId === providerId && option.model === model)
  }

  const rows = (): PickerRow[] => {
    const out: PickerRow[] = []
    for (const group of filtered().groups) {
      const provider = providers().find((item) => item.id === group.providerId)
      const noKey = provider ? !provider.hasKey : false
      out.push({
        key: `g:${group.providerId}`,
        kind: 'group',
        text: group.providerName,
        providerId: group.providerId,
        flatIndex: -1,
        current: false,
        disabled: false,
        noKey,
      })
      if (group.models.length === 0) {
        out.push({
          key: `e:${group.providerId}`,
          kind: 'empty',
          text: copy.hostModelGroupEmpty,
          providerId: group.providerId,
          flatIndex: -1,
          current: false,
          disabled: false,
          noKey,
        })
        continue
      }
      group.models.forEach((model, index) => {
        out.push({
          key: `m:${group.providerId}:${model}`,
          kind: 'model',
          text: model,
          providerId: group.providerId,
          flatIndex: group.start + index,
          current: isCurrent(group.providerId, model),
          disabled: noKey,
          noKey,
        })
      })
    }
    return out
  }

  /** 组头的行下标（`List` 的吸顶头；桌面端 `.dropdown-provider-header` 也是 sticky）。 */
  const stickyRows = (): number[] =>
    rows().reduce<number[]>((out, row, index) => {
      if (row.kind === 'group') out.push(index)
      return out
    }, [])

  const rowOfFlat = (flatIndex: number): number =>
    rows().findIndex((row) => row.kind === 'model' && row.flatIndex === flatIndex)

  const scrollTo = (flatIndex: number): void => {
    const row = rowOfFlat(flatIndex)
    if (row >= 0) list?.scrollToIndex({ index: row, animated: false, viewPosition: 0.5 })
  }

  const setKeyword = (next: string): void => {
    keyword.set(next)
    // 关键词一变光标回到第一条匹配（可以立刻回车）；与桌面端 `changeKeyword` 同口径
    const hits = filterModelOptions(providers(), next).flat.length
    cursor.set(hits > 0 ? 0 : -1)
  }

  const move = (delta: number): void => {
    const total = filtered().flat.length
    if (total === 0) return
    const at = cursor()
    const next = at < 0 ? (delta > 0 ? 0 : total - 1) : Math.min(total - 1, Math.max(0, at + delta))
    cursor.set(next)
    scrollTo(next)
  }

  const pick = (flatIndex: number): void => {
    const option = filtered().flat[flatIndex]
    if (!option) return
    const provider = providers().find((item) => item.id === option.providerId)
    if (provider && !provider.hasKey) return
    props.onPick(option.providerId, option.model)
  }

  // 气泡内容只在开着时存在 → 方向键随它绑、随它解（关掉就把键还给输入框）
  //
  // 为什么不绑 escape：探针实测 **Escape 被框架的 Popover 先消费**（`closeOnEscape` 只能控制
  // 关不关，不能把键放行），所以「第一下清词」做不了 —— Escape 直接关，清词用检索框右侧的 ×。
  effect(() => {
    const off = keymap.bind(
      {
        up: () => move(-1),
        down: () => move(1),
        enter: () => pick(cursor() >= 0 ? cursor() : 0),
      },
      { when: 'always', overFocused: true },
    )
    return () => off()
  })

  if (providers().length === 0) {
    return (
      <View testID="host-model-popover" style={{ width: 300, padding: 14, gap: 6 }}>
        <Text class="text-foreground" style={{ fontSize: font('sm'), fontWeight: 600 }}>
          {copy.hostModelNoProvider}
        </Text>
        <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
          {copy.hostModelNoProviderHint}
        </Text>
        <View
          testID="host-model-setup"
          onPress={props.onOpenSettings}
          hoverStyle={{ backgroundColor: color('accent') }}
          style={{
            marginTop: 4,
            height: 28,
            paddingHorizontal: 10,
            borderRadius: RADIUS_SM,
            flexDirection: 'row',
            alignItems: 'center',
            gap: 4,
            alignSelf: 'flex-start',
          }}
        >
          <Text class="text-primary" style={{ fontSize: font('sm') }}>
            {copy.hostModelMore}
          </Text>
          <Icon name="chevron-right" size={10} color={color('primary')} />
        </View>
      </View>
    )
  }

  return (
    <View testID="host-model-popover" style={{ width: 300 }}>
      <View
        style={{
          flexDirection: 'row',
          alignItems: 'center',
          gap: 6,
          padding: 8,
          borderBottomWidth: 1,
          borderColor: color('border'),
        }}
      >
        <Icon name="search" size={12} color={color('muted-foreground')} />
        <Input
          testID="host-model-search"
          // 打开即聚焦检索框：省掉「先点开、再点一下输入框」这一步（桌面端同）
          autoFocus={true}
          value={keyword()}
          placeholder={copy.hostModelSearch}
          accessibilityLabel={copy.hostModelSearch}
          class="bg-transparent text-foreground"
          style={{
            flex: 1,
            height: 22,
            paddingHorizontal: 0,
            paddingVertical: 0,
            fontSize: font('sm'),
            placeholderColor: color('muted-foreground'),
            caretColor: color('primary'),
          }}
          onChange={(e) => setKeyword(e.value)}
        />
        {keyword() ? (
          <View
            testID="host-model-search-clear"
            accessibilityLabel={copy.hostModelSearchClear}
            onPress={() => setKeyword('')}
            hoverStyle={{ backgroundColor: color('accent') }}
            style={{
              width: 16,
              height: 16,
              borderRadius: 8,
              alignItems: 'center',
              justifyContent: 'center',
            }}
          >
            <Icon name="close" size={10} color={color('muted-foreground')} />
          </View>
        ) : null}
      </View>

      {filtered().flat.length === 0 ? (
        <View testID="host-model-no-match" style={{ height: ROW_H, justifyContent: 'center', paddingHorizontal: 14 }}>
          <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
            {copy.hostModelNoMatch(keyword().trim())}
          </Text>
        </View>
      ) : (
        <List
          ref={(node) => {
            list = node
          }}
          testID="host-model-list"
          style={{ height: LIST_H }}
          each={rows()}
          keyExtractor={(row) => row.key}
          estimatedItemSize={ROW_H}
          stickyHeaderIndices={stickyRows()}
        >
          {(row) => <PickerRowView row={row()} cursor={cursor} onPick={pick} />}
        </List>
      )}

      <View
        testID="host-model-more"
        onPress={props.onOpenSettings}
        hoverStyle={{ backgroundColor: color('accent') }}
        style={{
          height: 32,
          paddingHorizontal: 14,
          borderTopWidth: 1,
          borderColor: color('border'),
          flexDirection: 'row',
          alignItems: 'center',
          gap: 4,
        }}
      >
        <Text class="text-muted-foreground" style={{ flex: 1, fontSize: font('xs'), numberOfLines: 1 }}>
          {copy.hostModelMore}
        </Text>
        <Icon name="chevron-right" size={10} color={color('muted-foreground')} />
      </View>
    </View>
  )
}

/** 一行：组头 / 模型 / 「暂无模型」三档，高度统一 30（`scrollToIndex` 的估算依据）。 */
function PickerRowView(props: {
  row: PickerRow
  cursor: () => number
  onPick: (flatIndex: number) => void
}) {
  const row = props.row
  if (row.kind === 'group') {
    return (
      <View
        style={{
          height: ROW_H,
          paddingHorizontal: 14,
          flexDirection: 'row',
          alignItems: 'center',
          gap: 6,
          backgroundColor: color('popover'),
          borderTopWidth: 1,
          borderBottomWidth: 1,
          borderColor: color('border-light'),
        }}
      >
        <Text
          class="text-muted-foreground"
          style={{ flex: 1, fontSize: font('sm'), fontWeight: 600, numberOfLines: 1 }}
        >
          {row.text}
        </Text>
        {row.noKey ? (
          <Text class="text-destructive" style={{ fontSize: font('xs') }}>
            {copy.hostProviderNoKey}
          </Text>
        ) : null}
      </View>
    )
  }
  if (row.kind === 'empty') {
    return (
      <View style={{ height: ROW_H, paddingLeft: 28, paddingRight: 14, justifyContent: 'center' }}>
        <Text class="text-muted-foreground" style={{ fontSize: font('sm'), numberOfLines: 1 }}>
          {row.text}
        </Text>
      </View>
    )
  }

  const active = (): boolean => row.current
  const focus = (): boolean => props.cursor() === row.flatIndex
  return (
    <View
      testID={`host-model-pick-${row.providerId}-${row.text}`}
      accessibilityLabel={row.disabled ? `${row.text}（${copy.hostProviderNoKey}）` : row.text}
      onPress={row.disabled ? undefined : () => props.onPick(row.flatIndex)}
      hoverStyle={row.disabled ? undefined : { backgroundColor: color('accent') }}
      style={{
        height: ROW_H,
        paddingLeft: 28,
        paddingRight: 14,
        flexDirection: 'row',
        alignItems: 'center',
        gap: 8,
        // 当前模型压过光标（桌面端 `.active` 在 `.is-cursor` 之后声明）
        backgroundColor: active()
          ? color('accent-strong')
          : focus()
            ? color('accent')
            : 'transparent',
      }}
    >
      <Text
        class={row.disabled || active() ? 'text-muted-foreground' : 'text-foreground'}
        style={{ flex: 1, fontSize: font('base'), numberOfLines: 1 }}
      >
        {row.text}
      </Text>
      {row.current ? <Icon name="check" size={12} color={color('primary')} /> : null}
    </View>
  )
}
