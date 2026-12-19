# interp: `tuple(dict_view)` / `tuple(deque)` raise "'object' object is not iterable" — T4 leading wall (leaf-05 gate)

**Found by**: stretch-ladder leaf 05 (T4 fastapi gate) @ merged tip f3650073,
binary /Volumes/tmp/aptarget/sl-t4/release/antipythony.
**Pre-existing on trunk** (reproduces identically with the sl-buftier trunk
binary cb242eeb and with NO staging env at all — pure stdlib).

## Exact symptom (stdlib-only minimal repro, drivers/m3_dk.py + m5_walls.py)

```python
d = {'a': 1, 'b': 2}
tuple(d.keys())      # ours: TypeError: 'object' object is not iterable
list(d.keys())       # ours: OK ['a', 'b']
tuple(d.values()); tuple(d.items())   # same FAIL
import collections
tuple(collections.deque([1, 2, 3]))   # FAIL  (list(...) OK)
type(d.keys()).__name__               # ours: 'object'  (oracle: 'dict_keys')
type(collections.deque()).__name__    # ours: 'object'  (oracle: 'deque')
```
CPython 3.14.7 oracle arm (same drivers): all rows OK, exit 0.
`iter(view)`, `for k in view`, `len(view)`, `isinstance(view, KeysView)` all
work on ours — only the generic-iterable drain inside `tuple()` (and the
type name) is missing.

## Root cause (measured, not guessed)

`builtin_tuple` (crates/ap-run/src/builtins.rs:1892) Opaque arm reads only
`<values>` then `<payload>` snapshot attrs. The live dict views minted by
`make_dict_view_of` (builtins_modules.rs:39270) store ONLY the `<dict>`
back-pointer (no `<payload>` when a back-pointer exists, per L05 memperf
change), and `deque` stores `<items>`. Both lookups miss → the arm raises
`TypeError: '<type_name>' object is not iterable`, and because these Opaque
objects have no type override, `type_name()` reports `object`.
`bool()`/`len()` DO have dict-view `<dict>` arms (builtins.rs:1750, 761) —
`tuple()` was simply never wired. `list()` drains via its own view arms,
which is why list() works and tuple() doesn't.

## Where it blocks T4

fastapi 0.165 `fastapi/_compat/shared.py:43`:
`sequence_types: tuple[type[Any], ...] = tuple(sequence_annotation_to_type.keys())`
→ first frame of `import fastapi` (S1). Also blocks
`deque(tuple(d))`-style stdlib paths in the chain's later stages once S1
passes. The pydantic/BaseModel chain itself is GREEN on this tip (see leaf-05
report — the lazy-BaseModel stub wall is a staging artifact of APX_EXT_DIR).

## Fix shape (suggestion, engine-general)

Give `builtin_tuple` (and any generic `iter()`-drain fallback for Opaque
types) the same live-back-pointer resolution `list()`/`len()`/`bool()` use:
`dict_keys|values|items` → re-snapshot from `<dict>` (key/value/item
projection); `deque` → `<items>` copy. Ideally route through the existing
`native_iter` dict_keys arm (interp.rs:6795 comment) so `tuple()`,
`sum()`, unpacking, `*`-args, etc. all inherit the view-iteration face in
one place rather than per-builtin arms.

## Pins to add

Stdlib differential: rows above (tuple/list/iter/len/repr-name) for
dict_keys, dict_values, dict_items (live + payload-only shapes), deque —
byte-exact vs CPython 3.14.7.

