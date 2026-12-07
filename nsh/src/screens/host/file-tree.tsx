// 侧栏的工作区文件树（19 D1 的「将来」兑现）：只读、懒加载、按扩展名出图标。
//
// 只做「看得见工作目录里有什么」这一件事：
// - 不做拖拽 / 重命名 / 删除（写操作走另一套能力，还要审批）；
// - 不做预览（桌面端 25 个预览器 + three.js / Monaco，见 19 D2）；
// - 不做 `@` 路径补全（它吃同一份列表，是下一批，见 19 D3）。
//
// 行是**拍平**的（`domain/file-tree.ts`）：折叠的目录不出行，展开的目录把自己的孩子摊在下面，
// 缩进按 `depth` 算 —— 这样一个 `List` 就画完了（虚拟化与回收都还是 `List` 那一份）。
//
// 点目录 = 展开 / 收起（收起不清缓存：再展开不再读盘）；点文件 = 什么都不做 ——
// 没有预览可给，假按钮比没有按钮更糟。读失败的那一行点一下就重试。

import { List, Text, View, effect, signal } from 'nsh'
import {
  baseNameOfPath,
  fileIconOf,
  FILE_LIST_MAX_ENTRIES,
  type TreeRow,
  type TreeRowEntry,
  type TreeRowStatus,
} from '../../domain/file-tree'
import { copy } from '../../domain/copy'
import type { HostStore } from '../../state/host'
import { Icon, IconButton } from '../../ui'
import { RADIUS_SM, color, font } from '../../ui/tokens'

/** 树的高度：固定值而不是 `flex` —— 上面那份会话表才是这一栏的主内容，树只在它下面占一条。 */
const TREE_HEIGHT = 240
/** 每层缩进 12；超过 6 层不再缩（再缩就只剩几个字了）。 */
const INDENT = 12
const MAX_INDENT_DEPTH = 6

export interface HostFileTreeProps {
  store: HostStore
  /** 当前会话 id（`null` = 没有会话 → 整块不画） */
  sessionId: () => string | null
}

export function HostFileTree(props: HostFileTreeProps) {
  const tree = props.store.fileTree
  /** 折叠态：默认展开 —— 这是本端唯一能看见工作目录的地方。 */
  const open = signal(true)

  // 换会话 = 换一棵树（展开态与缓存都清），随后拉根目录那一层
  effect(() => {
    const sessionId = props.sessionId()
    tree.bind(sessionId)
    if (sessionId && open()) void tree.ensure('')
  })

  /** 头部那个名字：工作目录的末段（绝对路径的末段就是目录名）。 */
  const rootLabel = (): string => {
    const workspace = (props.store.current()?.workspace ?? props.store.info()?.workspace ?? '').trim()
    return baseNameOfPath(workspace) || copy.hostWorkspaceTitle
  }
  const rows = (): TreeRow[] => tree.rows()
  const total = (): number => tree.totalOf('') ?? 0

  return (
    <View testID="host-file-tree" style={{ borderTopWidth: 1, borderColor: color('border') }}>
      <View style={{ flexDirection: 'row', alignItems: 'center', height: 32, paddingHorizontal: 6 }}>
        {/* 折叠头：箭头 + 目录图标 + 名字（点任一处都能折叠，唯「重新读取」是单独一颗） */}
        <View
          testID="host-file-tree-head"
          onPress={() => open.set(!open())}
          hoverStyle={{ backgroundColor: color('accent') }}
          style={{
            flex: 1,
            minWidth: 0,
            flexDirection: 'row',
            alignItems: 'center',
            gap: 6,
            height: 26,
            paddingHorizontal: 4,
            borderRadius: RADIUS_SM,
          }}
        >
          <View
            style={{
              width: 14,
              height: 14,
              alignItems: 'center',
              justifyContent: 'center',
              transform: `rotate(${open() ? 0 : -90}deg)`,
              transitionProperty: 'transform',
              transitionDuration: 200,
            }}
          >
            <Icon name="chevron-down" size={14} color={color('muted-foreground')} />
          </View>
          <Icon name="folder" size={14} color={color('muted-foreground')} />
          <Text
            class="text-foreground"
            style={{ flexShrink: 1, fontSize: font('sm'), fontWeight: 600, numberOfLines: 1 }}
          >
            {rootLabel()}
          </Text>
        </View>
        {open() ? (
          <IconButton
            testID="host-file-tree-reload"
            name="reload"
            label={copy.hostFilesReload}
            size={24}
            iconSize={13}
            onPress={() => void tree.reload('')}
          />
        ) : null}
      </View>

      {open() ? (
        <View>
          <View style={{ height: TREE_HEIGHT }} testID="host-file-tree-body">
            <List
              class="flex-1"
              testID="host-file-tree-list"
              contentClass="px-1 pb-1"
              each={rows()}
              keyExtractor={(row) => `${row.kind}:${row.path}`}
              children={(row) => (
                <TreeRowView
                  row={() => rowOf(row)}
                  onToggle={(path) => void tree.toggle(path)}
                  onRetry={(path) => void tree.reload(path)}
                />
              )}
            />
          </View>
          {total() > 0 ? (
            <Text
              testID="host-file-tree-truncated"
              class="text-muted-foreground"
              style={{ paddingHorizontal: 10, paddingBottom: 6, fontSize: font('2xs'), numberOfLines: 1 }}
            >
              {copy.hostFilesTruncated(FILE_LIST_MAX_ENTRIES, total())}
            </Text>
          ) : null}
        </View>
      ) : null}
    </View>
  )
}

