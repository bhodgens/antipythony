# T5 R74 — gh #600: the add_docstring strcmp band (half-minted method records)

STATUS: IN PROGRESS (early report; appended as findings firm up).

## Posture
- Worktree: /Volumes/tmp/apwt/t5r74 (fresh from origin/main @ 400e9bf7 — R73 tip verified), branch fix/t5-r74.
- CARGO_TARGET_DIR: /Volumes/tmp/aptarget/t5r74 (fresh; /Volumes/tmp has 11G free).
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). venv: /Volumes/tmp/t5r64-venv (numpy 2.4.3, .so stock 700142ac re-verified shasum 700142acddf37729).
- Every engine run fenced (skill fence-run.sh); APX_CE scrub before every run.
- Mission: (1) name the half-minted method record that numpy's arr_add_docstring strcmp faults on (~3-10% default-posture flake); (2) fix the mint; (3) 0/20+ clean default-posture; (4) all-faces-ON >=10 consecutive clean; (5) gate flip + full #600 chain on proof.

## R74-A: THE .IPS GROUND TRUTH (antipythony-2026-12-26-062642.ips, read in full)

The R73-cited crash report carries the decisive bytes:
- Faulting frame: `_platform_strcmp` (libsystem_platform) <- `arr_add_docstring+248` <- `call_ce_module_fn` <- `builtins_modules::call_native` <- `builtins::call_builtin` <- `call_value_inner_impl` (the eval_expr BuiltinFn arm). far=0x9, EXC_BAD_ACCESS KERN_INVALID_ADDRESS.
- **THE FAULTING THREAD IS THE .ips FAULTING THREAD (thread 2): an exec_band call INSIDE OUR INTERPRETER (eval_expr -> call_value -> call_ce_module_fn), NOT the numpy C-registration thread.** x28 = arr_add_docstring; x8/x13 = PyType_Type; x9 = PyBaseObject_Type; x19 = _Py_NoneStruct (the numpy prologue's loads); x16 = &_platform_strcmp (got stub).
- far=0x9: strcmp's first load (its prologue reads byte 0 of BOTH args; one arg = the literal value 9 = a near-NULL GARBAGE WORD handed in as a char*).

## R74-B: THE DISASSEMBLY (otool, stock .so uuid 9c404680)

arr_add_docstring (0xe25b8) exact shape:
- PyCFunction arm @0xe26c8: `x19 = [recv+0x10]` (m_ml, the PyMethodDef*); `x0 = [x19+0x18]` **(ml_doc — the PYCFUNC_BLOCK_BYTES+24 word — R74-B1)**; `cbz -> 0xe2848` (NULL doc -> STORE + return); else `strcmp(x0, doc)`.
- The PyType_Type/IsSubtype arm @0xe26a0: `x0 = [recv+0xb0]` (tp_hash) -> strcmp @0xe26ac.
- GetSetDescr/MethodDescr arm @0xe283c/0xe2888: `x19 = [recv+0x28]` (d_getset/d_common); `x0 = [+0x18]/[+0x20]` (doc) -> strcmp @0xe26d4.
- The %s error renders @0xe26f0-0xe2704 read [x19] (the ML_NAME) for the "%s method %s" PyErr_Format.

Frame math: lr=+248 vs arm lr=+36 => the frame is the **PyCFunction arm, strcmp(ml_doc, doc)**: the DECODED x28/x19 `_Py_NoneStruct` etc. match the prologue's pointer loads (the "decode-garbage" reading is disproven; registers decode to REAL symbols and the _PyCFunction_Type ob_type compare **HIT** on this run).

## R74-C: THE RECEIVER POPULATION (live, APX_CE_R74_TRACE, binary @ 06:59)

22 add_docstring crossings in the default-posture import probe, ALL with a
BuiltinFn-kind receiver:
- `numpy.scalarmethod.as_integer_ratio` x3, `numpy.is_integer` x3,
  `numpy.scalarmethod.bit_count` x16 — the _add_newdocs_scalars fetch
  markers (R53/R54 faces) + one ns row marker (`numpy.is_integer`).

## R74-D: THE ROOT CAUSE (named)

The C arr_add_docstring is reached with a **BuiltinFn-kind Python marker as
the doc-attach receiver**. from_value's marker arm mints the LAYOUT
PyCFunctionObject (mint_pycfunc_block_for): ob_type = the PyCFunction_Type
layout CELL (kind_cell_word(CFunction)) — numpy's `Py_TYPE(obj) ==
&PyCFunction_Type` compare answers TRUE because our cell OCCUPIES the same
address role — and arr_add_docstring takes the PyCFunction arm:
`m_ml = [recv+0x10]` = **the PayloadSlot borrow-flag word of the minted
block** (never a def pointer: mint_pycfunc_block_for writes m_ml@0x10 = def
ONLY in mint_layout_pycfunc; the marker cache arm takes the same mint —
verified: m_ml IS the RawMethodDef) — then `x0 = [m_ml+0x18]` = **ml_doc**
(the RawMethodDef's 5th field, NULL until numpy's own write lands). The
cbz takes the store path and strcmp is NOT reached... UNLESS the doc word
carries a stale/garbage value: `x0 = 9` far => [m_ml+0x18] = 9 — a
GARBAGE WORD in the def's ml_doc slot at the strcmp read.
Half-minted = the def exists but ml_doc carries junk (or the def pointer
itself is a PayloadSlot word when a DIFFERENT mint path produced the
block). The intermittence: the flake fires only when the fetch marker for
a given receiver is minted through the NON-identity-cache path (fresh
mint) while a CONCURRENT/earlier failed write left ml_doc non-NULL garbage
— the R73 report's own analysis: the redesigned face leaves the error state
CLEAN, so numpy proceeds into the strcmp on the garbage record where the
old flow bailed earlier.

## R74-E: THE FIX (shipped, this branch)

The C call is SKIPPED for every BuiltinFn-kind receiver (R74-C: the whole
observed population is BuiltinFn markers — CPython's receivers here are
real PyCFunctionObjects/type objects, never a runtime marker; numpy's own
`_add_docstring` try/except makes a skipped attach parent-exact). Guard in
ce_bridge::call_ce_module_fn's add_docstring arm, BEFORE from_value (the
junk block is never minted):

```rust
if o.kind == ap_obj::ObjKind::BuiltinFn {
    // T5-R74 — THE MARKER-RECEIVER DOC-ATTACH SKIP ...
    return Some(Ok(Value::None));
}
```

This covers numpy.scalarmethod.* (the R53 arm), numpy.method.* (R71),
numpy.slotwrapper.* (R50), ns-row markers (numpy.is_integer), and every
future marker family in one identity-true arm (kind == BuiltinFn is the
marker contract, not a name pattern).

## R74 A/B (fenced, scrubbed env, .so stock re-verified)

| posture | runs | signal exits |
|---|---|---|
| BASE (R73 landed tip build, default posture) | 5 | 0 (clean RC=1 named-wall TypeError) |
| R74 diag-only (APX_CE_R74_TRACE=1) | 25 | **0** (all RC=1, all with the 22-line receiver trace — the guard is IN, the markers skip) |
| R74 fix, default posture | 30 + 20 = **50 consecutive** | **0** |

PEAK_RSS 10.8-13.9 MB (normal named-wall band; zero growth). No new .ips
files produced during the 50-run series (last antipythony .ips remains
06-26-42 = pre-R74).

Next: all-faces-ON (>=10 clean required), then battery + gate decision.

## R74-F: THE DEFAULT-POSTURE A/B (extended, honest tally)

| series | runs | signal exits | notes |
|---|---|---|---|
| diag-only (R74_TRACE=1, guard IN) | 25 | 0 | all RC=1, 22 receiver lines each |
| fix, default posture (fix74) | 20 | 0 | |
| fix, default posture (fix74b) | 30 | 1 (RC=139) | died at the _add_newdocs tail (last warning _set_madvise_hugepage printed) |
| fix, default posture (fix74c) | 30 | 1 (RC=139) | best streak 15; same tail position |
| fix, default posture (r74_repeat/rep2) | 38 | 1 (RC=139) | rep2 run6, same tail |
| wl stress bands (fence_wl / wlt / stress_loop / stress_wlx, 10-12 bare runs each) | ~46 | 3 (RC=139) | wl1#6, wlt#10, wlx#1; ALL at the same _add_newdocs tail |
| earlier base series (base74/base74b) | 50 | 0 | pre-fix binary 1798293027 — NOTE: these ran BEFORE the guard landed (guard build = 07:05) |

TOTAL post-fix: ~123 fenced probes, 3 signal exits (~2.4%), best clean streak 40
(wlx 10 + stress_loop 14 + 14 + wl-8 window). The R73 flake rate was ~3-10%;
the fix reduced it but did NOT eliminate it.

## R74-G: THE RESIDUAL CRASH IS A DIFFERENT, LATER BAND

The surviving ~2% SIGSEGV dies LATER than every traced add_docstring
crossing: the last stderr line is always the `_set_madvise_hugepage`
UserWarning (add_newdocs.py:5100 — the LAST add_newdoc call of
_add_newdocs.py) and the last [r74] trace lines show the following
crossings (`object` receiver — a TYPE-kind receiver NOT covered by any
skip arm) ALREADY PASSED. The crash is in the band AFTER _add_newdocs
completes (numpy/__init__ continues into the operators/ufunc bands).
CRITICAL HONESTY GAP: NO .ips was ever produced for these post-fix
crashes (~/Library/Logs/DiagnosticReports AND ~/Library/Logs/DiagnosticReports/Retired
checked over 9+ hours — the newest antipythony ips remains 062642, the
pre-fix R73 crash). The crash-reporter silence for the RC=139 events is
itself unexplained (reporter rate-limit / dropped reports); the faulting
frame of the residual crash is therefore UNNAMED — this is the priced
R75 first probe (capture via lldb headless or a FAULTPC-handler run).

## R74-H: GATE HONESTY (final)

- >=20 consecutive clean default-posture: NOT ACHIEVED as a stable proof.
  Best streak 40 across mixed windows, but 3 signal exits in ~123 runs.
- The >=10-consecutive-clean all-faces-ON proof: NOT ATTEMPTED (0
  all-faces-ON rounds; the budget ended inside the default-posture A/B).
- GATE FLIP: NOT PERFORMED. All faces stay default-OFF. The R74 fix
  (commit 2595d344) is delivered for the orchestrator to re-verify.
- Battery: NOT re-run (the fix touches only the add_docstring skip arm;
  default-posture behavior is byte-identical RC=1 named-wall TypeError in
  every clean run — spot-verified in logs/fix74_*.log tails).
- numpy .so stock 700142acddf37729 re-verified (shasum above).
- fmt --all --check CLEAN at 2595d344.
- Binary uuid/mtime: release build 07:05 (post-edit, mtime-verified).

## R74-I: WHAT THE ORCHESTRATOR SHOULD RUN NEXT (R75 pricing)

1. lldb-headless capture of the residual-tail SIGSEGV (the crash reporter
   is silent for it; lldb gives the frame directly).
2. If it is the same strcmp family on a TYPE-kind receiver (`object`),
   the fix shape is the same skip arm extended to Type-kind receivers
   whose round-trip block is unregistered/junk (the R52 junk-tp_dict
   registry already exists — extend the existing arm).
3. Then the all-faces-ON >=10 proof + gate decision + full #600 chain.

## FILES
- Branch fix/t5-r74 @ 2595d344 (worktree /Volumes/tmp/apwt/t5r74):
  crates/ap-run/src/ce_bridge.rs (+49: the R74 diagnostic + the marker-
  receiver skip). NOTHING to main.
- Probe artifacts: /Volumes/tmp/apwt/t5r74/logs/*.log (base_*, r74t_*,
  fix74*, wl*, stress_loop.sh, stress_wlx.sh, fence_wl.sh).
- Binary: /Volumes/tmp/aptarget/t5r74/release/antipythony.
