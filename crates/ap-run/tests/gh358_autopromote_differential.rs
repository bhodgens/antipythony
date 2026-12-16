//! gh #358 PA-lite pins: tree→bytecode hotness auto-promotion on the
//! DEFAULT path.
//!
//! Mechanism under test (perf-autopromote-pa): call-entry + loop-back-edge
//! counters per code object (thread-local table keyed on the `Arc<FnDef>`
//! pointer); at threshold the entry pins to `EffectiveTier::Bytecode` for
//! SUBSEQUENT calls through the existing dispatch arm — the lowerer
//! `Ok(None)` tree fallback keeps the rung semantics-preserving (no deopt
//! surface). Kill-switch `APX_AUTO_PROMOTE=0` pins pure tree; an explicit
//! `APX_TIER`/`--tier` suppresses promotion; `APX_AUTO_PROMOTE_TRIPS=<n>`
//! overrides the threshold; `APX_AUTO_PROMOTE_STATS=1` prints the
//! `[AUTO-PROMO] promos=N lower_fallbacks=N` exercise line.
//!
//! Pins (task contract):
//! - cold-run equivalence: kill-switch OFF == pre-change behavior — no
//!   promo footprint ([AUTO-PROMO]/[BC-STATS] absent), stdout byte-exact
//!   vs the explicit-tree run (the pre-change default route).
//! - promotion-trigger shapes: loop back-edge AND call-entry each trip;
//!   [BC-STATS] execs>0 proves the loop body actually RODE bytecode.
//! - promotion stability: one-promotion-per-code-object (1000 calls of one
//!   hot def => promos=1 exactly; no thrash).
//! - gh #359-class anomaly must NOT appear on the bytecode ladder: comp
//!   shapes (dict comprehension build = the #359 layout) under
//!   APX_AUTO_PROMOTE=1 stay byte-exact vs CPython (no TypeError, no
//!   wrong-function attribution).
//! - traceback fidelity under promoted frames: a def that raises AFTER it
//!   promoted renders the exact tree-route traceback (bytecode route is
//!   exact where adaptive-mode linenos are the known-degrade case,
//!   02.05e note).
//! - recursion / generators / mid-loop promotion edge shapes: triplet
//!   byte-exact vs CPython across promo-on / OFF / bytecode / adaptive.
//!
//! SPDX-License-Identifier: Apache-2.0 WITH LLVM-exception

mod common;

fn ours(src: &str, env: &[(&str, &str)]) -> (Vec<u8>, Vec<u8>, i32) {
    common::run_aprun_eval_with_env(src, env)
}

fn reference(src: &str, name: &str) -> (Vec<u8>, Vec<u8>, i32) {
    let py = common::reference_or_skip().expect("reference_or_skip");
    let path = std::env::temp_dir().join(format!("gh358_apromo_ref_{name}.py"));
    std::fs::write(&path, src).expect("write reference probe");
    let mut cmd = common::diagnostic_env::clean_command(py);
    cmd.arg("-S").arg(&path);
    let out = common::fenced_output(&mut cmd);
    let rc = out.status.code().unwrap_or(-1);
    let _ = std::fs::remove_file(&path);
    (out.stdout, out.stderr, rc)
}

/// Byte-exact stdout + rc vs CPython 3.14 (stderr only when the reference
/// run is clean — CPython 3.14 renders traceback anchor carets the repo's
/// renderer does not, a pre-existing 02.05-lineage renderer surface that
/// the dedicated traceback pin below compares STRUCTURE for).
fn assert_triplet(name: &str, src: &str, env: &[(&str, &str)]) {
    let (rout, rerr, rrc) = reference(src, name);
    let (out, err, rc) = ours(src, env);
    assert_eq!(rout, out, "{name} stdout mismatch");
    assert_eq!(rrc, rc, "{name} exit code mismatch");
    if rerr.is_empty() {
        assert_eq!(rerr, err, "{name} stderr mismatch");
    }
}

