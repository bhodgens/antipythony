# NEXT-T5-R6 — the manageddict/unstable band (7 members; torch chain R10:
# past the `_PyObject_ClearManagedDict` gate)

Leaf `fix-t5-r6` (worktree `~/.git/worktrees/leaf-t5-r6`, base main @
3603991). **Advanced: the torch chain now aborts at
`_PyEval_EvalFrameDefault`** (the `S2S4-eval-frame-hooks` bucket, 6
members) — 3/3 deterministic. Delta 143 → **136**
(artifact: `tests/t5-probe/torch_r10_remaining_after_mddict.json`).

## Landed (7/7 members of `S1-era-manageddict-unstable` + 1 bonus)

All in `crates/ap-ce/src/exports_t5small.rs` (Section 7). NO ap-run seam
for the band itself — the managed dict IS the ap-obj attrs store the
getattr protocol already answers from (`classes.rs attr_get_opt`
instance arm), reached through the handle payload's `Value::Obj` Arc.

| member | posture |
|---|---|
| `PyObject_ClearManagedDict` | empties the attrs store (per-key pop); NULL no-op |
| `PyObject_VisitManagedDict` | visitproc per dict VALUE; rv 0; no-dict → 0 without visiting |
| `_PyObject_SetManagedDict` | contents of new_dict copied into the SAME attrs store (bonus, not torch-referenced) |
| `PyUnstable_Eval_RequestCodeExtraIndex` | monotonic slot index (0,1,2,...); freefunc recorded-unused |
| `PyUnstable_Code_SetExtra` | (code-handle, slot) → raw void* table; rv 0; -1 unallocated |
| `PyUnstable_Code_GetExtra` | rv 0 ALWAYS, *out = stored-or-NULL (see the measured-dialect correction below) |
| `PyUnstable_TryIncRef` | 1 for every non-NULL live handle (0 face unreachable under the emulation) |
| `PyUnstable_EnableTryIncRef` | record-and-noop (`apx_tryincref_enabled` probe face) |

**R6's core identity requirement landed in `exports_pydantic.rs`**:
`PyObject_GenericGetDict` upgraded from "fresh empty dict per call" to
the identity-stable managed dict — the object's attrs Arc behind a
per-handle holder cell (keyed by handle address, process lifetime; the
never-free identity contract), so repeated calls answer the SAME handle
whose contents ARE what getattr sees. Dict values keep their own payload
answer; dict-less objects (no `Value::Obj` payload) answer NULL like
CPython's dict-less types. This is what makes `M1 stable=1` hold on our
arm (it was `stable=0` pre-patch — RED-first measured).

## CPython 3.14.7 probes (all first-hand, C drivers vs libpython; /tmp
## r6p*.c, dbg2..dbg6 transcripts)

- Identity: `GenericGetDict` == `GenericGetDict` on a managed-dict
  instance (stable=1), non-NULL.
- `ClearManagedDict`: post-clear getattr → AttributeError; dict
  non-NULL len 0; post-clear dict identity-stable; setattr/getattr
  cycle keeps working. **CPython SEGFAULTS** clearing a SimpleNamespace
  instance (measured twice) — we answer the empty-store no-crash
  (recorded divergence, defensive).
- `VisitManagedDict`: visits EACH dict VALUE (3 attrs → 3 visits:
  list/int/str measured; after clear+set of one value → 1); no-dict
  object → rv 0, visitor not called (int measured).
- `_PyObject_SetManagedDict`: rv 0; getattr sees the new dict's values
  (x=42 measured); even on a non-managed object rv 0.
