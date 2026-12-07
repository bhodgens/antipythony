# NEXT-T5-SCALAR round 8 — face (b) LANDED: the wired descr-instance
# discover face. _PyObject_GC_New(DTypeMeta) mints the heap
# _PyArray_LegacyDescr instance; Pack's setitem walk is ALIVE; the chain
# advances SIGSEGV -> classified numpy-own OverflowError.

Date: 2026-12-06. Branch fix-t5-strdtype @ 22be008e (worktree
~/.git/worktrees/fix-t5-strdtype, parent 4cc29acd). Commit: `22be008e`
(53 insertions in crates/ap-ce/src/exports_t5small.rs only;
exports_containers.rs untouched).

## The face (R7's priced face (b), landed)

numpy's `PyArray_DescrNew` allocates the heap `_PyArray_LegacyDescr` via
`__PyObject_GC_New(descr->ob_type)` — the ob_type being the WRAPPED
DTypeMeta heap block. On our image that meta's dt_slots (meta+0x3c8) is
fully wired (ground-truthed live: slots[0]=
_nonparametric_discover_descr_from_pyobject, slots[0x30]=setitem, real
fn pointers). Our generic foreign-type arm in `_PyObject_GC_New`
answered a 0x100 zeroed block for every foreign type, so the descr
instance had NO +0x3c8 tail => Pack's walk read ADJACENT STATIC MEMORY.

THE ARM (crates/ap-ce/src/exports_t5small.rs, _PyObject_GC_New): when
the type arg is a foreign block classified as a numpy DTypeMeta
(`is_dtypemeta_block`: ob_type @+0x8 -> a type whose tp_name @+0x18 is
"numpy._DTypeMeta"), answer the full 0x400 _PyArray_LegacyDescr window:
  +0x3c8 = *(meta + 0x3c8) — the meta's LIVE dt_slots (both Pack walks:
           [dt_slots] = discover fetch, [dt_slots+0x30] = setitem)
  +0x3a8 = the instance itself (self-singleton; discover returns it)
  +0x40  = hash -1 (u64::MAX); +0x0 refcnt 1; +0x8 ob_type = type arg
numpy's DescrNew then writes the C-fields (0x10..0x78, ldp q0/q1/q2
from the static template) OVER the head without touching the tail.
Non-DTypeMeta foreign types keep the generic 0x100 arm (ufunc/
ArrayMethod consumers byte-exact-verified — 30 GC_New stops, all
PyUFunc_Type, unchanged).

## Ground truth (all first-hand this session, file + live lldb)

1. THE WALK IS ALIVE (live lldb, 3 Pack hits captured at Pack+0x60):
   x23 = HEAP descr instances (w0 = 0x50000c0000000 = the immortal
   encoding of OUR mint; file offset > image size = heap), [x23+0x3c8]
   = the meta's live dt_slots, [tail] = 0x108c00b60 =
   _nonparametric_discover_descr_from_pyobject. No SIGSEGV.
2. THE PRE-FIX CRASH fully mapped (file disasm + live):
   PyArray_DescrNew+0x20: bl __PyObject_New stub (slot 0x287b20 ->
   import 7967 = OUR _PyObject_New) with x0 = descr->ob_type (the
   DTypeMeta). NOT GC_New — the fix arm went into the wrong export
   initially (GC_New only saw PyUFunc_Type). NOTE for future rounds:
   _PyObject_New and _PyObject_GC_New both need the descr-instance arm
   if other numpy builds allocate descrs via GC_New (numpy 2.4.3 uses
   _PyObject_New here; the arm is live in GC_New for forward
   compatibility and cost nothing).
3. THE DESCR STATIC layout (file, numpy 2.4.3): the ~21 descr statics
   are PACKED 0x78 apart (BOOL @0x2f4ed0 ... TIMEDELTA @0x2f5830),
   0x78 bytes each (head through +0x70), adjacent-static reads past
   +0x3c8 land in NEIGHBOURING descr statics (+0x3c8 = descr[i]+0x3c8 =
   descr[i+7].word8-ish = &PyArrayDescr_TypeFull) — the R7 crash face.
   The head: +0x10 typeobj (ArrType static), +0x18 kind/type/byteorder
   bytes, +0x28 elsize, +0x30 alignment, +0x40 hash -1. +0x50/+0x58 are
   ZERO IN FILE (flag/type_num wired at init; the wrap's memcpy into
   dt_slots+0x70 carries them).
