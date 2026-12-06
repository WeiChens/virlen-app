# M5 — 发送 + 取消/恢复 + 运行态

> 做完这一步，「能看」变成「能用」。

## 1. 目标与验收

**一句话**：输入一句话发出去 → 看到回复长出来 → 能中途停止 → 能看到「正在写文件」「正在跑命令」这几件具体事。

验收：

1. 发送成功：输入框清空，消息立刻出现在流尾（不等 `message.added`）。
2. 正在回复时按钮变成「停止」，点一下 → 回复停下，`working` 变 false。
3. 运行态六种全部可见且文案正确：`working` / `paused` / `compacting` / `error` / `toolProgress` / `runningTools`。
4. 断链状态下发送 → 明确提示「未连接」，**草稿不丢**。
5. `nsh test`：§7 的 7 条。

## 2. 前置

M4 的消息窗口 + `host.session.subscribe`（运行态推送有订阅门）。

## 3. 范围

**做**
- `host.session.send` / `host.session.cancel` / `host.session.resume`。
- `host.event.session.runtime.changed` 全字段渲染。
- 输入框（多行、自动增高、Enter 发送 / Shift+Enter 换行、`disabled` 态）。

**不做**
- 不做 `SendParams.quotes` / `SendParams.files`（引用条、文件引用是二期，需要额外能力名与 UI）。
- 不做新建会话（一期只能在电脑端建好的会话里发）。
- 不做「暂停/恢复」的入口按钮（`paused` 只做**展示**：能看见「已暂存，需要在电脑上继续」就够了；`host.session.resume` 留着不改协议，二期接）。
  > 理由：暂停态几乎只在电脑端「关窗/崩溃恢复」后出现，一期给展示即可，避免把「恢复」的并发纪律（`E_BUSY` / `resumePausedRun`）搬进来。
- 不做重发 / 编辑已发消息（二期）。

## 4. 数据契约

```ts
'host.session.send'   { sessionId, text } → { messageId: string }
'host.session.cancel' { sessionId } → { ok: true }
'host.session.resume' { sessionId } → { ok: true }   // 会话不处于暂停态 → E_BAD_REQUEST

RuntimeDTO = {
  working: boolean
  paused?: boolean
  error?: string
  compacting?: boolean
  toolProgress?: { name: string; chars: number } | null
  runningTools?: { toolCallId: string; name: string; args?: string }[]
}
'host.event.session.runtime.changed' { sessionId, runtime: RuntimeDTO }
```

## 5. 落点（文件）

> 均在 `nsh/` 之下（`nsh/src/...`）。

```text
src/
├── state/chat.ts               # 新增 send() / cancel() / applyRuntime()（同一份状态源）
├── domain/runtime-view.ts      # ★ RuntimeDTO → 一段可渲染的状态描述（纯函数，重点单测）
└── screens/chat/
    ├── composer.tsx            # 输入框 + 发送/停止按钮
    ├── runtime-banner.tsx      # error / paused / compacting
    └── streaming-tail.tsx      # 「正在思考…」/ toolProgress / runningTools 三选一
```

参照：`virlen-mobile/src/lib/messages.ts::runningToolLabel` / `runningToolsView`（文案与截断口径）。

## 6. 实现要点

### 6.1 发送

1. 前置校验：`status === 'online'` 且 `text.trim() !== ''`。不满足就**不清空输入框**。
2. 乐观插入：本地先插一条 `role:'user'` 的临时行（`id = 'local-' + 时间戳`），收到 `message.added` 时按「同角色 + 同文本 + 时间最近」替换掉临时行。别用服务端返回的 `messageId` 硬套（返回的 id 与推送的可能是同一条，也可能还没定稿）。
3. **错误清理必须由电脑侧做**（主仓库 §5.9）：`send` 时电脑侧会清掉上一次的 `sessionRuntimeState.error`，本端**不要**自己在本地清 —— 否则会被电脑侧补推的快照顶回来，红条反复弹。
4. `E_BUSY`（正在回复）：提示「上一条还在回复」，不要把按钮变灰（用户可能就想停止后重发）。
5. 网络失败：消息留在窗口里并标记「发送失败 · 点击重试」（重试 = 再调一次 `send`，不要再造临时行）。

### 6.2 停止

- 只在 `working === true` 时显示「停止」。
- 点击后立刻置 `cancelling` 视觉态（按钮转圈），**不要**等 RPC 返回才变 —— `cancel` 之后引擎要收敛交互、清理 pending（见 M6），有可见延迟。
- `cancel` 是幂等的：重复点不该报错。

