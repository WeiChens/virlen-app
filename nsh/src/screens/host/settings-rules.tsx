// 沙盒脱壳规则（设置 → 安全与权限 → 规则）：命中后免去「脱壳」授权，命令直接无沙盒执行。
//
// 形态是「列表 + 单条编辑」，理由与快捷输入相同（见 `settings-quick-input.tsx` 文件头）：
// 每条规则有 6 个字段，塞进列表里就是一堆同时存在的输入框，敲字会重插整块子树。
//
// ⚠️ 规则只免除「脱壳」授权，命令本身的风险审批仍按权限三态走（deny 与只读沙盒不受影响）——
// 与桌面端 `security-sandbox-rules.tsx` 同一句口径，别在这里放宽。
//
// 外观走 `ui/settings-form.tsx` 的骨架：列表是一个分组，编辑器是另一个分组
// （桌面端也是两块，只是那边用卡片，本端用 `.section`）。

import { Text, View, signal } from 'nsh'
import { copy } from '../../domain/copy'
import type { HostSandboxRule, HostStore } from '../../state/host'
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

// 选项表写成函数：名字跟着界面语言变（模块顶层只求值一次的话，切语言后它们不跟）。
const kinds = (): { value: HostSandboxRule['kind']; label: string }[] => [
  { value: 'text', label: copy.hostRuleKindText },
  { value: 'regex', label: copy.hostRuleKindRegex },
  { value: 'js', label: copy.hostRuleKindJs },
]

const textModes = (): { value: HostSandboxRule['textMode']; label: string }[] => [
  { value: 'exact', label: copy.hostRuleTextExact },
  { value: 'prefix', label: copy.hostRuleTextPrefix },
  { value: 'suffix', label: copy.hostRuleTextSuffix },
]

/** 空规则：新建时的初值（`js` 预填一个恒 false 的函数体，用户不改就不会静默放行）。 */
function emptyRule(): HostSandboxRule {
  return {
    id: `r${Date.now()}`,
    name: '',
    enabled: true,
    kind: 'text',
    textMode: 'prefix',
    pattern: '',
    caseSensitive: false,
  }
}

