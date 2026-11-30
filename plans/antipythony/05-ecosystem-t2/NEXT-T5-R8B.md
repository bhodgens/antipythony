# NEXT-T5-R8B — issue #51: the _PyExc_* GOT-binding wall (the raise_from SEGV) CLEARED

Leaf: `fix-t5-r8b` (worktree `~/.git/worktrees/leaf-t5-r8b`, base main @
ab72be05). Task: torch's `_PyExc_*` GOT slots held an unbound dyld node,
pybind `raise_from` SEGV'd at `get_python_state_dict+120` (rc=139 3/3).
Fix the binding shape; advance the torch chain.

## THE DIAGNOSIS (lldb + dyld_info, first-hand — issue #51's shape is RESOLVED differently than priced)

1. **The GOT slots BIND CORRECTLY now.** `dyld_info -imports
   libtorch_python.dylib`: all 22 `_PyExc_*` imports are
   `<flat-namespace>` (the dylib has NO LC_LOAD_DYLIB naming any Python —
   it predates two-level for these; flat lookup against the process).
   `dyld_info -fixups` slot 0x10B2770 = `_PyExc_SystemError`; under
   DYLD_PRINT_BINDINGS: `bind#24 -> 0x10203b040
   <ap-run-eval/_PyExc_SystemError>` — dyld DID bind the slot to our
   exported AtomicUsize cell. All 22 torch `_PyExc_` imports are covered
   by our exports (comm-verified). The earlier-unbound-node state
   (issue #51's 0x020576d801057460) no longer exists on this tree — the
   R8-MINT-adjacent bands landed enough that dyld binds everything.
2. **The crash moved a layer up.** lldb (same process, crash context):
   GOT slot (0x10dbc6770) -> 0x101887040 (our cell); *(cell) =
   0x10226bcf0 (a REAL token — `apx_PyExc_SystemError`'s identity-stable
   mint, populated by resolve_all() before any dlopen). So
   `get_python_state_dict`'s `ldr x0,[x8]` loads a REAL exception token
   — raise_from(new_exc) is NOT NULL. The crashing `ldr w8,[x0]` at
   raise_from+112 is pybind's error_scope dtor Py_DECREF of the FETCHED
   OLD error type (disasm: PyErr_Fetch(&sp+0x18,...) at be28 → dtor
   DECREFs [sp+0x18] at be68, no NULL guard) — pybind's convention is
   that raise_from only runs with an error ALREADY set; under CPython
   gpsd's error path is unreachable mid-import.
3. **THE ROOT CAUSE: `PyThreadState_GetUnchecked()` answered NULL.**
   Watchpoint on `exports_t5small::CURRENT_TSTATE` (0x101888f58): ZERO
   writes fire before the crash — the cell was never attached. gpsd is
   the FIRST threadstate touch of the whole torch chain (the UNCHECKED
   read leads), our lazy mint only runs in `PyThreadState_Get`, so
   GetUnchecked -> NULL -> gpsd error path -> raise_from with NO pending
   error -> PyErr_Fetch returns NULL type -> pybind error_scope dtor
   Py_DECREF(NULL) -> SEGV. CPython's invariant: the importing thread's
   state is attached for the interpreter LIFETIME; GetUnchecked never
   answers NULL before an explicit Save/Release.

## LANDED (the smallest correct shape: (c)-adjacent — fix on OUR side of the boundary, no loader games)

1. `exports_t5small.rs` `attach_initial_thread_state()` — the
   STARTUP-ATTACH face: mints + attaches the implicit main state.
   Idempotent, identity-stable. The DETACHED dialect is untouched
   (Save/Release still answer NULL — the pinned R7 unit gates hold).
2. `ap-run/src/ce_bridge.rs` `ensure_pycall_installed()`: calls it right
   after `resolve_all()` — the earliest runtime-ready moment, before any
   dlopen consumer.
3. RED-first pin `startup_attach_dialect` (ce_t5thread_units.rs): attach
   -> GetUnchecked == Get == the token; state dict non-NULL immediately;
   Save detaches (NULL, the pinned dialect), Restore re-attaches the SAME
   token; attach idempotent.
4. En-route: the t5thread unit tests MUTATE the process-global attach
   cell on parallel cargo threads — `interp_and_state_dicts_stable`
   (GetDict identity across calls) raced on the widened window. Added a
   suite-internal SERIALIZER mutex to the mutating/identity tests
   (pre-existing race surfaced, not a weakening: every gate still runs).

## THE CHAIN (each step tool-evidenced)

- OLD stop: `initModule+560 -> THPVariable_initModule+952 ->
  initTorchFunctions+2280 -> initialize_generic ->
  get_python_state_dict -> raise_from+112 SEGV`, rc=139 3/3.
- CLEARED: `PyInit__C` COMPLETES — APX_CE_TRACE shows
  `[ap-ce] module_create(torch._C) methods_ptr=0xc33c2c000` + the full
  `_torch*` method-table install (torch function/dispatch stack fns).
  torch._C module CREATED with its method table.
- NEW stop (rc=0, clean Python-level failure, 0 SIGSEGV): the torch
  __init__ chain AFTER _C —
  (a) vendored-stdlib gap: `datetime.py:8 from _datetime import *` —
  `[ap-ce] ensure_loaded(_datetime): no candidate .so found`; _datetime
  is BUILT INTO the CPython exe (no .so exists anywhere to load —
  verified: no lib-dynload copy, `__file__` attr absent under CPython).
  A stdlib-native-module band (the S1-wrapper class for the datetime
  surface, ~30 fns) is the next pricing row.
  (b) during that failing-import path, a pybind `error_already_set` ctor
  fires without a pending indicator → clean RuntimeError
  "pybind11::error_already_set called while Python error indicator not
  set" (the ctor itself SETS RuntimeError — pybind's
  set-but-not-throwing convention; the C-API bridge convention gap is
  one layer up from the raise_from fix: SOME caller returns failure
  without setting the indicator).

## GATES (first-hand)

- `cargo test -p ap-ce`: 16 suites, all `ok`, 0 failed (incl. the
  RED->GREEN startup-attach pin + the serializer).
- `cargo test -p ap-run`: 266 passed / 0 failed.
  `tier_seam_differential`: 3 tests REFUSED at the memory-pressure
  preflight (machine load spiked to 30.56 from the co-tenant lane; 0
  tests executed; retried 3x across load windows 12→30 — same
  documented refusal class as R14/MINT, not a code failure; the change
  touches ap-ce threadstate bookkeeping + the ce-bridge install point,
  not the tier seam; re-verify in a quiet window).
- geom source-shim differential: byte-exact (diff rc=0, 0 bytes).
- Torch chain: rc=0 3/3 at the new named stop (release binary mtime
  17:17:06, verified before every run).
