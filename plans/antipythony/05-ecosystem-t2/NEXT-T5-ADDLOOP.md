# NEXT-T5-ADDLOOP — session record (the PyUFunc_AddLoop tuple-layout wall
# passed — the 3.14 tuple-layout ground truth; the chain advances into
# InitOperators; the NEXT stop is classified)

Date: 2026-12-06. Branch fix-t5-strdtype (worktree
~/.git/worktrees/fix-t5-strdtype, CARGO_TARGET_DIR target-strd). Base:
2e7161cf (the strdtype leaf). Commit: ff2f94bd. One heavy cargo lane
(target-strd), CARGO_BUILD_JOBS=4.

## Verdict (chain advance)

`import numpy` on the release binary NO LONGER stops at the classified
"Info must be a tuple" wall. The exec slot advances THROUGH ufunc loop
registration (PyUFunc_AddLoop xN, InitOperators) into numpy's scalar
construction band:

- Wall (this leaf's target): PyUFunc_AddLoop's raw CPython MACRO reads on
  the packed info tuple — GONE (3/3 stable).
- Wall B (en route): the AddLoop loops-list PyList_Size/GetItemRef/
  Append sequence on a plain CeObject list — the Append write-lock parked
  forever inside the foreign call (single-thread sample: AddLoop+500 ->
  PyList_Append+320 -> RwLock::lock_contended). GONE: the layout-backed
  PyListObject BLOCK face answers those faces with no payload RwLock.
- Wall C (en route): InitOperators' SetItemString crashed in marker_for's
  format! memmove — a plain CeObject minted by _PyObject_New/_GC_New got
  its payload region clobbered by numpy writing its C struct (ufunc/
  ArrayMethod fields +0x10..+0xe0) straight through the pointer. GONE:
  the FOREIGN-TYPE arms mint zeroed CPython-layout blocks.
- Wall D (en route): the AddLoop dedup loop's RichCompareBool re-entered
  the runtime from inside the C call. GONE: tuple-block identity compare.
- Wall E (en route): np.int64 (a foreign descr singleton crossing back as
  a class-less UserClass token) failed CALL — type_of synthesized an
  object-derived TypeRef (the t5-detach posture); instantiate answers
  foreign-token scalar construction with a __value__ instance.
- NEW STOP (3/3 stable): `TypeError: int() argument must be a string or a
  number, not 'object'` — numpy's scalar-construction semantics
  (np.int64(5) etc. inside InitOperators construct through
  int()/float() conversions of our wrapper instances; the wrappers park
  the value under __value__ but int() doesn't read it). The import still
  FAILS; the gate pins the wall advance + the registration band.

## Root cause (the ground truth the parked attempt was missing)

ctypes on the staged CPython 3.14.4 (.venv) + numpy 2.4.3's
PyUFunc_AddLoop disassembly (@0x1c1e6c, `otool -tv`):

- A live 2-tuple reads: +0x0 refcnt=2, +0x8 =type, +0x10 ob_size=2,
  +0x18 = 0xffffffff_ffffffff (a PACKED-FIELD HEADER WORD — all-ones on
  every probed tuple: 0..5-tuples, immortals), +0x20 = item0, +0x28 =
  item1.
- numpy's compiled macro reads confirm: CheckExact = [x1+0x8] ==
  &_PyTuple_Type; GET_SIZE = [x1+0x10]; the dtypes walk head is
  `add x25, x22, #0x20` (ob_item@0x20); info item1 = `ldr x23, [x20,
  #0x28]`.
- The 3.11-era 24-byte head (ob_item@0x18) in ALL our tuple block mints
  meant every foreign macro walk was off by one slot: AddLoop read our
  item0 as item1 and one slot PAST the block as item2 — the parked
  attempt's "NULL-slot read / item0=1" crash face AND the original
  CheckExact failure were BOTH layout-offset artifacts, not crossing
  losses. The parked note's "needs the block shape carried through every
  SetItem/ref crossing" hypothesis was wrong: the crossings were already
  sound (PyTuple_New blocks worked); only the offsets and the pack face
  were wrong.

## Faces (this leaf)

- exports_pyfunc.rs — PYTUPLE_HEAD_BYTES 24->32; NEW
  PYTUPLE_ITEM0_OFFSET = 0x20 (every tuple block mint/read/write);
  +0x18 header word minted u64::MAX on both block mints (mint_pytuple_
  block + mint_layout_tuple); the PyListObject BLOCK face
  (mint_layout_list + pylist_block_items_cell registry: ob_refcnt@0,
  ob_type@8 = PyList_Type cell, ob_size@0x10, allocated@0x20; the item
  Vec lives in a registry cell — Size/GetItemRef/Append have NO payload
  RwLock in the path); is_pyfunc_block excludes tuple/list blocks (the
  marker_for guard).
- exports_containers.rs — apx_PyTuple_Pack routes through mint_layout_
  tuple (the ONE OWNER block mint; the parked payload face retired);
  PyList_Size/GetItemRef/SetItem + list_items_of answer list BLOCKS.
- exports_typelayout.rs — tuple_of_one (the tp_bases (object,) tuple)
  same 3.14 layout (56-byte alloc).
- exports_t5small.rs — _PyObject_New AND _PyObject_GC_New FOREIGN-TYPE
  arms: zeroed 0x100-byte CPython-layout block (ob_refcnt@0 = 1,
  ob_type@8 = the type argument as passed), note_minted +
  note_heaptype_instance. Ground truth: numpy allocates ufuncs with
  _PyObject_GC_New(&PyUFUNC_Type) and ArrayMethods with
  _PyObject_New(&PyArrayMethod_Type) (FromSpec_int @0xd749c), then
  writes C struct fields straight through the pointer.
- exports_pydantic.rs — PyType_GenericAlloc: foreign-STATIC types
  (apx_foreign_type_probe) join the heaptype-block zeroed-block path
  (same clobber family); PyType_IsSubtype: MINTED-CeObject-shaped
  arguments (apx_foreign_cpython_object == 0) answer 0 fault-free BEFORE
  the foreign probe's tp_name walk (the AddLoop x23 ob_type junk-read
  crash at +288, far=0x9).
- exports_objproto.rs — PyObject_RichCompareBool: tuple-BLOCK x tuple-
  BLOCK PY_EQ/PY_NE identity compare (block items, handle equality) —
  no runtime re-entry inside the AddLoop dedup loop.
- exports_numpy.rs — PySequence_InPlaceConcat/InPlaceRepeat list-BLOCK
  arms (replace + ob_size lockstep; CPython resize semantics).
- value_conv.rs — to_value list-block arm (List Value from the registry
  cell); the gh #105 transient-classification pre-note covers tuple/list
  blocks (no payload borrow on block memory).
- state.rs — bump_refcnt/ce_xdecref/read_refcnt include is_pylist_block
  (the immortal-word contract, gh #100 parity).
- classes.rs — type_of synthesizes an object-derived TypeRef for
  class-less foreign-type class tokens (is_foreign_type_class_value;
  cached ON the token); instantiate answers foreign-token scalar
  construction (args non-empty, no __new__/__init__) with a UserInstance
  carrying __value__.
- interp.rs / classes.rs diagnostics REMOVED post-trace (the three
  class-without-payload sites stay uninstrumented).

## Differential pin (crates/ap-cli/tests/t5_strdtype_differential.rs)

Pin 3 re-worded: NEXT-WALL PAST-ADDLOOP — the import error must contain
NEITHER "created class without payload" NOR "Info must be a tuple" (the
classified next stop, the scalar-construction wall, is the expected stop
text through the error chain).

## Gates (this branch, release binary mtime-verified target-strd)

- t5_strdtype_differential 11 passed / 0 failed (3 leaf tests + 8
  common helper tests; pin 3 GREEN on the new text).
- t5_addtype_differential 10/0; t5_numpyexec_differential 10/0;
  t5_numpy189_differential 11/0 (the family build-ext differential
  went RED mid-leaf — PyList_SetItem on list blocks hit the payload
  path; fixed with the block arm + re-green, byte-exact vs CPython);
  t5_detach_differential 10/0.
- ap-ce suites: 168 passed / 0 failed (25 suites), including 2 NEW
  pack-face pins: tuple_pack_block_layout (refcnt/type-cell/ob_size/
  item slots at the 3.14 offsets + registry membership) and
  tuple_pack_size_roundtrip (Size/GetItem C faces on the packed block).
- ap-conform values: 53 cases, 53 passed / 0 failed (tier-0,
  --impl '<bin> run').
- Reproduction: STOP = the scalar-construction ImportError with CAUSE
  "exec slot failed", error text "int() argument must be a string or a
  number, not 'object'" under APX_CE_TRACE, 3/3 consecutive runs; zero
  "Info must be a tuple" occurrences.

## The NEXT STOP (evidence; classified)

Wall: numpy scalar-construction semantics. InitOperators (and the
numpy/_core Python band behind it) constructs scalars np.int64(5),
np.float64(x) through our foreign-token __value__ instances; the chain
reaches int()/float() conversions that don't read __value__ =>
"int() argument must be a string or a number, not 'object'". Classified
LANDABLE, priced MEDIUM-HIGH (one face family: make int()/float()/bool()
read __value__ off foreign-token instances, or better, mint
Value::Int/Float directly in the instantiate foreign-token arm when the
arg is already a runtime scalar — one arm, no protocol work). NOT
structural. Entry point: break builtins.rs:1024 (the int() TypeError)
during `import numpy`; the arg is the __value__ instance from the
foreign-token instantiate arm (classes.rs, the is_foreign_class_token
block). NUMPY-OK remains the kill-criterion: after scalars, numpy's
import continues into ndarray machinery (PyArray_Type allocation,
SetItemObject on dicts, the descrfunc band) — expect 1-2 more
LANDABLE-class walls.

## Files (fix-t5-strdtype, commit ff2f94bd)

- crates/ap-ce/src/exports_pyfunc.rs (tuple offsets + list block face +
  is_pyfunc_block guard)
- crates/ap-ce/src/exports_containers.rs (pack face + list C faces)
- crates/ap-ce/src/exports_typelayout.rs (tuple_of_one layout)
- crates/ap-ce/src/exports_t5small.rs (_PyObject_New/_GC_New foreign arms)
- crates/ap-ce/src/exports_pydantic.rs (GenericAlloc foreign path +
  IsSubtype minted-handle gate)
- crates/ap-ce/src/exports_objproto.rs (RichCompareBool block arm)
- crates/ap-ce/src/exports_numpy.rs (Sequence faces on list blocks)
- crates/ap-ce/src/value_conv.rs (to_value list arm + classification)
- crates/ap-ce/src/state.rs (refcnt gates)
- crates/ap-ce/src/exports.rs (PyList_New block face + Append)
- crates/ap-ce/tests/ce_s1_containers_units.rs (2 new pins)
- crates/ap-cli/tests/t5_strdtype_differential.rs (pin 3 re-word)
- crates/ap-run/src/classes.rs (type_of synthesis + instantiate token arm)
- plans/antipythony/05-ecosystem-t2/NEXT-T5-ADDLOOP.md (this record)

## CLARIFICATION (2026-12-03, parent verification pass)

The exec-slot failure at numpy/_core/__init__.py:24 (`from . import
multiarray` -> "exec slot failed") is PRESENT on both the pre-merge
(fix-t5-strdtype tip) and post-merge (fix-189 tip) binaries — it is the
NEXT wall after this leaf's advance, not a merge regression. The chain
state after this leaf: exec slot runs through the capsule, the 51-call
PyType_Ready family, numpy.dtypes (16+ DType classes registered, 24
distinct DType classes observed), and dies at the multiarray re-import's
exec slot. The t5 differential suites pin the wall ADVANCE (dtypes band
reached), which holds; `import numpy` succeeding was never the bar.
