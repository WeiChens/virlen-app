//! 插件脚本的**受限求值核心**。
//!
//! 与 `security::js_rule` 共用同一套边界（每次新建 runtime / 内存上限 / 栈上限 / 中断超时 /
//! 不注入任何 host 函数），差别只在输入输出：那边进出是「一个命令字符串 + 一个布尔」，
//! 这里是**结构化 JSON 快照进、结构化 JSON 补丁出**。
//!
//! 三层防线：
//! 1. **白名单 host**：插件摸不到 fs / 进程 / 模块加载器 / 定时器（`typeof require === 'undefined'`），
//!    只能调 [`native`] 显式给的那几个（console 日志 / hash / base64 / uuid / 时间 / 阻塞 fetch /
//!    **只读插件目录**的 readText）；
//! 2. **资源上限**：内存 48 MB / 栈 1 MB / 单次超时由清单指定（10–2000 ms），超时抛**不可 catch** 的中断异常；
//! 3. **输出上限** 256 KB：插件返回值只该装「要改的那几项」，装不下整份对话历史。
//!    上限在 **JS 侧先自检**（`jsSafeUtf8` + 返回标记串），Rust 侧再兜一次：
//!    超限时若走 `eval::<String>` 回传，光构造那个 200+ KB 的 JS 字符串就要 2 倍堆内存，
//!    很容易先撞上内存上限 → 用户看到的是「内存不足」这种与真实原因无关的报错。
//!    文案必须**可操作**：告诉用户「返回了整份快照」并给出正确写法（参见 `OVERSIZE_HINT`）。
//!
//! ⚠️ 入参里**没有 `messages`**（见 `input.rs`）：整份对话历史会随上下文线性膨胀，
//!    把它塞进 JS 既没必要（插件只改头 / 提示词）又会让「历史一长就炸」。
//!
//! ⚠️ 求值必须同步完成（QuickJS runtime 不是 `Send`，跨 await 持有 `Ctx` 是 UB 级的写法）。
//! 调用方（`registry`）用 `spawn_blocking` 把整条插件链搬出 reactor，别在 async 栈上直接跑。
//!
//! ⚠️ **脚本可以写 `async`**，但整次求值仍是同步的：所有原生接口（`fetch` / `readText`）都在
//!    宿主函数里同步完成，`await` 它们的 Promise 只会排一个微任务。所以这里用
//!    `Promise::finish()` 把微任务队列**抽干**（见 `call_hook`），而不是引一套 async runtime ——
//!    后者要求 `LocalSet` + 专用线程 + 跨线程搬运 `!Send` 的 `Ctx`，代价远大于收益。
//!    代价：`await` 一个**永远不会完成**的 Promise（`new Promise(function(){})`）会得到一条
//!    明确报错，而不是永远挂着 —— 反正脚本里没有真正的异步源。

use super::native::{self, HookLog, HookNativeEnv};
use rquickjs::{Context, Function, Runtime};
use serde_json::Value;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 内存上限 48 MB。
///
/// 为什么两次上调：插件拿到的是**结构化的请求事实**，里面最长的是文本；QuickJS 内部是
/// CESU-8，一句中文在堆里占 3 字节，还要再构一份 JS 字符串与序列化结果。
/// 32 MB 在「长上下文 + 中文」时容易在插件还没做错任何事的情况下先撞堆上限，
/// 报出来的却是「内存不足」这种与真实原因无关的错 —— 这比报超限更误导人。
const MEMORY_LIMIT_BYTES: usize = 48 * 1024 * 1024;
/// 栈上限 1 MB（防 `function f(){ f() }` 这类深递归）
const MAX_STACK_BYTES: usize = 1024 * 1024;
/// 插件返回值（JSON 编码后）的上限
pub const MAX_OUTPUT_BYTES: usize = 256 * 1024;

/// 超限时追加给用户的**可操作**提示。
///
/// 返回值只该装「要改的那几项」。注意入参里本来就没 `messages`（见 `input.rs`），
/// 所以把整个 `req` 原样 `return req` 也已经不可能合出巨量数据 —— 真撞上限的是插件自己
/// 拼了个大对象（比如把全文塞进 `systemPrompt` 再返回）。
pub const OVERSIZE_HINT: &str =
    "插件只该返回要改的项（如 { headers: {...} } 或 { systemPrompt: '...' }），不要回传整份数据";

