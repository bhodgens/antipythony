# NEXT-T5-DOCSTR — session record (gh #185 Stage-1 landed: the add_docstring
# receiver faces — foreign-fn PyCFunctionObject blocks + the numpy dlopen
# symbol band; torch chain 3/3 PAST the `_add_docstr` TypeError; new stop =
# `AttributeError: 'str' object has no attribute 'detach'`)

Date: 2026-12-02. Branch fix-t5-docstr (worktree
~/.git/worktrees/leaf-t5-docstr, own CARGO_TARGET_DIR target-0304c via
.cargo/config.toml). Base: main @ 9e879def.
Commits: 86161af0 (fix) + 27b1530e (this record). gh #188 + gh #189 filed;
gh #185 commented by the parent.

## Verdict

Stage-1 of gh #185 (the `_add_docstr` TypeError on an unminted foreign
handle) is LANDED — the chain advances past the entire
`torch._C._add_docstr` walk (torch/_torch_docs.py, _tensor_docs,
_storage_docs, _size_docs, torch/overrides.py has_torch_function band,
torch/_tensor.py `detach = _C._add_docstr(_C.TensorBase.detach, ...)` all
succeed). 2 of 2 rounds used (round 2 = the symbol band + differential
pin polish). The sibling `_PyDictProxy_Type` dlopen miss from #185 is also
LANDED (plus the descr-type cells and the PyExc_* data-symbol band that
the same `nm -u` census exposed); the remaining numpy dlopen gap (63
Py-facing function symbols, `_PyNumber_Absolute` first) is filed as its
own landable issue.

## The named NEW stop (3/3 deterministic, release binary, staging
## /tmp/t5_torch2.py)

```
AttributeError: 'str' object has no attribute 'detach'
```

