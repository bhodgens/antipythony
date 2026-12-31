# gh #455 fix — CE exception fidelity: SetObject instance identity + PyObject_Call __init__ dispatch (sl-455)

Both faces landed, pinned as a dual-arm differential leg (`ceexc`) in the
ce-s1 battery.

## FACE 1 — PyErr_SetObject(cls, inst) delivers THE SAME object to `except:`

Root cause chain: `PyErr_SetObject` (ap-ce exports_errtb.rs) parked the
instance in the rich ERRTB side-table only; the S0 machine
(state.rs `ErrState`) stayed a `(class, msg)` pair, and every ap-run
bridge raise path consumed `err_take()` -> `ExceptionValue::msg(class,
msg)` — a remint with no link to the original object (identity lost,
C-set attrs lost, class degraded). Two further defects compounded it:

- `exception_class_of_token` misread a Python-defined class token (a
  type-token/heaptype BLOCK face, not a CeObject) as `Exception`, so the
  SetObject class-patch overwrote the real class name;
- ERRTB's `instance` was stranded whenever a plain `err_set`/
  `errtb_patch_class` rewrite ran after it.

Fix shape:
- `state::ErrState` gains `instance: Option<Value>`; new
  `err_park_instance` (called from `errtb_set_instance`,
  `errtb_restore`'s parked instance, and re-parked across
  `errtb_patch_class`'s err_set rewrite) and `err_take_full()`
  returning `(class, msg, Option<instance>)`. The pair-face
  `err_take()` is byte-identical for every existing consumer (it drops
  the instance, never strands it); string-shaped raises clear it.
- `exports_errtb::exception_class_of_token` routes type-token/heaptype
  block faces through `to_value` + the runtime `class_name_of` seam
  (the block_class_values cache answers the ORIGINAL class Value).
- `ce_bridge`: `take_instance_raise()` replaces the `err_take()+raise()`
  idiom at all C-boundary raise sites (marker calls, tp_init rc!=0,
  NULL returns, row-calls, the import seam incl. G7's unreported-init
  cause); `result_with_error_inst` carries the instance on the
  SystemError cause. The Flow carries `instance=Some(original)`, so
  `exception_instance()` hands the handler the same object (e007
  identity machinery, add_note/notes/`__ap_tb__` all ride it).

## FACE 2 — ce PyObject_Call on a Python-defined class dispatches __init__

Root cause: `from_value` minted a Python-defined class as a no-spec
type-token block and (unlike the G6/exception posture) did NOT park the
class Value; `to_value`'s unminted/foreign-type arm then synthesized a
FRESH UserClass token per crossing. `runtime_pycall` converted that to a
same-named impostor class whose TypeRef had no user `__init__`, and the
call fell through to the t5 foreign-class-token ctor arm — which mints a
bare `__value__` instance and SKIPS `__init__` (the raiseprobe7b shape).

Fix shape: in the no-spec arm of `from_value`, park the ORIGINAL class
Value under the block address (`block_class_values`) for EXCEPTION
classes — the G6 rule already sent exception classes to this arm, so the
scoped insert is minimal: the round-trip now answers the REAL class
(Arc-identical), `runtime_pycall` -> `call_value`'s UserClass arm ->
`classes::instantiate`, which looks up `__init__` through the MRO and
runs it (the pre-existing exception-with-user-`__init__` band). Scoped
to exception classes on purpose: parking EVERY class Value would flip
`is_foreign_type_class_value` and hijack the numpy-t5 `__value__` ctor
face for plain Python classes.

## Pins — tests/ce-s1/ceexc.c + ceexc_driver.py (new battery leg `ceexc`)

Same-source dual-arm (the leaf-10.04/alias38 pattern): the C file builds
via `antipythony build-ext` (antipythony arm) and under
`-DAPX_CPYTHON_BUILD` + apx_cpython_compat.h against CPython 3.14.7
headers (oracle arm). Both committed pins
(`expected/ceexc_cpython314_stdout.txt`,
`expected/ceexc_antipythony_stdout.txt`) are byte-identical, recorded
first-hand this session:

- M1 `PyObject_Call(PyClass, args)` from C RAN `__init__` (flag + attrs)
  and returned `type(inst) is CExc` True (FACE 2);
- M2 `except CExc as e: e is ceexc.last()` True — identity (FACE 1);
- M3 `__init__`-set attrs (str + dict payload) survive to the handler;
- M6 the attribute set IN C on the instance (`cpayload=4271`) survives;
- M4 a Python method resolves on the caught instance (`e.describe()`);
- M5 isinstance through the hierarchy + `type(e) is CExc`.

Pre-existing out-of-scope gap recorded in the driver comments:
`e.args` is MISSING on both the ce route AND the pure-Python route
(user `__init__` -> `ValueError.__init__(...)` super-call doesn't store
args — gh #438 stage-2 family), so the pin deliberately has no args/
str(e) rows.

## Regression gates (all vs the same-HEAD base binary in the sibling worktree)

- ce-s1 battery (full, incl. new `ceexc` leg): **23 passed, 0 failed,
  10 expected-red** on this branch (base on the same tree: 21/1/11 — the
  1 base-fail is `ceexc` itself: FACE 2's fresh-token mint makes the
  base's `raiseit` driver exit rc=1, the pin is the differential proof
  the gap is closed);
- add_note_differential 22/0, traceback_lifecycle 15+bc_tb 16/0,
  nameerror_attrs 20/0, proptype_slots 31/0, dict_rebind 24/0;
- stdlib_modules_differential **60/0**; t5_npband **10/0** (one leg
  flaked under parallel sibling load, green in isolation + final batch);
- ap-ce suite green (28/0 lib + unit targets);
- pydantic_core probe driver output byte-identical base vs fix.

## Files
- crates/ap-ce/src/state.rs (ErrState.instance, err_park_instance,
  err_take_full, G6-arm exception-class Value park)
- crates/ap-ce/src/exports_errtb.rs (park on set_instance/restore/
  patch_class; errtb_take adopts S0 instance; class-token block face)
- crates/ap-run/src/ce_bridge.rs (take_instance_raise at all C-boundary
  raise sites; result_with_error_inst; G7 cause carries instance)
- tests/ce-s1/ceexc.c, ceexc_driver.py, expected/ceexc_*.txt
- scripts/ce-s1-battery.sh (ceexc leg registered, blocking)

No classes.rs/interp.rs edits (sl-470 collision zone untouched).
