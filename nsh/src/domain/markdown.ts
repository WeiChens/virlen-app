// 把纯文本摆进 Markdown 代码块 —— 桌面端工具卡片与交互卡片共用这一份。
//
// 围栏长度必须**超过正文里最长的一串反引号**：工具输出里出现 ``` 是常事，
// 用固定三反引号会让围栏提前闭合，后半段正文变成普通段落（看起来像格式错乱）。
// 交互卡片同样要它：高风险命令里带反引号时，看错一行就是批准错东西。

export function fenced(text: string, language?: string): string {
  const runs = text.match(/`+/g) ?? []
  const longest = runs.reduce((max, run) => Math.max(max, run.length), 0)
  const fence = '`'.repeat(Math.max(3, longest + 1))
  // 语言名原样接在围栏后（代码块全屏要它：进去还得看得出这是什么语言）
  return `${fence}${language ?? ''}\n${text}\n${fence}`
}
