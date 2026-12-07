//! gh #254 + gh #255 — the bytecode tier's frame-exit iterator prune must
//! keep ALIASED (user-held) iterators live, and a pull on a missing
//! registry id must never answer a silent fresh-empty stream.
//!
//! CLASS: the gh #200 alias-class (fix 2e49ca26 guarded the tree tier's
//! Stmt::For break-prune via `register_iter_tracked`'s `aliased` flag; the
//! bytecode tier shares the table but NOT the guard).
//!
//! gh #254 mechanism: `Instr::GetIter` (bytecode_interp.rs) pushes every
//! even registered id onto `frame_iter_ids` with no freshness check, and
//! the frame-exit prune removes every one of them. When GetIter ALIASED a
//! pre-existing iterator object the user still holds (`iter(d)` passed to
//! the for), the table entry IS the user's iterator — removing it at frame
//! exit made the later `next(it)` in the CALLER's frame answer a fresh
//! empty Seq (silent StopIteration) instead of resuming, and destroyed the
//! dict-cursor's parked sticky rejection. Same-frame loops are unaffected
//! (the prune fires only at frame exit) — the divergence needs the loop
//! and the later pull in DIFFERENT frames.
//!
//! gh #255 amplifier: `pull_iter_inner`'s missing-id guard re-inserted a
//! fresh EMPTY Seq under any missing id, converting every alias-class
//! prune into a silent wrong answer (raw StopIteration) instead of a loud
//! failure. Fix: the re-insert is scoped to the 02.08f CallFn re-pull
//! contract (a CallFn iterator exists process-wide); every other missing
//! even-id pull raises SystemError — except ids recorded EXHAUSTED
//! (the documented exhaustion-prune delivery path, audit rows 3/4:
//! a later next() on a cleanly exhausted iterator must answer
//! StopIteration, CPython-exact) which still answer empty.
//!
//! Pins (each RED on bytecode before the #254 fix, GREEN after;
//! CPython 3.14.7 truth recorded live at pin time):
//!   1. cross_frame_break_resume   — loop in callee, next(it) in caller
//!   2. cross_frame_sticky         — break + mutate + next(it) in caller:
//!                                   sticky RuntimeError survives the frame
//!   3. cross_frame_sticky_repoll  — the sticky raises AGAIN on re-pull
//!   4. cross_frame_mixed_types    — list / tuple / range / str / dict
//!                                   iterators aliased across frames
//!   5. cross_frame_nested_loops   — nested for over the SAME aliased it
//!   6. cross_frame_reiterate      — resume the aliased iterator with a
//!                                   for-loop (not next()) in the caller
//!   7. generator_alias_cross_frame — the NEGATIVE pin: generator (odd-id)
//!                                   aliases were never pruned; exact
//!   8. same_frame_break_resume    — the was-already-exact base
//!   9. exhausted_reiterate_empty  — clean exhaustion then list(it): []
//!                                   (the #255 exhaustion-delivery pin)
//!  10. exhausted_next_stopiter    — clean exhaustion then next(it):
//!                                   StopIteration (never SystemError)
//!  11. callfn_repull_zip          — 02.08f iter(callable, sentinel)
//!                                   re-pull contract keeps answering

use std::process::Command;

mod common;

