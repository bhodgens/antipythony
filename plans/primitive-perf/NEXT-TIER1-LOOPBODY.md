# Tier-1 loop-body extension leaf (perf-t1loop): IsNone + For-body region
# admission + fused d.get-is-not-None superinstruction
(perf-t1loop, base origin/main 2db2fd4e; the TIER1-LOOP-BODY.md leaf)

## Verdict: LANDED byte-exact, all gates green. The lower_fn rejection root
cause is FIXED and the bench For-body shapes are now REGION-ELIGIBLE at the
finder level (structurally pinned by tier1_loopbody_region.rs). The rows
themselves are NO-WIN this leaf — measured honestly — because the runtime
fast-path entry discipline (`plan_function` retains only entry==0 regions)
still gates the bench shapes out of tier-1 EXECUTION; the wire-up is the
filed next lever with the design below.

## The lower_fn rejection root cause (leaf scope item 1 — FOUND, three layers)

The Stage-A framing ("AugAssign Unsupported, compiles=0") was already fixed
by Stage B/C. The REMAINING reason the bench dict get/getitem bodies never
formed a typed region (TIERUP-STATS tier1=0 on every bench shape, verified
on this tree):

1. **Const(None) region poison**: `if d[k] is not None` / `if d.get(k) is
   not None` lowered as Compare → `Const(None)` minted INTO the loop-body
   block. A non-smi constant is region-poison (region.rs
   `Inst::Const(..) => return false`), so the body block could never be a
   member regardless of the Stage-B Subscript admission. Fix: `Inst::IsNone`
   (cfg.rs) carries the single-term `is [not] None` shape without boxing
   None into the body. The 1-arg `d.get(k)` ALSO minted `Const(None)` as
   the DictGet default temp — the fused arm's default is now an OPTION
   (`DictGet(o, k, Option<TempId>, dst)`); the boxed seam materializes the
   None via the new `has_dv` helper flag.
