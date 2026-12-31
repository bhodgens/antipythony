# C-extension bridge findings — verification at HEAD 0df50997

Worktree: `/Users/caimlas/.git/worktrees/bughunt-20261201-two-weeks/ce` (detached at
`0df50997acb950cb95d60d767448a843e49d38c4`, clean).
Input report: `.hermes/audits/2026-12-01-failed-agent-ce-report.md` (audited `fc9ca571`).
All statuses are source reads at `0df50997`. Read-only; no build/test/cargo run.

CE-02 and CE-03 are ALREADY FIXED by `776d47f8` (commit title: "parent-verified HIGHs -
CE-02/CE-03 bridge ABI ..."; body: "CE-04 (tp_new alloc pun) is NOT fixed here") and are
not drafted below.

---

## CE-01 OPEN

- HEAD: `crates/ap-ce/src/exports_pyfunc.rs:436-446` (mint `mint_layout_str`), `:416-418`.
- Evidence: `let ce = raw.add(PYASCII_HEAD_BYTES + data_bytes) as *mut CeObject; std::ptr::write(ce, CeObject{...})` — `PYASCII_HEAD_BYTES=0x28` (`:308`), `data_bytes = s.len()+1`, base align 8, no rounding; offset ≡ 46 mod 8 for `"hello"`.

```markdown
Title: CE-01: string mint writes a CeObject at an unaligned address (UB in mint_layout_str)

## Summary
`mint_layout_str` co-allocates a Rust `CeObject` immediately after a PyASCIIObject
string's UTF-8 data with no alignment rounding, then initializes it with
`std::ptr::write`. `CeObject` (`#[repr(C)]`: `AtomicIsize` + `AtomicU64` + a
`RwLock`-backed `PayloadSlot`) requires 8-byte alignment; the payload lands on an
arbitrary residue. This is undefined behavior on a normal, frequently-used
bridge path (every Python string argument converted by the C bridge).

## Exact site (file:line at 0df50997)
- `crates/ap-ce/src/exports_pyfunc.rs:436` — `let ce = raw.add(PYASCII_HEAD_BYTES + data_bytes) as *mut CeObject;`
- `crates/ap-ce/src/exports_pyfunc.rs:437-446` — `std::ptr::write(ce, CeObject{...})` (aligned store to an unaligned address).
- `crates/ap-ce/src/exports_pyfunc.rs:416-418` — allocation `Layout::from_size_align(total, 8)`, no payload offset rounding.
- `crates/ap-ce/src/exports_pyfunc.rs:308` — `PYASCII_HEAD_BYTES = 0x28`.
- `crates/ap-ce/src/state.rs:184-203` — `CeObject` definition (alignment requirement).

## Trigger / minimal repro
Any caller of `PyUnicode_FromStringAndSize` / `PyUnicode_FromString`
(`crates/ap-ce/src/exports.rs:243-245`) or any Python string argument routed
through `ce_bridge::args_to_handle` -> `state::from_value` -> `mint_layout_str`.
No unusual extension behavior is required; `"hello"` (offset 46, residue 6) and
the empty string (offset 41) both misalign. The UB is the write itself and does
not depend on the currently-uncalled `str_block_ce_object` accessor.

## Evidence
Structural: offset = `40 + utf8_byte_len + 1`, base aligned to 8, no
`Layout::extend`/rounding, `std::ptr::write` (aligned) instead of an unaligned
store. `CeObject` fields require 8-byte alignment. Arithmetic offset for
`"hello"` = 46 (46 mod 8 = 6). Source-confirmed contract violation; no runtime
probe was run (no build/execution in this pass).

## Provenance
`b2656d12` (feat T5 pyfunc band, layout-backed PyCFunctionObject/PyASCIIObject
faces, 2026-11-29) added the minter with this offset; `e00c6f8d` (C-face band
restore, 2026-11-30) restored it; `3b995349` made the payload an `RwLock`
(retaining the misalignment). Verified these commits exist in `git log`.

## Suggested fix
Compute the payload offset with `Layout::extend` (or explicit checked alignment
rounding), store the exact payload offset/length on the block, and use it
consistently in mint/accessors. Do not merely switch to an unaligned write and
then form aligned references to the embedded `RwLock`. Add a source/layout
assertion covering byte lengths across all alignment residues.

