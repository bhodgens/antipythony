# NEXT-T5-SMALL — the small-items band (torch chain R9: past the
# `_PyMemoryView_Type` gate)

Leaf: T5 small-items (the R8 capture's four small buckets). Goal: clear
S1-token PyMemoryView_Type (1), S1-token-private-singletons (8),
S1-unicode-private-classify (4), and the sound subset of
S2-private-object-core (6), then re-run the torch chain staging.
**Advanced: the chain now aborts at `_PyBuffer_IsContiguous`** (the
S2-buffer-protocol function family) — 3/3 deterministic.

## Landed (19 exports across 4 buckets)

`crates/ap-ce/src/exports_t5small.rs` (+ `unicode_classify.rs`, the
resolve_all chain in `exports_alias.rs`):

| bucket | syms | posture |
|---|---|---|
| S1-token | `PyMemoryView_Type` | data cell, R3 alias dialect; mint = the runtime memoryview Type object (identity-stable) |
| S1-token-private-singletons (8) | `_Py_{None,True,False,NotImplemented,Ellipsis}Struct`, `_Py_EllipsisObject`, `_PyWeakref_{Ref,Proxy,CallableProxy}Type` | None/True/False forward the EXISTING immortal handles (refcount isize::MAX — C-side INCREF/DECREF can never free or wrap); NotImplemented/Ellipsis/weakref Types identity-stable mints |
| S1-unicode-private-classify (4) | `_PyUnicode_Is{Alpha,Digit,DecimalDigit,Numeric}` | REAL implementations over GENERATED CPython-exact range tables (`unicode_classify.rs`: 677 alpha / 71 decimal / 90 digit / 226 numeric ranges, binary search) |
| S2-private-object-core (sound subset, 4) | `_PyObject_New`, `_PyObject_GC_New`, `_PyObject_GetDictPtr`, `_PyType_Lookup` | see the design note below |

nm-verified on the release binary: all 16 exported (plus the `apx_`
owners); `_Py_Dealloc` deliberately UNEXPORTED (see below).

## The unicode-classify byte-exactness finding

Rust std `char::is_alphabetic`/`is_numeric` **diverge from CPython**:
- U+216B (Ⅻ roman twelve): Rust alphabetic=true, CPython false.
- U+4E00 (一 CJK): CPython numeric=true, Rust numeric=false.

The tables are generated from the reference interpreter (per-char
`str.isalpha/isdecimal/isdigit/isnumeric` == the `Py_UNICODE_IS*` flags
`_PyUnicode_Is*` consult). Regenerate:
`python3 tests/t5-probe/gen_unicode_classify_tables.py` (writes the
tables + `/tmp/unicode_cls_ranges.json` cache).

## S2-private-object-core design record (CeHandle model)

Read state.rs first: `ob_refcnt` is an EMULATION that never drives
reclamation ("tracing GC owns memory"); handles are Box::into_raw'd and
never freed; the runtime Value graph holds its own strong edges.

SOUND (landed):
- `_PyObject_New` / `_PyObject_GC_New`: the same `new_handle` route every
  export uses — GC-tracked vs untracked does not exist at the handle
  layer (every runtime object is already under the tracing GC registry at
  Value-mint time). Refcount-1 mint matches CPython's contract.
- `_PyObject_GetDictPtr`: NULL for dict-less objects (the CPython
  contract callers null-check); for dict-carrying handles a STABLE holder
  cell (per-handle, process lifetime — the never-free identity contract)
  holding the dict, returned as the PyObject** the caller may read.
- `_PyType_Lookup`: real MRO scan (`TypeObject::lookup`) over the class
  payload (UserClass route / instance type_ref route). Probe-verified
  byte-exact vs CPython over a live class hierarchy (direct hit + MRO
  walk: found/found on both runtimes).

DESIGN REQUIRED (recorded, NOT forced — the R8 warning honored):
- `_PyObject_GC_NewVar`: the PyVarObject ABI (ob_size + caller-indexed
  trailing storage) has no CeObject shape. Exports NULL + SystemError
  (a forced mint would let C code index n items into memory that does
  not exist). Requirement: a var-object payload layout (ob_size slot +
  owned trailing buffer) in the CeObject ABI before this symbol can be
  exported meaningfully.
- `_Py_Dealloc`: NOT implemented, symbol stays unexported. CPython's
  contract = run tp_dealloc chain + free memory; our model has no
  dealloc path and the emulated count is not the owner. Forcing it is a
  choice between (a) real free -> use-after-free for every other holder
  of the same handle, (b) no-op -> torch believes the object dead while
  the runtime keeps it alive. Requirements before landing:
  1. A per-handle dealloc path: emulated DECREF hitting 0 runs a
     registered tp_dealloc-equivalent chain (payload finalizer +
     HANDLE_PINS release + weakref callbacks fire) AND tombstones the
     CeObject (a freed bit every accessor checks) — with runtime-side
     strong-edge ownership decided first.
  2. A cross-layer lifetime contract: torch THPVariable wraps runtime
     tensors — the handle count hitting 0 must be meaningful (a real
     interpreter-held reference the runtime drops), not an emulation
     over a graph that ignores it.
  Until both exist, any export is unsound; the demand stays in the
  S2-private-object-core bucket.

## Verification (all first-hand)

1. nm: all 16 cells/fns exported on `target/release/antipythony`
   (programmatic per-name check); `_Py_Dealloc` count 0.
2. Torch chain (`/tmp/t5_torch2.py` staging): abort advanced
   `_PyMemoryView_Type` -> **`_PyBuffer_IsContiguous`** 3/3. THE GATE
   THAT MATTERS: past the memoryview token.
3. Unicode classifiers byte-exact: `tests/ce-s1/t5small.c` dual-compile
   (build-ext for antipythony; cc against Python.h for CPython —
   `T5SMALL_CPYTHON_RUN=1` arm in the driver). 18-case classifier table
   (incl. all divergence chars + U+0000 + U+10FFFF) BYTE-IDENTICAL vs
   CPython 3.14.7; reference pinned at
   `tests/ce-s1/expected/t5small_cpython314_stdout.txt`.
4. `cargo test -p ap-ce -p ap-run`: **331 passed / 0 failed / 3
   ignored** (37 suites), after the documented helper-bins build
   (debug-profile `--bins` needed by fix_pass_differential — same
   NEXT-T5-R8 GOTCHA). tier_seam_differential hit the documented
   memory-pressure preflight refusal twice (env: 1.2GB free), standalone
   3/3 green once the host freed pages (the recorded posture).

## Recorded divergences (honest gaps)

- `probe_objcore` line of the t5small differential diverges by design:
  (a) CPython base-object `GetDictPtr` is NULL (no `__dict__` slot);
  our bare Opaque mint HAS an attrs store (non-NULL). (b) Our
  `_PyType_Lookup` on the bare mint errors (no class payload) vs
  CPython's real type lookup — the live-class probe (typelookup
  direct/mro) is byte-exact; the gap is the MINT's missing payload, not
  the lookup. Both are properties of the bare-mint dialect, recorded
  here; the classifier + token lines are byte-exact and pinned.
