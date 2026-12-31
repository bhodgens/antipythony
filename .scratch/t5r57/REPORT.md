# T5 R57 — the _umath_linalg C-extension bootstrap wall (gh #600)

- Branch: fix/t5-r57 (base c65f47d9 = origin/main tip)
- Worktree: /Volumes/tmp/apwt/t5r57, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r57
- Wall: 3h budget; spent ~3h (23:59)
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7) — probe harness prints the reference version contract; all probes fenced.

## Verdict

**ASSIGNED STOP BROKEN; probe advanced TWO named stops; NOT NUMPY-OK.**

- OLD stop (assigned): numpy/linalg/_linalg.py:81 `from numpy.linalg import _umath_linalg` -> `ImportError: numpy._core.multiarray failed to import` — GONE.
- Stop 1 (passed): _scimath_impl.py:29 `nx.log(2.0)` — cleared by the R57 ufunc instance-call face.
- NEW NAMED STOP: numpy/__init__.py:821 _sanity_check -> `ones(2, dtype=float32)` -> `TypeError: Cannot interpret '<class '__main__.numpy.float32'>' as a data type` (numeric.py:232 `empty(shape, dtype, ...)`).

## Diagnosis (the assigned question: does dlopen happen? where does the check fail?)

**dlopen HAPPENS and succeeds.** The trace chain (`APX_CE_TRACE=1 AP_IMPORT_TRACE=1`):

