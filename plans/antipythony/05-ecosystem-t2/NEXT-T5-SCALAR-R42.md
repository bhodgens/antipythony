# T5 SCALAR ROUND 42 — SESSION RECORD

Date: 2026-12-14 (MST). Worktree: **fix-t5-r42** branched at ba2a6338
(the R41 tip = the fix-189 stack tip). CARGO_TARGET_DIR pinned per-build
(/Volumes/tmp/aptarget/fx-t5r42). numpy .so sha256 **700142ac** stock
verified before AND after all runs (the site-packages tree untouched —
every face is on OUR side of the boundary).

VERDICT: **GATE MET (wall advance) — NUMPY-OK still open.** The named
R41 stop is DEAD, 3/3 rel+dbg clean rc=0 at a NEW named non-signal stop:

    AttributeError: 'str' object has no attribute 'type'

(numpy/_core/_dtype.py `__str__` — `dtype.type` on a receiver that
round-tripped as a STR token; the descr-instance identity face, reached
during numpy/_core/__init__ — the R10/R16 descr economy, one round-trip
deeper. PRICED at the end of this doc.)

The R42 charter (the promoter-capsule band) decomposed into THREE
stacked walls, each proven by disassembly before its fix:

## 1. THE PROMOTER CAPSULE — the `PyCapsule_New` face was the wall, not
   the capsule TYPE

Ground truth (stock .so disassembly, this round — the R41 pricing had
the shape wrong):

- `init_promoter` (so+0x1e668c) passes the **loop-fn pointer** (x4, the
  5th arg), NOT NULL, as the capsule pointer: PyCapsule_New(loop_fn,
  "numpy._ufunc_promoter", NULL) inside PyTuple_Pack(2, dt_tuple, cap).
- `install_logical_ufunc_promoter` (so+0x1c38ec) passes the NULL
  POINTER: PyCapsule_New(NULL, "numpy._ufunc_promoter", NULL) — the
  R41-priced "NULL-pointer ctor shape" is real, and it is legal CPython
  (Modules/capsule.c has NO null-pointer rejection; the
  "PyCapsule_New called with null pointer" ValueError our old face
  raised does not exist in 3.14 capsule.c).
- THE CONSUMER (so+0x1c1e6c = PyUFunc_AddLoop; the TypeError raiser is
  PyUFunc_AddPromoter so+0x1c3e70, reached via add_promoter
  so+0x1f1010): the promoter member is validated by a RAW MACRO
  ob_type compare — `ldr x8,[x21,#0x8]; cmp x8, x9(=_PyCapsule_Type)`
  — with a PyType_IsSubtype fallback, and PyCapsule_IsValid only after
  the type check passes. PyUFunc_AddPromoter's capsule arm has the
  same ob_type==&_PyCapsule_Type gate, then PyCapsule_GetPointer reads
  the +0x10 word DIRECTLY.

THE OLD FACE: a runtime Opaque "PyCapsule" CeObject — a kind
discriminant at +0x8 (never the type-cell word) and the pointer buried
in attrs — failed every macro compare, and the NULL-pointer ctor was
REJECTED outright. THE FIX (the mint_layout_tuple/pylong-block
economy, one keyspace over): PyCapsule_New now mints a CPython-LAYOUT
PyCapsuleObject BLOCK — ob_refcnt@0x0, ob_type@0x8 = the
PyCapsule_Type layout cell, pointer@0x10, context@0x18, name@0x20,
destructor@0x28 (capsule.h order) — with the runtime capsule payload
co-allocated after the block (the CeObject-after-slots shape); a
block registry maps block -> payload CeObject so the seam getters/
setters (NameOf/TakePointer/ContextOf/...) answer through to_value's
identity arm, and from_value answers the ORIGINAL block address.

