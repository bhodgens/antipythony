Filed from the sl-shim leaf (gh #438 stage-1 work, 2026-12-17). NEW ENGINE WALL, minimal and deterministic.

## Repro (stdlib-only, no imports; /Volumes/tmp/apwt/sl-shim/.scratch/slshim/n5.py)
```python
x = set()
x |= frozenset([1, 2])   # CPython: x stays a set
x.add(3)                 # antipythony: SystemError: bad receiver for pydict fn add (recv=frozenset...)
```
`set -= frozenset` and `set |= set` are fine - the rebind-to-frozenset happens on `|=` with a frozenset RHS (and likely the other in-place ops against Opaque frozenset receivers; sweep the family).

## Blast radius
Blocks executing the REAL pure-py pydantic_core/__init__.py on trunk (its ErrorDetails TypedDict hits typing.py:3277 `optional_keys.add(...)` after `optional_keys |= base_optional(frozenset)` -> `_TypedDictMeta.__new__` SystemError bad receiver). Until fixed, gh #438 stage-1 acceptance (pc.__file__ real, MISSING a Sentinel instance, T4 past the pydantic body) cannot complete - the nested shim half is landed (79f4e86d) and proven.

Reproduces on both trunk binaries (docsperf @ ce85c1ef + sl-wave1).

## Acceptance
- The 4-line repro above prints 3 under antipythony == CPython 3.14.7.
- Sweep set in-place-op arms (ior/isub/iand/ixor/ipush) for Opaque-frozenset RHS symmetry; CPython returns the SAME mutable set object (identity pin).
- Pins in crates/ap-run/tests/ (differential live-spawn), battery: ap-run lib + method_surface_differential + classes_differential + ap-cli stdlib 60.

## Revisit condition
Immediate - gates gh #438 stage-1 + leaf 04 validator work (pydantic body import needs the pure __init__).
