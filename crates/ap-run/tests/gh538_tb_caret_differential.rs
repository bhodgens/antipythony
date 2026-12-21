//! gh #538 — uncaught-exception traceback source-caret band, byte-exact
//! differential vs the live CPython 3.14 oracle.
//!
//! CPython 3.14 prints, under each frame's echoed source line, a caret band
//! pointing at the failing expression (`    ^^^^` shapes; `~~~^^` for call
//! anchors). The band is driven by the FAILING INSTRUCTION's source span
//! plus Lib/traceback.py 3.14's `_should_show_carets` /
//! `_extract_caret_anchors_from_line_segment` machinery (the uncaught path
//! routes through `traceback._print_exception_bltin` — pythonrun.c
//! `_PyErr_Display`). Oracle dialects probed live on 3.14.7:
//!
//! - NAME-LOAD frames (NameError/UnboundLocalError whose failing
//!   instruction is a name load): band = spaces up to the identifier +
//!   `^` × len(name), shown only when text remains outside the load span
//!   (the `_should_show_carets` residual rule — a bare-name statement line
//!   shows NO band); string-literal occurrences don't band, the first
//!   out-of-string whole-identifier occurrence does.
//! - CALL frames (any frame whose line is a monoline `name(...)` call
//!   statement the exception propagated THROUGH, or a call-dispatch raise
//!   site): `~~~^^` anchors — `~` × column-of-`(` then `^` to the matching
//!   close paren — suppressed when the statement is a full-line
//!   `return call` / `name = call` (CPython's ast-parse suppression
//!   heuristic).
//!
//! OUT OF SCOPE (recorded, deferred — needs per-instruction byte-column
//! spans, which the IR is span-free of by design; threading ruff columns
//! through lowering/IR/bytecode/JIT is a cross-crate features lane):
//! binary-op two-token bands (`~~^~~~~`), subscript bracket bands
//! (`~^^^^^^`), attribute-callee call frames, f-string-interior loads,
//! multiline-expression `.+.` variants, wide-char display-width offsets
//! (AP skips the band on non-ASCII lines), and statement-shape bands
//! (for/with/unpack single-caret forms). The CPython unraisable path
//! prints NO band (verified live) — the gc009 C-21 writer stays
//! caret-free. Divergence on the deferred shapes is masked by the
//! caret-stripping normalizers the existing differential suites
//! (add_note, bc_tb) already carry.
//!
//! Probes compare FULL stderr byte-exact; both engines run the SAME temp
//! file, so absolute paths agree. Frame qualnames in every probe are
//! plain functions (`<module>`, `top`, ...) — the pre-existing method
//! qualname divergence (`C.m` vs `m`, gh #441 family) is avoided.

mod common;

use std::process::Command;

/// One probe: (tag, source). Every probe raises UNCAUGHT so the full
/// stderr report is compared byte-exact.
const PROBES: &[(&str, &str)] = &[
    // ---- name-load bands (single frame, module level) --------------------
    // plain assign: band over the name after `y = `
    ("assign", "y = undefined_x\n"),
    // call argument: band over the name inside print(...)
    ("in_call", "print(undefined_name)\n"),
    // nested call argument: band over the innermost load only
    ("nested_call_arg", "print(int(undefined_x))\n"),
    // first occurrence wins (the failing load IS the first)
    ("first_occurrence", "undefined_x + undefined_x\n"),
    // attribute base: band covers only the name, not `.attr`
    ("attr_base", "undefined_name.x\n"),
    // subscript base: band covers only the name, not `[0]`
    ("sub_base", "undefined_name[0]\n"),
    // missing callee: band over the function name itself
    ("callee", "nope_defined_anywhere(1)\n"),
    // keyword-arg VALUE load (kwarg spelling doesn't mask the band)
    ("kwarg_value", "def f(k):\n    return k\nf(k=other_missing)\n"),
    // comment after the load: band unaffected; echoed line keeps the tail
    ("comment_after", "y = undefined_x  # tail\n"),
    // tuple element
    ("tuple_elem", "y = (undefined_x,)\n"),
    // multi-target assign chain
    ("multi_target", "y = z = undefined_x\n"),
    // semicolon compound line
    ("semicolon", "q = 1; y = undefined_x\n"),
    // del of an undefined name
    ("del_missing", "del undefined_x\n"),
    // dict value
    ("dict_value", "d = {'k': undefined_x}\n"),
    // decorator expression
    ("decorator", "@undefined_x\ndef g():\n    pass\n"),
    // class base list
    ("class_base", "class C(undefined_x):\n    pass\n"),
    // starred unpack element
    ("starred", "a = [*undefined_x]\n"),
    // augassign operand
    ("aug_operand", "y = 1\ny += undefined_x\n"),
    // string-literal occurrence on the SAME line must NOT band; the real
    // load after it does
    (
        "after_str",
        "y = 'undefined_name' + undefined_name\n",
    ),
    // whole-line load (plus nothing): NO band — nothing outside the span
    ("bare_name", "undefined_name\n"),
    // bare-name statement with a trailing call: band on the load span
    ("bare_name_call", "undefined_name(1)\n"),
    // ---- call-anchor bands (~~~^^) ---------------------------------------
    // ExprStmt call raising in dispatch: full-line call NOT suppressed.
    // (Plain-name def callee; `len()` is excluded — AP's builtin arity
    // message text diverges from the oracle, a pre-existing face outside
    // this lane's caret scope.)
    ("call_exprstmt", "def g(a):\n    return a\ng()\n"),
    // ---- multi-frame chains: outer call frames band, inner name band -----
    (
        "chained_frames",
        "def top():\n    middle()\ndef middle():\n    bottom()\ndef bottom():\n    return missing_deep\n\ntop()\n",
    ),
    // name load inside a function body, called via plain-name chain
    (
        "func_body",
        "def g():\n    return something_else\n\ng()\n",
    ),
    // UnboundLocalError: band over the deleted local
    (
        "unbound_local",
        "def h():\n    x = 1\n    del x\n    print(x)\nh()\n",
    ),
    // ---- suppression shapes (full-line return/assign call => NO band) ----
    ("suppress_return", "def g(a):\n    return a\ndef f():\n    return g()\nf()\n"),
    ("suppress_assign", "def g(a):\n    return a\nx = g()\n"),
    // ---- deferred-shape disclosures (single frame, NO band in AP) --------
    // KeyError from a subscript: oracle bands `~^^^^^^`; AP doesn't (the
    // byte-exact comparison pins the DIVERGENCE so the follow-up lane's
    // flip is visible in-suite).
    ("subscript_deferred", "d = {}\nd['missing']['deep']\n"),
];

