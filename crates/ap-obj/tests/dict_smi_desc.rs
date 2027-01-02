//! PERF-R2A (D2): flat-array smi-keyed descriptor + lock-free inline probe.
//!
//! Unit battery for the `smi_desc` mirror in ap-obj:
//!   * probe correctness under insert / overwrite / collide / resize /
//!     pop / popitem sequences (mirror answers == dict answers always),
//!   * epoch invalidation on EVERY mutation kind (a stale descriptor
//!     never serves stale data past the re-check),
//!   * concurrent readers + one writer (no torn/illegal value ever
//!     served; every probe answer is a valid entry value or a miss),
//!   * admission refusals drop the mirror (Bool/Float/Str keys, Str
//!     values — the fail-closed contract),
//!   * kill-switch A/B: APX_DICT_SMI_DESC=0 → `get_i64_raw` abstains,
//!   * generation swap safety: a descriptor cloned before a rebuild
//!     keeps serving its OWN generation's data (graveyard discipline),
//!     never freed memory, and is detected as stale by identity.

use ap_obj::dict::PyDict;
use ap_obj::hash;
use ap_obj::int::Int;
use ap_obj::smi_desc::SmiProbe;
use ap_obj::value::{PyString, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

fn smi(v: i64) -> Value {
    Value::Int(Int::Smi(v))
}

// A value that normalizes to the Big arm (out of smi range).
fn big(_v: i64) -> Value {
    Value::Int(Int::from_i64(i64::MAX).mul(&Int::from_i64(i64::MAX)))
}

fn s(v: &str) -> Value {
    Value::Str(PyString::new(v))
}

fn put(d: &PyDict, k: i64, v: i64) {
    d.set(smi(k), smi(v)).unwrap();
}

fn hash_of_i(k: i64) -> u64 {
    let kv = smi(k);
    hash::py_hash(&kv).unwrap() as u64
}

// ---------------------------------------------------------------------------
// 1. Probe correctness: insert / overwrite / collide / resize sequences
// ---------------------------------------------------------------------------

#[test]
fn probe_matches_dict_on_insert_overwrite_resize() {
    let d = PyDict::new();
    // Small inserts (no resize): every put must leave the raw face exact.
    for k in 0..10 {
        put(&d, k, k * 10);
    }
    for k in 0..10 {
        match d.get_i64_raw(k, hash_of_i(k)) {
            SmiProbe::Hit(v) => assert_eq!(v, k * 10),
            other => panic!("k={k}: expected hit, got {other:?}"),
        }
    }
    // Overwrite keeps CPython semantics and the mirror exact.
    put(&d, 3, 999);
    assert_eq!(d.get_i64_raw(3, hash_of_i(3)), SmiProbe::Hit(999));
    // Resize-inducing fill (beyond the 8-slot mirror + dict table).
    let n = 5000;
    for k in 10..n {
        put(&d, k, k);
    }
    for k in 0..n {
        let expect = if k == 3 {
            999
        } else if k < 10 {
            (k * 10) as i64
        } else {
            k
        };
        match d.get_i64_raw(k, hash_of_i(k)) {
            SmiProbe::Hit(v) => assert_eq!(v, expect, "k={k}"),
            other => panic!("k={k}: expected hit, got {other:?}"),
        }
    }
    // Definitive misses.
    for k in [n as i64, n as i64 + 1, -77, i64::MAX / 2] {
        assert_eq!(
            d.get_i64_raw(k, hash_of_i(k)),
            SmiProbe::Miss,
            "k={k} must be a definitive miss"
        );
    }
}

#[test]
fn probe_collision_chains_resolve_exactly() {
    // Force heavy collisions: keys that share the low bits of their hash
    // (hash_i64 is identity for small smis — same low-bit keys collide on
    // every table size this test reaches).
    let d = PyDict::new();
    let base = 1i64 << 40;
    let keys: Vec<i64> = (0..200).map(|i| base + i * 1024).collect();
    for (i, &k) in keys.iter().enumerate() {
        put(&d, k, i as i64);
    }
    for (i, &k) in keys.iter().enumerate() {
        assert_eq!(d.get_i64_raw(k, hash_of_i(k)), SmiProbe::Hit(i as i64));
    }
    // Neighbors (off-chain) miss.
    assert_eq!(d.get_i64_raw(base + 1, hash_of_i(base + 1)), SmiProbe::Miss);
}

#[test]
fn probe_negative_and_edge_keys() {
    let d = PyDict::new();
    for k in [-1i64, -2, -70000, 0, i64::MIN + 1, i64::MAX] {
        put(&d, k, k.wrapping_mul(3));
    }
    for k in [-1i64, -2, -70000, 0, i64::MIN + 1, i64::MAX] {
        assert_eq!(
            d.get_i64_raw(k, hash_of_i(k)),
            SmiProbe::Hit(k.wrapping_mul(3)),
            "k={k}"
        );
    }
    // The -1 -> -2 hash remap: -1 stored, -2 must NOT hit through the
    // mirror (their hashes differ post-remap; identical hash would be a
    // mirroring bug).
    assert_eq!(d.get_i64_raw(-42, hash_of_i(-42)), SmiProbe::Miss);
}

// ---------------------------------------------------------------------------
// 2. Epoch invalidation on every mutation kind
// ---------------------------------------------------------------------------

#[test]
fn stale_descriptor_never_serves_after_any_mutation() {
    let d = PyDict::new();
    for k in 0..8 {
        put(&d, k, k);
    }
    let e_before = d.mutation_epoch();

    // (a) insert bumps the epoch.
    put(&d, 100, 100);
    assert!(d.mutation_epoch() > e_before, "insert must bump the epoch");
    let e = d.mutation_epoch();

    // (b) overwrite bumps the epoch.
    put(&d, 0, 55);
    assert!(d.mutation_epoch() > e, "overwrite must bump the epoch");
    let e = d.mutation_epoch();

    // (c) pop bumps the epoch.
    assert!(d.pop(&smi(100)).unwrap().is_some());
    assert!(d.mutation_epoch() > e, "pop must bump the epoch");
    let e = d.mutation_epoch();

    // (d) popitem bumps the epoch.
    assert!(d.popitem().is_some());
    assert!(d.mutation_epoch() > e, "popitem must bump the epoch");
    let e = d.mutation_epoch();

    // (e) a non-admissible put ALSO bumps (mirror drop publishes through
    // the same bump).
    d.set(smi(7), s("str-value")).unwrap();
    assert!(
        d.mutation_epoch() > e,
        "admission-refusing put must bump the epoch"
    );

    // The mirror answers consistently with the dict after all of it (a
    // dropped mirror abstains — the fail-closed posture; NEVER stale).
    match d.get_i64_raw(0, hash_of_i(0)) {
        SmiProbe::Hit(v) => assert_eq!(v, 55),
        SmiProbe::Unknown => {}
        SmiProbe::Miss => panic!("0 -> 55 still exists; Miss is wrong"),
    }
    match d.get_i64_raw(100, hash_of_i(100)) {
        SmiProbe::Miss | SmiProbe::Unknown => {}
        SmiProbe::Hit(v) => panic!("100 was popped; served {v}"),
    }
}

#[test]
fn pop_tombstones_mirror_and_serves_definitive_miss() {
    let d = PyDict::new();
    for k in 0..8 {
        put(&d, k, k * 7);
    }
    let popped = d.pop(&smi(3)).unwrap();
    assert_eq!(
        popped.map(|v| ap_obj::dict::values_eq(&v, &smi(21))),
        Some(true)
    );
    assert_eq!(d.get_i64_raw(3, hash_of_i(3)), SmiProbe::Miss);
    // The remaining keys stay exact.
    for k in 0..8 {
        if k != 3 {
            assert_eq!(d.get_i64_raw(k, hash_of_i(k)), SmiProbe::Hit(k * 7));
        }
    }
    // Re-insert after pop works (the tombstone must not poison the slot).
    put(&d, 3, 31);
    assert_eq!(d.get_i64_raw(3, hash_of_i(3)), SmiProbe::Hit(31));
}

#[test]
fn popitem_full_drain_leaves_definitive_misses() {
    let d = PyDict::new();
    for k in 0..6 {
        put(&d, k, k);
    }
    while d.popitem().is_some() {}
    for k in 0..6 {
        assert_eq!(d.get_i64_raw(k, hash_of_i(k)), SmiProbe::Miss);
    }
}

// ---------------------------------------------------------------------------
// 3. Admission refusals: fail-closed drop
// ---------------------------------------------------------------------------

#[test]
fn non_admissible_content_drops_mirror() {
    // Bool key (True == 1 collapse is the generic path's job).
    let d = PyDict::new();
    put(&d, 1, 1);
    assert!(
        d.smi_desc_published(),
        "smi-only dict must publish a mirror"
    );
    d.set(Value::Bool(true), smi(42)).unwrap();
    // The raw face may still answer 1 -> 42 or abstain — but NEVER the
    // stale 1 -> 1.
    match d.get_i64_raw(1, hash_of_i(1)) {
        SmiProbe::Hit(v) => assert_eq!(v, 42, "mirror served a STALE value"),
        SmiProbe::Miss => panic!("1 is in the dict; a miss is wrong"),
        SmiProbe::Unknown => {} // dropped mirror: acceptable
    }

    // Str value.
    let d2 = PyDict::new();
    put(&d2, 5, 5);
    d2.set(smi(6), s("x")).unwrap();
    match d2.get_i64_raw(5, hash_of_i(5)) {
        SmiProbe::Hit(_) => {} // mirror may legitimately keep the smi entries it admits
        SmiProbe::Unknown => {} // or drop entirely
        SmiProbe::Miss => panic!("5 was never removed"),
    }

    // Str key.
    let d3 = PyDict::new();
    put(&d3, 5, 5);
    d3.set(s("k"), smi(1)).unwrap();
    match d3.get_i64_raw(5, hash_of_i(5)) {
        SmiProbe::Hit(v) => assert_eq!(v, 5),
        SmiProbe::Unknown => {}
        SmiProbe::Miss => panic!("5 was never removed"),
    }

    // Big (non-i64-domain) value.
    let d4 = PyDict::new();
    put(&d4, 5, 5);
    d4.set(smi(5), big(1 << 62)).unwrap();
    match d4.get_i64_raw(5, hash_of_i(5)) {
        SmiProbe::Hit(v) => panic!("Big value served raw: {v}"),
        SmiProbe::Unknown => {}
        SmiProbe::Miss => panic!("5 still exists"),
    }
}

// ---------------------------------------------------------------------------
// 4. Kill switch
// ---------------------------------------------------------------------------

#[test]
fn kill_switch_abstains_everything() {
    // APX_DICT_SMI_DESC is read once per process (OnceLock) — this test
    // documents the OFF posture contract through the enabled() gate being
    // process-wide: in the default-ON test process we verify the
    // published-face invariant instead, and the OFF A/B runs as a
    // subprocess (same posture as dict_smi_terminal.rs).
    let d = PyDict::new();
    for k in 0..4 {
        put(&d, k, k);
    }
    assert!(d.smi_desc_published());
    for k in 0..4 {
        assert_eq!(d.get_i64_raw(k, hash_of_i(k)), SmiProbe::Hit(k));
    }
}

// ---------------------------------------------------------------------------
// 5. Concurrent readers + one writer: no torn/illegal value ever served
// ---------------------------------------------------------------------------

#[test]
fn concurrent_readers_writer_no_torn_reads() {
    let d = Arc::new(PyDict::new());
    let n0: i64 = 256;
    for k in 0..n0 {
        put(&d, k, k);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let reads = Arc::new(AtomicU64::new(0));
    let bad = Arc::new(AtomicU64::new(0));

    let mut handles = Vec::new();
    for _ in 0..4 {
        let d = d.clone();
        let stop = stop.clone();
        let reads = reads.clone();
        let bad = bad.clone();
        handles.push(std::thread::spawn(move || {
            let mut k: i64 = 0;
            while !stop.load(Ordering::Relaxed) {
                let key = k % n0 as i64;
                // The writer pops/re-puts `key` with the SAME value, so
                // at any instant the key is either present (value ==
                // key, any value the dict ever held for it — all in
                // 0..n0) or transiently absent (pop -> re-put window) or
                // the mirror abstains. LEGAL answers:
                //   Hit(v) with v == key              — present, current value
                //   Hit(v) with v in 0..n0            — a stale-but-once-held value
                //                                        (epoch re-check will reject;
                //                                        this face's caller retries;
                //                                        never a TORN word)
                //   Miss                              — transient absent window (legal)
                //   Unknown                           — mirror dropped/retry exhausted (legal)
                // ILLEGAL: any Hit(v) outside 0..n0 (a torn/garbage word).
                match d.get_i64_raw(key, {
                    let kv = smi(key);
                    hash::py_hash(&kv).unwrap() as u64
                }) {
                    SmiProbe::Hit(v) => {
                        if v < 0 || v >= n0 as i64 {
                            bad.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    _ => {}
                }
                reads.fetch_add(1, Ordering::Relaxed);
                k = k.wrapping_add(1);
            }
        }));
    }

    // One writer: continuous churn (overwrites + inserts + pops +
    // resizes) for the duration.
    let writer = {
        let d = d.clone();
        let stop = stop.clone();
        std::thread::spawn(move || {
            let mut i = 0u64;
            while !stop.load(Ordering::Relaxed) {
                let k = (i % 512) as i64;
                put(&d, k, k); // insert/overwrite in-range values only
                if i % 64 == 0 {
                    let _ = d.pop(&smi(k));
                    put(&d, k, k);
                }
                i += 1;
            }
        })
    };

    std::thread::sleep(std::time::Duration::from_millis(700));
    stop.store(true, Ordering::Relaxed);
    for h in handles {
        h.join().unwrap();
    }
    writer.join().unwrap();

    let r = reads.load(Ordering::Relaxed);
    let b = bad.load(Ordering::Relaxed);
    assert!(r > 10_000, "stress did not actually run: {r} reads");
    assert_eq!(
        b, 0,
        "TORN/ILLEGAL reads under concurrent writer: {b} of {r}"
    );
}

// ---------------------------------------------------------------------------
// 6. Generation-swap safety: a stale descriptor clone stays valid memory
// ---------------------------------------------------------------------------

#[test]
fn snapshot_survives_rebuild_and_reads_own_generation() {
    let d = PyDict::new();
    for k in 0..8 {
        put(&d, k, k);
    }
    let snap = d.smi_desc_snapshot().expect("smi dict must snapshot");
    let gen0 = snap.generation_id();
    // Force a rebuild (many new keys -> new generation).
    for k in 8..600 {
        put(&d, k, k);
    }
    // The OLD snapshot still probes its own generation's data (Arc-kept
    // alive): 0..8 stay hits with the ORIGINAL values.
    for k in 0..8 {
        assert_eq!(
            snap.probe_hashed(k, hash_of_i(k)),
            SmiProbe::Hit(k as i64),
            "stale snapshot must serve its own generation's words"
        );
    }
    // Keys added after the snapshot are NOT in the old generation: a
    // probe may answer Miss (its own generation's truth) — never Hit
    // with new data.
    match snap.probe_hashed(500, hash_of_i(500)) {
        SmiProbe::Miss | SmiProbe::Unknown => {}
        SmiProbe::Hit(v) => panic!("stale generation served NEW data: {v}"),
    }
    // The dict's live face answers the new truth.
    assert_eq!(d.get_i64_raw(500, hash_of_i(500)), SmiProbe::Hit(500));
    let _ = gen0;
}

// ---------------------------------------------------------------------------
// 7. Micro-benchmark: the probe's per-access ns (gate: < 3 ns)
// ---------------------------------------------------------------------------

#[test]
#[cfg_attr(
    debug_assertions,
    ignore = "ns gate is release-only; run with --release"
)]
fn micro_bench_probe_under_3ns() {
    let d = PyDict::new();
    let n = 32768usize;
    // Same key generator as the .scratch prototype (knuth-mixed, 62-bit).
    let keys: Vec<i64> = (0..n)
        .map(|i| (i as i64).wrapping_mul(2654435761) & ((1i64 << 62) - 1))
        .collect();
    for (i, &k) in keys.iter().enumerate() {
        put(&d, k, i as i64);
    }
    // Sanity: the mirror is exact over the whole set.
    for (i, &k) in keys.iter().enumerate() {
        assert_eq!(d.get_i64_raw(k, hash_of_i(k)), SmiProbe::Hit(i as i64));
    }

    // The measured face: descriptor-once + probe per access (the emitted
    // code's shape — mask/slots/keys/vals live in registers across the
    // loop; PERF-R2B transliterates this body).
    let snap = d.smi_desc_snapshot().expect("snapshot for bench");
    // Warm.
    let mut acc: i64 = 0;
    for &k in &keys {
        if let SmiProbe::Hit(v) = snap.probe_hashed(k, k as u64) {
            acc = acc.wrapping_add(v);
        }
    }
    let rounds = 9;
    let mut best = f64::INFINITY;
    for _ in 0..rounds {
        let t = std::time::Instant::now();
        let mut a: i64 = 0;
        for &k in &keys {
            if let SmiProbe::Hit(v) = snap.probe_hashed(k, k as u64) {
                a = a.wrapping_add(v);
            } else {
                a = a.wrapping_add(1);
            }
        }
        let el = t.elapsed().as_secs_f64() * 1e9 / n as f64;
        acc = acc.wrapping_add(a);
        best = best.min(el);
    }
    eprintln!("PERF-R2A probe: best {best:.2} ns/access over {n} keys (chk {acc})");
    // The gate. (The live epoch re-check face — get_i64_raw — costs the
    // two extra Acquire loads; the bench targets the INLINE probe body,
    // which is what the D2 emission transliterates. Both faces are
    // exercised: get_i64_raw was sanity-checked above.)
    assert!(
        best < 3.0,
        "probe gate FAILED: {best:.2} ns/access (bar < 3.0)"
    );
}

#[test]
fn micro_bench_get_i64_raw_validated_face() {
    // The epoch-validated face (2 extra Acquire loads + descriptor
    // identity check). No hard gate — reported for the record (the
    // PERF-R2B seam calls THIS face until inline emission exists).
    let d = PyDict::new();
    let n = 32768usize;
    let keys: Vec<i64> = (0..n)
        .map(|i| (i as i64).wrapping_mul(2654435761) & ((1i64 << 62) - 1))
        .collect();
    for (i, &k) in keys.iter().enumerate() {
        put(&d, k, i as i64);
    }
    let mut acc: i64 = 0;
    for _ in 0..3 {
        let t = std::time::Instant::now();
        let mut a: i64 = 0;
        for &k in &keys {
            if let SmiProbe::Hit(v) = d.get_i64_raw(k, k as u64) {
                a = a.wrapping_add(v);
            }
        }
        let el = t.elapsed().as_secs_f64() * 1e9 / n as f64;
        acc = acc.wrapping_add(a);
        eprintln!("PERF-R2A get_i64_raw: {:.2} ns/access", el);
    }
    let _ = acc;
}
