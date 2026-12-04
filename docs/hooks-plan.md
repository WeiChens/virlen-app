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
| 脚本文件 | 固定 `<data_dir>/hooks/<id>.js`（文件名只由 id 推导；`entry` 字段已移除） |
| 挂载点 | `hooks[]` 数组：一个插件可挂多个点；已登记六个（`request.before` / `message.before` / `tool.before` / `tool.after` / `response.after` / `session.before`），点 → 入口函数见 §4.3 |
| 执行模型 | 每次求值**新建 runtime**（内存 48 MB / 栈 1 MB / 超时由清单定 10–2000 ms / 零 host 函数），整条链在 `spawn_blocking` 里跑 |
| 失败语义 | 每个插件声明 `onError: continue \| block`，默认 `continue`；安全型插件必须用 `block` |
| 状态 | **P1–P4 已落地**（引擎接线 + 六个模块 + 设置页 + 六个挂载点）；`hook_blocked` 事件与 bytecode 缓存未做（见 §7） |

---

## 1. 范围

### 1.1 v1 做

1. `request.before`：注入/覆盖额外请求头（保留头除外）、替换系统提示词、整体拦截。
2. `message.before`：**只处理最新一条**消息（脱敏 / 改写 / 拦截）。
3. `tool.before` / `tool.after`：工具参数可改可拦；工具结果可改写（超长时只读不写）。
4. `response.after`：本轮最终回复可改写（无拦截语义）。
5. `session.before`：一轮对话开始前拦截，或给本轮追加系统提示词。
6. 清单校验：id 即文件名（挡路径穿越）、`hooks` 数组至少一项且每项都有登记的入口函数、超时上下界。
7. 安全沙盒：零 host 能力、资源上限、输出上限 256 KB、死循环可中断。
8. 出错策略三分：`continue`（放行）/ `block`（阻断），逐插件可配（无拦截语义的点自动忽略 `block`）。
9. 观测：`hook.run`（id / hook / status / duration_ms）、`hook.blocked`、`hook.load.fail`、`hook.header.rejected` 埋点。
10. CLI 同源：hook 收口在 core（`llm_round` / `tool_executor` / `engine::send_message`），`virlen-cli` 自动获得同一行为。

### 1.2 v1 不做

| 不做 | 原因 |
|---|---|
| `hook_blocked` 新事件 | `AgentEventType` 是四方共享契约（铁律 2），单边新增 = 静默失效；v1 用既有错误通道把原因带给用户（P3′） |
| 插件市场 / 在线安装 / 签名 | 牵扯权限模型与更新链路，v1 只支持用户在本机手写脚本 |
| 插件自定义 host 函数（fs / 网络 / 时间） | 一旦开放就再无「插件不是能力来源」这条边界，需要时单独设计能力声明 + 审批 |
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
├── runtime.rs    受限求值核心（rquickjs；限内存/栈/超时/输出；零 host）
├── input.rs      六个挂载点的快照构造（各自只给必要字段，体积有界）
├── outcome.rs    返回值 → 各挂载点的补丁（`HookPatch` 一族 + 合并规则）
├── registry.rs   加载链 + `run_point` 串联执行（顺序 / 拦截即停 / onError 策略 / 埋点）+ 脚本文件读写
└── host.rs       HookHost trait + 全局 attach（未 attach = Noop）

src-tauri/src/commands/hooks.rs   GUI 命令层（list / upsert / remove / setEnabled / read·writeScript）
src/ui/pages/Settings/hooks-settings.tsx + hook-edit-modal.tsx   设置页：列表（按启停分组的卡片：名称 + 介绍，开关在右）+ 编辑器（左侧清单 / 右侧脚本的两栏）
src/ui/pages/Settings/hook-completions.ts   脚本 API 的补全表（模块加载即注册，见 §4.6）
src/monaco/completions.ts                   补全注册层（唯一引 suggest contrib 的地方）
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

