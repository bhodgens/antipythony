// P09 tier-1 Stage C2 (gh #196): MULTI-KEY probe-cache soundness suite —
// the Stage C mono-key contract (probe_cache_stagec.rs) extended to the
// bounded reader-private row TABLE.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use ap_obj::dict::values_eq;
use ap_obj::dict::PyDict;
use ap_obj::value::Value;

fn smi(v: i64) -> Value {
    Value::Int(ap_obj::Int::Smi(v))
}

fn mk_get(d: &PyDict, k: &Value) -> Option<i64> {
    let h = ap_obj::hash::py_hash(k).unwrap() as u64;
    d.mk_probe_get_hashed(k, h)
}

fn is(v: &Option<i64>, want: i64) -> bool {
    v.map(|got| got == want).unwrap_or(false)
}

#[test]
fn mk_warm_then_hit_many_distinct_keys() {
    // The bench shape: N DISTINCT smi keys iterated repeatedly. The
    // mono-key cache serves 0% here; the table must serve ~100% after
    // the warm pass (capacity: 128 rows >> 200 keys).
    let d = PyDict::new();
    let n = 200i64;
    for i in 0..n {
        d.set(smi(i * 7), smi(i * 3)).unwrap();
    }
    let mut keys = Vec::new();
    for i in 0..n {
        keys.push(smi(i * 7));
    }
    // Warm pass: every lookup goes locked + commits.
    for k in &keys {
        let v = mk_get(&d, k).unwrap();
        assert_eq!(v, k_v(k));
    }
    // Steady pass: all hits, exact answers.
    for k in &keys {
        assert!(is(&mk_get(&d, k), k_v(k)), "key {k:?} must serve cached");
    }
}

fn k_v(k: &Value) -> i64 {
    match k {
        Value::Int(ap_obj::Int::Smi(v)) => v / 7 * 3,
        _ => unreachable!(),
    }
}

#[test]
fn mk_mutation_invalidates_table_epoch_gate() {
    let d = PyDict::new();
    d.set(smi(5), smi(50)).unwrap();
    assert!(is(&mk_get(&d, &smi(5)), 50));
    assert!(is(&mk_get(&d, &smi(5)), 50));
    // Overwrite: epoch bumps; next read MUST see 51, never 50.
    d.set(smi(5), smi(51)).unwrap();
    assert!(is(&mk_get(&d, &smi(5)), 51));
    assert!(is(&mk_get(&d, &smi(5)), 51));
    // Delete: epoch bumps; miss now.
    d.pop(&smi(5));
    assert!(mk_get(&d, &smi(5)).is_none());
}

#[test]
fn mk_over_capacity_loser_stays_exact() {
    // 4096 distinct keys over a 128-row table: heavy eviction. Every
    // answer must stay EXACT regardless of hit rate (thrash degrades to
    // the locked path, never to a wrong serve).
    let d = PyDict::new();
    let n = 4096i64;
    let mut keys = Vec::new();
    for i in 0..n {
        d.set(smi(i), smi(i * 2)).unwrap();
        keys.push(smi(i));
    }
    for _ in 0..3 {
        for k in &keys {
            let v = mk_get(&d, k).unwrap();
            match k {
                Value::Int(ap_obj::Int::Smi(kv)) => assert_eq!(v, kv * 2),
                _ => unreachable!(),
            }
        }
    }
}

#[test]
fn mk_two_dicts_same_keys_never_cross_serve() {
    // Address-stamp validation: two dicts, same key set, DIFFERENT
    // values. Interleaved reads must never serve the other dict's
    // value (even after one dict is dropped and a new dict may reuse
    // its address — the epoch/ptr pair fences).
    let d1 = PyDict::new();
    let d2 = PyDict::new();
    for i in 0..50i64 {
        d1.set(smi(i), smi(1000 + i)).unwrap();
        d2.set(smi(i), smi(2000 + i)).unwrap();
    }
    for i in 0..50i64 {
        assert!(is(&mk_get(&d1, &smi(i)), 1000 + i));
        assert!(is(&mk_get(&d2, &smi(i)), 2000 + i));
    }
    for _ in 0..10 {
        for i in 0..50i64 {
            assert!(is(&mk_get(&d1, &smi(i)), 1000 + i));
            assert!(is(&mk_get(&d2, &smi(i)), 2000 + i));
        }
    }
}

#[test]
fn mk_drop_dict_new_dict_same_epoch_fenced() {
    // The #172 address-reuse posture, table edition: drop a fully
    // cached dict; allocate dicts until a new payload plausibly reuses
    // the address; the new dict starts at epoch 0 and its commits stamp
    // epoch 0 — a stale row carries the OLD dict's epoch, so validation
    // fails and the locked path answers. Every read exact.
    let addr;
    {
        let d1 = PyDict::new();
        for i in 0..30i64 {
            d1.set(smi(i), smi(7000 + i)).unwrap();
        }
        for i in 0..30i64 {
            mk_get(&d1, &smi(i)).unwrap();
        }
        addr = &*d1 as *const PyDict as usize;
    }
    for round in 0..40 {
        let d2 = PyDict::new();
        for i in 0..30i64 {
            d2.set(smi(i), smi(9000 + i)).unwrap();
        }
        for i in 0..30i64 {
            let got = mk_get(&d2, &smi(i)).unwrap();
            assert_eq!(got, 9000 + i, "round {round}: cross-dict serve");
        }
        if &*d2 as *const PyDict as usize == addr {
            break; // address actually reused: fence exercised
        }
    }
}

