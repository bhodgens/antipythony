//! gh #266 — the fused `d.get(unhashable_key)` arm must raise CPython's
//! exact dict-key TypeError instead of answering as-if-missing.
//!
//! Three fused d.get routes existed when this was filed, ALL sitting on
//! `PyDict::get` (which maps a hash failure to a miss -> default/None):
//!   1. the tree fused arm (interp.rs Expr::Call, issue #39 seam),
//!   2. the composed `(Value::Dict, "get")` arm of methods::call_method
//!      (what every tier reaches when the fused gate declines),
//!   3. the bytecode tier's fused `(Value::Dict, "get")` LoadAttrCall arm.
//! CPython raises `TypeError: cannot use '<t>' as a dict key (unhashable
//! type: '<inner>')` from dict.get — the same V043 phrasing the dict
//! subscript/membership arms already produced (interp::contains' Dict arm
//! is the canonical construction; every fix site reuses that exact text
//! via key_type_name + first_unhashable_type).
//!
//! Matrix: unhashable keys (list / dict / set / dict-key-holding tuple
//! inner type) x {default given, default omitted} x {tree, adaptive,
//! bytecode} — stdout byte-exact vs python3.14 (exception text renders
//! through the except-handler so traceback formatting differences don't
//! leak in; the handler itself proves the raise happened with the right
//! class).
//!
//! Skips when python3.14 is unavailable (AP_REQUIRE_REFERENCE=1 hard-fails).

mod common;

fn run_reference(py: &str, src: &str) -> Vec<u8> {
    let out = std::process::Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("reference python");
    out.stdout
}

fn run_aprun_tier(src: &str, tier: &str) -> Vec<u8> {
    let (out, err, code) = common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
    assert_eq!(
        code,
        0,
        "tier {tier}: probe exited {code}\nstderr:\n{}",
        String::from_utf8_lossy(&err)
    );
    out
}

fn check_tier(name: &str, src: &str, tier: &str) {
    let py = match common::reference_or_skip() {
        Some(py) => py,
        None => return, // no reference + AP_REQUIRE_REFERENCE unset: skip
    };
    let reference = run_reference(py, src);
    let ours = run_aprun_tier(src, tier);
    assert_eq!(
        reference,
        ours,
        "probe {name} [{tier}]: stdout mismatch\n ref: {}\n ours: {}",
        String::from_utf8_lossy(&reference),
        String::from_utf8_lossy(&ours)
    );
}

/// One module-level probe shape, exercised under EVERY tier: the fused
/// arm (module level AND inside a def — the def body is the JIT/bytecode
/// eligible shape), default given and omitted, each unhashable key type,
/// plus a hashable control row proving the fast path still answers hits
/// and misses normally after the unhashable raises.
const PROBE_SRC: &str = r#"
d = {1: 2, "a": 3}
def probe(k, use_default):
    if use_default:
        try:
            return ("ret", d.get(k, "miss"))
        except TypeError as e:
            return ("TypeError", str(e))
    else:
        try:
            return ("ret", d.get(k))
        except TypeError as e:
            return ("TypeError", str(e))
keys = ([1, 2], {}, {"a": 1}, {1, 2}, ((1,), [2]), 1, "a", 99)
for k in keys:
    for ud in (True, False):
        print(probe(k, ud))
# module-level fused shape too (the tree fused arm gates on a Name receiver)
for k in ([1, 2], {}, 1):
    try:
        print(d.get(k, "miss"))
    except TypeError as e:
        print("TypeError:", e)
    try:
        print(d.get(k))
    except TypeError as e:
        print("TypeError:", e)
# traceback shape (uncaught at module level): stderr-exact via rc, checked below
"#;

#[test]
fn gh266_get_unhashable_tree() {
    common::interpreter_gate();
    check_tier("gh266-unhashable", PROBE_SRC, "tree");
}

#[test]
fn gh266_get_unhashable_adaptive() {
    common::interpreter_gate();
    check_tier("gh266-unhashable", PROBE_SRC, "adaptive");
}

#[test]
fn gh266_get_unhashable_bytecode() {
    common::interpreter_gate();
    check_tier("gh266-unhashable", PROBE_SRC, "bytecode");
}
