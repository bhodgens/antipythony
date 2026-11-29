# NEXT-T5-EFH — the eval-frame-hooks band (6 members; torch chain R11:
# past the `_PyEval_EvalFrameDefault` gate)

Leaf `fix-t5-efh` (worktree `~/.git/worktrees/leaf-t5-efh`, base main @
ee9e1f8). **Advanced: the torch chain now aborts at `_Py_Dealloc`**
(`S2-private-object-core`, the recorded DESIGN-REQUIRED member — see
NEXT-T5-SMALL.md's honest-gap entry) — 3/3 deterministic. Delta
136 → **130**
(artifact: `tests/t5-probe/torch_r11_remaining_after_efh.json`).

## Landed (6/6 members of `S2S4-eval-frame-hooks`)

All in `crates/ap-ce/src/exports_t5small.rs` (Section 8). NO ap-run seam —
the bookkeeping model is self-contained in ap-ce (the R7 threadstate
precedent). `PyLong_FromString` (a companion the differential demanded)
landed in `exports.rs` over `Int::parse_base`.

| member | posture |
|---|---|
| `_PyEval_EvalFrameDefault` | the identity default: the exported fn IS the token GetEvalFrameFunc answers on the unset face; direct call answers NULL + no error (no C frame interception exists — recorded) |
| `_PyInterpreterState_GetEvalFrameFunc` | the stored hook, or the DEFAULT when unset (pystate.c exact: never NULL) |
| `_PyInterpreterState_SetEvalFrameFunc` | NORMALIZES `default → NULL`; no-op when unchanged; stores (bookkeeping dialect) |
| `_PyEval_StopTheWorld` | no-op (pycore_pystate.h: "no-op outside of Py_GIL_DISABLED builds" — our no-GIL runtime answers the same posture) |
| `_PyEval_StartTheWorld` | no-op (same) |
| `_PyEval_SliceIndex` | REAL semantics: None → rv 1 *pi untouched; int/bool convert; huge int → SILENT CLAMP to ±PY_SSIZE_T_MAX/MIN, no error (the `PyNumber_AsSsize_t(v, NULL)` dialect); str/float → TypeError rv 0, *pi untouched |

## CPython 3.14.7 probes (all first-hand)

- v3.14.7 source (raw.githubusercontent): pystate.c
  Get/SetEvalFrameFunc bodies; pycore_pystate.h TheWorld decls + the
  no-op note; ceval.c `_PyEval_SliceIndex` body; cpython/ceval.h decl.
- Live C driver `/tmp/r8efp.c` against libpython: G1 unset → default
  non-NULL identity-eq `EvalFrameDefault`; G2 set(default) → Get still
  default; S1 None untouched rv 1; S2/S3 int exact (42 / -5); S4 True → 1;
  S5/S6 huge ints → CLAMP to MAX/MIN rv 1 **no error**; S7 str → rv 0
  TypeError untouched; S8 float → rv 0 TypeError untouched.
- Signatures: `_PyFrameEvalFunction = PyObject *(*)(PyThreadState *,
  _PyInterpreterFrame *, int)`; TheWorld are `void(PyInterpreterState *)`.

### The FULL-INTERCEPTION face: recorded, NOT landed (S4 territory)

A hook returning non-NULL short-circuits every frame evaluation (PEP
523). Our tree-walk runtime has no per-frame C eval seam to hijack; the
task brief's BOOKKEEPING DIALECT is what landed: Set records (with
CPython's exact normalize/no-op semantics), Get answers, Default is the
identity token. A CPython-side probe that installs a REAL foreign hook
was deliberately NOT run cross-runtime (it redirects the whole
interpreter). Any consumer that later CALLS through a recorded hook
needs the S4 embedder-tier dispatch seam — recorded as the honest gap.

## Verification (all first-hand)

1. nm on BOTH fresh release binaries (target/release/{ap-run-eval,
   antipythony}): all 6 unprefixed `T` (programmatic per-name check,
   6/6 both). RED-first: all 6 nm-ABSENT on the pre-band binary; the
   pre-band torch chain stop was `_PyEval_EvalFrameDefault` (measured).
2. Dual-compile differential `tests/ce-s1/t5efh.c` + `t5efh_driver.py`:
   **BYTE-EXACT vs CPython 3.14.7** (15-line reference pinned
   `expected/t5efh_cpython314_stdout.txt`; antipythony arm diff clean,
   3/3 deterministic). CPython arm: cc against Python.h
   (`-undefined dynamic_lookup`); antipythony arm: build-ext.
3. `cargo test -p ap-ce -p ap-run`: **40 suites, 358 passed / 0 failed /
   3 ignored** (helper bins pre-built release AND debug per the GOTCHA).
   `ce_t5efh_units` 7/7 (RED-first by the nm-absence + pre-band chain
   stop). `tier_seam_differential` hit the documented memory-pressure
   preflight refusal once (7GB swap in use, 13k free pages); `sudo
   purge` cleared it, then 3/3 green (the recorded posture).
4. Torch chain (`/tmp/t5_torch2.py` staging, release binary): stop
   advanced `_PyEval_EvalFrameDefault` → **`_Py_Dealloc`** 3/3
   deterministic. NOTE: `_Py_Dealloc` is the DELIBERATE design boundary
   from NEXT-T5-SMALL (not a miss) — the chain now sits on the recorded
   DESIGN-REQUIRED member; advancing past it needs the per-handle
   dealloc path + cross-layer lifetime contract documented there.
5. Prior bands' differentials re-run clean on the new tree: t5thread
   BYTE-EXACT, t5mddict BYTE-EXACT.

## Torch delta after this band (130 total) + next-leaf pricing

S1-wrapper 81, S1-token 1 (`PyMemoryView_Type`), S2-buffer-protocol 7,
S2-capsule 8, S2S4-frame-code-eval-introspection 5, S2-dict-watchers 3,
S2-weakref 3, S2S4-arena 1, S2-structsequence 3,
S1-token-private-singletons 8, **S2-private-object-core 6 ← THE NEW
STOP (`_Py_Dealloc` head)**, S1-unicode-private-classify 4.

Pricing the next leaf:
- The chain stop `_Py_Dealloc` is in S2-private-object-core (6:
  `_PyObject_{New,GC_New,GC_NewVar,GetDictPtr}`, `_PyType_Lookup`,
  `_Py_Dealloc`). NOTE: five of the six were ALREADY LANDED by the
  t5small band (exports_t5small.rs Section 4) — but `_Py_Dealloc` is
  the recorded UNSOUND-until-designed one, and the artifact still
  counts it. The chain cannot advance past `_Py_Dealloc` until the
  NEXT-T5-SMALL.md design requirements (per-handle dealloc path +
  cross-layer lifetime contract) are implemented — a real design leaf,
  not a bookkeeping band. Honest recommendation: the torch chain is
  now BLOCKED on that design leaf; alternative next work is the bulk
  **S1-wrapper band (81, ~14-20h mechanical at the R4 rate)**, which
  does not gate the chain stop but shrinks the wall behind it, or the
  **S2-buffer(7)+capsule(8) structural tier (~15 members)** — the
  buffer tier is ALSO what `PyMemoryView_Type` wants (a real
  memoryview type object).

## Files (this leaf)

- `crates/ap-ce/src/exports_t5small.rs` (+Section 8: the 6-member band)
- `crates/ap-ce/src/exports.rs` (+PyLong_FromString, the differential's
  companion demand)
- `include/apx_python.h` (+the band declarations, PyLong_FromString,
  PY_SSIZE_T sentinel not needed there — the .c carries its own)
- `crates/ap-ce/tests/ce_t5efh_units.rs` (new — 7 unit gates)
- `tests/ce-s1/t5efh.c` + `t5efh_driver.py` +
  `expected/t5efh_cpython314_stdout.txt` (the dual-compile differential)
- `tests/t5-probe/torch_r11_remaining_after_efh.json` (the post-band
  delta)
- `plans/antipythony/05-ecosystem-t2/NEXT-T5-EFH.md` (this file)

## Recorded divergences (honest gaps)

- The bookkeeping dialect: a recorded hook is never DISPATCHED (no
  eval seam). CPython would route every frame through it; ours answers
  identity/dialect-exactly at the Get/Set/Default surface. Full
  interception = S4 embedder territory.
- GetEvalFrameFunc on the unset interp returns the EXPORTED
  EvalFrameDefault's address, not CPython's — cross-runtime identity is
  meaningless; within one runtime it is the correct stable token.
- `_PyEval_EvalFrameDefault` direct-call answers NULL + no error
  (CPython would walk the frame; the frame argument is an opaque token
  in our ABI — no C-consumable frame layout exists; the import dialect
  never calls it).
- TheWorld: our no-op matches CPython's GIL-enabled-build no-op (the
  header-noted posture); the Py_GIL_DISABLED barrier semantics
  (suspension of all thread states) are unobservable in both dialects
  as probed.
- SliceIndex NULL v: CPython never sees it (callers deref); we answer
  TypeError rv 0 defensively.
