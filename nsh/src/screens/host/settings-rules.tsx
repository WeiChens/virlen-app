// 沙盒脱壳规则（设置 → 安全与权限 → 规则）：命中后免去「脱壳」授权，命令直接无沙盒执行。
//
// 形态是「列表 + 单条编辑」，理由与快捷输入相同（见 `settings-quick-input.tsx` 文件头）：
// 每条规则有 6 个字段，塞进列表里就是一堆同时存在的输入框，敲字会重插整块子树。
//
// ⚠️ 规则只免除「脱壳」授权，命令本身的风险审批仍按权限三态走（deny 与只读沙盒不受影响）——
// 与桌面端 `security-sandbox-rules.tsx` 同一句口径，别在这里放宽。

import { Text, View, signal } from 'nsh'
import type { JSX } from 'nsh'
import { copy } from '../../domain/copy'
import type { HostSandboxRule, HostStore } from '../../state/host'
import { Badge, Button, Card, TextField } from '../../ui'

const KINDS: { value: HostSandboxRule['kind']; label: string }[] = [
  { value: 'text', label: copy.hostRuleKindText },
  { value: 'regex', label: copy.hostRuleKindRegex },
  { value: 'js', label: copy.hostRuleKindJs },
]

const TEXT_MODES: { value: HostSandboxRule['textMode']; label: string }[] = [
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
    <View style={{ gap: 12 }}>
      <Card variant="flat" padding="sm">
        <View style={{ gap: 8 }}>
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            <Text class="text-foreground" style={{ flex: 1, fontSize: 13, fontWeight: 600 }}>
              {copy.hostSandboxRules(rules().filter((rule) => rule.enabled).length)}
            </Text>
            <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
              {copy.hostRuleLimit}
            </Text>
          </View>
          <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
            {copy.hostSandboxRulesHint}
          </Text>

          {rules().length === 0 ? (
            <Text testID="host-rule-empty" class="text-muted-foreground" style={{ fontSize: 11 }}>
              {copy.hostRuleEmpty}
            </Text>
          ) : (
            <View style={{ gap: 6 }}>
              {rules().map((rule) => (
                <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
                  <View style={{ flex: 1 }}>
                    <Card
                      testID={`host-rule-row-${rule.id}`}
                      variant={editing() === rule.id ? 'selected' : 'option'}
                      padding="sm"
                      onPress={() => startEdit(rule)}
                    >
                      <View style={{ gap: 2 }}>
                        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
                          <Text class="text-foreground" style={{ flex: 1, fontSize: 12 }}>
                            {rule.name || rule.pattern || copy.hostRuleEmpty}
                          </Text>
                          <Badge
                            label={
                              KINDS.find((kind) => kind.value === rule.kind)?.label ?? rule.kind
                            }
                            variant={rule.enabled ? 'success' : 'danger'}
                          />
                        </View>
                        <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                          {rule.enabled ? rule.pattern : copy.hostOff}
                        </Text>
                      </View>
                    </Card>
                  </View>
                  <Button
                    testID={`host-rule-delete-${rule.id}`}
                    label={copy.hostRuleDelete}
                    size="sm"
                    variant="ghost"
                    disabled={busy()}
                    onPress={() => persist(rules().filter((item) => item.id !== rule.id))}
                  />
                </View>
              ))}
            </View>
          )}

          <View style={{ flexDirection: 'row', justifyContent: 'flex-end' }}>
            <Button
              testID="host-rule-add"
              label={copy.hostRuleAdd}
              size="sm"
              variant="secondary"
              disabled={busy() || rules().length >= 50}
              onPress={startNew}
            />
          </View>
        </View>
      </Card>

      {/* 编辑器：只在真的在编辑时出现（列表视图下不摆一堆空输入框） */}
      {editing() === null ? null : (
        <Card variant="flat" padding="sm">
          <View style={{ gap: 10 }}>
            <Field label={copy.hostRuleName}>
              <TextField
                testID="host-rule-name"
                value={draft().name}
                placeholder={copy.hostRuleName}
                onChange={(value) => patch({ name: value.slice(0, 100) })}
              />
            </Field>

            <Field label={copy.hostRuleKind}>
              <View style={{ flexDirection: 'row', gap: 6 }}>
                {KINDS.map((kind) => (
                  <Button
                    testID={`host-rule-kind-${kind.value}`}
                    label={kind.label}
                    size="sm"
                    variant={draft().kind === kind.value ? 'primary' : 'secondary'}
                    onPress={() => patch({ kind: kind.value })}
                  />
                ))}
              </View>
            </Field>

            {/* 文本比较方式只对 text 有意义；js 由用户自己在函数里处理大小写 */}
            {draft().kind === 'text' ? (
              <Field label={copy.hostRuleTextMode}>
                <View style={{ flexDirection: 'row', gap: 6 }}>
                  {TEXT_MODES.map((mode) => (
                    <Button
                      testID={`host-rule-mode-${mode.value}`}
                      label={mode.label}
                      size="sm"
                      variant={draft().textMode === mode.value ? 'primary' : 'secondary'}
                      onPress={() => patch({ textMode: mode.value })}
                    />
                  ))}
                </View>
              </Field>
            ) : null}

            <Field label={copy.hostRulePattern}>
              <TextField
                testID="host-rule-pattern"
                value={draft().pattern}
                placeholder={copy.hostRulePatternPlaceholder(draft().kind)}
                multiline={draft().kind === 'js'}
                height={draft().kind === 'js' ? 140 : undefined}
                onChange={(value) => patch({ pattern: value.slice(0, 4_000) })}
              />
            </Field>

            {draft().kind === 'js' ? null : (
              <Field label={copy.hostRuleCase}>
                <View style={{ flexDirection: 'row' }}>
                  <Button
                    testID="host-rule-case"
                    label={draft().caseSensitive ? copy.hostOn : copy.hostOff}
                    size="sm"
                    variant={draft().caseSensitive ? 'primary' : 'secondary'}
                    onPress={() => patch({ caseSensitive: !draft().caseSensitive })}
                  />
                </View>
              </Field>
            )}

            <Field label={copy.hostRuleEnabled}>
              <View style={{ flexDirection: 'row' }}>
                <Button
                  testID="host-rule-enabled"
                  label={draft().enabled ? copy.hostOn : copy.hostOff}
                  size="sm"
                  variant={draft().enabled ? 'primary' : 'secondary'}
                  onPress={() => patch({ enabled: !draft().enabled })}
                />
              </View>
            </Field>

            <View style={{ flexDirection: 'row', justifyContent: 'flex-end', gap: 6 }}>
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
          </View>
        </Card>
      )}
    </View>
  )
}

/** 表单里的一行：标签在上、控件在下（规则字段普遍较宽，横排会挤）。 */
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
