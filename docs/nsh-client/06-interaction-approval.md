# M6 — 待应答交互与审批

> 没有这一步，AI 一旦调用 `user_choice` / `command_confirm` 就**卡在等回执**上，界面上什么都不显示。
> 它比「更多页面」值钱得多。

## 1. 目标与验收

**一句话**：电脑端弹的每一个授权/提问，NSH 端都能看见、能答、答完两端一起消失。

验收：

1. 链路就绪后自动补齐**已排队但还没答**的交互（不是只等新事件）。
2. AI 提问（`kind:'choice'`）可单选/多选/自定义回复。
3. 授权（`kind:'authorization'`）高风险（`tier:'high'`）必须**先展开原文 + 勾选确认**才能点允许。
4. 桌面端先答了 → 本端卡片自动变成「电脑已处理」并消失；反之亦然。
5. `nsh test`：§7 的 9 条。

## 2. 前置

M2 的 `online`、M4/M5 的会话上下文（卡片要能定位到会话）。

## 3. 范围

**做**
- `host.interaction.list` 快照 + `host.event.interaction.requested` / `.resolved`。
- `host.interaction.answer` 的四个动作：`allow` / `deny` / `shelve` / `choose`。
- `tier:'high'` 的二次确认；`presentation:'terminal'` 的只读放行/拒绝。
- 全局卡片（`sessionId === ''`）。

**不做**
- 不做「编辑命令后再放行」（终端内确认本来就不允许编辑，门 `presentation:'terminal'` 已表达；`modal` 的编辑留二期）。
- 不做审批历史 / 审计视图（电脑侧有，协议没下行）。
- 不做通知/推送（系统通知是 M7 的可选项）。

## 4. 数据契约

```ts
InteractionDTO = {
  interactionId: string           // ★ 唯一权威标识，应答时原样回传
  sessionId: string               // '' = 会话未知（终端内确认）→ 全局卡片
  toolCallId?: string
  kind: 'choice' | 'authorization'
  createdAt: number
  tier: 'low' | 'high'
  // choice
  question?: string; options?: string[]; multi?: boolean
  // authorization
  permName?: string               // 稳定契约 key，如 'terminal.normal.execute'
  title?: string; subTitle?: string
  desc?: string                   // 正文：命令文本 / 脚本正文
  command?: string                // desc 不是命令本身时给（如脚本正文）
  hint?: string
  risk?: string                   // 'safe' | 'install' | 'dangerous'
  sandboxBypass?: boolean
  presentation?: 'modal' | 'terminal'
}

AnswerParams = { interactionId, action: 'allow'|'deny'|'shelve'|'choose', value?, confirmed? }
AnswerResult = { accepted: boolean; reason?: 'not-found'|'already-settled'|'confirm-required'|'invalid-value'|'unsupported-by-host' }

'host.event.interaction.resolved' { interactionId, by: 'host'|'mobile', outcome?: 'allow'|'deny'|'shelve'|'expired' }
```

## 5. 落点（文件）

> 均在 `nsh/` 之下（`nsh/src/...`）。

```text
src/
├── state/interactions.ts        # ★ 注册表（Map<interactionId, {dto, arrivedAt, answering}>）
├── domain/answer-value.ts       # choose 的 value 组装（用共享包 normalizeChoiceAnswer）
└── screens/interactions/
    ├── card-choice.tsx
    ├── card-authorization.tsx   # tier=high 的展开 + 勾选
    └── global-card.tsx          # sessionId === ''
```

参照：`virlen-mobile/src/components/InteractionCard.tsx`（8.2KB）+ `store/chat.ts` 里的 `resyncAfterReauth`。

## 6. 实现要点

### 6.1 快照必须拉

`interaction.requested` 是**一次性事件**：链路晚建、重连、切后台回来都可能错过。所以：

- **每次链路就绪**（首次 hello 成功、重连成功、`resync`）后立刻 `host.interaction.list` 补齐；
- 补齐时用**本机到达时刻**判新旧，**不要拿电脑侧的 `createdAt` 与本机 `Date.now()` 比大小** —— 两端时钟不同源，会把刚推到的卡片当过期删掉。

### 6.2 高风险授权

`tier === 'high'` 的三件事，缺一不可：

1. 卡片默认**折叠**，`desc` / `command` 必须由用户点开才显示（避免「一眼扫过就点允许」）；
2. 「允许」按钮在勾选确认前 `disabled`；
3. 应答时带 `confirmed: true` —— 电脑侧**独立校验**，手机 UI 漏改不算数（缺则 `E_CONFIRM_REQUIRED`）。

`presentation === 'terminal'`：只给「放行 / 拒绝」两个按钮，**不提供编辑**（终端内确认的原样放行语义）。

### 6.3 应答的四个动作

