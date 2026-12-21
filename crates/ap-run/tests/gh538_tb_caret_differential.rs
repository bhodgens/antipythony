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
    // ---- lane 2: BinOp bands (operator-anchored two-token shapes) --------
    ("bin_plain", "x = 1 + None\n"),
    ("bin_strcat", "x = \"a\" + None\n"),
    ("bin_mul", "x = None * 2\n"),
    ("bin_pow", "x = 1 ** None\n"),
    ("bin_floordiv", "x = 1 // None\n"),
    ("bin_shift", "x = 1 << None\n"),
    ("bin_zerodiv", "x = 1 / 0\n"),
    ("bin_lt", "x = {} < None\n"),
    ("bin_chain_left", "x = None < 1 < 2\n"),
    ("bin_chain_right", "x = 5 < None < 2\n"),
    ("bin_in_call", "print(1 + None)\n"),
    ("bin_in_if", "if 1 + None:\n    pass\n"),
    ("bin_paren_left", "x = (1 + 2) * None\n"),
    ("bin_nospace", "x = 1+None\n"),
    ("bin_unary", "x = -None\n"),
    ("bin_semicolon", "x = 1 + None ; y = 2\n"),
    ("bin_str_op", "x = '+' + None\n"),
    ("bin_comment", "x = 1 + None  # c\n"),
    ("bin_func_body", "def f():\n    return 1 + None\nf()\n"),
    ("bin_eq_rhs", "x = 1 == None + None\n"),
    ("bin_chain_fail_first", "x = 1 + None + 3\n"),
    ("bin_chain_fail_second", "x = 1 + 2 + None\n"),
    ("bin_mul_chain", "x = 1 * 2 * None\n"),
    ("bin_tight_fail", "x = 1 + 2 * None\n"),
    ("bin_pow_chain", "x = 2 ** 3 ** None\n"),
    // ---- lane 2: Subscript bands -----------------------------------------
    ("sub_key_str", "d = {}\nd['k']\n"),
    ("sub_key_int", "d = {}\nd[7]\n"),
    ("sub_key_none", "d = {}\nd[None]\n"),
    ("sub_key_tuple", "d = {}\nd[(1, 2)]\n"),
    ("sub_key_quote", "d = {}\nd[\"it's\"]\n"),
    ("sub_key_chain", "d = {'a': {}}\nd['a']['b']\n"),
    ("sub_idx", "lst = [1,2,3]\nlst[3]\n"),
    ("sub_idx_assign", "lst = [1,2,3]\nx = lst[3] + 1\n"),
    ("sub_idx_assign_stmt", "lst = [1,2,3]\nlst[3] = 4\n"),
    ("sub_idx_str", "lst = [1,2,3]\nlst['a']\n"),
    ("sub_idx_none", "lst = [1,2,3]\nlst[None]\n"),
    ("sub_slice", "lst = [1,2,3]\nlst['a':None]\n"),
    ("sub_key_spaces", "d = {}\nx = d['k'] [ 'deep' ]\n"),
    ("sub_tuple_oob", "x = (1, 2)[3]\n"),
    ("sub_in_call", "d = {}\nprint(d['k'])\n"),
    // ---- lane 2: Attribute-callee bands -----------------------------------
    ("attr_call", "obj = 5\nobj.nope()\n"),
    ("attr_bare_stmt", "obj = 5\nobj.nope\n"),
    ("attr_assign", "obj = 5\nx = obj.nope + 1\n"),
    ("attr_in_call", "obj = 5\nprint(obj.nope)\n"),
    ("attr_chain_fail1", "obj = 5\nobj.nope.attr2\n"),
    ("attr_paren", "obj = 5\n(obj.nope)\n"),
    ("attr_in_func", "obj = 5\ndef f():\n    return obj.nope\nf()\n"),
    ("attr_semicolon", "obj = 5\nobj.nope; obj.nope\n"),
    // ---- lane 2: for/with statement bands ---------------------------------
    ("for_int", "for x in 5:\n    pass\n"),
    ("for_none", "for x in None:\n    pass\n"),
    ("for_float", "for x in 1.5:\n    pass\n"),
    ("for_class", "class C: pass\nfor x in C:\n    pass\n"),
    ("for_name", "n = 5\nfor x in n:\n    pass\n"),
    ("for_paren", "for x in (5):\n    pass\n"),
    ("with_int", "with 5:\n    pass\n"),
    ("with_none", "with None:\n    pass\n"),
    ("with_as", "with 5 as x:\n    pass\n"),
    ("with_name", "n = 5\nwith n:\n    pass\n"),
    // ---- lane 2: unpack bands ---------------------------------------------
    ("un_few", "a, b, c = (1, 2)\n"),
    ("un_few4", "a, b, c, d = [1,2]\n"),
    ("un_few_str", "a, b, c = 'xy'\n"),
    ("un_many_range", "a, b = range(5)\n"),
    ("un_noniter", "a, b = 5\n"),
    ("un_noniter_paren", "(a, b) = 5\n"),
    ("un_noniter_list", "[a, b] = 5\n"),
    ("un_noniter_star", "a, *b = 5\n"),
    ("un_noniter_elem", "a, (b, c) = [1, 2]\n"),
    ("un_noniter_elem2", "(a, (b, c)) = [1, 2]\n"),
    ("un_few_paren", "(a, (b, c)) = [1]\n"),
    // lane 2 promotion: the original lane-1 deferred KeyError probe is now
    // banded byte-exactly (index-literal repr match on the leftmost
    // candidate with prior chain base).
    ("subscript_deferred", "d = {}\nd['missing']['deep']\n"),
    // lane-2 deferrals: text/anchor evidence AP can't derive from source:
    // non-literal KeyError keys, unpack
    // too-many `got N` clause (AP omits it — a MESSAGE face; only
    // got-less too-many shapes pin), del-subscript IndexError
    // message divergence (a MESSAGE face, not a caret face), multi-item
    // with (a non-
    // literal earlier item may succeed), SyntaxWarning-bearing shapes.
    ("def_key_nonliteral", "d = {}\nx = 5\nd[x]\n"),
    ("def_with_multi", "with 5, 6:\n    pass\n"),
    ("def_sub_chain_first_ok", "lst = [[1,2,3]]\nlst[0][9]\n"),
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
    // lane 2
    "bin_plain",
    "bin_strcat",
    "bin_mul",
    "bin_pow",
    "bin_floordiv",
    "bin_shift",
    "bin_zerodiv",
    "bin_lt",
    "bin_chain_left",
    "bin_chain_right",
    "bin_in_call",
    "bin_in_if",
    "bin_paren_left",
    "bin_nospace",
    "bin_unary",
    "bin_semicolon",
    "bin_str_op",
    "bin_comment",
    "bin_func_body",
    "bin_eq_rhs",
    "bin_chain_fail_first",
    "bin_chain_fail_second",
    "bin_mul_chain",
    "bin_tight_fail",
    "bin_pow_chain",
    "sub_key_str",
    "sub_key_int",
    "sub_key_none",
    "sub_key_tuple",
    "sub_key_quote",
    "sub_key_chain",
    "sub_idx",
    "sub_idx_assign",
    "sub_idx_assign_stmt",
    "sub_idx_str",
    "sub_idx_none",
    "sub_slice",
    "sub_key_spaces",
    "sub_tuple_oob",
    "sub_in_call",
    "attr_call",
    "attr_bare_stmt",
    "attr_assign",
    "attr_in_call",
    "attr_chain_fail1",
    "attr_paren",
    "attr_in_func",
    "attr_semicolon",
    "for_int",
    "for_none",
    "for_float",
    "for_class",
    "for_name",
    "for_paren",
    "with_int",
    "with_none",
    "with_as",
    "with_name",
    "un_few",
    "un_few4",
    "un_few_str",
    "un_many_range",
    "un_noniter",
    "un_noniter_paren",
    "un_noniter_list",
    "un_noniter_star",
    "un_noniter_elem",
    "un_noniter_elem2",
    "un_few_paren",
    "subscript_deferred",
];

/// Shapes where AP's band is intentionally absent this lane (the oracle's
/// band is disclosed-deferred): the pin asserts the divergence stays
/// exactly the missing caret line and nothing else.
const DEFERRED_NO_BAND: &[&str] = &[
    "def_key_nonliteral",
    "def_with_multi",
    "def_sub_chain_first_ok",
];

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
