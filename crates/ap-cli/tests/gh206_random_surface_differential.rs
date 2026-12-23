//! gh206 differential — the completed `random` module surface.
//!
//! Byte-exact vs the live CPython 3.14 reference (seeded MT19937 sequences,
//! distribution draw orders, state envelopes, error texts). Structurally
//! pinned items (SystemRandom entropy values, help text with sys.argv) are
//! asserted on invariants, not bytes.
//!
//! Cites gh #206: distributions + state API + SystemRandom on the module
//! AND Random instances; BPF/LOG4/NV_MAGICCONST/RECIP_BPF/SG_MAGICCONST/
//! TWOPI constants; main().

use std::process::Command;

mod common;

/// gh #591 harness mitigation: engine serialization.
///
/// WHY (audit 2026-12-23, the 6/6 linux fence-failure signature — runs
/// 51070106754/51109861097/51203333634/51248407777/51257300347/51258169571):
/// every failing linux run shows the IDENTICAL shape — the three faster
/// differential legs pass in <1s, then `gh206_random_main_differential`'s
/// engine never prints and the 240s fence kills it, while the three
/// sibling legs complete within ~200-400ms of the kill (pure
/// HeavyGateLock queue time, not engine time). The wedged leg is the
/// FOURTH interpreter-spawning test libtest starts (alphabetical order ×
/// the default thread count): on the 2-core ubuntu runner, `main`'s
/// engine starts while the first three engines' fence/drain threads and
/// the test binary's remaining libtest workers are still alive — a wider
/// concurrent-engine window than the darwin dev box ever exercises.
///
/// The audit found NO product-code deadlock path reachable from this
/// probe: apx_method_register is clean post-03ab2db2 (the raw re-borrow
/// is gone; every module-init payload.borrow() site sits behind a
/// registry gate), and the seeded MT19937 draws in random.main terminate
/// in 1-4 draws (verified by simulating the exact stream). So the
/// mitigation is harness-level: run ONE engine at a time. The per-suite
/// SERIAL_ENGINES mutex (db94cc7e) was generalized into the shared
/// tests/common harness (engine_serial_lock) so ALL suites in a
/// cargo-test invocation serialize, matching the SERIAL_GATE pattern
/// already proven for the gate_watchdog tests (1b8e465f). A genuine
/// engine hang still hits the 240s fence — serialization cannot mask a
/// real wedge, it only removes the concurrent-startup window that
/// precedes it.

