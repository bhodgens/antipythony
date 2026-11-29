# NEXT-T5-R7 — the threadstate/tss/interp band (17 members; torch chain R7:
# past the `_PyEval_AcquireThread` gate)

Leaf `fix-t5-r7` (worktree `~/.git/worktrees/leaf-t5-r7`, base main @
9da6872). Commits: `7af0d0d` (the band) + `124f452` (the differential).
**Advanced: the torch chain now aborts at `_PyObject_ClearManagedDict`**
(3/3 deterministic) — THE GATE THAT MATTERS: past `_PyEval_AcquireThread`.
The band also landed `_PyThreadState_GetCurrent` (the capture's
`S2S4-threadstate-extra` straggler) and `PyThreadState_Swap` (the
lifecycle's measured companion), so the delta dropped 161 -> **143**
(artifact: `tests/t5-probe/torch_r9_remaining_after_threadstate.json`).

## Landed (17/17 members of `S2S4-threadstate-tss-interp` + 2 bonus)

All in `crates/ap-ce/src/exports_t5small.rs` (Section 6, the tier's
landing place). NO ap-run seam needed — none of these members touches
runtime values (the GILState bookkeeping precedent in
exports_method_mem.rs; the task's "ThreadStateFn seam" option was not
required because the model is self-contained in ap-ce; PyThreadState_
GetFrame routes through the EXISTING FrameEval seam for the frame walk).

### The bookkeeping model (survey §4/§5 commitment 4)

Single interpreter, no GIL. Thread states are OPAQUE identity tokens
(`Box::into_raw`'d `u64`, never dereferenced — torch reads no fields
through `PyThreadState *` at import). The "current" state is a
process-global cell (`CURRENT_TSTATE`: NULL == detached); Save/Release
detach, Restore/Acquire attach; TSS is a keyed table (`(id, value)` rows
behind a Mutex); the interpreter state is one minted token.

| member | posture |
|---|---|
| `PyThreadState_Get` | the attached state's identity (implicit main state minted on first touch) |
| `PyThreadState_GetUnchecked` | the raw cell (NULL when detached — the measured detached dialect) |
| `PyThreadState_New/Clear/Delete/DeleteCurrent/Swap` | the lifecycle: New mints fresh detached tokens; Swap answers the previous; Clear no-op; Delete/ DeleteCurrent reclaim the Box exactly-once |
| `PyThreadState_Next` | head on NULL, then NULL (single state) |
| `PyThreadState_GetDict` | per-state dict, identity-stable (keyed by token addr) |
| `PyThreadState_GetFrame` | FrameEval-seam frame walk; NULL with no frame |
| `PyEval_AcquireThread` | VOID return (EXACT ceval.h:116 signature); idempotent attach (CPython aborts acquiring an attached state — recorded divergence) |
| `PyEval_ReleaseThread` | detach (current -> NULL) |
| `PyGILState_GetThisThreadState` | == Get on the attached thread |
| `PyInterpreterState_Get/ThreadHead` | one token; ThreadHead == the current state |
| `PyInterpreterState_GetDict` | identity-stable dict Opaque |
| `PyThread_tss_create/set/get/delete` | keyed table; create 0, set/get round-trip raw pointers, delete removes |
| `_PyThreadState_GetCurrent` | the private alias of the unchecked read |
| `PyEval_SaveThread/RestoreThread` | MOVED here from exports_method_mem (real detach/attach now; the old bodies minted throwaway tokens with no semantics) |

## CPython 3.14.7 probes (all first-hand, C driver against libpython)

- Identity: `Get == GetUnchecked == GILState_GetThisThreadState` (1/1/1);
  `ThreadHead != interp` (distinct structs); both dicts non-NULL,
  identity-stable.
- Brackets: Save answers the previous state; GetUnchecked NULL while
  detached (Get FATALS while detached — "PyThreadState_Get: ... the GIL
  is released", abort trap 6 measured); Restore identity round-trip;
  Release detaches; Acquire re-attaches (`acquire_get_eq=1`).
- Lifecycle: New non-NULL fresh; `swap_prev_eq=1`; Clear ok; Delete ok.
- `PyEval_AcquireThread` returns VOID (ceval.h:116) — landed with the
  exact signature.
- FATAL/broken upstream, deliberately NOT probed cross-runtime: Acquire
  on an ATTACHED state aborts ("_PyThreadState_Attach: non-NULL old
  thread state"); `PyThreadState_Next(NULL)` SEGFAULTS; `tss_get` on a
  never-created key segfaults (we answer NULL defensively).
- GetFrame is CONTEXT-dependent: standalone face NULL (no frame),
  extension face non-NULL (the importing frame) — both on CPython;
  pinned as answer-presence, not value.

## Verification (all first-hand)

1. nm on BOTH fresh binaries (target/release/{antipythony,ap-run-eval}):
   all 17 unprefixed ` T _` symbols + SaveThread/RestoreThread/
   GetCurrent/Swap (programmatic per-name check, 17/17 both).
2. Dual-compile differential `tests/ce-s1/t5thread.c` +
   `t5thread_driver.py`: **BYTE-EXACT** vs CPython 3.14.7 (21-line
   reference pinned `expected/t5thread_cpython314_stdout.txt`; the
   antipythony arm diff clean on the first full run after the band
   build).
3. `cargo test -p ap-ce -p ap-run`: **38 suites, 345 passed / 0
   failed** (helper bins pre-built per the GOTCHA — release AND debug
   `--bins`; the debug build cleared the fix_pass_differential shape).
   `tier_seam_differential` refused by its 2GB free-pages preflight
   once (the recorded posture; `sudo purge` freed pages, standalone
   3/3 green, then the full run was clean end-to-end).
4. Torch chain (`/tmp/t5_torch2.py` staging, release binary): stop
   advanced `_PyEval_AcquireThread` -> **`_PyObject_ClearManagedDict`**
   3/3 deterministic.
5. Unit gates: `ce_t5thread_units` 6/6 (identity relations, save/restore
   bracket, release/acquire bracket, lifecycle, tss round-trip, dict
   stability + export addresses).

## S2S4-structural remaining after this band (143 total)

frame-eval (5) landed R10; arena (1) landed; **this band 17+1 landed**;
still open per the buckets json: S1-wrapper 81, S1-token 1
(`PyMemoryView_Type`), S2-buffer-protocol 7, S2-capsule 8,
S2-dict-watchers 3, S1-era-manageddict-unstable 7, S2-weakref 3,
S2-structsequence 3, S1-token-private-singletons 8, S2-private-object-core 6,
S2S4-eval-frame-hooks 6, S1-unicode-private-classify 4.
(machine-readable: `tests/t5-probe/torch_r9_remaining_after_threadstate.json`)

## Recorded divergences (honest gaps)

- **Get while detached**: CPython 3.14 FATALS (abort); we re-mint the
  implicit attached state (no fatal path). A detached C consumer calling
  Get is outside torch's import dialect (always attached at call time).
- **AcquireThread on an attached state**: CPython aborts; we answer the
  idempotent attach. torch's chain only acquires detached/suspended
  states (the gate advanced past it, proving the dialect holds).
- **Next(NULL)**: CPython 3.14.7 segfaults (deprecated + broken); ours
  answers head-then-NULL (no crash).
- **tss_get on a never-created key**: CPython segfaults; ours answers
  NULL (defensive).
- **Next walk depth**: a consumer walking >1 thread state would see one
  state on both runtimes in-process; multi-threaded state walks are the
  S4 embedder tier (not torch's import surface).

## Files (this leaf)

- `crates/ap-ce/src/exports_t5small.rs` (+Section 6: the band)
- `crates/ap-ce/src/exports_method_mem.rs` (SaveThread/RestoreThread
  moved to the band's one owner)
- `include/apx_python.h` (+the band declarations + `Py_tss_t`)
- `crates/ap-ce/tests/ce_t5thread_units.rs` (new — 6 unit gates)
- `tests/ce-s1/t5thread.c` + `t5thread_driver.py` +
  `expected/t5thread_cpython314_stdout.txt` (the dual-compile
  differential)
- `tests/t5-probe/torch_r9_remaining_after_threadstate.json` (the
  post-band delta)
- `plans/antipythony/05-ecosystem-t2/NEXT-T5-R7.md` (this file)

## Next

The chain stop `_PyObject_ClearManagedDict` opens the
S1-era-manageddict-unstable bucket (7: `PyObject_{Clear,Visit}ManagedDict`
+ the 5 `PyUnstable_*` members) — a small band (~4–6 h priced) that also
clears `_PyObject_FastManagedDictThing`-class emissions if the same
posture covers them. After that the eval-frame hooks (6) and the big
S1-wrapper band (81) remain.

## Untracked side effects (build-generated, NOT leaf changes — left
uncommitted on purpose, per the frameval posture)

- `plans/robustness-ci/04-fuzz/FUZZ_SEEDS.txt` appends from the test run.