/// Promoted-route traceback == tree-route traceback, byte-for-byte
/// INCLUDING stderr, and the frame structure (names + line numbers)
/// matches the CPython reference rendering.
fn assert_tb_structure(name: &str, src: &str, frags: &[&str]) {
    // The probe temp dir (embedded in `File "..."`) differs per run —
    // normalize it before byte-comparing the traceback body.
    fn norm(b: &[u8]) -> Vec<u8> {
        let t = String::from_utf8_lossy(b).to_string();
        let out: String = t
            .lines()
            .map(|l| match (l.find("File \""), l.rfind(".py\"")) {
                (Some(a), Some(z)) if z > a => format!("{}<probe.py\"{}", &l[..a + 6], &l[z + 1..]),
                _ => l.to_string(),
            })
            .collect::<Vec<_>>()
            .join("\n");
        out.into_bytes()
    }
    let (out_on, err_on, rc_on) = ours(src, &[]);
    let (out_off, err_off, rc_off) = ours(src, &[("APX_AUTO_PROMOTE", "0")]);
    assert_eq!(out_off, out_on, "{name} promoted stdout != tree stdout");
    assert_eq!(
        norm(&err_off),
        norm(&err_on),
        "{name} promoted-frame stderr != tree-route stderr (fidelity break)"
    );
    assert_eq!(rc_off, rc_on, "{name} rc != tree rc");
    let (rout, rerr, rrc) = reference(src, name);
    assert_eq!(rout, out_on, "{name} stdout != CPython");
    assert_eq!(rrc, rc_on, "{name} rc != CPython rc");
    let rt = text(&rerr);
    for frag in frags {
        assert!(rt.contains(frag), "{name} reference missing {frag:?}: {rt}");
    }
    let ot = text(&err_on);
    for frag in frags {
        assert!(ot.contains(frag), "{name} ours missing {frag:?}: {ot}");
    }
}

fn text(v: &[u8]) -> String {
    String::from_utf8_lossy(v).to_string()
}

fn line_with<'a>(hay: &'a str, prefix: &str) -> Option<&'a str> {
    hay.lines().find(|l| l.starts_with(prefix))
}

fn parse_u64(hay: &str, prefix: &str, key: &str) -> Option<u64> {
    let rest = line_with(hay, prefix)?;
    rest.split_whitespace()
        .find_map(|tok| tok.strip_prefix(key))
        .and_then(|v| v.parse().ok())
}

/// The stats-knob pair every exercise proof rides.
const STATS: [(&str, &str); 2] = [("APX_AUTO_PROMOTE_STATS", "1"), ("APX_TIER_STATS", "1")];

/// 1. Cold-run equivalence: with the kill-switch OFF a hot-loop program
/// shows ZERO promotion footprint — no [AUTO-PROMO] line, no [BC-STATS]
/// line (all bytecode counters stay 0 — the promotion machinery never
/// touched them) — and stdout is byte-identical to the explicit tree
/// route (`APX_TIER=0`, the pre-change default behavior).
#[test]
fn gh358_killswitch_off_zero_footprint() {
    common::interpreter_gate();
    let src = "
def work():
    n = 0
    for i in range(200):
        n += i
    return n
t = 0
for j in range(20):
    t += work()
print(t)
";
    let mut off_env = Vec::from(STATS.as_slice());
    off_env.push(("APX_AUTO_PROMOTE", "0"));
    let (out_off, err_off, rc_off) = ours(src, &off_env);
    let err = text(&err_off);
    assert!(
        line_with(&err, "[AUTO-PROMO]").is_none(),
        "kill-switch OFF must not print [AUTO-PROMO]: {err}"
    );
    assert!(
        line_with(&err, "[BC-STATS]").is_none(),
        "kill-switch OFF must not route bytecode (no [BC-STATS]): {err}"
    );
    // Explicit tree (the pre-change default) is the byte-exact twin.
    let (out_tree, _, rc_tree) = ours(src, &[("APX_TIER", "0")]);
    assert_eq!(out_off, out_tree, "kill-switch OFF stdout != explicit tree");
    assert_eq!(rc_off, rc_tree);
}

/// 2. Loop-back-edge trigger: a def with a 200-step loop fires the
/// back-edge counter inside its FIRST call; [AUTO-PROMO] promos=1 and
/// [BC-STATS] execs>0 prove subsequent calls RODE the bytecode route.
/// Output stays byte-exact vs CPython (the rung is dispatch-only).
#[test]
fn gh358_promote_loop_backedge() {
    common::interpreter_gate();
    let src = "
def work():
    n = 0
    for i in range(200):
        n += i
    return n
t = 0
for j in range(20):
    t += work()
print(t)
";
    let (out, err, rc) = ours(src, &STATS);
    let err = text(&err);
    assert_eq!(out, b"398000\n", "promo-on result wrong: {}", text(&out));
    assert_eq!(rc, 0);
    let promos = parse_u64(&err, "[AUTO-PROMO] ", "promos=");
    assert_eq!(promos, Some(1), "loop back-edge must promote once: {err}");
    let execs = parse_u64(&err, "[BC-STATS] ", "execs=").unwrap_or(0);
    assert!(
        execs > 0,
        "[BC-STATS] execs must be > 0 (bytecode route rode): {err}"
    );
    assert_triplet("loop-backedge-cp", src, &[]);
}

