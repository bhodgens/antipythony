# NEXT-T5-SCALAR — session record (the scalar-construction wall passed —
# int()/float() unwrap __value__ on the CE PyNumber faces + the runtime
# builtins; the chain advances past InitOperators identity packing; the NEXT
# stop is classified)

Date: 2026-12-06. Branch fix-t5-strdtype (worktree
~/.git/worktrees/fix-t5-strdtype, CARGO_TARGET_DIR target-strd — the
leaf-specific target dir; the INHERITED shell CARGO_TARGET_DIR
(~/…/fix-189/target-f189) must be overridden or the fence suites resolve a
foreign worktree's binary). Base: fix-189 tip 1bda76a3 (fast-forwarded;
this worktree IS on the fix-189 lineage). One heavy cargo lane,
CARGO_BUILD_JOBS=4.

## Verdict (chain advance)

`import numpy` on the release binary NO LONGER stops at the classified
"int() argument must be a string or a number, not 'object'" wall. The
exec slot advances THROUGH the InitOperators scalar-construction band
(int()/float() conversions of the __value__ wrappers) into the identity
packing face:

- Wall (this leaf's target): PyNumber_Long's `other` arm TypeError'd —
  numpy's _get_initial_from_ufunc (via _PyArray_NewLegacyWrappingArrayMethod)
  feeds our foreign-token scalar WRAPPER (the classes.rs
  is_foreign_class_token instantiate arm's UserInstance parking the
  construction arg under __value__) to PyNumber_Long, whose to_value
  answered an Opaque ('object'). GONE (3/3 stable).
- NEW STOP (3/3 stable, APX_CE_TRACE): `OverflowError: Python integer -1
  out of bounds for <foreign object at 0x…fc0>` — the %S formats the
  descr-instance block our dtypemeta face minted (ob_type = the
  UInt8DType dtypemeta). numpy's identity packing (GetDefaultIdentity
  -> PyLong -1 -> _PyArray_Pack -> descr setitem family
  _UBYTE_safe_pyint_setitem et al) walks the descr's C fields; our ZEROED
  descr instance leaves the f-tables/arr_setitem routing NULL and the
  unsigned range check fires on the -1 identity instead of CPython's
  low-byte wrap. The import still FAILS; the gate pins the wall advance
  + the registration band.

## Root cause + the faces (this leaf)

CPython: np.int64(5) constructs through the descr metaclass tp_new and
returns a REAL int64 scalar whose nb_int IS PyLong's own — every later
int()/float() on it reads the scalar directly. Ours: the t5-addloop
instantiate arm (classes.rs:5574, is_foreign_class_token) returns a
plain UserInstance with the arg parked under __value__; the CE
PyNumber_Long face (exports_t5r4.rs) unwound that to an Opaque and
TypeError'd.

- crates/ap-ce/src/exports_t5r4.rs — `unwrap_scalar_wrapper` +
  `number_value_of`: a UserInstance carrying a SCALAR (Int/Float/Bool)
  under __value__ answers THAT value; non-scalar/missing payload
  passes through unchanged (error faces keep their CPython texts).
  Wired into PyNumber_Long AND PyNumber_Float (the band's operand
  face). The [t5scalar] FAIL-arm diagnostic (trace-gated) stays — it
  named the operand face for this leaf and costs nothing un-traced.
- crates/ap-run/src/builtins.rs — the pure-Rust int()/float()/bool()
  constructors read the same __value__ scalar off UserInstance args
  (the script-side shapes: int(np.int64(5))==5, float(1.5), bool
  truthiness incl. bool(np.int64(0))==False — Int 0 falsy, CPython
  semantics). Non-scalar payload keeps the exact TypeError.
- crates/ap-cli/tests/t5_strdtype_differential.rs — pin 3's stops
  tuple extended: the scalar-construction stop text is now a
  must-NOT-appear (the chain must be past it), alongside the ctor +
  AddLoop texts.

## Differential pin

t5_strdtype_differential pin 3 (strdtype_dtypemeta_face_shapes) — the
exec-slot chain must be past ALL THREE walls (ctor, AddLoop tuple,
scalar-construction int()); the family's next stop is the identity
packing face (not pinned as a must-appear — the leaf convention pins
the wall ADVANCE, never the incoming stop text, per the
NEXT-WALL discipline).

## Gates (this branch, release binary mtime-verified target-strd)

