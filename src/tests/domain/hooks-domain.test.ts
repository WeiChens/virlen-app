/**
 * Hook 插件的**编辑态**纯逻辑测试。
 *
 * 校验的真源在 Rust（`HookManifest::validate`），这里固定的是「两侧必须同语义」的那几条
 * （id 即文件名 / 挂载点多选且必须在白名单内 / 超时上下界）。另外钉住示例模板的两条事实：
 * 屏蔽词模板必须带 `onError: block`（否则用户按模板新建的就是个会静默失效的安全插件）。
 */
import {
  HOOK_ID_PATTERN,
  HOOK_REQUEST_BEFORE,
  HOOK_TEMPLATES,
  emptyManifest,
  validateHookManifest,
  type HookLimits,
  type HookPointInfo,
} from '@/domain/hooks'

const LIMITS: HookLimits = {
  minTimeoutMs: 10,
  maxTimeoutMs: 2000,
  defaultTimeoutMs: 200,
}

/** 与 `cmd_hooks_list` 下发的形状一致（点 + 它的入口函数） */
const KNOWN: HookPointInfo[] = [{ hook: HOOK_REQUEST_BEFORE, entry: 'onRequest' }]

function manifestOf(overrides: Partial<ReturnType<typeof emptyManifest>> = {}) {
  return { ...emptyManifest(LIMITS), id: 'add-org', ...overrides }
}

describe('Hook 插件清单校验（与 Rust 同语义）', () => {
  it('合法清单通过，且默认是「关闭」', () => {
    const manifest = manifestOf()
    expect(validateHookManifest(manifest, LIMITS, KNOWN)).toBeNull()
    expect(manifest.enabled).toBe(false)
    expect(manifest.timeoutMs).toBe(LIMITS.defaultTimeoutMs)
    expect(manifest.onError).toBe('continue')
    // 新插件默认挂在 request.before 上（挂载点为空等于永远不跑）
    expect(manifest.hooks).toEqual([HOOK_REQUEST_BEFORE])
  })

  it('id 只允许字母数字 - _ ，长度 1–64', () => {
    for (const id of ['add-org', 'add_org', 'A1', 'a'.repeat(64)]) {
      expect(HOOK_ID_PATTERN.test(id)).toBe(true)
    }
    for (const id of ['', 'a b', '插件', 'a/b', '../evil', 'a\\b', 'a'.repeat(65)]) {
      expect(HOOK_ID_PATTERN.test(id)).toBe(false)
      expect(validateHookManifest(manifestOf({ id }), LIMITS, KNOWN)).not.toBeNull()
    }
  })

  it('未知挂载点被拒（v1 只有 request.before）', () => {
    expect(
      validateHookManifest(manifestOf({ hooks: ['tool.before'] }), LIMITS, KNOWN),
    ).not.toBeNull()
    expect(
      validateHookManifest(manifestOf({ hooks: [HOOK_REQUEST_BEFORE] }), LIMITS, KNOWN),
    ).toBeNull()
  })

  it('挂载点至少一个，且可多选（同一脚本挂多个点）', () => {
    expect(validateHookManifest(manifestOf({ hooks: [] }), LIMITS, KNOWN)).not.toBeNull()
    // 多选里混进一个未登记的点：整条不合法（不做「能跑几个跑几个」）
    expect(
      validateHookManifest(manifestOf({ hooks: [HOOK_REQUEST_BEFORE, 'tool.before'] }), LIMITS, KNOWN),
    ).not.toBeNull()
    // v1 只有一个可选点，重复登记保持幂等
    expect(
      validateHookManifest(manifestOf({ hooks: [HOOK_REQUEST_BEFORE, HOOK_REQUEST_BEFORE] }), LIMITS, KNOWN),
    ).toBeNull()
  })

  it('超时上下界', () => {
    expect(validateHookManifest(manifestOf({ timeoutMs: 9 }), LIMITS, KNOWN)).not.toBeNull()
    expect(validateHookManifest(manifestOf({ timeoutMs: 2001 }), LIMITS, KNOWN)).not.toBeNull()
    expect(validateHookManifest(manifestOf({ timeoutMs: 10 }), LIMITS, KNOWN)).toBeNull()
    expect(validateHookManifest(manifestOf({ timeoutMs: 2000 }), LIMITS, KNOWN)).toBeNull()
    // NaN / 空输入（用户清空输入框）也必须被挡
    expect(validateHookManifest(manifestOf({ timeoutMs: NaN }), LIMITS, KNOWN)).not.toBeNull()
  })
})

describe('示例模板', () => {
  it('每个模板都定义了 onRequest 且返回/拦截语义完整', () => {
    expect(HOOK_TEMPLATES.length).toBeGreaterThanOrEqual(2)
    for (const template of HOOK_TEMPLATES) {
      expect(template.script).toContain('function onRequest')
      expect(['continue', 'block']).toContain(template.onError)
      // 标题 / 描述必须是 i18n 键（中文即 key），不能是空串
      expect(template.title.length).toBeGreaterThan(0)
      expect(template.description.length).toBeGreaterThan(0)
    }
  })

  it('屏蔽关键字模板必须 onError=block（安全型插件不能静默失效）', () => {
    const blocking = HOOK_TEMPLATES.find((item) => item.title === '屏蔽关键字')
    expect(blocking).toBeDefined()
    expect(blocking?.onError).toBe('block')
    expect(blocking?.script).toContain('block: true')
  })

  it('加请求头模板走 headers，追加提示词模板走 systemPrompt', () => {
    const header = HOOK_TEMPLATES.find((item) => item.title === '加请求头')
    // 模板可以写成 `return { headers }` 或 `return { headers: {...} }`，
    // 断言只看「用了 headers 字段」这个事实（用 bare 名会误伤前者）
    expect(header?.script).toMatch(/\bheaders\b/)
    expect(header?.script).not.toContain('headers:')
    expect(header?.onError).toBe('continue')
    // 请求头模板顺带演示供应商事实（req.provider 是只读的）
    expect(header?.script).toContain('req.provider')
    // 密钥永不下发：脚本不能去读（注释里提到那个词是为了说明“没有”，故只看用法）
    expect(header?.script).not.toContain('provider.apiKey')
    expect(header?.script).not.toContain('.apiKey')
    const prompt = HOOK_TEMPLATES.find((item) => item.title === '追加系统提示词')
    expect(prompt?.script).toContain('systemPrompt:')
  })

  /**
   * 契约硬约束：模板里一律不能出现 `req.messages` / `messages:` ——
   * 快照已不提供对话正文，照模板写出来的脚本会直接报错。
   */
  it('没有任何模板使用 messages（快照已不提供）', () => {
    for (const item of HOOK_TEMPLATES) {
      expect(item.script).not.toContain('req.messages')
      expect(item.script).not.toContain('messages:')
    }
  })
})