/// Run `src` under both interpreters; assert identical stdout + exit code.
fn assert_differential(src: &str) {
    let py = match common::reference_or_skip() {
        Some(p) => p,
        None => return,
    };
    let expected = Command::new(py)
        .arg("-S")
        .arg("-c")
        .arg(src)
        .output()
        .expect("spawn python3.14");
    let bin = env!("CARGO_BIN_EXE_ap-run-eval");
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CASE_SEQ: AtomicUsize = AtomicUsize::new(0);
    let n = CASE_SEQ.fetch_add(1, Ordering::SeqCst);
    let tmp = std::env::temp_dir().join(format!(
        "ap_gh206_random_case_{}_{}.py",
        std::process::id(),
        n
    ));
    std::fs::write(&tmp, src).expect("write temp case");
    let actual = common::fenced_output(Command::new(bin).arg(&tmp));

    let expected_out = String::from_utf8_lossy(&expected.stdout).to_string();
    let actual_out = String::from_utf8_lossy(&actual.stdout).to_string();
    assert_eq!(
        expected.status.code(),
        actual.status.code(),
        "exit code mismatch for:\n{src}\nref-stderr: {}\nimpl-stderr: {}",
        String::from_utf8_lossy(&expected.stderr),
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(
        expected_out, actual_out,
        "stdout mismatch for:\n{src}\n-- expected --\n{expected_out}-- actual --\n{actual_out}"
    );
}

/// Seeded distribution sequences — every family, drawn through a Random(2026)
/// instance exactly as CPython consumes draws. Byte-exact floats.
#[test]
fn gh206_random_distributions_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import random
r = random.Random(2026)
out = []
out.append([repr(r.gauss(0.0,1.0)) for _ in range(8)])
out.append([repr(r.gauss(5.0,2.0)) for _ in range(3)])
out.append([repr(r.normalvariate(2.0,0.5)) for _ in range(5)])
out.append([repr(r.triangular()) for _ in range(4)])
out.append([repr(r.triangular(3.0,7.0,4.0)) for _ in range(4)])
out.append([repr(r.triangular(2.0,2.0,2.0)) for _ in range(2)])
out.append([repr(r.expovariate(1.5)) for _ in range(5)])
out.append([repr(r.lognormvariate(0.5,0.9)) for _ in range(4)])
out.append([repr(r.paretovariate(2.5)) for _ in range(4)])
out.append([repr(r.weibullvariate(2.0,3.0)) for _ in range(4)])
out.append([repr(r.vonmisesvariate(1.0,2.0)) for _ in range(6)])
out.append([repr(r.gammavariate(2.5,1.5)) for _ in range(5)])
out.append([repr(r.gammavariate(1.0,2.0)) for _ in range(4)])
out.append([repr(r.gammavariate(0.5,1.0)) for _ in range(5)])
out.append([repr(r.betavariate(2.0,3.0)) for _ in range(5)])
out.append([repr(r.binomialvariate(15,0.6)) for _ in range(8)])
out.append([repr(r.binomialvariate(100,0.75)) for _ in range(5)])
out.append([repr(r.binomialvariate(1,0.3)) for _ in range(6)])
out.append([repr(r.binomialvariate(8,0.05)) for _ in range(6)])
out.append([repr(r.binomialvariate(20,0.95)) for _ in range(5)])
for row in out:
    print(row)
"#,
    );
}

/// choices(): all three paths (equal / weights / cum_weights) + error shapes.
#[test]
fn gh206_random_choices_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import random
def exc(fn, *a, **k):
    try:
        v = fn(*a, **k)
        return f"value {v!r}"
    except Exception as e:
        return f"{type(e).__name__}: {e}"
r = random.Random(7)
print([repr(x) for x in r.choices(list(range(10)), k=12)])
print([repr(x) for x in r.choices(['a','b','c'], weights=[1,3,6], k=10)])
print([repr(x) for x in r.choices(['a','b','c'], cum_weights=[1,4,10], k=10)])
print([repr(x) for x in r.choices(['x'], k=3)])
print(exc(r.choices, []))
print(exc(r.choices, [1,2], [1,2], cum_weights=[1,2]))
print(exc(r.choices, [1,2], cum_weights=[1.0]))
print(exc(r.choices, [1,2], cum_weights=[0.0, 0.0]))
print(exc(r.choices, [1,2], 5))
print(exc(r.choices, [1,2], cum_weights=[float('inf'), 1.0]))
"#,
    );
}

/// getstate/setstate: envelope layout, gauss cache round-trip, error shapes.
#[test]
fn gh206_random_state_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import random
def exc(fn, *a, **k):
    try:
        v = fn(*a, **k)
        return f"value {v!r}"
    except Exception as e:
        return f"{type(e).__name__}: {e}"
r = random.Random(9)
st = r.getstate()
print(len(st), type(st).__name__, st[0], len(st[1]), st[1][-1], st[2])
r.gauss(0,1)
s2 = r.getstate()
print(repr(s2[2]))
r.random()
r.setstate(s2)
print(repr(r.gauss(0,1)))
r4b = random.Random(3)
r4b.gauss(0,1)
s4 = r4b.getstate()
print([repr(r4b.gauss(5.0,2.0)) for _ in range(3)])
r4c = random.Random(3)
r4c.gauss(0,1)
r4c.setstate(s4)
print([repr(r4c.gauss(5.0,2.0)) for _ in range(3)])
print(exc(r.setstate, (3, (1,2), None)))
print(exc(r.setstate, (9, st[1], None)))
print(exc(r.setstate, 42))
print(exc(r.setstate, (3, tuple("x" for _ in range(625)), None)))
# module-level state face
random.seed(2026)
ms = random.getstate()
print(ms[0], len(ms[1]), ms[1][-1], ms[2])
random.random()
random.setstate(ms)
print(repr(random.random()))
# negative-step randrange (fixed in this leaf)
r5 = random.Random(5)
print(repr(r5.randrange(10,0,-1)), repr(r5.randrange(10,0,-1)), repr(r5.randrange(50,20,-3)))
print(exc(random.Random(1).randrange, 5, 5, -1))
"#,
    );
}

