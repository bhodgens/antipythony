# NEXT-T5-STRDTYPE — session record (the StringDType dtypemeta ctor wall
# passed — THREE faces; the chain advances two numpy walls deeper; the NEXT
# stop is classified)

Date: 2026-12-06. Branch fix-t5-strdtype (worktree
~/.git/worktrees/fix-t5-strdtype, CARGO_TARGET_DIR target-strd). Base:
fix-189 tip 6a33887d. One heavy cargo lane (target-strd),
CARGO_BUILD_JOBS=4.

## Verdict (chain advance)

`import numpy` on the release binary NO LONGER stops at the classified
"created class without payload" wall. The dtypemeta class call now
serves the CPython contract and the chain advances PAST TWO numpy
walls:

1. Wall A (the leaf's target): init_string_dtype ->
   use_new_as_default -> PyObject_CallObject(dtypemeta, NULL) — our
   pycall now answers the tp_new contract. GONE (was 3/3 pre-fix).
2. Wall B (en route, same leaf): numpy's use_new_as_default sanity
   check PyArray_DescrCheck(res) = PyObject_TypeCheck(res,
   &PyArrayDescr_Type) -> PyType_IsSubtype(Py_TYPE(res), descr_type) —
   the class-call face now returns a descr-INSTANCE block and the
   IsSubtype foreign arm walks the REAL numpy tp_mro/base chain. GONE.
3. Wall C (the NEW stop, 3/3 stable): numpy's ufunc loop registration —
   PyUFunc_AddLoop validates the packed info tuple with
   PyTuple_CheckExact + PyTuple_GET_SIZE/GET_ITEM MACRO reads
   (+0x10/+0x18) on our payload-CeObject tuple (whose +0x10 is the
   PayloadSlot word, not ob_size) => "TypeError: Info must be a tuple:
   (tuple of DTypes or None, ArrayMethod or promoter)" => exec slot
   failed => numpy._core ImportError (the import still FAILS; the gate
   pins the wall advance + the registration band, not NUMPY-OK).

## Root cause + the three faces (this leaf)

CPython routes a call of a numpy-malloc'd PyArray_DTypeMeta through
type_call -> the META's tp_new: legacy_dtype_default_new (parametric
legacy wraps REJECT with the exact "Preliminary-API: Flexible/Parametric
legacy DType '%S' can only be instantiated using `np.dtype(...)`"
TypeError; non-parametric return self->singleton) and stringdtype_new
(StringDType constructs a descr instance via
PyArrayDescr_Type.tp_new). OUR to_value minted the dtypemeta as a
plain payload-less UserClass; the call landed in classes.rs's meta
__new__ arms and died.

- crates/ap-ce/src/exports_pyfunc.rs — `is_dtypemeta_block(h)` (the
  type-object boundary classifier): ob_type@+0x8 word's tp_name ==
  "numpy._DTypeMeta" AND (basicsize@+0x20 == 0x3E8 (probed on this
  host: PyHeapTypeObject head 0x3A8 + the DTypeMeta tail) OR tp_base@
  +0x100 non-null). NOTE the 2-level ob_type==PyType_Type shape does
  NOT hold — the live ob_type word of PyArrayDTypeMeta_Type reads 0
  mid-import (ground-truthed; numpy wires it late).
  + `dtypemeta_descr_instance(cls)`: the construct arm's mint — a
  zeroed block (basicsize window, 0x80 floor), ob_refcnt=1, ob_type
  word = the dtypemeta block itself; registered minted +
  heaptype-INSTANCE (the opaque token face — never a CeObject payload
  borrow on foreign-shaped memory).
- crates/ap-run/src/ce_bridge.rs — the runtime_pycall dtypemeta face
  (before the foreign-synthesis fallthrough): parametric-AND-singleton
  => the CPython-exact parametric TypeError; otherwise => mint +
  return the descr instance (the DTypeMeta tail offsets
  singleton=0x3A8 flags=0x3C0 dt_slots=0x3C8 probed by cc against
  numpy 2.4.3's 3.14 headers; the legacy wraps have singleton set
  BEFORE the class call, StringDType's only DURING it — that split
  distinguishes the reject arm from the construct arm).
