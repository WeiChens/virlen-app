# prune 工具调用摘要（`ToolDigest`）实现方案

> 状态：**已实施**（2026-12-17 方案定稿并落地；摘要行 / `ToolDigest` 分派 / `prune.rs` 两遍渲染 / 单条 cap / 文案与文档均已同步）。同日后续：`raw`（正文压缩）的工具显示也切到同一套摘要行，渲染引擎抽到 `compress/condense.rs`（见 §9）。
> 作用域：`virlen-core` 的 `compress/prune.rs`（`prune` 模式）+ `agent/native_tools` 的摘要抽象。`ai` 模式不动；`raw` 原方案不动，同日后续把工具显示也换成同一套摘要行（见 §9）。
> 相关：[`agents/08-pitfalls-quality.md`](agents/08-pitfalls-quality.md) §11.30（压缩总述 · `prune` 段已按摘要行语义同步）。

## 0. 一句话

`prune` 不再**丢掉**工具调用与工具返回，而是把每一对 `tool_call` / `tool_result` 压成**一行**：

```
<tool_name>(<status>)[, <detail>]
```

`detail` 由**每个工具自己的摘要方法**（`ToolDigest::digest`）从「调用参数 + 落库的 `content` / `ui_data` / `is_error`」生成。仍是本地、纯函数、零模型调用、只读落库消息（老会话照样能压）。

## 0.1 已定口径（2026-12-17 用户拍板）

| # | 问题 | 结论 |
|---|---|---|
| 1 | `status` 词 | **`ok` / `error`** |
| 2 | 终端输出截取 | **800 字符，中间省略（头 + 尾），保留换行** |
| 3 | 全局预算 | **不设**（只有单条上限） |
| 4 | 有调用、没结果 | 状态 `error`，detail 固定 **`no result recorded`**（`name(error), no result recorded`） |

## 1. 固定格式

| 部分 | 取值 | 来源 |
|---|---|---|
| `name` | 工具名原样 | assistant 消息 `tool_calls[].name` / content 数组 `tool_use.name` |
| `status` | `ok` \| `error` | `tool` 消息的 `is_error`；缺失（老消息 / block 形态）→ `ui_data.errorKind` 存在也算 error，否则 ok |
| `detail` | 工具自定义；**非终端工具单行**（`\s+` 折成一个空格）；终端类可含换行（见 §4） | 见 §5 表 |

没有 detail 时只有 `name(status)`。示例：

```
read_file(ok), /w/a.ts (1-200, all 500); /w/b.ts (1-100, all 500)
edit_file(ok), /w/a.ts (2 blocks, 3 replacements, +18/-6)
execute_command(ok), `pnpm test` (exit 0), 1532 chars:
  PASS src/a.test.ts ✓ 12 passed
  ...
read_file(error), /w/nope.txt — read_failed: Error: failed to read file …
read_file(error), no result recorded
```

## 2. 抽象：`ToolDigest`

新增 `src-tauri/virlen-core/src/agent/native_tools/summary.rs`（与现有 `presenter.rs::ToolSpec` 平行的第二个 trait）：

```rust
/// 生成摘要所需的全部事实 —— 只能来自落库消息（无 I/O、无模型调用、不查运行期状态）
pub struct ToolCallFacts<'a> {
    pub name: &'a str,
    pub input: &'a Value,            // assistant.tool_calls[].input / tool_use.input
    pub content: &'a str,            // 落库 tool 消息正文（模型侧原文）
    pub ui_data: Option<&'a Value>,  // 落库 ui_data（老消息可能没有）
    pub failed: bool,                // is_error == true（缺失时按 errorKind 推断）
}

/// 每个工具的「调用摘要」—— 返回 detail（不含 `name(status)` 前缀），None = 退回通用摘要
pub(crate) trait ToolDigest {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String>;
}

/// 唯一出口：分派 + 通用兜底 + 单条 cap + 单行化（终端类除外）
pub fn digest(f: &ToolCallFacts<'_>) -> String;

struct DigestSpec { f: fn(&ToolCallFacts<'_>) -> Option<String>, max_chars: usize }
fn spec_for(name: &str) -> Option<DigestSpec>;   // 39 个原生工具的分派表，与 NATIVE_TOOL_NAMES 同序
fn generic_detail(f: &ToolCallFacts<'_>) -> Option<String>;  // MCP / 外部工具 / 未知
```

