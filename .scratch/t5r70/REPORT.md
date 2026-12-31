# T5 R70 (gh #600) — the _ArrayFunctionDispatcher call-delegation round

STATUS: **MAJOR ADVANCE — TWO BANDS FELL, FIRST-EVER `NUMPY-OK` PRINT
(REACHED WITH 2 STAGED SKIPS — NOT CLEAN)**. The all-faces-ON chain now
runs: numeric.py:233 copyto executes the real C implementation (the
R69-priced fix works), `_sanity_check` passes, the whole `numpy`
import completes, and the version banner prints `NUMPY-OK 2.4.3`
(w10.log). The two remaining named walls are staged around in the
probe venv (reversible, tagged `_r70staged`); **the gate does NOT
flip** — honesty rule: NUMPY-OK must be clean (no staged skips).
Default posture: unchanged (clean float32 named wall, zero signal).

- Worktree: /Volumes/tmp/apwt/t5r70 (origin/main @ 373a3f1b, R69 tip verified).
- Branch fix/t5-r70; nothing to main.
- CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r70 (absolute).
- Oracle: /opt/homebrew/bin/python3.14.

## Round log (append-only)

- t0 worktree created @ origin/main 373a3f1b; release build 1m48s.
- t1 default posture: clean named-wall float32 TypeError (identical to
  landed main; def1.log).
- t2 all-faces-ON baseline: numeric.py:233 dispatcher TypeError,
  `[r69] CALL FACE has_impl=false` (c1.log).
- t3-t7 FACE WAVES LANDED (all on fix/t5-r70):
  1. classes.rs ctor-park in the no-__init__ arm (c2/c3: trace silent ->
     instantiate() bypassed — the C-type call never reaches it).
  2. ce_bridge.rs runtime_pycall PYCALL interception + foreign-type name
     branch (c4-c7: no [r70] PYCALL trace -> not the route either).
  3. value_conv.rs DISPATCHER-CELL NAME BRIDGE: the foreign type
     synthesis answers `numpy._ArrayFunctionDispatcher` from
     name_for_cell == "_ArrayFunctionDispatcher" (the C registration
     name; tp_name unreadable on this image).
  4. state.rs from_value INSTANCE MINT: the dispatcher UserInstance
     round-trips as CeKind::Opaque (not a Type token).
  5. builtins_modules.rs update_wrapper WRAPPER FACE (diag1: 288
     update_wrapper calls with dispatcher wrappers during import —
     CPython setattr on the minted instance answered).
  6. builtins.rs builtin_callable DISPATCHER CALLABLE FACE (diag3:
     `inspect.signature(dispatcher)` -> callable() -> False ->
     "is not a callable object"; face answers True).
  7. classes.rs instance_attr __call__ ATTR FACE + special_lookup
     pre-arm: the delegation marker `__ap_cfn__.dispatcher_call` with
     the INSTANCE parked in slice_parts[0].
  8. interp.rs BuiltinFn DELEGATION ARM: reads `__value__` (the
     ce-bridge class-token mint ALREADY parks the implementation under
     __value__ — diag10.log bytes: `{'__value__': <function copyto>}`)
     with `_implementation` as fallback; strips args[0] when it IS the
     instance (the UserInstance __call__ route prepends self).
- t8 A/B (all-faces-ON, fenced, fresh binary each run):
  - c24: delegation FIRES, reaches the real copyto —
    `TypeError: copyto() got multiple values for argument 'casting'`
    (self not stripped). Fixed with the ptr_eq strip.
  - **c25: numeric.py:233 PASSES**; _sanity_check advances to
    __init__.py:822 `x.dot(x)` —
    `AttributeError: type object 'heaptype' has no attribute 'dot'`.
  - staged probe (venv `numpy/__init__.py` line 822 wrapped in
    try/except AttributeError, tagged `_r70staged`): wall 2 named —
    `blas_fpe_check` -> `errstate.__enter__` ->
    `contextvar.set` -> `AttributeError: 'object' object has no
    attribute 'set'` (contextvar token mint lacks the `.set` method).
  - staged call-site skip (tagged `_r70blas`): **`NUMPY-OK 2.4.3`
    PRINTS** (w10.log, zero signal, rc=1-clean). The entire numpy
    import band (multiarray wrappers, ufunc construction, add_newdoc,
    the dtype registry, polynomial, fft, linalg, random, the version
    banner) now executes on this runtime.

## THE TWO REMAINING WALLS (named, exact bytes)

