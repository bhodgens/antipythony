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
1. P07 hex(big_int) — **CLOSED 2026-12-02 (audit verdict)**: one-pass hex
   kernel landed as a701849e (issue #68, on main); row re-measured 1.85-1.95x
   PASS, whole P07 family 8/8. No further work.
2. Quiet-window re-measure: json.dumps@48KiB + zlib.decompress@48KiB-l6
   (noise band; reconcile 38-vs-40 FAIL count). IN FLIGHT: bench-hygiene leaf
   runs the fresh full pass + committed gen_report.py (scorecard/table now
   generated from bench_report.json, so the report's FAIL count can no
   longer self-inconsist).
3. P07 int.to_bytes bulk BE — **CLOSED 2026-12-02 (audit verdict)**: the BE
   single-pass emit exists as 9955a5d4 on tier1-fp-micro2 (UNMERGED — a
   hygiene merge, not perf work; do not re-implement).
   P07 int(decimal_str) @1MiB chunked subquadratic parse — **CLOSED**:
   landed in the 97d2e45e merge (D&C parse 3.3-6x, on main).
4. P08 sort family — **item 4 MISATTRIBUTED (audit verdict 2026-12-02)**:
   the sort is native Rust (the homogeneous int-list fast path already
   carries it), and the comparator is hoisted ONCE PER SORT, not per
   comparison — there is no per-step dispatch for an inline cache to
   remove. The residual ~6-14% is compare/mint cost inside the native
   loop; lever = tier-1 JIT routing only, if anyone picks it up at all.
5. P06 str.join bulk list-of-str (2 rows / ~4h); then split profiler pass
   before any lever (2 rows / ~5h).
6. ~~P07 int(decimal_str) @1MiB~~ — see item 3: CLOSED by 97d2e45e.
7. memchr half **DONE** (user-approved 2026-11-30 on issue #67; `memchr = "2"`
   is in crates/ap-run/Cargo.toml and the loads scanner is span-scanned).
   Remaining half of the item: **PyDict-shaped nursery** for json.loads
   (per-container mint + gc_register ladder is the measured floor, ~74% of
   loads wall).
8. P09 dict rows x12: inline-caches then tier-1 dispatch (multi-session).
   Floor DECOMPOSITION STALE per audit: the "~120ns/getitem dict-core gap"
   is wrong — real residual is **66-73ns/getitem of interpreter overhead**,
   and the rows are NOT collect-ladder-bound (issue #88 ablation). Size the
   tier-1 payoff from the 66-73ns figure, not 120ns.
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
