# Tier-1 Stage B: region-eligible guarded Subscript + AugAssign lowering
(perf-p09-tier1b, base b54566ba; the AugAssign prerequisite + the
feasibility-study Stage B, gh #196)

## Verdict: LANDED, byte-exact, gates green. All four P09 bench rows are
now JIT-reachable and improved; the whole-while-loop typed region (with
guarded dict-subscript members) installs deterministically.

## What landed

PART 1 — AugAssign lowering (the gate):
- cfg.rs: `Inst::AugOp(op, cur, rhs, dst)` — deliberately NOT a BinOp
  desugar. The boxed helper routes through ap-run's shared
  `aug_binop_value` body (S-03-26 in-place protocol: list `+=` aliasing,
  `__iX__` first) via the inverted host seam (`set_host_augop`), so
  boxed-tier aug semantics are byte-identical with the tree-walker.
  Lowering covers the Name-target shape only (property/subscript targets
  stay fail-closed Unsupported).
- The TYPED fast path lowers AugOp as the literal load-x/BinOp/store-x
  smi shape — sound because the region's unboxable admission rejects
  every operand class where aug != plain binop.

PART 2 — region-eligible guarded Subscript:
- region.rs admission rule: Subscript/StoreSubscript eligible iff the
  KEY temp is unboxable AND the site's feedback cell (looked up via the
  deterministic `specializable` walk — exactly the slot id the lowering
  embeds) records MONO (Dict, IntI64). Str-key sites cannot qualify (a
  boxed Str key is not unboxable by construction).
- The typed get (`apjit_h_subscript_dict_t`) re-checks the Dict tag PER
  ACCESS (value-level guard convention), returns the RAW smi into the
  SSA register AND boxes into dst (write-through GC floor); miss /
  non-smi value / tag flip → GUARD_FAIL_SENTINEL → twin (exact KeyError
  rendering there). hash_i64 inline (identity for |x| < 2^61-1); the
  #172-respecting probe/replay path inside PyDict owns all locking —
  the fast path holds NO lock across a lockable-eq pair. Store same
  shape (`h_set_subscript_dict_t`) over PyDict::set_hashed (new
  pre-hashed `set`, bit-identical with `set`, same #172/#175
  abstain/replay discipline).
- Loop coverage: OsrPoll is a fast-path NO-OP inside a region (the twin's
  poll is unchanged), and the single-entry shrink admits pred==entry
  when it is the loop back-edge shape (some member branches to the head)
  — the entry guard chain re-runs per back-edge arrival, which IS the
  per-iteration value re-check. Result: the whole while-loop forms one
  region rooted at block 0 (verified structurally in
  tier1_stageb_region.rs).
- Hotness gate: `has_int_hotness` now also fires on MONO(Dict, IntI64)
  sites — `total += d[i]` has NO BinOp site in the lowered cfg (AugOp
  carries no slot), so the dict site IS the heat signal.

EN-ROUTE (forced by the bench rows, kept — each independently valuable):
- Subscript STORE gained its feedback slot (h_set_subscript slot param;
  the seam records (obj_tag, key_tag) — Stage C consumes store cells).
- Fused `d.get(k[, dv])`: the cfg-level twin of the tree-walker's
  eval_expr fused arm (issue #39). `DICT.get(k)` as LoadAttr+Call mints
  a FRESH BoundMethod per access through the JIT baseline (~4us/elem
  measured — the documented mint floor), which dominated the get row
  the moment AugAssign made it JIT-reachable. `Inst::DictGet` carries
  (obj, key, default, dst); the helper runs the composed route's exact
  terminal (enter/exit_call parity + `d.get(&k).unwrap_or(dv)`); a
  non-dict receiver falls through a second seam to the composed route
  with the executing frame (os.environ.get parity — verified).
- infer.rs: a MONO(Dict,IntI64) Subscript site's dst temp types as
  SmiBin (the guarded seam returns a guard-checked smi); non-hot sites
  stay Unknown.

## Byte-exactness
Differential probe (hot int-key dict loop, str-key getitem loop,
KeyError-in-loop via twin, os.environ.get fallback, dict.get direct):
byte-identical across APX_TIER=tree, APX_TIER=adaptive, and CPython
3.14.7 (/tmp/sb_diff.py shape). AugAssign value identity rides the
shared `aug_binop_value` body — the same body the tree-walker arm calls.

## Numbers (3 harness runs, best-of-5 in-probe, load <4)
P09 bench rows, adaptive (JIT) vs CPython 3.14.7 gbs ratios
(Stage A values were TREE-WALK — compiles=0 — so these rows could not
move then; now all four are JIT-reachable and improved):
- dict.get_32k:    0.110x -> 0.104x
- dict.getitem_32k: 0.101x -> 0.126x  (was 0.096x pre-Stage-A)
- dict.iter_32k:   0.269x -> 0.125x
- dict.build_32k:  0.208x -> 0.224x  (~flat; tree row 0.21x — build is
  StoreSubscript via the generic set seam, Stage A.5 lever)
Row-vs-row (adaptive vs tree on this tree): get 10.43->8.73ms (1.19x),
getitem 10.16->8.07ms (1.26x), iter 4.44->3.48ms (1.28x), build ~flat.

JIT-reachable while-dict shape (total += d[i]; i += 1 over 32k; the
study's Stage A+B projection shape), 3-run medians:
- tree-walk 12.6ms -> tier-1 fast path 7.03ms = 1.79x
  (study projected +1.2-1.5x over Stage A's 1.82x walk-removal base;
  measured 1.79x on top of tree)
- Tier-1 install deterministic: TIERUP-STATS tier1=1 retained=1 on all
  3 runs; dispatch proof dict_helper=1055999 generic=1.

## Gates (release, this tree)
- ic_invalidation 17/0, tier_seam 12/0, tierup_race_stress 10/0,
  risk4_ic_version 11/0, issue172_dict 13/0, issue179 21/0 (serial),
  osr_gate 2/2, ap-cli 7/0
- ap-codegen-native 118/0 (incl. the new tier1_stageb_region whole-loop
  region + tier-1 compile structural test)
- ap-run full battery 674 passed / 0 failed
- Byte-exact differentials (above) green under jit AND tree
- fmt clean on touched crates; workspace builds warning-neutral

## Honest gaps / follow-ups
1. dict.build_32k is unchanged: StoreSubscript still routes through the
   generic set seam at BASELINE (the typed typed-store seam only runs
   inside tier-1 regions, which build's module-level dictcomp does not
   form). The `set_hashed` specialized store is the natural Stage A.5
   (same pattern as Stage A's read).
2. The guarded dict family currently admits only (Dict, IntI64) sites;
   the (Dict, Str) shape needs an unboxed-str repr (Stage C territory,
   FeedbackCell.extra reserved).
3. AugAssign non-Name targets (property/subscript) remain fail-closed
   Unsupported in cfg lowering — tree-walk keeps them.
4. The tier-1 fast path enters regions only at block 0 with the loop
   back-edge tolerance; a while loop whose head is a jump target from
   boxed code (e.g. `continue` chains out of try) still demotes to the
   twin — documented, sound.
