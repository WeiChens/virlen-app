# Virlen Hook 插件方案（v1）

> 目标：让用户用 **JS 脚本**扩展引擎行为。首批两个真实用例：**给模型请求加自定义请求头**、**屏蔽 / 脱敏关键字**。
> 脚本用 **rquickjs（QuickJS-ng）** 在进程内执行，与沙盒规则的 JS 求值**共用同一个引擎**。
>
> 与 `docs/mcp-plan.md` 同一体裁：先写不变量与契约，再写落地状态与偏差。

---

## 0. 结论（TL;DR）

| 决定 | 内容 |
|---|---|
| JS 引擎 | **rquickjs 0.15**，全项目**唯一** JS 引擎（2026-12 从 `quickjs_runtime` 迁走，`security/js_rule.rs` 同步迁移） |
| 插件放哪 | `virlen-core/src/hooks/`（GUI / CLI 共用；引擎在 `agent/llm_round.rs` 单点调用） |
| 清单存哪 | `app_settings.hooks`（`HookManifest[]`） |
| 脚本文件 | 固定 `<data_dir>/hooks/<id>.ts`（文件名只由 id 推导；`entry` 字段已移除）。只读兼容旧的 `<id>.js`，两者并存时 **`.ts` 优先** |
| 脚本语言 | **TypeScript**（2026-12 起）：编辑器里由 Monaco 的 TS 语言服务做**真类型检查**（红线），保存时 Rust 侧再用 **oxc** 剥类型编译成 JS 落库；`.js` 脚本不经过编译，原样执行 |
| 挂载点 | `hooks[]` 数组：一个插件可挂多个点；已登记六个（`request.before` / `message.before` / `tool.before` / `tool.after` / `response.after` / `session.before`），点 → 入口函数见 §4.3 |
| 执行模型 | 每次求值**新建 runtime**（内存 48 MB / 栈 1 MB / 超时由清单定 10–2000 ms），整条链在 `spawn_blocking` 里跑；对外只暴露**白名单**原生接口（`console` / `virlen.*` / `fetch`，见 §5） |
| 失败语义 | 每个插件声明 `onError: continue \| block`，默认 `continue`；安全型插件必须用 `block` |
| 状态 | **P1–P4 + TS 强类型已落地**（引擎接线 + 八个模块 + 设置页 + 六个挂载点 + 原生接口）；`hook_blocked` 事件与 bytecode 缓存未做（见 §7） |

---

## 1. 范围

### 1.1 v1 做

1. `request.before`：注入/覆盖额外请求头（保留头除外）、替换系统提示词、整体拦截。
2. `message.before`：**只处理最新一条**消息（脱敏 / 改写 / 拦截）。
3. `tool.before` / `tool.after`：工具参数可改可拦；工具结果可改写（超长时只读不写）。
4. `response.after`：本轮最终回复可改写（无拦截语义）。
5. `session.before`：一轮对话开始前拦截，或给本轮追加系统提示词。
6. 清单校验：id 即文件名（挡路径穿越）、`hooks` 数组至少一项且每项都有登记的入口函数、超时上下界。
7. 安全沙盒：只给白名单原生接口（`console` / `virlen.*` / `fetch`）、资源上限、输出上限 256 KB、死循环可中断。
8. 出错策略三分：`continue`（放行）/ `block`（阻断），逐插件可配（无拦截语义的点自动忽略 `block`）。
9. 观测：`hook.run`（id / hook / status / duration_ms）、`hook.blocked`、`hook.load.fail`、`hook.header.rejected` 埋点。
10. CLI 同源：hook 收口在 core（`llm_round` / `tool_executor` / `engine::send_message`），`virlen-cli` 自动获得同一行为。

### 1.2 v1 不做

| 不做 | 原因 |
|---|---|
| `hook_blocked` 新事件 | `AgentEventType` 是四方共享契约（铁律 2），单边新增 = 静默失效；v1 用既有错误通道把原因带给用户（P3′） |
| 插件市场 / 在线安装 / 签名 | 牵扯权限模型与更新链路，v1 只支持用户在本机手写脚本 |
| 插件自定义 host 函数（任意 fs / 网络） | 一旦开放就再无「插件不是能力来源」这条边界，需要时单独设计能力声明 + 审批。**2026-12 已按白名单开放一小批**（`virlen.readText` 只能读插件目录、`virlen.fetch` 只认 http/https、无定时器 / 无模块加载器），见 §5 |
| 依赖树 / 第三方 npm 包 | 没有模块加载器（`typeof require === 'undefined'`），插件必须自包含；这也让「装个插件 = 输一次 npm install」的供应链风险不存在 |

---

## 2. 与既有约束的共存（不是建议，是硬约束）

| 约束 | 出处 | 本方案如何遵守 |
|---|---|---|
| 引擎语义只在 Rust | 铁律 1 | 插件加载 / 求值 / 合并全在 `virlen-core`，TS 不参与 |
| 事件契约不可单边改名 | 铁律 2 | v1 不新增事件类型；拦截走 `Err` → 既有 error banner |
| 工具定义只有一份权威源 | 铁律 5 | 插件**不能**注册工具；`request.before` 只给工具名列表，schema 不可改 |
| 写操作必须先过安全校验 | 铁律 6 | 插件改不了工具参数语义（工具内部仍跑 `resolve_safe_path`）；请求头过保留头拦截 |
| 引擎不碰前端 store | 铁律 3 | `HookHost` 只做数据变换，不发事件、不读 store |
| 路径展开 / 规范化共用一份实现 | 铁律 6 | 插件目录只用 `HostEnv::data_dir()`，不新写路径逻辑 |

---

## 3. 架构

```text
virlen-core/src/hooks/
├── mod.rs        出口 + 三条不变量
├── config.rs     HookManifest（`hooks[]` 清单）+ 校验 + 入口函数登记（点 → 函数名）
├── runtime.rs    受限求值核心（rquickjs；限内存/栈/超时/输出；只装白名单接口）+ 异步入口
├── ts.rs         TypeScript→JavaScript 编译（oxc：剥类型 + 行列诊断）
├── native.rs     原生接口实现（console / hash / base64 / uuid / now / readText / fetch）
├── input.rs      六个挂载点的快照构造（各自只给必要字段，体积有界）
├── outcome.rs    返回值 → 各挂载点的补丁（`HookPatch` 一族 + 合并规则）
├── registry.rs   加载链 + `run_point` 串联执行（顺序 / 拦截即停 / onError 策略 / 埋点）+ 脚本文件读写 / 编译缓存
└── host.rs       HookHost trait + 全局 attach（未 attach = Noop）

src-tauri/src/commands/hooks.rs   GUI 命令层（list / upsert / remove / setEnabled / read·writeScript / checkScript）
src/ui/pages/Settings/hooks-settings.tsx + hook-edit-modal.tsx   设置页：列表（按启停分组的卡片：名称 + 介绍，开关在右）+ 编辑器（「基本信息 / 脚本」两页 Tab，启用开关在 Tab 行）
src/ui/pages/Settings/hook-completions.ts   脚本 API 的补全表（模块加载即注册，见 §4.6；TS 检查就绪时主动让位）
src/domain/hooks/script-types.ts            注入给 Monaco TS 语言服务的 Hook API `.d.ts`（以字符串存，见 §4.7）
src/monaco/completions.ts                   补全注册层（唯一引 suggest contrib 的地方）
src/monaco/tsService.ts                     TS 语言服务的懒加载与引用计数（§4.7）
```

一次对话的时序（六个注入点，**全部**在 core 里收口）：

```text
engine::send_message
  ├─ session.before      ★ 可拦截本轮 / 追加本轮系统提示词（在 upsert 之后，不写库）
  └─ iteration / execute_llm_round / do_llm_round
       ├─ repair_tool_protocol(messages)      ← 已有，先合法化协议
       ├─ ChatRequest { …, extra_headers: [] }
       ├─ message.before  ★ 只给 messages.last()（改了不回写库）
       ├─ request.before  ★ 改头 / 改系统提示词 / 拦截
       ├─ handle_streaming / handle_non_streaming
       │    └─ provider.headers(request)
       │         └─ apply_extra_headers(&mut h, req.extra_headers)
       ├─ response.after  ★ 改写本轮最终文本
       └─ tool_executor::execute_tool_steps
            └─ execute_single_step（壳）
                 ├─ tool.before  ★ 改 args / 拦下这次调用
                 ├─ execute_step_core（真正的执行：MCP / 原生 / fail-closed）
                 └─ tool.after   ★ 改结果文本
```

为什么 `request.before` 放在 `repair` **之后**：插件看到的必须是已经合法化的消息协议。
为什么 `message.before` 也放在 `repair` 之后：它改的是“发出去的那一条”，改文本不影响工具协议。
为什么 `tool.*` 包一层壳而不是在 `execute_step_core` 里插：那里有 MCP / 原生 / fail-closed 三条 return（还要处理交互挂起），每个 return 前各插一段是必漏的写法。

为什么用全局 attach 而不是给 `with_deps` 再加参数：那个构造器已有 7 个依赖（`clippy::too_many_arguments`），且 GUI / CLI 各有一处装配点；`mcp::host` 已证明「trait + 全局 + Noop 默认」这条路能同时服务三方。

---

## 4. 数据契约

### 4.1 清单（`app_settings.hooks`）

```json
[
  {
    "id": "add-org-header",
    "name": "组织请求头",
    "description": "给组织内网的请求带上 X-Org-Id 请求头",
    "enabled": true,
    "hooks": ["request.before"],
    "timeoutMs": 200,
    "onError": "continue"
  }
]
```

