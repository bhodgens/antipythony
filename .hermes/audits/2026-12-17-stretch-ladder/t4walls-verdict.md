# Lane sl-t4walls — gh #457 + gh #456 fixes, T4 ladder re-run (2026-12-17)

Worktree /Volumes/tmp/apwt/sl-t4walls @ f3650073, UNCOMMITTED working tree
(never git commit/add per brief; orchestrator gates/commits).
Binary: CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-t4walls release antipythony
+ debug ap-run-eval (rebuilt together — suite pins run against debug helper).

## Fix 1 — gh #457 (tuple over dict-views/deque + Opaque type names)

Files/fns edited:
- crates/ap-run/src/builtins.rs `builtin_tuple` (arm at ~:1899): the Opaque
  arm keeps the <values>/<payload> snapshot drains, and on MISS now falls
  through to the CENTRAL `iterable_of` (interp.rs Opaque route ->
  builtins_modules::native_iter dict-view/deque arms). No per-builtin arms
  added; sum()/unpack/`*`-args inherit automatically.
- crates/ap-obj/src/object.rs `PyObject::type_name` (~:428): new Opaque gate
  `dict_keys|dict_values|dict_items|deque -> self.name` (was "object") —
  fixes the error-text name AND every type() face that rides type_name().
- crates/ap-run/src/builtins.rs `interned_type`: dict-view class payloads
  stamp __module__=builtins + repr_text (CPython `<class 'dict_keys'>` bare);
  "deque" interned Type gets repr `<class 'collections.deque'>`.

## Fix 2 — gh #456 (PEP 585 GenericAlias)

- crates/ap-run/src/methods.rs: NEW `mint_pep585_alias(o,key)` helper:
  Namespace kind, name "GenericAlias", __args__ FLATTENED from the subscript
  tuple, __parameters__ always present (TypeVars collected across all args),
  repr_text `dict[str, int]` (builtins origin bare; `list[()]` for empty).
  Used by the Type arm of subscript_get. UserClass arm: the builtin `type`
  ROOT (kind UserClass in this engine) also routes through the mint, gated
  on metaclass-identity, so `type[int]` matches CPython; user
  `class type:` keeps the placeholder.
- Resubscription arm (Namespace alias): matches "GenericAlias" too, gates on
  NON-EMPTY __parameters__, carries source name + repr.
- Gates widened at classes.rs:~2368 (base-alias), interp.rs:~7146 (PEP604
  classlike), interp.rs:~13206 (alias CALL -> origin ctor + NEW builtin-
  container route through call_builtin; fixes pre-existing
  dict[str,int]() -> '<dict object>' shape).
- isinstance/issubclass: builtins.rs `check_isinstance` + new
  `is_generic_alias_value`/`is_generic_alias_value_pub`; interp.rs
  class_isinstance/class_issubclass guards ->
  "...cannot be a parameterized generic" (oracle-identical bytes).
- Structural equality: ap-obj/src/dict.rs `values_eq` GA arm
  (origin+args) and ap-obj/src/hash.rs `py_hash` GA arm (tuple digest).
- typing.Dict path untouched (typing._GenericAlias Opaque shape preserved).

## Pins (new suites, live-spawn CPython 3.14.7 differential)
- crates/ap-run/tests/gh457_dictview_tuple_differential.rs — 8 cases
  (live views tuple/list/iter/len/bool/repr/type-name, payload shapes via
  m3_dk, dynamic live-view mutation, deque, sum/reduce/unpack inheritance,
  error text, ABC hooks): 16 passed.
- crates/ap-run/tests/gh456_generic_alias_differential.rs — 10 cases
  (__args__ 1/2/3-arg flatten, nested dict[str, list[int]], name/repr,
  get_args/get_origin, isinstance/issubclass rejects, alias() constructs
  origin, eq/hash, PEP604 repr guard): 18 passed.

## Gates run (my target dir)
- ap-run lib 37/0; gh457+gh456 suites 34/0; method_surface_differential
  37/0; classes_differential 42/0; ap-obj all suites 0-fail; ap-cli
  stdlib_modules_differential 60/0; facenames_mid 26/0; fw2_netio 20/0.
- FULL `cargo test -p ap-run`: one FAILED —
  fw2_misc_faces::fw2_misc_pins_vs_cpython_314 (posix_ospath_faces, 257 vs
  the recorded 256 darwin posix names). VERIFIED PRE-EXISTING AT BASE
  (git stash -> same failure; host python 3.14.7 drifted one posix name,
  unrelated to this lane; sl-small sibling owns fw2 pins).
- m5_walls/m8_drains driver diffs vs fresh oracle: all remaining rows
  match tip EXCEPT pre-existing non-target rows (reversed/map/filter over
  consumed iterators — ours eager, oracle lazy; and set-iteration order) —
  NOT introduced here (identical tip-vs-ours diff; logged as known skew).

## T4 ladder re-run (.scratch/t4gate, run_gate.sh ours, NO APX_EXT_DIR)
- F2 wall CLOSED: S1 passes fastapi/_compat/shared.py:43
  tuple(dict-view-keys()).
- F3 wall CLOSED at its root: `dict[str,int].__args__` now len 2; the old
  "Expected two type arguments ... got 1" only re-surfaces transiently when
  a forward-ref arg CANNOT resolve (see next stop) — no longer the stop.
- NEW STOP (exact): S1 still fails, at
  pydantic/_internal/_generate_schema.py:1098 `_resolve_forward_ref` ->
  errors.py:127 `from_name_error`:
  `AttributeError: 'NameError' object has no attribute 'name'`
  (class Schema at fastapi/openapi/models.py:123, field
  `dict[str, 'SchemaOrBool']`).
- ROOT of next stop (measured, NOT fixed per brief): our NameError
  instances carry no `.name` attribute (oracle: e.name == 'SchemaOrBool'
  for eval/lookup NameErrors; e.name None for bare raise). Stdlib-
  reachable: `eval('FooBar')` -> AttributeError on e.name. Fix shape:
  the raise path for name-lookup NameErrors must park name (derived from
  the "name 'X' is not defined" arg or the failing id) on the instance +
  msg. S2-S5 untested behind it (ladder dies in S1).

## Second known residual (documented, not fixed):
- repr(type(int|None)) skew: ours `int | None`/UnionType name vs oracle
  `Union` — pre-existing at tip (leaf-05 era), NOT in #456 scope; the
  union pin guards repr only.
- list[int][int] re-subscription of a CONCRETE alias: ours v0-inert
  (carries repr), oracle raises "not a generic class" — inert-shape gap,
  does not gate the chain (pydantic never hits it on this staging).
