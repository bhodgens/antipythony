# stdlib-functools findings — differential probe vs oracle (Python 3.14.7)

- Probe: `.scratch/probe-functools.py` (24 cases; byte-exact stdout+stderr+rc via fence-run.sh)
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7); Product: `target-r20/release/antipythony`
- Env discipline: APX_CE_* scrubbed before every fenced run.
- Date: 2026-12-29 (MST) · repo main @ a36209c60 · read-only lane, no code changes

## Verdict table

| # | Case | Verdict | Divergence |
|---|------|---------|-----------|
| fu01 | lru_cache basic (+cache_info) | GREEN | — |
| fu02 | lru_cache hits/misses/LRU eviction | GREEN | — |
| fu03 | lru_cache typed=True/False | GREEN | — |
| fu04 | lru_cache maxsize=None | GREEN | — |
| fu05 | lru_cache unhashable arg | RED | TypeError message text |
| fu06 | cache (fib, call counting) | GREEN | — |
| fu07 | partial args/keywords/func | GREEN | — |
| fu08 | partial composition (partial of partial) | GREEN | — |
| fu09 | partialmethod | GREEN | — |
| fu10 | reduce (+empty TypeError) | GREEN | — |
| fu11 | wraps metadata + __wrapped__ | GREEN | — |
| fu12 | WRAPPER_ASSIGNMENTS tuple | GREEN | — |
| fu13 | singledispatch registry keys | RED | registry keys lacks `.keys()`-method |
| fu14 | singledispatch MRO dispatch | GREEN | — |
| fu15 | total_ordering | GREEN | — |
| fu16 | cmp_to_key | GREEN | — |
| fu17 | cached_property (compute-once) | GREEN | — |
| fu18 | cached_property del + recompute | GREEN | — |
| fu19 | cache_parameters | GREEN | — |
| fu20 | recursive lru_cache (fact) | GREEN | — |
| fu21 | module surface (10 names) | GREEN | — |
| fu22 | partial missing-arg TypeError | GREEN | — |
| fu23 | singledispatch registry contents | RED | registry mapping missing registered types |
| fu24 | lru_cache on a method | GREEN | — |

**TOTAL: 24 cases · GREEN 21 · RED 3**

## RED detail + named causes

### fu05_lru_cache_unhashable — wrong TypeError message
- oracle: `TypeError: unhashable type: 'list'`
- apx: `TypeError: cannot use 'tuple' as a dict key (unhashable type: 'list')`
  (rc 0 both — the case catches and prints; message text diverges)
- Two divergences: (a) CPython's lru_cache raise is the bare `unhashable type:
  'list'` form, not the dict-key form; (b) apx's outer type name says `'tuple'`
  (the key tuple lru_cache builds) where the message shape doesn't even apply.
- Cause: `crates/ap-run/src/methods.rs:825` (and siblings :842, :859) — the
  dict-key message template is applied to the lru_cache cache-miss lookup
  path. Missing arm: a cache-lookup-specific raise of `unhashable type:
  '<inner>'` (vendored_stdlib/functools.py lru_cache C-equivalent path).

### fu13_singledispatch — `registry.keys()` object lacks `__len__`
- oracle: `True`; apx: `AttributeError: 'object' object has no attribute '__len__'` (rc 1)
- `wrapper.registry = MappingProxyType(registry)` (vendored_stdlib/functools.py:1015)
  produces a mappingproxy whose `.keys()` is a view (len-able). apx hands back
  a plain `object` face for `.keys()`.
- Cause: `crates/ap-run/src/classes.rs:6911` (mappingproxy façade) — the façade
  exposes read-through for `keys()` but not the dict-**view** type (no
  `__len__` on the returned KeysView). Missing arm: KeysView/ValuesView/
  ItemsView objects with `__len__`/`__iter__`/`__contains__` in the
  mappingproxy attribute surface.

### fu23_singledispatch_register_type — registry omits registered types
- oracle: `["<class 'object'>", "<class 'str'>"]`; apx: `["<class 'object'>"]`
- Dispatch itself works (`f('abc')` → `'str:abc'` byte-exact GREEN on both) —
  so `register()` records the impl somewhere, but the mappingproxy-backed
  `registry` attribute view does not include the entry.
- Cause: `vendored_stdlib/functools.py:997-999` + `:1015` (registry dict →
  MappingProxyType) vs `crates/ap-run/src/classes.rs:6911` (mappingproxy
  façade snapshot). Suspected: the façade snapshots the mapping at wrapper
  creation (before `@f.register(str)` mutates it) instead of holding a live
  reference — reads after registration return the stale/pre-registration
  snapshot. Same file:line family as fu13.

## Cause-file summary (gh #655 format)

| RED | file:line | missing/wrong arm |
|-----|-----------|-------------------|
| fu05 | crates/ap-run/src/methods.rs:825 | cache-path `unhashable type:` raise arm |
| fu13 | crates/ap-run/src/classes.rs:6911 | mappingproxy KeysView `__len__` arm |
| fu23 | crates/ap-run/src/classes.rs:6911 | mappingproxy live-reference (post-register) arm |

Cross-module note: functools is in materially better shape than itertools
(21/24 vs 17/24 GREEN) — consistent with functools being loaded **wholesale
from the vendored CPython source** (`crates/ap-run/src/importer.rs:3975`,
W110/T2 "functools augmentation must be wholesale"), while itertools is a
hand-built native face (`crates/ap-run/src/builtins_modules.rs:6240
build_itertools`). The three functools REDs are all runtime-façade gaps
(mappingproxy/dict-key message), not missing functools semantics — the
vendored-file semantics (lru_cache eviction, typed, wraps, cached_property,
singledispatch MRO) are byte-exact.