- `id`：`[A-Za-z0-9_-]{1,64}`，**同时是脚本文件名**（固定 `hooks/<id>.ts`，所以必须挡 `../`）。
  只读兼容旧版 `<id>.js`；两者同时存在时 **`.ts` 优先**（保存会把正文写回 `.ts`）。
- `enabled` 默认 **false**（新插件不自动挂到每一次请求上）。
- `description`：一句话介绍，**只给列表页看**（引擎不读、不参与校验）。放在清单里而不是脚本注释里，
  是因为列表要显示它 —— 读脚本正文意味着每条插件一次文件 IO（§8-22）。老清单没这个键读成空串。
- `hooks`：**数组**，至少一项；每项必须在 `KNOWN_HOOKS` 里**且有登记的入口函数**，否则整条清单校验失败 → 跳过该插件。
  一个插件可同时挂多个点，脚本里按点实现各自的入口函数（§4.3）—— 同一份脚本只有一份，不因为多挂点而复制。
- 旧清单里的 `"hook": "request.before"`（单值）由反序列化自动迁移成 `hooks`；`entry` 字段已移除（遗留值忽略，文件名恒为 `<id>.ts`）。

### 4.2 脚本入参

六个挂载点各有一个入口函数与一份快照；**共用字段**（六个点都有）是
`hook` / `kind` / `sessionId` / `model` / `round` / `provider`。

| 挂载点 | 入口函数 | 参数名 | 本点独有的只读字段 |
|---|---|---|---|
| `request.before` | `onRequest` | `req` | `systemPrompt` / `headers` / `messageCount` / `tools` |
| `message.before` | `onMessage` | `msg` | `messageCount` / `message{ id, role, index, text, toolCallId }` |
| `tool.before` | `onToolBefore` | `call` | `tool{ name, callId, args, argsOmitted }` |
| `tool.after` | `onToolAfter` | `call` | `tool{ name, callId, args, argsOmitted, result, resultChars, truncated, isError }` |
| `response.after` | `onResponse` | `res` | `response{ text, toolCallCount, usage }` |
| `session.before` | `onSession` | `sess` | `title` / `isNewSession` / `messageCount` / `systemPrompt` |

```ts
function onRequest(req: HookRequestInput): HookResult<HookRequestPatch> {
  // req.hook         "request.before"
  // req.kind         "chat" | "compress" | "title"（本次调用属于哪种场景）
  // req.sessionId    会话 id
  // req.model        模型 id
  // req.round        本次 LLM 轮次（1 基）
  // req.provider     供应商只读事实（见下）
  // req.systemPrompt 系统提示词（可能为 null；title 场景恒为 null）
  // req.headers      已注入的额外头（多插件串联时后者能看到前者）
  // req.messageCount 消息条数（只有条数 —— 对话正文不提供给本挂载点）
  // req.tools        工具名数组（只给名字，不能改 schema）
  return null
}
```

不提供：apiKey / provider 配置的其余字段 / 文件路径 / 任何 host 能力（`typeof require === 'undefined'`）。

#### 各挂载点的体积上限（快照为什么不会随上下文膨胀）

每个挂载点的入参都是**有界**的，这是“插件 `return req` 把返回值撑爆”那件事的结构性修复：

| 字段 | 上限 | 超限时的行为 |
|---|---|---|
| `request.before` 整体 | 无正文，只有名字与条数 | — |
| `msg.message` | 一条消息 | — |
| `call.tool.args` | 96 KB（序列化后） | 不给内容：`args = null` + `argsOmitted = true` |
| `call.tool.result` | 32K 字 | 只给开头 + `truncated = true`，且**改写被忽略** |

参数与结果的上限是两件事：参数只看不改也无所谓，结果不一样 —— 拿半截结果去替换真结果
等于把文件截断，所以 `truncated` 时引擎忽略 `result` 改写（宁可不改）。

#### `req.provider` —— 供应商只读事实

| 字段 | 内容 |
|---|---|
| `providerType` | 接口协议：`openai` / `anthropic` / `responses` / `gemini` |
| `baseUrl` | API 地址（如 `https://api.deepseek.com`） |
| `name` | 供应商展示名（`ProviderConfig.name`） |
| `providerId` | 配置 id（同一家供应商可能有多份配置） |

用途：插件按供应商路由 / 加头 / 判断协议。`name` 通常比匹配 `baseUrl` 更稳 ——
同一家供应商的地址可能带 `/v1` 也可能不带。

⚠️ **`apiKey` 永远不下发**（也不能下发）：插件拿到密钥就能把它发到任意第三方。
下发口只有一处（`hooks::ProviderFacts::safe`），有单测盯着它。
未提供连接信息时（部分内部调用）四项均为空串（不是 `null`，插件可直接做字符串比较）。

#### `req.kind` —— 同一个入口函数，三种调用场景

引擎里有三条发请求的路径，它们**全都**会触发 `request.before`：

| `kind` | 触发点 | 说明 |
|---|---|---|
| `chat` | `agent::llm_round` | 正常对话（用户在聊天） |
| `compress` | `agent::compress::ai` | 上下文自动压缩，把一段历史摘要成一条 |
| `title` | `agent::title` | 生成会话标题（极短输出、非流式） |

不区分的话，插件没法写「只在真实对话时加某个头」这类判断（比如网关按流量分类计费）。

两条约束：

* **不读 `kind` 的插件在三种场景下都生效**（向后兼容：字段只是新增，语义未变）。
* 只有 `chat` 的 `round` 是真实对话轮次；`compress` / `title` 是内部一次性调用。
  同理 `systemPrompt` 在 `title` 场景恒为 `null`（与模型调用一致）。

### 4.3 返回值

入口函数由挂载点决定（`config::entry_function`）：`request.before` → `onRequest(req)`。
一个脚本可以定义多个入口，插件在清单里勾了几个点就按点分别调用；**勾了点但没定义入口 = 该点不生效，不算错误**（允许先写一半）。

两条所有点共用：

| 返回 | 语义 |
|---|---|
| 无 / `null` / 非对象 | 放行，不改动 |
| `{ block: true, reason?: string }` | 拦截（`reason` 原样进给用户看的提示） |
| `{ block: "原因" }` | 同上（字符串形式） |

各点独有的字段：

| 挂载点 | 字段 | 语义 |
|---|---|---|
| `request.before` | `headers` | 合并进请求头（保留头仍被 provider 拒绝） |
| | `systemPrompt` | 替换系统提示词（不写库） |
| `message.before` | `text` | 替换最新一条消息的文本（只改请求副本） |
| `tool.before` | `args` | 替换工具参数（必须是 JSON 对象，其它类型静默丢弃） |
| `tool.after` | `result` | 替换工具结果文本（结果被截断时忽略） |
| `response.after` | `text` | 替换本轮最终回复 |
| `session.before` | `systemPromptAppend` | 追加到本轮系统提示词末尾（不写库） |

多插件合并口径：拦截保留**第一个**原因；`text` / `systemPrompt` / `args` / `result` 后者覆盖前者；
`headers` 累加；`systemPromptAppend` **按顺序拼接**（两个插件各自的约定，谁也不该盖掉谁）。

⚠️ **没有拦截位的点**：`response.after`（回复已经产出）与 `tool.after`（工具已经跑完）
忽略 `block` —— 清单里的 `onError: block` 在这两个点上也只等于「出错时本插件不生效」。

⚠️ **`block` 只对 `kind = "chat"` 真正生效**。压缩与标题是内部维护动作（用户没在等
那一次请求），拦断它毫无意义：引擎会忽略拦截并记一行日志，两者各自原有的失败回退
（压缩→raw 模式、标题→首行截取）继续兜底。

⚠️ **`messages` 不在契约内**（2026-12 移除）：入参快照也不再带对话正文。
返回值里写了 `messages` 会被**静默忽略**（老脚本降级为「这次不改消息」，不是报错）。

为什么移除：v1 曾把整份历史塞进快照，于是插件 `return req`（很自然的写法）会让返回值
体积等于入参体积 —— 上下文一长必然超过 256 KB 上限，报「插件返回值 265929 字节，
超过上限 262144 字节」。而且从语义上说，逐条改历史也不是 `request.before` 该干的事：
改中间某条会让模型看到自相矛盾的轨迹。**消息级处理要另开挂载点，只处理最新一条。**

### 4.4 两个目标用例

```ts
// ① 加请求头
function onRequest(req: HookRequestInput): HookResult<HookRequestPatch> {
  return { headers: { 'X-Org-Id': 'acme', 'X-Trace-Round': String(req.round) } }
}
```

```ts
// ② 屏蔽关键字（清单里必须写 onError: "block" —— 脚本坏了宁可停下，也不能静默放行）
// 注意：只能检查 systemPrompt，本挂载点拿不到对话正文（messages）
const PATTERNS: RegExp[] = [/密码\s*[:：]/, /sk-[A-Za-z0-9]{20,}/]
function onRequest(req: HookRequestInput): HookResult<HookRequestPatch> {
  const text = req.systemPrompt || ''
  if (PATTERNS.some((p) => p.test(text))) {
    return { block: true, reason: '命中屏蔽词，已阻止发送' }
  }
  return null
}
```

```ts
// ③ 敏感信息脱敏（真正要看正文就得用 message.before：它只给最新一条）
// 返回值里的 text 只改“发给模型的那一份”，界面与库里仍是原文。
function onMessage(msg: HookMessageInput): HookResult<HookMessagePatch> {
  if (msg.message.role !== 'user') return null
  const text = msg.message.text.replace(/1[3-9]\d{9}/g, '[手机号]')
  return text === msg.message.text ? null : { text }
}
```

