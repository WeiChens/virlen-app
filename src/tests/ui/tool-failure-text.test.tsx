/**
 * 工具失败文案（`tool-call/failure-text.tsx`）的守门测试。
 *
 * 三件事各一组：
 * 1. **码覆盖率**：Rust 侧 `native_tools/**` 里出现的每一个 `errorKind` 都必须在这里分到类
 *    （映射表只有一份，漏一个就等于「中文界面里那张卡片又只剩一句英文」）；
 * 2. **两层出口的取舍**：原因抬头按界面语言、原文细节只在「还有技术信息可看」时出现
 *    （`REASON_ONLY_KINDS` 之外的都带上，见方案 A）；
 * 3. **文案键都在 `en-US.json` 里**（铁律 7：新增 UI 文案必须同步字典）。
 */
import { describe, expect, it } from 'vitest'
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { renderToStaticMarkup } from 'react-dom/server'
import {
  failureDetail,
  failureReason,
  FailureBody,
} from '@/ui/pages/chat/components/tool-call/failure-text'

const ROOT = process.cwd()
const RUST_DIR = resolve(ROOT, 'src-tauri/virlen-core/src/agent/native_tools')

/** 递归收集 `.rs` 源码（`tests` 文件也在内：它们构造的码同样是真实契约） */
function rustSources(dir: string): string[] {
  const out: string[] = []
  for (const name of readdirSync(dir)) {
    const full = join(dir, name)
    if (statSync(full).isDirectory()) {
      out.push(...rustSources(full))
    } else if (name.endsWith('.rs')) {
      out.push(readFileSync(full, 'utf8'))
    }
  }
  return out
}

/**
 * 不经 `ToolFailure::new("…")` 字面量产出的码（写 `ui_data` / 变量 / `err.kind()`），
 * 扫描抓不到，只能在这里列出来 —— 加新码时两边都要动。
 */
const INDIRECT_CODES = [
  // execute：退出码 >= 2 的失败侧（`execute/common/runner/mod.rs`）
  'nonzero_exit',
  // 后台服务 spawn 就失败（`service/runner.rs::failed_outcome`）
  'spawn_failed',
  // 后台服务等待窗口内被杀 / 异常退出（`service/start.rs` 的 `code_kind`）
  'terminated',
  'exited_nonzero',
  // parse_document 的失败分类（`doc_parse` 的 `err.kind()`）
  'unsupported',
  'too_large',
  'no_text',
  'sheet_not_found',
  'internal',
  'denied',
  'cancelled',
  // todo_write 的三条校验（`plan/todo_write.rs` 的 json 字面量）
  'todos_not_array',
  'too_many_todos',
  'no_valid_task',
]

