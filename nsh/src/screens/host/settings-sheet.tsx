// 设置抽屉（与桌面端设置面板同形）：右侧贴边 + 左列分组导航 + 右列内容 + 底部保存条。
//
// 分组只摆**在本宿主上真的有消费方**的项（`docs/nsh-client/08` §8.32）：
// 外观 / 聊天 / 数据与配置 / 安全与权限（含脱壳规则）/ 请求与上下文 / 图片 / 记忆 /
// 搜索源（含编辑）/ 存储 / 快捷输入 / 模型服务 / 关于。
// 桌面端的「代码显示 / 浏览器」在 NSH 没有对应物；「Agent 管理 / 技能 / MCP / Hook / 知识库」
// 需要的力量域还没桥到本宿主：摆上来只会是「能改但改完没效果」，比不摆更糟。
//
// 三个取舍（与旧的主区设置屏相同，别在别处再解释一遍）：
// - **不改默认值、不做区间校验**：快照里的数是 Rust 算好的有效值（`host_settings::snapshot`），
//   提交区间与白名单也全在 Rust（`apply_patch`）。这里只负责收集改动。
// - **只提交改动过的键**（`commitOf` 比较草稿与快照）：共库时另一个进程随时可能在改同一张表。
// - **列表型分组自带保存**（快捷输入 / 脱壳规则 / 搜索源 / 存储）：它们是行级增删改，
//   混进底部草稿会让「改一条再切分组」变成一次隐式提交。
//
// ⚠️ 表单必须是**一个真组件**，且父组件只在「快照换了」时才重建它：nsh 里
// `{cond() ? <子树/> : null}` 是整块重插，不是 diff —— 输入框放进一个会被输入触发的绑定里，
// 每敲一个字就会换掉原生 Input（焦点丢、只有第一个字符落上）。分组切换同理：`group` 以
// **取值函数**传进来，父组件不在渲染期读它，切分组才不会把整张表单（连同草稿）重插。

import { Scroll, Text, View, appInfo, signal } from 'nsh'
import type { JSX } from 'nsh'
import { copy } from '../../domain/copy'
import {
  commitOf,
  draftOf,
  permissionHint,
  permissionLabel,
  type HostSettingsDraft,
} from '../../domain/host-settings'
import type {
  HostPermissionDecision,
  HostPermissionSetting,
  HostSettings,
  HostStore,
} from '../../state/host'
import {
  Banner,
  Button,
  Card,
  Drawer,
  EmptyState,
  NavTabs,
  TextField,
  TITLE_BAR_HEIGHT,
  type NavTabItem,
} from '../../ui'
import { color } from '../../ui/tokens'
import { HostProviderBody } from './provider-panel'
import { HostQuickInputGroup } from './settings-quick-input'
import { HostSandboxRulesGroup } from './settings-rules'
import { HostSearchGroup } from './settings-search'
import { HostStorageGroup } from './settings-storage'

/** 左列分组：与桌面端设置页的导航同一套命名，值是本端的路由键。 */
export type SettingsGroup =
  | 'appearance'
  | 'chat'
  | 'data'
  | 'security'
  | 'request'
  | 'image'
  | 'memory'
  | 'search'
  | 'storage'
  | 'quickinput'
  | 'providers'
  | 'about'

const GROUPS: NavTabItem[] = [
  { value: 'appearance', label: copy.hostSettingsAppearance },
  { value: 'chat', label: copy.hostSettingsChat },
  { value: 'data', label: copy.hostSettingsData },
  { value: 'security', label: copy.hostSettingsSecurity },
  { value: 'request', label: copy.hostSettingsRequest },
  { value: 'image', label: copy.hostSettingsImage },
  { value: 'memory', label: copy.hostSettingsMemory },
  { value: 'search', label: copy.hostSettingsSearch },
  { value: 'storage', label: copy.hostSettingsStorage },
  { value: 'quickinput', label: copy.hostSettingsQuickInput },
  { value: 'providers', label: copy.hostProviders },
  { value: 'about', label: copy.hostSettingsAbout },
]

/** 自带保存的分组：底部那条「改动计数 + 保存」不适用（摆着只会让人以为还得再点一下）。 */
const SELF_SAVING: SettingsGroup[] = ['providers', 'quickinput', 'storage', 'about', 'search']

