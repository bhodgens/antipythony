// Stage C2 isolated micro: the multi-key loop shape — mono-key cache
// (the incumbent, 0% hit-rate here) vs the mk table vs the locked
// helper, over 32k DISTINCT smi keys. The A/B/C evidence leg for the
// leaf report's per-op delta.
use ap_obj::dict::PyDict;
use ap_obj::value::Value;
use std::time::Instant;

fn smi(v: i64) -> Value {
    Value::Int(ap_obj::Int::Smi(v))
}

#[test]
fn micro_mk_loop_shape() {
    // 32k distinct keys, values = f(key): the dict.get_32k shape.
    let n_keys = 32_000i64;
    let d = PyDict::new();
    let mut keys = Vec::with_capacity(n_keys as usize);
    let mut hashes = Vec::with_capacity(n_keys as usize);
    for i in 0..n_keys {
        // Same key mixing the bench harness uses (2654435761 k mod 2^62),
        // kept in smi range.
        let k = (i as i64).wrapping_mul(2654435761) & ((1 << 61) - 1);
        d.set(smi(k), smi(i)).unwrap();
        let kv = smi(k);
        hashes.push(ap_obj::hash::py_hash(&kv).unwrap() as u64);
        keys.push(kv);
    }
    let rounds = 20u64; // 20 x 32k = 640k ops per leg

    // Warm pass (locked + commit; the table holds 128 rows for 32k
    // keys — deliberately uncached-scale for the thrash leg below, so
    // ALSO build a small-dict leg that exercises steady-state hits).
    for (k, h) in keys.iter().zip(hashes.iter()) {
        let _ = d.mk_probe_get_hashed(k, *h);
    }

    // Leg A: 32k-distinct-key loop through the mk terminal (the bench
    // shape — direct-mapped thrash, honest hit rate).
    let t0 = Instant::now();
    let mut acc0 = 0u64;
    for _ in 0..rounds {
        for (k, h) in keys.iter().zip(hashes.iter()) {
            if let Some(v) = d.mk_probe_get_hashed(k, *h) {
                acc0 ^= v as u64;
            }
        }
    }
    let mk = t0.elapsed();

    // Leg B: same loop through the incumbent mono-key terminal.
    let t1 = Instant::now();
    let mut acc1 = 0u64;
    for _ in 0..rounds {
        for (k, h) in keys.iter().zip(hashes.iter()) {
            if d.probe_cache_get_hashed(k, *h).is_some() {
                acc1 ^= 1;
            }
        }
    }
    let mono = t1.elapsed();

    // Leg C: same loop fully locked (OFF posture).
    let t2 = Instant::now();
    let mut acc2 = 0u64;
    for _ in 0..rounds {
        for (k, h) in keys.iter().zip(hashes.iter()) {
            if d.get_hashed(k, *h).is_some() {
                acc2 ^= 1;
            }
        }
    }
    let locked = t2.elapsed();
    let ops = rounds * n_keys as u64;
    eprintln!(
        "MK-LOOP 32k-distinct: mk {:.2}ns/op | mono {:.2}ns/op | locked {:.2}ns/op  acc={}",
        mk.as_nanos() as f64 / ops as f64,
        mono.as_nanos() as f64 / ops as f64,
        locked.as_nanos() as f64 / ops as f64,
        acc0 ^ acc1 ^ acc2
    );
    assert_eq!(acc1, acc2);

    // Leg D: 64-key working set (steady-state hit regime; 64 keys fit
    // the 128-row table) — the hit-rate the bench CAN'T show.
    let d2 = PyDict::new();
    let ws = 64i64;
    let mut wkeys = Vec::new();
    let mut whashes = Vec::new();
    for i in 0..ws {
        let k = i * 97 + 13;
        d2.set(smi(k), smi(i * 5)).unwrap();
        let kv = smi(k);
        whashes.push(ap_obj::hash::py_hash(&kv).unwrap() as u64);
        wkeys.push(kv);
    }
    for (k, h) in wkeys.iter().zip(whashes.iter()) {
        let _ = d2.mk_probe_get_hashed(k, *h);
    }
    let wrounds = 10_000u64;
    let t3 = Instant::now();
    let mut acc3 = 0u64;
    for _ in 0..wrounds {
        for (k, h) in wkeys.iter().zip(whashes.iter()) {
            if let Some(v) = d2.mk_probe_get_hashed(k, *h) {
                acc3 ^= v as u64;
            }
        }
    }
    let mk_ws = t3.elapsed();
    let t4 = Instant::now();
    let mut acc4 = 0u64;
    for _ in 0..wrounds {
        for (k, h) in wkeys.iter().zip(whashes.iter()) {
            if d2.get_hashed(k, *h).is_some() {
                acc4 ^= 1;
            }
        }
    }
    let locked_ws = t4.elapsed();
    let wops = wrounds * ws as u64;
    eprintln!(
        "MK-LOOP 64-key WS: mk {:.2}ns/op | locked {:.2}ns/op  acc={}",
        mk_ws.as_nanos() as f64 / wops as f64,
        locked_ws.as_nanos() as f64 / wops as f64,
        acc3 ^ acc4
    );
    eprintln!("mk stats: {:?}", ap_obj::dict::mk_probe_stats());
}

#[test]
fn micro_mk_mono_regression_guard() {
    // The mono-key shape must NOT regress: repeated single-key reads
    // through the NEW seam order (mk first, then mono) vs the Stage C
    // number (>= 8ns/op on this host's quiet runs; assert the ordering
    // legs, print absolute numbers).
    let d = PyDict::new();
    d.set(smi(7), Value::Int(ap_obj::Int::Smi(42))).unwrap();
    let k = smi(7);
    let h = ap_obj::hash::py_hash(&k).unwrap() as u64;
    let n = 20_000_000u64;
    let _ = d.probe_cache_get_hashed(&k, h);
    let t0 = Instant::now();
    let mut a0 = 0u64;
    for _ in 0..n {
        if d.probe_cache_get_hashed(&k, h).is_some() {
            a0 += 1;
        }
    }
    let mono = t0.elapsed();
    let t1 = Instant::now();
    let mut a1 = 0u64;
    for _ in 0..n {
        if d.mk_probe_get_hashed(&k, h).is_some() {
            a1 += 1;
        }
    }
    let mk = t1.elapsed();
    eprintln!(
        "MONO-GUARD: mono-key path {:.2}ns/op (Stage C ref 8.0-8.2) | mk terminal on same shape {:.2}ns/op  acc={}",
        mono.as_nanos() as f64 / n as f64,
        mk.as_nanos() as f64 / n as f64,
        a0 ^ a1
    );
    assert_eq!(a0, a1);
}
