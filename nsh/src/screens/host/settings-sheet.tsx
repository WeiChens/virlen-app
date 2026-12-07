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
// 外观全部走 `ui/settings-form.tsx` 的骨架（内容内距 24 / 吸顶分组标题 / 行 `padding: 12 0`）：
// 12 个分组先前各用卡片拼行（卡套卡），与桌面端 `general-settings.scss` 的那一套不是一回事。
//
// ⚠️ 表单必须是**一个真组件**，且父组件只在「快照换了」时才重建它：nsh 里
// `{cond() ? <子树/> : null}` 是整块重插，不是 diff —— 输入框放进一个会被输入触发的绑定里，
// 每敲一个字就会换掉原生 Input（焦点丢、只有第一个字符落上）。分组切换同理：`group` 以
// **取值函数**传进来，父组件不在渲染期读它，切分组才不会把整张表单（连同草稿）重插。

import { Scroll, Text, View, appInfo, setColorScheme, signal } from 'nsh'
import { copy, setHostLocale } from '../../domain/copy'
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
  Drawer,
  EmptyState,
  NavTabs,
  SETTINGS_PADDING,
  Segmented,
  SettingRow,
  SettingSection,
  TITLE_BAR_HEIGHT,
  TextField,
  Toggle,
  type NavTabItem,
} from '../../ui'
import { font, color } from '../../ui/tokens'
import { HostProviderBody } from './provider-panel'
import { HostAppearanceGroup } from './settings-appearance'
import { HostQuickInputGroup } from './settings-quick-input'
import { HostSandboxRulesGroup } from './settings-rules'
import { HostSearchGroup } from './settings-search'
import { HostStorageGroup } from './settings-storage'

/** 左列分组：与桌面端设置页的导航同一套命名，值是本端的路由键。图标照桌面端那枚搬。 */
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

/**
 * 左列分组：与桌面端设置页的导航同一套命名，值是本端的路由键。图标照桌面端那枚搬。
 *
 * ⚠️ 写成**函数**而不是常量表：表项里的名字跟着界面语言变，而模块顶层只求值一次 ——
 * 拿常量表的话切语言后左列不跟（`copy` 是读取时取值的）。下面的选项表同理。
 */
