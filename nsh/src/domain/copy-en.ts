// 英文文案表：与 `copy.ts` 的中文基准表**逐键对齐**（`CopyTable` 是 `typeof copyZh`，
// 漏一条或写错签名都会编译失败）。
//
// 术语口径（与桌面端 `en-US.json` 一致，别在这里另造词）：
// session / message / tool / engine / sandbox / sandbox bypass / context / compress /
// approval / permission / model / provider / workspace / memory / search / quick input。
// 参数顺序与中文表相同 —— 语序靠函数内部拼，不靠调用方。

import type { CopyTable } from './copy'

export const copyEn: CopyTable = {
  justNow: 'just now',
  yesterday: 'yesterday',
  minutesAgo: (n: number) => (n === 1 ? '1 minute ago' : `${n} minutes ago`),
  hoursAgo: (n: number) => (n === 1 ? '1 hour ago' : `${n} hours ago`),

  // ── 会话列表 ──
  untitledSession: 'Untitled session',
  working: 'Working',

  // ── 工具卡片 ──
  toolFallbackName: 'Tool',
  toolLines: (n: number) => (n === 1 ? '1 line' : `${n} lines`),
  toolMeta: (lines: number, chars: number) => `${lines} lines · ${chars} chars`,
  toolGroupLabel: (n: number) => (n === 1 ? '1 tool call' : `${n} tool calls`),
  toolGroupLines: (n: number) => `${n} lines in total`,
  toolOmitted: 'Output omitted',
  toolOmittedDetail:
    'Tool output was omitted (trimmed mode: tool details are not sent over a TURN relay or when the channel type is unknown, to save mobile traffic). Switch back to a direct connection and reopen the session to fetch the full text.',
  toolDeferred: 'Loading details…',
  toolNoOutput: 'This call produced no output',
  toolArgsTitle: 'Arguments',
  toolOutputTitle: 'Output',
  toolDiffTitle: 'Changes',
  toolDiffHunk: (index: number, total: number, added: number, removed: number) =>
    `Hunk ${index}/${total} · +${added} / −${removed}`,
  toolDiffMore: (n: number) => `…${n} more lines hidden`,
  toolDiffLineHint: 'Line numbers are within this hunk, not absolute file lines',
  expand: 'Expand',
  collapse: 'Collapse',

  // ── 系统消息（上下文摘要）──
  systemFallbackTag: 'System message',

  // ── 运行态 ──
  thinking: 'Thinking…',
  toolProgressPrefix: 'Generating tool call',
  runningToolPrefix: 'Running',
  runningToolFallback: 'Running tool',
  runtimePaused: 'Paused — continue on your computer',
  runtimeCompacting: 'Compacting context…',

  // ── 输入区 ──
  send: 'Send',
  stop: 'Stop',

  // ── 待应答交互 / 审批 ──
  interactionChoice: 'AI question',
  interactionAuth: 'Permission request',
  interactionTerminal: 'Confirm in terminal',
  interactionHighRisk: 'High risk',
  interactionCount: (n: number) => (n === 1 ? '1 item waiting for you' : `${n} items waiting for you`),
  interactionGlobal: 'Session unknown',
  interactionNoBody: '(no content)',
  interactionNoQuestion: '(no question text)',
  interactionSandboxBypass: 'No sandbox',
  riskSafe: 'Safe',
  riskInstall: 'Installs',
  riskDangerous: 'Dangerous',
  interactionEditOnDesktop: 'Edit it on your computer',
  choiceReplyPlaceholder: 'Type your answer…',
  choiceExtraPlaceholder: 'Extra notes (optional)',
  multiHint: 'Multiple choices allowed',
  submitChoice: 'Submit',
  submitting: 'Submitting…',
  allow: 'Allow',
  confirmRun: 'Run anyway',
  runAsIs: 'Run as is',
  deny: 'Deny',
  cancel: 'Cancel',
  edit: 'Edit',
  shelve: 'Shelve',
  highRiskTitle: 'High-risk action — confirm again',
  highRiskFoldedHint: 'The detail is collapsed — expand it and check before allowing',
  ackHighRisk: 'I checked the above and want to allow it',
  interactionHostHandled: 'Handled on your computer',
  interactionExpired: 'Expired (your computer stopped waiting)',
  answerNotFound: 'This request was already handled (or expired) on your computer',
  answerAlreadySettled: 'This request was already handled on your computer',
  answerConfirmRequired: 'This is a high-risk action: it needs a second confirmation',
  answerInvalidValue: 'The selection cannot be empty',
  answerUnsupported: 'Your computer does not support this action',
  answerUnknown: 'This request has expired',

  appName: 'Virlen',

  // ── 本机模式 ──
  hostTitle: 'Local mode',
  hostWelcomeTitle: 'New chat',
  hostWelcomeHint: 'Type below to start a new session',
  hostDemoShort: 'Demo mode',
  hostDemoNotice:
    'Demo mode: no model is configured on this machine — replies are scripted and never leave the device.',
  hostEmptyHint: 'Send a message; the engine creates the database on this machine',
  hostNewSession: 'New session',
  hostSendPlaceholder: 'Say something…',
  hostNoMessages: 'No messages yet',
  hostEngineError: 'Local engine error',
  hostOpening: 'Opening the local engine…',
  hostNotifyDone: 'Reply finished',
  hostNotifyFailed: 'Reply failed',
  hostNotifyApproval: (kind: string) => `Waiting for you: ${kind}`,
  hostWorking: 'The engine is running…',
  hostModelLine: (provider: string, model: string) => `${provider} · ${model}`,
  hostNoSessions: 'No sessions on this machine yet',
  hostImport: 'Import desktop settings',
  hostImportOwn: 'Import previous local data',
  hostImportDone: (count: number, provider: string, model: string) =>
    `Imported ${count} settings · ${provider} · ${model}`,
  hostImportStillDemo: 'Imported, but no provider is usable (does the desktop app have one?)',
  hostImportFailed: 'Importing settings failed',
  dismiss: 'Got it',

  // ── 设置面板 ──
  hostSettingsTitle: 'Settings',
  hostSettingsHint:
    'These keys are shared with the desktop app and the CLI (stored in app_settings): changes apply to both.',
  hostSettingsFailed: 'Reading settings failed',
  hostSettingsSaveFailed: 'Saving settings failed',
  hostSettingsSaved: 'Settings saved',
  hostSettingsSave: 'Save',
  hostSettingsSaving: 'Saving…',
  hostSettingsReload: 'Reload',
  hostSettingsChanged: (n: number) => (n === 1 ? '1 unsaved change' : `${n} unsaved changes`),
  hostSettingsNoChange: 'No changes',
  hostSettingsInvalid: (names: string) => `These values are invalid: ${names}`,
  hostSettingsClose: 'Close settings',
  hostOn: 'On',
  hostOff: 'Off',

  // 数据与配置
  hostSettingsData: 'Data',
  hostDataDir: 'Data directory',
  hostDataShared:
    'The same data directory as the desktop app: sessions, attachments, skills and settings all live there (no migration).',
  hostDataOwn: 'Local mode uses its own data directory (independent from the desktop app).',
  hostDataConflict:
    'The desktop app is running: both processes share one database and startup maintenance deletes rows. Close one of them.',
  hostDataRunning: 'A session is replying: stop it (or wait for the turn to end) before changing settings.',

  // 安全与权限
  hostSettingsSecurity: 'Security',
  hostSandboxMode: 'Command sandbox',
  hostSandboxOn: 'On',
  hostSandboxOnHint:
    'Commands run in a restricted sandbox; AI asks to bypass it for commands that need piped stdio (vitest & co)',
  hostSandboxReadonly: 'Read-only',
  hostSandboxReadonlyHint: 'No writes inside the sandbox; every bypass request is denied',
  hostSandboxOff: 'Off',
  hostSandboxOffHint: 'Commands run directly on the system — do not turn this off unless you know the risk',
  hostAllowEnvPrompt: 'Environment info in the system prompt',
  hostAllowEnvPromptHint: 'Carries OS / architecture / current workspace (turn off to save some tokens)',
  hostPermissionsHint:
    'Each permission has three states: allow / ask / deny. Items missing from the table use the default.',
  hostPermissions: 'Permissions',
  hostPermissionAllow: 'Allow',
  hostPermissionAsk: 'Ask',
  hostPermissionDeny: 'Deny',
  hostPermNormal: 'Normal terminal commands',
  hostPermNormalHint: 'Safe commands (git status / ls …)',
  hostPermInstall: 'Install commands',
  hostPermInstallHint: 'Package installs (npm / pip / cargo …)',
  hostPermDangerous: 'Dangerous terminal commands',
  hostPermDangerousHint: 'Delete / system-modifying commands',
  hostPermScript: 'Script execution',
  hostPermScriptHint: 'Create and run script files',
  hostPermBackground: 'Background services',
  hostPermBackgroundHint: 'Long-running processes (npm run dev / vite / file watchers)',
  hostPermSandboxCommand: 'Sandbox bypass · commands',
  hostPermSandboxCommandHint:
    'AI asks to run a command without the sandbox; the stricter of this and the command permission wins',
  hostPermSandboxScript: 'Sandbox bypass · scripts',
  hostPermSandboxScriptHint:
    'AI asks to run a script without the sandbox; the stricter of this and the script permission wins',
  hostSandboxRules: (n: number) => (n === 1 ? 'Sandbox bypass rules: 1 active' : `Sandbox bypass rules: ${n} active`),
  hostSandboxRulesHint:
    'Matching commands skip the bypass approval and run without the sandbox; list order is priority.',
  hostRuleAdd: 'Add rule',
  hostRuleEmpty: 'No rules yet',
  hostRuleName: 'Name',
  hostRuleKind: 'Match',
  hostRuleKindText: 'Text',
  hostRuleKindRegex: 'Regex',
  hostRuleKindJs: 'JS',
  hostRuleTextMode: 'Compare',
  hostRuleTextExact: 'Exact',
  hostRuleTextPrefix: 'Prefix',
  hostRuleTextSuffix: 'Suffix',
  hostRulePattern: 'Pattern',
  hostRuleCase: 'Case sensitive',
  hostRuleEnabled: 'Enabled',
  hostRuleDelete: 'Delete',
  hostRuleSave: 'Save rule',
  hostRuleLimit: 'Up to 50 rules',
  hostRulePatternPlaceholder: (kind: string) =>
    kind === 'js' ? 'function matchCommand(cmd) { return false }' : 'command snippet',

  // 请求与上下文
  hostSettingsRequest: 'Requests',
  hostMaxTokens: 'Reply length',
  hostMaxTokensHint: 'Maximum tokens per reply',
  hostMaxIterations: 'Verification rounds',
  hostMaxIterationsHint: 'How many “verify → continue” rounds a turn may run',
  hostMaxToolRounds: 'Tool rounds',
  hostMaxToolRoundsHint: 'How many consecutive tool rounds a turn may run',
  hostContextWindow: 'Context window',
  hostContextWindowHint: 'The token count the usage ring shows as 100%',
  hostRetryCount: 'Request retries',
  hostRetryCountHint: '4 seconds apart; 0 = no retry',
  hostDefaultWorkspace: 'Default workspace',
  hostDefaultWorkspaceHint: 'Directory for new sessions; empty = home directory',
  hostWorkspaceDefaultPlaceholder: '(not set: new sessions use the home directory)',

  // 图片
  hostSettingsImage: 'Images',
  hostImageVisionOptimize: 'Local image extraction',
  hostImageVisionOptimizeHint:
    'Extract text and UI elements on-device before sending, to save tokens',
  hostImageFormat: 'Send format',
  hostImageFormatHint: 'Images are stored in this format and scaled down past the longest edge',
  hostImageMaxDimension: 'Longest edge',

  // 记忆
  hostSettingsMemory: 'Memory',
  hostMemoryEnabled: 'Enable memory',
  hostMemoryEnabledHint: 'Inject the assembled memory section into the system prompt',
  hostMemoryTopK: 'Normal memories injected',
  hostMemoryTopKHint: 'Permanent memories are not limited; 1–20',
  hostMemoryRedistill: 'Background re-distill',
  hostMemoryRedistillHint: 'Merge duplicates when idle (costs tokens; can be turned off)',

  // 外观 / 通用
  hostSettingsAppearance: 'General',
  hostSettingsGeneral: 'General',
  hostLanguage: 'Language',
  hostLanguageHint: 'Language of the interface',
  hostLanguageZh: '简体中文',
  hostLanguageEn: 'English',
  hostAccentColor: 'Accent color',
  hostAccentHint: 'Buttons, selection, links and the focus ring follow it',
  hostAccentCustom: 'Custom value',
  hostAccentHexPlaceholder: '#4F46E5',
  hostAccentInvalid: 'Use #RRGGBB (or #RGB)',
  hostAccentReset: 'Reset',
  hostFontSize: 'Font size',
  hostFontSizeHint: 'Text size in the interface and chat (icons and spacing stay)',
  hostFontSizeSmall: 'Small',
  hostFontSizeMedium: 'Medium',
  hostFontSizeLarge: 'Large',
  hostTheme: 'Theme',
  hostThemeHint: 'On “Follow system”, light and dark follow the OS',
  hostThemeSystem: 'System',
  hostThemeLight: 'Light',
  hostThemeDark: 'Dark',

  // 聊天
  hostSettingsChat: 'Chat',
  hostHideThinking: 'Hide reasoning',
  hostHideThinkingHint: 'Collapse reasoning by default (expand it when you need it)',
  hostAutoCompress: 'Auto-compress context',
  hostAutoCompressHint:
    'Compress once after a turn when usage passes the threshold (using the default mode picked in the context panel)',
  hostAutoCompressThreshold: 'Auto-compress threshold',
  hostAutoCompressThresholdHint: 'Usage percentage that triggers it; 100 = only when the ring is full',
  hostNotifyComplete: 'Notify when finished',
  hostNotifyCompleteHint: 'Send a system notification when a turn ends while the window is in the background',

  // 快捷输入
  hostSettingsQuickInput: 'Quick input',
  hostQuickInputHint: 'Tap to fill the composer; press Save when done',
  hostQuickInputPlaceholder: 'e.g. What is in the news today?',
  hostQuickInputAdd: 'Add',
  hostQuickInputDelete: 'Delete',
  hostQuickInputEmpty: 'No quick inputs yet',
  hostQuickInputSave: 'Save quick inputs',
  hostQuickInputLimit: 'Up to 30 items, 100 characters each',

  // 存储
  hostSettingsStorage: 'Storage',
  hostStorageTotal: 'Total',
  hostStorageDb: 'Database',
  hostStorageWal: 'Write-ahead log',
  hostStorageReclaimable: 'Reclaimable',
  hostStoragePages: (pages: number, size: string) => `${pages} pages · ${size}`,
  hostStorageAttachments: 'Image attachments',
  hostStorageFiles: (n: number, size: string) => (n === 1 ? `1 file · ${size}` : `${n} files · ${size}`),
  hostStorageSessions: 'Sessions',
  hostStorageMessages: 'Messages',
  hostStorageCheckpoint: 'Compaction log',
  hostStorageVacuum: 'Vacuum database',
  hostStorageGc: 'Clean up images',
  hostStorageBusyAction: 'Working…',
  hostStorageHint: 'Vacuum takes the connection exclusively (10–60 s for hundreds of MB); do not send while it runs.',
  hostStorageActionFailed: 'Storage operation failed',
  hostStorageBusy: 'The database is busy — try again later',
  hostStorageFreed: (size: string) => `Reclaimed ${size}`,
  hostStorageNothingToClean: 'No images to clean up',
  hostStorageUnavailable: 'Local data is unavailable',

  // 关于
  hostSettingsAbout: 'About',
  hostAboutVersion: 'Version',
  hostAboutShell: 'UI framework',
  hostAboutAuthor: 'Author',
  hostAboutEmail: 'Email',

  // 搜索源
  hostSettingsSearch: 'Search',
  hostSearchManageHint: 'Only one is the default; leave the key empty to keep it unchanged.',
  hostSearchAdd: 'Add search provider',
  hostSearchSourceEmpty: 'No search providers yet',
  hostSearchName: 'Name',
  hostSearchType: 'Type',
  hostSearchBaseUrl: 'Base URL',
  hostSearchKey: 'API Key',
  hostSearchKeyKeep: 'Empty = keep the current key',
  hostSearchKeySet: (hint: string) => `Set (ends with ${hint})`,
  hostSearchEnabled: 'Enabled',
  hostSearchDefault: 'Set as default',
  hostSearchDefaultMark: 'Default',
  hostSearchDelete: 'Delete',
  hostSearchSave: 'Save search provider',
  hostSearchLimit: 'Up to 20 providers',

  // ── 模型面板 ──
  hostModels: 'Models',
  hostModelsEmpty: 'No models available',
  hostModelsEmptyHint: 'Configure a provider first (or import from the desktop app), then come back',
  hostProviderDisabled: 'Disabled',
  hostProviderNoKey: 'No API key',
  hostProviderCurrent: 'In use',
  hostModelSwitched: (provider: string, model: string) => `Switched to ${provider} · ${model}`,
  hostModelsFailed: 'Reading the model list failed',
  hostUseModelFailed: 'Switching the model failed',
  hostModelScope: (scope: string) =>
    scope ? `This session: ${scope} (new sessions keep the default)` : 'No session yet: the pick becomes the default for new sessions',
  hostSessionSwitched: (provider: string, model: string) => `This session switched to ${provider} · ${model}`,
  hostSessionModelFailed: 'Switching the session model failed',
  hostEffort: 'Reasoning effort',
  hostEffortDefault: 'Default',
  hostEffortSwitched: (level: string) => (level ? `Reasoning effort: ${level}` : 'Reasoning effort: provider default'),
  hostEffortEffective: (level: string) => `Provider default (effective: ${level})`,

  // ── 模型气泡 ──
  hostModelSearch: 'Search models or providers',
  hostModelSearchClear: 'Clear input',
  hostModelNoMatch: (keyword: string) => `No model matches “${keyword}”`,
  hostModelGroupEmpty: 'No models yet — fetch the list first',
  hostModelNoProvider: 'No model provider available',
  hostModelNoProviderHint: 'Add and enable a model provider in Settings first',
  hostModelMore: 'Model settings & reasoning effort',

  // ── 侧栏 ──
  hostSearchPlaceholder: 'Search sessions',
  hostSearchEmpty: 'No matching sessions',
  hostGroupToday: 'Today',
  hostGroupYesterday: 'Yesterday',
  hostGroupWeek: 'Last 7 days',
  hostGroupEarlier: 'Earlier',
  hostRename: 'Rename',
  hostRenameSave: 'Save',
  hostRenamePlaceholder: 'Session title',
  hostRenameFailed: 'Rename failed',
  hostSessionActions: 'Session actions',
  hostDeleteTitle: 'Delete this session?',
  hostDeleteBody: 'The session and its messages are removed from the local database and cannot be recovered.',
  hostDelete: 'Delete',
  hostDeleteFailed: 'Deleting the session failed',
  hostGroupPinned: 'Pinned',
  hostPin: 'Pin',
  hostUnpin: 'Unpin',
  hostArchive: 'Archive',
  hostUnarchive: 'Unarchive',
  hostShowArchived: (n: number) => `Show archived (${n})`,
  hostHideArchived: 'Hide archived',
  hostArchivedBadge: 'Archived',
  hostWaitingAnswer: 'Waiting for you',
  hostSessionFlagsFailed: 'Changing session flags failed',

  // ── 消息检索 ──
  hostSearch: 'Search',
  hostSearchInputPlaceholder: 'Search messages… (Enter to search)',
  hostSearchScopeAll: 'All sessions',
  hostSearchScopeSession: 'This session',
  hostSearchRoleAll: 'All',
  hostSearchRoleUser: 'Me',
  hostSearchRoleAssistant: 'AI',
  hostSearchRoleTool: 'Tools',
  hostSearching: 'Searching…',
  hostSearchNoHits: 'No matching messages',
  hostSearchIdle: 'Type a keyword and press Enter',
  hostSearchMore: 'Load more',
  hostSearchMoreHint: 'More hits are available',
  hostSearchFailed: 'Searching messages failed',

  // ── 图片附件 ──
  hostImageOnly: (n: number) => (n > 1 ? `Analyze these ${n} images` : 'Analyze this image'),
  hostImageAdd: 'Add image',
  hostImageRemove: 'Remove this image',
  hostImageFailed: 'Adding the image failed',
  hostDropNotImage: (names: string) => `Images only; skipped: ${names}`,
  hostDropHint: 'Drop to add images',
  hostImageUnavailable: 'Image unavailable',
  hostInterrupted: 'Interrupted',
  hostInterruptedHint: 'The reply was interrupted while streaming (app quit or crashed); what was produced is kept',
  hostImageClose: 'Close preview',

  // ── 思考过程 ──
  hostReasoning: 'Reasoning',
  hostReasoningLive: 'Thinking…',

  // ── 复制与消息动作 ──
  copyCode: 'Copy code',
  codeFullscreen: 'Full screen',
  copyMessage: 'Copy this message',
  editMessage: 'Edit and resend',
  hostShowMore: 'Show more',
  hostCopied: 'Copied to clipboard',
  copyFailed: 'Copy failed',
  hostEditFilled: 'Put back into the composer (the original message is kept)',

  // ── 滚动／排队 ──
  hostJumpLatest: 'Jump to latest',
  hostLoadOlder: 'Load earlier messages',
  hostAnchorJump: (index: number) => `Jump to message ${index}`,
  hostLoadingOlder: 'Loading earlier messages…',
  hostOlderFailed: 'Loading earlier messages failed',
  hostQueueSend: 'Queue message',
  hostQueueTitle: (n: number) => (n === 1 ? '1 queued (sent after this turn)' : `${n} queued (sent after this turn)`),
  hostQueueRemove: 'Remove from queue',
  hostQueueImages: (n: number) => (n === 1 ? '1 image' : `${n} images`),
  hostSearchMeta: (title: string, time: string) => `${title || 'Untitled session'} · ${time}`,

  // ── 上下文压缩 ──
  hostCompress: 'Compress',
  hostCompressTitle: 'Compress context',
  hostCompressIntro:
    'Condenses the whole history into one summary appended at the end. Old messages stay in the database (still searchable), but every later request sends only the summary — this cannot be undone.',
  hostCompressModeAi: 'AI summary',
  hostCompressModeRaw: 'Text compaction',
  hostCompressModeAiHint: 'One model call: the most token-efficient, slower and billed',
  hostCompressModeRawHint: 'Rendered locally: milliseconds, no cost; text is kept, only long tool output is trimmed',
  hostCompressDefault: 'Default',
  hostCompressStart: 'Start compressing',
  hostCompressRunning: 'Compressing…',
  hostCompressStop: 'Stop',
  hostCompressCancelHint: 'An AI summary may take a while; you can stop it any time (spent tokens are not refunded)',
  hostCompressBack: 'Back to chat',
  hostCompressNeedSession: 'Open a session first',
  hostCompressUsage: (percent: number, used: string, window: string) =>
    `Currently ${percent}% (${used} / ${window})`,
  hostCompressNoUsage: 'No usage data for this session yet: send a message to see it',
  hostCompressUnreadable: 'Usage unavailable (compression still works — the engine guards it)',
  hostCompressDone: (value: {
    mode: string
    before: string
    beforePercent: number | null
    after: string
    afterPercent: number
    omittedChars: number
    elapsedMs: number
    usage: string | null
    estimated: boolean
  }) => {
    const elapsed =
      value.elapsedMs >= 1000 ? `${(value.elapsedMs / 1000).toFixed(1)}s` : `${value.elapsedMs}ms`
    const before =
      value.beforePercent === null ? value.before : `${value.before} (${value.beforePercent}%)`
    const omitted = value.omittedChars > 0 ? `, omitted ${value.omittedChars} chars` : ''
    const usage = value.usage
      ? `, summary call ${value.usage} tok${value.estimated ? ' (estimated)' : ''}`
      : ''
    return `Compressed (${value.mode}): ${before} → ${value.after} (${value.afterPercent}%), took ${elapsed}${omitted}${usage}`
  },
  hostCompressFailed: 'Compression failed',

  // ── 输入区的占用环 ──
  hostRingUsage: (used: string, window: string, percent: number) =>
    `${used} / ${window} tokens (${percent}%)`,
  hostRingCompress: 'Click to compress',
  hostRingCompacting: 'Compacting context… (click to cancel)',
  hostRingBusy: 'Replying — stop first, then compress',

  // ── 摘要卡 ──
  hostSummaryTag: 'Context compressed',
  hostSummaryTokens: (n: string) => `About ${n} after compression`,
  hostSummaryTransfer: 'Move to a new chat',
  hostSummaryTransferred: 'Moved to a new chat',
  hostSummaryTransferFailed: 'Moving to a new chat failed',

  // ── 工作目录 ──
  hostWorkspace: 'Workspace',
  hostWorkspaceTitle: 'Workspace',
  hostWorkspaceBack: 'Back to chat',
  hostWorkspaceIntro:
    'Tools can only read and write inside this directory (the sandbox root); the paths in the system prompt and project rules (AGENTS.md) come from it too — so it can only be changed before the session starts.',
  hostWorkspaceCurrent: (path: string) => `Current: ${path}`,
  hostWorkspaceUnset: (fallback: string) =>
    fallback ? `Not set (following the default: ${fallback})` : 'Not set (following the default directory)',
  hostWorkspaceDefaultTag: 'Default',
  hostWorkspaceMissing:
    'This directory is gone (deleted or renamed elsewhere): tools will fail — pick another one or start a new chat.',
  hostWorkspaceLocked: (count: number) =>
    `This session has already started (${count} messages): the workspace is fixed at the start.`,
  hostWorkspaceNewSession: 'New chat',
  hostWorkspaceRecent: 'Recent',
  hostWorkspacePlaceholder: 'Absolute path, e.g. E:\\code\\proj',
  hostWorkspaceHint: 'Supports ~ and %USERPROFILE%; must be an existing folder',
  hostWorkspaceSave: 'Use this directory',
  hostWorkspaceSaving: 'Setting…',
  hostWorkspaceSaved: (path: string) => `Workspace set to ${path}`,
  hostWorkspaceFailed: 'Setting the workspace failed',
  hostWorkspaceNeedSession: 'Open a session first',

  // ── 侧栏文件树 ──
  hostFilesReload: 'Reload',
  hostFilesEmpty: 'This directory is empty',
  hostFilesLoading: 'Loading…',
  hostFilesFailed: 'Reading the directory failed',
  hostFilesTruncated: (shown: number, total: number) => `Showing the first ${shown} of ${total} items`,

  hostSidebarShow: 'Show sidebar',
  hostSidebarHide: 'Hide sidebar',
  hostSidebarResize: 'Resize sidebar',

  // ── Provider 面板 ──
  hostSettings: 'Settings',
  hostProviders: 'Models',
  hostProvidersHint: 'Keys are stored only in the local database and shown by their last digits; leave the field empty to keep it.',
  hostProviderAdd: 'Add provider',
  hostProviderEdit: 'Edit',
  hostProviderCancel: 'Cancel',
  hostProviderSave: 'Save',
  hostProviderSaving: 'Saving…',
  hostProviderDelete: 'Delete',
  hostProviderDeleteConfirm: 'Click delete again',
  hostProviderName: 'Name',
  hostProviderNamePlaceholder: 'Empty = provider name',
  hostProviderType: 'Protocol',
  hostProviderBaseUrl: 'Base URL',
  hostProviderBaseUrlPlaceholder: 'https://api.example.com/v1',
  hostProviderKey: 'API Key',
  hostProviderKeyPlaceholder: 'Paste the key',
  hostProviderKeyStored: (hint: string) => `Saved ${hint} (empty keeps it)`,
  hostProviderModels: 'Models (one per line)',
  hostProviderModelCount: (n: number) => (n === 1 ? '1 model' : `${n} models`),
  hostProviderModelsPlaceholder: 'deepseek-chat',
  hostProviderEnabled: 'Enabled',
  hostProviderDisabledToggle: 'Disabled',
  hostProviderFetchModels: 'Fetch models',
  hostProviderFetching: 'Fetching…',
  hostProviderVerify: 'Test connection',
  hostProviderVerifying: 'Testing…',
  hostProviderTemplate: 'Provider template',
  hostProvidersEmpty: 'No provider configured yet',
  hostProvidersEmptyHint: 'Pick a template, paste a key, and you can leave demo mode',
  hostProviderSaved: (name: string) => `Saved ${name}`,
  hostProviderDeleted: (name: string) => `Deleted ${name}`,
  hostProviderSaveFailed: 'Saving the provider failed',
  hostProviderDeleteFailed: 'Deleting the provider failed',
  hostProvidersFailed: 'Reading the provider list failed',
  hostProviderCatalogFailed: 'Reading the provider catalog failed',
  hostFetchModelsFailed: 'Fetching models failed',
  hostFetchModelsDone: (n: number) => `Fetched ${n} models`,
  hostVerifyFailed: 'Testing the connection failed',
  hostVerifyDone: (text: string) => (text.trim() ? `Connection works · reply: ${text.trim()}` : 'Connection works'),
  hostConfigureProvider: 'Configure provider',

  // ── 窗口标题栏 ──
  windowMinimize: 'Minimize',
  windowMaximize: 'Maximize',
  windowClose: 'Close',

  // ── 托盘 ──
  trayShow: 'Show main window',
  trayQuit: 'Quit Virlen',

  // ── 角色标签 ──
  roleUser: 'Me',
  roleAssistant: 'AI',
  roleSystem: 'System',
}
