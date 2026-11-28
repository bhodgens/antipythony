//! Bughunt interp/frontend fix pins (source-only wave).
//!
//! Each test is a differential probe: run under CPython 3.14 AND under the
//! ap-run tree-walking executor; stdout bytes + exit code must match
//! byte-exactly (S-06-1/S-06-2). Covers the 7 verified defects:
//!   A5b/N1  yield-from a GENERATOR + gi.throw: sub-generator except runs.
//!   A7      generator `return 42` in except then throw -> StopIteration(42);
//!           close() on a generator that yields again -> RuntimeError.
//!   A8      module-scope `*a, b = [1,2,3]` then `a='new'` prints `new`.
//!   A9      `[(lambda: x)() for x in range(3)]` -> [0,1,2] (no NameError).
//!   F2      `0x1_0000_0000_0000_0000 % 1000` -> 616 (no SystemError).
//!   F5      `len(rf"\ud800")` -> 6 (raw f-string keeps the backslash-u).
//!   F9      `x=1; def f(): x=2; del x; print(x)` -> UnboundLocalError.

use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static PROBE_SEQ: AtomicU64 = AtomicU64::new(0);

mod common;

fn run_reference(py: &str, src: &str) -> (Vec<u8>, i32) {
    let dir = std::env::temp_dir().join(format!(
        "aprun-interpfix-{}-{}",
        std::process::id(),
        PROBE_SEQ.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("bughunt_interpfix.rs:34");
    let path = dir.join("probe.py");
    std::fs::write(&path, src).expect("bughunt_interpfix.rs:36");
    let out = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn reference python");
    let _ = std::fs::remove_dir_all(&dir);
    (out.stdout, out.status.code().unwrap_or(-1))
}

fn run_aprun(src: &str) -> (Vec<u8>, i32) {
    let (out, _err, code) = common::run_aprun_eval(src);
    (out, code)
}

fn assert_differential(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    let (ref_out, ref_exit) = run_reference(py, src);
    let (ap_out, ap_exit) = run_aprun(src);
    assert_eq!(
        String::from_utf8_lossy(&ap_out),
        String::from_utf8_lossy(&ref_out),
        "{name}: stdout diverges from CPython 3.14\n--- source ---\n{src}"
    );
    assert_eq!(
        ap_exit, ref_exit,
        "{name}: exit code diverges\n--- source ---\n{src}"
    );
}

// A5b/N1: yield-from a GENERATOR object + throw(ValueError): the
// sub-generator's except must run (PEP-380 throw delegation).
#[test]
fn a5b_yieldfrom_gen_throw_runs_sub_except() {
    common::interpreter_gate();
    assert_differential(
        "yield-from generator throw delegates to sub",
        "def sub():\n\
         \x20   try:\n\
         \x20       yield 1\n\
         \x20       yield 2\n\
         \x20   except ValueError as e:\n\
         \x20       print('sub except ran', e)\n\
         \x20       yield 99\n\
         def outer():\n\
         \x20   yield from sub()\n\
         g = outer()\n\
         print('next', next(g))\n\
         try:\n\
         \x20   g.throw(ValueError('boom'))\n\
         \x20   print('no raise')\n\
         except BaseException as e:\n\
         \x20   print('outer got', type(e).__name__)\n",
    );
}

// A7: `return 42` inside the except that absorbed the throw -> throw()
// surfaces StopIteration(42), not an empty StopIteration.
#[test]
fn a7_throw_return_value_is_stopiteration_value() {
    common::interpreter_gate();
    assert_differential(
        "throw after return-in-except carries value",
        "def g():\n\
         \x20   try:\n\
         \x20       yield 1\n\
         \x20   except ValueError:\n\
         \x20       return 42\n\
         x = g()\n\
         print(next(x))\n\
         try:\n\
         \x20   x.throw(ValueError('e'))\n\
         except BaseException as e:\n\
         \x20   print(type(e).__name__, e.value)\n",
    );
}

// A7: close() on a generator that catches GeneratorExit and yields again
// must raise RuntimeError('generator ignored GeneratorExit').
#[test]
fn a7_close_ignored_generatorexit_raises_runtimeerror() {
    common::interpreter_gate();
    assert_differential(
        "close on generator that yields again",
        "def h():\n\
         \x20   try:\n\
         \x20       yield 1\n\
         \x20   except GeneratorExit:\n\
         \x20       yield 2\n\
         y = h()\n\
         print(next(y))\n\
         try:\n\
         \x20   y.close()\n\
         \x20   print('no raise')\n\
         except BaseException as e:\n\
         \x20   print(type(e).__name__, e)\n",
    );
}

// A8: module-scope starred unpack then reassign must print the new value.
#[test]
fn a8_module_starred_unpack_then_reassign() {
    common::interpreter_gate();
    assert_differential(
        "module starred unpack then global reassign",
        "*a, b = [1, 2, 3]\nprint(a, b)\na = 'new'\nprint(a)\n",
    );
}

// A9: lambda inside a listcomp must capture the loop variable (no NameError).
#[test]
fn a9_lambda_in_listcomp_captures_var() {
    common::interpreter_gate();
    assert_differential(
        "lambda in listcomp captures loop var",
        "f = [(lambda: x)() for x in range(3)]\nprint(f)\n",
    );
}

// F2: a hex literal that overflows u64 must fold modulo correctly.
#[test]
fn f2_big_hex_literal_mod() {
    common::interpreter_gate();
    assert_differential(
        "big hex literal modulo",
        "print(0x1_0000_0000_0000_0000 % 1000)\nprint(0x1_0000_0000_0000_0000)\n",
    );
}

// F5: raw f-string keeps the backslash-u verbatim (6 chars, not a lone
// surrogate).
#[test]
fn f5_raw_fstring_surrogate_len() {
    common::interpreter_gate();
    assert_differential(
        "raw f-string surrogate length",
        "print(len(rf\"\\ud800\"))\nprint(len(f\"\\ud800\"))\nprint(len(r\"\\ud800\"))\nprint(len(\"\\ud800\"))\n",
    );
}

// F9: del of a function-local then read must be UnboundLocalError, not a
// global read.
#[test]
fn f9_del_local_then_read_unboundlocal() {
    common::interpreter_gate();
    assert_differential(
        "del local then read is UnboundLocalError",
        "x = 1\n\
         def f():\n\
         \x20   x = 2\n\
         \x20   del x\n\
         \x20   print(x)\n\
         try:\n\
         \x20   f()\n\
         except BaseException as e:\n\
         \x20   print(type(e).__name__)\n",
    );
}