每个工具在自己的文件里实现（`ReadFile` 这种 marker struct 已存在，直接挂）：

```rust
// native_tools/file/read_file.rs
impl ToolDigest for ReadFile {
    fn digest(f: &ToolCallFacts<'_>) -> Option<String> { /* ui_data → 每个文件一段 */ }
}
// file/mod.rs：pub(crate) use read_file::ReadFile;
```

没有 `ToolSpec` 的类别（`service` / `memory` / `chat` / `skill` / `mcp` / `vision`）同样在该分类文件里写 `impl ToolDigest` 或自由函数，分派表里落成同一个 `fn` 指针即可。

**守卫用例**（新增，防「加了工具没写摘要」）：

- `every_native_tool_has_a_digest`：分派表 key 集合 == `NATIVE_TOOL_NAMES`，多一个少一个都红。
- `digests_survive_empty_facts`：对 39 个工具用 `input={}`、`content=""`、`ui_data=None` 各调一次，**不得 panic**；返回的 detail 必须满足 §1 单行规则且 ≤ cap。

## 3. `prune.rs` 改造（两遍 + 回填）

`build_prune_summary(messages) -> PruneCompressResult` 保持签名：

1. **收集调用站点**：遍历消息，把 assistant 的 `tool_calls`（结构化）与 content 数组里的 `tool_use` 块统一进 `HashMap<tool_call_id, CallSite { name, input }>`（按 id 去重）。
2. **渲染并回填**：`blocks: Vec<Block>` 可变数组；assistant 消息生成 block（`### Thinking` / `### Response` 与现在一样），并记 `HashMap<id, block_idx>`；遇到 `role="tool"` 或 content 数组里的 `tool_result` 块，按 id 找到调用站点 → `summary::digest(&facts)` → 追加到 owner block 的 `### Tools` 列表（一行一条 `- …`）。这样 `tool_result` 写在 user 消息里（Anthropic 形态）也能挂回发起它的那个 assistant 块。

改造后的 summary 长相：

```
## Assistant
### Thinking
需要先看 a.ts 的接口

### Response
我先读文件。

### Tools
- read_file(ok), /w/a.ts (1-200, all 500)
- execute_command(ok), `pnpm test` (exit 0), 1532 chars:
  PASS src/a.test.ts ✓ 12 passed

## Assistant
改好了。
```

- 只有工具调用的 assistant 轮**不再整条丢弃**（它现在有 `### Tools`）。
- `kept_blocks == 0 → Err` 护栏保留（什么都没留下才报错）。
- `omitted_chars` 口径改为**净省**：Σ(原 tool content + tool_call args 字符) − Σ(摘要行字符)；preamble 一句改成 `Tool calls and tool results are condensed to one-line digests…`。字段名 / `CompressOutput` / `compressMode="prune"` / UI 全部不动。

**边界处理**

| 情况 | 处理 |
|---|---|
| tool 消息在切片里找不到调用站点（切片起于 summary / 历史导入 / 孤儿） | 名写 `unknown_tool`，detail 走通用摘要 |
| 调用有、结果没有（取消 / `__SHELVED__`） | `name(error), no result recorded` |
| `tool_result` 块在 content 数组里 | `tool_use_id` 配对；`is_error` 取 block；`ui_data=None` 靠 input 兜底 |
| 老消息没有 `ui_data` | digest 退到只用 input（如 read_file 用 `input.path` + `start_line` / `max_lines`），再不行走通用摘要 |
| MCP / 外部工具名（不在 39 个里） | 通用摘要：ok → `name(ok), <content 首行 ≤120 字符> (+N chars)`；error → `name(error), {errorKind}: <content 首行 ≤100 字符>` |
| 失败 | 工具 digest 优先（可带 `errorKind` / 失败路径）；否则通用失败摘要 |

## 4. 截断与换行

- 单条 detail 默认上限 **200 字符**（`DETAIL_MAX_CHARS`）。
- 终端类（`execute_command` / `execute_script` / `start_background_service` / `get_background_service` / `kill_background_service`）：**输出正文截取 800 字符**（`TERMINAL_OUTPUT_MAX_CHARS`），命令截到 160 字符；整条 detail 上限 1000 字符。
- 超长截断用**中间省略**：`头…(N characters omitted)…尾`（头 ≈ 60%、尾 ≈ 40% —— 编译错误 / 测试汇总都在尾部）；并写明原长（`1532 chars:`，放在摘录之前，例见 §1）。
- 摘录预算是**扣掉头部后剩下的**（`TERMINAL_DETAIL_MAX_CHARS` − 头部长度，且不超过 `TERMINAL_OUTPUT_MAX_CHARS`）—— 头部先占位，整条 detail 天然不超上限，外层不再二次截断（否则会出现两个省略标记）。
- **终端输出保留换行**：不折成一行；嵌进 `### Tools` 的 `- ` 条目时，续行统一缩进 2 空格（仍属同一条目）。其余工具的 detail 仍单行化（`\s+` → 空格）。
- **不设全局预算**（只有上述单条上限）。

