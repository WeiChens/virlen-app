# M4 — 消息流（订阅 / 两阶段加载 / 分页 / 行拼装 / 流式 delta）

> 全项目最重的一步，收益也最大：它决定「这是不是一个能读对话的客户端」。
> 本步**只做只读**，发送在 M5。

## 1. 目标与验收

**一句话**：打开会话 → 先看到摘要窗口（快）→ 细节后台补齐（不闪）→ 上滑回补历史 → 正在生成的回复逐字长出来。

验收：

1. 打开 2000 条消息的会话：首屏可交互 < 600ms（摘要窗口），工具输出与完整入参在之后补齐（期间显示「正在加载详细内容…」）。
2. 上滑到顶自动回补更早一页，滚动位置不跳。
3. 正在回复时：正文逐字追加（`delta` 模式），工具执行行随时间出现/消失（M5 的 `runningTools`），定稿后 `message.added` 一到就变成正式消息。
4. 电脑端压缩上下文 → 窗口整体重拉（不是逐条对账），界面不出现幽灵消息。
5. `nsh test` 覆盖 §7 的 8 条。

## 2. 前置

M3 的会话入口。`hello` 应答里出现 `MESSAGES_DETAIL_CAPABILITY`（否则退化成一趟 full）。

## 3. 范围

**做**
- `host.session.subscribe` → `host.session.messages`（两阶段）→ 游标分页。
- 事件：`message.added` / `message.updated` / `message.stream` / `session.messages.reset`。
- 行拼装：assistant 的 `toolCalls[]` + `role:'tool'` 结果按 `toolCallId` 合并成一张工具卡片。
- `List` 虚拟化 + 上滑回补 + 保持可见位置。
- 正文渲染：全部走 `TextView`（Markdown），流式与定稿同一渲染器（§6.6）。

**不做**
- 不做发送 / 取消 / 运行态（M5）。
- 不做交互卡片（M6）。
- 不做引用条（`quotes`）、文件引用（`files`）、附件占位图的点击行为 —— 字段读到但只按文本显示。
- 不做消息级操作（删除/重发/复制整段）—— 二期。
- 不做图片消息渲染（`MessageDTO.text` 里本来就是占位符）。
- **不做 diff 视图**（工具卡片一期只显示 `text` 原文，`edit_file` 的 diff 二期用 `DiffView`）。

## 4. 数据契约

```ts
'host.session.subscribe' { sessionId, fromRowid? } → { ok: true }     // ★ 必须先订阅
'host.session.messages'  MsgPageParams → MsgPageDTO
'host.session.message.get' { sessionId, messageId } → { message: MessageDTO }

MsgPageParams = {
  sessionId: string
  detail?: 'full' | 'summary'   // summary：省掉 tool 的 text 与 toolArgsFull，受影响条目 deferred=true
  fromRowid?: number            // 不传 = 尾部窗口；传了 = 该游标之前的一页
  limit?: number                // ⚠️ 电脑侧当前忽略它，窗口由 MESSAGE_PAGE_SIZE(=60) 决定
}
MsgPageDTO = { messages: MessageDTO[]; hasMore: boolean; cursor?: number | null }  // cursor 不透明
```

`MessageDTO` 本端用到的字段（**其余字段读到也先不渲染**）：

| 字段 | 用途 |
|---|---|
| `id` / `role` / `createdAt` / `text` | 行身份与正文 |
| `toolName` / `toolArgs` / `toolArgsFull` / `isError` | 工具卡片折叠态 / 展开态 / 结果标记 |
| `detail?: 'omitted'` | 工具输出被**链路档位**省掉 → 显示「输出已省略」，**不得**显示成「没有输出」 |
| `deferred?: boolean` | 两阶段加载的「细节待补」→ 显示「正在加载详细内容…」 |

事件：

```ts
'host.event.message.added'   { sessionId, message }     // 完整对象，天然幂等
'host.event.message.updated' { sessionId, message }
'host.event.message.stream'  { sessionId, messageId, seq, mode:'full'|'delta', text, offset?, final }
'host.event.session.messages.reset' { sessionId }        // 丢弃窗口、重拉
```

## 5. 落点（文件）

> 均在 `nsh/` 之下（`nsh/src/...`）。

```text
src/
├── state/chat.ts                  # ★ 消息窗口 + 流式表 + 事件分发（对齐 virlen-mobile/src/store/chat.ts）
├── domain/
│   ├── message-rows.ts            # 消息 → 渲染行（工具卡片合并、分组、折叠判据）
│   ├── stream-apply.ts            # ★ delta 对齐算法（纯函数，重点单测）
│   └── tool-args.ts               # 包装共享包的 summarizeToolArgs / formatToolArgs / elideMiddle
└── screens/chat/
    ├── index.tsx                  # List + 顶/底哨兵 + 运行态尾部（M5）
    ├── message-row.tsx
    ├── tool-card.tsx              # 折叠一行 / 展开看 toolArgsFull
    └── streaming-row.tsx
```

参照实现：`virlen-mobile/src/store/chat.ts`（58KB）与 `lib/message-rows.ts`（7.3KB）、`ui/components/MessageList.tsx`（40.6KB，其中大量是 DOM 相关，可丢）。

## 6. 实现要点

### 6.1 顺序不能错

```
subscribe(sessionId)
  → messages({ detail:'summary' })   // 先给摘要窗口
  → 渲染
  → messages({ detail:'full' })      // 同一窗口取全文，补齐 deferred
```