/// 一次求值的结果：结构化补丁 + 脚本自己打的日志。
///
/// 为什么要带日志一起回来：插件跑在引擎里，用户看不到它的任何输出。出问题时唯一的
/// 线索就是「它报了什么」—— 所以日志要么跟错误一起展示，要么（成功时）落到 stderr。
#[derive(Debug)]
pub struct HookRun {
    pub value: Value,
    pub logs: Vec<HookLog>,
}

/// 求值一个挂载点插件，返回它的 JSON 结果（`Value::Null` = 没返回 / 返回 null）。
///
/// `entry_fn` 是该挂载点的**入口函数名**（`entry_function` 登记表中取）。脚本里必须定义它；
/// 没定义视为「不生效」而不是错误 —— 允许用户先写半截脚本，也允许一个脚本只实现部分挂载点。
///
/// `script` 必须是**已编译的 JS**（TS 在 `ts::compile_script` 里剥完类型，`registry` 缓存它）：
/// 这里不碰 oxc，一次请求里跑 16 个插件也不该重复 parse 源码。
pub fn call_hook(
    script: &str,
    entry_fn: &str,
    input_json: &str,
    timeout: Duration,
    env: &HookNativeEnv,
) -> Result<HookRun, String> {
    // 入口函数名会被拼进源码：只接受标识符（值来自常量表，这里是防御性兜底，不是校验点）
    if entry_fn.is_empty()
        || !entry_fn
            .chars()
            .enumerate()
            .all(|(i, c)| c == '_' || c.is_ascii_alphabetic() || (i > 0 && c.is_ascii_digit()))
    {
        return Err(format!("非法的入口函数名: {entry_fn:?}"));
    }
    let rt = Runtime::new().map_err(|e| format!("QuickJS runtime 创建失败: {}", e))?;
    rt.set_memory_limit(MEMORY_LIMIT_BYTES);
    rt.set_max_stack_size(MAX_STACK_BYTES);
    // 超时预算 ⇄ 中断开关共用一份状态：`(起点, 是否生效)`。
    //
    // ⚠️ 为什么需要「是否生效」：体积自检（`jsSafeUtf8` 逐字符数 UTF-8 字节）和用户插件
    //    跑在同一次求值里，而计时器是整次求值共享的。若自检也算进预算，一个 400 KB 的
    //    返回值光「数一遍字节」就可能被 200 ms 超时打断（实测过：报 `interrupted`，
    //    与「超限」这个真实原因毫无关系）。所以预算**只为插件那一段计时**：
    //    插件开跑前 arm、返回后立刻 disarm，自检不受限。
    let deadline: Arc<Mutex<(Instant, bool)>> = Arc::new(Mutex::new((Instant::now(), false)));
    {
        let deadline = deadline.clone();
        rt.set_interrupt_handler(Some(Box::new(move || {
            let guard = match deadline.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.1 && guard.0.elapsed() >= timeout
        })));
    }
    let ctx = Context::full(&rt).map_err(|e| format!("QuickJS context 创建失败: {}", e))?;
    // 两个零能力宿主函数：只翻计时开关，读不到也改不了任何数据
    {
        let arm_state = deadline.clone();
        ctx.with(|c| {
            let f = Function::new(c.clone(), move || {
                let mut guard = match arm_state.lock() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                guard.0 = Instant::now();
                guard.1 = true;
            })
            .map_err(|e| format!("注入计时器失败: {}", e))?;
            c.globals()
                .set(JS_DEADLINE_ARM, f)
                .map_err(|e| format!("注入计时器失败: {}", e))
        })?;
    }
    {
        let state = deadline.clone();
        ctx.with(|c| {
            let f = Function::new(c.clone(), move || {
                let mut guard = match state.lock() {
                    Ok(g) => g,
                    Err(poisoned) => poisoned.into_inner(),
                };
                guard.1 = false;
            })
            .map_err(|e| format!("注入计时器失败: {}", e))?;
            c.globals()
                .set(JS_DEADLINE_DISARM, f)
                .map_err(|e| format!("注入计时器失败: {}", e))
        })?;
    }

    // 原生接口（console / virlen / fetch / readText）：装成 `__virlen*` 全局，对外形状由
    // `native::js_prelude()` 用 JS 包出来。必须在脚本 eval **之前**装。
    let logs = native::new_log_sink();
    ctx.with(|c| native::install(&c, env, timeout, logs.clone()))?;

    // `<entry>(IN)` → 归一成 null → JSON.stringify → 自检。
    //
    // 执行顺序（四段，别合并）：
    //   1. 先做输入注入准备（`IN` 字面量）+ 装上计时起点，然后**才开始跑插件**；
    //   2. 插件返回后**立刻停表**，再用自检函数数体积（不受超时约束）；
    //   3. 超限就返回固定标记串，Rust 侧按标记认，不把 200+ KB 搬回来；
    //   4. 入口是 `async` 时返回的是个 Promise，用 `Promise::finish()` 抽干微任务队列
    //      （见 `call_hook` 的模块注释：原生接口都是同步完成，所以微任务一定跑得完）。
    let source = format!(
        "{script}\n{runner}",
        script = script,
        runner = js_runner_source(entry_fn, input_json),
    );
    let full = format!(
        "{}\n{}\n{}",
        js_runtime_prelude(),
        native::js_prelude(),
        source
    );
    let encoded = ctx.with(|c| -> Result<String, String> {
        let value = match c.eval::<rquickjs::Value, _>(full.as_str()) {
            Ok(value) => value,
            Err(e) => {
                // rquickjs 的 `display` 只有 `Exception generated by QuickJS`，正文得单独取。
                // ⚠️ 这对用户很关键：脚本里写错一个变量名，报「执行失败: Exception generated by
                //    QuickJS」等于什么都没说。这里把真正的 message / stack 拼进去。
                let detail = describe_exception(&c, &e);
                return Err(format!("插件执行失败: {}{}", detail, migration_hint(&detail)));
            }
        };
        // 包装器总是返回 Promise（同步入口也走 `Promise.resolve(finish(...))`），
        // 拿不到就是内部实现出了问题 —— 不能静默当成「插件没返回」。
        let Some(promise) = value.into_promise() else {
            return Err("插件执行失败: 求值结果不是 Promise（引擎内部错误）".to_string());
        };
        match promise.finish::<String>() {
            Ok(encoded) => Ok(encoded),
            // 微任务队列空了但 Promise 还没 settle：脚本 `await` 了一个永远不会完成的 Promise。
            // 脚本里没有任何真实异步源（fetch / readText 都是同步完成的），所以这一定是写法问题。
            Err(rquickjs::Error::WouldBlock) => Err(
                "插件返回的 Promise 一直没有完成：`await` 了一个不会自己 resolve 的 Promise\
                 （脚本里没有真实异步源：fetch / readText 都是同步完成的）"
                    .to_string(),
            ),
            Err(e) => {
                let detail = describe_exception(&c, &e);
                Err(format!("插件执行失败: {}{}", detail, migration_hint(&detail)))
            }
        }
    });
    // 日志先取走：后续任何一个失败分支都要把它附在文案后面
    let logs = native::take_logs(&logs);
    let encoded = encoded.map_err(|e| with_logs(e, &logs))?;
    if encoded == OVERSIZE_SIGNAL {
        return Err(with_logs(
            format!(
                "插件返回值超过上限 {} 字节；{}",
                MAX_OUTPUT_BYTES, OVERSIZE_HINT
            ),
            &logs,
        ));
    }
    // 兜底：JS 侧自检只认合法字符串（插件若改掉了 `JSON.stringify`，这里仍然拦得住）
    if encoded.len() > MAX_OUTPUT_BYTES {
        return Err(with_logs(
            format!(
                "插件返回值 {} 字节，超过上限 {} 字节；{}",
                encoded.len(),
                MAX_OUTPUT_BYTES,
                OVERSIZE_HINT
            ),
            &logs,
        ));
    }
    let value = serde_json::from_str::<Value>(&encoded)
        .map_err(|e| with_logs(format!("插件返回值不是合法 JSON: {}", e), &logs))?;
    Ok(HookRun { value, logs })
}

