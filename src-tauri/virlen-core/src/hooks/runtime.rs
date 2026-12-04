//! 插件脚本的**受限求值核心**。
//!
//! 与 `security::js_rule` 共用同一套边界（每次新建 runtime / 内存上限 / 栈上限 / 中断超时 /
//! 不注入任何 host 函数），差别只在输入输出：那边进出是「一个命令字符串 + 一个布尔」，
//! 这里是**结构化 JSON 快照进、结构化 JSON 补丁出**。
//!
//! 三层防线：
//! 1. **零 host**：插件摸不到 fs / 网络 / 定时器 / 模块加载器（`typeof require === 'undefined'`）；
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

/// 求值一个挂载点插件，返回它的 JSON 结果（`Value::Null` = 没返回 / 返回 null）。
///
/// `entry_fn` 是该挂载点的**入口函数名**（`entry_function` 登记表中取）。脚本里必须定义它；
/// 没定义视为「不生效”而不是错误 —— 允许用户先写半截脚本，也允许一个脚本只实现部分挂载点。
pub fn call_hook(
    script: &str,
    entry_fn: &str,
    input_json: &str,
    timeout: Duration,
) -> Result<Value, String> {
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

    // `<entry>(x) || null`：`undefined` / `false` / `0` 都归一成 null（插件只可能返回对象）。
    //
    // 执行顺序（三段，别合并）：
    //   1. 先做输入注入准备（`IN` 字面量）+ 装上计时起点，然后**才开始跑插件**；
    //   2. 插件返回后**立刻停表**，再用自检函数数体积（不受超时约束）；
    //   3. 超限就返回固定标记串，Rust 侧按标记认，不把 200+ KB 搬回来。
    let source = format!(
        "{script}\n;(function(){{const IN = {input};\n{arm}\nvar v = (typeof {entry} === 'function' ? ({entry}(IN) || null) : null);\nvar s = JSON.stringify(v);\n{disarm}\n{guard}\nreturn s}})()",
        script = script,
        entry = entry_fn,
        input = js_safe_json(input_json),
        arm = js_arm_timer(JS_DEADLINE_ARM),
        disarm = js_disarm_timer(JS_DEADLINE_DISARM),
        guard = js_size_guard(MAX_OUTPUT_BYTES),
    );
    let full = format!("{}\n{}", js_runtime_prelude(), source);
    let encoded = ctx.with(|c| match c.eval::<String, _>(full.as_str()) {
        Ok(v) => Ok(v),
        Err(e) => {
            // rquickjs 的 `display` 只有 `Exception generated by QuickJS`，正文得单独取。
            // ⚠️ 这对用户很关键：脚本里写错一个变量名，报「执行失败: Exception generated by
            //    QuickJS」等于什么都没说。这里把真正的 message / stack 拼进去。
            let detail = describe_exception(&c, &e);
            Err(format!("插件执行失败: {}{}", detail, migration_hint(&detail)))
        }
    })?;
    if encoded == OVERSIZE_SIGNAL {
        return Err(format!(
            "插件返回值超过上限 {} 字节；{}",
            MAX_OUTPUT_BYTES, OVERSIZE_HINT
        ));
    }
    // 兜底：JS 侧自检只认合法字符串（插件若改掉了 `JSON.stringify`，这里仍然拦得住）
    if encoded.len() > MAX_OUTPUT_BYTES {
        return Err(format!(
            "插件返回值 {} 字节，超过上限 {} 字节；{}",
            encoded.len(),
            MAX_OUTPUT_BYTES,
            OVERSIZE_HINT
        ));
    }
    serde_json::from_str::<Value>(&encoded)
        .map_err(|e| format!("插件返回值不是合法 JSON: {}", e))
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

    fn run(script: &str, input: &str) -> Result<Value, String> {
        call_hook(script, ENTRY_ON_REQUEST, input, T)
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
        assert!(call_hook("function onToolBefore(){}", ENTRY_ON_REQUEST, "{}", T)
            .unwrap()
            .is_null());
    }

    /// 不同挂载点各自调自己的入口函数：同一份脚本里的两个入口不会互相触发
    #[test]
    fn each_hook_point_calls_its_own_entry() {
        let script = "function onRequest() { return { from: 'request' } }\nfunction onToolBefore() { return { from: 'tool' } }";
        assert_eq!(
            call_hook(script, ENTRY_ON_REQUEST, "{}", T).unwrap()["from"],
            "request"
        );
        assert_eq!(
            call_hook(script, "onToolBefore", "{}", T).unwrap()["from"],
            "tool"
        );
    }

    /// 入口名是拼进源码的：非标识符一律拒绝（防御性，真实取值来自常量表）
    #[test]
    fn invalid_entry_name_is_rejected_before_eval() {
        for bad in ["", "a b", "a;block()", "1abc"] {
            assert!(call_hook("function onRequest(){}", bad, "{}", T).is_err(), "应拒绝 {bad:?}");
        }
    }

    #[test]
    fn returning_undefined_becomes_null() {
        assert!(run("function onRequest() { return undefined }", "{}").unwrap().is_null());
        assert!(run("function onRequest() { return 0 }", "{}").unwrap().is_null());
        assert!(run("function onRequest() { return false }", "{}").unwrap().is_null());
    }

    /// 无 host 能力：插件不是「可信脚本」，不能自带 fs / 网络 / 定时器
    #[test]
    fn no_host_functions_are_exposed() {
        let out = run(
            "function onRequest() { return { leaks: [
                typeof require, typeof process, typeof fetch,
                typeof setTimeout, typeof console, typeof globalThis.process
            ] } }",
            "{}",
        )
        .unwrap();
        for v in out["leaks"].as_array().unwrap() {
            assert_eq!(v, "undefined", "不应暴露 host 能力");
        }
        // 纯 JS 内建必须可用，否则屏蔽词脚本写不了
        let builtins = run(
            "function onRequest() { return { ok: /密码/.test('密码:1') && typeof JSON.stringify === 'function' } }",
            "{}",
        )
        .unwrap();
        assert_eq!(builtins["ok"], true);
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
        )
        .expect("整份快照回传必须成功");
        assert_eq!(out["headers"]["x-opencode-session"], "s-1");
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