### 6.3 运行态渲染矩阵（照抄口径，别自创）

| 状态 | 显示 | 备注 |
|---|---|---|
| `error` | 红条 + 文案（电脑侧原文，**不重写**） | 电脑侧权威；本端只投影 |
| `paused` | 「已暂存，请在电脑上继续」 | 不显示「正在思考…」，也不显示 runningTools（暂停时那些调用是「等继续」不是「正在执行」） |
| `compacting` | 「正在压缩上下文…」 | 与 `working` 可并存 |
| `toolProgress` | 「正在写入 write_file · 1.2k 字符…」 | 只在**参数累积期**有值；**不含参数内容** |
| `runningTools` | 一行一个：`正在执行 read_file · src/store/chat.ts` | 最多 **3 行**，多出来的显示「等 N 个工具」 |
| 都在空 | 「正在思考…」 | `working===true` 且上面全空时 |

三条硬规则：
1. `runningTools` 与流式正文**并存**（正文在上、工具行在下）；**有它时不再显示「正在思考…」**（两个状态打架 = 看起来像卡死）。
2. `runningTools` **不是进度**：没有百分比、没有输出，`args` 是一行摘要（与已完成卡片的 `toolArgs` 同一格式化口径，绝不含参数正文）。
3. 结果到达后按 `toolCallId` **精准**收掉那一行（同批可能有多个并行调用，按顺序对齐是不行的）。

### 6.4 输入框

- 多行：`Input` 的 multiline 能力（按 `.nsh/types` 确认 props 名），自动增高上限 6 行后内部滚动。
- Enter 发送 / Shift+Enter 换行；中文输入法组合期间 Enter **不能**触发发送（`Input` 的 composition 事件要接对，这是 Windows 中文环境必验项）。
- 发送中不禁用输入（允许先打下一句），但发送按钮在 `working` 时变成「停止」。

## 7. 验收用例（`nsh test`）

```tsx
1) 发送 → 出现临时用户行 → message.added 到达 → 只剩一条（不重复）
2) 发送失败（E_TRANSPORT）→ 输入框保留原文 + 行显示「发送失败」
3) cancel：working=true 时按钮为「停止」，点击后调用一次 cancel，重复点击不再发 RPC
4) runtime 矩阵：给 6 组 RuntimeDTO 断言「显示哪一行 / 显示几行 / 不显示哪一行」
5) runningTools 超过 3 条 → 3 行 + 「等 2 个工具」
6) runningTools 与 toolProgress 同时存在 → 只显示 runningTools 那一组
7) paused → 不显示「正在思考…」
```

## 8. 风险与退出条件

| 风险 | 应对 |
|---|---|
| 乐观行与服务端行对不齐（重复/丢失） | 替换判据只用「role + text + 时间窗 5s + 未被消费」，写好单测 |
| 中文 IME 下 Enter 误发 | 必须手验（Windows 微软拼音）；不能只看 headless 测试 |
| `runtime.changed` 订阅门写错 → 状态永远不更新 | M4 已订阅；本步补一条「未订阅会话的 runtime 事件被忽略」反例用例 |
| 长文本输入在 QuickJS 下的输入延迟 | 输入框只绑定本地 signal，不触发任何 RPC |

## 9. 落地情况（2026-10）

### 9.1 文件清单

| 文件 | 内容 |
|---|---|
| `nsh/src/domain/runtime-view.ts` | `tailView`（矩阵）/ `runtimeBanners` / `runningToolsView`（3 行 + `more`）/ `canStop` / `formatChars`；**纯函数** |
| `nsh/src/domain/composer.ts` | `decideSubmit`：组合中 → 空文 → 离线 → 在途，四种忽略 |
| `nsh/src/state/chat.ts` | `runtime` / `runtimeKnown` / `cancelling` / `pending` / `pendingVisible` / `notice`；`send` / `retry` / `cancel`；订阅 `runtime.changed` |
| `nsh/src/screens/chat/composer.tsx` | `Input`（multiline + `submitBehavior="submit"` + `onCompositionChange` + 自动增高 1–6 行）/ 发送与停止按钮 / 通知与离线提示 |
| `nsh/src/screens/chat/runtime-banner.tsx` | error（电脑侧原文）/ paused / compacting 三条横条 |
| `nsh/src/screens/chat/streaming-tail.tsx` | 流式正文 + 乐观行（失败可点重发）+ 运行态一行/几行 |

### 9.2 与计划的偏差

