# 常见坑 · CI / 打包 / 压缩与恢复（§11.28–§11.36）

> 本册是 [`docs/AGENTS.md`](../AGENTS.md) 的分册：**原 §号保持不变**（源码注释与文档里的 §-引用照旧有效）。总入口 / 铁律 / 安全红线见 [`../AGENTS.md`](../AGENTS.md)。

**11.28 clippy 告警清零 + per-push CI 门禁** —— 改前 `cargo clippy --workspace --all-targets` 有 **77 条**告警（`cargo check` 看不到），且三个 `build-*.yml` 的 test job 不含 clippy。口径：`cargo clippy --fix` 修机械项，设计类逐项处理 —— `too_many_arguments` 加带说明的 `#[allow]`；`type_complexity` 抽 `type` 别名（⚠️ **别名里的 trait object 生命周期必须显式**，否则退化成默认 `'static`）；`large_enum_variant` 把非热路径装箱；doc 缩进类补空行 / 模块头改 `/*! … */`。
- ⚠️ **`cargo clippy --fix` 会引入编译错误**（本次把 `#[cfg(test)]` 挪给新插入的 `impl Default` → 非 test 构建 `E0425`）→ 自动修复后**必须** `cargo check`，不能只看 clippy 退出码。
- 门禁 `.github/workflows/ci.yml`：**每次 push / PR** 单平台（ubuntu）跑 `pnpm build` → `cargo clippy --workspace --all-targets -- -D warnings`。⚠️ **只在 ubuntu 跑** → Windows 专属代码必须显式门禁（§11.31）。

**11.29 CLI 打包并入三个平台的发版 workflow** —— 不新建 workflow，并进三个 `build-*.yml` 的 `build-*` job（复用同一套工具链 / `rust-cache` / `target`）；产物进 **Artifact + 同一 Release**，形态 = **zip**（2026-09-26 由裸二进制改为 zip）。zip 内容：`virlen-cli[.exe]` + `quasivision_models/`（端侧视觉模型 36.9 MB）+ `README.txt`（文案唯一源 `.github/cli-bundle-README.txt`）+（仅 Windows）`DirectML.dll`。**为什么是 zip**：裸二进制不带模型 → `vision_analyze` 只会得到「models directory not found.」；且裸文件在 Artifact / Release 上**不保留可执行位**。
- CI 传三元组用 **`CARGO_BUILD_TARGET` 环境变量**（**不要** `pnpm run … -- --target`，见 §11.31）。
- ⚠️ **目录布局即契约**：`quasivision_models/` 必须与可执行文件**同级**（命中 `CliHost` 资源候选最后一档 `<exe_dir>`）；挪进子目录就等于没带。
- ⚠️ **平台区分命名**：三个 workflow 传的是**同一个 Release**，故 zip 名为 `virlen-cli-windows-x64.zip` / `virlen-cli-linux-x64.zip` / `virlen-cli-macos-arm64.zip`（**不带版本号**，版本由 tag 承载）；Release `files` 必须**显式列**各自的 `.zip`。
- **打包自检**：stage 步骤断言 zip 内必须有 `virlen-cli[.exe]` / `README.txt` / `quasivision_models/ocr-models/ppocrv5_mobile_det.onnx`，并单独拦「多套一层 `quasivision_models/quasivision_models/`」。
- **边界**：aarch64 的 ad-hoc 签名由链接器自动完成（无需 codesign）；macOS 下载后仍有 quarantine（`xattr -d com.apple.quarantine`）；三个 workflow 并发写同一个 Release 是**既有设计**；Linux / macOS 的 `zip` 步骤**本地无法真跑**（本机无 zip 命令），依据是 Info-ZIP 标准语义 + bsdtar 侧验证。