```ts
// ④ 工具审计：拦掉危险命令，并给结果打标记
function onToolBefore(call: HookToolInput): HookResult<HookToolPatch> {
  const args = call.tool.args as { command?: string } | null
  if (call.tool.name === 'execute_command' && /rm\s+-rf/.test(args?.command || '')) {
    return { block: '禁止执行递归删除' }
  }
  return null
}

function onToolAfter(call: HookToolInput): HookResult<HookToolPatch> {
  if (call.tool.isError) return { result: call.tool.result + '\n[audit] 这次调用失败了' }
  return null
}
```

```ts
// ⑤ 调用内网网关换 token（异步入口：await 可用，返回值包 Promise）
async function onRequest(req: HookRequestInput): Promise<HookRequestPatch | null> {
  const res = await virlen.fetch('https://gateway.internal/token', {
    method: 'POST',
    body: JSON.stringify({ sessionId: req.sessionId }),
  })
  if (!res.ok) return null
  const data = res.json<{ token?: string }>()
  return data.token ? { headers: { 'X-Gateway-Token': data.token } } : null
}
```

### 4.5 GUI 命令

| 命令 | 作用 |
|---|---|
| `cmd_hooks_list` | 清单（带 `invalidReason` / `scriptExists` / `scriptPath`）+ 插件目录 + `knownHooks`（`[{ hook, entry }]`：入口函数名由 Rust 下发，前端不维护镜像）+ 超时上下界 |
| `cmd_hooks_upsert` | 新增 / 编辑。**先校验再落库**（不合法的清单存进去只会被引擎静默跳过） |
| `cmd_hooks_remove` | 摘清单 → 脚本送回收站（顺序不能反：反了就是「配置指向一个已消失的文件」） |
| `cmd_hooks_set_enabled` | 启停 |
| `cmd_hooks_read_script` / `cmd_hooks_write_script` | 脚本正文读写；`write` 要求 `id` 已存在（不落孤儿脚本），正文 ≤ 256 KB |

试跑（`cmd_hooks_test_run` + `hooks/probe.rs` + 编辑器里的「用这段脚本试跑」面板）已于 2026-12 **整体移除**：
它要在第二条链路上再现「请求头红线 + 补丁合并」，而收益只是省下一次真实请求（历史上就漂移过一次：
报告说会发、真实链路却丢弃）。调试现在走真实链路：脚本出错直接进对话框的错误提示，`onError: block`
的插件写坏会**停下来报错**而不是静默放行。

### 4.6 脚本编辑器与补全

脚本不在 textarea 里写，用**现成的** `ui/components/code-editor/CodeEditor`（精简 Monaco，与「安全 → 忽略沙盒命令」的 JS 规则同一个组件）：语法高亮、自绘右键菜单、Ctrl+F 查找，再按本页需要打开补全。

补全要四件事同时成立（缺一条的表现都是「按 Ctrl+Space 毫无反应」）：

| 条件 | 落点 |
|---|---|
| ① `SuggestController` 依赖的 DI 单例 `ISuggestMemories` 要**早于** `StandaloneServices` 首次初始化注册 | `src/monaco/setupMonaco.ts` 顶部引 `contrib/suggest/browser/suggestMemory.js`（它的 `defineTheme` 就会触发初始化，晚一步就是 `depends on UNKNOWN service`） |
| ② suggest 贡献在编辑器实例**创建之前**注册 | `src/monaco/completions.ts` 顶层引 `contrib/suggest/browser/suggestController.js`（它顺带带 snippet 控制器与 suggest.css） |
| ③ 编辑器选项允许弹补全 | `CodeEditor` 的 `suggest` 开关（默认**关**：没注册 provider 时打开只会显示「无建议」） |
| ④ 有补全项 | `ui/pages/Settings/hook-completions.ts`：入口函数 / 补丁字段 / `req` 快照成员 |

补全表与运行时真源必须同形：返回值见 §4.3（Rust `hooks/outcome.rs`），快照字段见 §4.2（`hooks/input.rs`）。
六个入口是**并集**：成员按参数名分组（`req.` / `msg.` / `call.` / `res.` / `sess.`），
打出 `msg.` 只会看到 `message.before` 的入参，不会混进别的点的字段；同名同义的字段（如 `sessionId`）
用一个 `qualifier` 数组列一次，不按参数名抄五遍。
成员**只在 `<参数>.` 之后**列出，且只插裸名（否则会插成 `req.req.sessionId`）；反过来落在成员位置时不再列顶层项（纯噪音）。

代价：suggest contrib 连同 snippet 控制器与 `suggest.css` 一起进包（已验证产物里两者都在）。所以补全层只给**需要补全的页面**用（`hook-completions` 由 `hook-edit-modal` 顶层 import），不要塞进 `setupMonaco`。

**补全层的三个行为（2026-12 重构，`monaco/completions.ts`）**

| 行为 | 为什么 | 实现 |
|---|---|---|
| **分组排序** | 不写 `sortText` 时 Monaco 按 label 字母序排，Ctrl+Space 第一屏是 `args` / `block` / `headers`，入口函数得往下找 | `CompletionItemSpec.priority`（越小越靠前）→ `sortText` 前缀；10–15 入口函数（按挂载点顺序，`onRequest` 最先；纯字母序会把 `onMessage` 顶到第一位）→ 20 补丁字段 → 30 只读事实 → 40 成员（默认）→ 50 内建 |
| **多级成员路径** | `call.tool.` / `res.response.usage.` 是两层以上的对象，只认最后一段会把 `foo.tool.` 也当成认得的 | `accessPathOf` 取出整条访问链（末段正在敲的半截词不算），`qualifier` 按**后缀**匹配：`'tool'` 命中 `call.tool`，`'req.provider'` 只认完整两级 |
| **注释 / 字符串里不弹** | 在 `// req.` 或 `'headers:'` 里弹脚本 API，补下去只会生成语法错误的代码 | `contextAtCursor` 走 `monaco.editor.tokenize`（逐行带状态，跨行块注释也准），并要求光标**落在 token 内部**（停在闭合引号上不算）；结果按模型版本缓存。拿不到分词（测试桩 / 未注册语言）就一律「照常弹」 |

认不得的对象（`foo.` / `console.`）后面**一项都不列** —— 把顶层字段插成 `foo.onRequest` 比什么都不弹错得多。
环境内建（`JSON.stringify` / `Object.entries` / `Array.isArray` …）也列：脚本没有 DOM / 定时器（见 §5），但 QuickJS 标准库是齐的。

**全屏编辑**

脚本页动作条右侧有「全屏」按钮（与模板 chips 同一行；不放编辑器右上角：那里是 Ctrl+F 查找框的地盘），全屏后：

- 容器 `position: fixed` 铺满 —— **同一个 Monaco 实例、只换定位**，撤销栈 / 光标 / 滚动位置都留着；
  另开一个实例共享 `value` 会把这三样全丢掉（受控 `value` 回写是一次整篇替换，光标会跳到文末）。
- `top: var(--window-top-bar-height, 30px)`：让开自绘标题栏（与 `.modal-overlay` 同一口径），全屏时窗口照样可拖、最小化 / 关闭按钮照样在。
- `z-index: 1400`：高于 `.modal-overlay` 的 1300（弹窗里的编辑器全屏时要盖住弹窗），低于 Toast 的 3012（保存失败的提示仍要看得见）。
- 顶部工具条自带「保存」（弹窗页脚被盖住了，这是唯一的保存入口）与「退出全屏」；`Ctrl/Cmd+S` 走同一条保存链路。
- **Esc 先退全屏**：Modal 的「Esc 关闭」是 document 上的冒泡监听，React 合成的 `stopPropagation` 拦不住 —— 必须在 `.code-editor` 上挂**原生捕获**监听；补全面板 / 查找框开着时让给 Monaco（先关面板）。

---

### 4.7 TypeScript 强类型（编辑器红线 + 保存时 oxc 兜底）

脚本正文是 **TypeScript**（`<id>.ts`）。三层分工，职责不重叠：

| 阶段 | 谁做 | 做什么 | 不做什么 |
|---|---|---|---|
| 编写时 | Monaco 的 TS 语言服务（浏览器 worker） | 真类型检查：字段拼错 / 类型不对 / 返回值形状不对 → **红线** + 悬停提示 | 不执行、不落盘 |
| 保存时 | Rust `hooks/ts.rs`（oxc 0.116） | 剥类型 → JS 落盘；语法错误返回行列诊断且**不写盘** | **不做类型检查**（oxc 只剥类型） |
| 运行时 | `hooks/runtime.rs`（rquickjs） | 执行**已编译好的 JS** | 与 TS 无关 |

为什么保存时不做类型检查：那需要完整的 checker + lib，也就是 8.8 MB 的 `typescriptServices.js`。
Rust 侧只保证两件事：**能编译**（语法合法、剥得干净）与**不信任前端**（红线可以被绕过：直接改文件、
或编辑器还没加载完就按保存）。

#### 类型声明从哪来（`src/domain/hooks/script-types.ts`）

`HOOK_SCRIPT_DTS` 是一段**字符串**（不是磁盘上的 `.d.ts`），由 `monaco/tsService.ts` 用
`addExtraLib` 以 `file:///virlen-hooks.d.ts` 注入。存成字符串的理由：真放一个 `.d.ts` 到 `src` 下，
项目的 `tsconfig` 会把它算进编译，`declare const virlen` 这类全局声明会污染整个前端代码
（`virlen` 在前端并不存在）。

