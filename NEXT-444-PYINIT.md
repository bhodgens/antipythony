# gh #444 — leaf 09b: Py_mod_exec ABI + CPython init validations (2026-12-17)

Worktree: /Volumes/tmp/apwt/sl-pyinit (branch sl/pyinit-444 @ 1be28928).
Target: CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-pyinit.

## Verify-first results (pre-fix binary, sl-npband build == 1be28928 tree)

- numpy legs (npband driver, both images): rc=0, NAMED-STOP `TypeError: arg
  is not a code object`, NPBAND-DONE reached. NO exec-slot stop, NO signal.
- torch leg (torch_r8_stage_import): rc=0, `TORCH-FAIL RuntimeError Internal
  error: pybind11::error_already_set ...` — the named pybind stop. The
  importer.rs:2452 "no registered PyInit surface" text recorded in
  torch_r14_after_typelayout_r2.json NO LONGER REPRODUCES on this tree.
- Therefore the torch GRAFT ARM (enum §5.6, foreign host-module object) is
  NOT required by the acceptance contract (graceful-named stops, zero signal
  exits) — it is already met. Graft recorded as a PRICED RESIDUAL (see below).

## CPython 3.14.7 truth table (probed live, tests/ce-s1/mphase.c +
## tests/ce-s1/mphase_truth_probe.py) — the brief's multi-interp=0 question

| variant      | CPython verdict |
|---|---|
| mphase (exec-only)             | OK |
| mphase2x (two exec rows)       | OK (both run, table order) |
| mphasece (create->NULL)        | SystemError: creation of module mphasece failed without setting an exception |
| mphasebad (slot id 9)          | SystemError: module mphasebad uses unknown slot ID 9 |
| mphasedup (two create rows)    | SystemError: module mphasedup has multiple create slots |
| mphasegil (two gil rows)       | SystemError: module mphasegil has more than one 'gil' slot |
| mphasezemi (multi-interp=0)    | **OK** — the brief's suspicion confirmed: NOT_SUPPORTED=0 is ADVISORY, a normal interpreter accepts it (this is numpy's real value) |
| mphasezdup (two MI rows)       | SystemError: module mphasezdup has more than one 'multiple interpreters' slots |
| mphasezneg (MI=-1)             | OK — slot VALUES are never range-checked |
| mphasaneg (gil=-1)             | OK — ditto |
| mphasemi (m_size=-1 + slots)   | SystemError: module mphasemi: m_size may not be negative for multi-phase initialization |
| mphasefail (exec rc=-1, no err)| SystemError: execution of module mphasefail failed without setting an exception |

## What changed (the seams)

1. crates/ap-ce/src/exports_dlopen.rs
   - run_slots_cpython_layout: TWO-PASS like CPython — validation pass
     (unknown slot id outside 1..=4, duplicate create/multi-interp/gil
     rows) BEFORE any slot call; run pass after. Gap (c) closed with the
     exact probed texts.
   - Py_mod_exec transmuted as `fn(PyObjPtr) -> c_int` — ONE ARG (was a
     2-arg lie `f(h, 0)`). The arg is the mint_layout_module block, a real
     CPython-layout PyModuleObject head (ob_type@+8, md_dict@+0x10 — pin
     (a) proves a slot deref sees them non-null). Gap (a) closed.
   - Create slot returning NULL: CPython's SystemError propagates (was
     silently ignored). Stale pre-slot error state is not attributed to the
     slot (t5-scalar R40 lesson) — same for the rc==0-unreported-error arm.
   - exec rc!=0: the slot's own (class,msg) propagates VERBATIM (S0 + rich
     ERRTB both read); no-error rc!=0 -> SystemError "execution of module %s
     failed without setting an exception"; rc==0 with NEW pending error ->
     SystemError "... raised unreported exception". The old ImportError
     "extension '{name}' exec slot failed: exec slot failed" wrapper is gone.
   - module_from_cpython_def: m_size<0 with m_slots -> SystemError (probed
     mphasemi) BEFORE minting (gap (c)); gh #110 rollback preserved on all
     new error arms.
2. crates/ap-ce/src/exports_pydantic.rs — PyModuleDef_Init now interns per
   moduleobject.c: m_index==0 guard, ob_refcnt=1, process-global monotonic
   m_index (static AtomicI64). DIVERGENCE recorded: ob_type stays NULL —
   our layout table has no PyModuleDef_Type cell and a module-ish type word
   on a DEF would make PyModule_Check lie. Reload-skip is structural: the
   m_index guard + the registry fast path (module_registered) prevent
   re-exec on re-import (pinned).