| action | 场景 | 附加 |
|---|---|---|
| `allow` | 授权允许 | `tier:'high'` 必须 `confirmed:true` |
| `deny` | 授权拒绝 | — |
| `shelve` | 暂存（稍后处理） | 电脑侧把 run 记成 paused |
| `choose` | AI 提问 | `value: { selected?: string[]; customReply?: string }` |

`choose` 的 `value` 组装用共享包的 `normalizeChoiceAnswer`（两端同一份），不要自己拼。

### 6.4 终态与僵尸卡片

- 收到 `interaction.resolved` → 按 id 收掉卡片；`by === 'host'` 时显示「电脑已处理」而不是静默消失（用户需要知道刚才那张卡去哪了）。
- `outcome === 'expired'` → 「已过期（电脑侧不再等待）」。
- 应答返回 `accepted:false` 的五个 reason，各自一句人话，**不要弹错误框**：

| reason | 文案 |
|---|---|
| `not-found` | 这个请求已在电脑上处理 |
| `already-settled` | 刚刚已经答过了 |
| `confirm-required` | 高风险操作需要先勾选确认 |
| `invalid-value` | 选项不合法（请重新选择） |
| `unsupported-by-host` | 电脑端不支持这个操作，请升级 |

- **已知且接受的边界**（照抄主仓库结论）：电脑侧「停用手机控制期间」在桌面答掉的交互，本端重新启用后可能看到一张点一下就提示 `not-found` 的卡片。这是刻意如此，不做本地清空（清空会反向回声，把桌面正在等的弹窗收掉）。

### 6.5 并发纪律

- 同一 `interactionId` 的应答要**串行**：点下之后立刻置 `answering`，后续点击直接忽略（否则两次 `answer` 里第二次必得 `already-settled`，还会让 `by` 归属错乱）。
- 卡片**不随会话切换而消失**：它属于电脑侧注册表，切到别的会话再切回来还在（M4 的窗口会重建，交互表不重建）。

## 7. 验收用例（`nsh test`）

```tsx
1) 链路就绪 → 自动 list → 两条排队交互出现在卡片区
2) requested 事件到达 → 新增卡片；重复到达同 id → 不重复
3) resolved(by:'host', outcome:'allow') → 卡片消失且曾显示「电脑已处理」
4) tier=high：未勾选时允许按钮 disabled；勾选后 answer 带 confirmed:true
5) presentation:'terminal'：没有编辑入口，只有放行/拒绝
6) choose 多选 → value.selected 为数组；自定义回复 → value.customReply
7) accepted:false + 五个 reason → 五种提示文案，无异常抛出
8) 连点两次允许 → 只发一次 answer RPC
9) 重连（新 Endpoint）→ list 重新拉，卡片仍在位（不重复、不丢失）
```

## 8. 风险与退出条件

| 风险 | 应对 |
|---|---|
| 卡片与会话窗口的生命周期不一致导致泄漏 | 交互表是**全局**的，只在 resolved / 应答成功时删；不进 chat 窗口 |
| 60s 配对 + 授权弹窗叠加，用户以为卡死 | 全局卡片即使不在任何会话里也要可见（`sessionId===''` 分支） |
| `desc` 很长（脚本正文）撑爆布局 | 展开区内部滚动 + `TOOL_DETAIL_MAX` 同口径截断 |
| 电脑侧旧版本不支持某动作 | 一律按 `unsupported-by-host` 提示，不做能力探测猜 |

## 9. 落地情况（2026-10）

### 9.1 文件清单

| 文件 | 内容 |
|---|---|
| `nsh/src/domain/interaction-view.ts` | 标题行 / 正文优先级 / 按钮文案 / `canShelve` / 风险文案 / 选择切换 / 提交闸 / 拒绝原因文案 / 终态提示；**纯函数** |
| `nsh/src/domain/answer-value.ts` | `choiceValue`：用共享包 `normalizeChoiceAnswer` 组 `AnswerParams.value` |
| `nsh/src/domain/markdown.ts` | `fenced()`（从 chat 屏提上来的唯一一份） |
| `nsh/src/state/interactions.ts` | `InteractionsStore`：快照合并 / `requested` / `resolved` / `answer`（三道本地闸） |
| `nsh/src/screens/interactions/index.tsx` | 卡片区（按当前会话 + 全局过滤）+ 局部状态表 + 提示行 |
| `nsh/src/screens/interactions/card-choice.tsx` | 提问：选项 / 多选 / 自定义回复 / 取消 / 提交 |
| `nsh/src/screens/interactions/card-authorization.tsx` | 授权：折叠原文 / 高风险二次确认 / 允许 / 拒绝 / 暂存 |