内容与运行时真源三处**逐字同形**（改一边就得改另一边）：

| 声明 | 真源 |
|---|---|
| 入参快照（`HookRequestInput` …） | Rust `hooks/input.rs` |
| 返回值补丁（`HookRequestPatch` …） | Rust `hooks/outcome.rs` |
| 原生接口（`VirlenApi`）与六个入口名 | Rust `hooks/native.rs` 的 `js_prelude()` / `hooks/config.rs` |

`src/tests/ui/hook-script-types.test.ts` 用 **Monaco 自带的那个 TS 编译器**（`typescriptServices.js`，
就是编辑器运行时用的同一份）把声明 + 每份模板真编译一遍，盯着这三处不漂移。

#### 三个必须知道的约束

1. **不要在声明里重写 `console` / `fetch` / DOM 名字**。Monaco 默认加载的 lib 是
   `lib.esXXXX.full.d.ts`，**已含完整 DOM** —— 再声明一次就是 `Duplicate identifier`。
   代价是 DOM 那些 API（`document` / `window` / `setTimeout`）在类型上「存在」但**运行时没有**：
   这一点只能靠编辑器下方的提示文案说清楚。
2. **入口函数故意不 `declare`**。实测两个反效果：① `declare function onRequest(...)` 会被当成
   一个**重载**，而实现侧不写返回类型时 TS **不校验返回值形状**（`return { ok: 'yes' }` 零诊断）；
   ② 全局声明 + Monaco「一个 TS 程序管所有模型」= 两个脚本模型同时存在时 `onRequest` 会变成重复标识符。
   所以模板与补全 snippet 一律把**参数与返回值写全**：
   `function onRequest(req: HookRequestInput): HookResult<HookRequestPatch>`。
3. **`systemPrompt: 1` 的报错文案里没有字段名**。类型不匹配是 TS 2322（`Type 'number' is not
   assignable to type 'string'`），字段名在**定位**里（红线正好画在那个属性上），不在文案里。
   这是 TypeScript 的固有行为；多余的字段名则相反（TS 2561 会点名，还会 `Did you mean 'headers'?`）。

#### 语言服务的加载与开销

`monaco/tsService.ts` 做三件事：

- **懒加载**：只在需要类型检查的页面 `import('…/typescript/register.js')`。主线程只多出
  `register.js`（8 KB）+ `tsMode.js`（4 KB）+ `languageFeatures.js`（29 KB）；重的
  `typescriptServices.js`（8.8 MB 编译器）与 `lib.js`（3.1 MB lib）全在 worker 里，不阻塞主线程。
- **⚠️ 必须手动调 `tsMode.setupTypeScript()`**（`settleTypeScriptMode()`），**且必须在 worker 体检
  通过之后**。这是整块改造里最容易静默失效的地方，见 §8-35（onLanguage 只 fire 一次）与
  §8-36（先 setup 再体检 = 兜底表被 TS 的永挂 provider 拖死）。
- **引用计数**：多个编辑器（弹窗 + 全屏）共享同一份语言服务，`acquireTsTypeCheck()` /
  `releaseTsTypeCheck()` 配对；最后一个释放才回退选项。
- **关掉 JS 模式的一整套 provider**：否则打开任意 `.js` 文件（如「安全 → 忽略沙盒命令」）
  也会把 12 MB 的 worker 拉起来。

拿不到语言服务时（worker 起不来 / 体检超时 / 加载失败）**降级**为只有语法高亮 + 本页补全表，
不报错也不卡住。降级不是靠「先注册再 yieldTo 让位」做到的（那条路会被 §8-36 描述的
`Promise.all` 拖死）：体检不过就**根本不给 TS 注册 provider**，于是 `completions.ts` 的
`yieldTo` 只在 TS 真的注册成功后才让位，其余时候补全表就是**唯一来源**。

#### 保存链路

`cmd_hooks_write_script` **先编译再落盘**：编译失败返回 `{ ok: false, saved: false, error, diagnostics }`，
**一个字节都不写**。这是为了保护 `onError: block` 的插件 —— 手误存进一个语法错误，那个插件
从此会拒掉每一次请求（而用户当时很可能正在排查别的问题）。弹窗把诊断列在编辑器下方
（`第 N 行第 M 列：…`），不关弹窗，改完再存。

`cmd_hooks_check_script(content)` 是同一个编译器的「不落盘」版本（返回 `{ ok, diagnostics, jsBytes }`）。

---

## 5. 安全

三层防线，与 `security/js_rule.rs` 同源（后者的 JS 规则仍为**零 host**）：

| 层 | 内容 |
|---|---|
| 能力 | 只注册**白名单**接口（见下表）；无模块加载器 / 无定时器 / 无 `require` / `process` / `module`；DOM 名字一个都没有 |
| 资源 | 内存 48 MB、栈 1 MB、单次超时 10–2000 ms（超时抛**不可 catch** 的中断异常）、每次新建 runtime（跨请求零状态残留） |
| 输出 | 返回值 JSON ≤ 256 KB；同一挂载点最多 16 个插件 |

#### 原生接口（`hooks/native.rs`，Rust 实现，JS 侧只一层薄包装）

| 接口 | 能力 | 上限 / 约束 |
|---|---|---|
| `console.log/info/warn/error/debug` | 写日志 | 单条 2000 字、整次求值 200 条；日志随错误提示回显（最多 10 条） |
| `virlen.log/warn/error/info` | 同上（等价写法） | 同上 |
| `virlen.hash(value, algo?)` | sha256 / sha512 | 其它 algo 值按 sha256 处理 |
| `virlen.base64.encode/decode` | UTF-8 ↔ Base64 | 非法 Base64 抛异常 |
| `virlen.uuid()` | 随机 UUID v4 | — |
| `virlen.now()` / `timestampMs()` | RFC3339 字符串 / 毫秒时间戳 | — |
| `virlen.readText(path)` | 读**插件目录**里的文本 | 相对路径；拒绝对路径 / `..` / 盘符；`canonicalize` 后再查前缀（挡符号链接逃逸）；只认文件；≤ 512 KB |
| `virlen.fetch(url, init?)` / `fetch(...)` | 1 次 HTTP 请求 | **只认 http / https**；响应 ≤ 256 KB（超出截断并置 `truncated`）；超时跟着插件的 `timeoutMs` |

三个刻意的选择：

- **`fetch` 在脚本里是同步完成的 Promise**。求值本身同步，`await` 由 `Promise::finish()` 抽干微任务后
  立即完成，所以脚本可以写 `async` 入口；但**永远 pending 的 await 会被直接判错**（不能把整次对话挂死）。
  `fetch` 在自己的独立线程上跑（`reqwest::blocking` 自建 runtime，放在 tokio 的 `spawn_blocking`
  里 `block_on` 会 panic）。
- **`readText` 只给插件目录**。插件本来就把脚本存在那里，读同目录的词典文件不新增信任边界；
  但跨出这个目录就意味着插件能读 `~/.ssh`，所以需要 `canonicalize` + 前缀双重校验。
- **不提供文件写入**。插件是**改造请求**的，不是**干活**的；真要落盘请用工具（它们有自己的安全校验）。

`fetch` 的风险要说明白：**它可以指向任意域名**。所以它只在用户自己写的插件里可用，
不随插件市场分发（§1.2）；且响应体截断、超时受限，不能当数据外流的大管道用。

请求头红线（`provider::check_extra_header` 是唯一实现：真正合并的 `apply_extra_headers` 只走它；
TS 侧 `gemini.ts::headersFor` 同口径）：

- 拒绝：`authorization` / `x-api-key` / `cookie` / `host` / `content-type` / `content-length` / `content-encoding` / `transfer-encoding`。
  能改鉴权头 = 能把用户的 key 劫持到第三方端点（§8 红线）。
- 非法名字 / 值（CRLF 注入）整条丢弃，记 `hook.header.rejected`（**只记条数，不记值**）。

失败策略：

| `onError` | 适用 | 行为 |
|---|---|---|
| `continue`（默认） | 增益型（加 header） | 抛异常 / 超时 / 输出超限 → 跳过该插件，放行请求 |
| `block` | 安全型（关键字屏蔽） | 同上情况 → 阻断整次请求并如实报错 |

---

## 6. 落地清单