## 5. 每工具摘要规格（detail 部分）

**file / search**

| 工具 | detail | 例 |
|---|---|---|
| `read_file` | 每文件 `{path} ({start}-{end}, all {total})`，多文件 `; ` 连；部分失败追加 `; failed: {path} ({errorKind})` | `read_file(ok), /w/a.ts (1-200, all 500); /w/b.ts (1-100, all 500)` |
| `write_file` | `{path} ({created\|overwrote}, {lineCount} lines, {size})` | `write_file(ok), /w/b.ts (created, 12 lines, 340 B)` |
| `edit_file` | `{path} ({blockCount} blocks, {replacedCount} replacements, +{added}/-{removed})`（± 口径与 `virlen-cli/src/diff.rs::count_lines` 一致） | `edit_file(ok), /w/a.ts (2 blocks, 3 replacements, +18/-6)` |
| `delete_file` | `{n} deleted: {paths…}` + errors | `delete_file(ok), 2 deleted: /w/a.ts, /w/b.ts` |
| `copy_move_file` | `{mode} {source} → {destination}` | `copy_move_file(ok), copy /w/a.ts → /w/b.ts` |
| `mkdir` | `{created\|existed}: {path}` | |
| `list_files` | `{root} ({count} items[, truncated: {count} of {totalItems}])` | `list_files(ok), src/ (23 items)` |
| `file_info` | `{path} ({dir\|file}, {size}, mtime {date})` | |
| `parse_document` | 每份 `{file} ({fileType}, {charCount} chars[, truncated])`，失败 `{file} ({errorKind})` | |
| `present` | `{N} file(s), {M} link(s): {名字前 3 个}…` | `present(ok), 2 files: report.pdf, chart.png` |
| `search_files_by_name` | `"{query}" in {root} ({length} files: a, b, +N more)` | |
| `search_text_in_files` | `"{query}" in {root} ({length} matches: path:line, path:line, +N more)`（最多列 3 条） | |

**execute / service**

| 工具 | detail |
|---|---|
| `execute_command` | `` `{command 截 160}` ({exit 0 \| exit 2 \| timeout after 30s \| cancelled \| denied}), {total} chars:`` 换行后接输出（≤800 字符，中间省略） |
| `execute_script` | `` `{file_path}` (`{command}`) ({exit …}), {total} chars:`` 换行后接输出（同上） |
| `start_background_service` | `{name} (id svc_x, pid 1234, running)` + 换行输出摘录 |
| `get_background_service` | `{id} {status} (exit {returnCode}, {uptime})` + 换行输出摘录 |
| `kill_background_service` | `{id} → {status} (exit {returnCode})` |
| `list_background_services` | `{N} services: name(running), name(exited 0)…` |

**其余（同形：数量 / 规模 / 关键标识）**

- `knowledge_base` 6 个：`"{query}" in {kb} ({length} hits)`、`{length} bases`、`{length} docs`、`doc {id} ({content_chars} chars)`、`written {document_name} ({chunk_count} chunks)`、`deleted {document_id}`。
- `todo_write`：`{total} tasks ({completed} done, {inProgress} in progress, {pending} pending)`。
- `user_choice`：`"{question 截 80}" → "{answer 首行截 80}"`。
- `list_messages` / `read_messages`：`{mode} {msg_count} msgs ({chars} chars[, seq startSeq-endSeq])`。
- `list_skills`：`{N} skills: a, b, +N`；`read_skill_source`：`{name}: tree {N} files, md {M} chars`。
- `get_current_time`：`{timestamp} ({timezone})`。
- `vision_analyze`：`{path} ({width}×{height}) → {chars} chars`。
- `web_fetch`：`{url} → HTTP {status}, {totalChars} chars[, truncated]`。
- `web_search`：`"{query}" via {provider} ({length} results: title1; title2; +N)`。
- `memory_search`：`"{query}" → {count} memories`；`memory_recall`：`{memoryId} ({chars} chars)` / `not found`；`memory_write`：`{memoryId} ({summary 截 60})`。
- `list_mcp_resources`：`{server}: {N} resources`；`read_mcp_resource`：`{uri} ({chars} chars)`。

