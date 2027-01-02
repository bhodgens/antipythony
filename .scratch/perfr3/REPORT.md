# PERF-R3 — the AOT list-loop dispatch floor: raw-list-cursor loop rewrite — REPORT

Branch: `fix/perf-r3-loop` @ 393a8b4b4 (worktree /Volumes/tmp/apwt/perfr3,
cut from origin/main d498e659e; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/perfr3;
fmt-clean; [unsafe-ok] tag on the commit; NOTHING pushed, NOTHING to main).
Oracle: /opt/homebrew/bin/python3.14 (3.14.7). All runs fenced + APX_CE_* scrubbed.

## What landed (Lane 1 — raw-list-cursor loop; Lane 2 folded in)

The AOT object emitter (`emit_cfg_into_object`) now admits a function's
SINGLE for-loop when its whole cycle closure through the head is
unboxable-traffic only (no calls, no list writers, no observable edges —
`find_rawiter_loop`, fail-closed) and lowers it as a REGISTER loop:

- ENTRY BRIDGE: loop-carried-local establishment (widened i64 guards,
  fail → face) + `apjit_h_list_cursor_open` (claims the SharedList arm
  via a host seam `set_list_cursor_claim_fn` installed by ap-run) — both
  BEFORE any pull, so a refusal leaves the boxed cursor at 0 and the
  face re-iterates the whole list exactly.
- REGISTER LOOP: `apjit_h_list_cursor_elem` pulls the raw i64 element
  (verdict: ELEM_EXHAUSTED / refusal); loop-carried locals (Lane 2's
  `hit += 1`) live in emitter-private homes riding raw sadd_overflow —
  NO Big mint per iteration; the latch advances the cursor home.
- The ONLY commit point is the exhaustion edge's write-through flush —
  any refusal mid-loop restarts in the FACE (a separately compiled
  fully-boxed function lowering the ORIGINAL head+members through the
  ordinary arms) with the pre-loop slot state: exact by restart
  (the body whitelist proves the body side-effect-free).
- Kill switch APX_NO_RAWITER=1 (OnceLock, read once) → the exact pre-R3
  artifact. CRT keep-table RAWITER_KEEP pins the helper symbols against
  staticlib section GC (the _KEEP_PANIC precedent).
- opt lever: cranelift `opt_level=speed` default-ON for the object lane
  (APX_AOT_OPT=0 restores "none"); A/B showed no delta (the floor is
  not backend mid-end).

## The A/B (empty-loop control + getitem band, AOT artifact, median-of-3)

| row | CPython | OFF (pre-R3 emit) | ON (rawiter) |
|---|---|---|---|
| loop.empty | 12.7 | 82.9 | 81.0 |
| dict.getitem | 37.2 | 103.4 | 103.7 |

## HONEST verdicts

1. **empty-loop <40 ns/iter: NOT MET.** ON 81.0 ≈ OFF 82.9 — parity,
   no regression, no win. The register loop RUNS (lldb-verified elem
   execution; correct results), but the per-iter cost is dominated by
   the ONE emitted pull call + the Mutex-guarded storage read and the
   artifact lane's per-helper-call floor: a while-loop control (6 helper
   calls/iter, no iteration protocol at all) measured **156 ns/iter**
   in the AOT artifact (CPython 22.5) → ~26 ns per emitted helper call.
   The raw loop's 1 call + ~10 emitted home ops lands at ~80. The next
   lane must attack the emitter's per-call floor (inline the pull /
   register-cache the element), not the loop dispatch.
2. **getitem <50 ns: NOT MET.** 103.7 (the Subscript body is not in the
   v0 whitelist — v0 slice is Goto-only members; the if-fan-out body
   stays boxed by design, fail-closed).
3. Correctness: byte-identical vs the CPython oracle on the 6-workload
   smoke battery (empty/getitem/sum/mixed/mutate/break — including the
   refused shapes: mixed-element lists, mutation-visible loops, break).
   ap-obj lib tests 62/62 green; fmt clean; zero signal exits.
4. Lane 2 (unboxed counters) LANDED structurally: admitted loops carry
   their counters in homes (no Big mint per iter) — but no isolated win
   is attributable while the loop floor dominates the band.
5. Debug levers left in: APX_RAWITER_DEBUG (admission refuse reasons +
   the face's define dump), APX_NO_RAWITER (build-time kill switch),
   APX_AOT_OPT (backend level, default speed, 0 = none).

## Landing state

- Branch fix/perf-r3-loop @ 393a8b4b4 (single commit, 9 files, +1669/-4).
- Touched: ap-codegen-native/{clif.rs (admission+emitter+face), runtime.rs
  (open/elem/store helpers + claim seam), region.rs (block_is_for_head/
  inst_def_dst pub), link.rs (opt lever), aot.rs (lowered-fn debug)},
  ap-obj/value.rs (get_i64_raw + snapshot_i64), ap-run/{jit_hook.rs
  (claim + RAWITER_KEEP), lib.rs (re-export)}, ap-aot-crt/lib.rs (use).
- Raw runs: /tmp/perfr3_*.py probes + /tmp/perfr3_err*.txt dumps (lane
  scratch; the worktree .scratch/perfr3/ holds the bench scripts).