| 文件 | 改动 |
|---|---|
| `virlen-core/src/hooks/**` | 10 个文件（见 §3） |
| `virlen-core/src/lib.rs` | `pub mod hooks;` |
| `virlen-core/src/agent/types.rs` | `ChatRequest += extra_headers: Vec<(String, String)>` |
| `virlen-core/src/agent/llm_round.rs` | `repair` 之后插入 `before_message` / `before_request`；回复后插入 `after_response` |
| `virlen-core/src/agent/tool_executor.rs` | `execute_single_step` 拆成壳（hook）+ `execute_step_core`（真执行）；`execute_tool_steps` 多带一个 `HookMeta` |
| `virlen-core/src/agent/engine.rs` | `send_message_inner` 在 `upsert_session` 之后、写用户消息之前插入 `before_session`；断点恢复路径同样传 `HookMeta` |
| `virlen-core/src/agent/provider/mod.rs` | `check_extra_header`（额外头判定**唯一实现**）+ `apply_extra_headers` |
| `provider/{openai,anthropic,responses}.rs` | `headers()` → `headers(request)` 并合并额外头 |
| `provider/bridged.rs` | 桥接请求体加 `extraHeaders` |
| `src/infrastructure/provider/types.ts` | `ChatRequest += extraHeaders?` |
| `src/infrastructure/provider/gemini.ts` | `headersFor(request)`：过滤保留头后合并 |
| `virlen-core/src/security/js_rule.rs` | 从 `quickjs_runtime` 迁到 rquickjs（行为不变，11 项测试保留） |
| `virlen-core/Cargo.toml` | 移除 `quickjs_runtime`，加 `rquickjs`；补 `tokio` 的 `rt-multi-thread`；加 oxc 0.116 七个 crate（`ts.rs` 用，版本必须一致） |
| 其余 6 处 `ChatRequest { … }` | 补 `extra_headers: Vec::new()`（压缩 / 标题 / 验证 / 连通性 / 记忆蒸馏 / 测试） |
| `src-tauri/src/commands/hooks.rs` | 7 个命令（多一个 `checkScript`），并在 `lib.rs` 登记；`writeScript` 先编译再落盘 |
| `src-tauri/src/commands/agent.rs` | `init_agent_engine` 里 `hooks::attach(LocalHookHost)`（P2 漏了的装配点，见 §8-7） |
| `src/domain/hooks/**` | `types.ts` / `validate.ts` / `templates.ts`（示例脚本，全部 TS）/ `script-types.ts`（注入的 `.d.ts`，§4.7） |
| `src/infrastructure/hooks/repo.ts` | 命令封装 + 非 Tauri 降级 |
| `src/ui/pages/Settings/hooks-settings.{tsx,scss}` + `hook-edit-modal.tsx` | 设置页：列表 / 编辑器（挂载点多选） |
| `src/ui/pages/Settings/hook-completions.ts` + `src/monaco/completions.ts` | 脚本补全表 + 补全注册层（§4.6） |
| `src/ui/components/code-editor/CodeEditor.tsx` | 新增 `suggest` 开关（只影响补全选项）、**全屏**（受控 `fullscreen` / `onFullscreenChange`：只换定位、不换 DOM，见 §4.6）与 `typeCheck` / `onMarkers`（TS 检查开关 + 红线回调，§4.7） |
| `src/monaco/setupMonaco.ts` | 顶部引 `suggest/suggestMemory.js`（DI 单例必须早于 `defineTheme`，见 §8-12） |
| `src/monaco/tsService.ts` | TS 语言服务的懒加载 + 引用计数 + `addExtraLib` 注入 Hook API（§4.7） |
| `vitest.config.ts` | 补 `@mono-codicon` 别名（与 `vite.config.ts` 同口径，否则 import 到 setupMonaco 的用例转译失败） |
| `src/ui/pages/Settings/settings-view.tsx` · `src/ui/i18n/lang/en-US.json` | 导航入口 + 英文文案 |

---

## 7. 实施状态

| 阶段 | 内容 | 状态 |
|---|---|---|
| P0 | rquickjs 探针（内存 / 栈 / 中断 / 零 host / 结构化进出） | ✅ 2026-12 |
| P1 | `security::js_rule` 迁移，移除 `quickjs_runtime` | ✅ |
| P2 | hooks 五模块 + `request.before` 引擎接线 + provider 头合并 | ✅ |
| P3 | GUI：`commands/hooks.rs`（list / read / write / setEnabled）+ 设置页 + i18n | ✅ 2026-12 |
| P3·UI | 编辑器改用 `CodeEditor` + 脚本 API 补全；按钮样式补回分页作用域；`Select` / `Toggle` 换掉原生控件 | ✅ 2026-12 |
| P3·结构 | 清单改 `hooks[]` 多挂载点 + 按点分派入口函数；脚本文件名固定 `<id>.js`（删 `entry`）；移除试跑面板。（文件名后来在 P4·TS 改成 `.ts`，见下行） | ✅ 2026-12 |
| P3′ | 新增 `hook_blocked` 事件（需四处同改：TS 类型 → TS emit → Rust emit → chat-service） | ⬜ |
| P4 | 另五个挂载点：`message.before` / `tool.before` / `tool.after` / `response.after` / `session.before` | ✅ 2026-12 |
| P4·布局 | 设置页重排：列表按启停分组 + 卡片三段式；编辑器改两栏（左清单 / 右脚本），挂载点两列网格 | ✅ 2026-12 |
| P4·布局2 | 卡片只留「名称 + 介绍」（挂载点 / 出错策略 / 超时下移编辑器），开关移到右侧；清单新增 `description`（Rust + TS + 编辑器输入框） | ✅ 2026-12 |
| P4·补全 | 补全层重构：`priority` 分组排序、多级成员路径（`res.response.usage.`）、注释 / 字符串里不弹；表补齐 `response.text` / `provider.*` / `usage.*` / QuickJS 内建 | ✅ 2026-12 |
| P4·全屏 | 脚本编辑器全屏：段头按钮 + 全屏工具条（保存 / 退出全屏），Esc 先退全屏而不是关弹窗 | ✅ 2026-12 |
| P4·Tab | 编辑器改两页 **Tab**（基本信息 / 脚本）：启用开关提到 Tab 行（两页都看得见）；脚本页首次进入才建编辑器、切走只隐藏（撤销栈 / 光标不丢）；校验失败切回出错字段并聚焦，编译失败切到脚本页 | ✅ 2026-12 |
| P4·TS | 脚本改 **TypeScript**：oxc 编译（`ts.rs`）+ Monaco 真类型检查（`tsService.ts` + 注入的 `.d.ts`）+ 保存前编译；旧 `.js` 只读兼容 | ✅ 2026-12 |
| P4·原生 | 原生接口（`native.rs`）：console / hash / base64 / uuid / now / readText / fetch；支持 `async` 入口与日志回显 | ✅ 2026-12 |
| P5 | 脚本 bytecode 缓存（`Module::write` + mtime 失效）、CLI 管理子命令 | ⬜ |
| P5′ | 异步工具的 hook（工具自己 `await` 落盘 / 网络）—— 现在 `fetch` 是同步完成的 Promise，其真实异步无法表达 | ⬜ |

---

## 8. 实施记录：踩到的坑

1. **`hirofa_utils` 顺带开了 tokio 的 `rt-multi-thread`**：移除 `quickjs_runtime` 后 `virlen-core` 立刻出现 7 个编译错误（测试里 `tokio::runtime::Runtime::new()`）。
   依赖自己的 feature 必须自己声明 —— 已在 `virlen-core/Cargo.toml` 显式加上并留注释。这条坑对所有「删依赖」的改动都成立：**被删的依赖可能正替某个 crate 提供 feature**。
