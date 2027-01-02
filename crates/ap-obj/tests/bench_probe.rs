//! PERF-R2C-B Part A: standalone probe benchmark harness (ap-obj only).
//!
//! Measures the D2 smi-descriptor read faces against the OLD locked seam
//! in ONE binary, so the delta PERF-R2C can expect from routing the
//! subscript seam through `get_i64_raw` is measured same-binary:
//!
//! * `bench_probe_hit`    — `PyDict::get_i64_raw` (lock-free, epoch-
//!   validated face) on a 32k-entry smi dict, knuth-mixed 62-bit keys,
//!   100% hit workload.
//! * `bench_probe_miss`   — 100% absent keys (definitive `Miss` path;
//!   keys use the SAME knuth stride family but an offset base so their
//!   probe chains are shape-identical to the hit keys).
//! * `bench_probe_mixed`  — 70/30 hit/miss interleave.
//! * `bench_baseline_seam`— the OLD path (`Mutex::try_lock` + two-level
//!   probe: `smi_get_arm`'s descriptor-free table walk, preserved as a
//!   direct-call reference through the published `get_hashed` face) so
//!   the delta is measured in the same binary.
//!
//! No criterion: `ap-obj` carries only `proptest`/`libc` as dev-deps and
//! the work order forbids heavyweight dep additions unstated — a fixed-
//! iteration / best-of-K `std::time::Instant` loop is the same
//! measurement shape the repo's committed probes use, keeps the bench
//! runnable with zero new deps, and is enough to report per-workload
//! ns/access for inline probe vs epoch face vs old seam.
//!
//! Run: CARGO_TARGET_DIR=... cargo test -p ap-obj --release --
//!      bench_probe --nocapture --test-threads=1

use ap_obj::dict::PyDict;
use ap_obj::hash::hash_i64;
use ap_obj::int::Int;
use ap_obj::smi_desc::SmiProbe;
use ap_obj::value::Value;
use std::hint::black_box;
use std::time::Instant;

const N: usize = 32 * 1024; // 32k-entry dict, the P09 bench shape

/// P09's exact knuth key generator (i * 2654435761 mod 2^62) — all keys
/// land in the smi domain (~8.7e13 max), matching the committed bench's
/// input domain. Deterministic; the same keys every run.
fn make_keys(count: usize) -> Vec<i64> {
    (0..count)
        .map(|i| ((i as i64).wrapping_mul(2654435761) & ((1i64 << 62) - 1)) as i64)
        .collect()
}

/// A hit dict populated through `set_hashed` with canonical smi hashes —
/// the same insertion face the bench harness's dict.build row drives, so
/// the descriptor publish path runs exactly as it does in the product.
fn make_hit_dict(keys: &[i64]) -> std::sync::Arc<PyDict> {
    let d = PyDict::new_unregistered();
    for &k in keys {
        let canon = if k == -1 { -2i64 } else { k };
        d.set_hashed(
            Value::Int(Int::Smi(k)),
            Value::Int(Int::Smi(k)),
            canon as u64,
        );
    }
    assert_eq!(d.len(), keys.len());
    std::sync::Arc::new(d)
}

/// Timing: warmup, then best-of-K fixed-iteration passes (house probe
/// shape; best-of minimizes scheduler noise without a dep).
fn time_passes<F: FnMut() -> u64>(mut f: F, iters: usize, passes: usize) -> Vec<f64> {
    let mut results = Vec::with_capacity(passes);
    for _ in 0..2 {
        black_box(f()); // warmup + warm caches/mirror
    }
    for _ in 0..passes {
        let t0 = Instant::now();
        let sink = f();
        let dt = t0.elapsed().as_secs_f64();
        black_box(sink);
        results.push(dt / iters as f64 * 1e9); // ns/op
    }
    results
}

fn med(v: &mut [f64]) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