2. **Iterated value temp boxed**: the For-loop body's `StoreLocal(value)`
   failed temp_unboxable (IterNext's dst was Unknown). Fix: infer.rs types
   IterNext's dst SmiLocal — the SAME dynamically-checked LoadLocal
   admission (h_slot_smi_v guards per region load; non-smi values side-exit
   to the twin, so str-key loops stay boxed + byte-exact).
3. **The fused pair**: `d.get(k) is not None` needs DictGet IN the region.
   DictGet was fail-closed boxed (Stage B's choice). Now admitted ONLY in
   the exact fused shape — no default temp, feeding an IsNone(neg=true)
   whose bit IS the block terminator's Branch condition (temps are
   block-local, so the pairing is positional and static). The typed seam
   `h_dict_get_isnone_t` runs ONE probe: miss → 0, hit-with-None-singleton
   → 0 (`is not None` False — exact; a stored None IS the singleton), hit
   with any other value → 1; non-dict/unhashable/unwired → the twin.
   Write-through keeps the boxed get result in the dst slot (twin/GC floor).

## What landed (8 files + 1 test suite, pathspec-explicit)

- cfg.rs: `Inst::IsNone(TempId, TempId, bool)` (single-term `is [not] None`
  lower; the general Compare route is unchanged for every other shape);
  `DictGet` default → Option (1-arg shape carries no dv temp).
- infer.rs: IsNone over an unboxable operand types Bool (exactly Truthy);
  IterNext dst → SmiLocal; DictGet temps_of handles the Option.
- region.rs: IsNone admission (unboxable operand, OR covered by a fused
  pair); DictGet admission (exact fused shape, fail-closed); the For-loop
  HEAD-CHAIN admission — a stretch opening at a for-head block (OsrPoll +
  IterNext signature) tolerates the single outside pred == block 0 (the
  boxed prologue's entry Goto); latch back-edge still rides the existing
  loop tolerance.
- clif.rs: baseline emit arms (h_is_none a/dst/neg; DictGet 5-slot ABI);
  typed fast-path arms (IsNone → register compare `== 0` / `!= 0` — the
  boxed repr's None sentinel is 0 and every smi is Some, so the identity
  test IS the != 0 bit over a guarded smi register; fused DictGet →
  h_dict_get_isnone_t, consuming the boxed IsNone via the fused_consumed
  set); helper tables + i64-return registration.
- runtime.rs: h_is_none (boxed; the SAME a_ptr_eq surface h_compare's
  CMP_IS/CMP_ISNOT arm uses — byte-identical with the old Compare route);
  h_dict_get_isnone_t (the fused probe; exact per the shape proof);
  h_dict_get gained the has_dv flag (None materialized at the seam).
- osr.rs / optimizing.rs / aot.rs: temps_of / reads / writes coverage for
  IsNone + Option-dv DictGet.
- tests/tier1_loopbody_region.rs: 4 structural tests — the bench getitem
  body is region-eligible with NO Const(None) in the loop body; the bench
  get (fused) body likewise; a fused-pair-covered IsNone stays eligible
  while a plain boxed operand stays OUT (fail-closed); the head-chain gate
  rejects non-for-head shapes (plain while loop unaffected).

## Byte-exactness

- Differential probe (/tmp/t1_diff.py shape): dict.get / dict[] / d.get(k, dv)
  with None values stored, missing keys, str-key loops (guard side-exit
  path), subscript TypeError, KeyError repr — byte-identical across CPython
  3.14.7, APX_TIER=tree, APX_TIER=adaptive.
- One PRE-EXISTING divergence found and DOCUMENTED (not from this leaf; the
  tree tier shows it too, and this leaf does not touch interp.rs): the fused
  `d.get(<unhashable>)` returns the default instead of raising TypeError
  (issue #39 fused-arm territory). Filed for the fused-arm owner.

## Gates (release, this tree, absolute CARGO_TARGET_DIR — gh #71 bug 3)

- ic_invalidation 17/0, tier_seam 12/0, risk4_ic_version 11/0,
  issue172_dict 13/0 (all four green)
- tierup_race_stress 10/0 (serial, 79s)
- issue179 21/0 (serial; the parallel-mode flake reproduced in the battery,
  gh #192, clean-base documented)
- ap-run full battery --no-fail-fast: 673 passed / 2 failed — BOTH are the
  issue179 del tests flaking under parallel test execution (the same run's
  serial issue179 leg is 21/0; documented harness issue, not product)
- ap-codegen-native: 13 suites, ALL GREEN (incl. the 4 new structural tests;
  122+ tests, 0 failed)
- fmt clean on touched crates; byte-exact differentials above

## Bench rows (3-run medians; adaptive tier; load 6-13 documented — the
## quiet-window bar (<4) was NOT met this session: external Xcode/deadcode
## load, not our lanes; Stage C's own session ran at load 5.2-5.6)

- dict.build_32k 0.233x -> 0.209x, dict.get_32k 0.089x -> 0.111x,
  dict.getitem_32k 0.108x -> 0.101x, dict.iter_32k 0.098x -> 0.127x
  — ALL within the documented shared-host run-to-run noise band.
  **NO-WIN verdict for the P09 rows, honestly**: the finder-level admission
  landed, but `plan_function` retains ONLY regions rooted at block 0 (the
  FAST-ENTRY SOUNDNESS rule, 02.05c — a real corpus bug motivated it), and
  every bench body's block 0 carries LoadGlobal + IterNew (boxed), so the
  eligible For-body region is demoted to the twin at plan time. The rows
  still run the boxed baseline JIT exactly as Stage C left them.
- P06 str.join 0.71x / str.split 0.76x (recorded 0.69x / 0.75x — noise).
  **NO-WIN, structural**: the row cost is inside ONE C-level host call;
  a JIT'd body around it saves <1%.
- P10 json.loads 48KiB 0.61x (recorded 0.56x — noise). **NO-WIN, as the
  leaf predicted**: the floor is inside parse_object, not the interpreter
  loop; the scanner/mint levers (#67/#88) own this row.

## THE FILED NEXT LEVER (the design this leaf leaves ready)

**Boxed-prefix fast-path entry** (extends `emit_fastpath_body`): for a
region with entry E > 0, emit blocks [0, E) through the EXISTING boxed
helper-call arms inside the same fast-path CLIF function (raise edges park
+ return status 1; the region-entry edge from the prefix runs the guard
chain instead of jumping member[E]). Soundness: the prefix is boxed-EXACT
(the same helpers the twin runs), so no branch-condition speculation
crosses into the region — the entry==0 rule's concern (value guards cannot
establish branch conditions) does not apply: the prefix computes the real
conditions. The guard-failure tail must become a CONTINUATION tail
(park ctx.twin_start = the failing block, status 2) rather than
twin-from-top — mid-For-loop failures otherwise re-iterate a consumed
iterator. Temp block-locality (statement-tree lowering) makes twin
continuation at any block start sound: blocks read only ctx slots, which
the region keeps write-through fresh. Together with the typed
IterNext member (`h_iter_next_t`: raw smi value out, st bit, sentinel →
continuation) and the dict-aware entry guards (h_slot_dict_v for slots
that feed region Subscript obj operands), this completes the bench
For-loop coverage the leaf targeted. Estimated ~300 lines across
region.rs/clif.rs/runtime.rs + the full tier-1 gate set re-run.

## Honest gaps

1. P09 rows NO-WIN this leaf (above); the prefix emitter is the lever.
2. The fused `d.get(unhashable)` TypeError divergence: PRE-EXISTING (tree
   tier identical; issue #39 fused-arm owner).
3. Bench loads above the <4 quiet-window bar; documented per-run.
4. The dict-aware entry guard (h_slot_dict_v for dict-operand slots) is
   designed but NOT wired — guarded_slots still emits h_slot_smi_v for
   every LoadLocal slot; a dict-slot guard would immediately sentinel.
   Blocked behind the prefix emitter (no dict-bearing region executes).