/// 把脚本日志附在错误文案后面（最多 10 条）。
///
/// 插件出错时用户能看到的只有这行字：「它走到哪一步了」
/// 比一句`x is not defined`重要得多。
fn with_logs(message: String, logs: &[HookLog]) -> String {
    if logs.is_empty() {
        return message;
    }
    let mut out = message;
    out.push_str("\n脚本日志：");
    for log in logs.iter().take(10) {
        out.push('\n');
        out.push_str("  ");
        out.push_str(&log.line());
    }
    if logs.len() > 10 {
        out.push_str(&format!("\n  …（共 {} 条）", logs.len()));
    }
    out
}

/// 生成执行入口函数的那段引擎代码。
///
/// 四点约定：
/// 1. **同步入口到头来也是 Promise**：`Promise.resolve(finish(v))` 让 Rust 侧只有一条路径
///    （`Promise::finish()`），不必分男女。`finish` 在同步入口下是**立即执行**的，
///    所以计数自检仍在原来的位置（插件一返回就数，不被微任务拖到超时之后）。
/// 2. **`undefined` / `false` / `0` 归一成 null**：入口函数的返回值要么是对象要么是 null，
///    其它值一律当「什么都不改」。
/// 3. **入口不存在不是错误**：只写了一半的脚本、只实现部分挂载点的插件都很正常。
/// 4. **`thenable` 才当异步**：返回值是个普通对象（补丁）时不能去嗅 `then`，否则一个
///    名字就叫 `then` 的字段会把结果搞丢。
fn js_runner_source(entry_fn: &str, input_json: &str) -> String {
    format!(
        r#";(function () {{
  var IN = {input};
  {arm}
  function finish(v) {{
    var s = JSON.stringify(v || null);
    {disarm}
    {guard}
    return s;
  }}
  var out = (typeof {entry} === 'function') ? {entry}(IN) : null;
  if (out && typeof out.then === 'function') {{ return Promise.resolve(out).then(finish); }}
  return Promise.resolve(finish(out));
}})()"#,
        input = js_safe_json(input_json),
        entry = entry_fn,
        arm = js_arm_timer(JS_DEADLINE_ARM),
        disarm = js_disarm_timer(JS_DEADLINE_DISARM),
        guard = js_size_guard(MAX_OUTPUT_BYTES),
    )
}

