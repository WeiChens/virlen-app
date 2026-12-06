// 搜索源（设置 → 搜索源）：`web_search` 用哪家、用哪把 key。
//
// 形态是「列表 + 单条编辑」，理由与快捷输入相同（见 `settings-quick-input.tsx` 文件头）。
//
// ⚠️ 密钥**永不回传**：快照里只有 `hasKey` + 尾号（Rust 侧 `search_providers_public`）。
// 所以编辑时那一格默认是空的，占位文案说「留空 = 保持原密钥」—— 提交时不带 `apiKey` 字段，
// Rust 的 `merge_search_providers` 会接上库里那一把；带了才覆盖。

import { Text, View, signal } from 'nsh'
import type { JSX } from 'nsh'
import { copy } from '../../domain/copy'
import type { HostSearchProviderInfo, HostStore } from '../../state/host'
import { Badge, Button, Card, TextField } from '../../ui'

/** 与服务端白名单同一组（`host_settings.rs::SEARCH_TYPES`）。 */
const TYPES = ['tavily', 'bocha', 'deepseek'] as const

/** 编辑中的一份草稿（`apiKey` 只在用户真的重填时才有值）。 */
interface Draft {
  id: string
  name: string
  type: string
  enabled: boolean
  baseUrl: string
  apiKey?: string
}

function draftOf(provider: HostSearchProviderInfo): Draft {
  return {
    id: provider.id,
    name: provider.name,
    type: provider.type || 'tavily',
    enabled: provider.enabled,
    baseUrl: provider.baseUrl,
  }
}