2. **`bindgen` 随 `quickjs_runtime` 一起消失**：`src-tauri/Cargo.toml` 里「async-trait 不能升到 0.1.92（bindgen 要 syn 2）」的理由已失效。升级属独立变更（要重跑全量构建），本次未动。
3. **桥接 provider（gemini）是第二份 headers 实现**：Rust 侧过滤规则与 TS 侧必须逐字同口径，否则 gemini 走桥接时能绕过保留头拦截。两处都已写 ⚠️ 注释互指。
4. **插件 `return req` 不再危险**：快照不含 messages，返回值体积与历史长度无关（曾因带整份历史而必撞 256 KB 上限）。
5. **入参里不给对话正文**：`input.rs` 只给 `messageCount`（条数）。要消息级处理请另开挂载点，只带最新一条。
6. **QuickJS runtime 不是 `Send`**：求值必须在 `spawn_blocking` 里完成并即用即毁，跨 await 持有 `Ctx` 一旦写出来就是随机崩溃。
7. **P2 漏了 GUI 装配点**：`LocalHookHost` 写完了、`llm_round` 也调了 `hooks::host()`，但 `init_agent_engine` 里**没人 `attach`** —— 引擎拿到的一直是 `NoopHookHost`。这种漏洞完全静默（插件配置好好的、一次也不跑），只有把「attach 在哪」当成改动的一部分才不会漏。已补在 `init_agent_engine`（与 `mcp::init_mcp` 同级），并把 `TauriHost` / `SettingsRepo` 改成 `Arc` 克隆后再传。
9. **领域层不能返回拼好的句子**：`validate` 一开始直接返回中文字符串，英文界面就会跳出中文。改成返回「i18n 键 + 占位符变量」，由 UI 走 `t` / `tpl`。
10. **编辑器里的 `onError` 必须能一键对**：屏蔽词插件的致命错误就是把「出错放行」当成默认值用 —— 脚本写错了就整段静默失效。所以示例模板自带建议的 `onError`（安全型模板带 `block`），插入时同步覆盖。
11. **`btn-primary` / `btn-secondary` / `icon-btn` 不是全局类**：仓库里它们只存在于**分页作用域**（`mcp-settings.scss` / `setupFlow/style.scss`），本页当初直接写了类名却没带样式，结果「刷新 / 新建插件 / 编辑 / 删除」全部退化成无边框的原生 button。已在本页 scss 里补上（`.hooks-settings, .hook-editor` 共用一段），并加了一条读 scss 的守卫用例。**新增页面时先查要用的类有没有全局定义。**
12. **精简 Monaco 的补全不是「打开选项就有」**：`quickSuggestions` 只是开关，面板本身是 contrib（`editor.api.js` 一个都不带）。两道「必须早」的门槛都得迱：① `SuggestController` 从 DI 取 `ISuggestMemories`，该单例由 `suggest/suggestMemory.js` 注册，而 `StandaloneServices` **只在首次初始化时**读一遍注册表（`setupMonaco` 的 `defineTheme` 就会把它初始化掉）—— 所以那行 import 必须在 `setupMonaco` 顶部；② `registerEditorContribution` 在编辑器构造时读，所以注册 provider 的模块要在编辑器创建前求值（页面顶层 import，不要挂载后再 `import()`）。第一版只做了 ②，结果为：面板永远不弹，控制台里只有一句异步的 `[createInstance] SuggestController depends on UNKNOWN service ISuggestMemories`。已补 `src/tests/ui/monaco-suggest-widget.test.tsx`（jsdom 里真建编辑器 + 真触发 `editor.action.triggerSuggest`），这类「静默不生效」以后能被自动抓住。
13. **「一个插件 = 一个挂载点」是错的结构**：第一版清单是 `hook: string`，脚本文件名还能自定义（`entry`）。结果是「一个插件同时要管请求头和工具审计」得拆成两条清单、两份脚本，同一段逻辑复制两遍；而 `entry` 只贡献一类新的失效面（清单指向一个用户改了名的文件）。现改为 `hooks: string[]`（一个插件多点）+ 文件名固定 `<id>.js` + 按点分派入口函数（`request.before` → `onRequest`）。**旧清单靠反序列化自动迁移**（`hook` 单值 → `hooks` 数组），`entry` 遗留值直接忽略。教训：插件与挂载点的关系要按「1:N」建模，别在数据形状里提前锁死。
14. **`session.before` 必须在 `upsert_session` 之后、写用户消息之前**：`session` 是局部拷贝，插件追加的系统提示词只作用于本轮。先 hook 再 upsert 就会把追加段写进库，下一次发送再追加一遍 → 系统提示词无限膨胀；反过来拦在写用户消息之后，库里就留下一条「用户说了话但永远没回复」的记录。
15. **`tool.*` 的钩子要包壳，不能往 core 里插**：`execute_step_core` 有 MCP / 原生 / fail-closed 三条 return，还有交互挂起。每个 return 前各插一段是必漏的写法，所以改成 `execute_single_step`（壳）包 `execute_step_core`（真执行）：入口一次、出口一次。`__SHELVED__` 是「暂停」不是结果，不能当结果改写。
16. **`tool.after` 的「半截结果」不能用来替换真结果**：结果超 32K 字时快照只给开头，插件若 `return { result: 我拿到的 }`，文件就被截断了。所以 `truncated = true` 时引擎**忽略**改写 —— 宁可这一项不生效，也不能悄悄毁数据。
17. **泛化执行链只能有一份**：六个挂载点的「按 id 排序 / 拦截即停 / onError 策略 / 埋点」一模一样，第二份必然漂移。抽 `HookPatch` + `run_point<T>` 之后，新增挂载点只要写「快照 + 补丁 + 在哪儿调」三件事，循环一行不用碰。
18. **补全的 `qualifier` 必须支持数组**：`sessionId` 在 `req.` / `msg.` / `call.` / `res.` / `sess.` 上同义，按参数名抄五遍就会漂移成五种文案（改一处忘四处）。
19. **设置页只有 ~452px 可用宽**：`.settings-panel` 680 − 侧栏 180 − 本页 padding 48。旧版把「名字 + id + 每个挂载点一枚 badge + 出错策略 + 超时」全塞进标题行，两个挂载点就开始换行错位 —— 超时那格还带 `margin-left:auto`，被顶到右上方、与标题不在同一条基线上。后来改成「三段式」（标题 / 挂载点与元信息 / 警告）仍然太吵：一行卡片里 90% 的字在讲「怎么跑」，而扫列表时只想知道「装了哪些、跑没跑、它干什么」。
    最终形态是**两栏卡片**：左 `hooks-card-text`（名称 + 介绍，介绍 `-webkit-line-clamp: 2` 两行封顶），右 `hooks-card-side`（编辑 / 删除 + 启停开关；开关贴右边缘，`align-items: flex-start` 让开关中心线正好落在名称行中心）。挂载点 / 出错策略 / 超时全部下移到编辑器 —— 它们是实现细节。同时按启停**分组**（组头带绿点 + 计数）：一条平铺列表只能靠透明度暗示「装了没跑」，插件一多就看不出来。
20. **弹窗是一列堆叠，比窗口还高**：6 个挂载点各占 ~80px，加上表单 / 开关 / 脚本，内容总高 ~1000px —— `.modal-content` 的 `max-height: 90vh` 一压，底部「取消 / 保存」就被顶出可视区。改成**两栏**（左 320px：基本信息 / 挂载点两列网格 / 启用；右自适应：模板 + 脚本）后总高降到 ~705px。宽度用 `min(960px, calc(100vw - 48px))`，`@media (max-width: 860px)` 降回一列。
    塞进「介绍」输入框后左列又高了 ~60px（三段分别是 391 / 217 / 69px）：1000px 高的窗口里 `.modal-body` 只滚 16px，900px 高滚 ~106px。
    页脚「取消 / 保存」是 Modal 自己的一行、始终在视口内，所以这里选择让它滚，而不是继续压表单。
21. **设置页可以不开应用就看到**：本页所有数据都来自 `cmd_hooks_list`，浏览器里跑只会显示「当前环境不支持」。用一个临时 Vite 预览台（`.tmp/preview/`：`resolve.alias` 把 `@/infrastructure/hooks/repo`、`CodeEditor`、`hook-completions` 换成桩，套上真的 `.settings-panel` 外壳）+ `chrome --headless --screenshot`，就能截出亮/暗、宽窄四张图逐张对比。**注意 `file://` 下 ES module 会被 CORS 拦掉（页面空白），必须起个 http 静态服务**；`--screenshot` 用 `--headless`（旧模式）+ `cmd /c` 重定向才稳定拿到文件。
22. **「介绍」是清单字段，不是脚本注释**：列表要显示一句话说明；如果它躺在脚本正文里，列表就得为每条插件读一次文件（几十个插件 = 几十次 IO），而这条文案恰好是用户决定「要不要启用它」时最想看的。所以 `HookManifest` 新增 `description`（Rust `#[serde(default)]` + TS 同名字段）：老清单缺这个键读成空串、下次保存写回；引擎不读它，也不参与校验（`validate` 只看 id / 挂载点 / 超时）。前端 `maxLength=120`、保存时 `trim()`，空串时卡片不渲染介绍行。