/** Rust 侧 `ToolFailure::new("…")` 直接写出的码 */
function directCodes(): string[] {
  const codes = new Set<string>()
  for (const src of rustSources(RUST_DIR)) {
    for (const m of src.matchAll(/ToolFailure::new\(\s*"([A-Za-z_0-9]+)"/g)) {
      codes.add(m[1])
    }
  }
  return [...codes].sort()
}

describe('errorKind → 界面语言：码覆盖率', () => {
  it('Rust 直接写出的每个码都分得到类', () => {
    const codes = directCodes()
    // 扫到的码不能是空集（路径写错时这条会立刻红，而不是「全过」的假绿）
    expect(codes.length).toBeGreaterThan(20)
    const missing = codes.filter((code) => failureReason({ errorKind: code }) === null)
    expect(missing).toEqual([])
  })

  it('不经字面量产出的码同样分得到类', () => {
    const missing = INDIRECT_CODES.filter(
      (code) => failureReason({ errorKind: code }) === null,
    )
    expect(missing).toEqual([])
  })

  it('没有 errorKind / 不认识的码 → null（调用方回退原文）', () => {
    expect(failureReason(undefined)).toBeNull()
    expect(failureReason({})).toBeNull()
    expect(failureReason({ errorKind: 'something_new' })).toBeNull()
  })
})

describe('原因抬头用 uiData 里的定位字段', () => {
  it('缺参带着参数名', () => {
    expect(failureReason({ errorKind: 'invalid_argument', parameter: 'query' })).toBe(
      '参数「query」缺失或不合法',
    )
    // 没有 parameter（多数工具不带）时退到泛称
    expect(failureReason({ errorKind: 'invalid_argument' })).toBe('参数缺失或不合法')
  })

  it('not_found：有路径说路径，有 id 说 id，服务卡片还能给「后台服务」称呼', () => {
    expect(failureReason({ errorKind: 'not_found', path: 'C:/a.txt' })).toBe(
      '文件不存在：C:/a.txt',
    )
    expect(failureReason({ errorKind: 'not_found', id: 'svc_1' })).toContain('svc_1')
    expect(
      failureReason({ errorKind: 'not_found', id: 'svc_1' }, { subject: '后台服务' }),
    ).toBe('未找到该后台服务（ID：svc_1）')
  })

  it('执行结果类带上退出码', () => {
    expect(failureReason({ errorKind: 'nonzero_exit', exitCode: 3 })).toBe(
      '命令以退出码 3 结束',
    )
    expect(failureReason({ errorKind: 'exited_nonzero', returnCode: 2 })).toBe(
      '服务启动后异常退出（退出码 2）',
    )
  })

  it('parse_document 的分类用文档自己的字段重建', () => {
    expect(failureReason({ errorKind: 'unsupported', fileType: 'xyz' })).toBe(
      '不支持的文档格式：.xyz',
    )
    expect(failureReason({ errorKind: 'sheet_not_found', requestedSheet: 'S1' })).toBe(
      '工作表「S1」不存在',
    )
  })
})

describe('FailureBody：原因 + 原文细节的取舍', () => {
  const html = (ui: any, content: any) =>
    renderToStaticMarkup(<FailureBody ui={ui} content={content} />)

  it('技术类失败：原因抬头 + 原文细节都在', () => {
    const out = html(
      { errorKind: 'read_failed', path: 'C:/a.txt' },
      'Error: failed to read file — No such file (os error 2)',
    )
    expect(out).toContain('读取失败')
    expect(out).toContain('No such file')
    // 外观（不是断言样式实现，只钉住两层各自有个钩子）
    expect(out).toContain('tool-failure-reason')
    expect(out).toContain('tool-failure-detail')
  })

  it('原因已经重说过原文的码（denied / cancelled / invalid_timezone）不再贴一遍', () => {
    expect(html({ errorKind: 'cancelled' }, '[User cancelled]')).not.toContain(
      'User cancelled',
    )
    expect(html({ errorKind: 'denied' }, '[User denied the command]')).not.toContain(
      'User denied',
    )
    const tz = html(
      { errorKind: 'invalid_timezone', timezone: 'Not/AZone' },
      'Invalid time zone: "Not/AZone"',
    )
    expect(tz).toContain('无效的时区')
    expect(tz).toContain('Not/AZone')
    expect(tz).not.toContain('Invalid time zone')
  })

  it('分不了类（旧消息 / 未知码）→ 原文照旧', () => {
    const out = html(undefined, 'SOMETHING WENT WRONG')
    expect(out).toContain('error tool-failure')
    expect(out).toContain('SOMETHING WENT WRONG')
    expect(out).not.toContain('tool-failure-reason')
  })

  it('什么都没有时给一句「执行失败」，不留空白', () => {
    expect(html(undefined, '')).toContain('执行失败')
  })

  it('failureDetail 只接受字符串', () => {
    expect(failureDetail('  x  ')).toBe('x')
    expect(failureDetail(undefined)).toBe('')
    expect(failureDetail(42)).toBe('')
  })
})

describe('文案键都在 en-US.json 里', () => {
  const DICT = JSON.parse(
    readFileSync(resolve(ROOT, 'src/ui/i18n/lang/en-US.json'), 'utf8'),
  ) as Record<string, string>

  const FILES = [
    'src/ui/pages/chat/components/tool-call/failure-text.tsx',
    'src/ui/pages/chat/components/tool-call/KnowledgeBaseMessage.tsx',
    'src/ui/pages/chat/components/tool-call/BackgroundServiceMessage.tsx',
    'src/ui/pages/chat/components/tool-call/ReadFileMessage.tsx',
    'src/ui/pages/chat/components/tool-call/ListFilesMessage.tsx',
    'src/ui/pages/chat/components/tool-call/TerminalBlock.tsx',
    'src/ui/pages/chat/components/tool-call/ParseDocumentMessage.tsx',
  ]

  for (const file of FILES) {
    it(`${file} 的文案都在字典里`, () => {
      const src = readFileSync(resolve(ROOT, file), 'utf8')
      const missing = new Set<string>()
      for (const m of src.matchAll(/\bt(?:pl)?\(\s*'([^']+)'/g)) {
        if (!(m[1] in DICT)) missing.add(m[1])
      }
      expect([...missing]).toEqual([])
    })
  }
})