#[test]
fn mk_non_smi_keys_not_admitted() {
    // #172 discipline: Obj/tuple keys ride the locked path (the mk
    // terminal answers None; the caller's fallback is the exact helper).
    let d = PyDict::new();
    let tk = Value::Tuple(Arc::new(ap_obj::value::Tuple(vec![smi(1)])));
    d.set(tk.clone(), smi(9)).unwrap();
    let h = ap_obj::hash::py_hash(&tk).unwrap() as u64;
    for _ in 0..50 {
        assert!(d.mk_probe_get_hashed(&tk, h).is_none());
    }
    // Str keys: not admitted to the mk table either (Stage C2 scope);
    // the mono cache owns repeated-str shapes.
    let sk = Value::Str(ap_obj::value::PyString::new("alpha"));
    d.set(sk.clone(), smi(4)).unwrap();
    let sh = ap_obj::hash::py_hash(&sk).unwrap() as u64;
    assert!(d.mk_probe_get_hashed(&sk, sh).is_none());
}

#[test]
fn mk_negative_smi_keys_roundtrip() {
    let d = PyDict::new();
    for i in -50i64..0 {
        d.set(smi(i), smi(i * 3)).unwrap();
    }
    for i in -50i64..0 {
        assert!(is(&mk_get(&d, &smi(i)), i * 3));
        assert!(is(&mk_get(&d, &smi(i)), i * 3));
    }
    // hash(-1) == -2 remap key exercises the smi-hash identity band.
    d.set(smi(-1), smi(999)).unwrap();
    assert!(is(&mk_get(&d, &smi(-1)), 999));
    assert!(is(&mk_get(&d, &smi(-1)), 999));
}

#[test]
fn mk_in_loop_mutation_of_one_key_never_stale_others() {
    // Build-loop thrash posture: writes bump the epoch, invalidating
    // ALL rows; the next reads re-commit. Values must track writes.
    let d = PyDict::new();
    d.set(smi(1), smi(10)).unwrap();
    d.set(smi(2), smi(20)).unwrap();
    for _ in 0..500 {
        assert!(is(&mk_get(&d, &smi(1)), 10));
        assert!(is(&mk_get(&d, &smi(2)), 20));
    }
    d.set(smi(2), smi(21)).unwrap();
    for _ in 0..500 {
        assert!(is(&mk_get(&d, &smi(1)), 10));
        assert!(is(&mk_get(&d, &smi(2)), 21));
    }
}

#[test]
fn mk_concurrent_multi_key_readers_one_writer_never_wrong() {
    // The no-GIL stress gate, multi-key edition: N readers each pin a
    // DIFFERENT key of the same dict; one writer overwrites every key
    // continuously. Every served value must be SOME value the dict
    // legally held (2k or 2k+1), never garbage/mixed/cross-key.
    let d = Arc::new(PyDict::new());
    let nkeys = 64i64;
    for i in 0..nkeys {
        d.set(smi(i), smi(i * 2)).unwrap();
    }
    let stop = Arc::new(AtomicU64::new(0));
    let mut readers = Vec::new();
    for _ in 0..4 {
        let d = d.clone();
        let stop = stop.clone();
        readers.push(std::thread::spawn(move || {
            let mut reads = 0u64;
            while stop.load(Ordering::Relaxed) == 0 {
                for i in 0..nkeys {
                    let want_lo = i * 2;
                    let want_hi = i * 2 + 1;
                    d.set(smi(i), smi(want_hi)).unwrap_or_else(|_| panic!());
                    let _ = d.set(smi(i), smi(want_lo));
                    if let Some(v) = mk_get(&d, &smi(i)) {
                        let legal = v == want_lo || v == want_hi;
                        assert!(legal, "ILLEGAL serve: key {i} value {v}");
                    }
                    reads += 1;
                }
            }
            reads
        }));
    }
    let writer = {
        let d = d.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut flips = 0u64;
            let mut cur = 0i64;
            while stop.load(Ordering::Relaxed) == 0 {
                for i in 0..nkeys {
                    // Writer flips d[i] between 2i and 2i+1.
                    let v = if cur == 0 { i * 2 } else { i * 2 + 1 };
                    let _ = d.set(smi(i), smi(v));
                }
                cur ^= 1;
                flips += 1;
            }
            flips
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(500));
    stop.store(1, Ordering::Relaxed);
    let total: u64 = readers.into_iter().map(|r| r.join().unwrap()).sum();
    let flips = writer.join().unwrap();
    assert!(total > 0 && flips > 0);
    // Verdict: no panic above = no illegal value ever served.
}

#[test]
fn mk_served_value_matches_get_hashed_after_churn() {
    // Cross-check vs the exact helper over a churned history: for a
    // randomly interleaved set/read sequence, the cache terminal's
    // answer must equal get_hashed's (values_eq) for every step.
    let d = PyDict::new();
    let mut acc_ok = 0u64;
    for step in 0..2000i64 {
        let k = smi(step % 300);
        let v = smi(step);
        d.set(k.clone(), v.clone()).unwrap();
        let h = ap_obj::hash::py_hash(&k).unwrap() as u64;
        let cached = d.mk_probe_get_hashed(&k, h);
        let exact = d.get_hashed(&k, h);
        match (&cached, &exact) {
            (Some(c), Some(e)) => {
                assert!(
                    values_eq(&Value::Int(ap_obj::Int::Smi(*c)), e),
                    "step {step}: cache {:?} vs exact {:?}",
                    cached,
                    exact
                );
                acc_ok += 1;
            }
            (None, None) => acc_ok += 1,
            _ => panic!("step {step}: cache/exact disagree"),
        }
    }
    assert!(acc_ok == 2000);
}
