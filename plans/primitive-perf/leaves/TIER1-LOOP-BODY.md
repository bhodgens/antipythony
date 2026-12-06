# Leaf: tier-1 loop-body coverage for dict/str 48KiB shapes (P09/P06/P10 dispatch-floor extension)

The standing goal is ALL primitive rows > 1.0x vs same-hardware CPython.
The remaining FAILs at 48KiB (dict 0.07-0.23x, join 0.83x, split 0.76x,
loads 48KiB 0.47-0.59x) are all bounded by the tier-0 interpreter dispatch
floor: ~7.4-8ns/instruction vs CPython's ~1.7ns, measured independently by
three leaves (NEXT-P09-DICT.md, NEXT-P09-TIER1C.md, the p06-split leaf).
This leaf extends the EXISTING tier-1 machinery (all landed 02.05a-h,
2.07-2.20x geomean gate) to cover the loop bodies that dominate these rows.

## Current state (do NOT re-scope)

- Typed regions exist (region.rs), typed fast path exists
  (clif.rs emit_fastpath_body), deopt cold-twin exists (runtime.rs:787-803),
  thrash backoff exists (deopt.rs:211-268), tier-up driver exists
  (tierup.rs). Bench gate 2.07-2.20x geomean passed 2026-11-11.
- Stage B landed region-eligible guarded Subscript/StoreSubscript for
  MONO(Dict, IntI64|Str) sites (perf-p09-tier1b, merged).
- AugAssign Name lowering landed (Inst::AugOp in cfg.rs).
- The 48KiB dict rows are STILL tree-walk: `cfg::lower_fn` rejects the
  bench bodies (`compiles=0 fallbacks=7` per NEXT-P09-TIER1A.md) - the
  specific reject reason must be found and fixed.

## Scope

1. **Find and fix the lower_fn rejection** for the bench loop shapes
   (dict.get/getitem rows: `for k in keys: hit += d[k]` / `hit += d.get(k)`
   shapes). The Stage A leaf proved compiles=0 - identify which construct
   trips the reject (AugAssign? the For shape? the d.get() call?) and
   extend lower_fn/region admission accordingly.
2. **Loop-body region coverage for the bench shapes**: while-loops form
   one typed region today (Stage B); extend to For-loops with dict
   subscript in the body (the cfg.rs:655-697 IterNew/IterNext shape
   already lowers - confirm the dict-loop For body forms a region with
   Stage B's Subscript admission).
3. **str.join/split 48KiB**: the P06 fused arms live in interp.rs
   (tree-walk); the tier-1 path needs equivalent handling for the
   str-method-call shapes inside JIT'd bodies - OR measure whether the
   JIT'd loop body around the calls closes the row gap without lowering
   the join/split themselves.
4. **P10 loads 48KiB**: the loads call is one C-level parse - the floor
   is inside parse_object, not the interpreter loop. If tier-1 cannot
   move this row (likely - the work is inside one host call), report
   NO-WIN for this row and keep the scanner/dict-core work as the path.

## Quantitative targets (from the feasibility study + Stage A/B data)

- JIT per-instruction floor ~7.4-8ns vs tree-walk ~135ns/elem (dict.iter
  without touching a dict): closing the loop-body dispatch for dict rows
  is worth 2-4x on getitem/get/iter before dict-core costs.
- Stage A measured: JIT-reachable getitem shape 12.07 -> 6.65ms (1.82x).
  Target: bench rows to >=0.5x CPython at minimum; 1.0x requires the
  dict-core parity work in gh #196 Stage C (landed for the mono-key cache
  - extend to the multi-key loop shapes if feasible).

## Gates

- ic_invalidation 17/0, tier_seam 12/0, tierup_race_stress 10/0,
  risk4_ic_version 11/0, issue172_dict 13/0, issue179 serial,
  ap-codegen-native 118/0, ap-run full battery serial.
- The P09 bench rows (12) + P06 join/split 48KiB (2) + P10 loads 48KiB (1)
  measured with 3-run medians, load <10, NO-WIN honest if unchanged.
- Commit pathspec-explicit.

## File ownership

- crates/ap-codegen-native/src/{region.rs, cfg.rs, clif.rs, infer.rs}
- crates/ap-run/src/bytecode_interp.rs (only if the floor work needs it)
- tests: extend tier1_stageb_region.rs + tier1_tests.rs
- EXCLUDE: crates/ap-obj/src/dict.rs (Stage C owns the read paths),
  crates/ap-run/src/simd_encode.rs (base64 leaf owns).