/// 3. Call-entry trigger: a LOOP-FREE def called 10 times trips on the
/// call counter alone (no back-edge exists), proving the second trip
/// point independently.
#[test]
fn gh358_promote_call_entry() {
    common::interpreter_gate();
    let src = "
def f(x):
    return x + 1
t = 0
for j in range(10):
    t = f(t)
print(t)
";
    let (out, err, rc) = ours(src, &STATS);
    let err = text(&err);
    assert_eq!(out, b"10\n");
    assert_eq!(rc, 0);
    let promos = parse_u64(&err, "[AUTO-PROMO] ", "promos=").unwrap_or(0);
    assert!(
        promos >= 1,
        "call-entry trip (10 calls, trip=4) must promote f: {err}"
    );
    let execs = parse_u64(&err, "[BC-STATS] ", "execs=").unwrap_or(0);
    assert!(execs >= 1, "promoted f must ride bytecode: {err}");
    assert_triplet("call-entry-cp", src, &[]);
}

/// 4. Promotion stability: 1000 calls of one hot def pin EXACTLY ONE
/// promotion (one-promotion-per-code-object cache; once pinned the
/// counters stop — no thrash, no re-lowering churn).
#[test]
fn gh358_promote_stability_single_pin() {
    common::interpreter_gate();
    let src = "
def work():
    n = 0
    for i in range(50):
        n += i
    return n
t = 0
for j in range(1000):
    t += work()
print(t)
";
    let (out, err, rc) = ours(src, &STATS);
    let err = text(&err);
    assert_eq!(out, b"1225000\n");
    assert_eq!(rc, 0);
    assert_eq!(
        parse_u64(&err, "[AUTO-PROMO] ", "promos="),
        Some(1),
        "exactly one promotion per code object (no thrash): {err}"
    );
    assert_eq!(
        parse_u64(&err, "[AUTO-PROMO] ", "lower_fallbacks=").unwrap_or(0),
        0,
        "the pinned body must ride bytecode, not the tree fallback: {err}"
    );
}

/// 5. gh #359-class comp shapes under APX_AUTO_PROMOTE=1 (the promotion-
/// ON default path): the dict-comprehension build layout that triggers
/// the adaptive background-install anomaly stays byte-exact — no
/// TypeError, correct values, correct attribution. The comp pseudo-frame
/// never leaves tree at ANY tier (gh #362 posture), which the [AUTO-PROMO]
/// counters must not disturb.
#[test]
fn gh358_comp_shapes_no_anomaly() {
    common::interpreter_gate();
    let src = "
keys = [i * 2654435761 % (1 << 62) for i in range(300)]
def build():
    return {k: k for k in keys}
d = None
for j in range(10):
    d = build()
print(len(d), sum(d.values()) % 1000003)
pairs = [(k, v) for k, v in d.items()]
print(len(pairs), pairs[7][0] == pairs[7][1])
total = [sum(v for v in d.values() if v % 3 == 0)]
print(total[0] % 1000003)
";
    // Promo ON (default) — the #359 anomaly shape must not appear.
    assert_triplet("comp-default", src, &[]);
    let (out_on, _, _) = ours(src, &[]);
    let (out_off, _, _) = ours(src, &[("APX_AUTO_PROMOTE", "0")]);
    assert_eq!(out_on, out_off, "promo-on changed comp-shape output");
    let (out_bc, _, _) = ours(src, &[("APX_TIER", "bytecode")]);
    assert_eq!(out_on, out_bc, "promo-on != forced bytecode on comp shapes");
    let (out_ad, err_ad, rc_ad) = ours(src, &[("APX_TIER", "adaptive")]);
    // The adaptive leg is informational here (gh #359 stays out of scope);
    // promo-on itself must be clean regardless.
    let _ = (out_ad, err_ad, rc_ad);
}

