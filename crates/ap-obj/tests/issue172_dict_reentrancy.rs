//! Issue #172 — PyDict self-deadlock: the probe paths (`find_or_claim`,
//! `get_hashed`, `pop`) ran `values_eq` UNDER the dict's `state` Mutex;
//! the Obj payload arms lock a KEY's `attrs: Mutex<Gc<PyDict>>`, and for
//! a self-keyed dict (`d = c.__dict__; d[c] = 0`) that payload IS the
//! same dict — std Mutex is not reentrant -> hard hang from plain
//! Python. Cross-thread it is the audit's ABBA vs the attr-fallback
//! order.
//!
//! These are the value-layer RED tests (no interpreter spawn needed —
//! the hang lives entirely in `ap-obj::dict`). Each risky call runs on a
//! detached worker thread joined with a hard timeout: pre-fix the worker
//! parks on the self-deadlocked mutex forever and the watchdog FAILS the
//! test ("#172 DEADLOCK"); the process still exits because the hung
//! worker is detached (libtest ends via the main thread). Post-fix every
//! call completes and the assertions pin the replayed answers to
//! CPython 3.14.7 (probed 2026-12-01; see the end-to-end fenced
//! differential in `crates/ap-run/tests/issue172_dict_reentrancy.rs`).
//!
//! The fix: `probe_safe` abstains under-guard on any pair whose
//! `values_eq` can lock (`eq_pair_can_block`); the caller snapshots the
//! state, RELEASES the guard, and replays the blocking probe on the
//! detached copy (the #83 abstention-replay shape, guard-released). The
//! mutating paths re-acquire and apply under a structural slot-identity
//! re-check. `Entry` additionally stores the insert-time hash so
//! `resize`/`popitem` never re-call `py_hash` (which locks the same
//! attrs) under the guard.

use ap_obj::dict::PyDict;
use ap_obj::int::Int;
use ap_obj::object::ObjKind;
use ap_obj::value::{Tuple, Value};
use ap_obj::{Gc, PyObject};
use std::sync::mpsc;

fn i(v: i64) -> Value {
    Value::Int(Int::from_i64(v))
}
fn s(v: &str) -> Value {
    Value::Str(ap_obj::PyString::new(v))
}

/// A plain user instance — the `class C: pass` of the issue snippet. Its
/// `attrs` dict is the `c.__dict__` the issue keys into.
fn fresh_c() -> Gc<PyObject> {
    PyObject::new(ObjKind::UserInstance, "C")
}

/// `(obj,)` — the tuple-key carrier of the recursion test.
fn tup1(obj: Gc<PyObject>) -> Value {
    Value::Tuple(Gc::new(Tuple(vec![Value::Obj(obj)])))
}

/// Free function (not a closure) so `move` worker closures can use it
/// repeatedly without consuming it.
fn obj(o: Gc<PyObject>) -> Value {
    Value::Obj(o)
}

/// The hang window used by every case: comfortably above any real runtime
/// of these O(small) dict ops (µs), far below a deadlocked forever.
const DEADLINE: std::time::Duration = std::time::Duration::from_secs(10);

/// Run `f` on a detached worker; FAIL (not hang) if it does not complete
/// within DEADLINE. Values are Send/Sync since 02.09b (Mutex interiors,
/// Gc = Arc), so the closure crosses the thread boundary legally.
fn no_deadlock<T: Send + 'static>(label: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let r = f();
        let _ = tx.send(r);
    });
    match rx.recv_timeout(DEADLINE) {
        Ok(v) => v,
        Err(_) => panic!("#172 DEADLOCK: {label} did not complete within {DEADLINE:?}"),
    }
}

