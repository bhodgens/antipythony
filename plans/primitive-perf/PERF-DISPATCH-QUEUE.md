# PERF DISPATCH QUEUE — triaged 2026-12-02 (from the perf-sweep audit)

Source: perf-sweep audit deleg_388052c6 over docs/primitive-perf-report.md
(64 rows = 26 PASS / 38 FAIL) + NEXT-WAVE-P-GATE-TABLE.md (0/18) +
NEXT-NURSERY-DESIGN.md (nursery 0/8 measured MISS) + gh #81/#87/#100.

## Key dead levers (measured, do NOT re-try blind)
- Registry-insert nursery: premise dead (~3ns/mint actual, not 985ns).
- Proxy mint + lazy BoundMethod: 0/8 rows (gh #81) — getitem/build never mint.
- fp-split-fuse: merged, no row gain — split is dispatch-bound not alloc-bound.
- Fused d.get: killed the BoundMethod mint on the bench shape (already merged).

## Priority queue
0. gh #87/#100 corruption hunt prerequisite (MallocGuardEdges/SCRIBBLE on
   the ce-block fixed-offset writers; #100 gave deterministic repro) — gates
   every perf leaf's fresh-dir credibility.
1. P07 hex(big_int) re-bench + result-lifecycle fix — 2 rows / ~2h. TOP.
2. Quiet-window re-measure: json.dumps@48KiB + zlib.decompress@48KiB-l6
   (noise band; reconcile 38-vs-40 FAIL count).
3. P07 int.to_bytes bulk BE — 2 rows / ~3h (04-micro/01-to-bytes-be.md ready).
4. P08 sort family: tier-1 JIT routing of sort loop + inline-cached compare —
   6 rows / ~6h (file-disjoint with nursery; can parallelize with 5).
5. P06 str.join bulk list-of-str (2 rows / ~4h); then split profiler pass
   before any lever (2 rows / ~5h).
6. P07 int(decimal_str) @1MiB chunked subquadratic parse — 1 row / ~6h
   (@48KiB already PASSES 2.29x).
7. DECISION GATE: memchr new-dep ruling -> P10 json.loads native kernel +
   PyDict-shaped nursery — 2 rows / ~8h (only family with mint on-path, ~10%).
8. P09 dict rows x12: inline-caches then tier-1 dispatch (multi-session;
   every cheaper lever measured dead; ~90-135ns/step dispatch floor +
   ~120ns/getitem dict-core gap).
9. P01 base64 dispatch share (8 rows; recovers ~0.5µs/call only).
10. P05 sha256 OpenSSL-class backend (new-dep decision); md5 = software
    ceiling (0.86-0.96x), lowest priority.

## Unfixable on this host (documented)
- P01 base64/binascii final ~20-40%: target bars are M5-Max hardware
  numbers (PR #162443); this host is M2 Ultra. Rows already 9.6-24x CPython.
- P05 md5: no aarch64 asm exists in any Rust crate; CPython is software too.

## Related new deps needing user decision
- memchr (json.loads kernel) — serde_json rejected (error-text byte parity).
- OpenSSL-class crypto backend (sha256).