const groups = (): NavTabItem[] => [
  { value: 'appearance', label: copy.hostSettingsAppearance, icon: 'system' },
  { value: 'chat', label: copy.hostSettingsChat, icon: 'message' },
  { value: 'data', label: copy.hostSettingsData, icon: 'folder' },
  { value: 'security', label: copy.hostSettingsSecurity, icon: 'lock' },
  { value: 'request', label: copy.hostSettingsRequest, icon: 'tool' },
  { value: 'image', label: copy.hostSettingsImage, icon: 'compass' },
  { value: 'memory', label: copy.hostSettingsMemory, icon: 'pin' },
  { value: 'search', label: copy.hostSettingsSearch, icon: 'search' },
  { value: 'storage', label: copy.hostSettingsStorage, icon: 'storage' },
  { value: 'quickinput', label: copy.hostSettingsQuickInput, icon: 'quick-input' },
  { value: 'providers', label: copy.hostProviders, icon: 'settings' },
  { value: 'about', label: copy.hostSettingsAbout, icon: 'info' },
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
        {/* 左列：分组导航（桌面端 180 宽的 settings-sidebar，底色 sidebar / 右边 1px）。
            外寑一层 `Scroll`：12 项 × 41pt ≈ 500pt，窗高小于 540 时最后几项就出屏了
            （桌面端为此外层写的就是 `overflow-y: auto`，17 篇小差异 11）。
            `flex: 1` 是纵向填满（外层默认列向）—— 不写就是内容高，Scroll 没得可滚。 */}
        <View
          class="bg-sidebar"
          style={{ width: 180, borderRightWidth: 1, borderRightColor: color('border') }}
        >
          <Scroll testID="host-settings-nav-scroll" style={{ flex: 1 }}>
            <NavTabs
              testID="host-settings-nav"
              items={groups()}
              value={props.group}
              onChange={(value) => props.onGroup(value as SettingsGroup)}
            />
          </Scroll>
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

/** 沙盒模式与权限三态的取值顺序，与桌面端设置页一致。 */
const sandboxOptions = (): { value: HostSettings['sandboxMode']; label: string; hint: string }[] => [
  { value: 'on', label: copy.hostSandboxOn, hint: copy.hostSandboxOnHint },
  { value: 'readonly', label: copy.hostSandboxReadonly, hint: copy.hostSandboxReadonlyHint },
  { value: 'off', label: copy.hostSandboxOff, hint: copy.hostSandboxOffHint },
]

const permissionOptions = (): { value: HostPermissionDecision; label: string }[] => [
  { value: 'allow', label: copy.hostPermissionAllow },
  { value: 'ask', label: copy.hostPermissionAsk },
  { value: 'deny', label: copy.hostPermissionDeny },
]

const FORMAT_OPTIONS = ['jpeg', 'png', 'webp'] as const
/** 与 core `vision/encode.rs::MAX_DIMENSIONS` 同一组档位（别的值会被引擎静默换成 1568）。 */
const DIMENSION_OPTIONS = [1024, 1568, 2048] as const

/** 外观三态（与 `nsh` 的 `setColorScheme` 同一取值域）。 */
const themeOptions = (): { value: HostSettings['theme']; label: string }[] => [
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
    sandboxOptions().find((option) => option.value === draft().sandboxMode)?.hint ?? ''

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
        <View style={{ width: '100%', padding: SETTINGS_PADDING }}>
          {/* 分组切换在这里：只换这一块（表单本体不重建，草稿跟着走） */}
          {props.group() === 'appearance' ? (
            <HostAppearanceGroup
              draft={draft}
              patch={patch}
              /* 主题 / 语言即时生效（字号与主题色的预览在那一组自己里），保存才落库 */
              onTheme={(theme) => {
                patch({ theme })
                setColorScheme(theme)
              }}
              onLanguage={(language) => {
                patch({ language })
                setHostLocale(language)
              }}
            />
          ) : null}

          {props.group() === 'chat' ? (
            <SettingSection testID="host-settings-chat" title={copy.hostSettingsChat}>
              <SettingRow label={copy.hostHideThinking} desc={copy.hostHideThinkingHint}>
                <Toggle
                  testID="host-settings-hide-thinking"
                  label={copy.hostHideThinking}
                  checked={draft().hideToolCallThink}
                  onChange={(value) => patch({ hideToolCallThink: value })}
                />
              </SettingRow>
              <SettingRow label={copy.hostAutoCompress} desc={copy.hostAutoCompressHint}>
                <Toggle
                  testID="host-settings-auto-compress"
                  label={copy.hostAutoCompress}
                  checked={draft().contextAutoCompress}
                  onChange={(value) => patch({ contextAutoCompress: value })}
                />
              </SettingRow>
              <SettingRow
                label={copy.hostAutoCompressThreshold}
                desc={copy.hostAutoCompressThresholdHint}
              >
                <NumberField
                  testID="host-settings-auto-compress-threshold"
                  value={draft().contextAutoCompressThreshold}
                  onChange={(value) => patch({ contextAutoCompressThreshold: value })}
                />
              </SettingRow>
              <SettingRow
                label={copy.hostNotifyComplete}
                desc={copy.hostNotifyCompleteHint}
                divider={false}
              >
                <Toggle
                  testID="host-settings-notify"
                  label={copy.hostNotifyComplete}
                  checked={draft().notifyOnComplete}
                  onChange={(value) => patch({ notifyOnComplete: value })}
                />
              </SettingRow>
            </SettingSection>
          ) : null}

          {props.group() === 'data' ? (
            <SettingSection title={copy.hostSettingsData} desc={copy.hostSettingsHint}>
              {/* 路径往往很长：整行给它，最多两行（挤在标签右侧那一小格会断成三四截） */}
              <SettingRow label={copy.hostDataDir} stack={true}>
                <Text
                  testID="host-settings-data-dir"
                  class="text-muted-foreground"
                  style={{ fontSize: font('xs'), numberOfLines: 2 }}
                >
                  {base.dataDir}
                </Text>
              </SettingRow>
              <SettingRow
                label={base.shared ? copy.hostDataShared : copy.hostDataOwn}
                divider={false}
              />
            </SettingSection>
          ) : null}

          {props.group() === 'security' ? (
            <View>
              <SettingSection title={copy.hostSettingsSecurity}>
                <SettingRow label={copy.hostSandboxMode} desc={sandboxHint()}>
                  <Segmented
                    testID="host-settings-sandbox"
                    accessibilityLabel={copy.hostSandboxMode}
                    items={sandboxOptions()}
                    value={() => draft().sandboxMode}
                    onChange={(value) =>
                      patch({ sandboxMode: value as HostSettings['sandboxMode'] })
                    }
                  />
                </SettingRow>
                <SettingRow
                  label={copy.hostAllowEnvPrompt}
                  desc={copy.hostAllowEnvPromptHint}
                  divider={false}
                >
                  <Toggle
                    testID="host-settings-allow-env"
                    label={copy.hostAllowEnvPrompt}
                    checked={draft().allowEnvPrompt}
                    onChange={(value) => patch({ allowEnvPrompt: value })}
                  />
                </SettingRow>
              </SettingSection>

              {/* 脱壳规则：自带保存（行级增删改，不混进底部草稿） */}
              <HostSandboxRulesGroup store={store} rules={base.sandboxIgnoreRules} />

              <SettingSection title={copy.hostPermissions} desc={copy.hostPermissionsHint}>
                {base.permissions.map((item, index) => (
                  <SettingRow
                    testID={`host-settings-permission-${item.name}`}
                    label={permissionLabel(item.name)}
                    desc={permissionHint(item.name)}
                    divider={index < base.permissions.length - 1}
                  >
                    <Segmented
                      testID={`host-settings-permission-${item.name}`}
                      items={permissionOptions()}
                      value={() => permissionOf(item.name)}
                      onChange={(value) =>
                        setPermission(item, value as HostPermissionDecision)
                      }
                    />
                  </SettingRow>
                ))}
              </SettingSection>
            </View>
          ) : null}

          {props.group() === 'request' ? (
            <SettingSection title={copy.hostSettingsRequest}>
              <SettingRow label={copy.hostMaxTokens} desc={copy.hostMaxTokensHint}>
                <NumberField
                  testID="host-settings-max-tokens"
                  value={draft().maxTokens}
                  onChange={(value) => patch({ maxTokens: value })}
                />
              </SettingRow>
              <SettingRow label={copy.hostMaxIterations} desc={copy.hostMaxIterationsHint}>
                <NumberField
                  testID="host-settings-max-iterations"
                  value={draft().maxIterations}
                  onChange={(value) => patch({ maxIterations: value })}
                />
              </SettingRow>
              <SettingRow label={copy.hostMaxToolRounds} desc={copy.hostMaxToolRoundsHint}>
                <NumberField
                  testID="host-settings-max-tool-rounds"
                  value={draft().maxToolRounds}
                  onChange={(value) => patch({ maxToolRounds: value })}
                />
              </SettingRow>
              <SettingRow label={copy.hostContextWindow} desc={copy.hostContextWindowHint}>
                <NumberField
                  testID="host-settings-context-window"
                  value={draft().contextWindowTokens}
                  onChange={(value) => patch({ contextWindowTokens: value })}
                />
              </SettingRow>
              <SettingRow label={copy.hostRetryCount} desc={copy.hostRetryCountHint}>
                <NumberField
                  testID="host-settings-retry-count"
                  value={draft().modelRequestRetryCount}
                  onChange={(value) => patch({ modelRequestRetryCount: value })}
                />
              </SettingRow>
              <SettingRow
                label={copy.hostDefaultWorkspace}
                desc={copy.hostDefaultWorkspaceHint}
                divider={false}
              >
                <TextField
                  testID="host-settings-workspace"
                  value={draft().defaultWorkspace}
                  placeholder={copy.hostWorkspaceDefaultPlaceholder}
                  stretch={true}
                  onChange={(value) => patch({ defaultWorkspace: value })}
                />
              </SettingRow>
            </SettingSection>
          ) : null}

          {props.group() === 'image' ? (
            <SettingSection title={copy.hostSettingsImage}>
              <SettingRow
                label={copy.hostImageVisionOptimize}
                desc={copy.hostImageVisionOptimizeHint}
              >
                <Toggle
                  testID="host-settings-vision-optimize"
                  label={copy.hostImageVisionOptimize}
                  checked={draft().imageVisionAnalyzeOptimize}
                  onChange={(value) => patch({ imageVisionAnalyzeOptimize: value })}
                />
              </SettingRow>
              <SettingRow label={copy.hostImageFormat} desc={copy.hostImageFormatHint}>
                <Segmented
                  testID="host-settings-format"
                  accessibilityLabel={copy.hostImageFormat}
                  items={FORMAT_OPTIONS.map((format) => ({
                    value: format,
                    label: format.toUpperCase(),
                  }))}
                  value={() => draft().imageConvertFormat}
                  onChange={(value) =>
                    patch({ imageConvertFormat: value as HostSettings['imageConvertFormat'] })
                  }
                />
              </SettingRow>
              <SettingRow label={copy.hostImageMaxDimension} divider={false}>
                <Segmented
                  testID="host-settings-dimension"
                  accessibilityLabel={copy.hostImageMaxDimension}
                  items={DIMENSION_OPTIONS.map((dimension) => ({
                    value: String(dimension),
                    label: String(dimension),
                  }))}
                  value={() => String(draft().imageMaxDimension)}
                  onChange={(value) =>
                    patch({ imageMaxDimension: Number(value) as HostSettings['imageMaxDimension'] })
                  }
                />
              </SettingRow>
            </SettingSection>
          ) : null}

          {props.group() === 'memory' ? (
            <SettingSection title={copy.hostSettingsMemory}>
              <SettingRow label={copy.hostMemoryEnabled} desc={copy.hostMemoryEnabledHint}>
                <Toggle
                  testID="host-settings-memory"
                  label={copy.hostMemoryEnabled}
                  checked={draft().memoryEnabled}
                  onChange={(value) => patch({ memoryEnabled: value })}
                />
              </SettingRow>
              <SettingRow label={copy.hostMemoryTopK} desc={copy.hostMemoryTopKHint}>
                <NumberField
                  testID="host-settings-memory-top-k"
                  value={draft().memoryNormalTopK}
                  onChange={(value) => patch({ memoryNormalTopK: value })}
                />
              </SettingRow>
              <SettingRow
                label={copy.hostMemoryRedistill}
                desc={copy.hostMemoryRedistillHint}
                divider={false}
              >
                <Toggle
                  testID="host-settings-redistill"
                  label={copy.hostMemoryRedistill}
                  checked={draft().memoryRedistillEnabled}
                  onChange={(value) => patch({ memoryRedistillEnabled: value })}
                />
              </SettingRow>
            </SettingSection>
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
            <SettingSection title={copy.hostSettingsAbout}>
              <SettingRow label={copy.hostAboutVersion}>
                <Text testID="host-about-version" class="text-foreground" style={{ fontSize: font('md') }}>
                  {versionText()}
                </Text>
              </SettingRow>
              <SettingRow label={copy.hostAboutShell}>
                <Text class="text-muted-foreground" style={{ fontSize: font('md') }}>
                  Native Shell
                </Text>
              </SettingRow>
              <SettingRow label={copy.hostAboutAuthor}>
                <Text class="text-muted-foreground" style={{ fontSize: font('md') }}>
                  WEI
                </Text>
              </SettingRow>
              <SettingRow label={copy.hostAboutEmail} divider={false}>
                <Text class="text-muted-foreground" style={{ fontSize: font('md') }}>
                  2016645682@qq.com
                </Text>
              </SettingRow>
            </SettingSection>
          ) : null}

          {/* 模型服务：与桌面端设置页同一个分组（Provider 清单 + 新增 / 导入） */}
          {props.group() === 'providers' ? <HostProviderBody store={store} /> : null}
        </View>
      </Scroll>

      {/* 底部：改动计数 + 保存 / 重新读（自带保存的分组不叠一条）。
          常显而不是「有改动才出现」：它是「这份表单的改动还没落库」的唯一提示，
          藏起来时人分不清「已经存了」和「没改过」—— 桌面端即时生效，本端没有这个等价物。 */}
      {SELF_SAVING.includes(props.group()) ? null : (
        <View
          style={{
            flexDirection: 'row',
            alignItems: 'center',
            gap: 8,
            paddingHorizontal: 16,
            paddingVertical: 12,
            borderTopWidth: 1,
            borderTopColor: color('border'),
          }}
        >
          <Text
            testID="host-settings-footer"
            class="text-muted-foreground"
            style={{ flex: 1, fontSize: font('sm') }}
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

/** 数字输入：只收集字符串，判数字在提交时（填一半不该被弹回去）。 */
function NumberField(props: { testID: string; value: string; onChange: (value: string) => void }) {
  return (
    <View style={{ width: 120 }}>
      <TextField testID={props.testID} value={props.value} onChange={props.onChange} />
    </View>
  )
}
