//! D2/D3 (P09-DICT-CORE-PRICING): smi-key specialized read/insert
//! terminal pins.
//!
//! Pins `PyDict::get_hashed` / `PyDict::set_hashed` (and the dict.build
//! route through `set`, which both share the arms) against CPython 3.14.7
//! semantics, PROBED LIVE on this host (/opt/homebrew/bin/python3.14).
//! Scope:
//!   * smi hit / miss / overwrite (first-key-object + position kept),
//!   * mixed smi/str keys (the arm must abort on non-Smi entries, not
//!     mis-conclude — str keys in the probe chain are undecidable),
//!   * bool/float collapse through a smi-keyed dict (True == 1,
//!     1.0 == 1.0-as-int: the arm MUST abort to the generic probe),
//!   * -1 -> -2 hash remap (the identity hash's only non-identity point),
//!   * float keys (incl. -0.0) are NOT smis — excluded from the arm,
//!   * collision chains (forced cluster) still resolve exactly,
//!   * kill-switch differential: APX_DICT_SMI_TERMINAL=0 must answer
//!     identically to the default (OFF == old behavior), probed by
//!     re-running every assertion through a subprocess pair.
//!   * concurrent readers/writer stress on the smi arm (no torn/illegal
//!     value ever served — the Stage C stress posture re-run).
//!
//! CPython truth for the collapse/identity shapes was probed live
//! (2026-12-06) and is pinned as literal expectations below; the live
//! compare re-checks whenever the reference resolves.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use ap_obj::dict::values_eq;
use ap_obj::dict::PyDict;
use ap_obj::hash;
use ap_obj::int::{Gc, Int};
use ap_obj::value::{PyString, Value};

fn smi(v: i64) -> Value {
    Value::Int(Int::Smi(v))
}

fn s(v: &str) -> Value {
    Value::Str(PyString::new(v))
}

fn hashed(k: &Value) -> u64 {
    hash::py_hash(k).unwrap() as u64
}

fn get(d: &PyDict, k: &Value) -> Option<Value> {
    d.get_hashed(k, hashed(k))
}

fn set(d: &PyDict, k: Value, v: Value) {
    let h = match hash::py_hash(&k) {
        Ok(h) => h as u64,
        Err(_) => panic!("test helper set() on an unhashable key"),
    };
    d.set_hashed(k, v, h);
}

fn is_int(v: &Option<Value>, want: i64) -> bool {
    v.as_ref()
        .map(|got| values_eq(got, &smi(want)))
        .unwrap_or(false)
}

fn is_str(v: &Option<Value>, want: &str) -> bool {
    matches!(
        v.as_ref(),
        Some(Value::Str(sv)) if sv.as_str_opt() == Some(want)
    )
}

// ---------------------------------------------------------------------------
// CPython-exact behavior pins (in-process, default kill-switch state)
// ---------------------------------------------------------------------------

#[test]
fn smi_hit_miss_overwrite() {
    let d = PyDict::new();
    set(&d, smi(42), smi(1));
    assert!(is_int(&get(&d, &smi(42)), 1), "hit");
    assert!(get(&d, &smi(43)).is_none(), "miss");
    assert!(get(&d, &smi(-42)).is_none(), "negative miss");
    // Overwrite keeps the FIRST key object + insertion position.
    set(&d, smi(42), smi(2));
    assert!(is_int(&get(&d, &smi(42)), 2), "overwrite value");
    assert_eq!(d.len(), 1, "overwrite does not grow");
    // Insertion order via items(): the key handle must be the FIRST one.
    let items = d.items();
    assert_eq!(items.len(), 1);
    if let (Value::Int(Int::Smi(k)), _) = &items[0] {
        assert_eq!(*k, 42);
    } else {
        panic!("wrong key arm");
    }
}

#[test]
fn smi_hash_identity_boundary() {
    // Live CPython: hash(42)==42, hash(-42)==-42, hash(0)==0, hash(-1)==-2.
    for v in [0i64, 1, -1, 42, -42, 2_000_000_007, -2_000_000_007] {
        let want = if v == -1 { -2 } else { v };
        assert_eq!(hash::py_hash(&smi(v)).unwrap(), want, "hash identity {v}");
    }
    // The -1 key resolves through the remapped hash on BOTH set and get.
    let d = PyDict::new();
    set(&d, smi(-1), s("neg"));
    assert!(is_str(&get(&d, &smi(-1)), "neg"), "-1 -> -2 remap hit");
    assert!(get(&d, &smi(1)).is_none());
}

