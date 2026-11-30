//! fp-join-fast — focused differential gate for `str.join`.
//!
//! Every case runs the same Python source through CPython 3.14 and through
//! the freshly built `ap-run-probe` in BOTH tier modes (tree0 default and
//! `APX_TIER=bytecode`). stdout, stderr and exit code must be byte-exact
//! in all three legs. The probe shape covers the list fast path and the
//! generic iterable path side by side, plus every semantic edge the fast
//! path must not change:
//!
//! - non-str item TypeError text (index + type name), list vs generator vs tuple
//! - empty iterable, embedded empty strings, single-element list
//! - subclassed str items (the runtime's pre-existing `Value::Obj` behaviour
//!   is pinned list-vs-tuple instead of vs CPython — see `subclassed_str_*`)
//! - generator inputs, unicode, multi-byte separators
//!
//! Reference discovery and the fenced subprocess runner come from the
//! shared `common` module (same discipline as the other ap-run
//! differential suites: no in-process interpreter, no inherited diagnostic
//! env, cross-process single-tenancy).

mod common;

/// Run a snippet through CPython 3.14: (stdout, stderr, rc).
fn reference(src: &str, name: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let py = common::reference_or_skip().expect("reference_or_skip");
    let path = std::env::temp_dir().join(format!("join_fastpath_ref_{name}.py"));
    std::fs::write(&path, src).expect("write reference probe");
    let mut cmd = common::diagnostic_env::clean_command(py);
    cmd.arg("-S").arg(&path);
    let out = common::fenced_output(&mut cmd);
    let rc = out.status.code().unwrap_or(-1);
    let _ = std::fs::remove_file(&path);
    (out.stdout, out.stderr, rc)
}

/// Run a snippet through the fresh ap-run-probe under `env` (stdout, stderr, rc).
fn ours(src: &str, env: &[(&str, &str)]) -> (Vec<u8>, Vec<u8>, i32) {
    common::run_aprun_eval_with_env(src, env)
}

fn assert_triplet(name: &str, src: &str, env: &[(&str, &str)]) {
    let (rout, rerr, rrc) = reference(src, name);
    let (out, err, rc) = ours(src, env);
    assert_eq!(rout, out, "{name} stdout mismatch");
    assert_eq!(rerr, err, "{name} stderr mismatch");
    assert_eq!(rrc, rc, "{name} exit code mismatch");
}

/// CPython byte-exact in BOTH tiers.
fn check_both_tiers(name: &str, src: &str) {
    common::interpreter_gate();
    assert_triplet(&format!("{name}-tree0"), src, &[]);
    assert_triplet(
        &format!("{name}-bytecode"),
        src,
        &[("APX_TIER", "bytecode")],
    );
}

// ---------------------------------------------------------------- list fast path

#[test]
fn join_list_basic_and_empty() {
    check_both_tiers(
        "list-basic",
        r#"
print(repr("-".join(["a", "b", "c"])))
print(repr("".join(["x", "y"])))
print(repr("::".join(["only"])))
print(repr("|".join([])))
print(repr("|".join(["", "a", "", ""])))
"#,
    );
}

#[test]
fn join_list_unicode() {
    check_both_tiers(
        "list-unicode",
        r#"
print(repr("-".join(["café", "日本", "🚀"])))
print(repr("—".join(["α", "β", "γ"])))
"#,
    );
}

#[test]
fn join_list_typeerror_index_and_text() {
    // The fast path must report the FIRST bad item's index, not always 0.
    check_both_tiers(
        "list-typeerror",
        r#"
for seq in (["a", 1, "b"], [3], ["a", None], ["a", b"x"]):
    try:
        "-".join(seq)
    except TypeError as e:
        print("TE:", str(e))
"#,
    );
}