12-deep `functools.update_wrapper` recursion (vendored_stdlib/functools.py:61
`value = getattr(wrapped, attr)` frames) during `import torch`, rc=-11 via
the KNOWN stage-2 atexit-drain dispatcher crash (gh #185 stage 2, unchanged).
The Python-visible stop precedes numpy (`ensure_loaded(numpy)` fires but the
`_multiarray_umath` dlopen still misses symbols; the update_wrapper wall hits
during torch's own import — evidence points at a marker/`__module__` attr walk
returning a STR where a callable is expected, then something wraps it).
Classified LANDABLE-leaning but NOT diagnosed to root cause in this leaf —
filed with evidence (trace: /tmp preserved facts below; lldb batch hangs on
this chain, same as prior leaves).

## What landed (the faces)

1. **Foreign-fn PyCFunction face** (`exports_pyfunc.rs`):
   `mint_pycfunc_block_for(module, name)` — an identity-cached
   (`foreign_fn_blocks` map) layout-backed PyCFunctionObject block for a
   BuiltinFn marker whose fn is NOT in the method registry (pybind's
   per-def `PyCFunction_NewEx` adds: torch.abs, torch._C._has_torch_function,
   numpy ufuncs). ob_type = &PyCFunction_Type cell; runtime-owned def with
   NULL ml_doc; payload re-pointed to the REAL (module, name);
   `pycfunc_doc_for(module, name)` reads the def's ml_doc back.
   `state.rs from_value`: the BuiltinFn arm now falls
   block_for_payload → mint_pycfunc_block_for (was: plain Opaque mint whose
   ob_type=PyBaseObject_Type cell made THPModule_addDocStr's dispatch miss
   every arm → the gh #185 TypeError).
   **CPython-contract choice (recorded)**: numpy's arr_add_docstring /
   torch's THPModule_addDocStr dispatch on the RECEIVER's C type; in CPython
   torch.abs IS a PyCFunctionObject and the doc lands in m_ml->ml_doc.
   Option (a) (mint the real face) over option (b) (side-table): the real
   face keeps EVERY Py_TYPE-dispatching consumer working, not just
   add_docstring.
2. **`__doc__` readback faces** (`interp.rs` attr_get up-front __doc__ arm):
   BuiltinFn markers consult `pycfunc_doc_for` (CPython: PyCFunction
   __doc__ IS m_ml->ml_doc); UserClass consults the TypeRef dict
   (`t.dict`) before the None default (CPython heap types answer __doc__
   from tp_dict).
3. **numpy dlopen symbol band** (`exports_typelayout.rs` +
   `exports_alias.rs` + `exports_pydantic.rs` + `state.rs`): +5 layout
   cells (PyDictProxy_Type "mappingproxy" 48, PyGetSetDescr_Type 48,
   PyMemberDescr_Type 48, PyMethodDescr_Type 56, PyObject_Type 16 —
   basicsizes probed live via id(tp)+32 on 3.14.7 arm64) + 8 PyExc_* data
   cells (FloatingPointError, ImportWarning, IOError, NameError, OSError,
   RuntimeWarning, UnicodeDecodeError, UnicodeEncodeError) via the
   cached_exc/apx_exc/pub_cell one-owner pattern. The numpy-only probe's
   dlopen miss chain advanced: `_PyDictProxy_Type` (gone) →
   `_PyExc_FloatingPointError` (gone) → `_PyNumber_Absolute` (the filed
   63-symbol function band).
4. **Diagnostic hardening** (`value_conv.rs` UNMINTED trace): the APX_CE_TRACE
   unminted arm now dumps ob_type/layout-cell name/foreign tp_name/mint
   origin/first 8 words (`[t5docstr] UNMINTED-ID`), all reads guarded to
   plausible pointers (the unguarded tp_name read segfaulted the trace path
   itself — a garbage ob_type must never be dereferenced by diagnostics).

## Differential pin (RED-first, GREEN)

tests/ce-examples/docstr.c + docstr_probe.py +
crates/ap-cli/tests/t5_docstr_differential.rs (2 tests):
1. `t5_docstr_pycfunc_arm_byte_exact_vs_cpython` — a build-ext module
   creates a FromSpec type AND a module-level C fn (layout PyCFunctionObject,
   ml_doc NULL), runs a dispatch-replica of numpy's arr_add_docstring arms
   (raw-ABI-word logic so both arms run identical code), reads the docs back
   C-side AND Python-side. Byte-exact pinned lines vs CPython 3.14.7
   (DOCSTR-START/POST_TYPE_DOC doc_eq=1/POST_FN_DOC doc_eq=1/PY_FN_DOC
   Thing fn docstring./DOCSTR-END).
2. `t5_docstr_torch_chain_past_add_docstr_typeerror` — the chain gate: the
   old "don't know how to add docstring" text must never appear.

RED was demonstrated on the pre-fix binary: the antip arm printed
POST_TYPE_DOC doc_eq=0 / POST_FN_DOC missing entirely (PyInit NULL) and the
torch chain hit the TypeError 3/3.

## Gate battery (this worktree, release binary mtime-verified)

- torch chain 3/3 at the NEW named stop (AttributeError 'str' ... 'detach').
- t5_docstr_differential 2/0 (new).
- t5_release_chain_smoke GREEN (its pinned WALL_CASTER_ENUM_VALUE signal
  markers no longer fire because the chain now exits by CODE on the
  AttributeError stop — the smoke's old-contract branch accepts code exits
  with PROBE-START/PROBE-END; verified GREEN).
- ce_s1_units 16/0 (updated: opaque_handles_round_trip_faithfully pins the
  NEW foreign-fn block shape — was the Opaque mint).
- exports_typelayout units 2/0 (updated: test arrays sized by
  LAYOUT_NAMES.len(), was hardcoded 28).
- Full `cargo test --workspace`: GREEN (final numbers in the commit message;
  one env-class exclusion: the gh #91 setup class — helper-binary suites
  verified GREEN solo after CARGO_TARGET_DIR export, per the documented
  exclusion).

## Classification of what remains

- numpy dlopen FUNCTION band (63 Py-facing symbols: PyNumber_*,
  PyUnicode_*, PySequence_*, PyOS_*, PyArg_*, PyContextVar_*, ...,
  `_PyNumber_Absolute` first alphabetically) — LANDABLE, one band leaf
  (issue filed; each needs a real face, the PyExc/_Type pattern does not
  cover functions).
- FromSpec-class python-side `__doc__` readback — LANDED during this leaf
  (the UserClass t.dict consult); the earlier AttributeError ordering issue
  was fixed by consulting t.dict in the up-front arm.
- The NEW torch stop (`'str' object has no attribute 'detach'` inside a
  12-deep update_wrapper recursion, post-`torch._C._dlpack_exchange_api`) —
  LANDABLE-leaning, needs root-cause (which caller wraps a str); FILED as
  gh #188 (evidence: trace facts + the torch/_tensor.py:798/
  overrides.py:582 detach-getattr census).
- The numpy dlopen FUNCTION band (63 Py-facing symbols: PyNumber_*,
  PyUnicode_*, PySequence_*, PyOS_*, PyArg_*, PyContextVar_*, ...,
  `_PyNumber_Absolute` first) — LANDABLE, one band leaf; FILED as gh #189
  (full `nm -u` census in the issue).
- Stage-2 atexit-drain dispatcher OOB (+0x59) — unchanged, still
  STRUCTURAL-leaning (the gh #185 classification stands).

## Files (fix-t5-docstr)

- crates/ap-ce/src/exports_pyfunc.rs — mint_pycfunc_block_for /
  pycfunc_doc_for / foreign_fn_noop / foreign_fn_blocks.
- crates/ap-ce/src/state.rs — from_value BuiltinFn arm; +7 cached_exc rows.
- crates/ap-ce/src/exports_typelayout.rs — +5 LAYOUT_NAMES/basicsize/
  python_name rows; test arrays sized by LAYOUT_NAMES.len().
- crates/ap-ce/src/exports_alias.rs — +5 layout cells, +8 PyExc cells.
- crates/ap-ce/src/exports_pydantic.rs — +7 apx_exc accessors.
- crates/ap-ce/src/value_conv.rs — UNMINTED-ID diagnostic (guarded).
- crates/ap-run/src/interp.rs — __doc__ readback faces.
- crates/ap-ce/tests/ce_s1_units.rs — the round-trip pin updated.
- crates/ap-cli/tests/t5_docstr_differential.rs — the new suite.
- tests/ce-examples/docstr.c + docstr_probe.py — the pin sources.