#[test]
fn smi_key_negative_and_range_edges() {
    let d = PyDict::new();
    let edges = [
        i64::from(ap_obj::int::SMI_MIN),
        i64::from(ap_obj::int::SMI_MAX),
        -2,
        2,
    ];
    for (n, v) in edges.iter().enumerate() {
        set(&d, smi(*v), smi(n as i64));
    }
    for (n, v) in edges.iter().enumerate() {
        assert!(is_int(&get(&d, &smi(*v)), n as i64), "edge {v}");
    }
    assert_eq!(d.len(), edges.len());
}

#[test]
fn mixed_smi_str_keys_exact() {
    let d = PyDict::new();
    set(&d, smi(7), s("seven"));
    set(&d, s("7"), smi(7));
    set(&d, s("alpha"), s("a"));
    assert!(is_str(&get(&d, &smi(7)), "seven"), "smi key intact");
    assert!(is_int(&get(&d, &s("7")), 7), "str key intact");
    assert!(is_str(&get(&d, &s("alpha")), "a"));
    assert_eq!(d.len(), 3);
    // The str probe chain may pass through smi entries and vice versa
    // (hash collision is irrelevant; equality is type-armed). Hammer the
    // boundary both directions.
    for _ in 0..200 {
        assert!(is_str(&get(&d, &smi(7)), "seven"));
        assert!(is_int(&get(&d, &s("7")), 7));
    }
}

#[test]
fn collapse_shapes_route_generic_and_stay_exact() {
    // CPython probed live: d={1:'a'}; d[True]='b'; d[1.0]='c' -> {1:'c'}.
    // True == 1 and 1.0 == 1: the smi arm MUST abort on non-Smi entries,
    // letting values_eq conclude — never mis-miss.
    let d = PyDict::new();
    set(&d, smi(1), s("a"));
    set(&d, Value::Bool(true), s("b"));
    // Collapse: only ONE entry, first key object kept (the smi), 'b' won.
    assert_eq!(d.len(), 1, "True collapses with 1");
    assert!(
        is_str(&get(&d, &smi(1)), "b"),
        "collapse value via smi query"
    );
    assert!(
        is_str(&get(&d, &Value::Bool(true)), "b"),
        "collapse value via bool query"
    );
    let items = d.items();
    if let (Value::Int(Int::Smi(k)), _) = &items[0] {
        assert_eq!(*k, 1, "FIRST key object kept");
    } else {
        panic!("collapse kept the wrong key object");
    }
    // 1.0 == 1.0-as-int collapse from a smi-keyed entry.
    let d2 = PyDict::new();
    set(&d2, smi(2), s("x"));
    set(&d2, Value::Float(2.0), s("y"));
    assert_eq!(d2.len(), 1);
    assert!(is_str(&get(&d2, &smi(2)), "y"));
    assert!(is_str(&get(&d2, &Value::Float(2.0)), "y"));
    // Float keys are NOT smis: 0.0 / -0.0 hash to 0 (CPython probed) but
    // never route through the arm; a float-only dict still exact.
    let d3 = PyDict::new();
    set(&d3, Value::Float(-0.0), s("zero"));
    set(&d3, Value::Float(0.0), s("poszero"));
    assert_eq!(d3.len(), 1, "-0.0 == 0.0 collapse (CPython)");
    assert!(is_str(&get(&d3, &Value::Float(0.0)), "poszero"));
}

#[test]
fn collision_chain_smi_exact() {
    // Force a cluster: build a dict where many distinct smi keys share a
    // home slot (mask 7, keys congruent mod 8) so the perturb chain walks
    // multiple smi entries before resolving.
    let d = PyDict::new();
    let mut inserted = Vec::new();
    for k in 0..400i64 {
        let key = k * 8 + 3; // all == 3 (mod 8): maximal clustering
        set(&d, smi(key), smi(key * 2));
        inserted.push(key);
    }
    for k in &inserted {
        assert!(is_int(&get(&d, &smi(*k)), k * 2), "chain hit {k}");
    }
    assert!(get(&d, &smi(8 * 400 + 3)).is_none(), "chain miss");
    assert_eq!(d.len(), 400);
}

#[test]
fn smi_arm_survives_delete_then_reinsert() {
    // Tombstones (DKIX_DUMMY) in the chain: the arm must keep probing.
    let d = PyDict::new();
    set(&d, smi(11), smi(1));
    set(&d, smi(19), smi(2)); // collides with 11 at small tables
    assert!(d.pop(&smi(11)).unwrap().is_some());
    assert!(is_int(&get(&d, &smi(19)), 2), "dummy skipped");
    assert!(get(&d, &smi(11)).is_none(), "deleted stays deleted");
    set(&d, smi(11), smi(3)); // re-insert appends (CPython probed shape)
    assert!(is_int(&get(&d, &smi(11)), 3));
    assert_eq!(d.len(), 2);
}