接入：`App.tsx`（`onEndpointReady` 里 `attach`、离线时 `reset`）、`screens/chat`（标题下、消息上）、`screens/sessions`（只画全局卡片）。

### 9.2 与计划的偏差

| # | 计划 | 落地 | 理由 |
|---|---|---|---|
| 1 | `screens/interactions/global-card.tsx` | **没有这个文件**：全局卡片就是同一张卡 + 「会话未知」限定 | 多一个组件只会多一份渲染逻辑；差别只有一处限定与一个过滤条件 |
| 2 | 全局卡片「不在任何会话里也要可见」 | 会话列表页画 `visibleFor(null)`（= 只有全局），会话页画本会话 + 全局 | 两个屏幕各取所需，不需要额外页面 |
| 3 | — | 卡片区 **280pt 封顶 + Scroll** | UI 用例实测：四张卡就把消息列表与输入区挤出屏外（`app.texts()` 只给屏内文本）——那两样恰恰是用户此刻要用的 |
| 4 | 高风险「展开原文」 | 折叠时**完全不渲染正文**，只一句「原文已折叠」 | 给 2 行预览等于「扫一眼就点允许」，与 §6.2 的意图相反 |
| 5 | 勾选确认 | 一行可点文字 `☐ / ☑ 我已核对…`（nsh 无 `Checkbox` 控件） | 未勾选时「确认放行」是**普通文本**而不是灰按钮：不给出可点的动作，而不是点了报错 |
| 6 | `shelve` 只属授权 | 提问型交互的 `shelve` 在协议上合法（共享包只禁 `allow`），但本端**不画** | 桌面 / 手机都只有「取消 / 提交」两颗；多开一个入口就多一条没人验证的路径 |
| 7 | — | `answer` 里加三道**本地闸**：同 id 串行 / `answerActionError` / `tier='high'` 必须 `confirmed` | 少一次注定被拒的 RPC；更重要的是双击不会被记成两个人答的 |
| 8 | — | `resolved` 只对「屏幕上真有过的那张卡」提示 | 否则任何终态事件都会冒出一句无关的「电脑已处理」 |
| 9 | — | 提示行 **6s 自动消失**（新请求到达 / 应答成功也清） | 过程信息不该长期占位 |
| 10 | — | 风险等级 `safe/install/dangerous` → 安全 / 需安装 / 危险；不认识的取值照原样显示 | 原样显示 `dangerous` 是英文，但不能因为不认识就藏掉一个风险标记 |
| 11 | — | 卡片局部状态（选中 / 回复 / 展开 / 勾选）放在父组件的 `signal<Map>`，key = `interactionId` | 与消息列表「展开态放行 key 的集合」同一条纪律：卡片被移除后行内状态会继承给下一条（「我没勾它就允许了」） |

### 9.3 用例（27 条新增，总数 134）

| 文件 | 条数 | 验什么 |
|---|---|---|
| `domain/interaction-view.test.ts` | 10 | 标题行三个限定 / 正文优先级（空白串不算正文）/ 按钮文案 / 暂存与 `answerActionError` 同口径 / 单选多选切换 / 提交闸 / 五个拒绝原因五种文案 / 终态提示 / 风险文案 / `choose` 规范化 |
| `state/interactions.test.ts` | 13 | 快照自动拉 / `requested` 不重复且会更新 / `resolved(host)` 提示 / `expired` 与 `by:mobile` / 高风险未勾选不发 RPC / 终端暂存非法 / `choose` 载荷与空回执 / 五个 reason 各一种提示与卡片去留 / 连点只发一次 / 重连重拉不重复 / 未知 id 静默 / **快照竞态**（拉到一半才到的卡片不能被当僵尸）/ 断链应答保卡片 |
| `src/dev/sessions-harness.test.tsx` | 4 | 会话列表页只有全局卡片 / 高风险：折叠 → 允许 → 勾选 → 确认放行 → 卡片消失 / 终端内确认没有暂存 / 提问选中后提交卡片消失 |

### 9.4 仍未验证（据实）

1. **真电脑端的应答语义**：`accepted:false` 的五个 reason 是按协议文档写的，真实电脑侧在「停用手机控制期间在桌面答掉」那种边界下会不会给 `not-found`，只能真机看（§6.4 已列为**已知且接受**的边界）。
2. **高风险的实际拦截**：`confirmed` 的独立校验在电脑侧，本端只能保证自己没漏；真机需验「桌面能拦住一个伪造的手机请求」——那属于电脑侧测试。
3. **多卡片的滚动观感**：280pt 封顶是估算值，真机上要看「两张长授权卡 + 输入区」是否还留着可读的消息区。
4. **中文长命令的换行**：授权正文走 `TextView` 代码块，Windows 字体下的折行/横向溢出未看过（M4 §8 的同一条手验项）。