/// The exact issue #172 repro at the value layer. CPython ground truth:
/// `class C: pass; c=C(); d=c.__dict__; d[c]=0; d[C()]=1` -> len 2;
/// `d[c]` -> 0; `c in d` -> True; `C() in d` -> False (identity keys).
#[test]
fn issue172_self_keyed_dict_insert_get_contains_pop_complete() {
    let c = fresh_c();
    let d: Gc<PyDict> = c.attrs.lock().unwrap_or_else(|p| p.into_inner()).clone();

    // d[c] = 0
    {
        let (d, c) = (d.clone(), c.clone());
        no_deadlock("set(self-key, 0)", move || {
            d.set(obj(c), i(0)).expect("set self key");
        });
    }
    // d[C()] = 1 — the hanging probe: values_eq(existing Obj key, fresh Obj)
    {
        let d2 = d.clone();
        no_deadlock("set(other-Obj-key, 1)", move || {
            d2.set(obj(fresh_c()), i(1)).expect("set second Obj key");
        });
    }
    // CPython: len 2
    {
        let d2 = d.clone();
        assert_eq!(no_deadlock("len", move || d2.len()), 2);
    }
    // d[c] -> 0 (get_hashed path through the Obj-key probe chain)
    {
        let (d2, c2) = (d.clone(), c.clone());
        let look = no_deadlock("get(self-key)", move || d2.get(&obj(c2)));
        assert!(
            matches!(&look, Some(Value::Int(n)) if n.to_i64() == Some(0)),
            "d[c] must replay to 0, got {look:?}"
        );
    }
    // c in d -> True; C() in d -> False
    {
        let (d2, c2) = (d.clone(), c.clone());
        let (in1, in2) = no_deadlock("contains", move || {
            (d2.contains(&obj(c2)), d2.contains(&obj(fresh_c())))
        });
        assert!(in1, "c in d must be True");
        assert!(!in2, "fresh C() in d must be False (identity equality)");
    }
    // del d[c] -> pop through the same chain; then len 1, c in d False
    {
        let (d2, c2) = (d.clone(), c.clone());
        let popped = no_deadlock("pop(self-key)", move || d2.pop(&obj(c2)));
        let popped = popped.unwrap_or_else(|e| panic!("pop(self-key) raised {e:?}"));
        assert!(
            matches!(&popped, Some(Value::Int(n)) if n.to_i64() == Some(0)),
            "pop must return the stored 0, got {popped:?}"
        );
    }
    {
        let (d2, c2) = (d.clone(), c.clone());
        let (len2, in3) = no_deadlock("post-pop", move || (d2.len(), d2.contains(&obj(c2))));
        assert_eq!(len2, 1);
        assert!(!in3);
    }
}

/// Second hang site (audit-adjacent): `resize_to` re-hashed every stored
/// key with `py_hash` UNDER the state guard, and `py_hash(UserInstance)`
/// locks the instance `attrs` — so the growth resize of a dict that HOLDS
/// a self-key deadlocked identically before any Obj-vs-Obj comparison
/// even ran. CPython runs this in ~µs (probe: 3.14.7 prints 9 then
/// `True True False`).
#[test]
fn issue172_growth_resize_with_stored_self_key_completes() {
    let c = fresh_c();
    let d: Gc<PyDict> = c.attrs.lock().unwrap_or_else(|p| p.into_inner()).clone();
    let (d2, c2) = (d.clone(), c.clone());
    no_deadlock("resize-under-self-key", move || {
        d2.set(Value::Obj(c2.clone()), i(0)).expect("set self key");
        // Fresh dict at cap 8 crosses the 2/3 load line well before the
        // 9th entry — the growth resize walks the stored Obj key.
        for k in 0..8 {
            d2.set(s(&format!("k{k}")), i(k)).expect("set str key");
        }
        assert_eq!(d2.len(), 9);
        // The self key still resolves (insert-time hash kept, replayed
        // probe through the Obj chain), and identity misses stay misses.
        assert!(d2.contains(&Value::Obj(c2.clone())));
        assert!(!d2.contains(&Value::Obj(fresh_c())));
        assert!(d2.contains(&s("k3")));
    });
}