4. THE WRAP (dtypemeta_wrap_legacy_descriptor @0x108608): allocates
   dt_slots 0x1f8 (zeroed; slots[0x58]=_unpack_metadata; slots+0x70..
   0x1e8 = memcpy of the STATIC's first 0x178 bytes) and the DTypeMeta
   class block 0x3e8 (memcpy from PyArrayDTypeMeta_Type template;
   +0x3a8 = the static descr as SINGLETON; +0x3b8 = static->typeobj;
   +0x3c8 = dt_slots). The static is NEVER copied to a heap instance at
   wrap time — CPython's heap instances come from DescrNew (alloc via
   _PyObject_New) at discovery time, which our mint arm now provides.
5. THE WALK (PyArray_Pack+0x60, file 0xd49a0): x8=[x23+0x3c8] (descr->
   f/dt_slots); x8=[x8] (slots[0] = discover); blr x8(x0=descr, x1=
   value) => returns the SINGLETON descr (x22); then [x22+0x28] elsize;
   PyObject_Malloc(elsize) = scalar buffer; bzero; second walk
   [x22+8]->ob_type->dt_slots[0x30] = setitem(descr, value, buf).
   Both walks need descr+0x3c8 live. The singletons fetched by slots[0]
   discover read descr->singleton @+0x3a8 (nonparametric path) or run
   discover_descriptor_from_pylong (PyLong DType path: AsLongLong != -1
   => DescrFromType(7) LONG; == -1 with no error => also LONG(7); error
   => unsigned 10/object 17).
6. GOT IDENTITY: numpy's GOT _PyLong_Type (slot 0x2f0128) binds to OUR
   exported PyLong_Type cell (0x102591f58) — the identity-packing value
   minted via from_value (ob_type = kind_cell_word(PyLong_Type)) MATCHES
   the GOT compare at discover+0x68/0x6c. The identity-packing scalar
   classification is CORRECT post-fix.

## Verification (all first-hand)

1. PROBE 3/3: import numpy rc=1 (was rc=139 SIGSEGV), stop classified:
   `OverflowError: Python integer -1 out of bounds for <foreign object>`
   — numpy's OWN UBYTE safe_pyint wraparound check (UBYTE_setitem ->
   safe_pyint -> PyErr_Format "Python integer %R out of bounds for %S"),
   deterministic, on numpy's real memory.
2. ALL SUITES >= BASELINE (env -u CARGO_TARGET_DIR, worktree target-strd
   release): strdtype 11/0, addtype 10/0, numpyexec 11/0, numpy189 11/0,
   detach 10/0, values 53/53 (ap-conform run --corpus
   'tests/corpus/values/*.py').
3. exports_containers.rs untouched (git status clean except the one
   file).

## NEXT stop (classified)

The UBYTE descr0 + (-1) identity OverflowError: get_initial_from_ufunc
packs the -1 bitwise-identity via Pack(descr0 = type_descrs[0], identity)
where type_descrs[0] is the UBYTE descr (the registered wrap loop). Under
CPython the same loop pair uses SIGNED descriptors (the identity -1 fits);
our image registered the RAW statics in registration order, so the first
legacy loop is UBYTE — a registration-face artifact (which loop/descriptor
list the wrap builds), the R4 forecast wall (ndarray-machinery /
SetItemObject), NOT a new wall. Priced faces: (a) the wrap descriptor-list
face (make type_descrs carry the SIGNED canonical descr like CPython's
registration order) or (b) accept the classified stop and move to the
ndarray-machinery band. The probe gate metric (import numpy) does not
advance until the descriptor list matches CPython's loop ordering.

## Files (this leaf)

- crates/ap-ce/src/exports_t5small.rs (_PyObject_GC_New descr-instance
  arm, +53 lines)
- plans/antipythony/05-ecosystem-t2/NEXT-T5-SCALAR-R8.md (this file)
