/**
 * MemoryMessage — memory_search / memory_recall / memory_write 展开卡片（结构化 uiData 渲染）。
 *
 * 守五条：
 *   ① 有结构化 `uiData` 时展开渲染的是清单 / 正文 / 写入结论，**不再贴模型侧英文原文**；
 *   ② recall 的详情状态（无详情 / 详情读不到 / 停用）都要说清楚；正文取 `uiData.body`；
 *   ③ write 的查重结论（deduped / replaces / 永久记忆冲突）与作用域（项目 / 全局）都要显示；
 *   ④ 早退（存储不可用 / 参数错误）按结构化字段本地化；
 *   ⑤ 旧消息（无 uiData 或缺字段）回落 content；收起时不渲染。
 */
import { describe, expect, it } from 'vitest'
import { renderToStaticMarkup } from 'react-dom/server'
import MemoryMessage from '@/ui/pages/chat/components/tool-call/MemoryMessage'
import { t, tpl } from '@/ui/i18n'
import { kindLabel, levelLabel } from '@/ui/pages/Settings/memory/labels'
import type { Message, ToolUseContent } from '@/types'

const inst = new MemoryMessage()

function useOf(name: string, input: Record<string, any> = {}): ToolUseContent {
  return { type: 'tool_use', id: 'tc1', name, input } as ToolUseContent
}

function resultMessage(
  uiData?: Record<string, any>,
  over: Record<string, any> = {},
): Message {
  return {
    id: 'r1',
    role: 'tool',
    content: 'RAW_MODEL_TEXT',
    uiData,
    timestamp: 0,
    ...over,
  } as Message
}

const expand = (
  useContent: ToolUseContent,
  message?: Message,
  visible = true,
) =>
  renderToStaticMarkup(
    <>
      {inst.getExpandView({
        useContent,
        message,
        expand: visible,
      }) as React.ReactNode}
    </>,
  )

const short = (useContent: ToolUseContent, message?: Message) =>
  renderToStaticMarkup(
    <>{inst.getShortText({ useContent, message }) as React.ReactNode}</>,
  )

describe('memory_search —— 展开视图渲染命中清单', () => {
  const UI = {
    mode: 'search',
    query: '构建命令',
    count: 2,
    hiddenByScope: 1,
    items: [
      {
        id: 'm_a1',
        level: 'permanent',
        kind: 'decision',
        summary: '项目用 pnpm 构建',
        sourceDay: '2026-10-05',
        hits: 3,
        hasDetail: true,
      },
      {
        id: 'm_b2',
        level: 'normal',
        kind: 'fact',
        summary: '测试用 vitest',
        sourceDay: '',
        hits: 0,
        hasDetail: false,
      },
    ],
  }

  it('有 uiData.items → 渲染条目（分类 / 级别 / 命中 / 来源日 / 摘要）与作用域提示', () => {
    const html = expand(
      useOf('memory_search', { query: '构建命令' }),
      resultMessage(UI, { content: 'Found 2 memories for "构建命令":' }),
    )
    expect(html).toContain('tool-mem-view')
    expect(html).toContain('构建命令')
    expect(html).toContain(kindLabel('decision'))
    expect(html).toContain(levelLabel('permanent'))
    expect(html).toContain('项目用 pnpm 构建')
    expect(html).toContain('测试用 vitest')
    expect(html).toContain(tpl('命中 $__count__ 次', { count: 3 }))
    expect(html).toContain(tpl('来源 $__day__', { day: '2026-10-05' }))
    expect(html).toContain(t('有详情'))
    expect(html).toContain(tpl('ID：$__id__', { id: 'm_a1' }))
    // 被作用域藏起来的条数必须说
    expect(html).toContain(
      tpl('另有 $__count__ 条匹配属于其他项目，在当前工作区已隐藏', { count: 1 }),
    )
    expect(html).not.toContain('Found 2 memories')
  })

  it('无命中 → 显示无匹配记忆（仍保留作用域提示）', () => {
    const html = expand(
      useOf('memory_search', { query: '不存在' }),
      resultMessage({
        mode: 'search',
        query: '不存在',
        count: 0,
        hiddenByScope: 2,
        items: [],
      }),
    )
    expect(html).toContain(t('无匹配记忆'))
    expect(html).toContain(
      tpl('另有 $__count__ 条匹配属于其他项目，在当前工作区已隐藏', { count: 2 }),
    )
  })

  it('旧消息（无 uiData）→ 回落 content 原文', () => {
    const html = expand(
      useOf('memory_search', { query: 'x' }),
      resultMessage(undefined, { content: 'LEGACY_MEMORY_TEXT' }),
    )
    expect(html).toContain('LEGACY_MEMORY_TEXT')
  })
})

