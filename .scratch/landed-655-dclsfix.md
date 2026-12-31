# gh #655 dataclasses REDs FIXED - probe 27/28 (28th = address-only
artifact, oracle itself non-deterministic); landed on main (2026-12-29,
main @ e2072800b)

Landed e2072800b (cherry-picked 6c032819d from fix/655-dataclasses-reds,
linear, fmt-clean, push verified). Orchestrator verified first-hand on
merged main: gh655 pin 20/20, probe-dataclasses 27 GREEN / 1 RED (the
RED is fields()[0].default repr ADDRESS bytes - CPython 3.14.7 itself
is non-deterministic there, two oracle runs disagree; semantics
byte-exact).

## The fixes (3 sites + 4 A/B-found supporting faces)
- SITE 1 (RED-1+2+3): BOTH functional class routes (classes.rs
  dynamic_type - the 3-arg type() route _add_slots rebuilds through -
  AND builtins.rs builtin_type_new) now parse ns[__slots__] into
  TypeFlags.slots, mint __doc__=None, and dynamic_type mints member
  descriptors; new __doc__ class face (dict row -> MRO -> None).
  Supporting faces: callable_name BoundMethod arms, filterfalse Obj
  callable routing, __doc__ inheritance.
- SITE 2 (RED-4): py_hash UserInstance arm consults a USER_HASH_HOOK
  (OnceLock, the DICT_USER_EQ_HOOK pattern) before identity fallthrough;
  PySet::add/contains route UserInstance pairs through user_key_eq.
  MANDATORY re-entry fix: the __object_virtual_hash__ marker answers
  identity directly (the ops::hash route re-entered the hook and wedged
  hash(plain instance) in recursion).
- SITE 3 (RED-5): the __annotations__ face resolves SOURCE-string rows
  via builtin_eval against module globals (ForwardRef via
  __forward_arg__); builtin_vars UserClass arm answers the same dict.
  Regression guard: methods.rs getitem UserClass arm honors a real
  __class_getitem__ before the placeholder mint (InitVar[int] would
  otherwise have evaluated as the inert _GenericAlias and broken c08/c09).

## Gates (all first-hand or leaf-verified + re-run)
Probe 27/28 on merged main; gh655 pin 20/20; gh650 15/0; npband 10/0;
strdtype 11/0; metaclass_enum 28/28; gh638 14/0; gh599 13/0; gh422
60/0; ap-obj units green; fmt clean.

Named residual (priced, out of gh #655 scope): direct
itertools.filterfalse(None, it) answers keep-truthy via an interception
route outside call_itertools. Cleanup done (84G free).
