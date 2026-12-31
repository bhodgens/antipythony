## Verified differential probe (27 cases, 22 GREEN / 5 RED)

Probe: `.scratch/probe-dataclasses.py` (byte-exact stdout+stderr+rc vs /opt/homebrew/bin/python3.14, 3.14.7). Findings: `.scratch/stdlib-dataclasses-findings.md`. Same probe class as gh #650 (enum).

## RED-1+2 c13/c14: slots=True is inert
`@dataclass(slots=True)` classes behave as non-slots. Cause: `builtin_type_new` (crates/ap-run/src/builtins.rs:12491, fn at :12297) hardcodes `TypeFlags{slots: None}` and never parses `ns["__slots__"]` - the class-statement route does it at classes.rs:1817/2300, but dataclasses._add_slots rebuilds via 3-arg `type()` which hits this seam.

## RED-3 c24: make_dataclass AttributeErrors on __doc__
vendored dataclasses.py:1242 does `getattr(cls, '__doc__')`; dynamically-built classes (builtin_type_new seam) carry no `__doc__`. Fix class: mint `__doc__=None` in builtin_type_new (~builtins.rs:12490).

## RED-4 c28: frozen-eq instances don't dedupe in sets
Two equal frozen instances hash equal via `hash(obj)` (hash.rs) but dict/set keying (PyDict::hash_key, dict.rs:1511/872) bypasses the user `__hash__` - py_hash's UserInstance arm (crates/ap-obj/src/hash.rs:317) lacks a user-__hash__ arm and falls to identity hash.

## RED-5 c23: fields()[i].type is a string, not the type
`f.type` answers `'int'` not `<class 'int'>`: the `'__annotations__'` face (crates/ap-run/src/classes.rs:6673) serves raw string rows.

## Cause classes
- 1 engine seam: builtin_type_new slot/ns handling (fixes RED-1+2+3 together).
- 1 hash-class gap: py_hash UserInstance user-__hash__ arm (RED-4).
- 1 annotations face: classes.rs:6673 type-object rows (RED-5).