- `_Py_NoneStruct == Py_None` identity holds on BOTH arms (our data cell
  forwards the same immortal the macro face answers — pinned in-probe).

## Files (this leaf)

- `crates/ap-ce/src/exports_t5small.rs` (new — the band)
- `crates/ap-ce/src/unicode_classify.rs` (new — generated tables)
- `crates/ap-ce/src/lib.rs` (+2 module decls)
- `crates/ap-ce/src/exports_alias.rs` (resolve_all chain)
- `crates/ap-ce/tests/ce_t5small_units.rs` (new — 4 unit gates)
- `tests/ce-s1/t5small.c` + `t5small_cpython_compat.h` +
  `t5small_driver.py` + `expected/t5small_cpython314_stdout.txt` (the
  dual-compile differential)
- `tests/t5-probe/gen_unicode_classify_tables.py` (the generator)
- `plans/antipythony/05-ecosystem-t2/NEXT-T5-SMALL.md` (this file)

## Next

The chain stop `_PyBuffer_IsContiguous` opens the S2-buffer-protocol
bucket (7: GetBuffer/Release/CheckBuffer/IsContiguous + the
MemoryView_{FromBuffer,FromMemory,FromObject} ctors). NOTE: the
buffer-protocol tier's PREVIOUS implementation (exports_buffer.rs +
ap-run buffers.rs + the capsule/weakdict S2 slices) was reverted on main
by 4412a87 (the bughunt-opens-20261128 re-baseline commit — it deleted
~10.5K lines incl. those tiers while landing the plan tree). This leaf
built ON TOP of the reverted tree per the brief; the buffer tier needs a
re-land before the chain can advance further.