export function HostSandboxRulesGroup(props: {
  store: HostStore
  rules: readonly HostSandboxRule[]
}) {
  const store = props.store
  const rules = signal<HostSandboxRule[]>(props.rules.map((rule) => ({ ...rule })))
  /** `null` = 看列表；否则是正在改的那条（`''` = 新建，草稿在 `draft` 里） */
  const editing = signal<string | null>(null)
  const draft = signal<HostSandboxRule>(emptyRule())
  const busy = signal(false)

  const startNew = (): void => {
    draft.set(emptyRule())
    editing.set('')
  }

  const startEdit = (rule: HostSandboxRule): void => {
    draft.set({ ...rule })
    editing.set(rule.id)
  }

  const cancel = (): void => {
    editing.set(null)
    draft.set(emptyRule())
  }

  const persist = (next: HostSandboxRule[]): void => {
    if (busy()) return
    busy.set(true)
    void store.saveSettings({ sandboxIgnoreRules: next }).then((ok) => {
      busy.set(false)
      if (!ok) return
      rules.set(next)
      cancel()
    })
  }

  const commit = (): void => {
    const rule = draft()
    const current = editing()
    if (!rule.pattern.trim()) return
    const exists = Boolean(current) && rules().some((item) => item.id === rule.id)
    persist(
      exists
        ? rules().map((item) => (item.id === rule.id ? rule : item))
        : [...rules(), rule],
    )
  }

  const patch = (next: Partial<HostSandboxRule>): void => {
    draft.set({ ...draft(), ...next })
  }

  return (
    <View>
      <SettingSection
        title={copy.hostSandboxRules(rules().filter((rule) => rule.enabled).length)}
        desc={copy.hostSandboxRulesHint}
        aside={
          <Text class="text-muted-foreground" style={{ fontSize: font('2xs') }}>
            {copy.hostRuleLimit}
          </Text>
        }
      >
        {rules().length === 0 ? (
          <SettingRow testID="host-rule-empty" label={copy.hostRuleEmpty} divider={false} />
        ) : (
          rules().map((rule, index) => (
            <SettingRow
              testID={`host-rule-row-${rule.id}`}
              label={rule.name || rule.pattern || copy.hostRuleEmpty}
              desc={rule.enabled ? rule.pattern : copy.hostOff}
              divider={index < rules().length - 1 || editing() !== null}
            >
              <View style={{ flexDirection: 'row', alignItems: 'center', gap: 4 }}>
                <Badge
                  label={kinds().find((kind) => kind.value === rule.kind)?.label ?? rule.kind}
                  variant={rule.enabled ? 'success' : 'danger'}
                />
                <Button
                  testID={`host-rule-edit-${rule.id}`}
                  label={copy.edit}
                  size="sm"
                  variant="ghost"
                  disabled={busy()}
                  onPress={() => startEdit(rule)}
                />
                <Button
                  testID={`host-rule-delete-${rule.id}`}
                  label={copy.hostRuleDelete}
                  size="sm"
                  variant="ghost"
                  disabled={busy()}
                  onPress={() => persist(rules().filter((item) => item.id !== rule.id))}
                />
              </View>
            </SettingRow>
          ))
        )}

        <View style={{ flexDirection: 'row', justifyContent: 'flex-end', paddingTop: 12 }}>
          <Button
            testID="host-rule-add"
            label={copy.hostRuleAdd}
            size="sm"
            variant="secondary"
            disabled={busy() || rules().length >= 50}
            onPress={startNew}
          />
        </View>
      </SettingSection>

      {/* 编辑器：只在真的在编辑时出现（列表视图下不摆一堆空输入框） */}
      {editing() === null ? null : (
        <SettingSection title={editing() === '' ? copy.hostRuleAdd : copy.edit}>
          <SettingRow label={copy.hostRuleName} stack={true}>
            <TextField
              testID="host-rule-name"
              value={draft().name}
              placeholder={copy.hostRuleName}
              onChange={(value) => patch({ name: value.slice(0, 100) })}
            />
          </SettingRow>

          <SettingRow label={copy.hostRuleKind}>
            <Segmented
              testID="host-rule-kind"
              accessibilityLabel={copy.hostRuleKind}
              items={kinds()}
              value={() => draft().kind}
              onChange={(value) => patch({ kind: value as HostSandboxRule['kind'] })}
            />
          </SettingRow>

          {/* 文本比较方式只对 text 有意义；js 由用户自己在函数里处理大小写 */}
          {draft().kind === 'text' ? (
            <SettingRow label={copy.hostRuleTextMode}>
              <Segmented
                testID="host-rule-mode"
                accessibilityLabel={copy.hostRuleTextMode}
                items={textModes()}
                value={() => draft().textMode}
                onChange={(value) => patch({ textMode: value as HostSandboxRule['textMode'] })}
              />
            </SettingRow>
          ) : null}

          <SettingRow label={copy.hostRulePattern} stack={true}>
            <TextField
              testID="host-rule-pattern"
              value={draft().pattern}
              placeholder={copy.hostRulePatternPlaceholder(draft().kind)}
              multiline={draft().kind === 'js'}
              height={draft().kind === 'js' ? 140 : undefined}
              onChange={(value) => patch({ pattern: value.slice(0, 4_000) })}
            />
          </SettingRow>

          {draft().kind === 'js' ? null : (
            <SettingRow label={copy.hostRuleCase}>
              <Toggle
                testID="host-rule-case"
                label={copy.hostRuleCase}
                checked={draft().caseSensitive}
                onChange={(value) => patch({ caseSensitive: value })}
              />
            </SettingRow>
          )}

          <SettingRow label={copy.hostRuleEnabled}>
            <Toggle
              testID="host-rule-enabled"
              label={copy.hostRuleEnabled}
              checked={draft().enabled}
              onChange={(value) => patch({ enabled: value })}
            />
          </SettingRow>

          <View style={{ flexDirection: 'row', justifyContent: 'flex-end', gap: 6, paddingTop: 12 }}>
            <Button
              testID="host-rule-cancel"
              label={copy.cancel}
              size="sm"
              variant="ghost"
              onPress={cancel}
            />
            <Button
              testID="host-rule-save"
              label={copy.hostRuleSave}
              size="sm"
              variant="primary"
              disabled={busy() || draft().pattern.trim() === ''}
              onPress={commit}
            />
          </View>
        </SettingSection>
      )}
    </View>
  )
}
