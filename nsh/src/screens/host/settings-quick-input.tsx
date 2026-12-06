// 快捷输入（设置 → 快捷输入）：一组「点一下填进输入框」的模板。
//
// 形态是「列表 + 单条编辑」，不是每行一个输入框：
// nsh 里 `{list().map(<TextField/>)}` 这类绑定在每次敲字时都会重插整块子树 —— 原生 Input 被换掉，
// 只有第一个字符落上（同一坑见 `provider-panel.tsx` 文件头）。同一时刻只编辑一条，输入框就只有一个。
//
// 它**自带保存**：增删改是行级操作，混进底部那份草稿会让「改一条再切分组」变成一次隐式提交。

import { Text, View, signal } from 'nsh'
import { copy } from '../../domain/copy'
import type { HostQuickInput, HostStore } from '../../state/host'
import { Button, Card, TextField } from '../../ui'

export function HostQuickInputGroup(props: {
  store: HostStore
  items: readonly HostQuickInput[]
}) {
  const store = props.store
  const items = signal<HostQuickInput[]>(props.items.map((item) => ({ ...item })))
  /** `null` = 看列表；`''` = 新增；其它 = 正在改那条的 id */
  const editing = signal<string | null>(null)
  const text = signal('')
  const busy = signal(false)

  const startEdit = (item: HostQuickInput): void => {
    text.set(item.text)
    editing.set(item.id)
  }

  const cancel = (): void => {
    editing.set(null)
    text.set('')
  }

  /** 写库成功才改本地列表：失败时界面与库里一致（错误条由 store 弹）。 */
  const persist = (next: HostQuickInput[]): void => {
    if (busy()) return
    busy.set(true)
    void store.saveSettings({ quickInputTemplates: next }).then((ok) => {
      busy.set(false)
      if (!ok) return
      items.set(next)
      cancel()
    })
  }

  const commit = (): void => {
    const value = text().trim()
    if (!value) return
    const current = editing()
    const id = current || `q${Date.now()}`
    const exists = Boolean(current) && items().some((item) => item.id === id)
    persist(
      exists
        ? items().map((item) => (item.id === id ? { ...item, text: value } : item))
        : [...items(), { id, text: value }],
    )
  }

  const remove = (item: HostQuickInput): void => {
    persist(items().filter((row) => row.id !== item.id))
  }

  return (
    <View style={{ gap: 12 }}>
      <Card variant="flat" padding="sm">
        <View style={{ gap: 8 }}>
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            <Text class="text-foreground" style={{ flex: 1, fontSize: 13, fontWeight: 600 }}>
              {copy.hostSettingsQuickInput}
            </Text>
            <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
              {copy.hostQuickInputLimit}
            </Text>
          </View>
          <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
            {copy.hostQuickInputHint}
          </Text>

          {items().length === 0 ? (
            <Text
              testID="host-quick-input-empty"
              class="text-muted-foreground"
              style={{ fontSize: 11 }}
            >
              {copy.hostQuickInputEmpty}
            </Text>
          ) : (
            <View style={{ gap: 6 }}>
              {items().map((item) => (
                <View style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}>
                  <View style={{ flex: 1 }}>
                    <Card
                      testID={`host-quick-input-row-${item.id}`}
                      variant={editing() === item.id ? 'selected' : 'option'}
                      padding="sm"
                      onPress={() => startEdit(item)}
                    >
                      <Text class="text-foreground" style={{ fontSize: 12 }}>
                        {item.text}
                      </Text>
                    </Card>
                  </View>
                  <Button
                    testID={`host-quick-input-delete-${item.id}`}
                    label={copy.hostQuickInputDelete}
                    size="sm"
                    variant="ghost"
                    disabled={busy()}
                    onPress={() => remove(item)}
                  />
                </View>
              ))}
            </View>
          )}
        </View>
      </Card>

      {/* 编辑器：默认就是「新增」那一格 */}
      <Card variant="flat" padding="sm">
        <View style={{ gap: 8 }}>
          <TextField
            testID="host-quick-input-text"
            value={text()}
            placeholder={copy.hostQuickInputPlaceholder}
            onChange={(value) => text.set(value.slice(0, 100))}
          />
          <View style={{ flexDirection: 'row', justifyContent: 'flex-end', gap: 6 }}>
            {editing() === null ? null : (
              <Button
                testID="host-quick-input-cancel"
                label={copy.cancel}
                size="sm"
                variant="ghost"
                onPress={cancel}
              />
            )}
            <Button
              testID="host-quick-input-commit"
              label={editing() ? copy.hostQuickInputSave : copy.hostQuickInputAdd}
              size="sm"
              variant="primary"
              disabled={busy() || text().trim() === '' || (!editing() && items().length >= 30)}
              onPress={commit}
            />
          </View>
        </View>
      </Card>
    </View>
  )
}