/// (name, source, expected stdout per CPython 3.14.7, expected rc).
/// Every cross-frame shape wraps the loop in a callee and pulls in the
/// caller — the exact geometry the audit's live repro pinned.
const PROBES: &[(&str, &str, &str, i32)] = &[
    (
        "cross_frame_break_resume",
        r#"
def run(d):
    it = iter(d)
    for k in it:
        break
    return it

d = {'a': 1, 'b': 2, 'c': 3}
it = run(d)
print(next(it))
"#,
        "b\n",
        0,
    ),
    (
        "cross_frame_sticky",
        r#"
def run(d):
    it = iter(d)
    for k in it:
        break
    return it

d = {'a': 1, 'b': 2, 'c': 3}
it = run(d)
first = next(it)
d['zz'] = 9
try:
    next(it)
    print(first, 'NORaise')
except RuntimeError as e:
    print(first, 'RuntimeError:', e)
except StopIteration:
    print(first, 'StopIteration')
"#,
        "b RuntimeError: dictionary changed size during iteration\n",
        0,
    ),
    (
        "cross_frame_sticky_repoll",
        r#"
def run(d):
    it = iter(d)
    for k in it:
        break
    return it

d = {'a': 1, 'b': 2, 'c': 3}
it = run(d)
first = next(it)
d['zz'] = 9
verdicts = []
for _pull in range(2):
    try:
        next(it)
        verdicts.append('NORaise')
    except RuntimeError:
        verdicts.append('RuntimeError')
    except StopIteration:
        verdicts.append('StopIteration')
print(first, verdicts)
"#,
        "b ['RuntimeError', 'RuntimeError']\n",
        0,
    ),
    (
        "cross_frame_mixed_types",
        r#"
def run1(v):
    it = iter(v)
    for k in it:
        break
    return it
it1 = run1([10, 20, 30])
it2 = run1((1, 2, 3))
it3 = run1(range(100, 105))
it4 = run1("xy")
it5 = run1({'p': 1, 'q': 2, 'r': 3})
print(next(it1), next(it2), next(it3), next(it4), next(it5))
"#,
        "20 2 101 y q\n",
        0,
    ),
    (
        "cross_frame_nested_loops",
        r#"
def run(d):
    it = iter(d)
    for k in it:
        for j in (1, 2):
            break
        if k == 'a':
            break
    return it
d = {'a': 1, 'b': 2, 'c': 3}
it = run(d)
print(next(it))
"#,
        "b\n",
        0,
    ),
    (
        "cross_frame_reiterate",
        r#"
def run(d):
    it = iter(d)
    for k in it:
        break
    return it
d = {'a': 1, 'b': 2, 'c': 3}
it = run(d)
out = []
for k in it:
    out.append(k)
print(out)
"#,
        "['b', 'c']\n",
        0,
    ),
    (
        "generator_alias_cross_frame",
        r#"
def g():
    yield 1
    yield 2
def run():
    gt = g()
    for k in gt:
        break
    return gt
gt = run()
print(next(gt))
"#,
        "2\n",
        0,
    ),
    (
        "same_frame_break_resume",
        r#"
it = iter([1, 2, 3])
for k in it:
    break
print(next(it))
"#,
        "2\n",
        0,
    ),
    (
        "exhausted_reiterate_empty",
        r#"
it = iter([1, 2])
list(it)
print(list(it))
"#,
        "[]\n",
        0,
    ),
    (
        "exhausted_next_stopiter",
        r#"
it = iter([1])
list(it)
try:
    next(it)
    print('NORaise')
except StopIteration:
    print('StopIteration')
except RuntimeError as e:
    print('RuntimeError:', e)
"#,
        "StopIteration\n",
        0,
    ),
    (
        "callfn_repull_zip",
        r#"
import itertools
args = ['a', 'b', 'c']
defaults = [1, 2]
d = itertools.chain(itertools.repeat(None, 1), defaults)
first = list(zip(args, d))
second = list(zip(args, d))
print(first)
print(second)
"#,
        "[('a', None), ('b', 1), ('c', 2)]\n[]\n",
        0,
    ),
];

const TIERS: &[&str] = &["tree", "adaptive", "bytecode"];

fn run_engine(src: &str, tier: &str) -> (String, String, i32) {
    let (out, err, rc) = common::run_aprun_eval_with_env(src, &[("APX_TIER", tier)]);
    (
        String::from_utf8_lossy(&out).into_owned(),
        String::from_utf8_lossy(&err).into_owned(),
        rc,
    )
}

fn run_reference(src: &str) -> Option<(String, i32)> {
    let py = common::reference_or_skip()?;
    let dir = std::env::temp_dir();
    let path = dir.join(format!("gh254_{}.py", std::process::id()));
    std::fs::write(&path, src).expect("write reference probe");
    let out = Command::new(py)
        .arg(&path)
        .output()
        .expect("spawn reference");
    std::fs::remove_file(&path).ok();
    Some((
        String::from_utf8_lossy(&out.stdout).into_owned(),
        out.status.code().unwrap_or(-1),
    ))
}

/// THE pin: every probe x every tier matches the recorded CPython bytes
/// (and the live reference when one resolves). rc compared separately.
/// The bytecode tier is the issue's named diverger; tree + adaptive ride
/// along so a fix cannot tier-trade.
#[test]
fn gh254_aliasguard_all_tiers() {
    common::interpreter_gate();
    for (name, src, want_out, want_rc) in PROBES {
        if let Some((ref_out, ref_rc)) = run_reference(src) {
            assert_eq!(
                ref_out, *want_out,
                "{name}: live CPython drifted from the recorded bytes"
            );
            assert_eq!(ref_rc, *want_rc, "{name}: live CPython rc drifted");
        }
        for tier in TIERS {
            let (out, err, rc) = run_engine(src, tier);
            assert_eq!(
                out, *want_out,
                "{name} [{tier}]: stdout diverges from CPython 3.14.7\nstderr: {err}"
            );
            assert_eq!(rc, *want_rc, "{name} [{tier}]: rc {rc} != {want_rc}");
        }
    }
}
