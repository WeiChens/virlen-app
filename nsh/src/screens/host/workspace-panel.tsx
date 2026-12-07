// 工作目录面板（主区第六屏）：当前目录 + 手填 + 「最近用过」。
//
// 为什么是手填而不是目录选择器：nsh 的文件选择 API（`PickFilesOptions`）只有 multiple / limit /
// filters / maxSize，没有目录模式；`nsh/desktop` 也没有目录对话框。为省一次敲路径多引一个原生
// 对话框 crate 不划算（见 09 §5 P1-8 的备选）。路径校验与「能不能改」全在 Rust
// （`normalize_workspace` / `workspace_change_block`）—— 面板只负责填，不自己比。
//
// 为什么只在会话开始前能改：目录同时是工具的沙盒根、系统提示词里那条路径与项目规则的来源，
// 会话一旦跑过工具，换根就是让两半对话对不上（与桌面端 / CLI 同一语义，Rust 侧的说明见
// `host.rs` 的 `workspace_change_block`）。

import { Scroll, Text, View, signal } from 'nsh'
import { font } from '../../ui/tokens'
import { copy } from '../../domain/copy'
import { recentWorkspaces, type WorkspaceOption } from '../../domain/session-workspace'
import type { HostStore } from '../../state/host'
import { Badge, Button, Card, EmptyState, TextField } from '../../ui'

export interface HostWorkspacePanelProps {
  store: HostStore
  /** 回对话区。 */
  onClose: () => void
  /** 「新建对话」：已有消息的会话不能换目录，出口是另开一条。 */
  onNewSession: () => void
}

export function HostWorkspacePanel(props: HostWorkspacePanelProps) {
  const store = props.store
  const currentPath = (): string => (store.current()?.workspace ?? '').trim()
  const fallback = (): string => (store.info()?.workspace ?? '').trim()
  /** 判据的镜像（权威在 Rust）：有消息 = 已经开始，面板只想「怎么摆」。 */
  const started = (): number => store.messages().length
  /** 目录被删了（`workspaceExists` 由 Rust 现查）：面板说一句实话，不假装没事。 */
  const missing = (): boolean => currentPath() !== '' && store.current()?.workspaceExists === false
  const options = (): WorkspaceOption[] =>
    recentWorkspaces(store.sessions(), {
      currentId: store.current()?.id ?? null,
      current: currentPath(),
      fallback: fallback(),
    })

  return (
    <Scroll class="flex-1" testID="host-workspace-panel">
      <View style={{ width: '100%', maxWidth: 900, alignSelf: 'center', padding: 20, gap: 12 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <Text class="text-foreground" style={{ flex: 1, fontSize: font('xl'), fontWeight: 600 }}>
            {copy.hostWorkspaceTitle}
          </Text>
          <Button
            testID="host-workspace-back"
            label={copy.hostWorkspaceBack}
            size="sm"
            variant="ghost"
            onPress={props.onClose}
          />
        </View>

        <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
          {copy.hostWorkspaceIntro}
        </Text>

        <Card variant="flat" padding="sm">
          <View style={{ gap: 4 }}>
            <Text
              testID="host-workspace-current"
              class="text-foreground"
              style={{ fontSize: font('md') }}
            >
              {currentPath()
                ? copy.hostWorkspaceCurrent(currentPath())
                : copy.hostWorkspaceUnset(fallback())}
            </Text>
            {missing() ? (
              <Text
                testID="host-workspace-missing"
                class="text-destructive"
                style={{ fontSize: font('sm') }}
              >
                {copy.hostWorkspaceMissing}
              </Text>
            ) : null}
          </View>
        </Card>

        {store.current() ? null : <EmptyState title={copy.hostWorkspaceNeedSession} />}

        {store.current() ? (
          started() > 0 ? (
            <View style={{ gap: 8 }} testID="host-workspace-locked">
              <Text class="text-muted-foreground" style={{ fontSize: font('md') }}>
                {copy.hostWorkspaceLocked(started())}
              </Text>
              <View style={{ flexDirection: 'row' }}>
                <Button
                  testID="host-workspace-new-session"
                  label={copy.hostWorkspaceNewSession}
                  size="sm"
                  variant="primary"
                  onPress={props.onNewSession}
                />
              </View>
            </View>
          ) : (
            <WorkspaceForm
              store={store}
              initial={currentPath() || fallback()}
              options={options}
            />
          )
        ) : null}
      </View>
    </Scroll>
  )
}

/**
 * 可编辑的那一块（输入框 + 最近目录）。
 *
 * 写成真组件且**自己装着草稿**：草稿的 signal 若被父组件的绑定读到，每敲一个字父级就会把原生
 * `Input` 换掉（只剩第一个字符，§8.9）。最近目录也放这里 —— 点它要能填回输入框。
 */
function WorkspaceForm(props: {
  store: HostStore
  /** 预填：当前目录，没设过就用端级默认（省一次手敲） */
  initial: string
  options: () => WorkspaceOption[]
}) {
  const draft = signal(props.initial)
  const busy = signal(false)

  const save = async (): Promise<void> => {
    const path = draft().trim()
    if (!path || busy()) return
    busy.set(true)
    await props.store.setWorkspace(path)
    busy.set(false)
  }

  return (
    <View style={{ gap: 8 }} testID="host-workspace-form">
      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
        <TextField
          testID="host-workspace-input"
          value={draft()}
          placeholder={copy.hostWorkspacePlaceholder}
          submitBehavior="submit"
          stretch
          onChange={(value) => draft.set(value)}
          onSubmit={() => void save()}
        />
        <Button
          testID="host-workspace-save"
          label={busy() ? copy.hostWorkspaceSaving : copy.hostWorkspaceSave}
          size="sm"
          variant="primary"
          disabled={busy() || !draft().trim()}
          onPress={() => void save()}
        />
      </View>
      <Text class="text-muted-foreground" style={{ fontSize: font('xs') }}>
        {copy.hostWorkspaceHint}
      </Text>

      {props.options().length > 0 ? (
        <View style={{ gap: 6 }} testID="host-workspace-recent">
          <Text class="text-muted-foreground" style={{ fontSize: font('sm') }}>
            {copy.hostWorkspaceRecent}
          </Text>
          {props.options().map((option, index) => (
            <Card
              testID={`host-workspace-recent-${index}`}
              variant="option"
              padding="sm"
              onPress={() => draft.set(option.path)}
            >
              <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
                <Text
                  class="text-foreground"
                  style={{ flex: 1, fontSize: font('sm'), numberOfLines: 1 }}
                >
                  {option.path}
                </Text>
                {option.isDefault ? <Badge label={copy.hostWorkspaceDefaultTag} /> : null}
              </View>
            </Card>
          ))}
        </View>
      ) : null}
    </View>
  )
}