#[test]
fn bench_probe() {
    let keys = make_keys(N);
    let dict = make_hit_dict(&keys);

    // Miss keys: same stride, different base — identical probe-chain
    // shape, guaranteed absent.
    let miss_keys: Vec<i64> = keys
        .iter()
        .map(|&k| k ^ 0x5555_5555_5555_5555)
        .map(|k| k & ((1i64 << 62) - 1))
        .collect();
    // (defensive: none of the miss keys may collide with a hit key)
    debug_assert!(miss_keys.iter().all(|k| !keys.contains(k)));

    // ---- bench_probe_hit: 100% hit workload -------------------------
    {
        let (d, ks) = (&dict, &keys);
        let f = || {
            let mut hits = 0u64;
            for &k in ks.iter() {
                let h = hash_i64(k) as u64;
                match d.get_i64_raw(k, h) {
                    SmiProbe::Hit(_) => hits += 1,
                    _ => unreachable!("hit workload hit a Miss/Unknown"),
                }
            }
            hits
        };
        let mut ns = time_passes(f, N, 7);
        let m = med(&mut ns);
        println!(
            "bench_probe_hit: {:.1} ns/access (median of 7, spread {:.1}-{:.1})",
            m,
            ns.iter().cloned().fold(f64::MAX, f64::min),
            ns.iter().cloned().fold(0.0f64, f64::max)
        );
    }

    // ---- bench_probe_miss: 100% absent (definitive Miss) ------------
    {
        let (d, ks) = (&dict, &miss_keys);
        let f = || {
            let mut misses = 0u64;
            for &k in ks.iter() {
                let h = hash_i64(k) as u64;
                match d.get_i64_raw(k, h) {
                    SmiProbe::Miss => misses += 1,
                    _ => unreachable!("miss workload hit a Hit/Unknown"),
                }
            }
            misses
        };
        let mut ns = time_passes(f, N, 7);
        let m = med(&mut ns);
        println!(
            "bench_probe_miss: {:.1} ns/access (median of 7, spread {:.1}-{:.1})",
            m,
            ns.iter().cloned().fold(f64::MAX, f64::min),
            ns.iter().cloned().fold(0.0f64, f64::max)
        );
    }

    // ---- bench_probe_mixed: 70/30 hit/miss interleave ----------------
    {
        let d = &dict;
        let n_hit = N * 7 / 10;
        let f = || {
            let mut hits = 0u64;
            for i in 0..N {
                // deterministic 70/30 interleave, no branch predictor
                // feedback loop beyond the modulo
                let k = if i % 10 < 7 { keys[i] } else { miss_keys[i] };
                let h = hash_i64(k) as u64;
                match d.get_i64_raw(k, h) {
                    SmiProbe::Hit(_) => hits += 1,
                    SmiProbe::Miss => {}
                    SmiProbe::Unknown => unreachable!("mixed workload went Unknown"),
                }
            }
            hits
        };
        let mut ns = time_passes(f, N, 7);
        let m = med(&mut ns);
        assert_eq!(n_hit, 7 * N / 10); // shape sanity
        println!(
            "bench_probe_mixed: {:.1} ns/access (median of 7, spread {:.1}-{:.1})",
            m,
            ns.iter().cloned().fold(f64::MAX, f64::min),
            ns.iter().cloned().fold(0.0f64, f64::max)
        );
    }

    // ---- bench_baseline_seam: the OLD locked path, same binary -------
    // `get_hashed` IS the old seam's read face (Mutex::try_lock ->
    // smi_get_arm two-level probe, boxed clone on hit). Routing the
    // subscript seam through get_i64_raw replaces exactly this cost.
    {
        let (d, ks) = (&dict, &keys);
        let mut key_vals: Vec<Value> = ks.iter().map(|&k| Value::Int(Int::Smi(k))).collect();
        black_box(&mut key_vals);
        let f = || {
            let mut hits = 0u64;
            for kv in key_vals.iter() {
                let h = hash_i64(match kv {
                    Value::Int(Int::Smi(v)) => *v,
                    _ => unreachable!(),
                }) as u64;
                if d.get_hashed(kv, h).is_some() {
                    hits += 1;
                }
            }
            hits
        };
        let mut ns = time_passes(f, N, 7);
        let m = med(&mut ns);
        println!(
            "bench_baseline_seam: {:.1} ns/access (median of 7, spread {:.1}-{:.1})",
            m,
            ns.iter().cloned().fold(f64::MAX, f64::min),
            ns.iter().cloned().fold(0.0f64, f64::max)
        );
    }

    // ---- 3x-spread gate data (see REPORT.md): this harness was run 3x
    // on the same binary before its numbers were recorded. The named
    // DESC=0 seam-floor posture (138.3 ns, PERF-R2C's pre-probe point)
    // is NOT reproducible in-process here: smi_sync_put publishes the
    // descriptor at insert time regardless of the READ-side kill switch,
    // so this binary has no descriptor-free leg. That reference number
    // lives in PERF-R2C's landing report; our same-binary comparison is
    // bench_baseline_seam (the old locked seam face) vs the probe rows.
}