| # | 计划 | 落地 | 理由 |
|---|---|---|---|
| 1 | 乐观行插进消息窗口 | **单独一份 `pending`**，渲染在 `List` 的 footer | 窗口是电脑侧的投影：混进本地行会让按 id 去重 / 按 `createdAt` 插位 / 两阶段补细节三处都多一条「没有服务端身份」的数据 |
| 2 | 替换临时行的判据含「5 秒时间窗」 | 只按「角色 + 同一段文字」，取**最早的一条**未失败行 | `createdAt` 是电脑侧时钟、`Date.now()` 是本机的，不同源；时间窗在时钟偏移的机器上会永远对不上 |
| 3 | — | 失败行**可点重发**，重发复用同一行（`localId` 不变） | 否则连点几次会在流尾堆出三行一模一样的字 |
| 4 | — | `runtimeKnown`：没收到过事件时用会话列表的 `working` 打底 | `runtime` 的初值只是 `{working:false}` 的形状，它不携带信息；直接信它，表现是「电脑上在跑，这边却显示可以发送」 |
| 5 | 「断链时提示未连接」 | 两个来源：渲染层的 `online()`（`status==='online' && link==='open'`）+ 电脑端回 `E_TRANSPORT` 时映射成同一句 | 前者挡在发之前，后者兜住「刚断、状态还没变」的那一瞬 |
| 6 | 未提停止的兜底 | `CANCEL_SETTLE_MS = 20s`：到点就把「正在停止…」收回来 | 电脑侧不推 `working=false`（旧版本 / 事件丢了）时，按钮不能永久转圈，用户只能退出重连 |
| 7 | 「都在空 → 正在思考…」 | 照做，**没有**手机端的「AI 正在处理…」第二条文案 | 少一句就要少一个歧义；`working` 且无更具体的话可说时，「正在思考…」已经准确 |
| 8 | 「未提 `resume`」 | 照计划**不接** `host.session.resume`（协议留着） | 暂停态几乎只在电脑端关窗 / 崩溃恢复后出现，一期只展示 |
| 9 | — | `pendingVisible` 按当前会话过滤 | 换会话时不能把上一个会话的「发送中」贴到这边（dev harness 直接改 `sessionId`，没有 `open()` 那一层过滤） |
| 10 | — | 空窗口也渲染 `List`（只要有乐观行 / 流式行） | 否则「空会话里发第一句」时乐观行无处可画，要等推送到了才看得见 |

### 9.3 用例（30 条新增，总数 107）

| 文件 | 条数 | 验什么 |
|---|---|---|
| `domain/runtime-view.test.ts` | 12 | 矩阵逐格：paused 不出「正在思考…」/ 不出 runningTools、`working:false` 时残留 runningTools 不算数、toolProgress 文案与 0 字符、3 行 + 「等 N 个工具」、与 toolProgress 并存时只显示一组、横条可并存且空白 error 不渲染、`canStop`、字符数格式 |
| `domain/composer.test.ts` | 6 | 组合优先于离线、空文、离线、在途、去首尾空白 |
| `state/chat-send.test.ts` | 8 | 乐观行 → 推送 → 只剩一条；失败行 + 重试复用；E_BUSY；E_TRANSPORT 说「未连接」；无端点不发 RPC；`cancel` 只发一次且 `working:false` 复位；别的会话的 runtime 忽略；字段原样落 state |
| `src/dev/sessions-harness.test.tsx` | 4 | Enter 发出 + 输入框清空 + 流尾只有一条；组合中的拼音不进草稿；离线提示常驻且草稿不动；运行中按钮变「停止」→ 点击后「正在停止…」 |

### 9.4 仍未验证（据实）

1. **中文 IME 的 Enter**：无头环境证不了 —— `app.submit()` 会**先结束组合再交付回车**，所以抓不到「组合中」那一刻。闸在 `domain/composer.ts`（纯函数用例钉住），真机上那一下由输入法自己吃掉；**Windows 微软拼音必验**（§8 已列为手验项）。
2. **真电脑端的运行态时序**：`toolProgress` / `runningTools` 的刷新频率、结果到达后按 `toolCallId` 收行，都只在内存链路上验过。
3. **`working` 反向同步**：本端发出去后，会话列表的「工作中」圆点靠电脑侧推 `list.changed`；本端没有自己改列表（单一源，但真机才知道它推得够不够快）。
4. **停止的实际收敛时间**：`cancel` 之后到 `working:false` 的间隔决定「正在停止…」停留多久，只能真机看。
