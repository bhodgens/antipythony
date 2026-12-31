# auditfixB #486 — immutable-type name gate + del shape (gh #470 seam)

## Finding (CONFIRMED, fixed)
`gh470_name_slot_set` fired for static/builtin type faces (no
Py_TPFLAGS_IMMUTABLE gate) so `int.__name__='x'` silently "succeeded"
against a slot nobody reads; `del E.__name__` fell to the generic
class-dict pop miss (AttributeError, mint-time name) instead of CPython's
unconditional TypeError.

## Oracle truth (live 3.14.7 probes, .scratch/ob/p486*.py)
- set static:   TypeError `cannot set '<attr>' attribute of immutable type '<tp_name>'`
  — the str check comes AFTER the gate (`str.__name__ = 5` → immutable text).
- del static:   same SET-shape text (`del int.__name__` → "cannot set ... 'int'").
- del heap:     TypeError `cannot delete '<attr>' attribute of immutable type '<LIVE __name__>'`
  (post-rename face 'W'); the slot SURVIVES the failed delete.
- statics include the builtin EXCEPTIONS (ValueError rejects) but NOT their
  Python subclasses, and NOT Python-defined module exceptions
  (json.JSONDecodeError / _hashlib.UnsupportedDigestmodError /
  _IncompleteInputError are heap in CPython — oracle-probed renamable).
- `type('D',(),{})` and `class int:` shadows are HEAP (must stay renamable)
  → the payload gate is ptr-eq against the object/type roots + builtin_exc
  with __module__ == 'builtins' (+ PatternError, a true C static).

## Fix
crates/ap-run/src/classes.rs:
- `is_static_type_payload(interp, t)` — object/type roots (Arc::ptr_eq),
  builtin_exc whose class-dict __module__ == 'builtins', PatternError.
- `gh470_name_slot_set` gate BEFORE the str check; both call sites pass
  interp now.
- New `name_slot_del_refusal(interp, t, name)` — ANY type's
  __name__/__qualname__ delete → TypeError (set-shape for statics,
  delete-shape with t.eff_name() for heap). Wired into the attr_del_protocol
  UserClass arm BEFORE the dict-pop miss.
- Payload-less ObjKind::Type faces (interned statics): `is_static_type_obj_name`
  name list (all names on it are C static in CPython; builtin exceptions via
  is_builtin_exc_name_pub minus the three heap module exceptions) → refused
  in the attr_set_protocol Type arm, the del Type arm, builtin_setattr and
  builtin_delattr (the del arm keeps the generic TypeError text for names
  outside the list — no silent Ok).
- Adjacent (probe p488b rows): object.__setattr__/__delattr__ with a CLASS
  receiver now answer CPython's `TypeError: can't apply this __setattr__ to
  type object` / `...__delattr__...` in the marker arms (interp.rs) —
  CPython's object.__setattr__ is an instance dict-descriptor, never a
  class route. Vendored stdlib checked: no class-receiver callers.

## Pins
union_member_identity_differential: +gh486_static_type_name_set_rejects,
+gh486_heap_type_del_and_builtin_exc_gate (5→7 tests; suite 15/15 incl.
existing rows — the _TypedDictMeta repair path (t2/t3) stays green: heap
types keep slotting, fastapi S1 ladder unregressed).

## Disclosed out-of-scope remains
- The p486c SN `repr` face and set-repr hash ordering are pre-existing
  representation gaps unrelated to this seam (probes normalize).