export interface HostSettingsSheetProps {
  store: HostStore
  /** 开合。**取值函数**：父组件读成值会在每次开合时重插整块子树。 */
  open: () => boolean
  /** 当前分组（取值函数，理由同上）。 */
  group: () => SettingsGroup
  onGroup: (group: SettingsGroup) => void
  onClose: () => void
}

export function HostSettingsSheet(props: HostSettingsSheetProps) {
  const store = props.store
  const settings = (): HostSettings | null => store.settings()

  return (
    <Drawer
      testID="host-settings-drawer"
      open={props.open()}
      onOpenChange={(next) => {
        if (!next) props.onClose()
      }}
      title={copy.hostSettingsTitle}
      closeLabel={copy.hostSettingsClose}
      topInset={TITLE_BAR_HEIGHT}
    >
      <View style={{ flexDirection: 'row', flex: 1 }}>
        {/* 左列：分组导航（桌面端 180 宽的 settings-sidebar） */}
        <View
          class="bg-secondary"
          style={{ width: 180, borderRightWidth: 1, borderRightColor: color('border'), padding: 4 }}
        >
          <NavTabs
            testID="host-settings-nav"
            items={GROUPS}
            value={props.group}
            onChange={(value) => props.onGroup(value as SettingsGroup)}
          />
        </View>

        {/* 右列：内容 + 底部保存条 */}
        {settings() ? (
          <SettingsBody store={store} group={props.group} />
        ) : (
          /* 读过但没拿到快照 → 那是失败（错误条在主区），不是「还在开」 */
          <EmptyState title={store.error() ? copy.hostSettingsFailed : copy.hostOpening} />
        )}
      </View>
    </Drawer>
  )
}

/** 沙盒模式与权限三态的按钮组顺序，与桌面端设置页的取值顺序一致。 */
const SANDBOX_OPTIONS: { value: HostSettings['sandboxMode']; label: string; hint: string }[] = [
  { value: 'on', label: copy.hostSandboxOn, hint: copy.hostSandboxOnHint },
  { value: 'readonly', label: copy.hostSandboxReadonly, hint: copy.hostSandboxReadonlyHint },
  { value: 'off', label: copy.hostSandboxOff, hint: copy.hostSandboxOffHint },
]

const PERMISSION_OPTIONS: { value: HostPermissionDecision; label: string }[] = [
  { value: 'allow', label: copy.hostPermissionAllow },
  { value: 'ask', label: copy.hostPermissionAsk },
  { value: 'deny', label: copy.hostPermissionDeny },
]

const FORMAT_OPTIONS = ['jpeg', 'png', 'webp'] as const
/** 与 core `vision/encode.rs::MAX_DIMENSIONS` 同一组档位（别的值会被引擎静默换成 1568）。 */
const DIMENSION_OPTIONS = [1024, 1568, 2048] as const

/** 外观三态（与 `nsh` 的 `setColorScheme` 同一取值域）。 */
const THEME_OPTIONS: { value: HostSettings['theme']; label: string }[] = [
  { value: 'system', label: copy.hostThemeSystem },
  { value: 'light', label: copy.hostThemeLight },
  { value: 'dark', label: copy.hostThemeDark },
]

/**
 * 抽屉右列：内容区 + 底部保存条。
 *
 * 草稿归它自己（父组件只给初值）。保存成功后 store 换上新快照 → 父组件重建本组件 →
 * 草稿按**引擎回来的值**重置（Rust 可能把越界值夹过，界面上必须显示真值）。
 */
