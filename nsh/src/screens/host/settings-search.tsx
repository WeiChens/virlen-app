// 搜索源（设置 → 搜索源）：`web_search` 用哪家、用哪把 key。
//
// 形态是「列表 + 单条编辑」，理由与快捷输入相同（见 `settings-quick-input.tsx` 文件头）。
//
// ⚠️ 密钥**永不回传**：快照里只有 `hasKey` + 尾号（Rust 侧 `search_providers_public`）。
// 所以编辑时那一格默认是空的，占位文案说「留空 = 保持原密钥」—— 提交时不带 `apiKey` 字段，
// Rust 的 `merge_search_providers` 会接上库里那一把；带了才覆盖。
//
// 外观走 `ui/settings-form.tsx` 的骨架（列表一块、编辑器一块）。

import { Text, View, signal } from 'nsh'
import { copy } from '../../domain/copy'
import type { HostSearchProviderInfo, HostStore } from '../../state/host'
import {
  Badge,
  Button,
  Segmented,
  SettingRow,
  SettingSection,
  TextField,
  Toggle,
} from '../../ui'
import { font } from '../../ui/tokens'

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
    <View>
      <SettingSection
        title={copy.hostSettingsSearch}
        desc={copy.hostSearchManageHint}
        aside={
          <Text class="text-muted-foreground" style={{ fontSize: font('2xs') }}>
            {copy.hostSearchLimit}
          </Text>
        }
      >
        {providers().length === 0 ? (
          <SettingRow testID="host-search-empty" label={copy.hostSearchSourceEmpty} divider={false} />
        ) : (
          providers().map((provider, index) => (
            <SettingRow
              testID={`host-search-row-${provider.id}`}
              label={provider.name || provider.type}
              desc={provider.baseUrl}
              divider={index < providers().length - 1 || editing() !== null}
            >
              <View style={{ flexDirection: 'row', alignItems: 'center', gap: 4 }}>
                {defaultId() === provider.id ? (
                  <Badge label={copy.hostSearchDefaultMark} variant="success" />
                ) : null}
                {provider.hasKey ? null : <Badge label={copy.hostProviderNoKey} variant="warn" />}
                <Badge
                  label={provider.enabled ? copy.hostOn : copy.hostOff}
                  variant={provider.enabled ? 'success' : 'neutral'}
                />
                <Button
                  testID={`host-search-edit-${provider.id}`}
                  label={copy.edit}
                  size="sm"
                  variant="ghost"
                  disabled={busy()}
                  onPress={() => startEdit(provider)}
                />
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
            </SettingRow>
          ))
        )}

        <View style={{ flexDirection: 'row', justifyContent: 'flex-end', paddingTop: 12 }}>
          <Button
            testID="host-search-add"
            label={copy.hostSearchAdd}
            size="sm"
            variant="secondary"
            disabled={busy() || providers().length >= 20}
            onPress={startNew}
          />
        </View>
      </SettingSection>

      {editing() === null ? null : (
        <SettingSection title={editing() === '' ? copy.hostSearchAdd : copy.edit}>
          <SettingRow label={copy.hostSearchName} stack={true}>
            <TextField
              testID="host-search-name"
              value={draft().name}
              placeholder={copy.hostSearchName}
              onChange={(value) => patch({ name: value.slice(0, 100) })}
            />
          </SettingRow>

          <SettingRow label={copy.hostSearchType}>
            <Segmented
              testID="host-search-type"
              accessibilityLabel={copy.hostSearchType}
              items={TYPES.map((type) => ({ value: type, label: type }))}
              value={() => draft().type}
              onChange={(value) => patch({ type: value })}
            />
          </SettingRow>

          <SettingRow label={copy.hostSearchBaseUrl} stack={true}>
            <TextField
              testID="host-search-base-url"
              value={draft().baseUrl}
              placeholder="https://"
              onChange={(value) => patch({ baseUrl: value.slice(0, 500) })}
            />
          </SettingRow>

          <SettingRow label={copy.hostSearchKey} stack={true}>
            <TextField
              testID="host-search-key"
              value={draft().apiKey ?? ''}
              placeholder={keyPlaceholder()}
              onChange={(value) => patch({ apiKey: value })}
            />
          </SettingRow>

          <SettingRow label={copy.hostSearchEnabled}>
            <Toggle
              testID="host-search-enabled"
              label={copy.hostSearchEnabled}
              checked={draft().enabled}
              onChange={(value) => patch({ enabled: value })}
            />
          </SettingRow>

          <View style={{ flexDirection: 'row', justifyContent: 'flex-end', gap: 6, paddingTop: 12 }}>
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
        </SettingSection>
      )}
    </View>
  )
}
