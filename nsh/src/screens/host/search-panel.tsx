// 本机模式的消息检索（桌面端 Ctrl+P 那个弹窗的等价物）：跨会话 / 会话内两种范围，命中按时间倒序。
//
// 它占主区（与模型 / Provider 面板同一套切法）而不是弹层：nsh 一期没有通用弹出层控件，
// 而检索要一列可点的结果，塞进弹层反而要多写一套定位与关闭。
//
// 数据只从引擎来（`SessionRepo::search_messages`）：本页**不**在已加载的消息里自己找 ——
// 那样只能搜到当前会话，而「上次在哪个会话里说过这件事」正是检索的主要用途。

import { List, Text, View, keymap, signal } from 'nsh'
import { timeFormat } from '../../copied/time'
import { copy } from '../../domain/copy'
import { highlightSegments } from '../../domain/search-highlight'
import type { HostSearchHit, HostSearchRole, HostStore } from '../../state/host'
import { Badge, Button, EmptyState, TextField } from '../../ui'
import { font, RADIUS, color } from '../../ui/tokens'

export interface HostSearchPanelProps {
  store: HostStore
  /** 点一条命中：打开它所在的会话并滚过去（由页面接，面板不管跳转细节）。 */
  onOpen: (hit: HostSearchHit) => void
  /** 关面板（Escape 退到底时用；由页面切回对话区）。 */
  onClose: () => void
}

/** 范围：`all` = 跨会话，`session` = 只看当前会话（没有当前会话时这颗按钮不出现）。 */
type Scope = 'all' | 'session'

/**
 * 角色分段（顺序照桌面端检索弹窗）。`all` 不传角色，其余原样交给引擎。
 *
 * 写成函数：标签跟着界面语言变（模块顶层只求值一次的话，切语言后它们不跟）。
 */
const roles = (): { key: HostSearchRole; label: string; testID: string }[] => [
  { key: 'all', label: copy.hostSearchRoleAll, testID: 'host-search-role-all' },
  { key: 'user', label: copy.hostSearchRoleUser, testID: 'host-search-role-user' },
  { key: 'assistant', label: copy.hostSearchRoleAssistant, testID: 'host-search-role-assistant' },
  { key: 'tool', label: copy.hostSearchRoleTool, testID: 'host-search-role-tool' },
]

