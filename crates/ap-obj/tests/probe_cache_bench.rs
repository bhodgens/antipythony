// Stage C isolated micro: locked vs cached read on the mono shape.
use ap_obj::dict::PyDict;
use ap_obj::value::Value;
use std::time::Instant;

#[test]
fn micro_locked_vs_cached() {
    let d = PyDict::new();
    d.set(
        Value::Int(ap_obj::Int::Smi(7)),
        Value::Int(ap_obj::Int::Smi(42)),
    )
    .unwrap();
    let k = Value::Int(ap_obj::Int::Smi(7));
    let h = ap_obj::hash::py_hash(&k).unwrap() as u64;
    let n = 20_000_000u64;
    // warm the row
    let _ = d.probe_cache_get_hashed(&k, h);
    let t0 = Instant::now();
    let mut acc = 0u64;
    for _ in 0..n {
        if d.probe_cache_get_hashed(&k, h).is_some() {
            acc += 1;
        }
    }
    let on = t0.elapsed();
    let t1 = Instant::now();
    let mut acc2 = 0u64;
    for _ in 0..n {
        if d.get_hashed(&k, h).is_some() {
            acc2 += 1;
        }
    }
    let off = t1.elapsed();
    eprintln!(
        "cached {:?} ({:.2}ns/op)  locked {:?} ({:.2}ns/op)  acc={}",
        on,
        on.as_nanos() as f64 / n as f64,
        off,
        off.as_nanos() as f64 / n as f64,
        acc ^ acc2
    );
    assert_eq!(acc, acc2);
}
