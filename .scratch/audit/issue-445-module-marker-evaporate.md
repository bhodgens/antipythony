# [CONFIRMED] gh #445 partial coverage: object.__setattr__(module, '__dict__', d) marker arm still stores-and-evaporates

## Severity / blast radius
LOW-MED. #445 fixed `m.__dict__ = d` on Module receivers (direct
assignment now raises CPython's `AttributeError: readonly attribute`) but
the SAME file's object.__setattr__ marker arm was left with the old plain
store: the write parks under the '__dict__' key in o.attrs while module
attribute reads route through module_ns — the assignment silently does
nothing (no error, no effect). Divergence class: error-state + silent
swallow through a seam the commit explicitly restructured.

## Symptom bytes (live-probed 2026-12-18, tip sl-verify debug)
```python
import types
m = types.ModuleType('mm')
object.__setattr__(m, '__dict__', {'x': 1})
# oracle: AttributeError: readonly attribute   (raises immediately)
# AP tip: silently 'accepted'; m.x -> MISSING  (write evaporated)
m.__dict__ = {'y': 2}
# oracle: AttributeError: readonly attribute
# AP tip: AttributeError: readonly attribute  (the #445 direct arm works)
```
Probe: /tmp/auditx/t1.py.

## Seam
crates/ap-run/src/interp.rs ~12079 (the gh #445 block inside
call_value_inner_impl's object.__setattr__ handler): the rebind gate is
scoped `attr == "__dict__" && io.kind == UserInstance` — Module/
Namespace/BuiltinFn receivers fall to the plain `io.attrs.set(...)`.
classes.rs's Module arm DOES reject (diff-445 hunk @@5933), so the two
write routes disagree. Per fix-wave class 12 ("guard predicates must all
be fixed in one commit"), the marker arm needed the same Module reject.

## Fix shape
In the marker arm, before the plain store: Module receiver + name
`__dict__` -> `raise AttributeError('readonly attribute')`; Namespace
receiver -> route through instance_dict_rebind/readonly split exactly as
attr_set_protocol does (or delegate the whole marker write to
attr_set_protocol, which is the single-source-of-truth endgame).

## Acceptance
1. t1.py rows byte-exact vs live 3.14.7 in dict_rebind_differential
   (RED-first on tip binary).
2. dict_rebind_differential 24/0 unregressed; the pydantic
   object.__setattr__ store-dict shape (UserInstance) unchanged.