## 6. 改动清单

| 文件 | 改什么 |
|---|---|
| **新** `native_tools/summary.rs` | `ToolCallFacts` / `ToolDigest` / `digest()` / `spec_for()` 分派表 / 通用兜底 / `one_line` / `clip_middle` 公共工具 + 守卫测试 |
| `native_tools/mod.rs` | `mod summary;`、`pub(crate) use` 需要的类型 |
| 39 个工具文件（+ 分类 `mod.rs` 导出） | 各加一个 `impl ToolDigest` |
| `compress/prune.rs` | 两遍重写：调用站点表、`### Tools` 回填、单条 cap、preamble 措辞、`omitted_chars` 口径；测试改写 |
| `compress/mod.rs` | `Prune` 枚举 / 模块头注释更新（「清除」→「压成摘要」） |
| `file/read_file.rs` | `to_ui()` 补 `totalLines`（现在只有 `line_count`，与模型侧文本的 `total (N) lines` 口径差 1，摘要的 `all 500` 要与原文一致） |
| `virlen-cli/src/tui/commands.rs:1027`、`session_rt/settings.rs:113` | prune 帮助 / 设置描述改写 |
| `src/ui/pages/Settings/chat-settings.tsx` | prune 的 `title` 文案改写（label「工具剪枝」与 id `prune` 不变） |
| `docs/agents/08-pitfalls-quality.md` §11.30 | prune 那段改叙述（**不加新 § 号**），写清摘要行语法、`ToolDigest` 落点、守卫用例名 |

## 7. 测试清单

- `prune::tests` 重写 / 新增：工具调用变摘要行（`read_file(ok), …` 精确断言）、失败标记 `(error)` + `errorKind`、content 数组 `tool_use` / `tool_result` 配对、孤儿 tool 消息、有调用无结果（`no result recorded`）、MCP 走通用摘要、单条 cap 截断（含终端 800 字符中间省略 + 保留换行）、只有工具的 assistant 轮算 kept block、`omitted_chars` = 原文 − 摘要。
- 每工具 digest 单测（至少常用的 12 个）：`read_file`（单 / 批量 / 截断窗口 / 部分失败 / 全失败）、`execute_command`（exit 0 / exit 2 / timeout / cancelled / 输出截断保留换行）、`edit_file`、`write_file`、`list_files`、`search_text_in_files`、`search_files_by_name`、`web_search`、`todo_write`、service、`present`、`memory_search`。
- 现有 `compress::prune::tests::*` 里断言 `!summary.contains("read_file")` 之类的全部改成新语义。

## 8. 分期

- **P0**：`summary.rs` 骨架 + 分派 + 通用兜底；`read_file` / `write_file` / `edit_file` / `list_files` / `search_*` / `execute_command` / `execute_script` 的 digest；`prune.rs` 接上；其余 30 个先走通用摘要；`read_file` 补 `totalLines`。
- **P1**：其余 32 个工具 digest + 守卫测试补齐。
- **P2**：单条 cap 截断（非终端 200 / 终端输出 800 中间省略 + 保留换行）。
- **P3**：CLI / TUI / GUI 文案与文档同步（§6 后四行）。

## 9. 后续（2026-12-17，同日）：`raw` 工具显示也用同一套摘要行

渲染引擎从 `prune.rs` 抽到 `compress/condense.rs`（`CondenseOptions { keep_reasoning, lead_note }` + `condense()`），`prune` 与 `raw` 各自只是薄封装：

- 两者都把 `tool_call` / `tool_result` 压成 `### Tools` 下的 `name(ok|error), detail`（`ToolDigest` 生成，单条 cap / 边界处理完全一致）；`omitted_chars` 同为净省；`kept_blocks == 0 → Err`。
- **唯一区别是思考**：`raw` 丢弃 `reasoning_content`（`keep_reasoning: false`），`prune` 保留（`### Thinking` / `### Response`）。头部说明第一句对应 `assistant reasoning removed` ↔ `kept`。
- `raw` 旧的工具截断逻辑（参数截 300 / 结果留头 500 尾 200、`## Tool result: name`、`- [tool call] name: {...}`）已删除。