**11.30 上下文压缩下沉 core（`ai` / `raw`）+ `chat` 显示占用 % + `list-session` 两列** —— 压缩原先**只在 TS 侧**（GUI 走 Rust 引擎时也是回调 TS）→「CLI 能用」＝在 Rust 侧**新写一份**（用户拍板落 `virlen-core`，GUI 后来切过来，见 §11.36）。常量与口径：`CONTEXT_WINDOW_TOKENS = 200_000`（**默认值**，实际值取 `app_settings.contextWindowTokens`）、`COMPRESS_MIN_RATIO = 0.4`、`context_tokens()`（`uiData.contextTokens > 0` 优先，否则 `usage.totalTokens`）。
- **三个数不能混**：`usage.totalTokens` = 那次摘要调用**花了多少**（含压缩前全部历史）；`uiData.contextTokens` = 压缩后下一轮请求**上下文多大**（本地估算）；状态行显示后者 / 上下文窗口。
- 落点：core `agent/compress/`（`mod` 模式 / 常量 / 口径 / 切片 · `raw` 正文压缩渲染 · `ai` 非流式 `Provider::chat` + **`tool_choice=auto`**（⚠️ **不能用 `none`**，见下条）），产物是**一条 `role="summary"` 消息**；CLI 执行链 `session_rt/compress.rs`（TUI 与顺序输出模式**都调它**）。**`/compress` 面板字符键一律不参与**（与授权面板同一条 fail-closed 口径）；占用 < 40% 拦下；`Skipped`（提示级）与 `Failed`（报错）**分开**。
- **⚠️ `ai` 摘要请求的 `tool_choice` 必须是 `auto`（2026-10-04 修订）**：服务端对 `tool_choice=none` 的请求**不渲染 tools 段落** → 压缩请求的 prompt 从系统提示词之后**立刻**与聊天请求分歧，自动前缀缓存（DeepSeek / OpenAI）与 GLM 的 `prompt_tokens_details` 永远接不上。实测（同一会话、相距数十秒）：`none` 时压缩只命中 **54.2%**（而且命中的 512 token ≈ 系统提示词那一小段）、输入体量只有聊天的 ~1/8；改 `auto` 后回到 **98%+**、输入体量与聊天同量级。代价（模型真发起工具调用 / 返回空正文）由 `ai::ContractViolation` 护栏兜住 → 命中即**回退 `raw`**（正文本地渲染，避免空正文把历史清空），但那一次调用**照常记账**（`llm` 非空、`mode` 报 `raw`）；`compress-context.md` 也补了「整条回复就是摘要正文，不得调用工具 / 不得空回复」。
- **落库是追加不是替换**（TS 走整表替换；旧消息留在库里，正是 `list_messages` / `read_messages` 的数据源）；`list-session` 两列来自 `SessionRepo::session_stats()`，`--json` 无数据是 `null`，统计失败**不中断列表**。
- **清单保活**：压缩后模型只看得到**最后一个 summary 之后**的消息 → 若「当前活跃清单」落在压缩区间内就会被忘记。对策：把清单**原文**渲染成文本补在 summary 正文末尾（`compress::todo_recap`，复用 `plan::render_todo_content`）；**不搬运 tool 消息**（`tool` 必须紧跟带 `tool_calls` 的 assistant，否则协议报错）；只在快照落在压缩区间内时补。
- **边界**：① 压缩后占用是**本地粗估**（CJK 0.6 token/字符）；② 截断按**码点**、TS 按 UTF-16 码元 → 阈值附近 ±1；③ AI 摘要在 CLI 里**不可取消**；④ `list-session` 表格约 **139 列宽**，窄终端标题列会折行（机器可读请用 `--json`）；⑤ 选择面板的真终端外观与键位**未人工复验**。详见 `docs/cli-tui-plan.md` §11。

