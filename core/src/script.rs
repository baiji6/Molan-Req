//! 进程内脚本引擎：JS（boa）和 Python（rustpython）。
//!
//! ## 为什么不直接塞 node / python 的可执行文件
//!
//! Android 上应用进程 `exec` 私人目录里的二进制，API 29+ 之后基本被堵死
//! （W^X + SELinux），系统镜像里也没有可用的 `libpython`。所以「内置」只有一条路：
//! 把解释器**编进核心自己**，脚本在核心进程内跑，直接交换 JSON。
//!
//! 两个引擎都是纯 Rust：JS 用 `boa_engine`，Python 用 `rustpython`。
//! Python 的标准库分两半：native 模块（`_io` 之类）在 `rustpython-stdlib`，
//! `json` / `re` / `base64` 这些是 .py 写的，在 `rustpython-pylib` 里，
//! 必须 `add_frozen(FROZEN_STDLIB)` 冻进二进制，否则 `import json` 直接报
//! `No module named 'json'`（0.9.7 CI 就是这么挂的）。
//!
//! ## 脚本约定
//!
//! `function handle(ctx)`（JS）/ `def handle(ctx)`（Python）；`ctx` 是记录快照的
//! JSON 字符串，返回值是要改的字段。脚本拿不到文件系统、网络、子进程。

use std::time::{Duration, Instant};

/// 单次脚本执行的墙钟上限。脚本是用户自己写的，死循环不能把抓包核心拖死。
pub const SCRIPT_TIMEOUT: Duration = Duration::from_millis(1500);

/// 这个运行时是不是编进核心了。
pub fn available(name: &str) -> bool {
    match name {
        "node" | "js" | "javascript" => cfg!(feature = "js"),
        "python" | "py" => cfg!(feature = "py"),
        _ => false,
    }
}

pub fn version(name: &str) -> String {
    match name {
        "node" | "js" | "javascript" if cfg!(feature = "js") => "内嵌 JS 引擎（boa 0.20）".into(),
        "python" | "py" if cfg!(feature = "py") => "内嵌 Python（RustPython 0.4）".into(),
        _ => "未内置".into(),
    }
}

/// 执行一段脚本，返回 `handle()` 的返回值（JSON 字符串）；没返回值就是空串。
pub fn run(name: &str, code: &str, input: &str) -> Result<String, String> {
    let started = Instant::now();
    let out = match name {
        "node" | "js" | "javascript" => run_js(code, input),
        "python" | "py" => run_py(code, input),
        other => return Err(format!("不认识的脚本语言：{other}")),
    };
    if started.elapsed() > SCRIPT_TIMEOUT {
        return Err(format!(
            "脚本跑超时（{} ms > {} ms），结果已丢弃",
            started.elapsed().as_millis(),
            SCRIPT_TIMEOUT.as_millis()
        ));
    }
    out
}

// ---------------------------------------------------------------------------
// JS（boa）
// ---------------------------------------------------------------------------

#[cfg(feature = "js")]
fn run_js(code: &str, input: &str) -> Result<String, String> {
    use boa_engine::{js_string, property::PropertyKey, Context, JsString, JsValue, Source};

    let mut ctx = Context::default();
    let key = PropertyKey::from(js_string!("__molan_input"));
    ctx.global_object()
        .set(key, JsValue::from(JsString::from(input)), true, &mut ctx)
        .map_err(|e| format!("注入上下文失败：{e}"))?;

    let wrapped = format!(
        r#"(function () {{
            var __input = JSON.parse(globalThis.__molan_input);
            {code}
            if (typeof handle !== 'function') return null;
            var r = handle(__input);
            return (r === undefined || r === null) ? null : JSON.stringify(r);
        }})()"#
    );
    match ctx.eval(Source::from_bytes(&wrapped)) {
        Ok(v) => {
            if v.is_null_or_undefined() {
                return Ok(String::new());
            }
            v.to_string(&mut ctx)
                .map(|s| s.to_std_string_escaped())
                .map_err(|e| format!("返回值读不出来：{e}"))
        }
        Err(e) => Err(format!("JS 执行出错：{e}")),
    }
}

#[cfg(not(feature = "js"))]
fn run_js(_code: &str, _input: &str) -> Result<String, String> {
    Err("这个构建没带 JS 引擎（core 编译时没开 js 特性）".into())
}

// ---------------------------------------------------------------------------
// Python（rustpython）
// ---------------------------------------------------------------------------

/// 包在用户脚本外面的驱动代码。
///
/// 之所以把「找 handle、判空、json.dumps」全放进 Python 里做：Rust 侧就不用碰
/// `PyObjectRef` 的 None 判断和对象内省（各版本 API 差异大，编不过就是编不过），
/// 只剩一次 `str()`。`__molan_out` 是 `None` 或 JSON 字符串。
#[cfg(feature = "py")]
const PY_DRIVER: &str = r#"
__molan_out = None
if 'handle' in dir():
    __molan_r = handle(__molan_input)
    if __molan_r is not None:
        import json as __molan_json
        __molan_out = __molan_json.dumps(__molan_r, ensure_ascii=False)
