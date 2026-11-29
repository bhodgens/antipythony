# NEXT-T5-P2 — the _Py_Dealloc phase-2 export leaf (fix-t5-p2)

Leaf: T5 small-items PART C (DESIGN-PyDealloc.md §4 phase 2). The
`_Py_Dealloc` wall is CLEARED: the symbol is exported, gated, and the
torch chain advances past it for the first time — the new stop is
inside libtorch_python's C++ static initializers.

## Landed (3 commits on fix-t5-p2)

1. `1cba126` feat(ap-ce): the export — `_Py_Dealloc(PyObject *)` in
   `exports_t5small.rs` (CPython 3.14.7 signature probed first-hand,
   refcount.h:237 `PyAPI_FUNC(void) _Py_Dealloc(PyObject *);` — the
   Py_DECREF zero-branch body at refcount.h:404/421). Thin `#[no_mangle]`
   over `state::ce_dealloc`: leased handles run the zero-crossing
   teardown (tombstone-first → payload Gc-edge hand-back → one-shot
   C-21 fired-bit dtor); plain mints + immortals stay INERT (no
   HandleLife row → ce_dealloc returns without acting) — the never-free
   regression guard; NULL no-op; double-dealloc = fired-bit no-op;
   memory never freed. + `apx_Lease_New(void *dtor)`: the differential
   driver's leased-object mint face (HandleLife-registered handle,
   capsule-ABI `void (*)(PyObject *)` dtor transmute per the capsules.rs
   fire-path precedent).
2. `eb27de4` test: `ce_pydealloc_units` extended 6 → 9 gates — all three
   new gates drive the EXPORTED symbol (not the internal): leased
   zero-crossing fires via the export (dtor/ctx/tombstone; the emulation
   count untouched — the export deallocs the lease, not the count),
   plain handles fully inert through the export (no tombstone / no rc
   delta / payload intact), tombstone-exactly-once + NULL-no-op.
3. `92d3f29` test(ce-s1): the dual-compile differential + the R13 chain
   capture.

## The differential (t5small.c `probe_dealloc`, P4 band)

INCREF/DECREF pairs on a LEASED object; destructor fires EXACTLY at the
zero crossing. Cross-runtime face: CPython arm = a dtor-carrying
PyCapsule (the CPython type whose registered C dtor fires synchronously
at DECREF-zero); antipythony arm = `apx_Lease_New`. Pinned 7 new lines
in `expected/t5small_cpython314_stdout.txt` (corpus-grows; re-pinned
from the live CPython arm):

```
dealloc mint_nonnull=1
dealloc after_pair fires=0        <- INCREF/DECREF pair: NO fire
dealloc at_zero fires=1 alive=0   <- the EXACT zero crossing
dealloc direct_call fires=1       <- exported face: fire-at-call, once
dealloc double_kill fires=1       <- fired-bit no-op (our arm executes)
dealloc plain_inert rc_unchanged=1 <- plain object through the face: inert
```

Byte-exact on every line except the PRE-EXISTING recorded `objcore`
bare-mint divergence (NEXT-T5-SMALL "Recorded divergences"; proven
identical pre/post change by rebuilding main's source against both
binaries). Our arm deterministic 3/3.

### CPython-arm dialects measured first-hand (recorded, honest-stop)

- POST-DEALLOC DECREF of a dead capsule: UB (SEGV, 3.14.7). NOT probed
  cross-runtime (the t5thread fatal-dialect precedent). Our C-21 fired
  bit makes the same call a defined no-op — pinned by
  `export_face_tombstone_exactly_once` instead.
- The double `_Py_Dealloc` kill: SEGV 10/10 on 3.14.7 (bisected against
  the single-kill row, which is clean). The CPython arm prints the
  measured dialect WITHOUT executing (`#ifndef T5SMALL_CPYTHON` guard);
  our arm executes it (the fired bit) — same bytes, documented
  mechanism split.

## THE GATE (R13): chain PAST _Py_Dealloc 3/3