- **GetExtra dialect CORRECTION** (the r6p4 reading was contaminated;
  dbg4 clean 2x repro): unset slot AND unallocated index → **rv 0 with
  *out = NULL** (CPython materializes co_extra and answers NULL — the
  caller's initializer is OVERWRITTEN, not untouched). SetExtra
  unallocated → rv -1. Implementation + unit gate + differential updated
  to this dialect.
- `TryIncRef`: 1 without enable / after enable / after re-enable for a
  live object (the 0 face is the torn-ref race; unreachable under
  worker serialization).
- `RequestCodeExtraIndex`: 0 first call, monotonic.

### CPython teardown fragilities measured (drove the differential design)

1. ClearManagedDict on a SimpleNamespace instance → SEGFAULT.
2. DECREF of the post-clear GenericGetDict dict → corrupts the instance
   teardown (surfaces as a later SEGFAULT, e.g. at an unrelated
   SetExtra, or at Finalize).
3. DECREF of a code object carrying a stored co_extra slot (stored with
   freefunc NULL) → the freefunc teardown raises
   `SystemError: Objects/codeobject.c:1681` / misfires.
4. Stale error state (M2's AttributeError) not cleared before the
   module fn returns → `SystemError: returned a result with an
   exception set`.

The differential therefore: never DECREFs the post-clear dict, the
probe-created code objects, or the set-in dict (all process-lifetime —
the antipythony never-free identity model mirrors this), and
`PyErr_Clear()`s before returning.

## Verification (all first-hand)

1. nm on the fresh release binary (`target/release/antipythony`): all
   8 symbols `T` unprefixed (Clear/Visit/SetManagedDict +
   Code_GetExtra/Code_SetExtra/Eval_RequestCodeExtraIndex/
   TryIncRef/EnableTryIncRef) — programmatic per-name check 8/8.
2. Dual-compile differential `tests/ce-s1/t5mddict.c` +
   `t5mddict_driver.py`: **BYTE-EXACT vs CPython 3.14.7** (16-line
   reference pinned `expected/t5mddict_cpython314_stdout.txt`; the
   antipythony arm diff clean after the GenericGetDict identity patch).
   Driver builds every runtime object in Python (instance/int/code
   objects) — no PyRun_String dependency in the extension face.
3. `cargo test -p ap-ce -p ap-run`: **39 suites, 351 passed / 0
   failed** (helper bins pre-built per the GOTCHA — release AND debug
   `--bins`). `ce_t5mddict_units` 6/6 (RED-first: all 8 faces nm-ABSENT
   on the pre-band binary; torch chain stop proved it).
4. Torch chain (`/tmp/t5_torch2.py` staging, release binary): stop
   advanced `_PyObject_ClearManagedDict` → **`_PyEval_EvalFrameDefault`**
   3/3 deterministic.

## What remains in the torch delta after this band (136 total)

S1-wrapper 81, S1-token 1 (PyMemoryView_Type), S2-buffer-protocol 7,
S2-capsule 8, S2S4-frame-code-eval-introspection 5, S2-dict-watchers 3,
S2-weakref 3, S2S4-arena 1, S2-structsequence 3,
S1-token-private-singletons 8, S2-private-object-core 6,
**S2S4-eval-frame-hooks 6 ← THE NEW STOP**, S1-unicode-private-classify
4. (machine-readable:
`tests/t5-probe/torch_r10_remaining_after_mddict.json`)

### Next-leaf pricing

The chain stop is `_PyEval_EvalFrameDefault` — first member of
**S2S4-eval-frame-hooks (6 members, the whole bucket is the next leaf,
~4–6 h priced on the frameval precedent)**:
`_PyEval_EvalFrameDefault` (torch references it for its own frame-hook
installation; the R7 GetFrame/FrameEval seam already walks frames —
this face is the record-and-dispatch-to-prev-hook posture),
`_PyEval_SliceIndex` (S1-wrapper-shaped int conversion),
`_PyEval_StartTheWorld`/`_PyEval_StopTheWorld` (the no-GIL runtime
answers the no-op barrier — nothing to stop),
`_PyInterpreterState_Get/SetEvalFrameFunc` (the record-and-noop pair
the SetProfileAllThreads precedent covers). After that bucket: the big
S1-wrapper band (81) is the remaining bulk; S2-buffer (7) + capsule (8)
are the structural tier behind it.

## Recorded divergences (honest gaps)

- Clear on SimpleNamespace: CPython segfaults; ours empties the store
  (namespace objects aren't torch's import dialect).
- GetExtra unset: rv 0 + *out NULL on both (post-correction; matches
  dbg4 exactly).
- TryIncRef: always 1 for live handles (CPython's 0 face unreachable in
  both dialects as probed).
- The band's `_PyObject_SetManagedDict` copies CONTENTS into the attrs
  store rather than swapping the dict object — the identity-stable
  holder model; CPython's pointer-swap semantics are unobservable at
  the value level the differential pins.
- GenericGetDict holder cells key by handle address; handles are never
  freed so no key reuse (the documented CeHandle contract).

## Files (this leaf)

- `crates/ap-ce/src/exports_t5small.rs` (+Section 7: the band)
- `crates/ap-ce/src/exports_pydantic.rs` (GenericGetDict identity patch)
- `include/apx_python.h` (+the band declarations, visitproc/freefunc)
- `crates/ap-ce/tests/ce_t5mddict_units.rs` (new — 6 unit gates)
- `tests/ce-s1/t5mddict.c` + `t5mddict_driver.py` +
  `expected/t5mddict_cpython314_stdout.txt` (the dual-compile
  differential)
- `tests/t5-probe/torch_r10_remaining_after_mddict.json` (the post-band
  delta)
- `plans/antipythony/05-ecosystem-t2/NEXT-T5-R6.md` (this file)
