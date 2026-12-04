//! 插件脚本的 **TypeScript → JavaScript** 编译（用户写 `.ts`，QuickJS 跑剥掉类型后的 JS）。
//!
//! 为什么用 oxc 而不是「自己写个正则剥类型」：类型语法不是正则能覆盖的（泛型、`satisfies`、
//! 条件类型、`as const`、枚举、参数装饰器……），剥错一处就是运行期 `SyntaxError`，而报出来的
//! 位置还指向一个用户没写过的行。oxc 的 parser 是 TS 官方语义的实现，剥完直接 codegen。
//!
//! ## 边界（别指望这里做类型检查）
//! * **这里只做语法层**：parse（带全部 TS 语法）→ 剥类型 → 输出 JS。
//! * **类型错误由编辑器负责**（Monaco 的 TS 语言服务 + 注入的 `.d.ts`，见 `src/monaco/tsService.ts`）。
//!   oxc 没有类型检查器，任何「这里应该报 red squiggle」的期待都不该落在本模块。
//! * **不做 ESLint**：`any` / `@ts-ignore` 一律放行 —— 是否算「类型纪律」由各人自己定，
//!   引擎不该因为一个 `as any` 就拒绝跑脚本。
//!
//! ## 三条纪律
//! 1. **没有任何模块系统**：脚本是「一堆函数声明 + 顶层常量」，`import` / `export` 一律报错
//!    （QuickJS 里没有 loader，放行只会变成运行期 `undefined`）。报错文案得说清这一点。
//! 2. **诊断必须带行列**：`第 3 行第 12 列：…` 才能让用户在编辑器里直接跳过去；
//!    只给「Parse errors: …」等于什么都没说。
//! 3. **诊断条数有上限**：一个写坏的大括号能引发几十条连锁错误，全列出来只会盖住第一条真错误。
//!
//! ⚠️ 语义诊断（`SemanticBuilder` 的 `.errors`）**故意不采信**：它会把一些 TS 允许的写法
//!    （重复 `var`、`with` 之类）也标成错误，误报一次用户就会觉得「插件明明能跑，它偏说不行」。
//!    scanner 的错误已经在 parse 阶段报全了，剩下的交给运行期。

use std::fmt;
use std::path::Path;

use oxc_allocator::Allocator;
use oxc_ast::ast::Statement;
use oxc_codegen::Codegen;
use oxc_parser::Parser;
use oxc_semantic::SemanticBuilder;
use oxc_span::SourceType;
use oxc_transformer::{TransformOptions, Transformer, TypeScriptOptions};

/// 一次编译最多报几条诊断（连锁错误会盖住真正的第一条）
pub const MAX_DIAGNOSTICS: usize = 5;

/// 一条编译诊断（`line` / `column` 都是 **1 基**，与编辑器一致）
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptDiagnostic {
    pub line: u32,
    pub column: u32,
    pub message: String,
}

impl fmt::Display for ScriptDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "第 {} 行第 {} 列：{}", self.line, self.column, self.message)
    }
}

impl ScriptDiagnostic {
    /// 给 IPC 用的结构化形状（前端在编辑器下方直接渲染这几项）
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "line": self.line,
            "column": self.column,
            "message": self.message,
        })
    }
}