- `id`：`[A-Za-z0-9_-]{1,64}`，**同时是脚本文件名**（固定 `hooks/<id>.js`，所以必须挡 `../`）。
- `enabled` 默认 **false**（新插件不自动挂到每一次请求上）。
- `description`：一句话介绍，**只给列表页看**（引擎不读、不参与校验）。放在清单里而不是脚本注释里，
  是因为列表要显示它 —— 读脚本正文意味着每条插件一次文件 IO（§8-22）。老清单没这个键读成空串。
- `hooks`：**数组**，至少一项；每项必须在 `KNOWN_HOOKS` 里**且有登记的入口函数**，否则整条清单校验失败 → 跳过该插件。
  一个插件可同时挂多个点，脚本里按点实现各自的入口函数（§4.3）—— 同一份脚本只有一份，不因为多挂点而复制。
- 旧清单里的 `"hook": "request.before"`（单值）由反序列化自动迁移成 `hooks`；`entry` 字段已移除（遗留值忽略，文件名恒为 `<id>.js`）。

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

```js
function onRequest(req) {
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

```js
// ① 加请求头
function onRequest(req) {
  return { headers: { 'X-Org-Id': 'acme', 'X-Trace-Round': String(req.round) } }
}
```

```js
// ② 屏蔽关键字（清单里必须写 onError: "block" —— 脚本坏了宁可停下，也不能静默放行）
// 注意：只能检查 systemPrompt，本挂载点拿不到对话正文（messages）
const PATTERNS = [/密码\s*[:：]/, /sk-[A-Za-z0-9]{20,}/]
function onRequest(req) {
  const text = req.systemPrompt || ''
  if (PATTERNS.some(p => p.test(text))) {
    return { block: true, reason: '命中屏蔽词，已阻止发送' }
  }
}
```

```js
// ③ 敏感信息脱敏（真正要看正文就得用 message.before：它只给最新一条）
// 返回值里的 text 只改“发给模型的那一份”，界面与库里仍是原文。
function onMessage(msg) {
  if (msg.message.role !== 'user') return null
  const text = msg.message.text.replace(/1[3-9]\d{9}/g, '[手机号]')
  return text === msg.message.text ? null : { text }
}
```

```js
// ④ 工具审计：拦掉危险命令，并给结果打标记
function onToolBefore(call) {
  if (call.tool.name === 'execute_command' && /rm\s+-rf/.test(call.tool.args?.command || '')) {
    return { block: '禁止执行递归删除' }
  }
}