`tests/t5-probe/torch_r13_after_pydealloc_p2.json`. Staging
`/tmp/t5_torch2.py` (comfyui site-packages + import torch), release
binary mtime-verified (2026-11-29 10:57 MST):

- PRE (main f8a42da, re-measured first-hand on a fresh main build):
  `ImportError: dlopen(.../torch/_C.cpython-314-darwin.so): symbol not
  found in flat namespace '__Py_Dealloc'` — the R12 stop.
- POST: torch/_C dlopen SUCCEEDS (all 345 demand names bind, `_Py_Dealloc`
  included — nm `T __Py_Dealloc` + `_apx_Lease_New` on the release
  binary), the chain advances deep into torch/_C init, and the new stop
  is `libtorch_python.dylib` `_GLOBAL__sub_I_Size.cpp + 12`:
  EXC_BAD_ACCESS code=1 address=0x10 — a null C++ global read inside a
  torch static constructor (THPSize constants init). 3/3 deterministic
  under lldb (symbol+offset constant; base slides with ASLR).
- Classification: the new stop is a torch-side C++ global-init crash,
  NOT a missing C-API symbol — the _Py_Dealloc wall is cleared; the
  next work is torch static-init behavior (S4-embedder territory:
  what `_GLOBAL__sub_I_*.cpp` ctors expect from the embedding host).

## Regression bar (all first-hand, post-change binary)

- `cargo test -p ap-ce -p ap-run`: **367 passed / 0 failed** (41 `test
  result: ok` lines), after the documented helper-bins GOTCHA (release
  AND debug `--bins`; `tier_seam_differential` hit the recorded
  memory-pressure preflight refusal once — `purge` cleared it,
  standalone 3/3 green, full lane clean end-to-end).
- `ce_pydealloc_units` 9/9.
- Prior differentials re-gated byte-exact on the new binary: t5frame,
  t5thread, t5mddict, alias38 (all 4 BYTE-EXACT rc=0), t5small
  (byte-exact modulo the recorded objcore line). All extensions rebuilt
  fresh via `build-ext`.
- `xtask pins --check` OK (the re-pinned t5small reference is one of the
  22 markerless pins — informational, no manifest drift).
- Lease posture regression guard: plain-handle inertness gated at both
  layers (the internal `plain_handles_keep_the_never_acts_emulation`
  + the export-face `export_face_plain_handles_stay_inert`); the full
  ap-ce/ap-run lane green = no landed band's semantics moved.

## Files (this leaf)

- `crates/ap-ce/src/exports_t5small.rs` (the export + Lease mint)
- `crates/ap-ce/tests/ce_pydealloc_units.rs` (6 → 9 gates)
- `tests/ce-s1/t5small.c` (P4 probe band)
- `tests/ce-s1/t5small_cpython_compat.h` (_Py_Dealloc/Lease/Refcnt decls)
- `tests/ce-s1/t5small_driver.py` (+probe_dealloc line)
- `tests/ce-s1/expected/t5small_cpython314_stdout.txt` (re-pinned +7)
- `tests/t5-probe/torch_r13_after_pydealloc_p2.json` (the R13 capture)
- `plans/antipythony/05-ecosystem-t2/NEXT-T5-P2.md` (this file)

## Next (filed per DESIGN-PyDealloc.md)

- Phase 3 (steady state): the quarantine list the major GC drains
  (release tombstoned Boxes + HandleLife rows when no registry edge
  remains) — converts the quantified 10–60 MB/min bridge leak into
  collector-paced reclamation.
- Phase 4: tp_dealloc slot chain for FromSpec types (dispatch in
  ce_dealloc step 3b) — real PyTypeObject-shaped extensions.
- The R13 stop (`_GLOBAL__sub_I_Size.cpp` null-global read) opens the
  torch static-init investigation: which C++ globals the ctors expect
  the embedding host to have populated (likely PyType tokens torch
  caches at init), priced as its own leaf.
- Phase 1.5 (unchanged from NEXT-T5-SMALL2): the shared capsule fired
  bit across the lease path and gcsupport bridge_del before capsule
  adoption.