/// 老脚本踩到「契约已移除的字段」时补一句迁移提示。
///
/// `messages` 在 v1 后期被移出快照（理由见 `input.rs`），旧脚本会得到
/// `cannot read property 'Symbol.iterator' of undefined` —— 这句话本身指向不明，
/// 用户根本猜不出是自己那句 `for (const m of req.messages)` 的锅。
fn migration_hint(detail: &str) -> &'static str {
    if detail.contains("Symbol.iterator") {
        "（`request.before` 的入参已不含 messages：本挂载点只能读/改 headers 与 systemPrompt；\
         消息级处理将走独立挂载点，只带最新一条消息）"
    } else {
        ""
    }
}

/// 把一次求值失败说清楚：优先用 JS 侧真正的异常正文，取不到再退回 `display`。
///
/// 为什么值得单独一个函数：`rquickjs::Error` 的 `Display` 对任何 JS 异常都只输出
/// `Exception generated by QuickJS` —— 脚本写错变量名时用户完全无从下手。
fn describe_exception(ctx: &rquickjs::Ctx<'_>, e: &rquickjs::Error) -> String {
    if !e.is_exception() {
        return e.to_string();
    }
    let value = ctx.catch();
    if value.is_undefined() || value.is_null() {
        return e.to_string();
    }
    // 异常可能是 Error 对象（有 message/stack），也可能是任意抛出值（字符串 / 数字）
    if let Some(obj) = value.as_object() {
        let message = obj
            .get::<_, Option<String>>("message")
            .ok()
            .flatten()
            .unwrap_or_default();
        let stack = obj
            .get::<_, Option<String>>("stack")
            .ok()
            .flatten()
            .unwrap_or_default();
        if !message.is_empty() {
            return if stack.is_empty() {
                message
            } else {
                format!("{} ({})", message, first_stack_frame(&stack))
            };
        }
    }
    match value.get::<String>() {
        Ok(s) if !s.is_empty() => s,
        _ => e.to_string(),
    }
}

/// 只留栈里第一帧（`eval_script:12:5`），完整栈对用户是噪音
fn first_stack_frame(stack: &str) -> String {
    stack
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("at <eval>"))
        .unwrap_or("")
        .to_string()
}