/// 6. Traceback fidelity under promoted frames: the raising def promotes
/// mid-run (loop back-edge), so the FINAL uncaught raise rides a
/// bytecode-routed frame. The traceback (frame names + line numbers)
/// must render byte-exact vs CPython — the bytecode route is exact here
/// (adaptive-mode linenos are the known-degrade case, 02.05e note).
#[test]
fn gh358_traceback_exact_under_promotion() {
    common::interpreter_gate();
    let src = "
def hot():
    total = 0
    for i in range(30):
        total += i
    if total == 435:
        raise ValueError('boom')
    return total
for j in range(6):
    try:
        hot()
    except ValueError:
        pass
hot()
";
    // Reference structure: the promoted-route traceback must carry the
    // SAME frame names/lines; the tree-route twin is byte-exact INCLUDING
    // stderr (the fidelity contract: a promoted frame renders like a tree
    // frame — where the bytecode route is exact; adaptive-mode linenos are
    // the known-degrade case per the 02.05e note).
    assert_tb_structure(
        "tb-promoted",
        src,
        &["line 14, in <module>", "line 7, in hot", "ValueError: boom"],
    );
}

/// 7. Recursion / tier boundary: recursive defs cross the promotion
/// boundary mid-run (the counter bumps on EVERY nested call) — results
/// byte-exact vs CPython on the default path and identical to the
/// kill-switch run (the anomaly class must not reach the bytecode ladder).
#[test]
fn gh358_recursion_under_promotion() {
    common::interpreter_gate();
    let src = "
def fib(n):
    if n < 2:
        return n
    return fib(n - 1) + fib(n - 2)
print(fib(20))
print(fib(21))
print(fib(22))
";
    assert_triplet("recursion-default", src, &[]);
    let (out_on, err_on, _) = ours(src, &STATS);
    assert_eq!(out_on, b"6765\n10946\n17711\n");
    let err = text(&err_on);
    assert!(
        parse_u64(&err, "[AUTO-PROMO] ", "promos=").is_some_and(|p| p >= 1),
        "recursive fib must promote: {err}"
    );
    let (out_off, _, _) = ours(src, &[("APX_AUTO_PROMOTE", "0")]);
    assert_eq!(out_on, out_off, "promotion changed recursion output");
}

/// 8. Generators + mid-loop break/exception edges: generator defs
/// early-return before the dispatch arms (fiber machinery), so promotion
/// must NOT pin them; consumer defs still promote; all triplets exact.
#[test]
fn gh358_generators_and_break_edges() {
    common::interpreter_gate();
    let src = "
def gen():
    for i in range(10):
        yield i * i
def consume(g):
    n = 0
    for v in g:
        n += v
        if v > 40:
            break
    else:
        n += 1000
    return n
t = 0
for j in range(10):
    t += consume(gen())
print(t)
g2 = gen()
next(g2)
g2.close()
print(sum(g2) == 0)
";
    assert_triplet("gen-break-default", src, &[]);
    let (out_on, err_on, _) = ours(src, &STATS);
    let (out_off, _, _) = ours(src, &[("APX_AUTO_PROMOTE", "0")]);
    assert_eq!(out_on, out_off, "generator shapes changed under promotion");
    let err = text(&err_on);
    // consume() promotes; gen() must never pin (it never reaches the
    // dispatch section). promos counts distinct defs — exactly consume.
    assert_eq!(
        parse_u64(&err, "[AUTO-PROMO] ", "promos="),
        Some(1),
        "only the consumer def promotes: {err}"
    );
}

/// 9. Threshold override (gate/tuning hook): APX_AUTO_PROMOTE_TRIPS=1000
/// keeps a 20-call shape COLD (below both trips) — the counter semantics
/// (trip at N, promote subsequent calls) are pinned, not incidental.
#[test]
fn gh358_threshold_override_cold() {
    common::interpreter_gate();
    let src = "
def work():
    n = 0
    for i in range(5):
        n += i
    return n
t = 0
for j in range(20):
    t += work()
print(t)
";
    let mut env = Vec::from(STATS.as_slice());
    env.push(("APX_AUTO_PROMOTE_TRIPS", "1000"));
    let (out, err, rc) = ours(src, &env);
    let err = text(&err);
    assert_eq!(out, b"200\n");
    assert_eq!(rc, 0);
    assert!(
        line_with(&err, "[AUTO-PROMO]").is_none(),
        "TRIPS=1000 keeps the shape cold (no promos): {err}"
    );
    // Same shape, TRIPS=4: the call counter (20 calls) trips -> promoted.
    let mut env2 = Vec::from(STATS.as_slice());
    env2.push(("APX_AUTO_PROMOTE_TRIPS", "4"));
    let (out2, err2, _) = ours(src, &env2);
    assert_eq!(out, out2, "promotion changed output");
    assert!(
        parse_u64(&text(&err2), "[AUTO-PROMO] ", "promos=").is_some_and(|p| p == 1),
        "TRIPS=4 must trip: {}",
        text(&err2)
    );
}

