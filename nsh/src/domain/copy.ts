// 文案（一期中文硬编码；二期接 nsh/i18n 的 locales/ 时整体替换本文件）。
//
// 为什么不是 t() / tpl()：桌面端那套 key 即中文、223KB 的 en-US.json 是 Web 侧资产，
// 且 NSH 端一期只有中文。抄一份 JSON 只会变成第二份翻译源（见 docs/nsh-client/00 §4）。

/** 相对时间分档（口径与桌面端 src/utils/time.ts 一致，见 copied/time.ts） */
export const copy = {
  justNow: '刚刚',
  yesterday: '昨天',
  minutesAgo: (n: number) => `${n}分钟前`,
  hoursAgo: (n: number) => `${n}小时前`,
  daysAgo: (n: number) => `${n}天前`,

  // ── 会话列表（M3）──
  /** 电脑侧允许空标题（新会话还没起名），空白行会被当成「列表坏了」。 */
  untitledSession: '未命名会话',
  noSessions: '这台电脑上还没有会话',
  /** 拉列表失败时的前缀，后面接电脑端给的具体原因。 */
  listFailed: '读取会话列表失败',
  /** 电脑侧权威的 run 状态（本地没有 run 状态，不要推测）。 */
  working: '工作中',
  pinned: '置顶',
  disconnect: '断开',
  back: '返回',
  retry: '重试',
  /** 还没拉到列表 —— 此时说「没有会话」是不成立的结论。 */
  loadingSessions: '正在读取会话列表…',

  // ── 消息流（M4）──
  loadingMessages: '正在读取消息…',
  noMessages: '这个会话还没有消息',
  /** 拉消息失败时的前缀，后面接电脑端给的具体原因。 */
  messagesFailed: '读取消息失败',
  loadOlderFailed: '读取更早的消息失败',
  /** 列表顶端的「还有更早的消息」提示（点它 / 上滑都触发回补）。 */
  loadOlder: '加载更早的消息',
  loadingOlder: '正在加载更早的消息…',

  // ── 工具卡片 ──
  /** 电脑侧没解析出工具名时的中性文案（**不猜**）。 */
  toolFallbackName: '工具',
  toolLines: (n: number) => `${n} 行`,
  toolMeta: (lines: number, chars: number) => `${lines} 行 · ${chars} 字符`,
  toolGroupLabel: (n: number) => `${n} 次工具调用`,
  toolGroupLines: (n: number) => `共 ${n} 行`,
  /** 折叠态标签：按链路档位省略（**不是**「没有输出」）。 */
  toolOmitted: '输出已省略',
  /**
   * 展开后的省略说明。要同时回答三件事：这是**策略**（省流量）、**何时会这样**
   * （TURN 中继 / 通道类型未判定）、**怎么拿回全文**（切回直连后重开会话）。
   */
  toolOmittedDetail:
    '工具输出已省略（精简档：TURN 中继 / 通道类型未判定时不下发工具详情，省的是手机流量）。切回直连后重开会话可拉取全文。',
  /** 两阶段加载：细节马上会补 —— 与「已省略」是两种事实，不能混。 */
  toolDeferred: '正在加载详细内容…',
  toolNoOutput: '这次调用没有输出',
  /** 展开态的两块标题。 */
  toolArgsTitle: '入参',
  toolOutputTitle: '输出',
  /** 改文件的工具：展开后画 diff，标题写清「这是改动」。 */
  toolDiffTitle: '改动',
  /** 多处改动时每块的牌子（序号 / 总数 / 增删行数）。 */
  toolDiffHunk: (index: number, total: number, added: number, removed: number) =>
    `第 ${index}/${total} 处 · 新增 ${added} 行、删除 ${removed} 行`,
  /** diff 超过展示上限时的尾行（省略的总是**尾部**，与中间的改动无关）。 */
  toolDiffMore: (n: number) => `…还有 ${n} 行未显示`,
  /** diff 只给行号、没有文件绝对行号：入参里没有起始行，不编。 */
  toolDiffLineHint: '行号是这一段的，不是文件里的绝对行号',
  expand: '展开',
  collapse: '收起',

  // ── 系统消息（上下文摘要）──
  systemFallbackTag: '系统消息',

  // ── 运行态（M5）──
  /** `working` 且没有更具体的话可说时的兜底。 */
  thinking: '正在思考…',
  /** 参数累积期（引擎此时不发任何事件，不说一句就像卡死）。 */
  toolProgressPrefix: '正在生成工具调用',
  runningToolPrefix: '正在执行',
  /** 拿不到工具名（旧电脑端）时的中性话，不编一个名字。 */
  runningToolFallback: '正在执行工具',
  /** 并行工具没列全时的计数行。 */
  runningMore: (n: number) => `等 ${n} 个工具`,
  /** 暂停态：几乎只在电脑端关窗 / 崩溃恢复后出现，所以要说「去电脑上」。 */
  runtimePaused: '已暂存，请在电脑上继续',
  runtimeCompacting: '正在压缩上下文…',

  // ── 输入区（M5）──
  draftPlaceholder: '说点什么…',
  send: '发送',
  stop: '停止',
  /** 点了停止、电脑侧还没收敛（引擎要先收敛交互、清理 pending）。 */
  stopping: '正在停止…',
  sending: '发送中…',
  /** 失败行：点它重发（不新建行）。 */
  sendFailedRow: '发送失败 · 点击重试',
  /** 未连接时的那句话必须同时说「没发出去」与「草稿还在」。 */
  offlineCannotSend: '未连接：这句没有发出去，草稿已保留',
  sendBusy: '上一条还在回复，等它结束再发',
  sendSessionGone: '这个会话在电脑上已经不存在了',
  sendFailedNotice: '发送失败',
  stopFailed: '停止失败',
  /** 断链时点停止：与「这句没发出去」分开说，否则用户会以为自己的话没了。 */
  stopOffline: '未连接：停止指令没有发出去',

  // ── 待应答交互 / 审批（M6）──
  interactionChoice: 'AI 提问',
  interactionAuth: '授权确认',
  interactionTerminal: '终端内确认',
  interactionHighRisk: '高风险',
  /** `sessionId === ''`：终端内确认不带会话信息，卡片得说清它不归属任何会话。 */
  interactionGlobal: '会话未知',
  interactionNoBody: '（无内容）',
  interactionNoQuestion: '（无问题文本）',
  interactionSandboxBypass: '不使用沙盒',
  /** 风险等级（`safe` / `install` / `dangerous`，电脑侧 `classify.rs` 的分类）。 */
  riskSafe: '安全',
  riskInstall: '需安装',
  riskDangerous: '危险',
  /** `presentation:'terminal'` 只能原样放行 —— 想改命令只能回电脑上。 */
  interactionEditOnDesktop: '需在电脑上编辑请用电脑',
  choiceReplyPlaceholder: '输入你的回答…',
  choiceExtraPlaceholder: '补充说明（可选）',
  multiHint: '可多选',
  submitChoice: '提交',
  submitting: '正在提交…',
  allow: '允许',
  /** 高风险二次确认后的那颗按钮。 */
  confirmRun: '确认放行',
  /** 终端内确认的主按钮：语义是「原样执行这条命令」。 */
  runAsIs: '原样执行',
  deny: '拒绝',
  cancel: '取消',
  shelve: '暂存',
  expandBody: '查看原文',
  collapseBody: '隐藏原文',
  highRiskTitle: '高风险操作，请再次确认',
  /** 高风险卡片默认折起原文时的那句话（不能让用户以为「没内容」就点允许）。 */
  highRiskFoldedHint: '原文已折叠，请展开核对后再决定',
  /** 勾选框（nsh 没有 Checkbox 控件，用一行可点的文字表达）。 */
  ackHighRisk: '我已核对上述内容，确认放行',
  interactionHostHandled: '电脑已处理',
  interactionExpired: '已过期（电脑侧不再等待）',
  answerFailed: '应答失败',
  /** 断链时应答：说清「没发出去」与「卡片还在」（与发送的文案分开，否则像是在说对话）。 */
  answerOffline: '未连接：应答没有发出去，卡片已保留',
  /** 五个拒绝原因的人话（`reason` 是协议字段，不直接给人看）——口径照手机端。 */
  answerNotFound: '该请求已在电脑上处理（或已失效）',
  answerAlreadySettled: '该请求已在电脑上处理',
  answerConfirmRequired: '这是高风险操作，需要二次确认后才能批准',
  answerInvalidValue: '选择内容不能为空',
  answerUnsupported: '电脑端不支持该操作',
  answerUnknown: '该请求已失效',

  // ── 登录页（M2 / M7）──
  appName: 'Virlen',
  connectTagline: '连接到电脑上的 Virlen',
  pairingPlaceholder: '粘贴配对串（vrp1:… 或配对链接）',
  /** 配对串的两种「不能连」：没填 / 不像配对串，动作不同（一个是补上，一个是从电脑复制）。 */
  pairingMissing: '请先粘贴配对串',
  pairingInvalid: '这不是 Virlen 的配对串',
  connect: '连接',
  savedDevices: '已配对的电脑',
  diagnostics: '诊断',
  diagnosticsTitle: '链路诊断',
  probeLines: (n: number) => `已收到 ${n} 行`,
  probeEmpty: '（还没有输出）',

  // ── 页面标题与空态（M7）──
  sessionsTitle: '会话',
  /** 桌面双栏：右栏没选会话（手机上没有这个屏，列表与对话是两个页面）。 */
  noSessionSelected: '没有选中的会话',
  noSessionSelectedHint: '从左侧选一个会话开始',

  // ── 本机模式（S0 第 1 步）──
  hostTitle: '本机模式',
  /** 桌面端是「一进来就是对话」：没有选中会话时工具栏显示这个标题。 */
  hostWelcomeTitle: '新对话',
  hostWelcomeHint: '在下面输入，直接开始一个新会话',
  /** 侧栏底部的出口：本机模式是首页之后，客端（手机控制）只能从这里进。 */
  hostConnectDesktop: '连接电脑',
  /** 输入区下面那行提示（Enter / Shift+Enter 的分工）。 */
  composerHint: 'Enter 发送 · Shift+Enter 换行',
  /**
   * 本机模式输入区的那行提示：多带两条最常用的键位。
   *
   * 键名不手写，由 `keymap.label()` 按平台拼（Apple 上是 `⌘P`，其余 `Ctrl+P`）；
   * 键位表本身在 `DESIGN.md` §8（唯一源）。
   */
  hostComposerHint: (search: string, fresh: string) =>
    `Enter 发送 · Shift+Enter 换行 · ${search} 检索 · ${fresh} 新会话`,
  hostDemoShort: '演示模式',
  /** 没有可用模型配置时必须说清「不会出网」，否则用户会以为那是模型回复。 */
  hostDemoNotice: '演示模式：这台机器上没有可用的模型配置，回复由脚本产生，不会出网。',
  hostEmptyHint: '发一条消息，引擎会在本机建库并落盘',
  hostNewSession: '新会话',
  hostSendPlaceholder: '说点什么…',
  hostNoMessages: '还没有消息',
  hostEngineError: '本机引擎出错',
  /** 引擎还在开库 / 迁移：这时候说「没有会话」是不成立的结论。 */
  hostOpening: '正在打开本机引擎…',
  hostApproval: '需要确认',
  /** 系统通知：只在窗口不在前台时弹（判据见 `domain/host-notify.ts`）。 */
  hostNotifyDone: 'AI 回复完成',
  hostNotifyFailed: 'AI 回复出错',
  /** 审批通知的正文：说清「卡在哪」，点开能直接答。`kind` 是引擎给的卡片类型。 */
  hostNotifyApproval: (kind: string) => `等待你确认：${kind}`,
  hostWorking: '引擎正在跑…',
  hostModelLine: (provider: string, model: string) => `${provider} · ${model}`,
  hostNoSessions: '本机还没有会话',
  /** 从桌面端数据根把配置搬过来（只在库为空时能成）。 */
  hostImport: '导入桌面端配置',
  hostImportDone: (count: number, provider: string, model: string) =>
    `已导入 ${count} 项配置 · ${provider} · ${model}`,
  /** 导入成功但仍然没有 Provider：桌面端自己也没配，得先去桌面端配一个。 */
  hostImportStillDemo: '导入完成，但没有可用的 Provider（桌面端也没配？）',
  hostImportFailed: '导入配置失败',
  /** 提示条的「知道了」（错误条不自动消失也不带关闭，提示条是同一套控件）。 */
  dismiss: '知道了',

  // ── 模型面板 ──
  hostModels: '模型',
  hostModelsEmpty: '没有可选的模型',
  hostModelsEmptyHint: '先配置一家 Provider（或从桌面端导入），再回来选模型',
  hostProviderDisabled: '已停用',
  hostProviderNoKey: '没有密钥',
  /** 模型面板 / Provider 面板里的「当前使用」标记（与「已选中」同一件事，措辞取面板的语境）。 */
  hostProviderCurrent: '当前使用',
  hostModelSwitched: (provider: string, model: string) => `已切换到 ${provider} · ${model}`,
  hostModelsFailed: '读取模型清单失败',
  hostUseModelFailed: '切换模型失败',
  /** 面板的说明：桌面端模型是会话级的，换完不影响别的会话与新会话。 */
  hostModelScope: (scope: string) =>
    scope ? `当前会话：${scope}（新会话仍用默认）` : '还没有会话：选中的模型会成为新会话的默认',
  hostSessionSwitched: (provider: string, model: string) => `这个会话已切换到 ${provider} · ${model}`,
  hostSessionModelFailed: '切换会话模型失败',
  // ── 推理强度（会话级，跟随 Provider 默认）──
  hostEffort: '推理强度',
  hostEffortDefault: '默认',
  hostEffortSwitched: (level: string) => (level ? `推理强度：${level}` : '推理强度：跟随模型服务默认'),
  /** 「默认」不是一个具体档位：把实际会下发的那个值说出来，否则用户以为没生效。 */
  hostEffortEffective: (level: string) => `跟随模型服务默认（实际下发：${level}）`,
  hostEffortNone: '这家模型服务没有可选的推理强度',

  // ── 侧栏（搜索 / 分组 / 重命名 / 删除）──
  hostSearchPlaceholder: '搜索会话（标题或工作目录）',
  hostSearchEmpty: '没有匹配的会话',
  hostGroupToday: '今天',
  hostGroupYesterday: '昨天',
  hostGroupWeek: '最近 7 天',
  hostGroupEarlier: '更早',
  hostRename: '重命名',
  hostRenameSave: '保存',
  hostRenamePlaceholder: '会话标题',
  hostRenameFailed: '重命名失败',
  /** 删除是破坏性的：第一次点只变成这句话，第二次才真删。 */
  hostDeleteConfirm: '再点一次删除',
  hostDelete: '删除',
  hostDeleteFailed: '删除会话失败',
  hostNoSessionsSearch: '还没有会话',
  hostGroupPinned: '置顶',
  hostPin: '置顶',
  hostUnpin: '取消置顶',
  hostArchive: '归档',
  hostUnarchive: '取消归档',
  hostShowArchived: (n: number) => `显示已归档（${n}）`,
  hostHideArchived: '隐藏已归档',
  hostArchivedBadge: '已归档',
  hostSessionFlagsFailed: '修改会话标记失败',

  // ── 消息检索（会话内 / 跨会话）──
  // 注意：`hostSearchPlaceholder` / `hostSearchEmpty` 已被侧栏的「搜索会话」占用（§8.11），
  // 这里是搜**消息**，键名单独一组，不共用文案。
  /** 工具栏那颗入口。 */
  hostSearch: '搜索',
  hostSearchInputPlaceholder: '搜索消息…（回车检索）',
  hostSearchScopeAll: '全部会话',
  hostSearchScopeSession: '当前会话',
  // 角色分段。「全部」交给引擎时是「不指定角色」，core 的口径只含 user / assistant（工具行看第三段）。
  hostSearchRoleAll: '全部',
  hostSearchRoleUser: '我',
  hostSearchRoleAssistant: 'AI',
  hostSearchRoleTool: '工具',
  hostSearching: '正在检索…',
  hostSearchNoHits: '没有匹配的消息',
  /** 没输入关键词时的空态：与「没命中」是两件事。 */
  hostSearchIdle: '输入关键词后按回车',
  /** 底部那颗按钮：引擎只报「还有 / 没了」，不给总数，所以不编数字。 */
  hostSearchMore: '加载更多',
  hostSearchMoreHint: '还有更多命中未显示',
  hostSearchFailed: '检索消息失败',

  // ── 图片附件（输入区）──
  // 只发图不打字时补的那句：**必须与 Rust `send` 里的同一句逐字一致** ——
  // 气泡（乐观消息）与库里落下的正文不一致的话，刷新一次就变一句话。
  hostImageOnly: (n: number) => (n > 1 ? `分析这 ${n} 张图片` : '分析这张图片'),
  hostImageAdd: '添加图片',
  hostImageRemove: '移除这张图',
  hostImageFailed: '添加图片失败',
  hostImageUnavailable: '图片不可用',
  /** 结果行的元信息：「会话标题 · 时间」，角色用单独一枚短标。 */
  hostSearchMeta: (title: string, time: string) => `${title || '未命名会话'} · ${time}`,

  // ── 上下文压缩（手动触发）──
  /** 工具栏那颗入口（与桌面 token 环、CLI `/compress` 是同一件事，判据也同一套）。 */
  hostCompress: '压缩',
  hostCompressTitle: '上下文压缩',
  /**
   * 压缩前必须说清三件事：**做了什么**（追加一条摘要）、**旧消息去哪了**（还在库里、
   * 检索得到，但之后发给模型的只有摘要）、**不可逆**。
   */
  hostCompressIntro:
    '把整段历史浓缩成一条摘要追加到末尾。旧消息仍留在库里（检索还能查到），但之后发给模型的只有摘要 —— 这一步不可撤销。',
  // 两种方式的名字与 core `CompressMode::label()` 逐字一致
  hostCompressModeAi: 'AI 摘要',
  hostCompressModeRaw: '正文压缩',
  hostCompressModeAiHint: '一次模型调用：最省 token，较慢且会计费',
  hostCompressModeRawHint: '本地渲染：毫秒级零消耗，正文不删、只省略超长工具输出',
  hostCompressDefault: '默认',
  hostCompressStart: '开始压缩',
  hostCompressRunning: '压缩中…',
  hostCompressStop: '停止',
  /** 只对 `ai` 有感：那次模型调用可能要等一会儿，但花掉的钱不会因取消退回。 */
  hostCompressCancelHint: 'AI 摘要可能要等一会儿，随时可以停止（已经花掉的 token 不退回）',
  hostCompressBack: '返回对话',
  hostCompressNeedSession: '先打开一个会话',
  /** 当前占用：百分比与两个数都是 Rust 算好的（口径只有一份）。 */
  hostCompressUsage: (percent: number, used: string, window: string) =>
    `当前占用 ${percent}%（${used} / ${window}）`,
  hostCompressNoUsage: '这个会话还没有用量数据：先发一条消息，才知道占了多少',
  hostCompressUnreadable: '读不到当前占用（不影响压缩，闸在引擎侧）',
  /**
   * 结果行：方式 + 占用 before→after + 用时 + 省略量 + 摘要调用消耗。
   *
   * 「摘要调用」与「压缩后占用」是**两个口径**（前者是这次花掉的，后者是之后每轮的大小），
   * 分开写才不会被读成「花了 90k 只省下 8k」。
   */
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
      value.beforePercent === null ? value.before : `${value.before}（${value.beforePercent}%）`
    const omitted = value.omittedChars > 0 ? `，省略 ${value.omittedChars} 字符` : ''
    const usage = value.usage
      ? `，摘要调用 ${value.usage} tok${value.estimated ? '（估算）' : ''}`
      : ''
    return `已压缩（${value.mode}）：${before} → ${value.after}（${value.afterPercent}%），用时 ${elapsed}${omitted}${usage}`
  },
  hostCompressFailed: '压缩失败',

  // ── 摘要卡（`role:'summary'`，压缩产物）──
  hostSummaryTag: '上下文已压缩',
  hostSummaryTokens: (n: string) => `压缩后约 ${n}`,

  // ── 工作目录（会话级，只在会话开始前可改）──
  /** 工具栏那颗入口（与侧栏行尾那个路径是同一件事，只是这里能改）。 */
  hostWorkspace: '目录',
  hostWorkspaceTitle: '工作目录',
  hostWorkspaceBack: '返回对话',
  /**
   * 三件事要说清：**它是什么**（工具的沙盒根）、**它还是什么**（提示词里的路径 / 项目规则从哪来）、
   * **什么时候能改**（会话开始前）。
   */
  hostWorkspaceIntro:
    '工具只能读写这个目录之内（沙盒根），系统提示词里的路径与项目规则（AGENTS.md）也来自它 —— 所以只在会话开始前能改。',
  hostWorkspaceCurrent: (path: string) => `当前：${path}`,
  hostWorkspaceUnset: (fallback: string) =>
    fallback ? `未设置（跟随默认：${fallback}）` : '未设置（跟随默认目录）',
  /** 默认目录那枚牌子（列表第一项）。 */
  hostWorkspaceDefaultTag: '默认',
  /** 目录在别处被删了：说一句实话（工具会报错，不是面板坏了）。 */
  hostWorkspaceMissing: '这个目录已经不在了（可能在别处被删 / 改名）：工具会失败，换一个或新建对话。',
  /** 已有消息的会话：解释 + 出口（判据在 Rust，这里只跟着摆）。 */
  hostWorkspaceLocked: (count: number) =>
    `这个会话已经开始了（${count} 条消息）：工作目录在会话开始时定下，之后不能再改。`,
  hostWorkspaceNewSession: '新建对话',
  hostWorkspaceRecent: '最近用过',
  hostWorkspacePlaceholder: '绝对路径，例如 E:\\code\\proj',
  /** 展开口径与设置里同一个（`~` / `%USERPROFILE%` 由 Rust 展开，界面不猜）。 */
  hostWorkspaceHint: '支持 ~ 与 %USERPROFILE%，必须是一个存在的文件夹',
  hostWorkspaceSave: '使用这个目录',
  hostWorkspaceSaving: '正在设置…',
  hostWorkspaceSaved: (path: string) => `工作目录已设为 ${path}`,
  hostWorkspaceFailed: '设置工作目录失败',
  hostWorkspaceNeedSession: '先打开一个会话',

  /** 侧栏是拖宽的（不是两档）：这两句是收起 / 展开那颗按钮的屏幕阅读器标签。 */
  hostSidebarShow: '显示侧栏',
  hostSidebarHide: '收起侧栏',
  /** 拖动那条竖线的手柄：只说「拖它能干什么」。 */
  hostSidebarResize: '调整侧栏宽度',

  // ── Provider 面板（改 key / 加 Provider）──
  /** 顶栏那颗入口：桌面端是「设置」里的模型服务。 */
  hostSettings: '设置',
  hostProviders: '模型服务',
  hostProvidersHint: '密钥只写本机库，界面上只显示尾号；改密钥时留空 = 不修改。',
  hostProviderAdd: '添加 Provider',
  hostProviderEdit: '编辑',
  hostProviderCancel: '取消',
  hostProviderSave: '保存',
  hostProviderSaving: '正在保存…',
  hostProviderDelete: '删除',
  /** 删除是破坏性的：第一次点只变成这句话，第二次才真删。 */
  hostProviderDeleteConfirm: '再点一次删除',
  hostProviderName: '名称',
  hostProviderNamePlaceholder: '留空用供应商名',
  hostProviderType: '协议',
  hostProviderBaseUrl: 'Base URL',
  hostProviderBaseUrlPlaceholder: 'https://api.example.com/v1',
  hostProviderKey: 'API Key',
  hostProviderKeyPlaceholder: '粘贴密钥',
  hostProviderKeyStored: (hint: string) => `已保存 ${hint}（留空不修改）`,
  hostProviderModels: '模型（每行一个）',
  hostProviderModelCount: (n: number) => `${n} 个模型`,
  hostProviderModelsPlaceholder: 'deepseek-chat',
  hostProviderEnabled: '已启用',
  hostProviderDisabledToggle: '已停用',
  hostProviderFetchModels: '获取模型列表',
  hostProviderFetching: '正在获取…',
  /** 拉列表会真出网；验证会真发一次极小请求（计费）。要提前说。 */
  hostProviderVerify: '验证连接',
  hostProviderVerifying: '正在验证…',
  hostProviderTemplate: '供应商模板',
  /** 没有 Provider 时的空态：说清「怎么开始」而不是只说「没有」。 */
  hostProvidersEmpty: '还没有配置 Provider',
  hostProvidersEmptyHint: '选一个供应商模板，填密钥，就能离开演示模式',
  hostProviderSaved: (name: string) => `已保存 ${name}`,
  hostProviderDeleted: (name: string) => `已删除 ${name}`,
  hostProviderSaveFailed: '保存 Provider 失败',
  hostProviderDeleteFailed: '删除 Provider 失败',
  hostProvidersFailed: '读取 Provider 清单失败',
  hostProviderCatalogFailed: '读取供应商目录失败',
  hostFetchModelsFailed: '获取模型列表失败',
  hostFetchModelsDone: (n: number) => `已获取 ${n} 个模型`,
  hostVerifyFailed: '验证连接失败',
  hostVerifyDone: (text: string) => (text.trim() ? `连接可用 · 回复：${text.trim()}` : '连接可用'),
  hostVerifyNeedsModel: '先填一个模型再验证',
  /** 演示条的入口：打开 Provider 面板（里面同时有「从桌面端导入」）。 */
  hostConfigureProvider: '配置 Provider',

  // ── 窗口标题栏 ──
  windowMinimize: '最小化',
  windowMaximize: '最大化',
  windowClose: '关闭',

  // ── 托盘（P2-10）──
  /** 托盘菜单第一项（左键点图标同效）：把被隐藏的窗口叫回来。 */
  trayShow: '显示主窗口',
  /** 托盘菜单的退出项：唯一一个「真的结束进程」的入口。 */
  trayQuit: '退出 Virlen',

  // ── 一期只按文本显示的结构化字段（引用条 / 文件条是二期）──
  quoteCount: (n: number) => `引用了 ${n} 条消息`,
  fileCount: (n: number) => `附了 ${n} 个文件`,
  /** 消息卡片左上角的角色标签（最小化区分；设计系统在 M7）。 */
  roleUser: '我',
  roleAssistant: 'AI',
  roleSystem: '系统',
} as const