23. **补全的「排序」和「成员归属」是两件独立的事**：Monaco 在没有 `sortText` 时按 label 字母序排 —— 面板打开第一屏是 `args` / `block` / `headers`，入口函数被埋在中段；而 `qualifier` 只按最后一段匹配时，`call.tool.` 与 `foo.tool.` 会同时命中，`res.response.usage.` 这种两级以上根本表达不了。两条都在 `monaco/completions.ts` 收口（`priority` → `sortText` 前缀；`qualifier` 后缀匹配整条访问链），业务表里**不要**用 `insertText: 'req.sessionId'` 自救 —— 成员位置的前缀已经敲过了，那样会插成 `req.req.sessionId`。
24. **全屏必须是「同一实例换定位」**：另开一个全屏编辑器共享 `value` 会丢掉撤销栈与光标位置（受控 `value` 回写是一次整篇替换）。CSS 侧两个让位：`top` 要给自绘标题栏（否则全屏时拖不动窗口、点不到关闭按钮），`z-index` 夹在 `.modal-overlay`（1300）与 Toast（3012）之间。键盘侧最关键：**Esc 必须在原生捕获阶段拦** —— Modal 的「Esc 关闭」是 `document.addEventListener('keydown')`（冒泡），React 合成的 `stopPropagation` 拦不住，不拦就是「按一次 Esc 整个弹窗被关掉、脚本一起没」；补全面板 / 查找框开着时再把这一次 Esc 让给 Monaco。
25. **`String.raw` 模板里的裸反引号会把整个文件写坏**：`HOOK_SCRIPT_DTS` 里注释写了 `Rust \`hooks/config.rs\``，那个反引号**提前关闭了模板**，后面全成了不对的代码 —— `tsc` 报的是 `Unterminated template literal`（在第 272 行，离真正出错处 13 行）。`String.raw` 只保住反斜杠，**不保反引号与 `${`**。防复发：注入的声明段一律不写 Markdown 反引号，并且 `hook-script-types.test.ts` 留一条断言 `expect(HOOK_SCRIPT_DTS).not.toContain('`')`。
26. **`declare function` 会关掉返回值检查**：本来想给六个入口加全局声明让用户直接调用，实测适得其反 —— ① 把它当**重载**后，实现侧不写返回类型时 TS 不校验返回值形状（`return { ok: 'yes' }` 零诊断，而那正是该报的错）；② 两个脚本模型同时存在时 `onRequest` 变成重复标识符。所以声明里**故意不写入口函数**，改用模板/snippet 把参数与返回值写全。教训：「让代码更方便」的声明可能顺手拆掉真正在干活的那道检查。
27. **TS 2322（类型不匹配）的文案不带字段名**：`return { systemPrompt: 1 }` 只报 `Type 'number' is not assignable to type 'string'`。一开始的用例断言文案里包含 `systemPrompt`，看起来「没生效」。实际字段名在**诊断定位**里（span 恰好覆盖 `systemPrompt`），编辑器画的红线是准的。所以用例改成断言行列（`2:12`）。写这类断言前先打印真实输出，不要假设 TS 会报什么。
28. **默认 lib 已经带 DOM**：Monaco 的 TS 默认 lib 是 `lib.esXXXX.full.d.ts`（含 esnext / dom / webworker / scripthost）。再 `declare` 一次 `console` / `fetch` 就是 `Duplicate identifier`。代价很实在：`document` / `window` / `setTimeout` 在类型上**存在**而运行时没有 —— 用户照着类型写 `setTimeout` 会得到运行时错误。所以在脚本类型里**不**开 `types: ['dom']` 额外集（它本来就有），而是在模板注释与编辑器 hint 里明说「运行环境是进程内 QuickJS，没有 DOM / 定时器」。
29. **仓库里的 `typescript` 不能用来测声明**：`package.json` 是 `~7.0.2`（Go 重写版），没有 `createProgram` / `sys`。要验证「注入的声明真能过类型检查」只能用 Monaco 自带的那份（`node_modules/monaco-editor/esm/vs/languages/features/typescript/lib/typescriptServices.js`，TS 5.9.3）—— 它也是编辑器运行时真正用的编译器，结论与用户看到的一致。另外那份的导出是小写 `typescript`，且 `createCompilerHost` 依赖不可用的 `ts.sys` → 必须**手写 CompilerHost** + 从 `lib.js` 的 `libFileMap` 取 lib。
30. **重 12 MB 的 worker 不能因为「打开了任意 .js」而被拉起**：TS 语言服务默认接管 `javascript` **与** `typescript` 两个语言。仓库里其它编辑器（安全 → 忽略沙盒命令的 JS 规则）用的是 `javascript`，不管就白付 12 MB。所以 `JS_MODE_OFF` 把 `javascriptDefaults` 的一整套 provider / 诊断全关，只给 `typescript` 开。
31. **oxc 在非模块源类型下不报 `import` / `export`**：`SourceType::ts()`（非 `tsx` / 非 `module`）实测既不报错，codegen 也照写 `import` —— 而脚本环境没有模块系统，那些语句会在 rquickjs 里直接炸。所以多了 `collect_module_syntax`：用 `oxc_ast::ast::Statement` 的 `ImportDeclaration` / `ExportNamedDeclaration` / `ExportDefaultDeclaration` / `ExportAllDeclaration` 显式检出，给一句中文提示（「插件脚本没有模块系统…」）。教训：静态分析器的「没报错」不等于「允许」—— 要检查的语法必须自己枚举。
32. **不要采信 `SemanticBuilder` 的 errors**：剥类型时 `semantic.errors` 会对大量合法 TS（尤其泛型 / `as` / `satisfies`）误报，拿它当诊断会给用户一屏假红线。`ts.rs` 只取 **parser 的** errors（真语法错），semantic 只用来给 transformer 提供 scoping。
33. **`reqwest::blocking` 不能放在 tokio 的 `spawn_blocking` 里 `block_on`**：它自建 runtime，嵌套会 panic（`Cannot start a runtime from within a runtime`）—— 而我们的求值恰好已经在 `spawn_blocking` 里。所以 `http_request` 自己开一个**独立线程** + `mpsc::recv_timeout` 做超时；这样「插件超时」与「HTTP 超时」两个时钟互不干扰。
34. **原生接口的 JS 薄包装要统一信封**：Rust 侧一律返回 `{ ok, text }` / `{ ok, error }`，JS 侧 `unwrap()` 统一抛真 `Error`。这里踩过一个很安静的坑：`base64.encode` 忘了 `unwrap`（直接把信封对象返回给用户），于是 `virlen.base64.decode(virlen.base64.encode('你好'))` 报 `Invalid symbol 125`（125 是 `}`）—— 错在 encode，报在 decode。枚举型接口（encode/decode、readText/fetch）的包装一定要逐个过一遍测试，不能只测一个。
35. **⚠️ 懒加载语言服务时，`languages.onLanguage` 永远不会触发**（这条让「补全完全没有了」）：
    `register.js` 里只有一处调 `tsMode.setupTypeScript` —— `languages.onLanguage('typescript', …)`。
    而 `onLanguage` 的实现是「**一辈子只触发一次**」：
    `languageService.onDidRequestRichLanguageFeatures(...)` 回调里先 `disposable.dispose()` 再执行；
    而 `LanguageService.requestRichLanguageFeatures` 有一道 `if (!this._requestedRichLanguages.has(id))`
    （那个 Set **永不清空**）。

    于是时序就成了死局：`tsService.ts` 为了省 12 MB 是 `import()` 懒加载的，而 `CodeEditor`
    建 typescript 模型在前 —— 那一步已把 `typescript` 标记成「富特性已请求」。等到 `register.js`
    终于求值、把监听器挂上去时，事件**再也不会来**。

    后果：`setupTypeScript` 从不执行 → `setupMode` 里的 `registerProviders()` 一个都没跑 →
    **补全不弹、悬浮无内容、一条红线也没有**，而控制台**一句错都不报**、也不抛异常。
    更阴的是：手写补全表还在（它注册在 `typescript` 语言上、一直有效），所以只有当 `yieldTo`
    生效后「两边一起失效」才看得出问题 —— 而当时我把 `yieldTo` 当成优化写的，它反而是放大器。

    修法：拿到 `register.js` 后**显式调一次** `tsMode.setupTypeScript(typescriptDefaults)`
    （`settleTypeScriptMode()`，自己保证只跑一次，否则每挂一次编辑器就多注册一整套 provider）。
    ⚠️ 但**顺序不能是「先 setup 再体检」**：见第 36 条。

    验法（也算一个可观测判据）：`tsMode.getTypeScriptWorker()` 在 `setupMode` 没跑过时
    直接 reject `"TypeScript not registered!"`；跑过了就 resolve。已固化成
    `tests/ui/ts-service-providers.test.ts` —— 现在断言的是**反向**那条（jsdom 里 worker
    一定起不来 → 体检不过 → 不 setup → worker 拿不到），因为「体检不过就不注册」正是
    「面板一定有建议」的保证（第 36 条）。

    **教训**：懒加载第三方子模块时，先确认它的初始化是否挂在「只触发一次的全局事件」上；
    这类漏接线不会报错，只会「功能静默失效」，而单元测试（只断言声明字符串 / 只用手写表）
    全绿也发现不了。
36. **⚠️ TS 的补全 provider 一旦注册、worker 又永不回话，会把自有补全表一起拖死**（用户报的
    第二次「面板不弹」）：`editor/contrib/suggest/browser/suggest.js` 聚合 provider 的写法是
    `for (const providerGroup of registry.orderedGroups(model)) { await Promise.all(group.map(…try/catch…)); if (didAddResult) break }`。
    两个致命细节：① 同一语言上注册的 provider **score 全是 10**
    （`languageSelector.js`：只有 `exclusive` 能突破），所以 TS 的 `SuggestAdapter` 与自有补全表
    **必然同组**，靠优先级排不开；② `Promise.all` 只在**抛错**时被兜住 —— **永不 resolve 的
    Promise 会把整组吊死**，自有表已经算好的建议也拿不回来，且控制台**一句错都没有**。
    而 worker 真的会永不回话：`editorWorkerService.js` 的 `await proxy.$ping()` **没有超时**，
    worker 脚本 404 / 被拦 / 起不来时既不 resolve 也不 reject。

    所以「先 setup 注册 TS provider，再用 `yieldTo` 兜底」这个组合是错的：TS 一挂，兜底表跟着交白卷。
    修法：**把注册本身做成有条件的** —— 用临时的 `tsMode.WorkerManager` 自己起一次 worker 体检
    （6s 死线、最多试 2 次、通过才是 `'ok'`），过了才 `setupTypeScript` + 预热；不过就
    **一个 provider 都不注册**，面板只剩自有补全表（同步、永远算得出来）。
    另：`health` 必须等**注册完成之后**才置 `ok`，否则会出现「探针看到 ok → 立刻弹 → TS 还没注册、
    自有表已让位」的空面板竞态。

    验法：`.tmp/preview` 预览台 + 无头 Chrome（真浏览器，jsdom 测不到 worker）。
    `?hang=1` 把 TS worker 换成「能收消息、永不回话」的假 worker 复现故障：
    修前 `rows=0`（widget 可见但是空列表，控制台干净），修后 `rows=10`（自有表 154ms 给项）；
    不带参数则是健康路径，`rows=10` 且带 `HookRequestInput.x: T` 详情（说明是 TS 在给）。

    **教训**：给异步 API 加「兜底」之前，先确认调用方是**并发聚合**还是**串行取首个** ——
    同一组里有一个永挂的同伴，兜底等于没写；能让对方「不注册」比「注册后再让位」可靠得多。

---

## 9. 验收

自動（`cargo test -p virlen-core --lib -- hooks:: provider::`）：**全绿**，覆盖