- t5_strdtype_differential 11 passed / 0 failed.
- t5_addtype 10/0; t5_numpy189 11/0; t5_numpyexec 11/0; t5_detach
  10/0 (the 9/1+NotFound face in the first run was the inherited
  CARGO_TARGET_DIR pointing at the fix-189 worktree — env artifact,
  not a regression; re-run green with the worktree-local dir).
- ap-ce suites: 168 passed / 0 failed (25 suites).
- ap-conform values: 53 cases, 53 passed / 0 failed (tier-0,
  --impl '<bin> run').
- Reproduction: the scalar TypeError gone; NEW STOP = `OverflowError:
  Python integer -1 out of bounds for <foreign object at 0x…>` under
  APX_CE_TRACE, 3/3 consecutive runs; zero "int() argument" and zero
  "Info must be a tuple" occurrences.
- Byte-exactness of the shapes: the wrapper read-through matches
  CPython 3.14.7 for int(np.int64(5))==5 / float(np.float64(1.5))==1.5
  / bool truthiness (probed on the runtime-shape twin; the numpy-side
  differential is blocked by the remaining import wall, per the
  NEXT-WALL convention).

## The NEXT STOP (evidence; classified)

Wall: numpy's LEGACY-DESCR C-FIELD population. The identity packing
chain (PyUFunc_GetDefaultIdentity -> PyLong(-1) -> _PyArray_Pack ->
descr->f arr setitem _UBYTE_safe_pyint_setitem) range-checks the
identity against the descr's dtype width and formats the descr with
%S. Our dtypemeta_descr_instance (exports_pyfunc.rs:220) mints a
ZEROED basicsize-window block — the DescrCheck passes (ob_type word =
the dtypemeta) but every C-field walk numpy does next (type_num,
elsize, alignment, the f arr-ops/arr_setitem tables at +0x3c8,
metadata pointers) reads 0. The unsigned-identity face needs the
descr instance to carry at least: type_num (selects the
*_safe_pyint_setitem family), elsize, and a plausible f-table pointer
(or the identity pack must answer through a served face BEFORE the
raw C walk). Classified LANDABLE but priced ABOVE one arm: the f-table
pointer cannot point at our Rust faces (numpy indirect-calls through
it with C signatures); the realistic face is (a) populating
type_num/elsize from the dtypemeta's own static descr template (numpy
wires singleton->descr on the legacy wraps — read the wrapped
descriptor's fields instead of zeroing), or (b) intercepting
PyArray_Pack itself for descr-instance operands. NOT structural (same
layout-backed-block family as gh #100/#103; evidence: the static
descr template exists on every legacy wrap numpy itself built).
Entry point: APX_CE_TRACE on the import, break
dtypemeta_descr_instance; read the legacy wrap's singleton descr
fields (numpy's dtypemeta_wrap stores the template descr at the
singleton offset 0x3A8) and mirror type_num/elsize/f into the mint.
NUMPY-OK remains the kill-criterion; expect 1-2 more LANDABLE walls
after identity packing (ndarray machinery, SetItemObject on dicts).

## ROOT-CAUSE CORRECTION + FIX DESIGN (2026-12-06, this session —

## disassembly + numpy-2.4.3-source grounded; the fix is a FOLLOW-UP

## leaf, no code landed here)

The "zeroed descr instance NULL C-fields" hypothesis in the section
above is WRONG about the operand. APX_CE_TRACE on the live import:

    [t5df] PYCALL-UNMINTED callable=0x10935d828   x6
      2: _PyObject_CallFunctionObjArgs
      3: _get_initial_from_ufunc
      4: _PyArray_NewLegacyWrappingArrayMethod
    [t5docstr] UNMINTED-ID h=0x109359218 ob_type=0x84afc2800
      tp_name=Some("numpy.dtypes.Int64DType") words=["0x50000c0000000",
      "0x84afc2800", "0x10935d828", "0x7003d6c69", "0x0", "0x8", "0x8", "0x0"]

h=0x109359218 is the Int64 SINGLETON DESCR (kind/type chars
'i'/'l'/'|' packed in word3, elsize/alignment words 8/8); its typeobj
word (@+0x10) = 0x10935d828 = numpy.int64 THE SCALAR TYPE
(PyLongArrType_Type). The PYCALL callable IS 0x10935d828 — numpy is
calling np.int64(-1), NOT packing through our zeroed descr mint.

