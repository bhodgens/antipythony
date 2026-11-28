//! FP-SPLIT-FUSE differential pin: str.split/rsplit must remain byte-exact
//! after fusing the intermediate Vec<String> into the final Vec<Value>.
//!
//! Each probe runs the SAME source under CPython 3.14.7 (reference) and
//! antipythony in BOTH dispatch tiers — tree-walker (`APX_TIER=0`) and
//! bytecode (`APX_TIER=bytecode`) — and requires byte-identical
//! stdout + stderr + exit code. The per-child env is applied by
//! `common::run_aprun_eval_with_env`, which scrubs inherited diagnostic
//! variables first, so a leaked APX_TIER_STATS line cannot false-RED the gate.
//!
//! Scope: the fused `pystr split/rsplit` arm is exercised via str-literal
//! receivers (the `Value::Str` fast path this leaf changes). Pre-existing
//! engine gaps OUTSIDE this arm — wrong-type separator raises ValueError
//! instead of CPython's TypeError, and str-subclass method dispatch is
//! missing — are recorded in the leaf note and NOT pinned here; pinning
//! them would gate unrelated code this leaf may not edit.

mod common;

fn run_reference(py: &str, src: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let out = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("reference python3.14");
    (out.stdout, out.stderr, out.status.code().unwrap_or(-1))
}

/// Compare one source across the reference and both our tiers.
fn check(name: &str, src: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // AP_REQUIRE_REFERENCE unset: local convenience skip
    };
    let (ref_out, ref_err, ref_rc) = run_reference(py, src);
    for tier in ["0", "bytecode"] {
        let (out, err, rc) =
            common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
        assert_eq!(
            (ref_rc, &ref_out, &ref_err),
            (rc, &out, &err),
            "split-fuse probe {name} tier {tier}: observable mismatch\n\
             ref rc={ref_rc} out={} err={}\n\
             ours rc={rc} out={} err={}",
            String::from_utf8_lossy(&ref_out),
            String::from_utf8_lossy(&ref_err),
            String::from_utf8_lossy(&out),
            String::from_utf8_lossy(&err),
        );
    }
}

/// Default/whitespace arm, separators, trailing separator, empty input,
/// unicode, and maxsplit shapes — incl. rsplit ordering.
#[test]
fn split_fuse_core_shapes() {
    common::interpreter_gate();
    check(
        "core",
        r#"
print("a-b-c".split("-"))
print("a-b-c".split("-", 1))
print("a-b-c".rsplit("-", 1))
print("a,b,,c".split(","))
print("a,b,c,".split(","))
print("".split(","))
print("".split())
print("  a  b\tc\n d  ".split())
print("  a  b\tc\n d  ".split(None, 2))
print("  a  b\tc\n d  ".rsplit(None, 2))
print("a b c".rsplit())
print("a b c".rsplit(None, 0))
print("Δεινα splitting 中文 🙂".split())
print("αβγδ".rsplit("β"))
print("abc".split("x"))
print("abc".split(",", 0))
print("abc".split(",", -5))
print("abc".rsplit(",", 0))
print("abc".rsplit(",", -5))
"#,
    );
}

/// Error surfaces owned by this arm: an empty separator raises ValueError
/// with the exact text, for both split and rsplit, on empty/non-empty and
/// unicode receivers. None is whitespace mode, never an empty separator.
#[test]
fn split_fuse_error_shapes() {
    common::interpreter_gate();
    check(
        "errors",
        r#"
for s in ("", "abc", "ß🙂"):
    try:
        s.split("")
    except BaseException as e:
        print(type(e).__name__, repr(str(e)))
    try:
        s.rsplit("")
    except BaseException as e:
        print(type(e).__name__, repr(str(e)))
print("abc".split(None))
print("abc".rsplit(None, 0))
"#,
    );
}

/// Receiver shapes that reach the fused arm as Value::Str: a str-literal
/// instance and pieces returned from a prior split (which are plain str).
#[test]
fn split_fuse_receiver_shapes() {
    common::interpreter_gate();
    check(
        "receivers",
        r#"
print(repr("a-b-c".split("-")))
print(repr("a-b-c".rsplit("-", 1)))
print([type(x).__name__ for x in "a-b-c".split("-")])
parts = "a-b-c".split("-")
print(repr("".join(parts).split("-")))
"#,
    );
}