describe('memory_recall —— 展开视图渲染正文与详情状态', () => {
  const BASE: Record<string, any> = {
    mode: 'recall',
    memoryId: 'm_a1',
    found: true,
    level: 'normal',
    kind: 'fact',
    summary: '摘要内容',
    body: '详情正文第一行\n第二行',
    bodyChars: 12,
    hasDetail: true,
    detailRead: true,
    detailErrorKind: null,
    detailError: null,
    disabled: false,
    chars: 100,
  }

  it('详情读到 → 展示详情正文与分类 / 级别 / 字符数', () => {
    const html = expand(
      useOf('memory_recall', { memory_id: 'm_a1' }),
      resultMessage(BASE, { content: 'Detail of memory m_a1 (kind: fact, level: normal):' }),
    )
    expect(html).toContain('详情正文第一行')
    expect(html).toContain('第二行')
    expect(html).toContain(kindLabel('fact'))
    expect(html).toContain(levelLabel('normal'))
    expect(html).toContain(tpl('$__count__ 字符', { count: 12 }))
    expect(html).not.toContain('Detail of memory')
    expect(html).not.toContain(t('该记忆没有详情，摘要即全文'))
  })

  it('没有详情 → 说明「摘要即全文」，正文是摘要', () => {
    const html = expand(
      useOf('memory_recall', { memory_id: 'm_a1' }),
      resultMessage({
        ...BASE,
        body: '摘要内容',
        hasDetail: false,
        detailRead: false,
      }),
    )
    expect(html).toContain(t('该记忆没有详情，摘要即全文'))
    expect(html).toContain('摘要内容')
  })

  it('详情读不到（知识库不可用）→ 给出本地化原因，正文退回摘要', () => {
    const html = expand(
      useOf('memory_recall', { memory_id: 'm_a1' }),
      resultMessage({
        ...BASE,
        body: '摘要内容',
        detailRead: false,
        detailErrorKind: 'kb_unavailable',
      }),
    )
    expect(html).toContain(t('详情读取失败，以下为摘要'))
    expect(html).toContain(t('知识库不可用，无法读取详情'))
    expect(html).toContain('摘要内容')
  })

  it('已停用 → 出停用提示', () => {
    const html = expand(
      useOf('memory_recall', { memory_id: 'm_a1' }),
      resultMessage({ ...BASE, disabled: true }),
    )
    expect(html).toContain(t('该记忆已停用，不会注入新会话'))
  })

  it('未找到 → 本地化提示（不贴英文）', () => {
    const html = expand(
      useOf('memory_recall', { memory_id: 'm_zzz' }),
      resultMessage(
        { mode: 'recall', memoryId: 'm_zzz', found: false },
        { content: 'No memory found with id "m_zzz".' },
      ),
    )
    expect(html).toContain(t('没有找到这条记忆'))
    expect(html).not.toContain('No memory found')
  })

  it('旧数据（没有 body 字段）→ 回落 content 原文', () => {
    const html = expand(
      useOf('memory_recall', { memory_id: 'm_a1' }),
      resultMessage(
        {
          mode: 'recall',
          memoryId: 'm_a1',
          found: true,
          hasDetail: false,
          detailRead: false,
        },
        { content: 'LEGACY_RECALL_BODY' },
      ),
    )
    expect(html).toContain('LEGACY_RECALL_BODY')
  })
})

describe('memory_write —— 展开视图渲染写入结论', () => {
  const BASE: Record<string, any> = {
    mode: 'write',
    memoryId: 'm_new',
    level: 'normal',
    kind: 'fact',
    projectPath: 'C:/work/app',
    summary: '项目用 pnpm 构建',
    hasDetail: false,
    truncated: false,
    chars: 9,
    deduped: false,
    replaces: null,
    similarity: null,
    conflictMemoryId: null,
  }

  it('新建 → 显示摘要、范围（项目）、id，且不出现查重提示', () => {
    const html = expand(
      useOf('memory_write', { summary: '项目用 pnpm 构建', kind: 'fact' }),
      resultMessage(BASE, { content: 'Saved memory (id: m_new, level: normal, kind: fact)' }),
    )
    expect(html).toContain('项目用 pnpm 构建')
    expect(html).toContain(tpl('项目 $__path__', { path: 'C:/work/app' }))
    expect(html).toContain(tpl('ID：$__id__', { id: 'm_new' }))
    expect(html).not.toContain(t('已存在相同记忆，未新建条目'))
    expect(html).not.toContain('Saved memory')
  })

  it('跨项目通用 → 显示全局范围', () => {
    const html = expand(
      useOf('memory_write', { summary: '项目用 pnpm 构建', kind: 'fact' }),
      resultMessage({ ...BASE, projectPath: null }),
    )
    expect(html).toContain(t('全局（跨项目通用）'))
  })

  it('deduped → 说明未新建条目', () => {
    const html = expand(
      useOf('memory_write', { summary: '项目用 pnpm 构建', kind: 'fact' }),
      resultMessage({ ...BASE, deduped: true }),
    )
    expect(html).toContain(t('已存在相同记忆，未新建条目'))
  })

  it('取代旧版 → 显示被归档的 id 与相似度', () => {
    const html = expand(
      useOf('memory_write', { summary: '项目用 npm 构建', kind: 'fact' }),
      resultMessage({
        ...BASE,
        summary: '项目用 npm 构建',
        replaces: 'm_old',
        similarity: 0.8712,
      }),
    )
    expect(html).toContain(
      tpl('已归档旧记忆 $__id__（相似度 $__sim__）', { id: 'm_old', sim: '0.87' }),
    )
  })

  it('与永久记忆冲突 → 显示冲突对象（不掩盖）', () => {
    const html = expand(
      useOf('memory_write', { summary: '项目用 npm 构建', kind: 'fact' }),
      resultMessage({ ...BASE, conflictMemoryId: 'm_perm' }),
    )
    expect(html).toContain(
      tpl('与永久记忆 $__id__ 冲突，未覆盖', { id: 'm_perm' }),
    )
  })

  it('入参要了详情但没存下 + 摘要被截断 → 两条提示都出', () => {
    const html = expand(
      useOf('memory_write', {
        summary: '很长很长的摘要',
        kind: 'fact',
        detail: '详情正文…',
      }),
      resultMessage({
        ...BASE,
        summary: '很长很长的摘要',
        hasDetail: false,
        truncated: true,
      }),
    )
    expect(html).toContain(t('详情未能保存（仅保存了摘要）'))
    expect(html).toContain(t('摘要超长已截断'))
  })

  it('详情存下了 → 出「已保存详情」且没有失败提示', () => {
    const html = expand(
      useOf('memory_write', { summary: '摘要', kind: 'fact', detail: '正文' }),
      resultMessage({ ...BASE, summary: '摘要', hasDetail: true }),
    )
    expect(html).toContain(t('已保存详情'))
    expect(html).not.toContain(t('详情未能保存（仅保存了摘要）'))
  })
})

