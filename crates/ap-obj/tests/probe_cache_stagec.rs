use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use ap_obj::dict::values_eq;
use ap_obj::dict::PyDict;
use ap_obj::value::Value;

fn smi(v: i64) -> Value {
    Value::Int(ap_obj::Int::Smi(v))
}

fn get(d: &PyDict, k: &Value) -> Option<Value> {
    let h = ap_obj::hash::py_hash(k).unwrap() as u64;
    d.probe_cache_get_hashed(k, h)
}

fn is(v: &Option<Value>, want: i64) -> bool {
    v.as_ref()
        .map(|got| values_eq(got, &smi(want)))
        .unwrap_or(false)
}

#[test]
fn hit_after_warmup_matches_get_hashed() {
    let d = PyDict::new();
    for i in 0..100 {
        d.set(smi(i * 7), smi(i * 3)).unwrap();
    }
    // Warm the cache row (first call goes locked + commits).
    let v1 = get(&d, &smi(35));
    let v2 = {
        let h = ap_obj::hash::py_hash(&smi(35)).unwrap() as u64;
        d.get_hashed(&smi(35), h)
    };
    assert!(values_eq(v1.as_ref().unwrap(), v2.as_ref().unwrap()));
    assert!(is(&v1, 15));
    // Second call: must serve from the committed row (same answer).
    assert!(is(&get(&d, &smi(35)), 15));
}

#[test]
fn str_key_repeated_handle_serves_from_row() {
    let d = PyDict::new();
    d.set(Value::Str(ap_obj::value::PyString::new("alpha")), smi(1))
        .unwrap();
    let k = Value::Str(ap_obj::value::PyString::new("alpha"));
    assert!(is(&get(&d, &k), 1));
    assert!(is(&get(&d, &k), 1));
}

#[test]
fn mutation_invalidates_row_epoch_gate() {
    let d = PyDict::new();
    d.set(smi(5), smi(50)).unwrap();
    assert!(is(&get(&d, &smi(5)), 50));
    assert!(is(&get(&d, &smi(5)), 50));
    // Overwrite: epoch bumps; the next read MUST see 51, never 50.
    d.set(smi(5), smi(51)).unwrap();
    assert!(is(&get(&d, &smi(5)), 51));
    assert!(is(&get(&d, &smi(5)), 51));
    // Delete: epoch bumps again; miss now.
    d.pop(&smi(5));
    assert!(get(&d, &smi(5)).is_none());
}

#[test]
fn alternating_two_keys_never_serves_stale() {
    // Mono-key cache with two hot keys: thrash must stay exact.
    let d = PyDict::new();
    d.set(smi(1), smi(10)).unwrap();
    d.set(smi(2), smi(20)).unwrap();
    for _ in 0..1000 {
        assert!(is(&get(&d, &smi(1)), 10));
        assert!(is(&get(&d, &smi(2)), 20));
    }
    d.set(smi(2), smi(21)).unwrap();
    for _ in 0..1000 {
        assert!(is(&get(&d, &smi(1)), 10));
        assert!(is(&get(&d, &smi(2)), 21));
    }
}

#[test]
fn non_mono_keys_take_locked_path_only() {
    // Obj/tuple keys (#172): the cache must NEVER see them (they ride
    // get_hashed verbatim) — correctness identical, no row traffic.
    let d = PyDict::new();
    let tk = Value::Tuple(Arc::new(ap_obj::value::Tuple(vec![smi(1)])));
    d.set(tk.clone(), smi(9)).unwrap();
    for _ in 0..50 {
        assert!(is(&get(&d, &tk), 9));
    }
}

#[test]
fn big_values_clone_through_row() {
    // A dict/list VALUE handle served from the row is the same Python
    // object (aliasing preserved).
    let l = Value::List(ap_obj::value::PyList::new());
    let d = PyDict::new();
    d.set(smi(3), l.clone()).unwrap();
    let _ = get(&d, &smi(3));
    let v = get(&d, &smi(3)).unwrap();
    if let (Value::List(a), Value::List(b)) = (&v, &l) {
        assert!(Arc::ptr_eq(a, b), "row-served handle must alias");
    } else {
        panic!("wrong arms");
    }
}

#[test]
fn miss_repeatedly_stays_miss() {
    let d = PyDict::new();
    d.set(smi(1), smi(2)).unwrap();
    for _ in 0..100 {
        assert!(get(&d, &smi(99)).is_none());
    }
}

#[test]
fn concurrent_readers_one_writer_never_wrong() {
    // The no-GIL stress probe: N reader threads hammering the cache on a
    // dict one writer thread keeps overwriting. Readers validate (dict,
    // epoch, key) — every observed value must be SOME value the dict
    // legally held (0 or 1), never a mixed/garbage handle.
    let d = Arc::new(PyDict::new());
    d.set(smi(7), smi(0)).unwrap();
    let stop = Arc::new(AtomicU64::new(0));
    let mut readers = Vec::new();
    for _ in 0..4 {
        let d = d.clone();
        let stop = stop.clone();
        readers.push(std::thread::spawn(move || {
            let mut reads = 0u64;
            while stop.load(Ordering::Relaxed) == 0 {
                let v = get(&d, &smi(7));
                let ok = is(&v, 0) || is(&v, 1);
                assert!(ok, "cache served an ILLEGAL value: {v:?}");
                reads += 1;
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
                d.set(smi(7), smi(cur)).unwrap();
                cur ^= 1;
                flips += 1;
            }
            flips
        })
    };
    std::thread::sleep(std::time::Duration::from_millis(500));
    stop.store(1, Ordering::Relaxed);
    let total_reads: u64 = readers.into_iter().map(|r| r.join().unwrap()).sum();
    let flips = writer.join().unwrap();
    assert!(total_reads > 0 && flips > 0);
    // Verdict: no panic above = no wrong value ever served.
}
