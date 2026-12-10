# P09 -> 1.0x pricing: post-execution-layer dict-core parity leaf list

Derived from origin/main @ 94bae9e5 (NEXT-P09-TIER1A/B/C, NEXT-TIER1-LOOPBODY,
dict.rs, tier1 seams, iter.rs, p09_dict.py probe, bench_report.json 2026-12-05).
Read-only pricing leaf; every end-state ratio is NEEDS-FRESH-BUILD.

## The attribution chain (why the rows sit where they sit)

Per-element math from the committed bench JSON (32k rows): CPython runs the
whole row at 15.5 ns/elem (iter), 17.7 (build), 29 (get), 35 (getitem); ours
at 144, 80, 348, 341 ns/elem. The record chain decomposes our side as:
boxed-ABI loop bookkeeping (~250-340 ns/elem: 2 Value clones/access + ctx-slot
stores + per-inst helper dispatch - Stage C "honest gap #2") + the dict-read
terminal itself (76 ns boxed / 14 ns locked / 8 ns mono-cached - Stage C
already meets the 8-12 ns study band on the terminal). Consequence: the dict
read terminal is no longer the bottleneck; every remaining P09 ratio gap
attributes to the boxed loop floor plus per-access seam overhead. No P09 row
reaches 1.0x from dict.rs work alone.

## Leaves (cheapest-signal-first)

D1 - dict.iter lazy epoch-validated cursor (~12-16 h; no dependencies;
NEEDS-FRESH-BUILD)
- Files: crates/ap-run/src/iter.rs (new IterState::DictCursor; the Dict arm at
  iter.rs:184 currently calls d.keys() -> items() = full-Vec snapshot: one
  lock + 32k Value clones before pull 0), crates/ap-obj/src/dict.rs (pull API:
  next_key(&self, cursor) -> Result<Option<Value>, IterMutated> epoch-validated
  against mutation_epoch(), mirroring Stage C Release/Acquire discipline).
- Why: iter row's 144 ns/elem is dominated by the O(n) pre-clone amortized per
  pull + Vec indirection; CPython iterates entries in place.
- Pins: new crates/ap-obj/tests/dict_cursor_exact.rs + differential probes.
  (Collision-checked against existing tier1_*/probe_cache/issue17x pins - none.)
- Exactness risk: CPython raises RuntimeError: dictionary changed size during
  iteration on mutation; a live cursor must detect via epoch and raise the
  exact text at the same next() boundary. Pin: differential loop that
  set/del/popitem mid-iteration under tree + adaptive, byte-compare.