export function HostSearchGroup(props: {
  store: HostStore
  providers: readonly HostSearchProviderInfo[]
  defaultId: string
}) {
  const store = props.store
  const providers = signal<HostSearchProviderInfo[]>(props.providers.map((item) => ({ ...item })))
  const defaultId = signal(props.defaultId)
  /** `null` = 看列表；`''` = 新增 */
  const editing = signal<string | null>(null)
  const draft = signal<Draft>({ id: '', name: '', type: 'tavily', enabled: true, baseUrl: '' })
  const busy = signal(false)

  const startNew = (): void => {
    draft.set({ id: `s${Date.now()}`, name: '', type: 'tavily', enabled: true, baseUrl: '' })
    editing.set('')
  }

  const startEdit = (provider: HostSearchProviderInfo): void => {
    draft.set(draftOf(provider))
    editing.set(provider.id)
  }

  const cancel = (): void => {
    editing.set(null)
  }

  const patch = (next: Partial<Draft>): void => {
    draft.set({ ...draft(), ...next })
  }

  /**
   * 写库：整份清单 + 默认源一起提交。
   *
   * 只报改动过的字段没有意义 —— Rust 那边 `searchProviders` 是整份覆盖（追加 / 删除都靠它），
   * 默认源与它必须同一次落库，否则中间会出现「默认源指向一个还不存在的 id」。
   */
  const persist = (next: HostSearchProviderInfo[], nextDefault: string): void => {
    if (busy()) return
    const payload = next.map((item) => ({
      id: item.id,
      name: item.name,
      type: item.type,
      enabled: item.enabled,
      baseUrl: item.baseUrl,
      // 只有新填的那一把才带上；否则省略 = 保持库里那把
      ...(draft().id === item.id && draft().apiKey ? { apiKey: draft().apiKey ?? '' } : {}),
    }))
    busy.set(true)
    void store
      .saveSettings({ searchProviders: payload, defaultSearchProviderId: nextDefault })
      .then((ok) => {
        busy.set(false)
        if (!ok) return
        providers.set(next)
        defaultId.set(nextDefault)
        cancel()
      })
  }

  const commit = (): void => {
    const current = draft()
    if (!current.id) return
    const exists = providers().some((item) => item.id === current.id)
    const next = exists
      ? providers().map((item) =>
          item.id === current.id
            ? {
                ...item,
                name: current.name,
                type: current.type,
                enabled: current.enabled,
                baseUrl: current.baseUrl,
                // 重填了密钥才算有 key（没填就沿用原来的判断）
                hasKey: current.apiKey ? true : item.hasKey,
                keyHint: current.apiKey ? '' : item.keyHint,
              }
            : item,
        )
      : [
          ...providers(),
          {
            id: current.id,
            name: current.name,
            type: current.type,
            enabled: current.enabled,
            baseUrl: current.baseUrl,
            hasKey: Boolean(current.apiKey),
            keyHint: '',
          },
        ]
    persist(next, defaultId())
  }

  const remove = (provider: HostSearchProviderInfo): void => {
    const next = providers().filter((item) => item.id !== provider.id)
    // 删掉的正好是默认源 → 默认源一并清空（留着一个死 id，web_search 会一直说「没有可用搜索源」）
    persist(next, defaultId() === provider.id ? '' : defaultId())
  }

  const makeDefault = (provider: HostSearchProviderInfo): void => {
    persist(providers(), provider.id)
  }

  /** 密钥那一格的占位：已有密钥就说清楚「不填不会丢」。 */
  const keyPlaceholder = (): string => {
    const current = providers().find((item) => item.id === draft().id)
    if (current?.hasKey) {
      return current.keyHint ? copy.hostSearchKeySet(current.keyHint) : copy.hostSearchKeyKeep
    }
    return copy.hostSearchKeyKeep
  }

  return (
    <View style={{ gap: 12 }}>
      <Card variant="flat" padding="sm">
        <View style={{ gap: 8 }}>
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            <Text class="text-foreground" style={{ flex: 1, fontSize: 13, fontWeight: 600 }}>
              {copy.hostSettingsSearch}
            </Text>
            <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
              {copy.hostSearchLimit}
            </Text>
          </View>
          <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
            {copy.hostSearchManageHint}
          </Text>

          {providers().length === 0 ? (
            <Text testID="host-search-empty" class="text-muted-foreground" style={{ fontSize: 11 }}>
              {copy.hostSearchSourceEmpty}
            </Text>
          ) : (
            <View style={{ gap: 6 }}>
              {providers().map((provider) => (
                <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
                  <View style={{ flex: 1 }}>
                    <Card
                      testID={`host-search-row-${provider.id}`}
                      variant={editing() === provider.id ? 'selected' : 'option'}
                      padding="sm"
                      onPress={() => startEdit(provider)}
                    >
                      <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
                        <Text class="text-foreground" style={{ flex: 1, fontSize: 12 }}>
                          {provider.name || provider.type}
                        </Text>
                        {defaultId() === provider.id ? (
                          <Badge label={copy.hostSearchDefaultMark} variant="success" />
                        ) : null}
                        {provider.hasKey ? null : <Badge label={copy.hostProviderNoKey} variant="warn" />}
                        <Badge
                          label={provider.enabled ? copy.hostOn : copy.hostOff}
                          variant={provider.enabled ? 'success' : 'neutral'}
                        />
                      </View>
                    </Card>
                  </View>
                  <Button
                    testID={`host-search-default-${provider.id}`}
                    label={copy.hostSearchDefault}
                    size="sm"
                    variant="ghost"
                    disabled={busy() || defaultId() === provider.id}
                    onPress={() => makeDefault(provider)}
                  />
                  <Button
                    testID={`host-search-delete-${provider.id}`}
                    label={copy.hostSearchDelete}
                    size="sm"
                    variant="ghost"
                    disabled={busy()}
                    onPress={() => remove(provider)}
                  />
                </View>
              ))}
            </View>
          )}

          <View style={{ flexDirection: 'row', justifyContent: 'flex-end' }}>
            <Button
              testID="host-search-add"
              label={copy.hostSearchAdd}
              size="sm"
              variant="secondary"
              disabled={busy() || providers().length >= 20}
              onPress={startNew}
            />
          </View>
        </View>
      </Card>

      {editing() === null ? null : (
        <Card variant="flat" padding="sm">
          <View style={{ gap: 10 }}>
            <Field label={copy.hostSearchName}>
              <TextField
                testID="host-search-name"
                value={draft().name}
                placeholder={copy.hostSearchName}
                onChange={(value) => patch({ name: value.slice(0, 100) })}
              />
            </Field>

            <Field label={copy.hostSearchType}>
              <View style={{ flexDirection: 'row', gap: 6 }}>
                {TYPES.map((type) => (
                  <Button
                    testID={`host-search-type-${type}`}
                    label={type}
                    size="sm"
                    variant={draft().type === type ? 'primary' : 'secondary'}
                    onPress={() => patch({ type })}
                  />
                ))}
              </View>
            </Field>

            <Field label={copy.hostSearchBaseUrl}>
              <TextField
                testID="host-search-base-url"
                value={draft().baseUrl}
                placeholder="https://"
                onChange={(value) => patch({ baseUrl: value.slice(0, 500) })}
              />
            </Field>

            <Field label={copy.hostSearchKey}>
              <TextField
                testID="host-search-key"
                value={draft().apiKey ?? ''}
                placeholder={keyPlaceholder()}
                onChange={(value) => patch({ apiKey: value })}
              />
            </Field>

            <Field label={copy.hostSearchEnabled}>
              <View style={{ flexDirection: 'row' }}>
                <Button
                  testID="host-search-enabled"
                  label={draft().enabled ? copy.hostOn : copy.hostOff}
                  size="sm"
                  variant={draft().enabled ? 'primary' : 'secondary'}
                  onPress={() => patch({ enabled: !draft().enabled })}
                />
              </View>
            </Field>

            <View style={{ flexDirection: 'row', justifyContent: 'flex-end', gap: 6 }}>
              <Button
                testID="host-search-cancel"
                label={copy.cancel}
                size="sm"
                variant="ghost"
                onPress={cancel}
              />
              <Button
                testID="host-search-save"
                label={copy.hostSearchSave}
                size="sm"
                variant="primary"
                disabled={busy() || !draft().id}
                onPress={commit}
              />
            </View>
          </View>
        </Card>
      )}
    </View>
  )
}

/** 表单里的一行：标签在上、控件在下。 */
function Field(props: { label: string; children: JSX.Element }) {
  return (
    <View style={{ gap: 4 }}>
      <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
        {props.label}
      </Text>
      {props.children}
    </View>
  )
}