describe('早退状态与旧数据', () => {
  it('存储不可用 → 本地化提示', () => {
    const html = expand(
      useOf('memory_search', { query: 'x' }),
      resultMessage(
        { mode: 'search', available: false },
        { content: 'Long-term memory is unavailable in this environment' },
      ),
    )
    expect(html).toContain(t('记忆功能不可用'))
    expect(html).not.toContain('Long-term memory is unavailable')
  })

  it('参数非法 → 显示参数名 / 值 / 允许值', () => {
    const html = expand(
      useOf('memory_search', { query: 'x', level: 'very' }),
      resultMessage(
        {
          mode: 'error',
          error: 'invalid_param',
          param: 'level',
          value: 'very',
          allowed: 'normal, permanent',
        },
        { content: 'Invalid "level": "very". Allowed values: normal, permanent.' },
      ),
    )
    expect(html).toContain(
      tpl('参数 $__param__ 的值「$__value__」无效（允许：$__allowed__）', {
        param: 'level',
        value: 'very',
        allowed: 'normal, permanent',
      }),
    )
    expect(html).not.toContain('Invalid "level"')
  })

  it('折叠（expand=false）→ 什么都不渲染', () => {
    const html = expand(
      useOf('memory_search', { query: 'x' }),
      resultMessage({ mode: 'search', query: 'x', count: 0, items: [] }),
      false,
    )
    expect(html).toBe('')
  })
})

describe('折叠态短文本', () => {
  it('search 命中数 / 无命中', () => {
    expect(
      short(
        useOf('memory_search', { query: '构建' }),
        resultMessage({ mode: 'search', query: '构建', count: 2, items: [] }),
      ),
    ).toContain(tpl('$__count__ 条记忆', { count: 2 }))
    expect(
      short(
        useOf('memory_search', { query: '构建' }),
        resultMessage({ mode: 'search', query: '构建', count: 0, items: [] }),
      ),
    ).toContain(t('无匹配记忆'))
  })

  it('recall 未找到 / 已停用', () => {
    expect(
      short(
        useOf('memory_recall', { memory_id: 'm_zzz' }),
        resultMessage({ mode: 'recall', memoryId: 'm_zzz', found: false }),
      ),
    ).toContain(t('没有找到这条记忆'))
    expect(
      short(
        useOf('memory_recall', { memory_id: 'm_a1' }),
        resultMessage({
          mode: 'recall',
          memoryId: 'm_a1',
          found: true,
          hasDetail: true,
          disabled: true,
        }),
      ),
    ).toContain(t('已停用'))
  })

  it('write deduped → 追加「已存在」', () => {
    const html = short(
      useOf('memory_write', { summary: '项目用 pnpm 构建', kind: 'fact' }),
      resultMessage({ mode: 'write', memoryId: 'm1', summary: '项目用 pnpm 构建', deduped: true }),
    )
    expect(html).toContain(t('已存在'))
  })

  it('参数错误 → 短文本直接说缺哪个参数（不是「检索「」」）', () => {
    const html = short(
      useOf('memory_search', { query: '' }),
      resultMessage({ mode: 'error', error: 'missing_param', param: 'query' }),
    )
    expect(html).toContain(tpl('缺少必填参数：$__param__', { param: 'query' }))
    expect(html).not.toContain('检索「」')
  })
})
