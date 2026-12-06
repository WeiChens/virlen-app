# M3 — 会话列表 + 进入默认会话

> 最便宜的一步（一个 RPC + 一个事件），但它决定用户「打开 App 后落到哪里」，值得单独做对。

## 1. 目标与验收

**一句话**：上线后看到会话列表（顺序照电脑端给的，一个字都不重排），并自动进入「该进的那一个」。

验收：

1. 列表显示 `title` / 最近更新时刻 / 「工作中」圆点 / 置顶标记。
2. 随便打开一次 App：**正在工作的 → 否则最近更新的**；置顶不参与这个判断。
3. 电脑端新建/改名/删除会话 → 列表在 1 秒内跟着变（不轮询）。
4. `nsh test`：`pickEntrySession` 纯函数 6 条用例（见 §6）。

## 2. 前置

M2 的 `status === 'online'` 与 `connection.caller`。

## 3. 范围

**做**
- `host.session.list` 一次拉全量 + `host.event.session.list.changed` 覆盖更新。
- 排序**完全沿用电脑侧**（`sessionStore.listSessions()` 的「置顶优先 → `updatedAt` 倒序」）。
- 「进入哪个会话」的纯函数 `pickEntrySession`。
- 列表 UI（`List`，行里不放状态）。

**不做**
- 不分组（按 workspace / Agent 分组是二期，需要 `workspace` / `agentName` 两个字段的展示口径一起想）。
- 不做新建 / 改名 / 置顶 / 删除（二期写操作，都要二次确认）。
- 不做搜索（本地过滤二期再说；电脑侧没有搜索 RPC）。
- 不做「未读 / 红点」（协议没有这个概念，别自造）。

## 4. 数据契约

```ts
SessionSummaryDTO = {
  id: string
  title: string
  updatedAt: number        // ★ 只由「用户发送消息」刷新；改标题/置顶/切模型都不刷新
  working?: boolean
  pinned?: boolean
  agentId?: string; agentName?: string
  workspace?: string       // 归一化绝对路径（`/` 分隔）
  providerConfigId?: string; providerName?: string; modelId?: string
}

'host.session.list' → { sessions: SessionSummaryDTO[] }
'host.event.session.list.changed' → { sessions: SessionSummaryDTO[] }   // 全量替换，不带增量
```

⚠️ **`list.changed` 是全局事件，不需要 `host.session.subscribe`**（对照：`message.*` / `runtime.changed` / `context.changed` 必须订阅，见 `store-bridge.ts` 的 `subscribed` 门）。订阅门写错的表现是「列表更新了但消息不动」或反之。

## 5. 落点（文件）

> 均在 `nsh/` 之下（`nsh/src/...`）。

```text
src/
├── state/sessions.ts              # sessions signal + list() + applyListChanged
├── domain/session-entry.ts        # pickEntrySession（纯函数，可单测）
├── domain/session-sort.ts         # 只在「本地过滤后」用；不得改变电脑侧顺序
└── screens/sessions/index.tsx     # List 渲染 + 点击进入 chat
```

参照：`virlen-mobile/src/lib/session-entry.ts`（46 行）+ `store/session-groups.ts`（二期）。

## 6. 实现要点

1. **不要在客户端重排**。`updatedAt` 是「最近用过」而不是「最近被改过」，客户端再按 `title`/`working` 排一次只会与电脑端不一致。列表渲染直接 `sessions()` 顺序。
2. **`pickEntrySession` 的口径（逐条对齐）**：
   - 多个 `working` → 取其中 `updatedAt` 最大的；
   - 并列（含拿不到时间）→ 保持列表里**靠前**的那个；
   - **已有当前会话时不切**（链路抖动 / 重连后的重新挂载不该把用户正看的会话换掉）；
   - 一条都没有 → 停在「无会话」空态（一期不做「新建」入口）。
3. **`List` 的回收**：每行只读数据、不留状态。行内任何「展开/高亮」都放到 `signal<string|null>(选中 id)` 里，否则滚动复用会把 A 行的展开状态带到 B 行。
4. **`key` 用 `session.id`**，不要用 index。
5. **时间格式化**：`updatedAt` 用相对时间（今天→`HH:mm`，本年→`M月D日`，更早→`YYYY/M/D`）。这是**数据展示**，允许本地实现，但只写一份（`domain/format-time.ts`），别在行组件里内联。
6. **「工作中」用 `working`，不要用本地推测**（本地没有 run 状态，M5 的 `RuntimeDTO` 只对已订阅会话可见）。

## 7. 验收用例（`nsh test`）

```tsx
1) 空列表 → null
2) 一个 working（updatedAt 旧） + 一个非 working（updatedAt 新） → 选 working
3) 两个 working → 选 updatedAt 大的
4) 无 working → 选 updatedAt 最大的
5) 时间并列 → 选列表靠前的
6) 已有 currentId 且仍在列表里 → 原样返回 currentId
```

手验：电脑端改一个会话标题 → NSH 列表标题变；桌面端 `updatedAt` 不变（顺序不动）—— 这正是「不许重排」的反证。

## 8. 风险与退出条件

| 风险 | 应对 |
|---|---|
| 会话很多（>500）时一次性拉全量 | 一期接受（电脑侧本来就是全量给手机端）；超过 2s 再考虑二期分批 |
| `title` 为空串 | 显示「未命名会话」，不要显示空白行 |
| 长标题撑坏布局 | 单行截断（`numberOfLines={1}` / `truncate`），不要换行导致行高抖动 |