export function HostSearchPanel(props: HostSearchPanelProps) {
  const store = props.store
  const query = signal('')
  const scope = signal<Scope>('all')
  const role = signal<HostSearchRole>('all')
  /** 输入法组合期：组合中的 Escape 是取消选字，不是「清空 / 关闭」。 */
  const composing = signal(false)

  /**
   * Escape 逐级退：先清关键词，再关面板。
   *
   * 一次按下就关面板会把「清空重搜」变成「关掉重开」。绑定写在组件体里（随面板卸载一起没），
   * 所以对话区里的 Escape 不会落到这里 —— 那边要能取消输入法的组合。
   */
  keymap.bind(
    'escape',
    () => {
      if (composing()) return
      if (query()) {
        query.set('')
        return
      }
      props.onClose()
    },
    { when: 'always' },
  )

  /** 真正的检索：关键词 / 范围 / 角色都从当时的取值算，别把 signal 读进闭包里再延后执行。 */
  const run = (): void => {
    void store.searchMessages(
      query(),
      scope() === 'session' ? (store.current()?.id ?? null) : null,
      role(),
    )
  }

  const switchScope = (next: Scope): void => {
    if (scope() === next) return
    scope.set(next)
    // 换了范围就重算（同一关键词下两种范围的答案不同，等用户再敲一次回车是多余动作）
    if (query().trim()) run()
  }

  const switchRole = (next: HostSearchRole): void => {
    if (role() === next) return
    role.set(next)
    // 同理：换角色必重查（且旧游标要作废 —— 这一点由 store 重置，面板不管）
    if (query().trim()) run()
  }

  const roleLabel = (role: string): string => {
    if (role === 'user') return copy.roleUser
    if (role === 'assistant') return copy.roleAssistant
    if (role === 'tool') return copy.toolFallbackName
    return copy.roleSystem
  }

  const emptyTitle = (): string => {
    if (store.searching()) return copy.hostSearching
    if (!query().trim()) return copy.hostSearchIdle
    return copy.hostSearchNoHits
  }

  return (
    <View class="flex-1" testID="host-search-panel">
      <View style={{ padding: 12, gap: 8 }}>
        <TextField
          testID="host-search-input"
          value={query()}
          placeholder={copy.hostSearchInputPlaceholder}
          submitBehavior="submit"
          onChange={(value) => query.set(value)}
          onComposition={(active) => composing.set(active)}
          onSubmit={() => run()}
        />
        <View style={{ flexDirection: 'row', gap: 6 }}>
          <Button
            testID="host-search-all"
            label={copy.hostSearchScopeAll}
            size="sm"
            variant={scope() === 'all' ? 'secondary' : 'ghost'}
            onPress={() => switchScope('all')}
          />
          {store.current() ? (
            <Button
              testID="host-search-session"
              label={copy.hostSearchScopeSession}
              size="sm"
              variant={scope() === 'session' ? 'secondary' : 'ghost'}
              onPress={() => switchScope('session')}
            />
          ) : null}
        </View>
        <View style={{ flexDirection: 'row', gap: 6 }} testID="host-search-roles">
          {roles().map((item) => (
            <Button
              testID={item.testID}
              label={item.label}
              size="sm"
              variant={role() === item.key ? 'secondary' : 'ghost'}
              onPress={() => switchRole(item.key)}
            />
          ))}
        </View>
      </View>

      {store.searchHits().length === 0 ? (
        <View style={{ flex: 1, paddingHorizontal: 16, paddingTop: 8 }} testID="host-search-empty">
          <EmptyState title={emptyTitle()} />
        </View>
      ) : (
        <List
          class="flex-1"
          contentClass="px-3 pb-3"
          testID="host-search-list"
          each={store.searchHits()}
          keyExtractor={(hit) => `${hit.sessionId}:${hit.id}`}
          children={(hit) => (
            <HitRow hit={hit} roleLabel={roleLabel} query={() => store.searchQuery()} onOpen={props.onOpen} />
          )}
        />
      )}

      {store.searchMore() ? (
        <View style={{ paddingHorizontal: 16, paddingBottom: 10, gap: 6 }} testID="host-search-more">
          <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
            {copy.hostSearchMoreHint}
          </Text>
          <Button
            testID="host-search-more-button"
            label={store.searching() ? copy.hostSearching : copy.hostSearchMore}
            size="sm"
            stretch
            disabled={store.searching()}
            onPress={() => void store.loadMoreSearch()}
          />
        </View>
      ) : null}
    </View>
  )
}

/**
 * 一条命中。
 *
 * 入参是 `List` 给的**取值函数**（单元格会被回收），与侧栏的行同一个纪律。
 */
function HitRow(props: {
  hit: () => HostSearchHit
  roleLabel: (role: string) => string
  /** 高亮用的**生效关键词**（取 store 的，不是输入框里的） */
  query: () => string
  onOpen: (hit: HostSearchHit) => void
}) {
  return (
    <View
      onPress={() => props.onOpen(props.hit())}
      style={{ paddingHorizontal: 10, paddingVertical: 8, gap: 4, borderRadius: RADIUS }}
      hoverStyle={{ backgroundColor: color('accent') }}
      activeStyle={{ opacity: 0.85 }}
    >
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
        <Badge label={props.roleLabel(props.hit().role)} />
        <Text
          class="text-muted-foreground"
          style={{ flex: 1, fontSize: font('xs'), numberOfLines: 1 }}
        >
          {copy.hostSearchMeta(props.hit().sessionTitle, timeFormat(props.hit().timestamp))}
        </Text>
      </View>
      <Text class="text-foreground" style={{ fontSize: font('md'), numberOfLines: 2 }}>
        {/* 命中段是同一段话里的 span（框架的口径）：只上底色 + 加粗，不改字。
            ⚠️ 底色**必须**用 `color('search-hit')`：span 上 `class="bg-<自定义 token>"` 实测不上色
            （同一个类名放在 View 上有效），见 DESIGN §3。 */}
        {highlightSegments(props.hit().text, props.query()).map((segment) =>
          segment.hit ? (
            <Text style={{ backgroundColor: color('search-hit'), fontWeight: 600 }}>
              {segment.text}
            </Text>
          ) : (
            segment.text
          ),
        )}
      </Text>
    </View>
  )
}
