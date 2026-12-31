# Stdlib differential findings: collections (gh #655 cause-class format)

- Oracle: /opt/homebrew/bin/python3.14 = Python 3.14.7
- Product: target-r20/release/antipythony rebuilt from main @ a29d62a9a (env -u CARGO_TARGET_DIR cargo build --release -p ap-cli --bin antipythony)
- Probe: .scratch/probe-collections.py (24 byte-exact cases: stdout+stderr+rc, fence-run.sh, APX_CE_* scrubbed)
- Verdict rule: byte-exact GREEN only.

## Verdict table

| Case | Verdict | Divergence |
|---|---|---|
| co01_counter_init | GREEN | — |
| co02_counter_most_common | GREEN | — |
| co03_counter_update | GREEN | — |
| co04_counter_arithmetic | GREEN | — |
| co05_counter_unary_neg | GREEN | — |
| co06_counter_zero_count_keys | GREEN | — |
| co07_counter_total_elements | GREEN | — |
| co08_defaultdict_missing | GREEN | — |
| co09_defaultdict_int_setdefault | RED | `setdefault('b',7)` on defaultdict(int) inserts **0** instead of 7 |
| co10_defaultdict_factory | RED (artifact) | `<function <lambda> at 0x…>` pointer differs — address repr, not behavior |
| co11_defaultdict_repr_after_access | GREEN | — |
| co12_deque_basic | GREEN | — |
| co13_deque_rotate | GREEN | — |
| co14_deque_maxlen | RED | `deque(maxlen=n) += str|list` raises TypeError (no `__iadd__`) |
| co15_deque_extend_index | RED | `d[0] = 'X'` **silently no-ops** (no `__setitem__`) |
| co16_deque_remove_reverse | GREEN | — |
| co17_ordereddict_move_to_end | GREEN | — |
| co18_ordereddict_equality_reorder | RED | OrderedDict `==` anything (incl. equal OrderedDict) → False |
| co19_ordereddict_popitem_lastfirst | RED | empty-popitem KeyError msg `'popitem(): dictionary is empty'` vs `'dictionary is empty'` |
| co20_namedtuple_fields_asdict | GREEN | — |
| co21_namedtuple_make_defaults | GREEN | — |
| co22_namedtuple_rename_badfield | GREEN | — |
| co23_chainmap | GREEN | — |
| co24_collections_module_surface | GREEN | — |

**TOTAL: 24 cases | GREEN 18 | RED 6** (co10 is an environmental address artifact; 5 behavioral REDs)

## RED detail + suspected causes (file:line + missing arm)

### co09_defaultdict_int_setdefault — defaultdict.setdefault bypasses __missing__
- Repro (minimal): `defaultdict(int); d['a']=1; d.setdefault('b',7)` → oracle `7`, apx `0`.
- Cause: the native dict-virtual dispatch shadows the vendored override.
  - `vendored_stdlib/collections.py:1662` — `defaultdict.setdefault` is correct (`try: return self[key]` → triggers `__missing__`, line 1657).
  - `crates/ap-run/src/interp.rs:29631-29645` — for `cls.name == "dict"` (defaultdict is dict-derived) `setdefault` is minted as `__ap_dict_setdefault__` on the RAW backing.
  - `crates/ap-run/src/interp.rs:13235-13241` — the `__ap_dict_setdefault__` arm does `d.get(&k)` / `d.set(k, dv)` with no `__missing__` consultation.
- Missing arm: route `setdefault` on a defaultdict instance through the vendored class override (or make the `__ap_dict_setdefault__` arm fire `__missing__` when the key is absent).

### co10_defaultdict_factory — ARTIFACT, not a behavior bug
- Only diff: `<function <lambda> at 0x107dc3270>` vs `0xbc6707810` — ASLR/heap address inside a function repr. Two oracle runs differ the same way. A byte-exact probe cannot pass this class of case by construction; future probes should print `d.default_factory is not None` instead of the repr.

