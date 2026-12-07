// 「通用」组的四行：语言 / 主题 / 主题色 / 字体大小。
//
// 为什么抽成一个文件：主题色那一行是「9 个色点 + hex 输入 + 恢复默认」三层控件，
// 塞回 `settings-sheet.tsx`（已 600 行）只会让它再长 100 行；而这一组恰好是「外观」一整块。
//
// ⚠️ 三项都是**即时预览**（换语言立刻换字、换色立刻换色、换字号立刻重排），保存才落库：
// 草稿模型下点一下看不到变化，人只会以为控件坏了。代价是「改了不保存，本次仍生效」——
// 与桌面端「即时生效即落库」的差别记在 `docs/nsh-client/ui-parity/15` 的小差异里。

import { Text, View } from 'nsh'
import { copy } from '../../domain/copy'
import type { HostSettingsDraft } from '../../domain/host-settings'
import type { HostSettings } from '../../state/host'
import { ACCENT_PRESETS, normalizeHex } from '../../theme/accent'
import { applyAccentColor } from '../../theme/apply'
import {
  Button,
  Segmented,
  SettingRow,
  SettingSection,
  TextField,
  color,
  font,
  setFontLevel,
} from '../../ui'

/** 语言两档（顺序与桌面端一致：中文在前）。 */
const languageOptions = (): { value: HostSettings['language']; label: string }[] => [
  { value: 'zh-CN', label: copy.hostLanguageZh },
  { value: 'en-US', label: copy.hostLanguageEn },
]

/** 字号三档（桌面端 `[data-font-size]` 的三档，值即那三档的键）。 */
const fontSizeOptions = (): { value: HostSettings['fontSize']; label: string }[] => [
  { value: 'small', label: copy.hostFontSizeSmall },
  { value: 'medium', label: copy.hostFontSizeMedium },
  { value: 'large', label: copy.hostFontSizeLarge },
]

/** 主题三态（与 `nsh` 的 `setColorScheme` 同一取值域）。 */
const themeOptions = (): { value: HostSettings['theme']; label: string }[] => [
  { value: 'system', label: copy.hostThemeSystem },
  { value: 'light', label: copy.hostThemeLight },
  { value: 'dark', label: copy.hostThemeDark },
]

/** 色点与 gap（桌面端 22 + 6；本端多一圈选中环，所以外层给 26）。 */
const SWATCH = 22
const SWATCH_BOX = 26

export interface HostAppearanceGroupProps {
  /** 草稿取值函数（父组件不在这里读成值：读成值会让每次改动重插整张表）。 */
  draft: () => HostSettingsDraft
  patch: (next: Partial<HostSettingsDraft>) => void
  /** 换主题（即时生效；草稿在父组件里，保存才落库）。 */
  onTheme: (theme: HostSettings['theme']) => void
  /** 换语言（即时生效：文案是全局的，不经过界面重建）。 */
  onLanguage: (language: HostSettings['language']) => void
}

export function HostAppearanceGroup(props: HostAppearanceGroupProps) {
  /** 当前生效色（`''` = 默认色；草稿里是非法值时也按默认色画色点）。 */
  const currentColor = (): string => normalizeHex(props.draft().accentColor) ?? ''

  /** 点色点 / 敲 hex：都同步草稿，并立即应用到界面（保存才落库）。 */
  const pickColor = (value: string): void => {
    props.patch({ accentColor: value })
    applyAccentColor(value)
  }

  /** 输入框右侧那句：空串 / 非法 / 生效中，三种事实分开说（非法要说清写法）。 */
  const accentNote = (): string => {
    const raw = props.draft().accentColor.trim()
    if (raw === '') return ''
    return normalizeHex(raw) ? '' : copy.hostAccentInvalid
  }

  return (
    <SettingSection testID="host-settings-appearance" title={copy.hostSettingsGeneral}>
      <SettingRow label={copy.hostLanguage} desc={copy.hostLanguageHint}>
        <Segmented
          testID="host-settings-language"
          accessibilityLabel={copy.hostLanguage}
          items={languageOptions()}
          value={() => props.draft().language}
          onChange={(value) => props.onLanguage(value as HostSettings['language'])}
        />
      </SettingRow>

      <SettingRow label={copy.hostTheme} desc={copy.hostThemeHint}>
        <Segmented
          testID="host-settings-theme"
          accessibilityLabel={copy.hostTheme}
          items={themeOptions()}
          value={() => props.draft().theme}
          onChange={(value) => props.onTheme(value as HostSettings['theme'])}
        />
      </SettingRow>

      {/* 主题色整行堆叠：9 个色点 + 输入框排不进「标签右侧」那一小格 */}
      <SettingRow label={copy.hostAccentColor} desc={copy.hostAccentHint} stack={true}>
        <View testID="host-settings-accent" style={{ gap: 10 }}>
          <View style={{ flexDirection: 'row', flexWrap: 'wrap', gap: 8 }}>
            {ACCENT_PRESETS.map((preset) => {
              const selected = currentColor() === preset.color
              return (
                // 选中态与桌面端同构：外层 2pt 自身色环 + 1 圈背景色缝（一个元素只能画一道边框，
                // 所以用「外层做环、内层做色块」，两层都居中、尺寸固定，选中不引起布局跳动）
                <View
                  testID={`host-accent-${preset.name}`}
                  accessibilityLabel={preset.label}
                  onPress={() => pickColor(preset.color)}
                  style={{
                    width: SWATCH_BOX,
                    height: SWATCH_BOX,
                    borderRadius: SWATCH_BOX / 2,
                    alignItems: 'center',
                    justifyContent: 'center',
                    // 选中：外层 2pt 自身色环；内层同步缩 4 —— 两者之间那 2pt 就是背景色的缝
                    // （只加环不缩块的话，环与块同色就连成一团，浅色档下只看起来“变大了”）
                    borderWidth: selected ? 2 : 0,
                    borderColor: preset.color,
                  }}
                >
                  <View
                    style={{
                      width: selected ? SWATCH - 4 : SWATCH,
                      height: selected ? SWATCH - 4 : SWATCH,
                      borderRadius: SWATCH / 2,
                      backgroundColor: preset.color,
                      borderWidth: 1,
                      borderColor: color('border'),
                    }}
                  />
                </View>
              )
            })}
          </View>
          <View style={{ flexDirection: 'row', alignItems: 'center', gap: 8 }}>
            <View style={{ width: 132 }}>
              <TextField
                testID="host-accent-hex"
                value={props.draft().accentColor}
                placeholder={copy.hostAccentHexPlaceholder}
                onChange={pickColor}
              />
            </View>
            <Button
              testID="host-accent-reset"
              label={copy.hostAccentReset}
              size="sm"
              variant="ghost"
              disabled={props.draft().accentColor.trim() === ''}
              onPress={() => pickColor('')}
            />
            <Text
              testID="host-accent-note"
              class="text-danger"
              style={{ flex: 1, fontSize: font('xs'), numberOfLines: 1 }}
            >
              {accentNote()}
            </Text>
          </View>
        </View>
      </SettingRow>

      <SettingRow label={copy.hostFontSize} desc={copy.hostFontSizeHint} divider={false}>
        <Segmented
          testID="host-settings-font-size"
          accessibilityLabel={copy.hostFontSize}
          items={fontSizeOptions()}
          value={() => props.draft().fontSize}
          onChange={(value) => {
            props.patch({ fontSize: value as HostSettings['fontSize'] })
            setFontLevel(value as HostSettings['fontSize'])
          }}
        />
      </SettingRow>
    </SettingSection>
  )
}