Plus the PUBLIC BIND: numpy's literal pool binds _PyCapsule_Type and
compares against it — a NEW public layout cell
(`PyCapsule_Type_Public`, LAYOUT_NAMES entry 34; "PyCapsule_Type"
itself stays R8's slot) so the macro compare MATCHES.

## 2. THE NDARRAY FACE — the wall moved THROUGH initumath to
   `ndarray.__array_finalize__`

With the promoter band passed (GETITEM rows for the whole
string-method band then the comparison ufuncs, install_logical's
three capsule mints clean), the exec now failed at:

    AttributeError: type object 'numpy.ndarray' has no attribute
    '__array_finalize__'

numpy's PyInit (so+0x13ca08) does GetAttrString(ndarray_type,
"__array_finalize__") AFTER _initumath + _set_matmul_flags — the
WHOLE initumath band (promoter registration included) completed for
the first time. ndarray is a COMPILED-IN static type installed via
PyDict_SetItemString(ns, "ndarray", &PyArray_Type) — NEVER AddType —
so foreign_type_ready_and_add's tp_methods walk never ran for it and
no registry row existed. Face: the walk extracted to
register_foreign_tp_methods_pub (exports_t5r4) and called from BOTH
the AddType route AND the PyDict_SetItemString parking face (the
UNMINTED + apx_foreign_type_probe gate reads tp_methods@0xe8 — file
offsets confirmed the PyArray_Type tp_methods word at type+0xe8).

The dunder gate: ce_objproto's class-token arm excluded ALL dunder
names (the gh #188 pybind NULL-m_self hazard). numpy's fetch IS a
dunder. The exclusion is now scoped: dunder names answer only from
FOREIGN-image rows (find_method_foreign, foreign:true — rows whose
`f` is the extension's own dispatcher and never route through the
synthetic self); non-dunder keep the old find_method face. 156
TPMETHOD-ROW registrations on the trace run, __array_finalize__
included.

## 3. THE METHOD-TABLE TRUNCATION — `cannot import name
   '_get_madvise_hugepage'`

numpy/_core/multiarray.py:20 imports _get_madvise_hugepage from the C
module. The CPython-layout def walk (install_methods_cpython_layout,
exports_dlopen) carried a **64-row cap** — numpy's
_multiarray_umath m_methods table has 76 rows; the walk truncated at
frompyfunc (idx 63), leaving _make_extobj through _unique_hash
(incl. _get_madvise_hugepage/_set_madvise_hugepage) unregistered.
Cap raised to 4096 (the corruption backstop), finish_module ns now
carries all 76 rows.

## GATE

- probe release **3/3 rc=0 clean** (NUMPY-FAIL
  AttributeError 'str' object has no attribute 'type'; NUMPY-PAST-CAPSULE
  True) — deterministic text, no signal exit
- probe debug **3/3 rc=0 clean** (identical stop)
- numpyexec **11 passed / 0 failed**
- strdtype **11 passed / 0 failed**
- addtype **10 passed / 0 failed**
- numpy189 **10 passed / 1 failed** — the documented pre-existing
  baseline row (CHECKSIG -1 + missing NP189-END), mechanism =
  numpy import fails -> tail markers missing; A/B against the parent
  ba2a6338 (own target dir) shows the parent fails EARLIER (the
  promoter-era ImportError), so the red is import-failure-driven and
  NOT this leaf's. Residual-triage duty discharged.
- numpy .so sha256 **700142ac** stock before AND after.
- Stale r40 zombie probes (3, 0% CPU) noted on the host during gates —
  pre-existing, not this leaf's.

## R43 PRICED (the new wall)

The descr-instance STR round-trip: a descr (dtype instance) reached
during numpy/_core/__init__ round-trips to a '<foreign object>'-class
STR token; numpy/_core/_dtype.py `__str__` then fails
`dtype.type` on it. The R10-R16 descr economy minted descr instances
through the META's tp_new with identity caching — THIS descr is one
that arrives UNMINTED at a to_value crossing (likely a descr created
inside the exec band after the identity registry primed, or a
dtype() Python-call product). Price first: trace new_handle/Str mints
at the numpy/_core/__init__ seam, name the descr producer, then give
the descr token its identity face (the block_class_values pattern).
After that: the remaining numpy/__init__ tail (matmul/outer sorts,
the lib import chain) — every stop one face deep, never the last.