1. `import numpy.linalg._linalg` -> `from numpy.linalg import _umath_linalg` -> Found::Extension -> `dlopen_and_run_pyinit(_umath_linalg.cpython-314-darwin.so)` -> dlopen OK -> `PyInit__umath_linalg` returns the CPython-layout PyModuleDef -> multi-phase create + Py_mod_exec runs.
2. INSIDE the exec slot, numpy's generated `_import_array()` runs:
   - `PyImport_ImportModule("numpy._core._multiarray_umath")` -> **OK** (traced `[r57] ... ok=true val=true`; sys.modules hit from the earlier numpy._core import — the gh #444 create-slot anchor was NOT needed for this arm).
   - `PyObject_GetAttrString(m, "_ARRAY_API")` -> resolves, but the RETURNED OBJECT fails the consumer's inline type check.
3. **THE FAILING CHECK** (otool disasm of _umath_linalg, `_convert_from_any`/`_import_array` @0x13730): `ldr x8,[x20,#8]; cmp x8,_PyCapsule_Type; b.eq` — the fetched `_ARRAY_API` object's ob_type word must BE the C-level `PyCapsule_Type` layout cell. Our attr walk answers the to_value MINT of the capsule (an Opaque "PyCapsule" Python Value); converting back via from_value yields a plain CeObject whose ob_type is the CeKind kind-cell word, NOT the PyCapsule_Type cell -> `_ARRAY_API is not PyCapsule object` -> RuntimeError -> exec rc!=0 -> `numpy._core.multiarray failed to import`.

Producer ground truth (disasm of _multiarray_umath exec @0x13cb04): `PyCapsule_New(PyArray_API_table_ptr, NULL /*name*/, NULL /*dtor*/)` then `PyDict_SetItemString(mod_dict, "_ARRAY_API", capsule)` (and `_UFUNC_API` @0x13cb74). The capsule IS stored in the ce registry ns (the to_value clone carries `<ptr>`/`<name>` attrs) but the clone loses the BLOCK identity.

## Fix (branch fix/t5-r57, two faces)

**FACE 1 — the C-API capsule identity round-trip** (crates/ap-ce/src/exports_objproto.rs, `get_attr_impl`): the `_ARRAY_API`/`_UFUNC_API` fetch on a multiarray_umath module receiver is answered from the LIVE ce registry ns (`module_payload_any_by_name`, new pub helper in exports_pyfunc.rs) by minting a FRESH CPython-layout PyCapsule BLOCK (`mint_pycapsule_block_pub`, exports_capsule.rs) carrying the SAME table pointer from the registry row's `<ptr>` attr and a NULL name — byte-matching the producer's `PyCapsule_New(table, NULL, NULL)`. The block's ob_type IS the PyCapsule_Type cell, so the inline compare passes and `PyCapsule_GetPointer` returns the real API-table pointer. Probe-before-deref; two names only; a registry miss keeps the normal walk (honest errors preserved).

**FACE 2 — the ufunc instance call** (crates/ap-run/src/interp.rs, `call_value_inner_impl` Opaque arm): the new stop after face 1 was `_scimath_impl.py:29 nx.log(2.0)` — the R46 ufunc instance token `<apx.instance of numpy.ufunc at 0x…>` had NO call arm (CPython calls ufuncs through PyUFunc_Type tp_call). Added the R57 UFUNC INSTANCE CALL face: scalar-unary ops (log/log10/log2/exp/expm1/log1p/sqrt/cbrt/trig/inverse-trig/hyperbolic/floor/ceil/rint/trunc/negative/abs) via f64; scalar-binary (add/sub/mul/div/floor_divide/mod/power) via ap_obj::ops::binop. The ufunc NAME is identity-derived: parked `<ufunc_name>` attr first, else scan the `_multiarray_umath` module ns for the row whose Opaque token name matches (the singleton IS the module row). Env kill-switch `APX_CE_R57_UFUNC_CALL_OFF`. BuiltinFn-kind markers only; no TypeRef synthesis; probe-before-deref.

**Route decision: REAL .so load.** No ce-shim module needed — the bootstrap wall was one conversion face (capsule identity), not a missing module surface. The dlopen+PyInit+multi-phase-exec machinery from gh #444 works end to end.

## Band gates (all on the fixed tree, release, fresh binary mtime-verified)

| gate | result |
|---|---|
| t5_numpyexec | 11/0 PASS |
| t5_strdtype | 11/0 PASS |
| t5_addtype | 10/0 PASS |
| t5_npband | 10/0 PASS |
| R50 slotwrap | 11/11 PASS |
| R53 scalarmethod | 11/11 PASS |
| R55 cpudispatch | 10/10 PASS |
| R56 unionsub | 12/12 PASS |
| t5_release_chain_smoke | 9/9 PASS |
| cargo fmt --all --check | clean |

(numpy .so stock: untouched — the fix is entirely engine-side; no vendored/wheel file modified. Zero signal exits across all gate runs and probes.)

## The new wall, priced for R58

`_convert_from_any` (@0x101654 in _multiarray_umath): to coerce `dtype=float32` it walks
`ob_type@0x8` -> `_PyType_IsSubtype(ob_type, image+0x301510)` (the scalar-class cell:
PyLongArrType family) -> `PyArray_DescrFromTypeObject`. Our interned `numpy.float32`
class token's type identity does not subtype the C cell (the Type token's ob_type is
the PyType_Type cell — the same identity gap face 1 closed for capsules, one level up:
CLASS identity instead of capsule identity). The t5-scalar registry already answers the
zero-arg class-call face (dtypemeta_class_block + singleton descr @0x3A8); R58 needs
that registry consulted on the SUBTYPE-CHECK path (a `PyType_IsSubtype` face for the
interned scalar classes against the image cells) — mechanism priced, one face.

## Files touched

- crates/ap-ce/src/exports_objproto.rs — face 1 (capsule identity) + instrumentation traces
- crates/ap-ce/src/exports_pyfunc.rs — `module_payload_any_by_name` pub helper
- crates/ap-ce/src/exports_capsule.rs — `mint_pycapsule_block_pub` export + IsValid traces
- crates/ap-ce/src/exports_t5r4.rs — PyImport_ImportModule trace (diagnosis instrumentation, APX_CE_TRACE-gated)
- crates/ap-ce/src/exports_dlopen.rs — create-slot self-import anchor (kept; trace-visible)
- crates/ap-run/src/ce_bridge.rs — finish_module capsule-row re-answer (kept; harmless)
- crates/ap-run/src/ce_objproto.rs — walk-miss diagnosis trace
- crates/ap-run/src/interp.rs — face 2 (ufunc instance call)

All traces are APX_CE_TRACE-gated (no unconditional eprintln in per-call paths).

- Commit: 83116ec1 on fix/t5-r57 (fmt-clean, [unsafe-ok:] tagged). Nothing pushed to main (leaf contract: orchestrator cherry-picks).
- Final probe state re-verified on the committed tree (fresh build, mtime > newest source edit).