**11.31 CI 首次运行暴露的三类失败** —— 上一轮 push 后 `ci.yml` 与三个 `build-*.yml` **首次真正编译 Linux / macOS 目标**。
- **① clippy 在 Ubuntu 上 11 条 `dead-code`**：全是**只在 Windows 才被调用**的 ConPTY 代码（`runner/mod.rs` 的 `PAGER_DISABLED` / `TICK` / `PTY_HOLD_MAX` / `pty_hold_max` / `HOLD_MAX_OVERRIDE_SECS`；`pty_session.rs` 的 `new` / `is_held` / `interventions` / `close_input` / `register` / `unregister` / `CLIENT_SIZE_WAIT` / `initial_size`；`test_util.rs` 的 `is_process_alive`）。修法：前 5 项（连同只服务它们的 `use std::time::Duration`）**逐项 `#[cfg(target_os = "windows")]`**；`pty_session.rs` 用**文件级** `#![cfg_attr(not(target_os = "windows"), allow(dead_code))]`（逐项门禁会连锁到结构体字段 → 新告警）；`is_process_alive` 用平台 `cfg_attr(allow)`。**⚠️ 教训：本地（Windows）clippy 全绿不代表门禁通过**；属性坑：文档列表项后不补空行会触发 `doc_lazy_continuation`。
- **② macOS / Windows 各 1 例测试失败（真 bug）**：`same_path()` 只比字符串，而 `resolve_workspace` 两侧来源不同（`--workspace` 已 canonicalize、会话记录**原样**）→「同一个目录的两种写法」被判成换目录、续跑被无辜拦下（CI 上两种写法恰好都出现：macOS `/var` vs `/private/var`、Windows 8.3 短名 `RUNNER~1` vs 长名）。修法：**两侧各自 `dunce::canonicalize`（失败退回原字符串）**后再比 + 2 条单测。
- **③ Linux 构建 job 的 CLI 步骤直接报错**：`pnpm run build:cli -- --target <triple>` 在 CI 上被 pnpm **连 `--` 一起透传**（cargo 报 `unexpected argument '--target'`），而本机 pnpm 11.2.2 会把 `--` 剥掉 → **同一份 workflow 在本机与 CI 行为不同**。修法：改 `env: CARGO_BUILD_TARGET=<triple>` + `pnpm run build:cli`（语义等价，产物同样落 `target/<triple>/release/`）。
- **④ 续修（同一轮第二次 push）**：core 修完后 ubuntu clippy 才轮到 `virlen-app`，又露出 **3 条同类告警**（全在 `tray/notify.rs`：`show_notification` 的 `session_id` 只在 Windows 分支用；`PACKAGE_APP_ID` 与 `toast_app_id` 的调用方都是 Windows 专属）→ 改成 `#[cfg(target_os = "windows")]`。判据：报错行的 `due to N previous errors` 就是该 target 的**全部**告警数。**教训同①：平台专属项一律显式门禁，两侧都得能编译。**
- **边界**：非 Windows 的编译**本地无法复现**（依据是「clippy 已证明这些项在 Linux 上零引用 → 门禁掉不可能破坏编译」+ 逐项引用点 grep 审计）；`virlen-app` 的 Linux 专属分支（约 7 处）**从未被 clippy 检查过**。
- **⑤ `macos-14` runner 已退役（2026-11）**：`build-macos.yml` 两个 job 的 `runs-on: macos-14` 在 build 入口就失败，报 `The configuration 'macos-14-arm64-us-default' is not supported` —— 该错误**发生在排队阶段，一个 step 都不会跑**，所以日志里看不到任何编译输出，容易被误判成「镜像规格/硬件不可用」。真因：GitHub Actions 已于 **2026-11-02 全部退役 macOS 14 镜像**（[runner-images#13518](https://github.com/actions/runner-images/issues/13518)；Intel 版只在 Azure DevOps 延到 11-23）。修法：改 `macos-15`（**arm64** GA 镜像，与 `aarch64-apple-darwin` 三元组一致）；要 x64 得用 `macos-15-intel`（末代 Intel 镜像）。**⚠️ 不要用 `-latest`**：它当前指向 macOS 26（Xcode 26），本项目的 macOS 专属依赖 `speech =0.5.0` 的注释明确写了「0.8.x 引用了 macOS 26 SDK 才有的 API → 旧 SDK 编译报 `extra argument 'weight' in call`」，但反向（Xcode 26 编译老代码）同样未验证过，发版 workflow 里显式钉版本才可复现。
- **⑥ Windows 上 `ort-sys` build script panic（`dynamic_link.rs:42` = `fs::copy` 返回 `code 3`）**：`build-windows.yml` 的 **test job**（`cargo test --workspace`）报
  `ort-sys v2.0.0-rc.12` → `build\dynamic_link.rs:42: called Result::unwrap() on an Err value: Os { code: 3, kind: NotFound }`。
  **代码事实（逐行核对过源码）**：`copy_dylibs(lib_dir, OUT_DIR)` 先 `OUT_DIR.ancestors().nth(3)` 取 base，再对
  `[base, base/examples, base/deps]` 循环；每轮先试 `symlink_file`，失败才回退 `fs::copy(..).unwrap()`（**第 42 行**）。
- **❗ 实证结论（本地实测 > 静态推断）**：Windows 无 Developer Mode 时 symlink 必失败 → **第一轮 `base`** 就置 `copy_fallback = true`
  → 第 53 行 **`break`** 跳出循环，`examples/`、`deps/` **根本不参与拷贝**。所以「examples 目录不存在」是**错**的解释：
  删掉本地 `target/debug/examples/` 后重编 ort-sys 依然 `exit 0` 就是铁证。能触发 `code 3` 的只剩「**第一轮 base 目录不存在/不可写**」。
  base 由 `nth(3)` 推出，而它的落点随 cargo 的 `OUT_DIR` 布局变化（CI 日志的 `rerun-if-changed=…\target\debug\build\DirectML.dll`
  说明那边 base 是 `target\debug\build`，本机是 `target\debug` —— 纯靠公式算会算错）。
- **防御式修法（不靠 `nth(3)` 推算）**：在第一次 cargo 调用前把 `target` 下**所有可能成为 base 的目录**及其 `examples`/`deps` 一次建齐
  （`target/debug`、`target/debug/build`、`target/release`、`target/release/build`、`target/<triple>/{debug,release}{,/build}`；`mkdir -p` 幂等，成本近零），
  并把实际目录 `find` 进日志，便于下次直接定位真实 base。见 workflow 的 `Pre-create cargo output dirs`。
- **`cargo:rerun-if-changed` 的正确读法**：它只在 `!copy_fallback` 时打印（第 48 行），而 `copy_fallback` 一为真就 `break` ⇒
  日志里**出现几条** `rerun-if-changed` 就说明**前几轮 symlink 真的成功了**；**1 条后紧跟 `cargo:warning=… had to copy dylibs…`** 才是走了 copy 回退；
  **没有 warning 却 panic** ⇒ 失败在「目录/权限」，而非「examples 缺失」。
- **⚠️ 本地不可靠的两处**：① 本机 `target/debug/examples/` 残留着 `ocr_probe.exe` / `ocr_boxes_probe.exe` 等**历史 example 二进制**（源码已不在仓库），会掩盖真实目录状态；
  ② 本机访问 `cdn.pyke.io` 会 `native-tls: 安全包中没有可用的凭证` → 无法复现「下载→解压→拷贝」整链，别指望本地跑通。
- **两个幌子（别被日志带偏）**：① 报错行旁边有 `cargo:rustc-link-lib=DirectML` 等 —— 那只是 build script **将要**打印的链接指令，不是链接失败；
  ② 日志里有 `[ort-sys] downloading from 'cdn.pyke.io/…'` —— 但 `Failed to download` / `Extraction … failed` / `hash … does not match` 三条 `cargo::error=` **一条都没出现** ⇒ 下载与校验是成功的，别去查代理/证书/掉包。
- **⑦ 共用全局静态量的单测：并行跑才会炸（Linux 先摇到，Windows 常常没摇到）**：`notice.rs` 的用例共用一个全局 `PENDING`/`ACTIVE`/`PRESENTED`，
  而 `cargo test` 默认多线程并行 —— 一个用例末尾的 `clear_all()` 会把另一个用例刚入队的通知**整批清掉**，症状是 `left: 0, right: 1` 且
  **平台相关**（极易误判为「Linux 特有问题」）。
  **定位手法**：别只看 CI 那一条 —— 用测试二进制手动 `--test-threads 4` 循环跑同一模块（`./virlen_core-*.exe --test-threads 4 <模块名>`），
  几轮就能抓到全部受害者（本例实测 15 轮炸 2 次；完整跑只会暴露第一个）。
  **修法**：模块级 `static GLOBAL_STATE: Mutex<()>` + 每个碰静态量的用例 `let _guard = lock_global();`（拿下锁后还要 `drop_session(sid)` 清自己的残留，
  因为这类用例多用「累积计数」断言），并给锁加毒化回退 `unwrap_or_else(|e| e.into_inner())`。**新增同类用例必须拿锁**。
- **顺手修的（性能，非此 bug 的解）**：ort-sys 的 300+ MB 预编译包落到 `%LOCALAPPDATA%\ort.pyke.io\dfbin\<triple>\<sha>`，**不在 `Swatinem/rust-cache` 覆盖范围**（它只管 `target/` 与 cargo 注册表/索引）→ 每个 job 都重下。用 `actions/cache@v4` 缓存它，并以 **`ORT_CACHE_DIR`**（ort-sys `src/internal/dirs.rs::cache_dir` 认这个变量）指过去。
  ⚠️ `ORT_CACHE_DIR` **必须经 `$GITHUB_ENV` 持久化**，不能在命令行写 `VAR=… pnpm run …` —— 本 workflow 的 `shell: bash` 在 Windows 上会落到 **PowerShell**，那句会被当成外部命令。
- **为何只在 Windows**：三个平台的预编译包里**只有 Windows 包带 `DirectML.dll`**（解压后只有 `onnxruntime.lib` + `DirectML.dll`，Linux/macOS 只发静态库）；没有 `.dll/.so/.dylib` 就不会进那个拷贝循环。

**11.32 启动即崩：UI 模块在模块顶层读了「启动水合」的快照（用户报回 → 已修）** —— 现象：启动报 `Uncaught Error: 供应商目录尚未水合…`，且窗口根本不显示（不是白屏，是压根没 `show()`）。根因：`setupFlow/index.tsx` 模块顶层写了 `providerService.getDefaultProviderList()`，而水合在 `main.ts` 的 `init()` 里，`main.ts` 又**静态导入** `App.tsx` → `App.tsx` 静态导入 `SetupFlow` ⇒ ES 模块求值**先于** `main()`，那一刻快照还是 `null` → fail-fast 抛错 → 整张依赖图求值失败 → 窗口（`visible: false`，只在 `requestAnimationFrame` 里 `show()`）永不显示。
- **为何测试没拦住**：`src/tests/setup.ts` 全局调了 `setProviderCatalog(...)`，把这一刻盖住了（`setPromptTexts` / `setToolDefinitionsLoader` 同理）。
- **判断标准**：`providerCatalog()` / `providerTemplates()` / `reasoningEffortUnion()` / `defaultReasoningEffortList()` / `sortReasoningEfforts()` / `promptText()` / `providerService.getDefaultProviderList()` —— 一律只在函数 / 组件 / 事件回调里调用，**模块顶层 == 未水合**。
- 回归用例 `src/tests/contracts/provider-catalog-contract.test.ts`（用 `vi.resetModules()` 拿一份从未水合过的全新模块图，先断言确实未水合、再导入 UI 模块）；全仓 ts/tsx 扫描确认该 bug 类只此一处。

**11.33 大历史下「暂停 → 继续」要等好几秒（用户报回 → 已修）** —— 根因：一次发送本就带 O(历史) 开销（前端把**整份历史**经 IPC 传给 Rust，Rust 入口又整份 upsert 回 SQLite）；正常发送时这段被「等 LLM」掩盖，而**恢复会跳过 LLM**，于是第一次暴露。改法（两侧配对）：① Rust `send_message_inner` 在 `resume_from_snapshot.is_some()` 时**不再整表回写**；② 恢复时消息**以本地库为权威**读回（`SessionRepo::get_messages`，读失败 / Noop / 为空时回退前端 `messages`），前端 `resumePausedRun` 改传空数组 —— 省掉「序列化整份历史 → IPC → 反序列化」。回归用例 `agent/engine/tests.rs::resume_reads_messages_from_repo`（2026-10 随「删除长等待用例」移除 —— 该用例每个轮次边界白等 5s 超时）。

**11.34 「暂存 → 继续 → 取消」后残留「已暂停」+ 再次继续 400（用户报回 → 已修）** —— 根因（两处）：① `resume_run` 跑完快照里所有待办步骤后**没有清快照**（`execute_llm_round` 里那次 `clear_snapshot` 只覆盖**普通轮次**）→ 残留快照让 UI 误显示「已暂停」；② `find_next_step` 把 `failed` 也当「未完成」，而 `failed`（被取消 / 出错 / StormBreaker）**已写过一条 tool 结果并落库** → 下次「继续」按残留快照重跑该步骤 → 同一 `tool_call_id` 产出第二条 tool 结果 → 服务端 400。改法：① `resume_run` 在 `completed` 后 `clear_snapshot`；② `find_next_step` 只把 `pending | running` 当作断点。回归用例 `resume_completing_steps_clears_snapshot`（已移除，同上）/ `find_next_step_skips_failed*`。

**11.35 恢复读回「上下文」而非整份历史** —— 承接 §11.33：恢复改由引擎读库后，仍把**整份历史**读进内存，而请求组装（`provider::blocks::slice_messages`）本就**丢掉最后一个 `summary` 之前的全部消息**。改法：新增 `SessionRepo::get_context_messages` —— 一条查询 `rowid >= IFNULL((SELECT MAX(rowid) … role='summary'), 0)` 取「最后一个 `summary` 及其之后」，`engine.rs` 恢复路径改用它。**不要踩**：旧消息**仍留在库里**（供 `list_messages` / `read_messages` 检索「已压缩区间」），本改动只影响「回读进内存的上下文」，语义不变；本轮**仅覆盖 Rust 恢复路径**（前端发送路径 / CLI 由 §11.36 补齐）。回归用例 `context_messages_*` / `resume_reads_context_from_last_summary`（已移除，同上）。

**11.36 「只加载到最后一个 summary」贯通：前端发送路径 + GUI 压缩切 Rust**
- **① 前端发送路径也只读「最后 summary 之后」**：`sessionStore.ensureContextLoaded` 从尾部连续加载、**一旦加载窗口里出现 summary 就停**（无 summary 时退化为全量加载）；`prepareMessagesForSend` 只把 `messages.slice(最后一条 summary 的下标)` 交给引擎。**修复回写改为「后缀替换」**：新增命令 `cmd_replace_session_messages_from`（`SessionRepo::replace_messages_from`：DELETE `rowid >= 目标` + 重写后缀，**同一事务**），原 `pendingRepairFlush` **删除** —— 内存消息列表**恒为连续后缀**，按 `messages[0].id` 做后缀替换永远安全。
  - ⚠️ 不要踩：`append_messages` 是 upsert（不删行），**不能**用它在后缀里补占位 tool 消息 —— 它把新行追加到 rowid 末尾，破坏「tool 紧跟 assistant(tool_calls)」的协议顺序；必须用 `replace_messages_from`（或全量 `replace_messages`）。
- **② GUI 上下文压缩切到 Rust（与 CLI 统一成一份）**：新增命令 `cmd_compress_context`（内部调 `virlen_core::agent::compress`，与 CLI `session_rt/compress.rs` **同一份实现**）；`ai` 模式用 `DefaultProviderFactory`（GUI 有 JS 宿主，gemini 走桥），`raw` 无需 provider；**记账在 Rust**（`agent::usage::record_usage`，kind=`compress`）、**落库仍在前端**（`cmd_replace_session_messages`）。
  - ⚠️ **摘要请求的 `max_tokens` 必须钳上限**：GUI 会话的 `params.maxTokens` 默认是 `2000000`（语义「不限制输出」），Rust 摘要若原样写进请求体会被模型以 `Invalid max_tokens value`（400）拒掉 → `compress::ai::summary_max_tokens` 把会话值钳到 `(0, DEFAULT_SUMMARY_MAX_TOKENS]`。回归 `summary_max_tokens_caps_absurd_session_values`。

**11.37 「该会话正在回复中」偶尔冒出来（用户报回 → 已修）** —— 现象：会话明明空闲，界面顶部偶尔弹出这句错误条，切回该会话时还会再冒一次。
根因是四处叠加（各自独立成立）：**①「忙」被当成会话级错误持久化** —— `flow.ts` 三个 guard 与引擎闸都走 `onError` → 写进 `sessionRuntime.error`，而它成功收尾时**永不清除**、切会话时又被 `chat-view::handleSelectSession` 复原，于是只要那次忙没被 ✕ 掉（也没在该会话里再发过消息），切回来就是一条过期气泡；**②引擎闸的「忙」还 `markErrored`** —— 本轮根本没失败却被算成出错（托盘报 error、收尾也不清残留）；**③暂停态取消乐观解锁** —— 两个 UI 调用点在 `cancelPausedRun()` 还没 `await` 回来时就手写 `rt.working = false`，而 `agent_cancel` **不删**引擎闸的 token（只置取消位）→ 这段窗口里前端认为空闲、引擎认为在跑，紧接着的发送必被拒；**④Rust 闸的释放在 `send_message_inner().await` 之后手写 `remove`** —— panic / future 被丢弃（窗口重载、IPC 中场断开）都会跳过它 → token 永久残留，该会话此后**每次**发送都报忙（前端 `working` 是 false，界面上看不出漏锁，只觉得发不出去）。
改法：新增 `services/chat/busy.ts`（文案 + `isSessionBusyMessage`）与 `report-error.ts::rejectSessionBusy` → `ChatServiceEvents.onRejection` —— **忙只走 toast**，不写 `sessionRuntime.error`、不进错误条、不 `markErrored`；引擎侧靠**同一句文案**归类（两端文案必须逐字一致，见 `engine.rs`）；`finishWorking` 在本轮 `!errored` 时清 `error`（全局态只在当前会话时清）；`cancelPausedRun` 末尾统一解锁（`working/paused/pendingContent/streamingMessageId/toolProgress`），两个 UI 调用点只先收起横幅（`paused:false`）；`engine.rs::acquire_run_slot` 返回 `RunSlot`，**Drop 即释放**（正常返回 / `?` 早退 / panic 展开三条路，锁中毒时 `clear_poison` + `into_inner`）；`host.session.resume` 补忙预检（判据必须排掉 `paused` —— 暂停态 `working` 本来就是 true，而它正是「继续」的合法入口）。
回归用例：`tests/services/session-busy-rejection.test.ts`（忙不进错误条且不 `markErrored` / 真失败仍进且收尾不清它 / 收尾清残留 / 暂停取消解锁在收尾之后）、`tests/services/chat-concurrency.test.ts`（三个 guard 全部改断言 `onRejection`）、`tests/bridge/phone-resume-wiring.test.ts`（忙 → `E_BUSY`，暂停态放行）、`virlen-core` 的 `engine/tests.rs::run_slot_is_released_on_drop_and_on_panic`。
