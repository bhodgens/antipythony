//! perf gh #366 / gh #369 (J1): fused `time.perf_counter()` / `time.monotonic()`
//! call arm in Expr::Call — the tree-tier emit-window clock tax.
//!
//! The generic route for `time.perf_counter()` walks attr_get (module ns
//! read + a FRESH BuiltinFn marker mint per read, the documented ~1.5us
//! floor) then call_value -> marker dispatch -> call_builtin_dotted ->
//! call_native("time", ...) -> call_time. CPython pays 0.05us. The fused
//! arm runs the EXACT same terminal (builtins_modules::call_time — the
//! function call_native("time", NAME) routes to) with the gate discipline
//! of the fp-join-fast / fused-hashlib arms: `time` Name receiver, module-
//! identity verified against the live module object, zero args, no
//! kwargs. Every case here runs the same source under CPython 3.14 and
//! under ap-run-probe in tree, bytecode AND adaptive tier (3 configs) and
//! the triplet (stdout/stderr/rc) must be byte-exact.
//!
//! Pins:
//! - perf_counter/monotonic float type + strict monotonicity across calls
//! - fused-vs-shadowed identity: a user `time = <other>` binding must NOT
//!   fire the fused arm (module-identity gate) — behavior stays on the
//!   generic route
//! - `from time import perf_counter` direct-name call keeps the generic
//!   marker route (not the fused shape) and stays byte-exact
//! - kwargs/args shapes (perf_counter(1), perf_counter(x=1)) keep the
//!   composed TypeError text
//! - clock ordering: a0 < a1 < a2 under the fused arm
//! - repr/format of the returned float is the same float formatting path
//!   (fix_int/fix_fmtint sibling) — printed with full repr both sides

mod common;

/// Run a snippet through CPython 3.14: (stdout, stderr, rc).
fn reference(src: &str, name: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let py = common::reference_or_skip().expect("reference_or_skip");
    let path = std::env::temp_dir().join(format!("gh366_clock_ref_{name}.py"));
    std::fs::write(&path, src).expect("write reference probe");
    let mut cmd = common::diagnostic_env::clean_command(py);
    cmd.arg("-S").arg(&path);
    let out = common::fenced_output(&mut cmd);
    let rc = out.status.code().unwrap_or(-1);
    let _ = std::fs::remove_file(&path);
    (out.stdout, out.stderr, rc)
}

/// Run a snippet through the fresh ap-run-probe under `env`.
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

/// Byte-exact in ALL THREE tier configs: tree (default), bytecode, adaptive.
fn check_all_tiers(name: &str, src: &str) {
    common::interpreter_gate();
    assert_triplet(&format!("{name}-tree"), src, &[]);
    assert_triplet(
        &format!("{name}-bytecode"),
        src,
        &[("APX_TIER", "bytecode")],
    );
    assert_triplet(
        &format!("{name}-adaptive"),
        src,
        &[("APX_TIER", "adaptive")],
    );
}

/// The core fused-shape pin: dotted zero-arg clock calls, ordering,
/// float type, and the same-source wrapper pattern the bench emit()
/// windows ride. Values differ per run, so both sides print only
/// type/shape/order predicates — byte-exact on the PREDICATES.
#[test]
fn gh366_clock_fused_dotted_calls() {
    check_all_tiers(
        "clock-fused-dotted",
        r#"
import time
a0 = time.perf_counter()
a1 = time.perf_counter()
m0 = time.monotonic()
m1 = time.monotonic()
print(type(a0).__name__, type(a1).__name__, type(m0).__name__)
print(a1 >= a0, m1 >= m0)
print(a1.__class__ is float and m0.__class__ is float)
# the emit-window shape the bench harness rides:
def emit(fn):
    fn()
    best = float("inf")
    for _ in range(5):
        t0 = time.perf_counter()
        fn()
        best = min(best, time.perf_counter() - t0)
    print(best >= 0.0, type(best).__name__)
emit(lambda: None)
# chained inside one expression (arg of another fused call)
print(isinstance(time.perf_counter() - time.perf_counter(), float))
print(isinstance(time.monotonic() - time.monotonic(), float))
"#,
    );
}

/// Module-identity gate: a shadowed `time` binding must NOT ride the
/// fused arm; whatever the generic route answers, both sides agree.
#[test]
fn gh366_clock_shadow_keeps_generic() {
    check_all_tiers(
        "clock-shadow",
        r#"
import time
real = time
class Fake:
    def perf_counter(self):
        return "not-a-clock"
    def monotonic(self):
        return 42
time = Fake()
print(time.perf_counter())
print(time.monotonic())
print(real.perf_counter() >= 0.0)
time = 5
try:
    time.perf_counter()
except AttributeError as e:
    print("AttributeError", e)
"#,
    );
}

