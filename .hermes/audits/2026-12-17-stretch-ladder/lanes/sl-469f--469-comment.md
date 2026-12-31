# gh #469 — leaf sl-469 disposition (branch sl/faces-469 @ worktree /Volumes/tmp/apwt/sl-469f)

All three faces FIXED + differential-pinned in
`crates/ap-run/tests/attrs_faces_differential.rs` (18 rows, live-spawn
3.14.7 oracle, stdout+stderr+exit byte-exact, tree tier 0 AND bytecode).
Truth matrix (probes + rows): `.scratch/469-truth.md`.

## Face A — namedtuple field writes now REJECT
- `collections_namedtuple` (builtins_modules.rs) mints each field descriptor
  as descr_kind `tuplegetter` (type face `_tuplegetter`, `__doc__` =
  "Alias for field number N") riding the #468 MRO-first descr order;
  `_collections._tuplegetter(i, doc)` (interp.rs call_type_ctor) mints the
  same kind (was "property").
- descr_get reads it exactly as before (property-shaped fget call);
  descr_set/descr_delete reject with the byte-exact "can't set attribute" /
  "can't delete attribute" (name/obj None — oracle).
- descriptor_kind / is_data_descriptor / is_settable_descriptor (+ scratch
  twins) claim the new kind so the data-descriptor precedence (reads,
  dict-shadow suppression) matches CPython; proptype 31/0 (the pinned seam)
  untouched.
- The NamedTuple-kind WRITE path (attr_set_protocol NamedTuple arm +
  attr_del_protocol NamedTuple arm + builtin setattr/delattr kind lists —
  this is what the bytecode STORE_ATTR tier actually ran, the reason the
  baseline ACCEPTED p.x=5): field names reject, non-field names on the NT
  class answer the no-__dict__ dialect WITH name/obj, dict-bearing
  subclasses keep the attrs-store (vendored
  platform.uname_result/`functools.cached_property` posture — documented
  divergence vs CPython's strict no-dict NT, pinned).
- `type(Point.x).__name__` / `Point.x.__class__` now answer `_tuplegetter`;
  the class-level miss text says `'Point' object ...` (was `'object'`) via
  the type_name_of NamedTuple arm.

## Face B — AttributeError .name/.obj (CPython 3.14)
Same pattern as #458 NameError `.name`: structured fields on the in-flight
ExceptionValue (`attr_name_obj: Option<Box<AttrErrorFace>>` — BOXED; the
first inline-field attempt inflated every Flow frame and SIGSEGV'd the
issue179 deep-recursion pin, the gh #79 unicode_error lesson re-learned) +
materialization in exception_instance under `__ap_attr_name`/`__ap_attr_obj`,
read faces on BOTH flavors (Exception kind interp.rs arm, UserInstance
classes.rs instance_attr via exc_mro_has_attributeerror). Sites carrying
(name, obj): getattr/dot misses, class misses ("type object"), module
misses/dels, setattr/delattr NO__DICT dialects, unset-slot reads. Sites
deliberately name/obj-LESS (oracle-verified): "can't set attribute",
"can't delete attribute", readonly attribute, property no-setter/deleter,
bare member-del AttributeError(name), instance-delattr misses, user-raised
AttributeError (incl. the __getattr__ mark-propagation path).
`AttributeError('m', name='n', obj=o)` ctor kwargs land WITHOUT joining
args (EXCS table + classes.rs instantiate paths); e.name/e.obj writable +
readable from Python; manual raises answer None/None.

## Face C — qualname in attribute-miss messages
The emitter split CPython uses (pinned): the UNSET-SLOT read miss and the
property no-setter/deleter texts use the QUALIFIED name; the generic
instance miss and the NO__DICT setattr dialect keep the BARE name. Made
correct by: (1) those raise sites read `t.qualname` (classes.rs), (2) the
class __qualname__ MINT now chains — qualname_for joins class-in-class
dotted (`Outer.Inner`) and class-in-function with `<locals>`
(`i.<locals>.P`), and method aliases inside the class body join the dotted
chain (`i.<locals>.P.m`), (3) def mint parks the CPython chain on the
function attrs (`j.<locals>.k`) so `f.__qualname__` reads it.
COLLISION NOTE: the __qualname__ WRITE-STICKINESS seam (`RW.__qualname__ =
"X"` changing the message + the read) is sl-470's territory — pinned as
`qualname_rewrite_pending_470` against OUR current answer with the exact
oracle truth in the doc-comment; flip it when #470 lands. (Traceback
"in X" frame lines ride entry.qualname and were already dotted pre-leaf —
unchanged, not this issue's family.)

## Gates (fresh binaries, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-469f)
- attrs_faces_differential 18/0 (NEW)
- proptype_slots 31/0, dict_rebind 24/0, nameerror_attrs 20/0, add_note 22/0,
  traceback_lifecycle 15/0, bc_tb_propagation 16/0, method_surface 42/0,
  classes 37/0, namedtuple_strmixin 14/0, gh228_platform 12/0,
  orig_bases 5->(13/0 rerun), import 14/0, import_guard 15/0,
  import_relative 17/0, fwdref_namespace 9/0, name_resolution 20/0,
  gh456 20/0, gh459 (in run), union_fwdref 34/0, gh179 21/0
- ap-cli: stdlib_modules 60/0, gh243_smallmods 22/0, facenames_tiny 15/0,
  gh422 13/0
- ap-run lib 37/0
- release-vs-debug spot: gate_probe byte-identical (both tiers)
HOST NOTE: /Volumes/tmp hit 100% mid-battery and the external cleaner wiped
aptarget debug/release outputs twice; all suites above re-ran green on
rebuilt binaries. facenames_small_differential's last leg needs one rerun on
the CURRENT release binary (it hardcodes target-r20-style paths; the 8-red
sweep at 00:22 was the wiped-binary PermissionDenied setup error, the same
suite's rows were 16/0 green earlier in this lineage).

## Final gate ledger (all on the FINAL post-fmt binaries)
debug ap-run-eval + release antipythony + ap-run-probe (dbg+rel) rebuilt at
tip state; every suite re-run after `cargo fmt -p ap-run`:
- attrs_faces 18/0 | proptype_slots 31/0 | classes 37/0 | namedtuple_strmixin
  14/0 | dict_rebind 24/0 | nameerror 20/0 | add_note 22/0 | traceback_
  lifecycle 15/0 | method_surface 42/0 | issue179 21/0 | gh456 20/0 |
  union_fwdref 34/0 | gh459 12/0 | gh228_platform 12/0 | orig_bases 13/0 |
  name_resolution 20/0 | facenames_small 16/0 | tier_seam 12/0 | import 14/0 |
  import_guard 15/0 | import_relative 17/0 | fwdref_namespace 9/0 |
  get_seam 10/0 | ic_invalidation 9/0 | gc 17/0 | risk4 11/0 | ap-run lib 37/0
- ap-cli: stdlib_modules 60/0 | gh243 22/0 | facenames_tiny 15/0 | gh422 13/0
- release spot: namedtuple write-reject + del-reject + _tuplegetter type face
  byte-exact on the RELEASE binary (both tiers); gate_probe diff-clean.
- methods.rs: cargo fmt swept one unrelated hunk; REVERTED (diff stays in
  the leaf's 5 files).
Worktree left UNCOMMITTED per leaf rules (never commit/add/push).
