//! 插件脚本的**受限求值核心**。
//!
//! 与 `security::js_rule` 共用同一套边界（每次新建 runtime / 内存上限 / 栈上限 / 中断超时 /
//! 不注入任何 host 函数），差别只在输入输出：那边进出是「一个命令字符串 + 一个布尔」，
//! 这里是**结构化 JSON 快照进、结构化 JSON 补丁出**。
//!
//! 三层防线：
//! 1. **零 host**：插件摸不到 fs / 网络 / 定时器 / 模块加载器（`typeof require === 'undefined'`）；
//! 2. **资源上限**：内存 32 MB / 栈 512 KB / 单次超时由清单指定（10–2000 ms），超时抛**不可 catch** 的中断异常；
//! 3. **输出上限** 256 KB：插件返回「整份历史」时不至于把内存与 IPC 一起打爆。
//!
//! ⚠️ 求值必须同步完成（QuickJS runtime 不是 `Send`，跨 await 持有 `Ctx` 是 UB 级的写法）。
//! 调用方（`registry`）用 `spawn_blocking` 把整条插件链搬出 reactor，别在 async 栈上直接跑。

use rquickjs::{Context, Runtime};
use serde_json::Value;
use std::time::{Duration, Instant};

/// 内存上限。比 `js_rule` 的 16 MB 宽一档：插件要拿着整份消息快照跑正则。
const MEMORY_LIMIT_BYTES: usize = 32 * 1024 * 1024;
/// 栈上限（防 `function f(){ f() }` 这类深递归）
const MAX_STACK_BYTES: usize = 512 * 1024;
/// 插件返回值（JSON 编码后）的上限
pub const MAX_OUTPUT_BYTES: usize = 256 * 1024;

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
    let start = Instant::now();
    let rt = Runtime::new().map_err(|e| format!("QuickJS runtime 创建失败: {}", e))?;
    rt.set_memory_limit(MEMORY_LIMIT_BYTES);
    rt.set_max_stack_size(MAX_STACK_BYTES);
    // 超时 → 返回 true → QuickJS 抛不可 catch 的中断异常 → 下方 Err → 按清单的 onError 策略处理
    rt.set_interrupt_handler(Some(Box::new(move || start.elapsed() >= timeout)));
    let ctx = Context::full(&rt).map_err(|e| format!("QuickJS context 创建失败: {}", e))?;

    // `<entry>(x) || null`：`undefined` / `false` / `0` 都归一成 null（插件只可能返回对象）。
    // 整体 `JSON.stringify` 而不是逐个属性取值：返回值的形状检查只留在 Rust 侧一处。
    let source = format!(
        "{script}\n;JSON.stringify(typeof {entry} === 'function' ? ({entry}({input}) || null) : null)",
        script = script,
        entry = entry_fn,
        input = js_safe_json(input_json),
    );
    let encoded: String = ctx.with(|c| {
        c.eval::<String, _>(source)
            .map_err(|e| format!("插件执行失败: {}", e))
    })?;

    if encoded.len() > MAX_OUTPUT_BYTES {
        return Err(format!(
            "插件返回值 {} 字节，超过上限 {} 字节",
            encoded.len(),
            MAX_OUTPUT_BYTES
        ));
    }
    serde_json::from_str::<Value>(&encoded)
        .map_err(|e| format!("插件返回值不是合法 JSON: {}", e))
}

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

    /// 返回超大对象 → 超过输出上限，按错误处理（否则 IPC 与内存会被打爆）
    #[test]
    fn oversized_output_is_rejected() {
        let r = run(
            "function onRequest() { return { big: 'x'.repeat(400 * 1024) } }",
            "{}",
        );
        assert!(r.is_err(), "超过 {} 字节的输出必须被拒绝", MAX_OUTPUT_BYTES);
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