- 两阶段**只在本端能力被电脑端确认时**才走；否则一次 full（不会错，只是没省到）。
- 进第二个会话就 `subscribe` 第二个，**不要退订第一个**（电脑侧按订阅集合推；退订会让「后台那个会话出错」不可见）。一期最多同时订阅 2 个（列表当前 + 上一个），再多会白烧带宽。

### 6.2 delta 对齐（最容易写出静默错位的地方）

`mode==='full'` → 直接替换；`mode==='delta'` 按 `offset` 三分支：

```ts
const local = buf.length
if (offset + text.length <= local) return           // 完全重复：丢弃
if (offset <= local) buf += text.slice(local - offset) // 部分重叠：只补尾巴
else void refetch(messageId)                        // 真缺一段：拉全文重基准
```

没有 `offset` 就只能靠 `seq` 连续性猜，**猜错是静默的正文错位**（比丢帧难查得多）。历史实现踩过，别再退化。

### 6.3 三处「窗口整体替换」必须走同一条路

`session.messages.reset`（压缩 / 删消息）、换会话、重连后 `resync` —— 三者都**丢弃该会话窗口并重拉**，不要试图做增删 diff（压缩会把整段历史换成一条 summary，diff 只会得到一份错位的历史）。

### 6.4 工具卡片怎么接起来

`role:'tool'` 的消息**自己只有结果文本**，名字与入参挂在**发起它的 assistant 消息**的 `toolCalls[]` 上。所以：

1. 先扫一遍窗口建索引 `toolCallId → { name, input }`（assistant 消息侧）；
2. 渲染时把 `role:'tool'` 行**折进**对应 `toolCallId` 的卡片（而不是独立一行）；
3. 拿不到索引（跨页 / 旧电脑端）→ 只显示工具名，**不要用正文反推**。

纪律（照抄主仓库 §5.9）：

- 折叠态只显示 `toolArgs`（一行摘要，**绝不放正文**）；
- `toolArgsFull` **只允许用户点开才渲染**，且超过 7 行靠内部滚动；
- `detail:'omitted'` 与 `deferred` 是**两种不同的事实**，文案不能混（一个「已省略」，一个「正在加载」）。

### 6.5 列表与滚动

- `List` 的每行只读数据；展开状态放 `signal<string|null>(展开的 messageId)`。
- 上滑回补：用 `hasMore` + 顶端哨兵触发 `messages({ fromRowid: cursor })`，把更早一页**前置**，再用 `List` 的 scroll-to-index 恢复位置（先记 `firstVisibleMessageId`，追加后滚回它）。
- **不要**在滚动事件里做重排/重新拼行 —— 行拼装结果是缓存的（`messageId → rows`），只在窗口或该条消息变化时失效。

### 6.6 正文渲染（已拍板：直接用 `TextView`）

- 用户消息、助手正文、工具结果文本**全部**用 `TextView`（Markdown），不区分流式/定稿。
- 不做双阶段（纯文本 → Markdown）切换：它会让定稿那一刻出现「字体与间距突变」，而且多一套状态。
- 流式期间只让**那一条**的 `value` 绑定变化，其余行不受影响（这是 signals 的天然优势：绑定粒度 = 那一个 `TextView`）。
- 观测（**不设门槛**，带数字进 M7 的验收报告，用于决定以后要不要优化）：5k 字消息、20 帧/秒追加时的单帧耗时与 CPU。
- 如果以后觉得卡，**按这个顺序**优化，不要一上来就换方案：
  1. 流式期间限制刷新频率（最多 ~15 帧/秒，中间帧丢掉也不影响可读性）；
  2. 给 `TextView` 传「未闭合代码块」的降级开关（流式中最常见的是半截 ``` 导致整段重排）；
  3. 最后才回到「流式纯文本 + 定稿 Markdown」的双阶段。

## 7. 验收用例（`nsh test`）

```tsx
1) 两阶段：summary 帧 → 工具卡片显示 [正在加载详细内容…]；full 到达后变成结果文本
2) delta 三分支：重复段丢弃 / 重叠段只补尾 / 缺口触发 message.get 且最终正文 == 权威全文
3) full→delta 混发（首帧 full、被改写回 full、收尾 final full）不产生重复正文
4) messages.reset → 窗口整体替换，旧消息不残留
5) 上滑回补：hasMore=true 时追加一页，firstVisibleMessageId 位置不变
6) 工具合并：assistant(toolCalls=[c1,c2]) + 两条 tool 结果 → 两张卡片；缺一条时另一张仍在
7) detail:'omitted' 渲染「输出已省略」且不显示空卡片
8) 未订阅会话的事件到达 → 忽略（不写进任何窗口，防止串会话）
```

## 8. 风险与退出条件

| 风险 | 应对 |
|---|---|
| `List` 回收下流式追加导致抖动 | 流式行固定在尾部（不在回收区），定稿后才进 `List` |
| 60 条/页的窗口对长会话不够 | 回补逻辑必须在一开始就有，不能上线后补 |
| `TextView` 流式解析开销 | 只做观测（§6.6 的三档优化顺序），不阻塞验收 | 代码块里的一个半截 ``` 可能让整段重排 —— 首验就带一条「未闭合代码块」的用例 |
| 中文正文宽度/换行在 Windows Direct2D 后端异常 | M4 手验必须包含「一屏中文 + 英文混排 + 代码块缩进」三张截图 |