/** 取值函数 → 值（`List` 回收后重新读，写法同侧栏的会话行）。 */
const rowOf = (row: () => TreeRow): TreeRow => row()

/**
 * 一行：目录（带箭头）/ 文件 / 状态（读取中 · 空 · 出错）。
 *
 * `row` 传取值函数而不是值：`List` 会把单元格回收成另一行，传值就只画第一次那一行。
 * 状态行的箭头槽留空（不画假箭头）—— 只有目录能展开这件事得看得出来。
 */
function TreeRowView(props: {
  row: () => TreeRow
  onToggle: (path: string) => void
  onRetry: (path: string) => void
}) {
  const entry = (): TreeRowEntry | null => {
    const row = props.row()
    return row.kind === 'entry' ? row : null
  }
  const status = (): TreeRowStatus | null => {
    const row = props.row()
    return row.kind === 'status' ? row : null
  }
  const already = (): TreeRowEntry => entry() ?? EMPTY_ROW
  const indent = (): number => Math.min(props.row().depth, MAX_INDENT_DEPTH) * INDENT
  const statusText = (): string => {
    const current = status()
    if (!current) return ''
    if (current.status === 'error') return current.message ?? copy.hostFilesFailed
    if (current.status === 'empty') return copy.hostFilesEmpty
    return copy.hostFilesLoading
  }

  return (
    <View
      testID={`host-file-${props.row().kind === 'status' ? 'status-' : ''}${props.row().path}`}
      onPress={() => {
        const current = entry()
        if (current?.isDir) props.onToggle(current.path)
        if (status()?.status === 'error') props.onRetry(props.row().path)
      }}
      hoverStyle={status()?.status === 'error' ? undefined : { backgroundColor: color('accent') }}
      style={{
        flexDirection: 'row',
        alignItems: 'center',
        height: 24,
        gap: 5,
        borderRadius: RADIUS_SM,
        paddingLeft: 4 + indent(),
        paddingRight: 6,
      }}
    >
      {status() !== null ? (
        <Text
          class={status()?.status === 'error' ? 'text-destructive' : 'text-muted-foreground'}
          style={{ fontSize: font('xs'), numberOfLines: 1 }}
        >
          {statusText()}
        </Text>
      ) : (
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 5, flex: 1, minWidth: 0 }}>
          {/* 箭头槽恒占 12：目录与文件的名字才会对齐在同一列 */}
          <View
            style={{
              width: 12,
              height: 12,
              alignItems: 'center',
              justifyContent: 'center',
              transform: `rotate(${already().expanded ? 0 : -90}deg)`,
              transitionProperty: 'transform',
              transitionDuration: 150,
            }}
          >
            {already().isDir ? (
              <Icon name="chevron-down" size={11} color={color('muted-foreground')} />
            ) : null}
          </View>
          <Icon
            name={fileIconOf(already().name, already().isDir)}
            size={13}
            color={color('muted-foreground')}
          />
          <Text
            class="text-foreground"
            style={{ flexShrink: 1, fontSize: font('xs'), numberOfLines: 1 }}
          >
            {already().name}
          </Text>
        </View>
      )}
    </View>
  )
}

/** 回收成状态行时的占位：`already()` 只在 `status() === null` 的分支里被读。 */
const EMPTY_ROW: TreeRowEntry = { kind: 'entry', path: '', name: '', depth: 0, isDir: false, expanded: false }