function SettingsBody(props: { store: HostStore; group: () => SettingsGroup }) {
  const store = props.store
  /** 基准快照：只在重建时取一次，打字期间不变（变了就说明该重建了）。 */
  const base = store.settings()!
  const draft = signal<HostSettingsDraft>(draftOf(base))
  const busy = signal(false)

  const patch = (next: Partial<HostSettingsDraft>): void => {
    draft.set({ ...draft(), ...next })
  }

  const permissionOf = (name: string): HostPermissionDecision =>
    draft().permissions[name] ?? 'ask'

  const setPermission = (item: HostPermissionSetting, decision: HostPermissionDecision): void => {
    patch({ permissions: { ...draft().permissions, [item.name]: decision } })
  }

  const commit = (): ReturnType<typeof commitOf> => commitOf(draft(), base)

  /** 正在回复时引擎会拒：按钮先禁掉，别让人点了才看到错误条。 */
  const blocked = (): boolean => busy() || base.running

  /** 「关于」那一行的版本文本（`appInfo()` 是编译期常量，读多少次都一个值）。 */
  const versionText = (): string => {
    const info = appInfo()
    const build = info.build === null ? '' : ` · build ${info.build}`
    return `${info.version ?? '0.0.0'}${build}${info.development ? ' · 开发版' : ''}`
  }

  const save = (): void => {
    if (blocked()) return
    const result = commit()
    if (result.invalid.length > 0 || result.changed === 0) return
    busy.set(true)
    void store.saveSettings(result.patch).then(() => busy.set(false))
  }

  /** 重新读：拿到的是库里此刻的值（共库时别处刚改过的也能看到）。 */
  const reload = (): void => {
    if (busy()) return
    void store.loadSettings()
  }

  const footer = (): string => {
    const result = commit()
    if (result.invalid.length > 0) return copy.hostSettingsInvalid(result.invalid.join('、'))
    if (result.changed === 0) return copy.hostSettingsNoChange
    return copy.hostSettingsChanged(result.changed)
  }

  const sandboxHint = (): string =>
    SANDBOX_OPTIONS.find((option) => option.value === draft().sandboxMode)?.hint ?? ''

  return (
    <View style={{ flex: 1 }}>
      {/* 共库的两条前提：桌面端又开了 / 有会话在回复。都是「现在别改」的理由，放最上面 */}
      {base.shared && base.desktopRunning ? (
        <Banner
          testID="host-settings-conflict"
          text={copy.hostDataConflict}
          variant="error"
          animateIn={false}
        />
      ) : null}
      {base.running ? (
        <Banner
          testID="host-settings-running"
          text={copy.hostDataRunning}
          variant="info"
          animateIn={false}
        />
      ) : null}

      <Scroll class="flex-1" testID="host-settings-body">
        <View style={{ width: '100%', maxWidth: 720, alignSelf: 'center', padding: 16, gap: 12 }}>
          {/* 分组切换在这里：只换这一块（表单本体不重建，草稿跟着走） */}
          {props.group() === 'appearance' ? (
            <Section title={copy.hostSettingsAppearance}>
              <Row label={copy.hostTheme} hint={copy.hostThemeHint}>
                <Choices>
                  {THEME_OPTIONS.map((option) => (
                    <Button
                      testID={`host-settings-theme-${option.value}`}
                      label={option.label}
                      size="sm"
                      variant={draft().theme === option.value ? 'primary' : 'secondary'}
                      onPress={() => patch({ theme: option.value })}
                    />
                  ))}
                </Choices>
              </Row>
            </Section>
          ) : null}

          {props.group() === 'chat' ? (
            <Section title={copy.hostSettingsChat}>
              <Row label={copy.hostHideThinking} hint={copy.hostHideThinkingHint}>
                <Toggle
                  testID="host-settings-hide-thinking"
                  value={draft().hideToolCallThink}
                  onChange={(value) => patch({ hideToolCallThink: value })}
                />
              </Row>
              <Row label={copy.hostAutoCompress} hint={copy.hostAutoCompressHint}>
                <Toggle
                  testID="host-settings-auto-compress"
                  value={draft().contextAutoCompress}
                  onChange={(value) => patch({ contextAutoCompress: value })}
                />
              </Row>
              <Row
                label={copy.hostAutoCompressThreshold}
                hint={copy.hostAutoCompressThresholdHint}
              >
                <NumberField
                  testID="host-settings-auto-compress-threshold"
                  value={draft().contextAutoCompressThreshold}
                  onChange={(value) => patch({ contextAutoCompressThreshold: value })}
                />
              </Row>
              <Row label={copy.hostNotifyComplete} hint={copy.hostNotifyCompleteHint}>
                <Toggle
                  testID="host-settings-notify"
                  value={draft().notifyOnComplete}
                  onChange={(value) => patch({ notifyOnComplete: value })}
                />
              </Row>
            </Section>
          ) : null}

          {props.group() === 'data' ? (
            <Card variant="flat" padding="sm">
              <View style={{ gap: 6 }}>
                <Text class="text-foreground" style={{ fontSize: 12 }}>
                  {copy.hostDataDir}
                </Text>
                {/* 路径往往很长：给它整行、最多两行，不要挤在标签右侧那一小格 */}
                <Text
                  testID="host-settings-data-dir"
                  class="text-muted-foreground"
                  style={{ fontSize: 11, numberOfLines: 2 }}
                >
                  {base.dataDir}
                </Text>
                <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                  {base.shared ? copy.hostDataShared : copy.hostDataOwn}
                </Text>
                <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                  {copy.hostSettingsHint}
                </Text>
              </View>
            </Card>
          ) : null}

          {props.group() === 'security' ? (
            <View style={{ gap: 12 }}>
              <Section title={copy.hostSettingsSecurity}>
                <Row label={copy.hostSandboxMode} hint={sandboxHint()}>
                  <Choices>
                    {SANDBOX_OPTIONS.map((option) => (
                      <Button
                        testID={`host-settings-sandbox-${option.value}`}
                        label={option.label}
                        size="sm"
                        variant={draft().sandboxMode === option.value ? 'primary' : 'secondary'}
                        onPress={() => patch({ sandboxMode: option.value })}
                      />
                    ))}
                  </Choices>
                </Row>

                <Row label={copy.hostAllowEnvPrompt} hint={copy.hostAllowEnvPromptHint}>
                  <Toggle
                    testID="host-settings-allow-env"
                    value={draft().allowEnvPrompt}
                    onChange={(value) => patch({ allowEnvPrompt: value })}
                  />
                </Row>
              </Section>

              {/* 脱壳规则：自带保存（行级增删改，不混进底部草稿） */}
              <HostSandboxRulesGroup store={store} rules={base.sandboxIgnoreRules} />

              <Section title={copy.hostPermissions}>
                <Text class="text-muted-foreground" style={{ fontSize: 11 }}>
                  {copy.hostPermissionsHint}
                </Text>
                <View style={{ gap: 6 }}>
                  {base.permissions.map((item) => (
                    <View
                      testID={`host-settings-permission-${item.name}`}
                      style={{ flexDirection: 'row', alignItems: 'center', gap: 6 }}
                    >
                      <View style={{ flex: 1, gap: 2 }}>
                        <View style={{ flexDirection: 'row', alignItems: 'center', gap: 4 }}>
                          <Text class="text-foreground" style={{ fontSize: 12 }}>
                            {permissionLabel(item.name)}
                          </Text>
                          {permissionOf(item.name) === item.default ? (
                            <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                              {copy.hostPermissionDefault}
                            </Text>
                          ) : null}
                        </View>
                        <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
                          {permissionHint(item.name)}
                        </Text>
                      </View>
                      {PERMISSION_OPTIONS.map((option) => (
                        <Button
                          testID={`host-settings-permission-${item.name}-${option.value}`}
                          label={option.label}
                          size="sm"
                          variant={permissionOf(item.name) === option.value ? 'primary' : 'secondary'}
                          onPress={() => setPermission(item, option.value)}
                        />
                      ))}
                    </View>
                  ))}
                </View>
              </Section>
            </View>
          ) : null}

          {props.group() === 'request' ? (
            <Section title={copy.hostSettingsRequest}>
              <Row label={copy.hostMaxTokens} hint={copy.hostMaxTokensHint}>
                <NumberField
                  testID="host-settings-max-tokens"
                  value={draft().maxTokens}
                  onChange={(value) => patch({ maxTokens: value })}
                />
              </Row>
              <Row label={copy.hostMaxIterations} hint={copy.hostMaxIterationsHint}>
                <NumberField
                  testID="host-settings-max-iterations"
                  value={draft().maxIterations}
                  onChange={(value) => patch({ maxIterations: value })}
                />
              </Row>
              <Row label={copy.hostMaxToolRounds} hint={copy.hostMaxToolRoundsHint}>
                <NumberField
                  testID="host-settings-max-tool-rounds"
                  value={draft().maxToolRounds}
                  onChange={(value) => patch({ maxToolRounds: value })}
                />
              </Row>
              <Row label={copy.hostContextWindow} hint={copy.hostContextWindowHint}>
                <NumberField
                  testID="host-settings-context-window"
                  value={draft().contextWindowTokens}
                  onChange={(value) => patch({ contextWindowTokens: value })}
                />
              </Row>
              <Row label={copy.hostRetryCount} hint={copy.hostRetryCountHint}>
                <NumberField
                  testID="host-settings-retry-count"
                  value={draft().modelRequestRetryCount}
                  onChange={(value) => patch({ modelRequestRetryCount: value })}
                />
              </Row>
              <Row label={copy.hostDefaultWorkspace} hint={copy.hostDefaultWorkspaceHint}>
                <TextField
                  testID="host-settings-workspace"
                  value={draft().defaultWorkspace}
                  placeholder={copy.hostWorkspaceDefaultPlaceholder}
                  stretch={true}
                  onChange={(value) => patch({ defaultWorkspace: value })}
                />
              </Row>
            </Section>
          ) : null}

          {props.group() === 'image' ? (
            <Section title={copy.hostSettingsImage}>
              <Row label={copy.hostImageVisionOptimize} hint={copy.hostImageVisionOptimizeHint}>
                <Toggle
                  testID="host-settings-vision-optimize"
                  value={draft().imageVisionAnalyzeOptimize}
                  onChange={(value) => patch({ imageVisionAnalyzeOptimize: value })}
                />
              </Row>
              <Row label={copy.hostImageFormat} hint={copy.hostImageFormatHint}>
                <Choices>
                  {FORMAT_OPTIONS.map((format) => (
                    <Button
                      testID={`host-settings-format-${format}`}
                      label={format.toUpperCase()}
                      size="sm"
                      variant={draft().imageConvertFormat === format ? 'primary' : 'secondary'}
                      onPress={() => patch({ imageConvertFormat: format })}
                    />
                  ))}
                </Choices>
              </Row>
              <Row label={copy.hostImageMaxDimension}>
                <Choices>
                  {DIMENSION_OPTIONS.map((dimension) => (
                    <Button
                      testID={`host-settings-dimension-${dimension}`}
                      label={String(dimension)}
                      size="sm"
                      variant={draft().imageMaxDimension === dimension ? 'primary' : 'secondary'}
                      onPress={() => patch({ imageMaxDimension: dimension })}
                    />
                  ))}
                </Choices>
              </Row>
            </Section>
          ) : null}

          {props.group() === 'memory' ? (
            <Section title={copy.hostSettingsMemory}>
              <Row label={copy.hostMemoryEnabled} hint={copy.hostMemoryEnabledHint}>
                <Toggle
                  testID="host-settings-memory"
                  value={draft().memoryEnabled}
                  onChange={(value) => patch({ memoryEnabled: value })}
                />
              </Row>
              <Row label={copy.hostMemoryTopK} hint={copy.hostMemoryTopKHint}>
                <NumberField
                  testID="host-settings-memory-top-k"
                  value={draft().memoryNormalTopK}
                  onChange={(value) => patch({ memoryNormalTopK: value })}
                />
              </Row>
              <Row label={copy.hostMemoryRedistill} hint={copy.hostMemoryRedistillHint}>
                <Toggle
                  testID="host-settings-redistill"
                  value={draft().memoryRedistillEnabled}
                  onChange={(value) => patch({ memoryRedistillEnabled: value })}
                />
              </Row>
            </Section>
          ) : null}

          {props.group() === 'search' ? (
            <HostSearchGroup
              store={store}
              providers={base.searchProviders}
              defaultId={base.defaultSearchProviderId}
            />
          ) : null}

          {props.group() === 'quickinput' ? (
            <HostQuickInputGroup store={store} items={base.quickInputTemplates} />
          ) : null}

          {props.group() === 'storage' ? <HostStorageGroup store={store} /> : null}

          {props.group() === 'about' ? (
            <Section title={copy.hostSettingsAbout}>
              <Row label={copy.hostAboutVersion}>
                <Text testID="host-about-version" class="text-foreground" style={{ fontSize: 12 }}>
                  {versionText()}
                </Text>
              </Row>
              <Row label={copy.hostAboutShell}>
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  Native Shell
                </Text>
              </Row>
              <Row label={copy.hostAboutAuthor}>
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  WEI
                </Text>
              </Row>
              <Row label={copy.hostAboutEmail}>
                <Text class="text-muted-foreground" style={{ fontSize: 12 }}>
                  2016645682@qq.com
                </Text>
              </Row>
            </Section>
          ) : null}

          {/* 模型服务：与桌面端设置页同一个分组（Provider 清单 + 新增 / 导入） */}
          {props.group() === 'providers' ? <HostProviderBody store={store} /> : null}
        </View>
      </Scroll>

      {/* 底部：改动计数 + 保存 / 重新读（自带保存的分组不叠一条） */}
      {SELF_SAVING.includes(props.group()) ? null : (
        <View
          style={{
            flexDirection: 'row',
            alignItems: 'center',
            gap: 8,
            paddingHorizontal: 16,
            paddingVertical: 10,
            borderTopWidth: 1,
            borderTopColor: color('border'),
          }}
        >
          <Text
            testID="host-settings-footer"
            class="text-muted-foreground"
            style={{ flex: 1, fontSize: 12 }}
          >
            {footer()}
          </Text>
          <Button
            testID="host-settings-reload"
            label={copy.hostSettingsReload}
            size="sm"
            variant="ghost"
            disabled={busy()}
            onPress={reload}
          />
          <Button
            testID="host-settings-save"
            label={busy() ? copy.hostSettingsSaving : copy.hostSettingsSave}
            size="sm"
            variant="primary"
            disabled={blocked() || commit().changed === 0 || commit().invalid.length > 0}
            onPress={save}
          />
        </View>
      )}
    </View>
  )
}

