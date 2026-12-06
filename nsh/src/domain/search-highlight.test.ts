// 检索片段高亮的判据（P1-4）：只管「命中区间定位得准不准」，不涉界面。
//
// 最要紧的一条是**不变性**：所有段拼回去要逐字等于原文。切歪了不会有任何报错，
// 只让用户看到少一个字 / 多一个字的片段 —— 所以每条用例都顺手验一遍拼接。

import { expect, test } from 'nsh/test'
import { highlightSegments } from './search-highlight'

/** `a[[b]]c`：命中段用双方括号标出来，断言只看形状。 */
function shape(text: string, query: string): string {
  return highlightSegments(text, query)
    .map((segment) => (segment.hit ? `[[${segment.text}]]` : segment.text))
    .join('')
}

test('中间一次命中：切成三段，命中段保留原文的字符', () => {
  expect(shape('前面的关键词在后面', '关键词')).toBe('前面的[[关键词]]在后面')
  expect(shape('前面的关键词在后面', '关键词')).not.toBe('前面的关键词在后面')
})

test('多次命中：逐处切开，夹在中间的普通段不被吞掉', () => {
  expect(shape('时间 与 时间', '时间')).toBe('[[时间]] 与 [[时间]]')
})

test('大小写不敏感：命中段照原文大小写显示（不拿小写串去替换）', () => {
  expect(shape('DeepSeek 与 deepseek', 'deepseek')).toBe('[[DeepSeek]] 与 [[deepseek]]')
})

test('命中在首尾：不留空段（空普通段会让高亮块多出一截内距）', () => {
  expect(shape('关键词后面', '关键词')).toBe('[[关键词]]后面')
  expect(shape('前面关键词', '关键词')).toBe('前面[[关键词]]')
  expect(highlightSegments('关键词', '关键词').length).toBe(1)
  expect(shape('前面关键词后面', '关键词')).toBe('前面[[关键词]]后面')
})

test('命中不重叠：aaa 搜 aa → 命中前两个，剩下那个是普通段', () => {
  expect(shape('aaa', 'aa')).toBe('[[aa]]a')
})

test('关键词两侧的空白先 trim（输入框里常带着空格）', () => {
  expect(shape('甲乙丙', '  乙  ')).toBe('甲[[乙]]丙')
})

test('没命中 / 空关键词 / 空正文：整段普通或空表（空关键词不是「命中全部」）', () => {
  expect(shape('甲乙丙', '丁')).toBe('甲乙丙')
  expect(shape('甲乙丙', '   ')).toBe('甲乙丙')
  expect(highlightSegments('', '甲').length).toBe(0)
  expect(highlightSegments('', '').length).toBe(0)
})

test('按码点切：emoji 不会被 UTF-16 下标劈成半个（劈开就是乱码替换符）', () => {
  expect(shape('看这个 🚀 图标', '🚀')).toBe('看这个 [[🚀]] 图标')
  expect(
    highlightSegments('看这个 🚀 图标', '🚀')
      .map((segment) => segment.text)
      .join(''),
  ).toBe('看这个 🚀 图标')
})