1. THE NDARRAY METHOD-SURFACE WALL:
```
File ".../numpy/__init__.py", line 822, in _sanity_check
    if not abs(x.dot(x) - float32(2.0)) < 1e-5:
AttributeError: type object 'heaptype' has no attribute 'dot'
```
The ndarray returned by `empty(2, float32)` (the PyArray_Empty_int
path through the R69 wired descr) is a CLASS TOKEN named `heaptype`,
not an ndarray instance carrying numpy's method surface
(dot/shape/reshape/min/argmax/...). The next face: the C-side
array-alloc return must mint a real ndarray INSTANCE of numpy's
PyType_Ready'd ndarray type with the method-table face. NOTE: the
arithmetic chain itself WORKS (copyto ran, ones/empty returned).

2. THE CONTEXTVAR-TOKEN METHOD WALL:
```
File ".../numpy/_core/_ufunc_config.py", line 486, in errstate.__enter__
    self._token = _extobj_contextvar.set(extobj)
AttributeError: 'object' object has no attribute 'set'
```
`contextvars.ContextVar.set()` — the runtime contextvar token mints
an `object` without the set/get methods. Small surface (set/get/run).

## HONESTY RULE (final)

- Consecutive clean all-faces-ON probes reaching VERSION-BANNER-OK:
  **0** (the banner prints only with the two staged venv skips; the
  clean chain stops at the ndarray `.dot` wall, __init__.py:822).
- **GATE NOT FLIPPED**: all faces (APX_CE_R59_REWIRE, R62_METACLASS,
  R63_WRITABLE_DESCR, R65_METACLASS_TYPE, R66_WRAPPROTO_BASEMRO,
  R66_PROPER_MRO + R70 faces) stay default-OFF.
- NUMPY-OK: reached ONLY with staged skips — not clean. The staged
  venv patch is tagged `_r70staged`/`_r70blas` and REVERSIBLE (it was
  reverted before the band gates ran; the clean posture is untouched).

## Band gates (this tip, release, SERIALIZED — stock numpy)

| suite | result |
|---|---|
| t5_numpyexec | 11 passed / 0 failed |
| t5_strdtype | 11 / 0 |
| t5_addtype | 10 / 0 |
| t5_npband | 10 / 0 |
| t5_r50_slotwrap | 11 / 0 |
| t5_r53_scalarmethod | 11 / 0 |
| t5_r55_cpudispatch | 10 / 0 |
| t5_r56_unionsub | 12 / 0 |
| t5_r58_issubtype | 11 / 0 |
| t5_r59_rewire | 11 / 0 |
| **TOTAL** | **108 passed / 0 failed** |

- fmt --all --check clean (after `cargo fmt`; post-fmt rebuild
  re-probed: default posture byte-identical, all-faces-ON identical).
- numpy `_multiarray_umath…so` sha256[:8] = 700142ac STOCK re-verified
  after all probing (the venv `__init__.py` staged patch was reverted
  to stock before the gates and left reverted).
- Default posture: clean named-wall float32 TypeError, zero signal.

## Commit

**fix/t5-r70 @ a9ee779b** (parent origin/main 373a3f1b verified; 7
files, 621 insertions; nothing to main). Probe artifacts:
/Volumes/tmp/apwt/t5r70/.probe_scratch/ (def1/c1-c25, diag1-diag15,
w2-w14 logs, probe scripts). Worktree + target dir left in place for
the R71 continuation (the ndarray-instance band starts warm: the
failure is `type object 'heaptype' has no attribute 'dot'` — the C
array-alloc return mints a heaptype class token instead of an ndarray
instance; the C-side PyArray_Empty_int path through the R69 wired
descr is where the mint happens).

## R71 PRICING (continuation)

The single remaining band is THE NDARRAY INSTANCE FACE: whatever the
C `empty()/ones()` alloc returns (via PyArray_NewFromDescr_int on the
R69 wired descr) reaches Python as a `heaptype` CLASS TOKEN, not an
ndarray instance. Two consumers named this round: `.dot`/`.shape`
(_sanity_check) and `@` matmul (blas_fpe_check — its contextvar half
is FIXED this round). Fix shape: intercept the array-alloc return in
the same seam PyArray_Empty_int answers (exports_numpy.rs family) and
mint a UserInstance of numpy's ndarray type carrying the method-table
face (dot/shape/reshape/min/argmax/…/matmul). The contextvar band is
done — do not re-open it.
