# [CONFIRMED] gh #470 name-slot intercept: missing immutable-type guard on set, wrong error shape on del (fix-incomplete)

## Severity / blast radius
LOW-MED. #470 moved `C.__name__ = s` / `C.__qualname__ = s` from dict
parking to a real slot intercept (gh470_name_slot_set) — correct for
heap types, but the intercept fires for NON-heap (static/builtin) types
too, and the delete side was never aligned. `int.__name__ = 'x'` now
"silently succeeds" against a slot that the builtin read faces ignore,
instead of raising CPython's TypeError; `del E.__name__` raises
AttributeError with the mint-time name instead of TypeError with the live
name. Both were wrong pre-#470 (dict parking), but #470 is the commit
that owns this seam now — partial-coverage class (set arm fixed, del arm
and heap-type gate not).

## Symptom bytes (live-probed 2026-12-18, tip sl-verify debug)
```python
try:
    int.__name__ = 'NotInt'
    print('ASSIGNED?!')          # AP tip: ASSIGNED?!  (base: also accepted — pre-existing)
except TypeError as te: ...      # oracle: TypeError cannot set '__name__' attribute of immutable type 'int'
print(int.__name__)              # both: 'int' (write lands on a face nobody reads)

class E: pass
E.__name__ = 'W'
try:
    del E.__name__               # AP tip: AttributeError type object 'E' has no attribute '__name__'
except Exception as ex: ...      # oracle: TypeError cannot delete '__name__' attribute of immutable type 'W'
print(E.__name__)                # AP: 'W' (slot survives the "delete")
```
Probe files: /tmp/auditx/s5.py, p3.py.

## Seam
crates/ap-run/src/classes.rs — `gh470_name_slot_set` (no immutability
check; TypeObject has no static/heap flag consulted) and its two call
sites in attr_set_protocol (~6419 UserClass block, ~6638 late arm). The
attr_DEL path for UserClass `__name__` falls to the generic dict-pop miss
(wrong class + wrong message; CPython type_set_name/type_set_qualname
special-case DEL too, raising TypeError unconditionally: heap types are
NOT deletable).

## Fix shape
1. Gate gh470_name_slot_set on the type being a heap type (payload-minted,
   not an interned static root): reject with
   `cannot set '{name}' attribute of immutable type '{eff_name}'` (TypeError).
2. attr_del on `__name__`/`__qualname__` for ANY type: TypeError
   `cannot delete '{name}' attribute of immutable type '{eff_name}'`
   (CPython disallows delete even on heap types — type_set_name has no del
   arm). Render the LIVE slot name (oracle shows 'W', post-rename).

## Acceptance
1. s5.py / p3.py rows byte-exact vs live 3.14.7 in the
   union_member_identity_differential family (RED-first on tip binary).
2. _TypedDictMeta repair path (the #470 wall) unchanged — heap types keep
   slotting; fastapi S1 ladder stays green.
3. union_member_identity 13/0 + typing suites stay green.
