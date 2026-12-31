# [CONFIRMED-NEW] gh #445: name-matched SimpleNamespace readonly reject breaks USER classes named SimpleNamespace

## Severity / blast radius
MED (new regression introduced by #445 itself). Any user-defined class
literally named `SimpleNamespace` — common in test doubles and vendored
shims — can no longer rebind `__dict__` (gets CPython's builtin-only
`AttributeError: readonly attribute`), and the same name-match gates the
del path. The guard should identify CPython's builtin by identity/marker,
not by bare `o.name`/`m.name` string equality.

## Symptom bytes (live-probed 2026-12-18)
```python
class SimpleNamespace: pass
s = SimpleNamespace()
s.__dict__ = {'a': 1}
print('rebind:', s.a, vars(s))
```
- CPython 3.14.7 oracle: `rebind: 1 {'a': 1}` (user class rebinds freely)
- tip debug (sl-verify): `AttributeError: readonly attribute` at line 3
- base ce85c1ef (docsperf): fails differently (no rebind support at all —
  the pre-#445 wall), so this exact reject text is NEW in the campaign.

## Seam
crates/ap-run/src/classes.rs
- ~6528: `t.mro.lock().unwrap().iter().any(|m| m.name == "SimpleNamespace")`
  in the UserInstance `__dict__` rebind arm — rejects on the MRO NAME.
- ~6838 / ~7213 (Namespace kind): `matches!(o.name.as_str(),
  "SimpleNamespace" | "monitoring.events")` — same name-match class.
- interp.rs ~12079 (object.__setattr__ marker arm): same predicate.
Also note these three sites use plain `.lock().unwrap()` on the mro mutex
(4 added sites in diff 7b48878a) where the repo-wide convention everywhere
else in the same hunks is `unwrap_or_else(|p| p.into_inner())` — a panic
vector under any future poisoned-lock path.

## Fix shape
Mark the real builtin once (e.g. a flag on the vendored types module's
TypeObject, or interned-pointer identity against the SimpleNamespace root)
and test that; never the display name. Bump the reject only for the marked
type and its subclasses.

## Acceptance
1. Differential row above byte-exact vs 3.14.7 (user class named
   SimpleNamespace rebinds; the vendored types.SimpleNamespace still
   rejects `readonly attribute` on set, del, and non-dict value).
2. dict_rebind_differential 24/0 stays green (its SimpleNamespace rows
   must pin the VENDORED class, not a same-named user class — add one).
3. Subclass-of-vendored-SimpleNamespace still rejects (oracle behavior).
