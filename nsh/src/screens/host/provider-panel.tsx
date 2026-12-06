// Provider 面板（本机模式的第三屏）：**改 key / 加 Provider** —— 没有它，本机模式只能靠
// 「导入桌面端配置」活着，没装桌面端的机器永远停在演示模式（见 docs/nsh-client/08-host-spike.md §8.9）。
//
// 与桌面端设置页的分工：那边管全部设置（主题 / 工具 / MCP / hooks），这里**只管一家连接**。
// 三个取舍：
// - 不回传密钥。清单里只有 `hasKey` + 尾号掩码，保存时 `apiKey` 传 `null` = 不修改 —— 密钥从头到尾
//   没有上过界面（也就不会被写进截图 / 日志 / 崩溃报告）。
// - 不列 gemini 一类协议：它们要走前端 JS 桥，headless 宿主上没有桥（引擎侧目录已经剔掉了）。
// - 不做弹出层：nsh 一期没有通用 Overlay，表单就在同一屏内展开（同 §8.7 的模型面板）。
//
// ⚠️ 表单必须是**一个真组件**（`ProviderForm`），且父组件不读它的状态：nsh 里
// `{cond() ? <子树/> : null}` 这类绑定在重算时是**整块重插**，不是 diff —— 把输入框放进
// 一个会被自己输入触发的绑定里，每敲一个字就会换掉原生 Input（焦点丢，只有第一个字符落上）。
// 实测：函数返回子树 `{editor()}` 里打字只进 1 个字符；同样的字段写成组件就正常。

import { Scroll, Text, View, signal } from 'nsh'
import type { JSX } from 'nsh'
import { copy } from '../../domain/copy'
import type {
  HostProviderDetail,
  HostProviderDraft,
  HostStore,
} from '../../state/host'
import { Badge, Button, Card, EmptyState, TextField } from '../../ui'

export interface HostProviderPanelProps {
  store: HostStore
}

/** 表单的初值（打开那一刻的快照；`models` 在表单里是「一行一个」的文本）。 */
export interface ProviderFormInit {
  id: string
  name: string
  templateName: string
  type: string
  baseUrl: string
  /** 永远从空开始：编辑时留空 = 不修改 */
  apiKey: string
  models: string
  enabled: boolean
  /** 字段占位提示用（已存在的那家有没有密钥 / 尾号是什么） */
  hasKey: boolean
  keyHint: string
  /** 编辑已有的一家（模板选择只在新增时给） */
  existing: boolean
}

/** 同一时刻只做一件事：保存 / 拉模型 / 验证都会真出网，按钮不能连点。 */
type Busy = '' | 'save' | 'models' | 'verify'