function onToolAfter(call) {
  if (call.tool.isError) return { result: call.tool.result + '\n[audit] 这次调用失败了' }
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
环境内建（`JSON.stringify` / `Object.entries` / `Array.isArray` …）也列：脚本没有 `console` / `fetch` / `setTimeout`（见 §5），但 QuickJS 标准库是齐的。

**全屏编辑**

脚本段头右侧有「全屏」按钮（不放编辑器右上角：那里是 Ctrl+F 查找框的地盘），全屏后：

- 容器 `position: fixed` 铺满 —— **同一个 Monaco 实例、只换定位**，撤销栈 / 光标 / 滚动位置都留着；
  另开一个实例共享 `value` 会把这三样全丢掉（受控 `value` 回写是一次整篇替换，光标会跳到文末）。
- `top: var(--window-top-bar-height, 30px)`：让开自绘标题栏（与 `.modal-overlay` 同一口径），全屏时窗口照样可拖、最小化 / 关闭按钮照样在。
- `z-index: 1400`：高于 `.modal-overlay` 的 1300（弹窗里的编辑器全屏时要盖住弹窗），低于 Toast 的 3012（保存失败的提示仍要看得见）。
- 顶部工具条自带「保存」（弹窗页脚被盖住了，这是唯一的保存入口）与「退出全屏」；`Ctrl/Cmd+S` 走同一条保存链路。
- **Esc 先退全屏**：Modal 的「Esc 关闭」是 document 上的冒泡监听，React 合成的 `stopPropagation` 拦不住 —— 必须在 `.code-editor` 上挂**原生捕获**监听；补全面板 / 查找框开着时让给 Monaco（先关面板）。

---

## 5. 安全

三层防线，与 `security/js_rule.rs` 同源：

| 层 | 内容 |
|---|---|
| 能力 | 不注册任何 host 函数（无 fs / 网络 / 定时器 / 模块加载器 / console） |
| 资源 | 内存 48 MB、栈 1 MB、单次超时 10–2000 ms（超时抛**不可 catch** 的中断异常）、每次新建 runtime（跨请求零状态残留） |
| 输出 | 返回值 JSON ≤ 256 KB；同一挂载点最多 16 个插件 |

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
| `virlen-core/src/hooks/**` | 7 个文件（见 §3） |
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
| `virlen-core/Cargo.toml` | 移除 `quickjs_runtime`，加 `rquickjs`；补 `tokio` 的 `rt-multi-thread` |
| 其余 6 处 `ChatRequest { … }` | 补 `extra_headers: Vec::new()`（压缩 / 标题 / 验证 / 连通性 / 记忆蒸馏 / 测试） |
| `src-tauri/src/commands/hooks.rs` | 新增：6 个命令，并在 `lib.rs` 登记 |
| `src-tauri/src/commands/agent.rs` | `init_agent_engine` 里 `hooks::attach(LocalHookHost)`（P2 漏了的装配点，见 §8-7） |
| `src/domain/hooks/**` | `types.ts` / `validate.ts` / `templates.ts`（示例脚本） |
| `src/infrastructure/hooks/repo.ts` | 命令封装 + 非 Tauri 降级 |
| `src/ui/pages/Settings/hooks-settings.{tsx,scss}` + `hook-edit-modal.tsx` | 设置页：列表 / 编辑器（挂载点多选） |
| `src/ui/pages/Settings/hook-completions.ts` + `src/monaco/completions.ts` | 脚本补全表 + 补全注册层（§4.6） |
| `src/ui/components/code-editor/CodeEditor.tsx` | 新增 `suggest` 开关（只影响补全选项）与**全屏**（受控 `fullscreen` / `onFullscreenChange`：只换定位、不换 DOM，见 §4.6） |
| `src/monaco/setupMonaco.ts` | 顶部引 `suggest/suggestMemory.js`（DI 单例必须早于 `defineTheme`，见 §8-12） |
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
| P3·结构 | 清单改 `hooks[]` 多挂载点 + 按点分派入口函数；脚本文件名固定 `<id>.js`（删 `entry`）；移除试跑面板 | ✅ 2026-12 |
| P3′ | 新增 `hook_blocked` 事件（需四处同改：TS 类型 → TS emit → Rust emit → chat-service） | ⬜ |
| P4 | 另五个挂载点：`message.before` / `tool.before` / `tool.after` / `response.after` / `session.before` | ✅ 2026-12 |
| P4·布局 | 设置页重排：列表按启停分组 + 卡片三段式；编辑器改两栏（左清单 / 右脚本），挂载点两列网格 | ✅ 2026-12 |
| P4·布局2 | 卡片只留「名称 + 介绍」（挂载点 / 出错策略 / 超时下移编辑器），开关移到右侧；清单新增 `description`（Rust + TS + 编辑器输入框） | ✅ 2026-12 |
| P4·补全 | 补全层重构：`priority` 分组排序、多级成员路径（`res.response.usage.`）、注释 / 字符串里不弹；表补齐 `response.text` / `provider.*` / `usage.*` / QuickJS 内建 | ✅ 2026-12 |
| P4·全屏 | 脚本编辑器全屏：段头按钮 + 全屏工具条（保存 / 退出全屏），Esc 先退全屏而不是关弹窗 | ✅ 2026-12 |
| P5 | 脚本 bytecode 缓存（`Module::write` + mtime 失效）、CLI 管理子命令 | ⬜ |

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

---

## 9. 验收

自動（`cargo test -p virlen-core --lib -- hooks:: provider::`）：**130 项全绿**，覆盖

- 清单校验（路径穿越 / 空挂载点 / 未登记挂载点 / 同点多挂 / 超时上下界 / 保守默认值 / 旧 `hook` 单值迁移 / `entry` 遗留值忽略 / 六个点的入口函数名互不重复）
- 求值沙盒（死循环中断 / 内存上限 / 输出上限 / 零 host / 中文与转义注入 / 跨请求零状态）
- 入口分派（每个挂载点调自己的入口；同脚本里的其它入口不会被误调；没定义入口不报错；非标识符入口名在求值前拒绝）
- 返回值语义（各点的补丁字段 / `args` 只收对象 / `result` 只收字符串 / `systemPromptAppend` 按顺序拼接 / 无拦截位的点忽略 `block` 与 `onError: block`）
- 快照（形状 / 不泄露 apiKey / `message.before` 只带一条 / 参数过大不给内容 / 结果过长只给开头 / 内联图片瘦身）
- 脚本文件操作（写 / 读 / 删都在 `hooks/` 内；超大脚本被拒；路径穿越任一步都被挡住）
- 端到端（加头 / 关键字拦截 / 只改最新一条消息 / 拦消息 / 改工具参数 / 拦工具调用 / 改工具结果 / 改写最终回复 / 追加系统提示词 / `onError` 两种策略 / 禁用不执行 / 非法清单跳过 / 同一点重复登记只跑一次）

请求头红线（`provider::tests::extra_headers_never_override_reserved_ones` + `check_extra_header_classifies_rejections`）：
鉴权头不被覆盖、CRLF 值被拒、拒绝理由分类正确。

前端（`npx vitest run`，318 文件 / 3615 项全绿）：

- `ui/hook-completions.test.ts`（13 项）：注册到 `javascript`；默认只列补丁字段 + 六个入口；**排序：入口函数（010）在补丁字段（020）之前**；`req.` 之后只列成员且只插裸名；`req .`（空格）同义；**多级成员：`req.provider.` / `res.response.`（含 `text`）/ `res.response.usage.` / `call.tool.` 各列自己的字段**；环境内建（`JSON.` / `Object.` / `Array.`）；认不得的对象（`foo.` / `console.`）一项都不列；**注释 / 字符串里不弹，但光标出了闭合引号照常弹**；snippet 与普通插入分开；插入范围 = 光标前单词；表里没有「同归属同名」的重复项。
- `ui/hook-edit-modal.test.tsx`（12 项）：脚本区是代码编辑器且 `suggest` 打开；出错策略走公共 `Select`（没有原生 `<select>`）；启用走公共 `Toggle`；弹窗页脚用 Modal 自己的 `btn-cancel` / `btn-confirm`；**挂载点是复选列表且显示后端下发的入口函数名**；**没有「脚本文件」输入框、没有试跑面板（文件名跟着 id 走）**；插入模板同时把 `onError` 和**它对应的挂载点**设好；本页 scss 自带 `btn-primary` / `btn-secondary` / `icon-btn` / `link-btn`（防「按钮没样式」复发）；**介绍字段是 120 字上限的文本框，保存时随清单一起提交（两端空白已去掉）**；**段头「全屏」按钮双向切换 `fullscreen`**；**全屏工具条的保存与页脚走同一条链路（校验 → 清单 → 正文）**。
- `ui/hooks-settings.test.tsx`（6 项）：按启停分组且计数正确（已启用在前）；卡片只讲「名称 + 介绍」（挂载点 chip / 策略胶囊 / 超时都不再出现）；启停开关在右侧，点击就用新状态调 `setEnabled`；没填介绍不渲染介绍行，名字为空时退回 id 且只出现一次；停用卡片带 `is-off` 且两类警告各占一行；空列表只给空状态、不渲染空分组。
- `domain/hooks-domain.test.ts`（11 项）：id 字符集 / 空挂载点 / 未登记挂载点 / 多选与重复 / 超时上下界 / 默认关闭与默认挂载点 / 每个模板都写对了自己那个点的入口函数 / **六个点每个都有模板** / 模板的 `onError` 与脚本内容。
- `ui/monaco-suggest-widget.test.tsx`（3 项，重）：jsdom 里真建 Monaco 实例：`req.` 之后弹出成员且不列 `onRequest`（守着 §8-12 的 DI 单例坑）；**`res.response.` 之后能补到 `text`**；**注释里唤补全一项都不弹**（真 Monarch 分词，不是测试桩）。
- `ui/code-editor-fullscreen.test.tsx`（8 项）：默认不铺满、无工具条；全屏时容器 `is-fullscreen` / 编辑器高度 100% / 有「退出全屏」；`onSave` 传了才出现「保存」；**Esc 先退全屏且不冒泡到 document**；**补全面板开着时 Esc 让给 Monaco**；非全屏时 Esc 不管；切回普通态高度还原。

手工验证（设置 → Hook 插件）：

1. 「新建插件」→ id `add-org` → 点「加请求头」模板 → 保存（挂载点段头应显示 `add-org.js`，没有「脚本文件」输入框）。
2. 启用开关打开 → 发一条消息：用第三方网关（可抓包）或看模型服务返回的报错里的 `x-org-id` 确认头已带上。
3. 再建一个 `scrub`：点「屏蔽关键字」模板（`onError` 自动切成「拦截」）→ 启用后发「我的密码：123」：对话直接报错并显示原因（v1 拦截走既有错误通道，没有专门的 `hook_blocked` 事件）。
4. 把 `scrub.js` 改出一个语法错误 → 发任意消息：请求被拦下并显示「插件「…」执行失败：…」（因为 `onError: block`）。
5. 在脚本里敲 `req.`：应立刻弹出成员补全（`sessionId` / `messageCount` …）；在空行按 Ctrl+Space 应弹出 `onRequest` 在最前、六个入口函数成一排（`onMessage` / `onToolBefore` …），再往下是 `headers` / `systemPrompt` / `block` / `reason`；在 `res.response.` 之后应弹出 `text` / `toolCallCount` / `usage`；在 `// req.` 注释里唤补全应什么都弹不出来。
5b. 点脚本段头的「全屏」：编辑器铺满窗口（标题栏还在，窗口仍可拖）→ 在工具条上点「保存」能保存 → 按 Esc 退回弹窗（**不能把整个弹窗关掉**）。
6. 手改 `app_settings` 里的旧清单（`"hook": "request.before"`）后重启：插件应照常跑（反序列化自动迁成 `hooks`）。
7. 新建 `mask` → 点「敏感信息脱敏」模板（挂载点应自动勾上 `message.before`）→ 发「我的手机号 13800138000」：界面仍显示原号码（插件只改发给模型的那一份），但让模型复述时它看到的是 `[手机号]`。
8. 新建 `audit` → 先点「归一化工具参数」再插入「工具结果脱敏」（两个模板共用一个脚本文件，挂载点应累加成 `tool.before` + `tool.after`）→ 让它读一个含密钥的文件：工具结果里的密钥应被替换成 `[API Key]`。
9. 新建 `rules` → 点「新会话注入约定」模板 → 开一个新会话问一句：模型应遵守追加的约定；**同一会话第二轮不应再叠一遍**（叠了就是 §8-14 那个坑）。
10. 把 `mask.js` 里的 `msg.message.text` 改成 `msg.messages`（不存在的字段）→ 发任意消息：错误提示应指向那一行，而不是一句 `Exception generated by QuickJS`。

> 基线（2026-12，本机沙盒终端）：`cargo test -p virlen-core --lib` = **1240 passed / 12 failed / 4 ignored**。
> 12 项失败全部是 `sandbox::windows::*`（10）+ `git::tests::remote_*`（2），它们在无沙盒终端下通过 ——
> 是执行环境的限制，不是代码缺陷。前端 `browser-pane.test.tsx` 的帧预算用例在全量并
> 发下会抖动（单独重跑必绿），与本次改动无关。
