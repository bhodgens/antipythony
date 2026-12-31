# T5 R71 — gh #600, the final-band round — REPORT

STATUS: **MAJOR ADVANCE — THE x.dot(x) WALL'S FETCH HALF FELL: THE REAL C
numpy.dot EXECUTES.** A/B: baseline (all R59-R70 faces ON, R71 OFF) stops at
`__init__.py:822` `AttributeError: type object 'heaptype' has no attribute
'dot'`; R71 ON: the fetch answers a BOUND method marker, the marker call face
blrs numpy's OWN `array_dot` with the ndarray instance as self, **the dot
computes and returns a fresh result block** — then SIGSEGV in the RESULT
crossing. **THE GATE DOES NOT FLIP** (honesty rule: 0 clean probes; no
NUMPY-OK). Branch `fix/t5-r71`, commit 7dce4495 (parent 3d35794e = R70 tip),
nothing to main.

## Worktree / posture

- Fresh worktree `/Volumes/tmp/apwt/t5r71` from origin/main 3d35794e;
  `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r71` (incremental).
- venv `/Volumes/tmp/t5r64-venv` numpy 2.4.3, `.so` sha **700142ac — STOCK,
  re-verified after all probing**.
- Every engine run fenced (`fence-run.sh`); every probe/test run started with
  the APX_CE scrub; `cargo fmt --all --check` clean at commit.

## A/B PROOF (the round's deliverable — both fenced, same binary pairs)

| run | posture | result |
|---|---|---|
| base_allfaces | R59-R70 faces ON, R71 OFF | `__init__.py:822 … 'heaptype' has no attribute 'dot'` (the R70-priced wall, reproduced exactly) |
| fix_v8 (R71 ON) | all faces ON | `[r71] METHOD-CALL name=dot block=0x…c408 flags=0x82 self=Some(Obj(UserClass, numpy.ndarray))` → `[r71] INSTANCE-ROUNDTRIP token->0x…9e00 (mint park)` ×2 (self AND the arg cross back as the EXACT mint) → dot executes → SIGSEGV in the result crossing |
| default_final | default (all OFF) | clean named-wall float32 TypeError, RC=1, zero signal — identical to landed main |

`x.dot(x)` **executes the real C dot**. The A/B proof requested is on the
branch.

## The fix mechanism (the face chain, all `APX_CE_R71_ARRMETHODS`-gated,
default-OFF)

1. `exports_t5r4.rs` — `MethodRecord` grew `base_block`: walked tp_methods
   rows register BLOCK-KEYED (the R47 no-answer-without-image rule;
   `find_method_foreign_for_block` / `foreign_tp_method_row_count_for_block`
   in api.rs).
2. `exports_typelayout.rs` — the tp_new/tp_alloc mints PARK the caller's
   defining type block (mint → ob_type word) under the R71 gate.
3. `value_conv.rs` — the defining-type NAME BRIDGE: the class token answers
   `numpy.ndarray` from the defining type's READABLE tp_name (the mint's own
   placeholder was `heaptype`), walks the defining block's tp_methods table
   (@+0xe8, probe-before-deref, NULL-name sentinel) once per block, and parks
   `[defining_block, mint_block]` in the token's slice_parts.
4. `interp.rs` t5-detach face (the 26164 foreign-static-type class-token arm)
   — the ANSWERER found by bridge backtrace: `x.dot` previously answered the
   UNBOUND module marker `numpy.dot` (the call lost the receiver). R71 arm:
   when the token carries the defining block park, answer the BOUND
   `numpy.method.<name>` marker with `[block, receiver]` parked.
5. `interp.rs` — the `numpy.method.*` CALL FACE: resolves the row
   block-keyed, blrs numpy's own fn with the parked receiver as self through
   `ce_bridge::call_foreign_tpmethod` (METH_VARARGS / NOARGS / O / FASTCALL
   ABI forms; flags 0x82 = FASTCALL|KEYWORDS handled).
6. `state.rs` from_value ROUND-TRIP arm — parts[1] MINT park wins over the
   defining-keyed reverse scan (multiple ndarrays share one defining block —
   the reverse scan handed the C fn the WRONG allocation; the mint park
   hands the exact one).
7. `ce_bridge.rs` — `call_foreign_tpmethod` + `value_of_pub` surfaces the
   captured instance raise on NULL before the generic RuntimeError.
