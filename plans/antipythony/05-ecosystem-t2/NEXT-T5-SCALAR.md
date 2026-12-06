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