/// 注入到每次求值之前的小工具。
///
/// 两个函数，**都跑在插件之外**（不占插件的超时预算）：
///
/// * `jsSafeUtf8(s)` —— 按 **UTF-8 字节** 算一段 JS 字符串的长度。
///   QuickJS 内部是 CESU-8/WTF-8：非 BMP 字符（emoji 等）占 6 字节，而 `s.length` 只算 2，
///   直接用 `s.length` 做上限判断会低估一半。逐码位累加，与 Rust 侧 `String::len()` 同一口径。
/// * `DEADLINE_ARM` / `DEADLINE_DISARM` —— 给 Rust 侧的中断处理器装 / 卸计时（见 `call_hook`）。
///   零 host：只是调 Rust 注入的函数，不碰任何宿主能力。
fn js_runtime_prelude() -> &'static str {
    // ⚠️ 用 r##"…"##：函数体里有 `"#` 序列（字符串结束后的 `#`），
    //    写 r#"…"# 会被提前截断，编译期不报错但求值必然抛异常。
    r##"function jsSafeUtf8(s) {
  if (typeof s !== 'string') return 0;
  var n = 0;
  for (var i = 0; i < s.length; i++) {
    var c = s.charCodeAt(i);
    if (c < 0x80) n += 1;
    else if (c < 0x800) n += 2;
    else if (c >= 0xd800 && c <= 0xdbff) { n += 4; i++; }
    else n += 3;
  }
  return n;
}"##
}

/// 生成「装上计时」的片段：**插件从这里开始计超时**。
///
/// 调的是 Rust 注入的 `JS_DEADLINE_ARM()` —— 它把共享状态里的 `armed` 置 true 并刷新起点。
/// 用宿主函数而不是在 JS 里记时间戳：`Date` 在受限 runtime 里不保证可用（不注入 host 能力时
/// 连 `Date.now` 都可能被裁剪），而且只有 Rust 侧知道 `Instant` 的单调时钟。
fn js_arm_timer(fn_name: &str) -> String {
    format!("{fn_name}();")
}

/// 生成「卸下计时」的片段：插件返回后立刻停表，后续自检不占预算（见 `call_hook` 的注释）。
fn js_disarm_timer(fn_name: &str) -> String {
    format!("{fn_name}();")
}

/// 生成 JS 侧的体积自检片段（此时 `var s` 已是序列化结果）。
///
/// 超限就把 `s` 换成 [`OVERSIZE_SIGNAL`] 直接返回 —— 不抛异常（见该常量上的说明）。
fn js_size_guard(max_bytes: usize) -> String {
    format!(
        "if (jsSafeUtf8(s) > {max}) return {signal};",
        max = max_bytes,
        signal = serde_json::to_string(OVERSIZE_SIGNAL).expect("常量必然可序列化"),
    )
}

/// 计时开关的宿主函数名（注入到 JS 全局，由 `call_hook` 里的 `Function::new` 提供）。
const JS_DEADLINE_ARM: &str = "__virlenDeadlineArm";
const JS_DEADLINE_DISARM: &str = "__virlenDeadlineDisarm";
/// 超限信号：自检失败时 JS 侧**原样返回**这个串，Rust 侧整串比较。
///
/// 不用 `throw` 的原因：rquickjs 的异常 `display` 只有一句
/// `Exception generated by QuickJS`，正文得再 `exception()` 捞一次（脆且绕）。
/// 走返回值判定，一次求值只产生一个确定结果，也不受插件自己 `catch` 的影响。
const OVERSIZE_SIGNAL: &str = "\u{1}virlen-hook-output-too-large\u{1}";

/// 把任意 JSON 文本变成可安全嵌进 JS 源码的一段字面量。
///
/// 只用补 `U+2028` / `U+2029`：ES2019 之前它们是非法行终止符，而 `serde_json` 不转义它们。
fn js_safe_json(json: &str) -> String {
    if json.contains('\u{2028}') || json.contains('\u{2029}') {
        return json
            .replace('\u{2028}', "\\u2028")
            .replace('\u{2029}', "\\u2029");
    }
    json.to_string()
}

#[cfg(test)]
mod tests {
    use super::super::config::ENTRY_ON_REQUEST;
    use super::*;

    const T: Duration = Duration::from_millis(200);

    /// 插件目录（`readText` 的根）：每个用例自己建一个，互不影响
    fn env_in(dir: &std::path::Path) -> HookNativeEnv {
        std::fs::create_dir_all(dir).expect("建插件目录");
        HookNativeEnv {
            hooks_dir: dir.to_path_buf(),
        }
    }