numpy 2.4.3 legacy_array_method.c get_initial_from_ufunc:287-311:
identity = PyLong(-1); for UNSIGNED descriptors[1]->type_num +
PyLong_CheckExact(identity), numpy converts identity via
PyObject_CallFunctionObjArgs(&PyLongArrType_Type, -1) — a REAL
np.int64 scalar holding -1 — and then PyArray_Pack(descr0, initial,
that scalar). Pack (array_coercion.c:480) -> discover_dtype ->
Int64 (np.int64's scalar_type mapping) -> tmp_descr = Int64 ->
NPY_DT_CALL_setitem(Int64, -1) stores -1 cleanly ->
npy_cast_raw_scalar_item(Int64 -> UBYTE) low-byte truncates to 0xFF =
ALL-ONES. That is CPython's by-design -1->all-ones semantics for
bitwise ufunc identities (the "hack" comment at :292).

OUR runtime: the np.int64(-1) call lands in runtime_pycall ->
classes.rs foreign-token instantiate arm -> a __value__ UserInstance
wrapper. numpy's discover_dtype can't classify it (returns Py_None),
Pack falls to NPY_DT_CALL_setitem(UBYTE_descr, wrapper) -> the
wrapper eventually reaches our CE PyNumber_Long face, which the
scalar leaf taught to UNWRAP __value__ -> a real PyLong(-1) handle ->
numpy's own UBYTE_safe_pyint_setitem(PyLong(-1)) (arraytypes.c.src
:289-310) -> wraparound flag -> OverflowError "Python integer -1 out
of bounds for %S". numpy's own C code is the one raising; nothing in
our descr mint is consulted on this path.

### Fix design (one face, pattern-side, LANDABLE)