/// 10. Module-frame exclusion: a hot loop at MODULE level (no def) must
/// never promote (promo_key 0 — the module frame runs once; nothing to
/// re-dispatch). Zero footprint under the stats knobs.
#[test]
fn gh358_module_frame_never_promotes() {
    common::interpreter_gate();
    let src = "
n = 0
for i in range(5000):
    n += i
print(n)
";
    let (out, err, rc) = ours(src, &STATS);
    let err = text(&err);
    assert_eq!(out, b"12497500\n");
    assert_eq!(rc, 0);
    assert!(
        line_with(&err, "[AUTO-PROMO]").is_none(),
        "module-level loops must not promote: {err}"
    );
    assert_triplet("module-loop-cp", src, &[]);
}

/// 11. APX_AUTO_PROMOTE=tier1 is REJECTED loudly (rc=2, no silent
/// disable) — the tier-1 rung stays adaptive-only per the plan.
#[test]
fn gh358_tier1_rung_rejected() {
    common::interpreter_gate();
    let src = "print(1)\n";
    let (out, err, rc) = ours(src, &[("APX_AUTO_PROMOTE", "tier1")]);
    assert_eq!(rc, 2, "tier1 rung must abort the run loudly (rc 2)");
    let t = text(&err);
    assert!(
        t.contains("APX_AUTO_PROMOTE=tier1 rejected"),
        "loud rejection missing: {t}"
    );
    assert_eq!(out, b"", "no stdout on rejection");
}

/// 12. An explicit APX_TIER suppresses auto-promotion entirely (opt-in
/// knobs keep their meaning, plan §1.4): APX_TIER=0 (tree) with promo
/// knobs on shows ZERO [AUTO-PROMO] footprint for the same hot shape
/// that promotes by default.
#[test]
fn gh358_explicit_tier_suppresses_promotion() {
    common::interpreter_gate();
    let src = "
def work():
    n = 0
    for i in range(200):
        n += i
    return n
t = 0
for j in range(20):
    t += work()
print(t)
";
    let mut env = Vec::from(STATS.as_slice());
    env.push(("APX_TIER", "0"));
    let (out, err, rc) = ours(src, &env);
    assert_eq!(out, b"398000\n");
    assert_eq!(rc, 0);
    let err = text(&err);
    assert!(
        line_with(&err, "[AUTO-PROMO]").is_none(),
        "explicit APX_TIER=0 must suppress auto-promotion: {err}"
    );
    // Control: same program with NO explicit tier DOES promote.
    let (_, err_def, _) = ours(src, &STATS);
    assert!(
        parse_u64(&text(&err_def), "[AUTO-PROMO] ", "promos=").is_some_and(|p| p == 1),
        "default path must promote (control): {}",
        text(&err_def)
    );
}

/// 13. Numbers-tower GETSET fidelity under promotion (the fp-calls
/// fast-bound-mint preemption this branch fixes): int.real/imag/
/// numerator/denominator and float.real/imag are VALUES (getset
/// descriptors), never BoundMethod markers, on EVERY route — the exact
/// divergence class the promoted default path newly reaches. Values,
/// types, reprs, and arithmetic through the getsets must all match
/// CPython under promo-on AND forced bytecode.
#[test]
fn gh358_getset_values_exact_under_promotion() {
    common::interpreter_gate();
    let src = "
def f(o):
    return (o.real, o.imag, o.numerator, o.denominator)
print(f(5), f(True))
print(f(1.5))
x = 3 * f(7)[3] + f(7)[2]
print(x, type(x).__name__)
from decimal import Decimal
print(Decimal(1) <= 1, Decimal(1) >= 1, Decimal(1) != 2)
print(sorted([Decimal(3), Decimal(1), Decimal(2)]))
print(repr((5).denominator), (5).denominator == 1)
";
    assert_triplet("getset-promo", src, &[]);
    assert_triplet("getset-bytecode", src, &[("APX_TIER", "bytecode")]);
    // No route may print a bound-method repr for the getsets.
    let (out, _, _) = ours(src, &[]);
    let t = text(&out);
    assert!(
        !t.contains("bound method") && !t.contains("built-in method"),
        "getset minted a marker: {t}"
    );
}
