# interp: PEP 585 builtin generic aliases nest __args__ - dict[str,int].__args__ == ((str,int),) (T4 wall behind the dict-view one)
 PEP 585 builtin generic aliases nest __args__ — dict[str,int].__args__ == ((str,int),) on ours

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