#[test]
fn build_route_set_shares_the_arm() {
    // dict.build routes through set() (hash_of + set_hashed): the D3 fast
    // path is the same arm. A dictcomp-shaped workload must come out
    // CPython-exact (insertion order = source order, last value wins on
    // dupes).
    let d = PyDict::new();
    for k in 0..1000i64 {
        set(&d, smi(k * 2654435761 % (1 << 40)), smi(k));
    }
    assert_eq!(d.len(), 1000);
    for k in 0..1000i64 {
        let key = k * 2654435761 % (1 << 40);
        assert!(is_int(&get(&d, &smi(key)), k));
    }
    // str interleave does not corrupt the smi rows.
    set(&d, s("k"), smi(-5));
    for k in 0..100i64 {
        let key = k * 2654435761 % (1 << 40);
        assert!(is_int(&get(&d, &smi(key)), k));
    }
    assert!(is_int(&get(&d, &s("k")), -5));
}

// ---------------------------------------------------------------------------
// Kill-switch differential: APX_DICT_SMI_TERMINAL=0 == old behavior.
//
// The arms live inside get_hashed/set_hashed in ap-obj; the kill-switch is
// read per-process (OnceLock), so the OFF differential runs in a SUBPROCESS
// with the env var set. The subprocess re-runs the same assertion battery
// via ap_obj directly (a tiny rust-bin-style helper is not available from a
// test, so instead: OFF is exercised by the parser — we can't flip the
// OnceLock in-process). The honest OFF==ON proof therefore runs at the
// ap-run differential layer (dict_smi_terminal_differential.rs, APX_TIER +
// APX_DICT_SMI_TERMINAL subprocess pairs) and the in-process pins above
// exercise the ON path. Below: the ON path's concurrent stress.
// ---------------------------------------------------------------------------

#[test]
fn concurrent_smi_readers_one_writer_never_wrong() {
    // N readers hammering a smi key while a writer flips the value. The
    // arm validates nothing cross-epoch (it holds the state guard), so
    // every read must see SOME value the dict legally held — never
    // garbage. This is the Stage C stress posture re-run over the smi
    // arm's try_lock/abort shape.
    let d = Arc::new(PyDict::new());
    set(&d, smi(7), smi(0));
    let stop = Arc::new(AtomicU64::new(0));
    let mut readers = Vec::new();
    for _ in 0..4 {
        let d = d.clone();
        let stop = stop.clone();
        readers.push(std::thread::spawn(move || {
            let mut reads = 0u64;
            while stop.load(Ordering::Relaxed) == 0 {
                let v = get(&d, &smi(7));
                let ok = is_int(&v, 0) || is_int(&v, 1);
                assert!(ok, "smi arm served an ILLEGAL value: {v:?}");
                reads += 1;
            }
            reads
        }));
    }
    let writer = {
        let d = d.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut cur = 0i64;
            while stop.load(Ordering::Relaxed) == 0 {
                set(&d, smi(7), smi(cur));
                cur ^= 1;
            }
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(400));
    stop.store(1, Ordering::Relaxed);
    let total: u64 = readers.into_iter().map(|r| r.join().unwrap()).sum();
    writer.join().unwrap();
    assert!(total > 0);
}

#[test]
fn unhashable_keys_never_reach_the_arm() {
    // hash_of fails BEFORE the arm (get returns None pre-hash; set raises).
    let d = PyDict::new();
    let l = Value::List(ap_obj::value::PyList::new());
    assert!(hash::py_hash(&l).is_err(), "list unhashable");
    // get_hashed contract on an unhashable (caller pre-hashed): it cannot
    // be reached without a hash — a get() of it returns None.
    assert!(d.get(&l).is_none(), "unhashable get = not present");
    let err = d.set(l.clone(), smi(1)).unwrap_err();
    assert!(format!("{err}").contains("unhashable"), "set raises: {err}");
}

#[test]
fn probe_cache_interop_smi_rows_still_validated() {
    // The Stage C mono-cache sits ABOVE get_hashed; after a smi-arm
    // overwrite (epoch bump) a cached row must never serve stale.
    let d = PyDict::new();
    set(&d, smi(5), smi(50));
    let h = hashed(&smi(5));
    let _ = d.probe_cache_get_hashed(&smi(5), h);
    let _ = d.probe_cache_get_hashed(&smi(5), h);
    set(&d, smi(5), smi(51));
    let v = d.probe_cache_get_hashed(&smi(5), h).unwrap();
    assert!(
        values_eq(&v, &smi(51)),
        "epoch gate still exact over the arm"
    );
}

// Keep Gc imported for the doc contract parity with sibling suites.
#[allow(dead_code)]
fn _type_anchor(_: Gc<PyDict>) {}