    fn temp_env(tag: &str) -> HookNativeEnv {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!("virlen-hooks-rt-{tag}-{stamp}"));
        env_in(&dir)
    }

    fn run(script: &str, input: &str) -> Result<Value, String> {
        call_hook(script, ENTRY_ON_REQUEST, input, T, &temp_env("run")).map(|run| run.value)
    }

    /// 在同一个受限 runtime 里取 `jsSafeUtf8` 的结果（只为验证字节口径，不参与生产路径）
    fn ctx_len_of(text: &str) -> i64 {
        let rt = Runtime::new().expect("runtime");
        let ctx = Context::full(&rt).expect("ctx");
        let src = format!(
            "{}\n;jsSafeUtf8({})",
            js_runtime_prelude(),
            serde_json::to_string(text).expect("序列化")
        );
        ctx.with(|c| c.eval::<i64, _>(src)).expect("求值")
    }
    #[test]
    fn structured_in_and_out() {
        let out = run(
            "function onRequest(req) { return { headers: { 'X-Org': req.sessionId } } }",
            r#"{"sessionId":"s-1"}"#,
        )
        .expect("应成功");
        assert_eq!(out["headers"]["X-Org"], "s-1");
    }

    /// 没定义入口函数（半截脚本 / 这个插件没实现这个点）→ null，不当作错误
    #[test]
    fn missing_entry_function_is_not_an_error() {
        assert!(run("const a = 1", "{}").unwrap().is_null());
        assert!(call_hook("function onToolBefore(){}", ENTRY_ON_REQUEST, "{}", T, &temp_env("missing"))
            .unwrap()
            .value
            .is_null());
    }

    /// 不同挂载点各自调自己的入口函数：同一份脚本里的两个入口不会互相触发
    #[test]
    fn each_hook_point_calls_its_own_entry() {
        let script = "function onRequest() { return { from: 'request' } }\nfunction onToolBefore() { return { from: 'tool' } }";
        assert_eq!(
            call_hook(script, ENTRY_ON_REQUEST, "{}", T, &temp_env("each"))
                .unwrap()
                .value["from"],
            "request"
        );
        assert_eq!(
            call_hook(script, "onToolBefore", "{}", T, &temp_env("each"))
                .unwrap()
                .value["from"],
            "tool"
        );
    }

    /// 入口名是拼进源码的：非标识符一律拒绝（防御性，真实取值来自常量表）
    #[test]
    fn invalid_entry_name_is_rejected_before_eval() {
        for bad in ["", "a b", "a;block()", "1abc"] {
            assert!(
                call_hook("function onRequest(){}", bad, "{}", T, &temp_env("bad")).is_err(),
                "应拒绝 {bad:?}"
            );
        }
    }

    #[test]
    fn returning_undefined_becomes_null() {
        assert!(run("function onRequest() { return undefined }", "{}").unwrap().is_null());
        assert!(run("function onRequest() { return 0 }", "{}").unwrap().is_null());
        assert!(run("function onRequest() { return false }", "{}").unwrap().is_null());
    }

    /// 能力边界：**没有** fs / 进程 / 模块加载器 / 定时器；**有**白名单的 console / virlen / fetch
    ///
    /// 两边都要钉：只钉「没有」会把插件写死（日志打不了、签名算不了），
    /// 只钉「有」则漏掉「哪天不小心把 require 也递出去了」。
    #[test]
    fn only_whitelisted_host_capabilities_are_exposed() {
        let out = run(
            "function onRequest() { return { leaks: [
                typeof require, typeof process, typeof module, typeof globalThis.process,
                typeof setTimeout, typeof setInterval, typeof XMLHttpRequest, typeof window,
                typeof Deno, typeof __TAURI__
            ] } }",
            "{}",
        )
        .unwrap();
        for value in out["leaks"].as_array().unwrap() {
            assert_eq!(value, "undefined", "不应暴露 host 能力: {out}");
        }
        // 白名单必须真的在（否则用户照着文档写 `virlen.hash` 会得到 undefined）
        let has = run(
            "function onRequest() { return {
                log: typeof console.log,
                hash: typeof virlen.hash,
                b64: typeof virlen.base64.encode,
                uuid: typeof virlen.uuid,
                now: typeof virlen.now,
                stamp: typeof virlen.timestampMs,
                read: typeof virlen.readText,
                fetch: typeof fetch,
                virlenFetch: typeof virlen.fetch,
                ok: /密码/.test('密码:1') && typeof JSON.stringify === 'function'
            } }",
            "{}",
        )
        .unwrap();
        for key in [
            "log", "hash", "b64", "uuid", "now", "stamp", "read", "fetch", "virlenFetch",
        ] {
            assert_eq!(has[key], "function", "缺少原生接口 {key}: {has}");
        }
        assert_eq!(has["ok"], true, "纯 JS 内建不能被削: {has}");
    }

    /// 脚本可以是 `async`：`await` 完的返回值必须被真的等到（否则 async 入口恒不生效）
    #[test]
    fn async_entry_function_is_awaited() {
        let out = run(
            "async function onRequest(req) {\n  const n = await Promise.resolve(41)\n  return { headers: { 'X-N': String(n + 1) } }\n}",
            "{}",
        )
        .unwrap();
        assert_eq!(out["headers"]["X-N"], "42");
    }

    /// `async` 里抛的错不能被当成「正常返回」吞掉
    #[test]
    fn async_rejection_is_reported() {
        let err = run(
            "async function onRequest() { await Promise.resolve(); throw new Error('异步炸了') }",
            "{}",
        )
        .expect_err("reject 必须报错");
        assert!(err.contains("异步炸了"), "要带上真实异常: {err}");
    }

    /// `await` 一个永远不会完成的 Promise：立即报错，而不是挂到进程退出
    #[test]
    fn await_that_never_resolves_is_a_clear_error() {
        let began = Instant::now();
        let err = run(
            "function onRequest() { return new Promise(function () {}) }",
            "{}",
        )
        .expect_err("永远不 settle 必须报错");
        assert!(err.contains("一直没有完成"), "文案要说清原因: {err}");
        assert!(began.elapsed() < Duration::from_secs(2), "不该等到超时");
    }

    /// 日志：成功时要交回调用方，失败时要附在错误后来又
    #[test]
    fn console_logs_are_collected_and_attached_to_errors() {
        let ran = call_hook(
            "function onRequest() { console.warn('看一下', { a: 1 }); return { headers: {} } }",
            ENTRY_ON_REQUEST,
            "{}",
            T,
            &temp_env("log-ok"),
        )
        .expect("应成功");
        assert_eq!(ran.logs.len(), 1, "日志要回来: {:?}", ran.logs);
        assert_eq!(ran.logs[0].level, "warn");
        assert_eq!(ran.logs[0].text, "看一下 {\"a\":1}");

        let err = run(
            "function onRequest() { console.log('走到第二步'); throw new Error('炸') }",
            "{}",
        )
        .expect_err("必须报错");
        assert!(err.contains("炸"), "真实异常要在: {err}");
        assert!(
            err.contains("[log] 走到第二步"),
            "失败时必须带脚本日志（用户只能靠它知道插件跑到哪了）: {err}"
        );
    }

    /// `virlen.readText` 走的是插件目录：同目录的词典读得到，目录外读不到
    #[test]
    fn read_text_is_available_inside_the_plugin_dir() {
        let env = temp_env("read");
        std::fs::write(env.hooks_dir.join("words.txt"), "违规词").expect("写词典");
        let ran = call_hook(
            "function onRequest() { return { headers: { 'X-Word': virlen.readText('words.txt') } } }",
            ENTRY_ON_REQUEST,
            "{}",
            T,
            &env,
        )
        .expect("应成功");
        assert_eq!(ran.value["headers"]["X-Word"], "违规词");

        let err = call_hook(
            "function onRequest() { virlen.readText('../../secret.txt'); return null }",
            ENTRY_ON_REQUEST,
            "{}",
            T,
            &env,
        )
        .expect_err("越界读必须报错");
        assert!(err.contains("插件目录"), "要说明只能读插件目录: {err}");
    }

    /// 死循环必须在**有界时间**内返回 Err（不能拖住对话）
    #[test]
    fn infinite_loop_is_interrupted() {
        let began = Instant::now();
        let r = run("function onRequest() { while (true) {} }", "{}");
        let elapsed = began.elapsed();
        assert!(r.is_err(), "死循环必须返回 Err");
        assert!(elapsed < Duration::from_secs(5), "中断应在超时量级内生效，实际 {elapsed:?}");
    }

    /// 无限分配必须被内存上限拦住
    #[test]
    fn memory_limit_stops_runaway_allocation() {
        let r = run(
            "function onRequest() { const a = []; while (true) { a.push('x'.repeat(100000)) } }",
            "{}",
        );
        assert!(r.is_err(), "无限分配必须返回 Err");
    }

    /// 返回超大对象 → 超过输出上限，按错误处理（否则 IPC 与内存会被打爆）。
    ///
    /// ⚠️ 错误文案必须**说清怎么修**：真实踩坑场景是插件 `return req`（把整份请求快照当返回值），
    /// 用户只看「超过上限」根本不知道该改什么。
    #[test]
    fn oversized_output_is_rejected() {
        let r = run(
            "function onRequest() { return { big: 'x'.repeat(400 * 1024) } }",
            "{}",
        );
        let err = r.expect_err("超限输出必须被拒绝");
        assert!(
            err.contains(&MAX_OUTPUT_BYTES.to_string()),
            "错误里要带上限数值: {err}"
        );
        assert!(err.contains(OVERSIZE_HINT), "错误里要带可操作提示: {err}");
    }

    /// **回归用例**：插件原样 `return req` 现在应当**成功**（x-opencode-session 的写法）。
    ///
    /// 历史原因：快照里曾经带整份 messages，上下文一长，返回值必然 > 256 KB，
    /// 报「插件返回值 265929 字节，超过上限 262144 字节」。
    /// 现在快照不含 messages（`input.rs`），快照体积与历史长度无关 → 这种写法天然安全。
    #[test]
    fn returning_whole_snapshot_is_ok_and_size_independent() {
        // 模拟真实快照：有 headers / systemPrompt 等，唯独没有 messages
        let big_prompt = "长".repeat(4096);
        let input = format!(
            "{{\"sessionId\":\"s-1\",\"systemPrompt\":\"{big_prompt}\",\"headers\":{{}},\"messageCount\":500,\"tools\":[]}}"
        );
        let out = call_hook(
            "function onRequest(req) { req.headers['x-opencode-session'] = req.sessionId; return req }",
            ENTRY_ON_REQUEST,
            &input,
            T,
            &temp_env("whole"),
        )
        .expect("整份快照回传必须成功");
        assert_eq!(out.value["headers"]["x-opencode-session"], "s-1");
    }

    /// 真超限（插件自己拼了个巨大返回值）仍要报**可操作**的错，而不是内存不足。
    #[test]
    fn huge_payload_reports_size_guard_not_oom() {
        let err = run(
            "function onRequest() { return { systemPrompt: 'x'.repeat(400 * 1024) } }",
            "{}",
        )
        .expect_err("超限必须被拦");
        assert!(err.contains("超过上限"), "应命中体积自检: {err}");
        assert!(err.contains(OVERSIZE_HINT), "应给出可操作提示: {err}");
        assert!(
            !err.to_lowercase().contains("memory"),
            "不该退化成内存不足: {err}"
        );
    }

    /// 边界：刚好等于上限要放行（不能因为多算一个字节就把合法插件打死）
    #[test]
    fn output_at_the_limit_is_accepted() {
        // 返回值 = `{"big":"<n 个 x>"}`，JSON 编码后长度 = n + len(`{"big":""}`) = n + 10
        let n = MAX_OUTPUT_BYTES - 10;
        let out = run(
            &format!("function onRequest() {{ return {{ big: 'x'.repeat({n}) }} }}"),
            "{}",
        )
        .expect("等于上限必须放行");
        assert_eq!(out["big"].as_str().map(str::len), Some(n));
    }

    /// `jsSafeUtf8` 必须按 UTF-8 字节算（非 BMP 字符 4 字节，不是 `s.length` 的 2）
    #[test]
    fn js_utf8_length_matches_rust() {
        let text = "中文🙂a";
        let got: i64 = ctx_len_of(text);
        assert_eq!(got as usize, text.len(), "JS 侧字节数必须与 Rust 的 len() 一致");
    }

    /// 中文 / 引号 / 反斜杠 / 换行必须原样进插件（走 JSON 字面量注入）
    #[test]
    fn non_ascii_input_is_injected_safely() {
        let out = run(
            "function onRequest(req) { return { text: req.text } }",
            r#"{"text":"中文 \"引号\" \\ 反斜杠\n换行"}"#,
        )
        .unwrap();
        assert_eq!(out["text"], "中文 \"引号\" \\ 反斜杠\n换行");
    }

    /// 每次求值都是新 runtime：跨请求状态不残留
    #[test]
    fn state_does_not_leak_between_runs() {
        let script = "globalThis.__n = (globalThis.__n || 0) + 1; function onRequest() { return { n: globalThis.__n } }";
        assert_eq!(run(script, "{}").unwrap()["n"], 1);
        assert_eq!(run(script, "{}").unwrap()["n"], 1);
    }
}