In the dtypemeta face (crates/ap-run/src/ce_bridge.rs:195 block) add
a scalar-construction arm BEFORE the descr-instance mint: when the
call carries exactly one numeric scalar arg (Int/Float/Bool Value)
and the dtypemeta is a non-parametric NUMERIC legacy wrap (gate: the
singleton descr's kind char at +0x18-byte0 in 'iufb' or the
NPY_DT_NUMERIC flag at +0x3C0), answer from_value(that scalar) — a
REAL PyLong/PyFloat handle. Byte-exactness argument: PyArray_Pack on
a raw PyLong(-1) with the UBYTE descr takes discover -> int IS a
known scalar type of the SIGNED Int64 DType
(dtypemeta.c:signed_integers_is_known_scalar_types) -> tmp_descr
Int64 -> setitem(-1) clean -> raw low-byte cast -> 0xFF: the same
bytes CPython's np.int64(-1)-scalar route produces. The identity
values are only ever -1/0/1, so genuinely out-of-bounds values never
reach this face; if any ever did, numpy's OWN safe_pyint_setitem
range checks fire (CPython-exact OverflowError preserved — no bypass
of numpy's checks). No-arg calls (use_new_as_default, args=NULL)
keep the existing descr-instance mint contract.

Known accepted divergence (record for pydiff, same family as the
token-repr posture): repr(np.int64(-1)) on ours would print -1 not
np.int64(-1) until the scalar-type faces mint real scalar instances;
numpy's import path never formats the identity, so the import gate is
unaffected.

### Correction to the prior classification

The descr-instance C-field population face (a)/(b) above is NOT the
blocking wall for the import chain — the zeroed descr mint is only
exercised by use_new_as_default (no-arg calls), which completed
before this wall. Keep it as a documented face for any future
consumer that dereferences the minted descr's fields; the identity-
packing wall itself is the scalar-type-call face above, priced ONE
ARM (cheap). Still NOT structural.

## Note for the orchestrator (the in-flight tuple leaf)

The parked PyUFunc_AddLoop tuple-layout faces in exports_containers.rs
(pack/list/New/GC-New/IsSubtype/RichCompare/TypeRef) are a SEPARATE
in-flight leaf — this leaf did NOT touch exports_containers.rs
tuple-layout regions and needs no tuple faces. No coordination
conflicts: this leaf's files are exports_t5r4.rs, builtins.rs
(ap-run), and the strdtype differential test only.

## Files (fix-t5-strdtype, this commit)

- crates/ap-ce/src/exports_t5r4.rs (unwrap_scalar_wrapper +
  number_value_of; PyNumber_Long/Float operand faces; the t5scalar
  trace diagnostic)
- crates/ap-run/src/builtins.rs (int()/float()/bool() __value__
  read-through arms)
- crates/ap-cli/tests/t5_strdtype_differential.rs (pin 3 stops tuple)
- plans/antipythony/05-ecosystem-t2/NEXT-T5-SCALAR.md (this record)

## Continuation leaf (2026-12-06, same worktree, session 20261206_115553)

The scalar-construction arm itself landed this session (inherited WIP
reviewed + corrected; full LLDB ground truth on the live image). Files:
crates/ap-run/src/ce_bridge.rs (runtime_pycall scalar-type ctor arm —
GATE0-3 + mint_pylong_layout_block numpy-scalar mint ob_type = the
intercepted scalar-type block; the dtypemeta construct arm answers
singleton descr for legacy non-parametric wraps and the StringDType
descr-instance mint otherwise; the class-VALUE call face answers the
registered dtypemeta block's singleton), crates/ap-ce/src/exports_pyfunc.rs
(heaptype_tp_new token tp_new face: raw-value arm for the ONE-numeric-arg
identity-packing shape, empty-tuple/args-NULL singleton arm with the
(name -> dtypemeta block) registry read + descr plausibility gate;
heaptype_tp_alloc instance mirror of the singleton descr C-fields
elsize/alignment/flags/type_num/f — NEVER 0x18..0x30, the inherited
mirror overwrote tp_name with singleton+0x18 and NPY_DTYPE(descr)
dereferenced the CString = the PyArray_Pack+100 SIGSEGV;
dtypemeta_descr_instance), crates/ap-ce/src/state.rs
(dtypemeta_class_blocks registry + last_dtypemeta_block hint,
last-segment matching), crates/ap-ce/src/value_conv.rs (to_value
classify-time registration incl. the UNMINTED foreign DType-class
blocks and the CamelCase scalar->Class aliases).

### Verdict

- values corpus 53/53 (green, both before and after this leaf's final
  build — the non-negotiable baseline holds).
- t5_numpy189_differential 11/0, t5_detach_differential 10/0 GREEN.
- REGRESSIONS vs baseline (all my change, all in the numpy-import
  probe suites): t5_strdtype 8/3 (baseline 11/0: strdtype_legacy_band_
  still_registered, strdtype_exec_gets_past_ctor_wall,
  strdtype_dtypemeta_face_shapes now fail — the import chain now
  SEGFAULTS deeper, before printing the registered-band count),
  t5_addtype 9/1 (addtype_exec_gets_past_dtypemata_add_helper_wall),
  t5_numpyexec 10/1 (exec slot). Gate NOT met: the identity-packing
  repro advances 2/3 (the -1 OverflowError is GONE — the arm works —
  but the run ends in SIGSEGV rc=139 at PyArray_Pack+100 5/5 stable
  instead of reaching the next stop).

### NEXT stop (classified, LLDB-grounded)

descr0 at PyArray_Pack is a from_value-minted TYPE TOKEN of the class
(numpy.dtypes.Int64DType, w1 = PyType_Type cell, w6 = noop fn) that
numpy stored as the ufunc's descriptors[0]/singletondescr. Source
path: numpy's default_descr use_new_as_default calls the round-tripped
class token through a face that STILL answers a UserClass mint — the
call shape evades both answering faces (it is neither runtime_pycall's
DTMETA-GATE'd callable — trace shows only StringDType + an unrelated
"\u{6}" token reach that gate — nor heaptype_tp_new with empty args;
the tp_new hit observed at args=0xffffffffb0000000 is the
identity-packing call, correctly answered raw-value). The token mint
is the cached class_token_blocks block (same address every call, 12/12
in LLDB). Fix direction: intercept the token's tp_call
(mint_type_token_block_named's slot family seeds tp_init @0x128 =
noop — seed a DType-aware call face there) OR make from_value refuse
to mint tokens for registered dtypemeta class names (answer the real
dtypemeta block — the identity economy). Priced ONE face (cheap);
still NOT structural. The descr-instance C-field mirror face is
verified working (no more zeroed-mint crashes; the crash descr is the
TOKEN, not the instance).

Constraint respected: exports_containers.rs tuple-layout regions
untouched (git diff --stat: only ce_bridge/exports_pyfunc/state/
value_conv + this doc).