D2 - smi-key specialized read/store terminal in dict.rs (~6-10 h; no
dependencies; NEEDS-FRESH-BUILD)
- Files: crates/ap-obj/src/dict.rs only (get_hashed/set_hashed smi arm: inline
  identity hash, skip hash_of dispatch and the lockable-eq pre-checks - smi
  equality cannot block, #172-safe by construction). Optional +4 h: widen the
  TLS mono row to a 4-way table for repeat-key shapes (bench get/getitem hit
  the mono cache at 0% - distinct keys, first-touch - so strictly secondary).
- Why: boxed get/getitem still pay the generic terminal (~76 ns Stage A
  attribution) on every distinct-key access; a cache cannot help first-touch,
  so the win must come from a cheaper single-lock probe.
- Pin: extend probe_cache_stagec.rs contract tests (kill-switch OFF == old
  body verbatim) + concurrent readers/writer stress re-run.

D3 - dict.build smi-insert fast path + nursery sizing audit (~6-8 h; no
dependencies; NEEDS-FRESH-BUILD)
- Files: crates/ap-obj/src/dict.rs (smi set arm); audit only:
  crates/ap-run/src/interp.rs:12853 dictcomp merge - verify the 32k dictcomp
  uses new_nursery_sized/reserve so growth reallocs are not the cost.
- Why: build row 80 vs 17.7 ns/elem; per insert we pay hash dispatch + lock +
  probe + epoch bump. Modest alone (~0.22 -> ~0.28x est., NEEDS-FRESH-BUILD);
  real build relief is D4.

D4 - dict.build typed region (dictcomp For-body) (~10-14 h; HARD dependency:
the boxed-prefix leaf - plan_function still retains only entry==0 regions, so
the build body demotes to the twin today; also consumes the prefix leaf's
h_slot_dict_v guard, designed but unwired per TIER1-LOOPBODY honest gap #4)
- Files: crates/ap-codegen-native/src/{region,cfg,clif}.rs (admit
  StoreSubscript on a function-local dict slot through the prefix emitter),
  crates/ap-codegen-native/src/runtime.rs (wire h_slot_dict_v into
  guarded_slots; h_set_subscript_dict_t already exists).
- Pin: crates/ap-codegen-native/tests/tier1_dict_build_region.rs (structural)
  + dictcomp differential vs CPython (insertion order, duplicate keys, rehash
  at 2/3 load).
- Exactness risk: store semantics ride PyDict::set_hashed verbatim
  (bit-identical since Stage B); divergence risk is admission-side - a
  wrongly admitted shape. Fail-closed admission + structural pin catches it.

D5 - execution-layer loop floor: clone-free smi body / unboxed slots (the
1.0x gate for ALL rows) (~16-24 h; dependency: D2-D4 landed first - same files)
- STATUS CORRECTION (2026-12-06, post-t1loop-landing): h_iter_next_t IS
  implemented (runtime.rs:1903 on origin/main; raw smi out, ITER_EXH bit,
  GUARD_FAIL_SENTINEL for non-smi -> twin continuation) and h_slot_dict_v
  is wired (runtime.rs:1486). The D4 leaf wires guarded_slots. What REMAINS
  of D5 is the unboxed-slot body: keep smi locals register-resident across
  the region body (the 02.05c typed-region i64-smi repr pattern), killing
  the ~4 helper calls per element the t1loop report names as the residual
  floor (slot guard + dict probe + store + iter step).
- Files: crates/ap-codegen-native/src/{clif,region,runtime,infer}.rs.
- Why: this is the ~250-340 ns boxed bookkeeping. Honest ceiling: even fully
  typed, the measured JIT floor is ~50-90 ns/elem (Stage A: bare i+=1 JIT loop
  = 93 ns vs CPython 14; 02.05h int-sum 3.20x => ~50 ns) against row targets
  of 15-35 ns/elem. D5 must land AND the floor must reach <=20 ns/elem before
  any P09 row clears 1.0x. All end-state ratios: NEEDS-FRESH-BUILD.
- Exactness risk: smi speculation on iteration values - dynamically-checked
  per-load guards (existing h_slot_smi_v convention); str-key loops must
  side-exit. Pin: str-key loop differential under adaptive vs tree vs CPython;
  reuse the tier1_loopbody probe shapes.

D6 - integration gate: differential sweep + bench capture (~4-6 h; depends on
D1-D5; NEEDS-FRESH-BUILD)
- Files: no product files; run issue172_dict 13/0, probe_cache_stagec, tier1
  gate set, ap-run battery, fresh CARGO_TARGET_DIR (stale-fingerprint gotcha),
  quiet-window load <4, byte-compare getitem/get/build/iter probes with None
  values, missing keys, unhashable keys, mid-loop mutation, KeyError repr.

## Rows that CANNOT reach 1.0x inside dict.rs - all four families

- dict.get / dict.getitem: the read terminal already meets the study band; the
  residual is the boxed-ABI loop floor - execution layer (D5). The get row's
  is-not-None shape rides the fused h_dict_get_isnone_t seam, gated behind the
  prefix leaf.
- dict.iter: lives in crates/ap-run/src/iter.rs (PyIterator), not dict.rs -
  D1 is an ap-run file; final relief needs D5's typed IterNext.
- dict.build: region admission in cfg/region.rs (D4); dict.rs contributes only
  D3's marginal insert path.
- Structural caveat: with D1-D5 landed and the floor at today's ~50-90
  ns/elem, projected landing zone is ~0.3-0.7x per row (NEEDS-FRESH-BUILD).
  1.0x on iter (15.5 ns target) additionally requires the floor to undercut
  CPython's bare dispatch - flag to the campaign tracker that this row's 1.0x
  bar may need a sub-dispatch-floor lever beyond tier-1's current design
  (raw-entry IterNext with no per-element Value materialization at all).

No other rows touched; P06 join/split and P10 loads remain structural NO-WIN /
scanner-owned per NEXT-TIER1-LOOPBODY.md.