/** 一组分段按钮（枚举型设置）。 */
function Choices(props: { children: JSX.Element[] }) {
  return <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 6 }}>{props.children}</View>
}

/** 布尔开关：两颗分段按钮（与桌面端「开 / 关」同形，也比开关更容易点中）。 */
function Toggle(props: { testID: string; value: boolean; onChange: (value: boolean) => void }) {
  return (
    <Choices>
      <Button
        testID={`${props.testID}-on`}
        label={copy.hostOn}
        size="sm"
        variant={props.value ? 'primary' : 'secondary'}
        onPress={() => props.onChange(true)}
      />
      <Button
        testID={`${props.testID}-off`}
        label={copy.hostOff}
        size="sm"
        variant={props.value ? 'secondary' : 'primary'}
        onPress={() => props.onChange(false)}
      />
    </Choices>
  )
}

/** 数字输入：只收集字符串，判数字在提交时（填一半不该被弹回去）。 */
function NumberField(props: { testID: string; value: string; onChange: (value: string) => void }) {
  return (
    <View style={{ width: 160 }}>
      <TextField testID={props.testID} value={props.value} onChange={props.onChange} />
    </View>
  )
}

/** 一块设置（标题 + 若干行）。 */
function Section(props: { title: string; children: JSX.Element | JSX.Element[] }) {
  return (
    <Card variant="flat" padding="sm">
      <View style={{ gap: 10 }}>
        <Text class="text-foreground" style={{ fontSize: 13, fontWeight: 600 }}>
          {props.title}
        </Text>
        {props.children}
      </View>
    </Card>
  )
}

/** 一行设置：左「标签 + 说明」，右控件；控件太宽时由调用方自己换行（不塞两列）。 */
function Row(props: { label: string; hint?: string; children?: JSX.Element }) {
  return (
    <View style={{ flexDirection: 'row', alignItems: 'center', gap: 10 }}>
      <View style={{ flex: 1, gap: 2 }}>
        <Text class="text-foreground" style={{ fontSize: 12 }}>
          {props.label}
        </Text>
        {props.hint ? (
          <Text class="text-muted-foreground" style={{ fontSize: 10 }}>
            {props.hint}
          </Text>
        ) : null}
      </View>
      {props.children}
    </View>
  )
}