/// The tuple-keyed variant from the mission: `values_eq` recurses through
/// Tuple elements into (Obj, Obj) payload arms, so `d[(c,)]` carries the
/// SAME hang through a non-Obj top-level key. CPython (3.14.7, recorded):
/// len 2, `(c,) in d` True, `d[(c,)]` == 0, pop leaves len 1.
#[test]
fn issue172_tuple_keyed_recursion_completes() {
    let k = fresh_c();
    let e = PyDict::new();
    {
        let (e2, k2) = (e.clone(), k.clone());
        no_deadlock("set tuple-Obj keys", move || {
            e2.set(tup1(k2), i(7)).expect("set (k,)");
            e2.set(tup1(fresh_c()), i(8)).expect("set (C(),)");
        });
    }
    let (len_, hit, val, miss) = {
        let (e2, k2) = (e.clone(), k.clone());
        no_deadlock("tuple probes", move || {
            let q = tup1(k2);
            (
                e2.len(),
                e2.contains(&q),
                e2.get(&q),
                e2.contains(&tup1(fresh_c())),
            )
        })
    };
    assert_eq!(len_, 2);
    assert!(hit, "(k,) in e must be True");
    assert!(
        matches!(&val, Some(Value::Int(n)) if n.to_i64() == Some(7)),
        "e[(k,)] must be 7, got {val:?}"
    );
    assert!(!miss, "fresh (C(),) must miss (identity elements)");
    let popped = {
        let (e2, k2) = (e.clone(), k.clone());
        no_deadlock("pop tuple key", move || e2.pop(&tup1(k2)))
    };
    let popped = popped.unwrap_or_else(|e| panic!("pop tuple key raised {e:?}"));
    assert!(popped.is_some());
    assert_eq!(e.len(), 1);
}

/// The #83 abstention machinery must STAY exact where it already was and
/// abstain ONLY where a pair can block:
/// - identity-only Obj keys (Type/Function kinds) answer under-guard
///   (`contains_hashed_decidable` returns Some) — hot class-keyed dicts
///   keep their fast path;
/// - payload-Obj keys (UserInstance) abstain (None) so the caller
///   replays the generic probe — never a wrong Some(true/false) from a
///   skipped comparison.
#[test]
fn issue172_decidable_probe_abstains_only_on_blocking_pairs() {
    use ap_obj::hash;
    let d = PyDict::new();
    let ty = PyObject::new(ObjKind::Type, "int");
    let hty = hash::py_hash(&Value::Obj(ty.clone())).expect("type obj hash") as u64;
    d.set(Value::Obj(ty.clone()), i(1)).expect("set type key");
    // (identity Obj, identity Obj): no payload arms run -> definitive.
    assert_eq!(
        d.contains_hashed_decidable(&Value::Obj(ty.clone()), hty),
        Some(true),
        "identity-only Obj keys must stay under-guard decidable"
    );
    let q = PyObject::new(ObjKind::Type, "str");
    let hq = hash::py_hash(&Value::Obj(q.clone())).expect("other type obj hash") as u64;
    assert_eq!(
        d.contains_hashed_decidable(&Value::Obj(q), hq),
        Some(false),
        "miss with only identity keys must be definitive"
    );
    // UserInstance key: the payload arm can lock -> abstain -> the caller
    // replays (and the replay, guard-released, is where the self-keyed
    // hang would otherwise live).
    let c = fresh_c();
    let hc = hash::py_hash(&Value::Obj(c.clone())).expect("instance obj hash") as u64;
    d.set(Value::Obj(c.clone()), i(2))
        .expect("set instance key");
    assert_eq!(
        d.contains_hashed_decidable(&Value::Obj(c.clone()), hc),
        None,
        "payload-Obj key must ABSTAIN (caller replays the exact generic probe)"
    );
    // The generic replay path still answers it exactly:
    assert!(d.contains_hashed(&Value::Obj(c.clone()), hc));
}

/// Regression pin for the hot scalar path the rewrite must not touch:
/// S-01-23 collapse (`{1: 'a', 1.0: 'b', True: 'c'}` -> `{1: 'c'}` —
/// cpython_differential.rs pins the same repr) rides the exact
/// under-guard `probe_safe` with zero abstentions.
#[test]
fn issue172_scalar_collapse_path_unchanged() {
    let d = PyDict::new();
    d.set(i(1), s("a")).expect("set 1");
    d.set(Value::Float(1.0), s("b")).expect("set 1.0");
    d.set(Value::Bool(true), s("c")).expect("set True");
    assert_eq!(d.len(), 1);
    let got = d.get(&i(1)).expect("collapse lookup");
    assert!(matches!(got, Value::Str(_)));
    assert_eq!(
        ap_obj::ops::repr(&Value::Dict(d)).expect("repr"),
        "{1: 'c'}",
        "S-01-23 collapse repr (cpython_differential pin)"
    );
}