- crates/ap-ce/src/exports_pydantic.rs — `PyType_IsSubtype` foreign
  arm: walk (1) a REAL mro tuple at +0x158 when present (plausible
  ob_size/ob_item + item0), else (2) the tp_base chain (+0x100, 8
  hops) for pointer identity with b. Ground truth: the descr-check
  call lands with a = the StringDType dtypemeta block, b =
  PyArrayDescr_TypeFull, and dtypemeta.tp_base == b — our PyType_Ready
  export does not mint MRO tuples for foreign statics, so the base
  chain IS the CPython subtype answer there.
- crates/ap-ce/src/exports_containers.rs — apx_PyTuple_Pack: the
  CPython-layout BLOCK face for the packed info tuple was ATTEMPTED
  and PARKED (see the next-stop note): minting the block advanced the
  chain into PyUFunc_AddLoop but crashed reading a NULL slot
  (item0=0, EXC_BAD_ACCESS 0x8 at AddLoop+288 — the packed block's
  slots did not survive a later SetItem/ref crossing; needs the
  gh #100 block-face discipline end-to-end incl. SetItem/GetItem/
  refcount parity). Reverted to the payload face — the stop is STABLE
  there (the AddLoop TypeError above). The parked attempt is recorded
  as the entry point for the next leaf.

## The NEXT STOP (evidence; classified)

Wall C (above): numpy reads the CPython TUPLE LAYOUT of the
PyTuple_Pack'd info objects (PyUFunc_AddLoop's CheckExact + macro
GET_SIZE/GET_ITEM). The face family is the SAME layout-backed-block
family as gh #100/#103 (PyTuple_New already mints real-slot blocks) —
but the AddLoop crash shows the pack->SetItem->ref crossing needs the
block shape carried through the WHOLE tuple lifecycle (Pack AND the
ce_newref/v_of crossings on a block-address handle). Classified
LANDABLE (pattern-side, one face family, evidence: the New face
already exists and works — PyArray_TupleFromItems filled our
PyTuple_New block's slots correctly during the probe), but PRICED
higher than a one-arm fix: it touches every PyTuple_Pack consumer
crossing. NOT structural. Entry point: revert the parked
apx_PyTuple_Pack block arm (crates/ap-ce/src/exports_containers.rs,
the t5-strdtype comment), debug the NULL slot with APX traces on
pytuple_block_set_slot + the AddLoop-side reads, and re-gate with the
new stop text.

## Differential pin (crates/ap-cli/tests/t5_strdtype_differential.rs, 3)

1. strdtype_exec_gets_past_ctor_wall — `import numpy` must NOT die
   with "created class without payload" (pre-fix stop; RED-first
   verified on the 6a33887d binary).
2. strdtype_legacy_band_still_registered — the >=16/25 wrap-class
   band holds (the addtype leaf's gate; DTYPES-REGISTERED 16, 3/3
   stable).
3. strdtype_dtypemeta_face_shapes — the stop text must show the
   chain past the ctor wall (NEXT-WALL PASSED-CTOR) and never the
   pre-fix SystemError.

## Gates (this branch, release binary mtime-verified)

- t5_strdtype_differential 11 passed / 0 failed (3 leaf tests + 8
  common helper tests).
- t5_addtype_differential 10/0; t5_numpyexec 10/0; t5_numpy189 11/0;
  t5_detach 11/0 (release, target-strd).
- ap-ce suites: 166 passed / 0 failed (release).
- ap-conform values: 53 cases, 53 passed / 0 failed (tier-0,
  `--impl '<bin> run'`).
- Reproduction: PAST-CTOR-WALL + DTYPES-REGISTERED 16 on 3/3 runs.

## Files (fix-t5-strdtype)

- crates/ap-ce/src/exports_pyfunc.rs (is_dtypemeta_block +
  dtypemeta_descr_instance)
- crates/ap-run/src/ce_bridge.rs (the runtime_pycall dtypemeta face)
- crates/ap-ce/src/exports_pydantic.rs (PyType_IsSubtype foreign
  mro/base-chain walk)
- crates/ap-ce/src/exports_containers.rs (apx_PyTuple_Pack comment +
  the PARKED block arm note)
- crates/ap-cli/tests/t5_strdtype_differential.rs (new; 3 tests)
- plans/antipythony/05-ecosystem-t2/NEXT-T5-STRDTYPE.md (this record)