## Revisit conditions
Reopen the alignment question if a fenced sanitizer/Miri-compatible unit probe
of `mint_layout_str` for multiple byte lengths is added and passes.
```

Overlap note: this is a concrete UB candidate and is **separately actionable** from
the SIGBUS flakes #87/#96 (layout-sensitive crashes), which are not proven to share this
root cause. Not a duplicate of #87/#96.

---

## CE-02 ALREADY FIXED (776d47f8)

- HEAD: `crates/ap-ce/src/exports_alias.rs:412` — `pub unsafe extern "C" fn PyType_FromSpec(spec: *mut c_void) -> PyObjPtr` (single argument).
- Evidence: the exported symbol now takes ONE argument and reads the slot pointer from the spec's embedded member; `apx_PyType_FromSpec(spec, slots)` is kept as the internal two-arg owner. Fixed in `776d47f8`; no draft.

---

## CE-03 ALREADY FIXED (776d47f8)

- HEAD: `crates/ap-ce/c/apx_shim.c:300-325` — `apx_PyTuple_PackV_va(n, ap)` worker; variadic faces start their own `va_list` and forward it.
- Evidence: the shim comment records "CE-03: the variadic faces used to re-enter apx_PyTuple_PackV(n) forwarding only `n` ... [now] start a va_list and hand it here". Fixed in `776d47f8`; no draft.

---

## CE-04 OPEN

- HEAD: `crates/ap-ce/src/exports_typelayout.rs:401-409` (seed family) and `crates/ap-ce/src/exports_pyfunc.rs:1084-1098` (`heaptype_tp_alloc`).
- Evidence: `seed_heaptype_slot_family` installs `heaptype_tp_alloc` in BOTH `tp_alloc` (+0x130) and `tp_new` (+0x138) (`:403-404`); `heaptype_tp_alloc`'s 2nd param is `nitems: isize` and it multiplies (`basicsize.saturating_mul(n)`, `:1097-1098`), so a non-null args-tuple pointer inflates the item count.

```markdown
Title: CE-04: heaptype tp_new slot reuses allocator pun, reads args-tuple pointer as item count

## Summary
`seed_heaptype_slot_family` installs the SAME function (`heaptype_tp_alloc`) in
both the `tp_alloc` (+0x130) and `tp_new` (+0x138) slots. `heaptype_tp_alloc`
has signature `(type, nitems: isize)` and actively multiplies by `nitems`. When
a C consumer calls its valid three-argument `T->tp_new(T, args_tuple, kwargs)`
(or a type inherits the slot via `PyType_Ready`), the non-null argument-tuple
pointer is interpreted as an allocation item count. The allocator attempts an
enormous allocation; layout failure falls back to a successful small (64-byte)
allocation instead of failing.

## Exact site (file:line at 0df50997)
- `crates/ap-ce/src/exports_typelayout.rs:403-404` — `(0x130, alloc_fn)` and `(0x138, alloc_fn)` (same pointer in tp_alloc and tp_new).
- `crates/ap-ce/src/exports_pyfunc.rs:1084-1086` — `heaptype_tp_alloc(type_cell, nitems: isize)`.
- `crates/ap-ce/src/exports_pyfunc.rs:1097-1100` — `let n = ...; basicsize.saturating_mul(n)`; layout fallback `Layout::from_size_align(64, 8)`.

## Trigger / minimal repro
A type allocated through the exported `PyType_Type.tp_alloc`
(`exports_typelayout.rs:359-370` seeds +0x130/+0x138) receives this slot family.
A native consumer then calls the valid `newfunc(type, args, kwds)`; the second
word (the args tuple pointer) reaches `heaptype_tp_alloc` as `nitems`.

## Evidence
Source: both slots point at the same `alloc_fn`; the function's second parameter
is an integer item count that is multiplied, not a pointer that is ignored.
CPython distinguishes `newfunc(type,args,kwds)` from `allocfunc(type,nitems)`
(object.h). A correctly-typed three-argument wrapper is not used at this seeding
site. Source-confirmed; no runtime probe run.

