# auditfixB #487 — SimpleNamespace readonly gate: TYPE identity, not bare name

## Finding (CONFIRMED, fixed)
The #445 readonly-`__dict__` reject tested `mro.iter().any(|m| m.name ==
"SimpleNamespace")` (and the `o.name`-string Namespace arms) — a USER
class literally named `SimpleNamespace` (common in test doubles/vendored
shims) got CPython's builtin-only `AttributeError: readonly attribute`
on `s.__dict__ = {...}` where the 3.14 oracle rebinds freely. Same
name-match gated the del path and the object.__setattr__ marker arm.

## Oracle truth (live 3.14.7 probes, .scratch/ob/p487*.py)
- builtin types.SimpleNamespace: set/del/nondict -> AttributeError
  `readonly attribute` (ALL value kinds — the getset declines first).
- SUBCLASS of the builtin: still rejects (descriptor is inherited).
- user class named SimpleNamespace: rebind AND del work normally.
- `type(n).__module__` == 'types' for the vendored face (identity pair
  reachable without loading the module object).

## Fix (crates/ap-run/src/classes.rs + interp.rs + builtins_modules.rs)
- New `sn_readonly_mro(t)`: walks the MRO matching either
  (a) Arc::ptr_eq against the LIVE types.SimpleNamespace root pulled from
    the module CACHE only (new `module_from_cache` — cache-only so an
    attr-set path can never re-enter module materialization), or
  (b) the interning pair `t.name == "SimpleNamespace" &&
      class-dict __module__ == "types"` (what CPython's subclass check
      sees; covers pre-materialization runs).
- Replaced all three #445 name-string gates: UserInstance rebind arm,
  UserInstance del arm, object.__setattr__ marker arm (interp.rs). The
  two plain `.lock().unwrap()` MRO reads the issue flagged (487 seam list)
  are gone with them (now unwrap_or_else(|p| p.into_inner())).
- Namespace-KIND name matches (ModuleSpec/traceback faces keyed on
  o.name == "SimpleNamespace"/"monitoring.events") are KEPT — those are
  native-minted objects, never user classes (the issue's ~6838/~7213
  sites belong to that family; no user-class divergence is reachable
  through ObjKind::Namespace instances).
- Marker arm additionally routes plain-shaped Namespace receivers
  (ModuleSpec-style) through instance_dict_rebind — same split as
  attr_set_protocol (previously fell to the plain store).

## Pins
- proptype_slots_differential: +gh487_user_simple_namespace_rebinds_normally
  (12 rows: user rebind/del/setattr-builtin/objsetattr-marker all work;
  vendored + subclass reject on set/del/nondict; subclass plain attrs OK).
  Suite 23 -> 24 tests, 32/32 rows green.
- dict_rebind_differential: +gh487_vendored_vs_user_simple_namespace_rows
  (issue acceptance #2 — the same-named user class row added).

## Disclosed out-of-scope
- vendored SN `repr(types.SimpleNamespace)` prints the instance-shaped
  namespace(...) face (pure-Python class artifact, pre-existing; p486c
  row not pinned).
