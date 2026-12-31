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

---

# (second draft issue) PEP 585 builtin generic aliases nest __args__ — dict[str,int].__args__ == ((str,int),) on ours

**Found by**: same leaf, unmasked immediately behind the dict-view wall
(apply the one-line `tuple(list(...))` staging patch on
fastapi/_compat/shared.py:43 to reach it — see drivers/probe_t4_via_patch.py
results in ours-patched-ladder.err).

## Exact bytes (drivers/m11_multiargs.py; ours vs CPython 3.14.7 oracle)

```
dict[str,int]   ours: __args__ ((<class 'str'>, <class 'int'>),) len 1  | oracle len 2
tuple[int,str]  ours: __args__ ((<class 'int'>, <class 'str'>),) len 1  | oracle len 2
list[int]       ours: len 1 == oracle (single arg masks the bug)
type(x).__name__ ours '_GenericAlias'  | oracle 'GenericAlias'
repr(dict[str,int]) ours '<_GenericAlias object at 0x...>' | oracle 'dict[str, int]'
typing.Dict[str,int]  ours len 2 OK (typing path unaffected — ONLY the PEP 585
                        builtin `type.__getitem__` alias mints wrong)
```
Ours wraps the whole arg tuple into ONE element: `__args__ = (args_tuple,)`
instead of flattening; plus the alias is typed `_GenericAlias` (typing's
private class name) rather than `types.GenericAlias`, and repr falls back to
the generic object repr.

## Where it blocks T4

fastapi/openapi/models.py:89 `class Server(BaseModelWithConfig)` → pydantic
`_generate_schema._get_first_two_args_or_any` → `TypeError: Expected two type
arguments for <class 'dict'>, got 1` (field `variables: Dict[str, ServerVariable]`
resolves through PEP 585 `dict[...]`). Full traceback: ours-patched-ladder.err.

## Fix shape

`type.__getitem__` (PEP 585) must mint a GenericAlias whose `__args__` is the
FLATTENED arg tuple (CPython typeobject.c `generic_alias`), expose
`__name__` 'GenericAlias', `__origin__`, and repr `dict[str, int]`. Check the
mint site for a stray tuple-wrapping (likely reusing the typing._GenericAlias
constructor which expects `(origin, params_tuple)` semantics differently).

## Repro env (both issues)

worktree /Volumes/tmp/apwt/sl-t4 @ f3650073; binary
/Volumes/tmp/aptarget/sl-t4/release/antipythony;
ANTIPTYHONY_PATH=.scratch/t4gate/site-packages (pure-py pydantic_core from
t3chat/deps_pure), NO APX_EXT_DIR, APX_GC_THRESHOLD=100000000.
Reproduces identically on trunk binary (sl-buftier t4prep cb242eeb) and with
no ANTIPTYHONY_PATH at all (pure stdlib drivers/m5_walls.py).