### co14_deque_maxlen — deque `+=` missing
- Repro (minimal): `d = deque([1]); d += [2]` → oracle `[1, 2]`, apx TypeError `unsupported operand type(s) for +=: 'deque' and 'list'`.
- Cause:
  - `crates/ap-run/src/builtins_modules.rs:35045-35057` — the deque opaque method surface lists append/appendleft/pop/popleft/extend/extendleft/clear/rotate/index/insert/copy/reverse/remove/count/`__iter__` — **no `__iadd__`** (and no `__add__`).
  - `crates/ap-run/src/interp.rs:22490` — the in-place protocol then finds no `__iadd__` slot → falls to `eval_binop` → generic TypeError.
- Missing arm: `"__iadd__"` (extend-in-place, honoring maxlen trim via `deque_trim_maxlen`, builtins_modules.rs:11101) in the deque surface list + a `"deque.__iadd__"` dispatch arm near builtins_modules.rs:11760.

### co15_deque_extend_index — deque `d[i] = v` silently no-ops
- Repro (minimal): `d = deque('abc'); d[0] = 'X'; print(d)` → oracle `deque(['X','b','c'])`, apx unchanged `deque(['a','b','c'])`.
- Cause: `crates/ap-run/src/methods.rs:1029-1052` — the deque opaque subscript arms cover `__getitem__` (index + slice) and then a TypeError arm for str keys; there is **no `__setitem__` arm at all**, and the store-subscript path has no deque arm either, so the assignment is dropped without error.
- Missing arm: a `deque.__setitem__` (store-subscript) arm next to methods.rs:1046 that range-checks (`IndexError: deque assignment index out of range`) and writes into the `<items>` list.

### co18_ordereddict_equality_reorder — dict-subclass instance equality fails entirely
- Repro (minimal): `OrderedDict([('a',1)]) == {'a':1}` → oracle True; apx False. Even `od == OrderedDict([('a',1)])` → apx False (m8 repro).
- Cause: the eq binop path for a dict-derived UserInstance receiver never compares dict backings.
  - `crates/ap-run/src/interp.rs:26331/26407` region — `__eq__` slot resolution for UserInstance receivers; no arm says "both sides dict-derived → dict_backing equality".
  - The vendored OrderedDict (`vendored_stdlib/collections.py:1691+`, "v0 dict is insertion-ordered") defines no `__eq__`, so CPython semantics come from `dict.__eq__` — which the product only applies when the receiver is a raw `Value::Dict` (methods.rs eq arms), not a UserInstance wrapping one.
- Missing arm: in the UserInstance `__eq__` fallback, if `dict_backing(lhs)` and `dict_backing(rhs)` both succeed, compare backings (CPython ignores subclass for `==`).

### co19_ordereddict_popitem_lastfirst — wrong empty-popitem message for OrderedDict
- Repro (minimal): `OrderedDict().popitem()` → oracle `KeyError: 'dictionary is empty'`, apx `KeyError: 'popitem(): dictionary is empty'`.
- Cause: `crates/ap-run/src/methods.rs:4165` — the `(Value::Dict, "popitem")` arm hard-codes the plain-dict message; an OrderedDict (dict-derived UserInstance) binds this native arm instead of the vendored override at `vendored_stdlib/collections.py:176` (`raise KeyError('dictionary is empty')`).
- Missing arm: same dispatch-shadowing class as co09 — the instance-method bind must prefer the vendored class `popitem` for OrderedDict (line 1716 is the plain-dict copy; the OrderedDict class body's line 176 is the one CPython matches).

## GREEN notes
Counter (init/most_common/update/arithmetic/unary/zero-keys/total/elements), defaultdict __missing__ + factory + repr, deque append/pop/rotate/maxlen-trim/extendleft/index/remove/reverse/clear, OrderedDict move_to_end + popitem(last=False), namedtuple (fields/_asdict/_replace/_make/defaults/rename), ChainMap (maps/parents/new_child), module surface — all byte-exact vs 3.14.7.