"#;

#[cfg(feature = "py")]
fn run_py(code: &str, input: &str) -> Result<String, String> {
    use rustpython_vm as rp;

    let interp = rp::Interpreter::with_init(Default::default(), |vm| {
        // native 模块（_io / _collections / _json 底层那些）
        vm.add_native_modules(rustpython_stdlib::get_module_inits());
        // 冻结的 Python 标准库（json / re / base64 这些 .py 写的）
        vm.add_frozen(rustpython_pylib::FROZEN_STDLIB);
    });
    interp.enter(|vm| {
        let scope = vm.new_scope_with_builtins();
        scope
            .globals
            .set_item("__molan_input", vm.ctx.new_str(input).into(), vm)
            .map_err(|e| py_err(vm, &e))?;
        let full = format!("{code}\n{PY_DRIVER}");
        // 语法错误是 LocatedError<CompileErrorType>，不是 Python 异常，单独转
        let code_obj = vm
            .compile(&full, rp::compiler::Mode::Exec, "<script>".to_owned())
            .map_err(|e| format!("Python 语法错误：{e}"))?;
        vm.run_code_obj(code_obj, scope.clone())
            .map_err(|e| py_err(vm, &e))?;
        let out = scope
            .globals
            .get_item("__molan_out", vm)
            .map_err(|e| py_err(vm, &e))?;
        let text = out
            .str(vm)
            .map(|s| s.as_str().to_string())
            .map_err(|e| py_err(vm, &e))?;
        if text == "None" {
            Ok(String::new())
        } else {
            Ok(text)
        }
    })
}

/// 把 Python 异常转成人话（`PyBaseException.__str__`）。
#[cfg(feature = "py")]
fn py_err(
    vm: &rustpython_vm::VirtualMachine,
    e: &rustpython_vm::builtins::PyBaseExceptionRef,
) -> String {
    use rustpython_vm::AsObject;
    let msg = e
        .as_object()
        .str(vm)
        .map(|s| s.as_str().to_string())
        .unwrap_or_else(|_| "未知异常".to_string());
    format!("Python 执行出错：{msg}")
}

#[cfg(not(feature = "py"))]
fn run_py(_code: &str, _input: &str) -> Result<String, String> {
    Err("这个构建没带 Python 解释器（core 编译时没开 py 特性）".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_language_is_rejected() {
        let e = run("ruby", "puts 1", "{}").unwrap_err();
        assert!(e.contains("不认识"), "{e}");
    }

    #[cfg(feature = "js")]
    #[test]
    fn js_script_reads_input_and_returns_patch() {
        let code = r#"
            function handle(ctx) {
              return { url: ctx.url + "&x=1" };
            }
        "#;
        let input = r#"{"url":"https://a.b/c","method":"GET"}"#;
        let out = run("js", code, input).unwrap();
        assert!(out.contains("&x=1"), "{out}");
    }

    #[cfg(feature = "js")]
    #[test]
    fn js_script_without_handle_returns_empty() {
        assert_eq!(run("js", "var a = 1 + 1;", "{}").unwrap(), "");
    }

    #[cfg(feature = "js")]
    #[test]
    fn js_syntax_error_is_reported() {
        let e = run("js", "function handle( {", "{}").unwrap_err();
        assert!(e.contains("JS 执行出错"), "{e}");
    }

    #[cfg(feature = "py")]
    #[test]
    fn py_script_reads_input_and_returns_patch() {
        let code = r#"
import json

def handle(ctx):
    c = json.loads(ctx)
    return {"url": c["url"] + "&py=1"}
"#;
        let input = r#"{"url":"https://a.b/c","method":"GET"}"#;
        let out = run("py", code, input).unwrap();
        assert!(out.contains("&py=1"), "{out}");
    }

    #[cfg(feature = "py")]
    #[test]
    fn py_script_without_handle_returns_empty() {
        assert_eq!(run("py", "x = 1 + 1", "{}").unwrap(), "");
    }

    #[cfg(feature = "py")]
    #[test]
    fn py_syntax_error_is_reported() {
        let e = run("py", "def handle(:", "{}").unwrap_err();
        assert!(e.contains("Python 语法错误"), "{e}");
    }

    #[cfg(feature = "py")]
    #[test]
    fn py_stdlib_re_is_available() {
        // 冻结标准库真的挂上了：re / base64 都能 import
        let code = r#"
import re, base64
def handle(ctx):
    return {"ok": bool(re.match("a+", "aaa")), "b": base64.b64encode(b"hi").decode()}
"#;
        let out = run("py", code, "{}").unwrap();
        assert!(out.contains("aGk="), "{out}");
    }
}