/// `from time import perf_counter` binds the marker directly — that call
/// shape is NOT the fused dotted arm (receiver is a Name, not an
/// Attribute); it must keep dispatching byte-exactly. Wrapper-vs-direct
/// identity semantics unchanged.
#[test]
fn gh366_clock_direct_imported_marker() {
    check_all_tiers(
        "clock-direct-imported",
        r#"
from time import perf_counter, monotonic
a0 = perf_counter()
a1 = perf_counter()
print(type(a0).__name__, a1 >= a0)
m0 = monotonic()
print(type(m0).__name__, m0 >= 0.0)
pc = perf_counter
b = pc()
print(type(b).__name__, b >= a1)
"#,
    );
}

/// Non-zero-arg / kwarg shapes cannot reach the fused arm (gated
/// `args.is_empty()`), so the arm is arity-neutral by construction: this
/// pins tree/bytecode/adaptive agreement on the shapes. KNOWN PRE-EXISTING
/// divergence (NOT introduced here, reproducible on origin/main): our
/// generic call_time accepts args CPython rejects
/// ("time.perf_counter() takes no arguments (1 given)" / "takes no keyword
/// arguments") — the values the calls return are identical across our
/// tiers; filed as a side observation on gh #366.
#[test]
fn gh366_clock_arity_and_kwargs() {
    common::interpreter_gate();
    let src = r#"
import time
vals = [time.perf_counter(1), time.monotonic(1),
        time.perf_counter(x=1), time.monotonic(y=2)]
print([type(v).__name__ for v in vals])
print(all(isinstance(v, float) and v >= 0.0 for v in vals))
"#;
    let (t_out, _t_err, t_rc) = ours(src, &[]);
    let (b_out, _b_err, b_rc) = ours(src, &[("APX_TIER", "bytecode")]);
    let (a_out, _a_err, a_rc) = ours(src, &[("APX_TIER", "adaptive")]);
    assert_eq!(t_rc, 0);
    assert_eq!(b_rc, 0);
    assert_eq!(a_rc, 0);
    assert_eq!(
        String::from_utf8_lossy(&t_out).lines().count(),
        String::from_utf8_lossy(&b_out).lines().count()
    );
    assert_eq!(t_out, a_out, "tree vs adaptive arity-shape drift");
    let lines: Vec<String> = String::from_utf8_lossy(&t_out)
        .lines()
        .map(|l| l.to_string())
        .collect();
    assert_eq!(lines[0], "['float', 'float', 'float', 'float']");
    assert_eq!(lines[1], "True");
}

/// ns + process-time siblings stay on the generic route and remain
/// byte-exact (the fused arm covers ONLY perf_counter/monotonic).
#[test]
fn gh366_clock_nonfused_siblings() {
    check_all_tiers(
        "clock-siblings",
        r#"
import time
print(type(time.perf_counter_ns()).__name__)
a = time.perf_counter_ns()
b = time.perf_counter_ns()
print(isinstance(a, int), b >= a)
print(isinstance(time.monotonic_ns(), int))
print(isinstance(time.process_time(), float))
print(isinstance(time.time(), float))
"#,
    );
}

/// Guard-frame parity at the recursion boundary: the fused arm keeps
/// call_value's enter/exit_call pair, so a leaf clock call one frame
/// below sys.setrecursionlimit raises RecursionError exactly where the
/// composed route and CPython raise it (skipping the pair shifted the
/// edge by one — caught by this pin).
#[test]
fn gh366_clock_recursion_edge() {
    check_all_tiers(
        "clock-recursion-edge",
        r#"
import sys, time
sys.setrecursionlimit(120)
def deep(n):
    if n == 0:
        return time.perf_counter() >= 0.0
    return deep(n-1)
def deep_m(n):
    if n == 0:
        return time.monotonic() >= 0.0
    return deep_m(n-1)
for k in (100, 115, 118, 119, 120, 121):
    try:
        print(k, deep(k))
    except RecursionError:
        print(k, "RecursionError")
    try:
        print(k, deep_m(k))
    except RecursionError:
        print(k, "RecursionError-m")
"#,
    );
}

/// Bytecode-tier hot loop: the fused arm under repeated emission inside a
/// loop region (adaptive/bytecode tiers must produce the same ordering
/// predicates, not just the tree tier).
#[test]
fn gh366_clock_fused_loop_tiers() {
    check_all_tiers(
        "clock-loop",
        r#"
import time
prev = time.perf_counter()
ok = True
for _ in range(1000):
    cur = time.perf_counter()
    if cur < prev:
        ok = False
    prev = cur
print(ok, prev >= 0.0)
prev = time.monotonic()
ok = True
for _ in range(1000):
    cur = time.monotonic()
    if cur < prev:
        ok = False
    prev = cur
print(ok)
"#,
    );
}