## Provenance
`cd10d9e2` changed this family from `pytype_type_tp_new` to `heaptype_tp_alloc`
while keeping the signature pun (commit 2026-12-01, gh #87 root-cause band).
Verified the commit exists.

## Suggested fix
Install an exact `heaptype_tp_new` wrapper in `tp_new` and an exact allocfunc in
`tp_alloc`. Give init/free/dealloc their real signatures instead of the
"NULL equals int success" pun. Add a native test that calls the seeded `tp_new`
with a non-null empty tuple, inspecting slot identity before any allocator call.

## Revisit conditions
Reopen if a consumer that calls the seeded `tp_new` with a non-null empty tuple
is exercised and the allocator returns a correctly-sized block (i.e. the pun is
removed).
```

Note: not fixed by `776d47f8` (that commit states so explicitly). Not a duplicate of
#58/#63.

---

## CE-05 OPEN

- HEAD: `crates/ap-ce/src/exports_pyfunc.rs:1084-1111` (`heaptype_tp_alloc`), `crates/ap-ce/src/exports_pydantic.rs:576-657` (`PyType_GenericAlloc`), `crates/ap-ce/src/exports_typelayout.rs:576-590` (`heaptype_alloc_pub`).
- Evidence: (a) `heaptype_tp_alloc` uses `basicsize * max(nitems,1)`, never reads `tp_itemsize`, never sets `ob_size`. (b) `PyType_GenericAlloc(t, _n)` ignores `_n` (`:576`); the heaptype arm calls the parameterless `heaptype_alloc_pub` (always `PYHEAPTYPE_ALLOC_BYTES=0x4A8`, `ob_type=PyType_Type` cell, `exports_typelayout.rs:588`); the foreign-type arm writes the type's metatype (`ot = read(h+8)`), not `t`, at `:637-643`.

```markdown
Title: CE-05: native allocator paths ignore tp_itemsize and requested instance size

## Summary
Two native allocation routes violate the requested instance size:
(a) the seeded slot allocator computes `basicsize * max(nitems,1)`, never reads
the type's `tp_itemsize`, and never initializes `ob_size`, so a variable-sized
type allocating `tp_alloc(T, 1)` with `tp_basicsize=24, tp_itemsize=8` gets 24
bytes where CPython's `_PyObject_VAR_SIZE` requires 32;
(b) the exported `PyType_GenericAlloc` ignores its `_n` argument; for heaptype
blocks it calls a parameterless allocator that always reserves `0x4A8` bytes and
writes `ob_type = PyType_Type`, and its foreign-type arm writes the type's
metatype (not the passed type `t`) at `+8`. A caller that writes its declared
struct/tail can write past the allocation.

## Exact site (file:line at 0df50997)
- (a) `crates/ap-ce/src/exports_pyfunc.rs:1091-1111` — basicsize read, `basicsize.saturating_mul(n)`, `ob_refcnt`/`ob_type` writes; no `tp_itemsize` read, no `ob_size` write.
- (b) `crates/ap-ce/src/exports_pydantic.rs:576` — `PyType_GenericAlloc(t, _n)` (the `_n` is unused).
- (b) `crates/ap-ce/src/exports_pydantic.rs:597-606` — heaptype arm calls `heaptype_alloc_pub()` (parameterless).
- (b) `crates/ap-ce/src/exports_typelayout.rs:576-590` — always `0x4A8` bytes, `ob_type = PyType_Type` cell.
- (b) `crates/ap-ce/src/exports_pydantic.rs:637-643` — writes `ot = read(h+8)` (the metatype), not `t`.

## Trigger / minimal repro
(a) a variable-sized type calls its seeded `tp_alloc(T, 1)` with `tp_basicsize=24,
tp_itemsize=8`; (b) `PyType_GenericAlloc(T, 0)` for a fixed instance larger than
`0x4A8` bytes. The exported `PyType_GenericNew` (`exports_t5r4.rs` ~1888)
forwards into (b); `tests/ce-s1/g10_tp_new.c:45-52` is a direct GenericAlloc
caller (zero-sized spec does not expose the sizing defect).

## Evidence
Source: no `tp_itemsize` (offset-of) read anywhere in the slot allocator; no
`ob_size` initialization; `_n` parameter unused; fixed `0x4A8` block with
`PyType_Type` wiring; foreign arm wires the metatype word. Source-confirmed; no
runtime probe run.

## Provenance
Generalized slot allocator `a56470f8`; the fixed heaptype/foreign fallbacks are
present in the `e00c6f8d` restore; the ordinary GenericAlloc export predates them
(`f056ccb8`). Verified these commits exist.

## Suggested fix
One checked allocation implementation honoring basic size, item size, variable
size, and alignment; set `Py_TYPE(result) = T`; initialize the variable count;
return NULL + MemoryError on impossible sizes. Remove the fallback-small
allocation on layout error. Do not run a payload-writing repro until allocation
size can be checked without an out-of-bounds write.

## Revisit conditions
Reopen once a variable-sized alloc and an oversized fixed alloc return correctly
sized blocks and a caller can write its full declared struct safely.
```

Note: distinct from CE-04 (wrong argument type) and CE-06 (pre-dispatch UB). Not a
duplicate of #63 ("GenericAlloc on an unminted 0-layout type") — this is a sizing/`_n`
correctness defect on registered types.

---

## CE-06 OPEN

- HEAD: `crates/ap-ce/src/exports_pydantic.rs:584-597`.
- Evidence: `match (&*h).payload.borrow()...` at `:585` executes BEFORE `is_heaptype_block(h)` at `:597`; a registered native heaptype block is a native `PyTypeObject`, not a Rust `RwLock<Option<CePayload>>`. Sibling early borrow: `value_conv.rs:125` (`note_transient_payload(..., opaque_payload_addr(h))`) before `is_heaptype_block(h)` at `:136`.

```markdown
Title: CE-06: PyType_GenericAlloc borrows CeObject payload before heaptype-block guard

## Summary
`PyType_GenericAlloc` reads `(&*h).payload.borrow()` before it checks
`is_heaptype_block(h)`. For a type returned by `PyType_FromSpec` (a registered
native heaptype block, i.e. a native PyTypeObject — not a Rust
`RwLock<Option<CePayload>>`), the earlier borrow is a wrong-layout deref; the
later block branch cannot make the preceding borrow safe. The sibling
`to_value` early borrow (`value_conv.rs:125`) has the same shape: it runs before
the heaptype-block check at `:136`, and `opaque_payload_addr` excludes only
spec-associated blocks, not the non-spec heaptype blocks registered by the
PyType_Type tp_new allocator.

## Exact site (file:line at 0df50997)
- `crates/ap-ce/src/exports_pydantic.rs:585` — `match (&*h).payload.borrow().as_ref() { ... }` (before the guard).
- `crates/ap-ce/src/exports_pydantic.rs:597` — `if crate::state::is_heaptype_block(h) { ... }` (the guard, after the borrow).
- `crates/ap-ce/src/value_conv.rs:125` — `note_transient_payload(h as usize, opaque_payload_addr(h));`
- `crates/ap-ce/src/value_conv.rs:136` — `if crate::state::is_heaptype_block(h) { ... }`
- `crates/ap-ce/src/exports_typelayout.rs:539-540,565-566` — non-spec heaptype blocks are registered as heaptype blocks.

## Trigger / minimal repro
`T = PyType_FromSpec(...)` returns a registered native heaptype block; a normal
custom constructor calls `PyType_GenericAlloc(T, 0)`. `PyType_GenericNew` is
another public caller. For the sibling, `PyObject_SetAttrString` on a type
minted by `PyType_Type.tp_alloc` reaches `to_value` -> transient-payload
bookkeeping before the heaptype arm.

## Evidence
Source: the borrow statement precedes the `is_heaptype_block` check by 12 lines
in the same function; the guard cannot retroactively make it safe. The
discriminator also does not exclude non-spec heaptype blocks. Source-confirmed;
no runtime probe run.

## Provenance
The GenericAlloc borrow existed at `f056ccb8`; native heaptype inputs made it
reachable in the restored C-face band (`e00c6f8d`) and the FromSpec block return
(`a56470f8`). Verified these commits exist.

## Suggested fix
Classify exact address ownership/layout before ANY `CeObject` dereference. Use a
single discriminator covering ordinary CeObjects, heaptype blocks, instances,
functions, strings and modules — membership in the broad "minted" registry is
not proof of CeObject layout. Add tests using actual native-layout producers,
not hand-made CeObject type tokens.

## Revisit conditions
Reopen once allocation/setattr on a native heaptype block performs no
wrong-layout borrow (verified by a layout-exact discriminator test).
```

Overlap note: same defect CLASS as the day's MED-5 (`type_name_of`), but these are new
reachable sites on successful allocation/setattr — **separately actionable**; a
`type_name_of`-only fix does not cover them. A concrete UB candidate but **NOT** a
proven root cause of, and not a duplicate of, issues #87/#96 (the layout-sensitive
SIGBUS flakes).

---

## CE-07 OPEN

- HEAD: `crates/ap-ce/src/exports_pydantic.rs:1407-1425` (registration under `__pycmethod__`), `crates/ap-ce/src/value_conv.rs:258-259` (`_idx` discarded), `crates/ap-ce/src/api.rs:263-268` (`find_method` first match), `crates/ap-run/src/ce_bridge.rs:738-746` (self from `module_ns`, `__pycmethod__` has none).
- Evidence: `block_payload(h).map(|(module, name, _idx)| marker_for(&module, &name))` drops `meth_index` and block identity; `find_method` `.find(|m| m.module==module && m.name==name)` returns the FIRST row; `module_ns("__pycmethod__")` returns none, so `self_h = from_value(Value::None)`.

```markdown
Title: CE-07: minted PyCMethod drops m_self; same-named methods dispatch to first row

## Summary
The C layout stores `m_self` correctly, but the Value conversion discards both
block identity and `meth_index`, producing only `__pycmethod__.<name>`. Runtime
dispatch (`find_method`) returns the FIRST registry row with that name, and
`self` is manufactured from a module named `__pycmethod__`, which
`PyCMethod_New` never installs — so the passed `self` becomes `Py_None`. A
callback reading its capsule cannot work; two same-named methods created in
different scopes dispatch to the earlier callback. Conversion back to C also
recovers the first method-registry index, not the original block.

## Exact site (file:line at 0df50997)
- `crates/ap-ce/src/exports_pydantic.rs:1407` — `let module = "__pycmethod__";` and `:1408-1421` register the method row + read `idx` from the registry length.
- `crates/ap-ce/src/exports_pydantic.rs:1425` — `mint_layout_pycfunc(&name, flags, meth, self_, idx)`.
- `crates/ap-ce/src/value_conv.rs:258-259` — `block_payload(h).map(|(module, name, _idx)| marker_for(&module, &name))` (index and identity dropped).
- `crates/ap-ce/src/api.rs:263-268` — `find_method` first-match by `(module, name)`.
- `crates/ap-run/src/ce_bridge.rs:738-746` — `self_v` from `module_ns(module)`; `__pycmethod__` has no module ns, so `Value::None`.

## Trigger / minimal repro
`tests/ce-examples/descfunc.c:72-87` creates a function with a capsule `self`
and invokes `PyObject_Call`. Make the callback read its `self`, or mint two
functions with the same `ml_name` but different callbacks/`self` in different
scopes. The "dispatcher" callbacks there currently ignore `self` and use
distinct names, so the defect is masked.

## Evidence
Source: conversion returns a name-only marker; dispatch is first-match by name;
`self` resolves through a module that `PyCMethod_New` does not create. Contract
violation confirmed by reads; no runtime probe run.

## Provenance
Synthetic `__pycmethod__` registration introduced in the T5 cpp-function band
`60845ff9`; the layout-preserving minter `b2656d12`/`e00c6f8d` preserved the raw
field but not name-based dispatch; `aee02252` routed descriptor calls through it.
Verified these commits exist.

## Suggested fix
Carry a unique function/block identity through Value conversion; dispatch through
that function's live `m_ml`, `m_self`, flags, and module. Retain/release `self`
per the constructor's ownership contract. Pin two equal-named functions in
different scopes and a callback that asserts pointer identity of its non-null
`self`.

## Revisit conditions
Reopen once a capsule-`self` callback observes a non-null, identity-correct
receiver and same-named methods route to their own callbacks.
```

Note: distinct from #75 (descriptor `__name__`/`__func__` face) and #56 (cpp_function
token SEGV); not a duplicate.

---

## CE-08 OPEN

- HEAD: `crates/ap-ce/src/exports_dlopen.rs:238-291` (`module_from_cpython_def`) and `:185-227` (`run_slots_cpython_layout`).
- Evidence: `module_from_cpython_def` reads only `m_name`/`m_doc` (`:247-259`), mints + registers the module (`:272-279`), installs methods (`:283`), runs slots (`:285`); it never reads `m_size` and never inserts a `module_states` entry. The only production insertion is the separate single-phase `api::module_create` (`api.rs:163-178`). `PyModule_GetState` is keyed by handle and returns NULL on a miss (`exports_t5r4.rs:764-769`).

```markdown
Title: CE-08: multiphase module init runs Py_mod_exec without allocating module state

## Summary
For a PEP 489 extension that returns `PyModuleDef_Init(&def)` with positive
`m_size`, the multiphase loader creates the module, registers it, installs
methods, and runs `Py_mod_exec` — but never reads `m_size` and never allocates a
module-state buffer. `PyModule_GetState` is keyed by handle and returns NULL on
a miss. A standard exec callback that initializes
`((State *)PyModule_GetState(m))->field` dereferences NULL. The single-phase
`api::module_create` path DOES allocate state; the multiphase path does not.

## Exact site (file:line at 0df50997)
- `crates/ap-ce/src/exports_dlopen.rs:247-259` — reads only `m_name`/`m_doc`.
- `crates/ap-ce/src/exports_dlopen.rs:272-285` — mint, register, install methods, run slots; no `m_size` read, no state allocation.
- `crates/ap-ce/src/exports_dlopen.rs:214-222` — `Py_mod_exec` slot invoked with the module handle.
- `crates/ap-ce/src/api.rs:163-178` — the ONLY production `module_states` insertion (single-phase).
- `crates/ap-ce/src/exports_t5r4.rs:757-770` — `PyModule_GetState` returns NULL on a registry miss.

## Trigger / minimal repro
A normal `Python.h`-built PEP 489 extension returns `PyModuleDef_Init(&def)` with
`m_size > 0`; its `Py_mod_exec(m)` initializes `PyModule_GetState(m)`. Import
route: `importer.rs:1755-1773` -> `dlopen_and_run_pyinit` ->
`module_from_cpython_def` -> `run_slots_cpython_layout` -> exec -> exported
`PyModule_GetState`.

## Evidence
Source: the multiphase creation reads only name/doc; no `m_size` read, no
`module_states` insertion in `exports_dlopen.rs` (grep shows the only writers are
`api.rs:174`); `PyModule_GetState` returns NULL on miss. The existing wheel-shaped
C fixture sets `m_size = 0` and its exec only toggles a C static
(`exports_dlopen.rs:539-540,594`), so it never exercises this. Source-confirmed;
no runtime probe run.

## Provenance
Multiphase loader `413bcf59` (PyInit-registration face, issue #42),
restored by `e00c6f8d`; the introducing version has the same missing state
allocation. Verified the commits exist.

## Suggested fix
Allocate module state before running `Py_mod_exec` (with allocation-error
handling), share the state-allocation helper with single-phase module creation,
and preserve the exact module handle for method dispatch. Add a real-header
multiphase extension whose exec and callable both read/write nonzero-sized
module state.

## Revisit conditions
Reopen once a nonzero-`m_size` multiphase extension's exec observes a valid
(non-NULL) `PyModule_GetState(m)` pointer.
```

Note: related to #42 (module-state for torch/_C) but distinct — #42 covers the
single-phase `module_create` state allocation, which is present here; this is the
multiphase loader lacking it. Not a duplicate.

---

## CE-09 OPEN

- HEAD: `crates/ap-ce/src/exports_pyfunc.rs:375-405` (`str_block_byte_len`/`str_block_value`), `crates/ap-ce/src/exports.rs:277-286` (`PyUnicode_AsUTF8AndSize`), `crates/ap-ce/src/value_conv.rs:262-263`.
- Evidence: `str_block_byte_len` discovers length with a NUL scan (`:384-388`); `str_block_value` and the AsUTF8AndSize size both use that truncated length; the native header's code-point length still describes the original string.

```markdown
Title: CE-09: layout-string round trips truncate at an embedded NUL byte

## Summary
The string minter copies the complete byte payload and writes one NUL
terminator, but the length is later recovered by scanning to the first NUL
(`str_block_byte_len`). Both `str_block_value` (used by `to_value`) and the
`PyUnicode_AsUTF8AndSize` size output use that truncated value, while the
block's header code-point length still describes the original string — an
internally contradictory object. Valid length-bearing Unicode uses silently
truncate at an embedded NUL.

## Exact site (file:line at 0df50997)
- `crates/ap-ce/src/exports_pyfunc.rs:384-388` — NUL scan in `str_block_byte_len`.
- `crates/ap-ce/src/exports_pyfunc.rs:400-405` — `str_block_value` uses the scanned length.
- `crates/ap-ce/src/exports.rs:277-286` — `PyUnicode_AsUTF8AndSize` uses `str_block_value` and returns the `+0x28` pointer.
- `crates/ap-ce/src/value_conv.rs:262-263` — `to_value` returns `str_block_value`.
- `crates/ap-ce/src/exports_pyfunc.rs:428` — header code-point length (`s.chars().count()`).

## Trigger / minimal repro
`PyUnicode_FromStringAndSize("a\0b", 3)` followed by `PyUnicode_AsUTF8AndSize`,
or passing a Python string containing NUL into a C callback and returning it.

## Evidence
Source: the minter copies `s.len()` bytes and writes the NUL; the length reader
returns at the first NUL; both consumers use that value while the header length
is the full scalar count. Source-confirmed; no runtime probe run.

## Provenance
`b2656d12`, restored by `e00c6f8d`; the introducing diff contains this scanner.
Verified the commits exist.

## Suggested fix
Retain the exact byte length separately from the code-point length; never
recover Python string length with a NUL scan. Pin an embedded-NUL round trip and
the reported byte size through the actual exports.

## Revisit conditions
Reopen once an embedded-NUL string round-trips with the exact byte length and a
consistent header length.
```

Note: value defect independent of CE-01 (alignment). Not in any open issue.

---

## CE-10 OPEN

- HEAD: `crates/ap-ce/src/exports_pyfunc.rs:431-434` (state write) and `:306` (constant).
- Evidence: `std::ptr::write_unaligned(raw.add(0x20) as *mut u32, PYASCII_STATE_COMPACT_ASCII)` with `PYASCII_STATE_COMPACT_ASCII = 0x64` (compact + ASCII + 1-byte kind) is written unconditionally while the data is UTF-8 and the length is a Unicode scalar count. The comment says non-ASCII clears the ASCII bit; the write does not.

```markdown
Title: CE-10: every non-ASCII string advertises an ASCII compact representation

## Summary
The string minter writes the state word `0x64` (compact, ASCII, one-byte kind)
unconditionally. The data is UTF-8 and the length is the Unicode scalar count,
but the state claims a compact-ASCII canonical representation. A `Python.h`-built
extension using the legitimate inline `PyUnicode_IS_ASCII`, `PyUnicode_KIND`/
`PyUnicode_DATA`, or `PyUnicode_READ_CHAR` surface reads these fields as the
canonical code-point array. For `"é"`, a one-byte read returns its first UTF-8
byte (not its code point) and `IS_ASCII` is true. Simply clearing the ASCII bit
would still be wrong: compact non-ASCII data starts after a different header and
UTF-8 is not the required kind-specific array.

## Exact site (file:line at 0df50997)
- `crates/ap-ce/src/exports_pyfunc.rs:431-432` — `std::ptr::write_unaligned(raw.add(0x20) as *mut u32, PYASCII_STATE_COMPACT_ASCII);`
- `crates/ap-ce/src/exports_pyfunc.rs:306` — `const PYASCII_STATE_COMPACT_ASCII: u32 = 0x64;`
- `crates/ap-ce/src/exports_pyfunc.rs:428` — length written as `s.chars().count()` against UTF-8 data.

## Trigger / minimal repro
A `Python.h`-built extension receives `PyUnicode_FromString("é")` and reads
`PyUnicode_IS_ASCII` / `PyUnicode_KIND` / `PyUnicode_READ_CHAR` inline. The
runtime string-argument conversion produces the same block.

## Evidence
Source: state word is a hard-coded constant regardless of payload; comment and
write disagree; consumer headers treat these fields as the canonical code-point
array. Source-confirmed; no runtime probe run.

## Provenance
`b2656d12`, restored by `e00c6f8d`. Verified the commits exist. The existing
non-ASCII test (`ce_t5pystr_units.rs:98-106`) only calls the bridge's own UTF-8
scanner, so producer and consumer share the wrong representation.

## Suggested fix
Implement an actual PEP 393 canonical representation with an appropriate UTF-8
cache, or stop exposing these objects as CPython Unicode layout. Test real-header
inline access for ASCII, Latin-1, BMP, astral, and embedded-NUL strings; handle
lone surrogates separately.

## Revisit conditions
Reopen once a real-header `READ_CHAR` on a non-ASCII string returns the correct
code point and `IS_ASCII` is false.
```

Note: not in any open issue.

---

## CE-11 OPEN

- HEAD: `crates/ap-ce/src/exports_dlopen.rs:353-385` (init boundary) and `:273-291` (no rollback), `crates/ap-run/src/importer.rs:1773-1804`, `crates/ap-run/src/ce_bridge.rs:863-881`.
- Evidence: the loader consumes the error only for a NULL init return (`:354-363`); for a registered non-null module it returns Ok without checking the indicator (`:365-385`). `native_ce_module` skips `take_init_error` when the module is already registered (`:863` guard skips `:872`; the `:902` path is only for the not-yet-registered route), then returns the namespace (`:879-881`). On failed exec, `module_from_cpython_def` pushes the registry row at `:273-279` BEFORE running slots at `:285` and returns a generic ImportError at `:286-290` without rolling back the row.

```markdown
Title: CE-11: binary loader bypasses checked PyInit and leaves failed modules registered

## Summary
The dlopen binary loader consumes the exception indicator only for a NULL init
return. For a registered non-null module it returns Ok without checking whether
an exception is set, and `native_ce_module` skips its `take_init_error` check
because the module is already registered — bypassing the project's checked-init
rule (`ce_bridge.rs:751-764`). Separately, on a failed multiphase exec the loader
has already pushed a `module_registry` row, returns a generic ImportError without
consuming/propagating the actual C exception, and never rolls back that row; a
retry takes the "already registered" fast path and can succeed with a
half-initialized module without rerunning exec.

## Exact site (file:line at 0df50997)
- `crates/ap-ce/src/exports_dlopen.rs:354-363` — error consumed only for `ret == 0`.
- `crates/ap-ce/src/exports_dlopen.rs:365-385` — the single-phase and multiphase non-null return paths return Ok without an indicator check.
- `crates/ap-ce/src/exports_dlopen.rs:273-279` — registry row pushed before exec.
- `crates/ap-ce/src/exports_dlopen.rs:285-290` — failed exec returns ImportError with no rollback.
- `crates/ap-run/src/ce_bridge.rs:863` — `if !module_registered(name)` guards the `take_init_error` call at `:872`.
- `crates/ap-run/src/ce_bridge.rs:879-881` — returns the ns for the already-registered module.

## Trigger / minimal repro
(a) a binary-wheel PyInit creates a module and returns it with an exception still
set; (b) a multiphase exec sets ValueError and returns -1, the user catches the
failure and imports again.

## Evidence
Source: the loader's non-null paths have no indicator check; the registered-module
check short-circuits the later init-error check; the exec-failure path returns
before any registry rollback. Source-confirmed; no runtime probe run.

## Provenance
`413bcf59` binary loader, restored by `e00c6f8d`. The prior G7 work checked the
older `ensure_loaded`/registered-init paths, not this new loader. Verified the
commits exist.

## Suggested fix
Use one checked init/exec boundary for both loaders; preserve the original
exception, handle result-plus-error with the appropriate SystemError, and roll
back the failed module/method/state registration transaction. Pin a deliberate
init-error module and an exec-fails-first-time module; assert the second import
actually reruns the initializer instead of returning the residue.

## Revisit conditions
Reopen once an init-error module surfaces its exception and a first-failed import
leaves no registry residue (second import reruns exec).
```

Note: the prior G7 work is a different path; not a duplicate of any open issue.