export function HostProviderPanel(props: HostProviderPanelProps) {
  const store = props.store
  /**
   * 正在编辑什么（`null` = 收起）。
   *
   * 它是父组件唯一的「表单开关」。**打字期间它不变** —— 所以父组件不会因为输入而重算，
   * 表单实例也就不会被换掉（见文件头那条 ⚠️）。
   */
  const open = signal<ProviderFormInit | null>(null)
  /** 删除是破坏性的：第一次点只改文案，第二次才真删（没有确认弹窗可用）。 */
  const confirming = signal<string | null>(null)

  const startNew = (): void => {
    confirming.set(null)
    open.set({
      id: '',
      name: '',
      templateName: 'custom',
      type: 'openai',
      baseUrl: '',
      apiKey: '',
      models: '',
      enabled: true,
      hasKey: false,
      keyHint: '',
      existing: false,
    })
  }

  const startEdit = (provider: HostProviderDetail): void => {
    confirming.set(null)
    open.set({
      id: provider.id,
      name: provider.name,
      templateName: provider.templateName,
      type: provider.type,
      baseUrl: provider.baseUrl,
      apiKey: '',
      models: provider.models.join('\n'),
      enabled: provider.enabled,
      hasKey: provider.hasKey,
      keyHint: provider.keyHint,
      existing: true,
    })
  }

  const remove = (provider: HostProviderDetail): void => {
    if (confirming() !== provider.id) {
      confirming.set(provider.id)
      return
    }
    confirming.set(null)
    void store.deleteProvider(provider.id)
  }

  const isCurrent = (providerId: string): boolean => store.selected()?.providerId === providerId

  return (
    <Scroll class="flex-1" testID="host-provider-panel">
      <View style={{ width: '100%', maxWidth: 900, alignSelf: 'center', padding: 20, gap: 12 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <Text class="text-foreground" style={{ flex: 1, fontSize: 16, fontWeight: 600 }}>
            {copy.hostProviders}
          </Text>
          <Button
            testID="host-provider-add"
            label={copy.hostProviderAdd}
            size="sm"
            variant="primary"
            onPress={startNew}
          />
          <Button
            testID="host-provider-import"
            label={copy.hostImport}
            size="sm"
            variant="ghost"
            onPress={() => void store.importSettings()}
          />
        </View>
        <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
          {copy.hostProvidersHint}
        </Text>

        {open() ? (
          <ProviderForm store={store} init={open()!} onClose={() => open.set(null)} />
        ) : null}

        {open() ? null : store.providers().length === 0 ? (
          <EmptyState title={copy.hostProvidersEmpty} hint={copy.hostProvidersEmptyHint} />
        ) : null}

        {store.providers().map((provider) => (
          <Card variant="flat" padding="sm">
            <View style={{ gap: 6 }}>
              <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
                <Text
                  class="text-foreground"
                  style={{ flex: 1, fontSize: 14, fontWeight: 600, numberOfLines: 1 }}
                >
                  {provider.name}
                </Text>
                {isCurrent(provider.id) ? (
                  <Badge label={copy.hostProviderCurrent} variant="success" />
                ) : null}
                {provider.enabled ? null : (
                  <Badge label={copy.hostProviderDisabled} variant="danger" />
                )}
                {provider.hasKey ? null : (
                  <Badge label={copy.hostProviderNoKey} variant="danger" />
                )}
              </View>
              <Text class="text-muted-foreground" style={{ fontSize: 11, numberOfLines: 1 }}>
                {provider.type} · {provider.baseUrl} ·{' '}
                {copy.hostProviderModelCount(provider.models.length)}
                {provider.hasKey ? ` · ${provider.keyHint}` : ''}
              </Text>
              <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>
                <Button
                  testID={`host-provider-edit-${provider.id}`}
                  label={copy.hostProviderEdit}
                  size="sm"
                  variant="secondary"
                  onPress={() => startEdit(provider)}
                />
                <Button
                  testID={`host-provider-delete-${provider.id}`}
                  label={
                    confirming() === provider.id
                      ? copy.hostProviderDeleteConfirm
                      : copy.hostProviderDelete
                  }
                  size="sm"
                  variant="danger"
                  onPress={() => remove(provider)}
                />
              </View>
            </View>
          </Card>
        ))}
      </View>
    </Scroll>
  )
}

/**
 * 新增 / 编辑一家的表单。状态归它自己管（父组件只给初值）：
 * 输入期间父组件不重算，原生 Input 才不会被换掉（见文件头那条 ⚠️）。
 */
function ProviderForm(props: {
  store: HostStore
  init: ProviderFormInit
  onClose: () => void
}) {
  const store = props.store
  const state = signal<ProviderFormInit>(props.init)
  const busy = signal<Busy>('')

  const patch = (next: Partial<ProviderFormInit>): void => {
    state.set({ ...state(), ...next })
  }

  const modelsOf = (current: ProviderFormInit): string[] =>
    current.models
      .split('\n')
      .map((model) => model.trim())
      .filter((model) => model.length > 0)

  const save = (): void => {
    const current = state()
    if (busy()) return
    const draft: HostProviderDraft = {
      id: current.id,
      name: current.name,
      templateName: current.templateName,
      type: current.type,
      baseUrl: current.baseUrl,
      // 空 = 保持原密钥；界面从来没有原文可回传
      apiKey: current.apiKey.trim() ? current.apiKey.trim() : null,
      models: modelsOf(current),
      enabled: current.enabled,
    }
    busy.set('save')
    void store.saveProvider(draft).then((ok) => {
      busy.set('')
      if (ok) props.onClose()
    })
  }

  const fetchModels = (): void => {
    const current = state()
    if (busy()) return
    busy.set('models')
    void store
      .fetchModels({
        providerId: current.id || undefined,
        type: current.type,
        baseUrl: current.baseUrl,
        apiKey: current.apiKey.trim() || undefined,
      })
      .then((models) => {
        busy.set('')
        if (models && models.length > 0) patch({ models: models.join('\n') })
      })
  }

  const verify = (): void => {
    const current = state()
    if (busy()) return
    busy.set('verify')
    void store
      .verifyProvider({
        providerId: current.id || undefined,
        type: current.type,
        baseUrl: current.baseUrl,
        apiKey: current.apiKey.trim() || undefined,
        model: modelsOf(current)[0] ?? '',
      })
      .then(() => busy.set(''))
  }

  const current = state()

  return (
    <Card variant="plain" padding="sm">
      <View style={{ gap: 8 }}>
        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
          <Text class="text-foreground" style={{ flex: 1, fontSize: 14, fontWeight: 600 }}>
            {current.existing ? copy.hostProviderEdit : copy.hostProviderAdd}
          </Text>
          <Button
            testID="host-provider-toggle"
            label={current.enabled ? copy.hostProviderEnabled : copy.hostProviderDisabledToggle}
            size="sm"
            variant={current.enabled ? 'secondary' : 'ghost'}
            onPress={() => patch({ enabled: !current.enabled })}
          />
        </View>

        {current.existing ? null : (
          <Field label={copy.hostProviderTemplate}>
            <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>
              {(store.providerCatalog()?.templates ?? []).map((template) => (
                <Button
                  label={template.label}
                  size="sm"
                  testID={`host-provider-template-${template.templateName}`}
                  variant={current.templateName === template.templateName ? 'primary' : 'secondary'}
                  onPress={() =>
                    patch({
                      templateName: template.templateName,
                      type: template.type,
                      baseUrl: template.baseUrl,
                      name: current.name.trim() ? current.name : template.label,
                    })
                  }
                />
              ))}
            </View>
          </Field>
        )}

        <Field label={copy.hostProviderType}>
          <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>
            {(store.providerCatalog()?.types ?? []).map((type) => (
              <Button
                label={type.label}
                size="sm"
                testID={`host-provider-type-${type.type}`}
                variant={current.type === type.type ? 'primary' : 'secondary'}
                onPress={() => patch({ type: type.type })}
              />
            ))}
          </View>
        </Field>

        <Field label={copy.hostProviderName}>
          <TextField
            testID="host-provider-name"
            value={current.name}
            placeholder={copy.hostProviderNamePlaceholder}
            onChange={(value) => patch({ name: value })}
          />
        </Field>

        <Field label={copy.hostProviderBaseUrl}>
          <TextField
            testID="host-provider-base-url"
            value={current.baseUrl}
            placeholder={copy.hostProviderBaseUrlPlaceholder}
            onChange={(value) => patch({ baseUrl: value })}
          />
        </Field>

        <Field label={copy.hostProviderKey}>
          <TextField
            testID="host-provider-key"
            value={current.apiKey}
            placeholder={
              current.hasKey
                ? copy.hostProviderKeyStored(current.keyHint)
                : copy.hostProviderKeyPlaceholder
            }
            onChange={(value) => patch({ apiKey: value })}
          />
        </Field>

        <Field label={copy.hostProviderModels}>
          <TextField
            testID="host-provider-models"
            value={current.models}
            placeholder={copy.hostProviderModelsPlaceholder}
            multiline={true}
            height={96}
            onChange={(value) => patch({ models: value })}
          />
        </Field>

        <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>
          <Button
            testID="host-provider-fetch"
            label={busy() === 'models' ? copy.hostProviderFetching : copy.hostProviderFetchModels}
            size="sm"
            variant="secondary"
            disabled={busy() !== ''}
            onPress={fetchModels}
          />
          <Button
            testID="host-provider-verify"
            label={busy() === 'verify' ? copy.hostProviderVerifying : copy.hostProviderVerify}
            size="sm"
            variant="secondary"
            disabled={busy() !== ''}
            onPress={verify}
          />
          <Button
            testID="host-provider-save"
            label={busy() === 'save' ? copy.hostProviderSaving : copy.hostProviderSave}
            size="sm"
            variant="primary"
            disabled={busy() !== ''}
            onPress={save}
          />
          <Button
            testID="host-provider-cancel"
            label={copy.hostProviderCancel}
            size="sm"
            variant="ghost"
            onPress={() => {
              busy.set('')
              props.onClose()
            }}
          />
        </View>
      </View>
    </Card>
  )
}

/** 一行「标签 + 控件」：标签在控件上方（宽控件占整行，与桌面端设置页同形）。 */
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