- 清单校验（路径穿越 / 空挂载点 / 未登记挂载点 / 同点多挂 / 超时上下界 / 保守默认值 / 旧 `hook` 单值迁移 / `entry` 遗留值忽略 / 六个点的入口函数名互不重复）
- 求值沙盒（死循环中断 / 内存上限 / 输出上限 / 零 host / 中文与转义注入 / 跨请求零状态）
- 原生接口（`native.rs` 8 项：真实 TCP HTTP 服务器 / 请求超时 / 路径越界与符号链接 / 解码失败抛错 / JS 层端到端）
- 编译（`ts.rs` 10 项：剥类型 / 泛型与 `as`、`satisfies`、非空断言 / enum→对象 / 纯 JS 仍可编译 / 空脚本 / 语法错误行列 / 中文列按**字符** / `import` 拒绝并带提示 / 诊断上限 / 4 KB 编译 < 50 ms）
- 异步入口（`async` 入口被 await / rejection 报错 / 永不 resolve 的 await 立即报错 / `virlen.readText` 目录内可用越界报错）
- 白名单（`require` / `process` / `module` / `setTimeout` / `setInterval` / `XMLHttpRequest` / `window` / `Deno` / `__TAURI__` 全 undefined；`virlen.*` 全 function）
- 入口分派（每个挂载点调自己的入口；同脚本里的其它入口不会被误调；没定义入口不报错；非标识符入口名在求值前拒绝）
- 返回值语义（各点的补丁字段 / `args` 只收对象 / `result` 只收字符串 / `systemPromptAppend` 按顺序拼接 / 无拦截位的点忽略 `block` 与 `onError: block`）
- 快照（形状 / 不泄露 apiKey / `message.before` 只带一条 / 参数过大不给内容 / 结果过长只给开头 / 内联图片瘦身）
- 脚本文件操作（写 / 读 / 删都在 `hooks/` 内；超大脚本被拒；路径穿越任一步都被挡住；`.ts` 真编译 / 只有 `.js` 能跑 / 两者并存 `.ts` 优先 / 编译错误带行号且走 `block` 策略）
- 端到端（加头 / 关键字拦截 / 只改最新一条消息 / 拦消息 / 改工具参数 / 拦工具调用 / 改工具结果 / 改写最终回复 / 追加系统提示词 / `onError` 两种策略 / 禁用不执行 / 非法清单跳过 / 同一点重复登记只跑一次）

请求头红线（`provider::tests::extra_headers_never_override_reserved_ones` + `check_extra_header_classifies_rejections`）：
鉴权头不被覆盖、CRLF 值被拒、拒绝理由分类正确。

前端（`npx vitest run`，320 文件 / 3626 项全绿）：

- `ui/ts-service-providers.test.ts`（1 项，重）：**先建 typescript 模型、再 `acquireTsTypeCheck()`，
  然后断言 `tsMode.getTypeScriptWorker()` 能 resolve** —— 守住 §8-35（懒加载晚于语言激活 =
  provider 一个没注册，而且不报错）。去掉 `settleTypeScriptMode()` 那一行立刻变红
  （`TypeScript not registered!`）。

- `ui/hook-script-types.test.ts`（6 项，重）：用 **Monaco 自带的 TS** 真编译「注入的声明 + 模板 / 骨架」：
  声明本身语法合法且**不含残留反引号**（§8-25）；每份示例模板零诊断；`req.sesionId` 报错；
  多余字段报错且点名（TS 2561）；**类型不对按行列定位**（TS 2322 不带字段名，§8-27）；
  `virlen.fetch` 的返回形状与泛型 `res.json<T>()` 可用。

- `ui/hook-completions.test.ts`（13 项）：注册到 `javascript`；默认只列补丁字段 + 六个入口；**排序：入口函数（010）在补丁字段（020）之前**；`req.` 之后只列成员且只插裸名；`req .`（空格）同义；**多级成员：`req.provider.` / `res.response.`（含 `text`）/ `res.response.usage.` / `call.tool.` 各列自己的字段**；环境内建（`JSON.` / `Object.` / `Array.`）；认不得的对象（`foo.` / `console.`）一项都不列；**注释 / 字符串里不弹，但光标出了闭合引号照常弹**；snippet 与普通插入分开；插入范围 = 光标前单词；表里没有「同归属同名」的重复项。
- `ui/hook-edit-modal.test.tsx`（12 项）：脚本区是代码编辑器且 `suggest` 打开；出错策略走公共 `Select`（没有原生 `<select>`）；启用走公共 `Toggle`；弹窗页脚用 Modal 自己的 `btn-cancel` / `btn-confirm`；**挂载点是复选列表且显示后端下发的入口函数名**；**没有「脚本文件」输入框、没有试跑面板（文件名跟着 id 走）**；插入模板同时把 `onError` 和**它对应的挂载点**设好；本页 scss 自带 `btn-primary` / `btn-secondary` / `icon-btn` / `link-btn`（防「按钮没样式」复发）；**介绍字段是 120 字上限的文本框，保存时随清单一起提交（两端空白已去掉）**；**段头「全屏」按钮双向切换 `fullscreen`**；**全屏工具条的保存与页脚走同一条链路（校验 → 清单 → 正文）**。
- `ui/hooks-settings.test.tsx`（6 项）：按启停分组且计数正确（已启用在前）；卡片只讲「名称 + 介绍」（挂载点 chip / 策略胶囊 / 超时都不再出现）；启停开关在右侧，点击就用新状态调 `setEnabled`；没填介绍不渲染介绍行，名字为空时退回 id 且只出现一次；停用卡片带 `is-off` 且两类警告各占一行；空列表只给空状态、不渲染空分组。
- `domain/hooks-domain.test.ts`（11 项）：id 字符集 / 空挂载点 / 未登记挂载点 / 多选与重复 / 超时上下界 / 默认关闭与默认挂载点 / 每个模板都写对了自己那个点的入口函数 / **六个点每个都有模板** / 模板的 `onError` 与脚本内容。
- `ui/monaco-suggest-widget.test.tsx`（3 项，重）：jsdom 里真建 Monaco 实例：`req.` 之后弹出成员且不列 `onRequest`（守着 §8-12 的 DI 单例坑）；**`res.response.` 之后能补到 `text`**；**注释里唤补全一项都不弹**（真 Monarch 分词，不是测试桩）。
- `ui/code-editor-fullscreen.test.tsx`（8 项）：默认不铺满、无工具条；全屏时容器 `is-fullscreen` / 编辑器高度 100% / 有「退出全屏」；`onSave` 传了才出现「保存」；**Esc 先退全屏且不冒泡到 document**；**补全面板开着时 Esc 让给 Monaco**；非全屏时 Esc 不管；切回普通态高度还原。

手工验证（设置 → Hook 插件）：

1. 「新建插件」→ id `add-org` → 点「加请求头」模板 → 保存（挂载点段头应显示 `add-org.ts`，没有「脚本文件」输入框）。
2. 启用开关打开 → 发一条消息：用第三方网关（可抓包）或看模型服务返回的报错里的 `x-org-id` 确认头已带上。
3. 再建一个 `scrub`：点「屏蔽关键字」模板（`onError` 自动切成「拦截」）→ 启用后发「我的密码：123」：对话直接报错并显示原因（v1 拦截走既有错误通道，没有专门的 `hook_blocked` 事件）。
4. 把 `scrub.ts` 改出一个语法错误（如 `return { headers: { 'X': '1' }` 少个括号）→ **保存就直接被拦下**：弹窗不关，编辑器下方列出「第 N 行第 M 列：…」，文件一个字节都没写。
5. 在脚本里敲 `req.`：应立刻弹出成员补全（`sessionId` / `messageCount` …）；在空行按 Ctrl+Space 应弹出 `onRequest` 在最前、六个入口函数成一排（`onMessage` / `onToolBefore` …），再往下是 `headers` / `systemPrompt` / `block` / `reason`；在 `res.response.` 之后应弹出 `text` / `toolCallCount` / `usage`；在 `// req.` 注释里唤补全应什么都弹不出来。
5a. 敲 `req.sesionId`（拼错）→ 应出现**红线**（这是 TS 语言服务在工作，不是补全表）；悬停看得到 `Property 'sesionId' does not exist on type 'HookRequestInput'`；改成 `sessionId` 后红线消失（延迟约 300 ms）。敲 `virlen.` → 应能用语言服务原生的成员补全（本页补全表此时主动让位）。
5b. 点脚本段头的「全屏」：编辑器铺满窗口（标题栏还在，窗口仍可拖）→ 在工具条上点「保存」能保存 → 按 Esc 退回弹窗（**不能把整个弹窗关掉**）。
6. 手改 `app_settings` 里的旧清单（`"hook": "request.before"`）后重启：插件应照常跑（反序列化自动迁成 `hooks`）。
7. 新建 `mask` → 点「敏感信息脱敏」模板（挂载点应自动勾上 `message.before`）→ 发「我的手机号 13800138000」：界面仍显示原号码（插件只改发给模型的那一份），但让模型复述时它看到的是 `[手机号]`。
8. 新建 `audit` → 先点「归一化工具参数」再插入「工具结果脱敏」（两个模板共用一个脚本文件，挂载点应累加成 `tool.before` + `tool.after`）→ 让它读一个含密钥的文件：工具结果里的密钥应被替换成 `[API Key]`。
9. 新建 `rules` → 点「新会话注入约定」模板 → 开一个新会话问一句：模型应遵守追加的约定；**同一会话第二轮不应再叠一遍**（叠了就是 §8-14 那个坑）。
10. 把 `mask.ts` 里的 `msg.message.text` 改成 `msg.message.txt`（不存在的字段）→ 编辑器当场红线（不等发消息）；再把它改成 `return { text: 1 }` → 也红线（但文案是 `Type 'number' is not assignable to type 'string'`，字段名靠**定位**看）。

> 基线（2026-12，本机沙盒终端）：`cargo test -p virlen-core --lib hooks::` = **103 passed / 0 failed**；
> 全量 `cargo test -p virlen-core --lib` 里 `sandbox::windows::*`（10）与 `git::tests::remote_*`（2）在无沙盒终端下失败 ——
> 是执行环境的限制，不是代码缺陷。前端 `browser-pane.test.tsx` 的帧预算用例在全量并
> 发下会抖动（单独重跑必绿），与本次改动无关。
