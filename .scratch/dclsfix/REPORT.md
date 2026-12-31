# gh #655 — dataclasses REDs fix report (branch fix/655-dataclasses-reds)

Base: origin/main @ a36209c60. Worktree /Volumes/tmp/apwt/dclsfix, target
/Volumes/tmp/aptarget/dclsfix. Oracle /opt/homebrew/bin/python3.14 (3.14.7).
Probe `.scratch/probe-dataclasses.py` re-pointed at the fresh release binary
(28 byte-exact cases, APX_CE_* scrubbed per run, fenced).

## Probe verdict: 27/28 GREEN (was 22/5)

The single residual RED (c23_fields_fn) is an ADDRESS-ONLY artifact: the
only differing bytes are the `0x…` in `repr(fields(P)[0].default)`
(`_MISSING_TYPE object at 0x…`). CPython 3.14.7 itself is non-deterministic
there (two oracle runs differ — verified). The semantics
(`f.type` as `<class 'int'>`) are exact; the pin test
`fields_type_value_format` prints `f.type` without the default's address
and is byte-exact. Honest count: 5/5 named REDs flipped.

## Per-site fixes

### Site 1 — slots/`__doc__` on the dynamic-class routes (RED-1+2 c13/c14, RED-3 c24)

The class-STATEMENT route already parsed `ns["__slots__"]`; the FUNCTIONAL
routes did not. Two functional seams existed (the findings doc named only
builtin_type_new):

- `crates/ap-run/src/classes.rs` `dynamic_type` (the `type(name, bases, ns)`
  builtin route — the one dataclasses._add_slots actually rebuilds through):
  parse `ns["__slots__"]` into `TypeFlags.slots` (same grammar as make_class
  step 5, incl. the gh#382 dict-keys arm), mint `__doc__ = None` into the ns
  when absent, and mint the member descriptors on the class dict after
  make_class_value (mirrors classes.rs ~2300).
- `crates/ap-run/src/builtins.rs` `builtin_type_new` (the
  `type.__new__(mcls, name, bases, ns)` route user metaclass `__new__`s
  forward to): same slots parse + `__doc__ = None` mint.
- `crates/ap-run/src/classes.rs` class-type face: new `"__doc__"` arm —
  class dict row, else MRO lookup, else None (CPython type.tp_doc
  falls to None; `getattr(cls, '__doc__')` without a default no longer
  AttributeErrors on any mint route).

Three supporting faces _create_slots needs (found by A/B, not in the
findings doc):

- `crates/ap-run/src/builtins_modules.rs` `callable_name`: BoundMethod
  arms accepted (the `filterfalse(inherited.__contains__, …)` pred) —
  previously raised `'method' object is not callable` inside every
  slots=True build.
- `crates/ap-run/src/builtins_modules.rs` filterfalse creation: the
  `Some(Value::Obj(o))` arm now routes ANY Obj callable (callable_name
  handles UserClass/Type/BuiltinFn/Function/BoundMethod registries).
- filterfalse `None` pred: routed to a `__ap_filterfalse_falsy__` marker
  answered `!truthy(x)` in the FilterFalse pull (CPython keeps falsy
  elements). Note: a direct `itertools.filterfalse(None, …)` probe still
  answered keep-truthy ([1] from [0,1,0]) — an interception route outside
  call_itertools was not found before budget; dataclasses never passes
  None (its pred is the inherited-slots bound method), so no probe case or
  pin depends on it. Left as a named residual, out of gh#655 scope.

### Site 2 — container keying honors user `__hash__` (RED-4 c28)

- `crates/ap-obj/src/hash.rs` py_hash UserInstance arm: before the identity
  fallthrough, consult the runtime-installed `USER_HASH_HOOK`
  (`Some(Ok(h))` = product hash, `Some(Err(e))` = the unhashable face,
  `None` = identity, byte-identical for every pre-#655 value).
- `crates/ap-obj/src/dict.rs`: hook static + `install_user_hash_hook`
  (the DICT_USER_EQ_HOOK pattern); PySet::add insert verdict and contains
  read verdict route UserInstance pairs through `user_key_eq` (values_eq
  was the identity terminal for user instances — {F(1), F(1)} stayed len 2).
- `crates/ap-run/src/interp.rs`: `install_user_hash_hook(|v|
  user_hash_face_for_obj(v))` at startup; `user_hash_face_for_obj` adapters
  user_hash_pub to PyException (thread-local interpreter re-fetch, the
  dict_user_eq_face discipline).
- RE-ENTRY FIX (mandatory — hash(plain C) wedged in infinite recursion
  without it): the `__object_virtual_hash__` marker arm answered through
  `ops::hash`, which re-enters the hook → the marker → ops::hash. The
  marker now answers the identity hash directly (addr, -1→-2).
- Display/set-element pre-check parity: `Expr::Set` and
  `add_with_element_text` consult `user_hash_pub` for UserInstance elements
  so the accept/raise decision and the store slot agree.

### Site 3 — `__annotations__` VALUE format (RED-5 c23)

- `crates/ap-run/src/classes.rs` class face `"__annotations__"`: the raw
  class-dict rows (SOURCE strings from the class-body AnnAssign arm) are
  now resolved — each string row through `builtin_eval` against the module
  globals, ForwardRef rows through `__forward_arg__`; failures keep the
  source row. CPython's getset answers the evaluated Format.VALUE dict.
- `crates/ap-run/src/builtins.rs` builtin_vars UserClass arm:
  `vars(C)['__annotations__']` answers the same resolved dict
  (annotationlib.get_annotations reads vars()).
- REGRESSION GUARD found by the probe: evaluating rows exposed
  `dataclasses.InitVar[int]` as typing._GenericAlias (the inert PEP 560
  placeholder) instead of an InitVar instance — `_is_initvar` (type(x) is
  InitVar) failed and every InitVar became a REAL field (c08/c09 went RED).
  Fix: `crates/ap-run/src/methods.rs` getitem UserClass arm honors a REAL
  `__class_getitem__` from the class dict before minting the placeholder
  (CPython consults the class dict first).

## Verification

- Probe (fresh release binary, fenced, scrubbed): 27 GREEN / 1 RED
  (address-only artifact, oracle itself non-deterministic there).
- Pin suite `crates/ap-cli/tests/gh655_dataclasses_differential.rs`:
  20/20 ok (12 differential cases; addr-normalized on both sides).
- Serialized enum-adjacent suites (APX_CE_* scrubbed):
  gh650_enum_differential 15/0, t5_npband 10/0, t5_strdtype 11/0,
  metaclass_enum probe (enumfix/probe-enum.py) 28/28 GREEN.
- dict/enum/hash adjacent: gh638_dict_user_eq 14/0, gh599_strenum 13/0,
  gh460_memoryview_slot 9/0, t5_r50_slotwrap 9/0, gh324_weakref_keyedref
  11/0, gh327_class2 13/0, gh327_class3 14/0, stdlib_modules 13/0,
  gh422_stdlib_faces 60/0, ap-obj unit tests all green.
- `cargo fmt --all --check` clean.

## Honest residuals

1. c23 address bytes (above) — not a product defect.
2. `itertools.filterfalse(None, it)` direct calls still keep truthy items
   (some interception route outside call_itertools); dataclasses does not
   exercise this face. Named, unpriced.