3. crates/ap-run/src/importer.rs — find_on_path gained the bare-file
   extension candidate (`<dir>/<name>.so`), mirroring find_submodule
   (T5-R2 order). Without it, top-level .so imports never reached the
   #444 seam at all (the differential suite's first RED showed exactly
   this: every variant died as ModuleNotFoundError, gaps masked).
4. crates/ap-run/src/ce_bridge.rs — native_ce_module: when a candidate .so
   EXISTS and the dlopen/PyInit/conversion FAILED, the bridge now surfaces
   the real exception (Flow::Raise with the (class,msg) the seam set)
   instead of swallowing it into ModuleNotFoundError. This is the face
   CPython's ExtensionFileLoader shows (loader raises, not "not found").

## Pins

- crates/ap-ce/src/exports_dlopen.rs tests (in-process, hand-laid defs —
  wheel_shaped_so precedent): gh444_exec_slot_receives_one_arg_real_layout_
  module, every_exec_slot_runs_in_table_order, unknown_slot_id_system_error_
  before_exec, duplicate_slot_system_errors, multi_interp_zero_and_negative_
  values_import_ok, negative_m_size_with_slots_system_error, create_returning_
  null_without_error_system_error, exec_rc_fail_without_error_is_system_error,
  exec_rc_fail_with_error_propagates_class, exec_rc_zero_unreported_error_
  system_error, pymoduledef_init_interning_idempotent, registered_module_
  short_circuits_slot_rerun. Thread-local pin state (concurrent harness).
- tests/ce-s1/mphase.c — committed multiphase test extension (12 variants,
  header-free CPython-layout, builds under BOTH real cc -undefined
  dynamic_lookup and our dlopen route).
- tests/ce-s1/mphase_truth_probe.py — the oracle-table regeneration script.
- crates/ap-cli/tests/t5_mphase_differential.rs — differential suite: same
  .so images imported by CPython 3.14 vs the antipythony binary; recorded
  truth (drift guard vs live oracle) + activation proof (MPHASERECV must
  show non-null head words; EXEC-A before EXEC-B; zero-signal assertions
  on every leg).

## Gate status (this tree, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-pyinit)

- ap-ce FULL release battery: 25 suites, all `test result: ok`, 0 FAILED
  (lib 28; was 16 — +12 new #444 pins).
- ap-run lib: 37 passed / 0 failed; ap-run full release: 20 ok, the single
  fw2_misc_faces os.confstr 257-vs-256 FAIL is PRE-EXISTING (reproduced
  identically on the untouched sl-npband tree — host env, not this leaf).
- ap-cli stdlib 60: 60 passed / 0 failed.
- t5_mphase_differential: 10/10 ok (incl. live-oracle byte agreement +
  recorded-table drift guard). RED pre-fix proof: on the pre-fix binary
  EVERY variant leg died as ModuleNotFoundError (gaps masked by the
  missing top-level .so discovery + error swallowing) — captured 2026-12-17.
- t5_npband 10/0, t5_numpy189 11/0, t5_numpyexec 11/0, t5_detach 10/0
  (numpy suites BEFORE == AFTER identical named stops).
- numpy legs AFTER: rc=0 both images, NAMED-STOP TypeError (unchanged);
  torch_r8 + direct torch._C legs: rc=0, named pybind11 RuntimeError
  (unchanged). Zero signal exits across every leg.


## Priced residual (NOT implemented, honest record)

- Torch graft arm (enum §5.6): import torch._C today ALREADY terminates
  gracefully at the named pybind11::error_already_set RuntimeError (rc=0),
  NOT the old 2452 ImportError — the 448 band fixes moved the stop. The
  remaining delta to "torch._C materializes" is: C++ initModule's
  PyModule_Create2 output object would have to be graft-registered; but
  the failure is raised DEEPER (torch's own Python side reads attributes
  off a half-initialized module inside initModule and pybind converts a
  pending error). Grafting the return value cannot skip that C++ path;
  estimated scope = host-CPython-object identity conversion across the
  attr/typelayout faces (multi-leaf campaign, not a #444 gap). Out of
  this leaf's contract (graceful-named + zero-signal), which is MET.
- numpy exec-slot layout lies (enum §5.1 "remaining stop"): the 448 leaf
  already turned numpy's exec chain rc=0; this leaf's one-arg ABI fix does
  not change numpy's stop (verified: npband legs identical before/after).