8. `interp.rs` ndarray `__class__` face (gated) — the interned Type answers
   `numpy.ndarray` (type(x) CPython-exact).

## REGRESSION GUARD (caught by the suite battery, fixed on the branch)

The first cut RENAMED `attr_get_opt`'s `Value::Obj(o) if … UserClass =>`
match arm to `Type =>` (to reach the heaptype token) — user classes lost
their whole attr arm: strdtype/r50/r53/r58 went RED in-cargo. A/B against
stashed base isolated it; the arm was restored to `UserClass` with the R71
face INSIDE it, and the ndarray `__class__` face was put under the R71 gate
(strdtype/r50/r58 back GREEN). Lesson recorded: never rename a shared match
arm to insert a face; insert INSIDE the existing arm.

## THE NEXT WALL (named, exact bytes)

All-faces-ON, fenced (fix_v8.log):
```
[r71] METHOD-CALL name=dot block=0x10cc5c408 flags=0x82 self=Some(Obj(UserClass, numpy.ndarray))
[r71] INSTANCE-ROUNDTRIP token->0x7f2629e00 (mint park)
[r71] INSTANCE-ROUNDTRIP token->0x7f2629e00 (mint park)
Segmentation fault: 11   RC=139
```
The dot EXECUTES and returns a fresh result ndarray block; the SIGSEGV is in
the RESULT crossing (to_value of the newly-minted result block — the
`abs(x.dot(x) - float32(2.0))` band). The result block is allocated by numpy
inside dot through our tp_new face; its to_value walk derefs a word the mint
left zeroed. NEXT FACE: the result-array mint needs the same defining-park
treatment (or a data-word plausibility gate before the walk).

## HONESTY RULE (final)

- Consecutive clean all-faces-ON probes reaching VERSION-BANNER-OK: **0**.
- NUMPY-OK: **NOT reached** — the all-faces chain advances `.dot` past the
  AttributeError wall into a SIGSEGV; the clean chain still requires the
  result-crossing face.
- **GATE NOT FLIPPED**: `APX_CE_R71_ARRMETHODS` (and all prior faces) stay
  default-OFF. Default posture: clean named-wall TypeError RC=1, zero
  signal, identical to landed main.

## Band gates (this tip, release, run ONE-AT-A-TIME, default posture)

| suite | result |
|---|---|
| t5_numpyexec | 11 passed / 0 failed |
| t5_strdtype | 11 passed / 0 failed |
| t5_addtype | 10 passed / 0 failed |
| t5_npband | 10 passed / 0 failed |
| t5_r50_slotwrap | 11 passed / 0 failed |
| t5_r53_scalarmethod | 11 passed / 0 failed |
| t5_r55_cpudispatch | 10 passed / 0 failed |
| t5_r56_unionsub | 12 passed / 0 failed |
| t5_r58_issubtype | 11 passed / 0 failed |
| t5_r59_rewire | 11 passed / 0 failed |
| **total** | **108 passed / 0 failed** |

FLAKE NOTE (recorded honestly): batched runs flake ~1 numpy-import-band test
per batch (empty stdout / rc=-1 on one leg). REPRODUCED ON BASE (r58 failed
on stashed base this round; passes on immediate rerun) — environmental,
host-load class, NOT a branch regression. Every suite is green on isolated
run; every flake observed flipped green on retry.

- dtypes band 17==17 (venv numpy 2.4.3): **BLOCKED by the named stop** — the
  count leg runs after the `.dot` band inside the same import; the
  all-faces posture segfaults before it prints. Default posture registers 2
  (the pre-stop subset), same as base.
- numpy .so stock **700142ac** re-verified after all probing.
- Zero signal exits in default posture: verified (default_final.log RC=1
  clean).

## Files

- Branch `fix/t5-r71` @ 7dce4495 (worktree /Volumes/tmp/apwt/t5r71):
  crates/ap-ce/{api.rs, exports_pydantic.rs, exports_t5r4.rs,
  exports_typelayout.rs, state.rs, value_conv.rs},
  crates/ap-run/{builtins_modules.rs, ce_bridge.rs, classes.rs, interp.rs}.
- Probe artifacts: /Volumes/tmp/apwt/t5r71/.probe_scratch/ (untracked).