/// randbytes identity + edge cases; constants; VERSION.
#[test]
fn gh206_random_bytes_constants_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import random
print(repr(random.Random(11).randbytes(10)))
print(repr(random.Random(11).randbytes(3)))
print(repr(random.Random(11).randbytes(0)))
print(random.Random(11).randbytes(10) == random.Random(11).getrandbits(80).to_bytes(10,'little'))
def exc(fn, *a):
    try:
        v = fn(*a)
        return f"value {v!r}"
    except Exception as e:
        return f"{type(e).__name__}: {e}"
print(exc(random.Random(1).randbytes, -1))
print(exc(random.Random(1).getrandbits, -1))
for c in ("BPF","LOG4","NV_MAGICCONST","RECIP_BPF","SG_MAGICCONST","TWOPI"):
    print(c, repr(getattr(random, c)))
print(random.Random.VERSION, random.Random(1).VERSION)
"#,
    );
}

/// Module-level distribution face == instance face on the same seed.
#[test]
fn gh206_random_module_face_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import random
random.seed(2026)
a = [repr(random.gauss(0.0,1.0)) for _ in range(4)]
random.seed(2026)
b = [repr(random.Random(2026).gauss(0.0,1.0)) for _ in range(4)]
print(a == b, a)
random.seed(7)
c = [repr(x) for x in random.choices(['a','b','c'], weights=[1,3,6], k=5)]
random.seed(7)
d = [repr(x) for x in random.Random(7).choices(['a','b','c'], weights=[1,3,6], k=5)]
print(c == d, c)
random.seed(3)
e = repr(random.triangular(3.0,7.0,4.0))
random.seed(3)
f = repr(random.Random(3).triangular(3.0,7.0,4.0))
print(e == f, e)
print(repr(random.binomialvariate(100,0.75)))
random.seed(2026)
g = repr(random.normalvariate(2.0,0.5))
random.seed(2026)
h = repr(random.Random(2026).normalvariate(2.0,0.5))
print(g == h, g)
"#,
    );
}

/// SystemRandom: structural pins (entropy values are nondeterministic).
#[test]
fn gh206_random_systemrandom_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import random
def exc(fn, *a):
    try:
        v = fn(*a)
        return f"value {v!r}"
    except Exception as e:
        return f"{type(e).__name__}: {e}"
sr = random.SystemRandom()
print(0.0 <= sr.random() < 1.0)
print(0 <= sr.getrandbits(32) < 2**32)
print(len(sr.randbytes(11)))
print(exc(sr.seed, 1))
print(exc(sr.getstate))
print(exc(sr.setstate, (3, tuple(range(625)), None)))
print(exc(sr.randbytes, -1))
print(exc(sr.getrandbits, -1))
print(random.SystemRandom.__name__)
"#,
    );
}

/// main(): explicit arg_list semantics (choice/int/float/words).
#[test]
fn gh206_random_main_differential() {
    common::interpreter_gate();
    assert_differential(
        r#"
import random
random.seed(1)
print(repr(random.main(['-c','a','b'])))
random.seed(1)
print(repr(random.main(['7'])))
random.seed(1)
print(repr(random.main(['7.5'])))
random.seed(1)
print(repr(random.main(['x','y'])))
random.seed(1)
print(repr(random.main(['-i','10'])))
random.seed(1)
print(repr(random.main(['-f','10'])))
"#,
    );
}
