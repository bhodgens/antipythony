# NEXT-T5-R10 — issue #54: the native `_datetime` band + the error_already_set
# convention gap; the torch chain advances PAST both named stops

Leaf `fix-t5-r10` (worktree `~/.git/worktrees/leaf-t5-r10`, base main @
9bb3989d). Commits: `a0671d66` (FromSpec token + convention pins),
`04a02721` (PyCMethod_New face), `2e9e8bdb` (the _datetime band).

## Survey findings (first-hand probes)

1. **What the torch chain touches on `_datetime`**: the star-import surface
   only — date/datetime/time/timedelta/timezone/tzinfo construction,
   timedelta arithmetic, `date.fromisoformat`, `timezone.utc` identity,
   `MINYEAR`/`MAXYEAR`/`UTC`. No eager torch/__init__ consumer beyond the
   import (datetime users live in torch.distributed/onnx — lazy). CPython
   3.14.7 `_datetime` exports exactly 10 public names + the `datetime_CAPI`
   PyCapsule (no `__file__`; BuiltinImporter).
2. **The error_already_set convention gap is TWO concrete faces**, not one:
   (a) `PyType_FromSpec` returned the spec-table INDEX as `PyObject*` — the
   first registration (pybind's function_record type) is index 0, which
   CPython-ABI callers read as NULL → pybind threw error_already_set with
   NO pending indicator → the issue-#54 RuntimeError inside initTorchFunctions
   (lldb: `error_fetch_and_normalize ctor ← function_record_PyObject_New ←
   initialize_generic ← initTorchFunctions ← THPVariable_initModule ←
   initModule ← dlopen_and_run_pyinit`, rc=1 3/3). (b) `PyCMethod_New`
   unconditionally returned NULL — and 3.14's methodobject.h MACRO expands
   `PyCFunction_NewEx(ML,SELF,MOD)` to `PyCMethod_New((ML),(SELF),(MOD),NULL)`,
   so EVERY wheel-compiled PyCFunction_NewEx lands there.
   Our `PyErr_Fetch` no-pending path was ALREADY CPython-exact
   ((NULL,NULL,NULL), no fabrication) — pinned, not changed.

## Landed

1. `exports_alias.rs` `PyType_FromSpec`: the registration stays with the
   shim's spec-walker (`apx_PyType_FromSpec` — header-macro consumers keep
   the long-index contract, build-ext suites untouched), but the
   flat-namespace face returns a `CeKind::Type` token handle over the spec
   index; NULL only on failure WITH indicator (apx_type_register already
   err_sets SystemError).
2. `exports_pydantic.rs` `PyCMethod_New`: the NULL-`type_` arm reads the
   PyMethodDef triple and registers the fn in the method registry under a
   synthetic `__pycmethod__` module (the dotted find_method dispatch route),
   minting the `CeKind::CFunction` token handle. NULL only on NULL def /
   NULL ml_meth / the recorded S2 Def-class arm, each with indicator.
3. `importer.rs` `_datetime` band: exec `_pydatetime.py` INTO a `_datetime`
   module (the collections.abc-arm pattern), `_pydatetime` pre-inserted into
   sys.modules so both faces share the minted classes. SHAPE DECISION
   (leaf contract): ap-obj has NO datetime Value machinery (no Datetime
   ObjKind/primitive — surveyed), so the ctypes_mod.rs-style real C face is
   not supportable in this band; the pure-Python fallback exec is the
   CPython-shape the runtime can back. Identity-stable:
   `datetime.date is _datetime.date is _pydatetime.date` (CPython's own
   ImportError fallback has the same property when _datetime is absent).
4. RED-first pins `ce_t5r10_units.rs` (5 tests): FromSpec non-NULL on
   success / NULL only with indicator / distinct tokens per registration /
   Fetch-no-pending stores NULL and fabricates nothing / Fetch consumes a
   pending error. The two FromSpec pins were RED pre-fix.

## THE GATE

- OLD stop (R8b/#54): `RuntimeError: Internal error: pybind11::error_already_set
  called while Python error indicator not set` (rc=1, 3/3).
- R10 advance: PAST both — the chain now runs to a NEW stop,
  **rc=-11 SIGSEGV, 3/3 deterministic**: pybind
  `cpp_function::initialize_generic +3488` EXC_BAD_ACCESS (code=1,
  address=0x18) reading/writing CPython `PyCFunctionObject` fields
  (m_ml@0x18/m_self@0x20 region — the `PyCFunction_GET_SELF` overload-chain
  walk) off our `CeKind::CFunction` token handle, whose layout is the
  CeObject token shape, not the 56-byte PyCFunctionObject block.
- **NEXT BAND (priced)**: a layout-backed PyCFunctionObject face — the
  exports_typelayout pattern (the token IS a real PyCFunctionObject-layout
  block: ob_refcnt@0/ob_type@8→populated _PyCFunction_Type/m_ml@0x18/
  m_self@0x20 honest). Filed: gh issue for the R10 chain stop.

## Verification

- `cargo test -p ap-ce`: 17 suites, **114 passed / 0 failed** (incl. the
  RED→GREEN ce_t5r10_units 5/5).
- `cargo test -p ap-run`: **266 passed / 0 failed**;
  `tier_seam_differential` 3/3 standalone (no preflight refusal this run).
- Prior-band differentials byte-exact: `t5_ctypes_differential` 7/0,
  `tier_mode_differential` 3/0, `build_ext_gate` 5/0 (the apx_PyType_FromSpec
  long-index contract preserved).
- `_datetime` surface differential vs CPython 3.14.7: 11-line probe
  (construction, reprs, fromisoformat, +, -, UTC identity, strftime,
  weekday) BYTE-IDENTICAL.
- Torch chain: rc=-11 3/3 at the new named stop (release binary mtime
  verified before every run; the _datetime stop no longer appears in the
  chain — the star-import never runs because _C's init moves first, but the
  module face is now correct for any chain ordering).

## Files

- `crates/ap-ce/src/exports_alias.rs` (FromSpec token face)
- `crates/ap-ce/src/exports_pydantic.rs` (PyCMethod_New face)
- `crates/ap-run/src/importer.rs` (the _datetime band)
- `crates/ap-ce/tests/ce_t5r10_units.rs` (the 5 pins)