fn run_ref(py: &str, path: &std::path::Path) -> String {
    let out = common::diagnostic_env::clean_command(py)
        .arg(path)
        .output()
        .expect("spawn python3.14 oracle");
    String::from_utf8_lossy(&out.stderr).to_string()
}

fn run_ap(path: &std::path::Path) -> String {
    let bin = common::probe_bin_path();
    let actual = common::fenced_output(common::diagnostic_env::clean_command(&bin).arg(path));
    String::from_utf8_lossy(&actual.stderr).to_string()
}

/// The names AP is expected to band byte-exactly this lane.
const PINNED: &[&str] = &[
    "assign",
    "in_call",
    "nested_call_arg",
    "first_occurrence",
    "attr_base",
    "sub_base",
    "callee",
    "kwarg_value",
    "comment_after",
    "tuple_elem",
    "multi_target",
    "semicolon",
    "del_missing",
    "dict_value",
    "decorator",
    "class_base",
    "starred",
    "aug_operand",
    "after_str",
    "bare_name",
    "bare_name_call",
    "call_exprstmt",
    "chained_frames",
    "func_body",
    "unbound_local",
    "suppress_return",
    "suppress_assign",
];

/// Shapes where AP's band is intentionally absent this lane (the oracle's
/// band is disclosed-deferred): the pin asserts the divergence stays
/// exactly the missing caret line and nothing else.
const DEFERRED_NO_BAND: &[&str] = &["subscript_deferred"];

#[test]
fn name_load_caret_bands_byte_exact() {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return,
    };
    common::interpreter_gate();
    let dir = std::env::temp_dir().join(format!("gh538_caret_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("stage dir");
    let mut pinned = 0usize;
    for (tag, src) in PROBES {
        let path = dir.join(format!("{tag}.py"));
        std::fs::write(&path, src).expect("write probe");
        let expected = run_ref(py, &path);
        let actual = run_ap(&path);
        if DEFERRED_NO_BAND.contains(tag) {
            // The only allowed difference: AP lacks the oracle's caret line.
            let strip_caret = |s: &str| -> String {
                s.lines()
                    .filter(|l| {
                        let t = l.trim_start();
                        let indented = l.starts_with("    ");
                        !(indented && !t.is_empty() && t.chars().all(|c| c == '~' || c == '^'))
                    })
                    .map(|l| format!("{l}\n"))
                    .collect()
            };
            assert_ne!(expected, actual, "[{tag}] expected a caret divergence");
            assert_eq!(
                strip_caret(&actual),
                strip_caret(&expected),
                "[{tag}] divergence beyond the deferred caret line\n--- oracle ---\n{expected}\n--- ap ---\n{actual}"
            );
        } else {
            assert_eq!(
                actual, expected,
                "[{tag}] stderr mismatch\n--- oracle ---\n{expected}\n--- ap ---\n{actual}"
            );
            pinned += 1;
        }
    }
    assert_eq!(pinned, PINNED.len(), "pin count drift");
    assert_eq!(pinned + DEFERRED_NO_BAND.len(), PROBES.len());
}