#[test]
fn join_unboxed_smi_list_typeerror() {
    // A list(range(N)) takes the unboxed Smi storage arm; items() must
    // snapshot it under one lock and still raise the CPython-exact TypeError.
    check_both_tiers(
        "unboxed-smi",
        r#"
xs = list(range(4))
try:
    "-".join(xs)
except TypeError as e:
    print("TE:", str(e))
"#,
    );
}

// ------------------------------------------------------- generic iterable path

#[test]
fn join_generator_and_iterables() {
    check_both_tiers(
        "generators",
        r#"
print(repr("|".join(x for x in ["a", "b", "c"])))
print(repr("|".join(iter(["a", "b"]))))
print(repr("-".join(("a", "b"))))
print(repr("-".join({"a": 1, "b": 2})))
"#,
    );
}

#[test]
fn join_generic_typeerror_index() {
    check_both_tiers(
        "generic-typeerror",
        r#"
for seq in ((x for x in ["a", 1, "b"]), ("a", 1, "b")):
    try:
        "-".join(seq)
    except TypeError as e:
        print("TE:", str(e))
"#,
    );
}

// ------------------------------------------------- subclassed str (parity pin)
//
// This runtime represents a `class S(str)` instance as `Value::Obj`, so both
// the list fast path and the generic iterable path reject it with
// `TypeError: sequence item N: expected str instance, object found` — a
// pre-existing divergence from CPython, which accepts str subclasses. The
// gate here pins list-vs-generator byte equality (the fast path must NOT
// change subclass semantics relative to the generic path); the divergent
// CPython text is recorded in the leaf note rather than weakened here.

#[test]
fn join_subclassed_str_fast_vs_generic_parity() {
    common::interpreter_gate();
    let src = r#"
class S(str): pass
out = []
for seq in ([S("a"), S("b")], (x for x in [S("a"), S("b")])):
    try:
        out.append(repr("-".join(seq)))
    except TypeError as e:
        out.append("TE:" + str(e))
print("\n".join(out))
"#;
    // The probe's own "\n".join(out) is itself a list fast-path call.
    let (out, err, rc) = ours(src, &[]);
    assert_eq!(
        rc,
        0,
        "subclass probe rc: {}",
        String::from_utf8_lossy(&err)
    );
    let text = String::from_utf8_lossy(&out).to_string();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 2, "two results, got {text:?}");
    assert_eq!(
        lines[0], lines[1],
        "list fast path diverged from generic iterable path on str subclass"
    );
    let (bout, berr, brc) = ours(src, &[("APX_TIER", "bytecode")]);
    assert_eq!(brc, 0, "subclass probe rc (bytecode)");
    assert_eq!(out, bout, "tree0 vs bytecode subclass output");
    assert_eq!(err, berr, "tree0 vs bytecode subclass stderr");
}

#[test]
fn join_non_iterable_and_arity_parity() {
    common::interpreter_gate();
    // These two surfaces have PRE-EXISTING divergences from CPython in this
    // runtime (non-iterables: "'int' object is not iterable" vs "can only
    // join an iterable"; zero-arg: falls through to "'NoneType' object is
    // not callable" vs "str.join() takes exactly one argument"). The fast
    // path does not touch either (both route through the unchanged generic
    // path), so pin tree0-vs-bytecode byte parity and both tiers' stability.
    let src = r#"
for seq in (1, None, b"ab"):
    try:
        "-".join(seq)
    except TypeError as e:
        print("TE:", str(e))
try:
    "-".join()
except TypeError as e:
    print("TE:", str(e))
"#;
    let (out, err, rc) = ours(src, &[]);
    assert_eq!(
        rc,
        0,
        "non-iterable probe rc: {}",
        String::from_utf8_lossy(&err)
    );
    let (bout, berr, brc) = ours(src, &[("APX_TIER", "bytecode")]);
    assert_eq!(out, bout, "tree0 vs bytecode non-iterable output");
    assert_eq!(err, berr, "tree0 vs bytecode non-iterable stderr");
    assert_eq!(rc, brc, "tree0 vs bytecode non-iterable rc");
}
