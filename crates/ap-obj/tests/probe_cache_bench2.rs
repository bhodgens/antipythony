// Stage C isolated micro, ORDER-SWAPPED + a no-op loop baseline.
use ap_obj::dict::PyDict;
use ap_obj::value::Value;
use std::time::Instant;

#[test]
fn micro_order_swapped() {
    let d = PyDict::new();
    d.set(
        Value::Int(ap_obj::Int::Smi(7)),
        Value::Int(ap_obj::Int::Smi(42)),
    )
    .unwrap();
    let k = Value::Int(ap_obj::Int::Smi(7));
    let h = ap_obj::hash::py_hash(&k).unwrap() as u64;
    let n = 20_000_000u64;
    let _ = d.probe_cache_get_hashed(&k, h);
    let t1 = Instant::now();
    let mut a1 = 0u64;
    for _ in 0..n {
        if d.get_hashed(&k, h).is_some() {
            a1 += 1;
        }
    }
    let off = t1.elapsed();
    let t0 = Instant::now();
    let mut a0 = 0u64;
    for _ in 0..n {
        if d.probe_cache_get_hashed(&k, h).is_some() {
            a0 += 1;
        }
    }
    let on = t0.elapsed();
    eprintln!(
        "locked {:?} ({:.2}ns/op)  cached {:?} ({:.2}ns/op) acc={}",
        off,
        off.as_nanos() as f64 / n as f64,
        on,
        on.as_nanos() as f64 / n as f64,
        a0 ^ a1
    );
    assert_eq!(a0, a1);
}