/// 把一段 TS 脚本编译成可直接喂给 QuickJS 的 JS。
///
/// 失败时返回**全部**（最多 [`MAX_DIAGNOSTICS`] 条）诊断，而不是第一条 —— 用户一次改完更省事。
/// 空脚本编译成空串（`""` 也能求值，只是没有入口函数 → 该挂载点不生效）。
pub fn compile_script(source: &str) -> Result<String, Vec<ScriptDiagnostic>> {
    let allocator = Allocator::default();
    // `SourceType::ts()` = 非模块的 TS（没有 `.tsx` / JSX：插件脚本不该有 JSX）
    let parsed = Parser::new(&allocator, source, SourceType::ts()).parse();

    let mut diagnostics = Vec::new();
    collect(&parsed.errors, source, &mut diagnostics);
    // 非模块的 TS 语法**不会**把 import / export 当解析错误（oxc 会照单全收，codegen 也照写），
    // 但 QuickJS 的 `eval` 一看到 import 就直接 SyntaxError —— 必须在编译期就说清楚。
    collect_module_syntax(&parsed.program.body, source, &mut diagnostics);
    if !diagnostics.is_empty() {
        return Err(finish(diagnostics));
    }

    let mut program = parsed.program;
    // 作用域信息是转换器插桩（enum → 对象、namespace → IIFE）时定位绑定用的
    let semantic = SemanticBuilder::new().with_excess_capacity(2.0).build(&program);
    let scoping = semantic.semantic.into_scoping();

    let options = TransformOptions {
        typescript: TypeScriptOptions {
            // 常量枚举直接内联成字面量：少一个运行期对象，也少一次属性查找
            optimize_const_enums: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let transformed = Transformer::new(&allocator, Path::new(SCRIPT_FILE_NAME), &options)
        .build_with_scoping(scoping, &mut program);
    collect(&transformed.errors, source, &mut diagnostics);
    if !diagnostics.is_empty() {
        return Err(finish(diagnostics));
    }

    Ok(Codegen::new().build(&program).code)
}

/// 编译失败时的**唯一文案**（registry / 命令层共用一份，错误提示才不会两处不一致）
pub fn compile_error_text(diagnostics: &[ScriptDiagnostic]) -> String {
    let body = diagnostics
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("；");
    format!("脚本编译失败：{body}")
}

/// 转换器需要的「文件名」（只影响报错里的 source 名，不影响输出）
const SCRIPT_FILE_NAME: &str = "hook.ts";

fn finish(mut diagnostics: Vec<ScriptDiagnostic>) -> Vec<ScriptDiagnostic> {
    if diagnostics.len() > MAX_DIAGNOSTICS {
        diagnostics.truncate(MAX_DIAGNOSTICS);
    }
    diagnostics
}

/// 检测模块语法（`import` / `export`）并给出**中文可操作**诊断。
///
/// 实测（oxc 0.116）：`SourceType::ts()` 下 `import { x } from './x'` 既不报解析错误，
/// 也会被 codegen 原样写出来 —— 于是错误被推迟到运行期，变成一句 `SyntaxError: unexpected token`，
/// 位置还指向 eval 的包裹代码。这类错误在编译期就能确定，没理由留给运行期。
fn collect_module_syntax(body: &[Statement<'_>], source: &str, out: &mut Vec<ScriptDiagnostic>) {
    for statement in body {
        let span = match statement {
            Statement::ImportDeclaration(decl) => Some(decl.span),
            Statement::ExportAllDeclaration(decl) => Some(decl.span),
            Statement::ExportDefaultDeclaration(decl) => Some(decl.span),
            Statement::ExportNamedDeclaration(decl) => Some(decl.span),
            _ => None,
        };
        let Some(span) = span else { continue };
        let (line, column) = line_col(source, span.start);
        out.push(ScriptDiagnostic {
            line,
            column,
            message: "插件脚本没有模块系统：不要用 import / export，直接在本文件里定义函数与常量"
                .to_string(),
        });
        if out.len() >= MAX_DIAGNOSTICS {
            return;
        }
    }
}

/// 把 oxc 的诊断折成本模块的结构（offset → 行列，并把几条常见英文错误补上中文提示）
fn collect(errors: &[oxc_diagnostics::OxcDiagnostic], source: &str, out: &mut Vec<ScriptDiagnostic>) {
    for error in errors {
        if out.len() >= MAX_DIAGNOSTICS {
            return;
        }
        // 取第一个 label 的起点：那才是「真正出问题的那一格」
        let offset = error
            .labels
            .as_ref()
            .and_then(|labels| labels.first())
            .map(|label| label.offset() as u32)
            .unwrap_or(0);
        let (line, column) = line_col(source, offset);
        out.push(ScriptDiagnostic {
            line,
            column,
            message: explain(&error.message),
        });
    }
}

/// 几条高频错误补一句「怎么改」。原文是英文，且只说现象不说解法。
///
/// * `import` / `export` → 脚本没有模块系统（QuickJS 里没有 loader，放行也只会是 `undefined`）；
/// * `await` → 入口可以写成 `async`，但顶层 await 不行（脚本是被 eval 的一段源码，不是模块）。
fn explain(message: &str) -> String {
    if message.contains("outside a module") {
        return format!(
            "{message}（插件脚本没有模块系统：不要用 import / export，直接在本文件里定义函数与常量）"
        );
    }
    if message.contains("await") && message.contains("async") {
        return format!("{message}（可以把入口写成 async function onRequest()，但脚本顶层不能 await）");
    }
    message.to_string()
}

/// 字节偏移 → (行, 列)，都从 1 开始。
///
/// 列按 **字符** 数（用户看到的是字符，不是 UTF-8 字节）；中文一行写 20 个字，按字节算会报成第 60 列。
fn line_col(source: &str, offset: u32) -> (u32, u32) {
    let limit = (offset as usize).min(source.len());
    let mut line = 1u32;
    let mut column = 1u32;
    for (index, ch) in source.char_indices() {
        if index >= limit {
            break;
        }
        if ch == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compiled(ts: &str) -> String {
        compile_script(ts).unwrap_or_else(|e| panic!("应能编译: {e:?}"))
    }

    /// 核心用途：类型标注被剥掉，函数体原样保留
    #[test]
    fn type_annotations_are_stripped() {
        let js = compiled(
            "interface Req { sessionId: string }\ntype Patch = { headers?: Record<string, string> } | null\n\
             function onRequest(req: Req): Patch {\n  return { headers: { 'X-Id': req.sessionId } }\n}",
        );
        assert!(!js.contains("interface"), "interface 必须消失: {js}");
        assert!(!js.contains("type Patch"), "类型别名必须消失: {js}");
        assert!(!js.contains(": Req"), "参数标注必须消失: {js}");
        assert!(!js.contains(": Patch"), "返回值标注必须消失: {js}");
        assert!(js.contains("function onRequest(req)"), "函数签名要留下: {js}");
        assert!(js.contains("X-Id"), "实现要原样保留: {js}");
    }

    /// 泛型 / `as` / `satisfies` / 非空断言：TS 里很自然，剥完必须是合法 JS
    #[test]
    fn modern_type_syntax_is_handled() {
        let js = compiled(
            "function pick<T>(list: T[], index: number): T | undefined { return list[index] }\n\
             const raw = '{\"a\":1}' as string\n\
             const conf = { strict: true } satisfies Record<string, boolean>\n\
             function onRequest(req: unknown) {\n  const id = (req as { id?: string }).id!\n  return { headers: { 'X-Id': id } }\n}",
        );
        assert!(!js.contains("satisfies"), "satisfies 必须消失: {js}");
        assert!(!js.contains(" as string"), "as 断言必须消失: {js}");
        assert!(!js.contains("id!"), "非空断言必须消失: {js}");
    }

    /// 枚举是**运行期**结构：不是简单删除，要真的转成对象（否则脚本里 `Level.High` 是 undefined）
    #[test]
    fn enums_become_runtime_objects() {
        let js = compiled("enum Level { Low = 'low', High = 'high' }\nfunction onRequest() { return { l: Level.High } }");
        assert!(js.contains("Level"), "枚举名要留下: {js}");
        assert!(js.contains("high"), "成员值要留下: {js}");
        assert!(!js.contains("enum "), "enum 关键字必须消失: {js}");
    }

    /// 纯 JS 脚本必须继续能跑（老插件是 `.js`，不该因为改成 TS 编译就报错）
    #[test]
    fn plain_javascript_still_compiles() {
        let js = compiled("function onRequest(req) { var a = 1; // 注释\n return { headers: { 'X-A': String(a) } } }");
        assert!(js.contains("function onRequest"), "实际输出: {js}");
        assert!(js.contains("X-A"), "实际输出: {js}");
    }

    /// 空脚本：编译成空串（「先建插件、后写脚本」是正常流程）。
    ///
    /// ⚠️ 注释会被 codegen **原样保留**（连同它的换行）—— 这对行号是好事：
    ///    运行期异常的 `eval:12:5` 与用户看到的 TS 行号基本能对上。
    #[test]
    fn empty_script_compiles_to_empty() {
        assert_eq!(compiled("").trim(), "");
        let only_comment = compiled("\n\n// 只有注释\n");
        assert!(only_comment.contains("只有注释"), "注释保留: {only_comment}");
        assert!(!only_comment.contains("function"), "没有可执行代码: {only_comment}");
    }

    /// 语法错误必须带**准确行列**（用户靠它跳过去）
    #[test]
    fn syntax_error_reports_line_and_column() {
        let errs = compile_script("function onRequest(req) {\n  return { a: }\n}").expect_err("必须报错");
        assert_eq!(errs.len(), 1, "不该产生连锁错误: {errs:?}");
        assert_eq!(errs[0].line, 2, "错在第 2 行: {errs:?}");
        assert!(errs[0].column >= 12, "列要指向右花括号附近: {errs:?}");
        // Display 文案要被 registry / 命令层直接用，形状钉住
        let text = errs[0].to_string();
        assert!(text.starts_with("第 2 行第 "), "文案形状: {text}");
    }

    /// 中文行里的列按**字符**算，不是 UTF-8 字节（否则报第 40 列，用户找不到）
    #[test]
    fn column_counts_characters_not_bytes() {
        let errs = compile_script("const 名字 = '值'\nconst b = ;").expect_err("必须报错");
        let line2 = errs.iter().find(|e| e.line == 2).expect("第 2 行应有诊断");
        assert_eq!(line2.column, 11, "`;` 在第 11 列: {errs:?}");
    }

    /// 模块语法必须被明确拒绝，并说清「插件没有模块系统」
    #[test]
    fn module_syntax_is_rejected_with_hint() {
        let errs = compile_script("import { x } from './x'\nfunction onRequest() { return x }")
            .expect_err("import 必须报错");
        let text = compile_error_text(&errs);
        assert!(
            text.contains("没有模块系统"),
            "文案要说明原因，不能只说 outside a module: {text}"
        );
    }

    /// 连锁错误要有上限（一个没闭合的括号能引发几十条）
    #[test]
    fn diagnostics_are_capped() {
        let broken = "function onRequest( {\n".repeat(20);
        let errs = compile_script(&broken).expect_err("必须报错");
        assert!(errs.len() <= MAX_DIAGNOSTICS, "最多 {MAX_DIAGNOSTICS} 条: {}", errs.len());
    }

    /// 编译耗时要有数（每次脚本改动只编译一次，但它发生在请求路径上，不能是几十毫秒）
    #[test]
    fn compile_is_fast_enough_for_the_request_path() {
        let script = "function onRequest(req) { return { headers: { 'X-Id': req.sessionId } } }\n".repeat(40);
        let began = std::time::Instant::now();
        let js = compiled(&script);
        let elapsed = began.elapsed();
        assert!(!js.is_empty());
        assert!(
            elapsed < std::time::Duration::from_millis(50),
            "4KB 脚本编译应在毫秒级，实际 {elapsed:?}"
        );
    }
}
