# stdfix3 — gh #661/#662/#663 stdlib RED fixes (branch fix/661-662-663-stdlib)

Base: origin/main @ c3dceccd1. Binary: worktree `target-r20/release/antipythony`.
Probes: retargeted copies at `.scratch/stdfix3/probe-*.py` (APX → worktree binary).

## Probe verdicts (before → after)

| Probe | Baseline | Final | Fixed |
|---|---|---|---|
| probe-collections (24) | 18 G / 6 R | **23 G / 1 R** | co09, co14, co15, co18, co19 (co10 = address artifact) |
| probe-json (24) | 15 G / 9 R | **19 G / 5 R** | js05, js07, js09, js11 (js08 behavior fixed; residual = traceback-caret framing) |
| probe-typing (28) | 22 G / 6 R | **25 G / 3 R** | t06, t07, t08 |
| probe-enum (28) | 28 G / 0 R | 28 G / 0 R | no regression |

**Net: 20 REDs → 9 REDs, 11 flipped GREEN.**

## Per-RED fixes

### collections (gh #661)
- **co09 defaultdict.setdefault `__missing__` bypass** — root cause: the vendored
  `defaultdict.setdefault` override consulted `self[key]` (fires `__missing__`,
  stores factory 0). CPython's defaultdict does NOT define setdefault — it
  inherits `dict.setdefault`, whose C path bypasses `__missing__`. Fix:
  `vendored_stdlib/collections.py` override now delegates to
  `dict.setdefault(self, key, default)` (binds the raw virtual — bypasses
  `__missing__`, CPython-exact 7/7).
- **co14 deque `+=`** — new in-place Add arm in `aug_binop_value`
  (interp.rs): extend in place (maxlen trim from the left), return self.
  Plus `"__iadd__"` row in the deque method surface + a
  `collections.deque.__iadd__` dispatch arm (returns self).
- **co15 deque `d[i] = v`** — new store-subscript arm in `subscript_set`
  (methods.rs) writing through the live `<items>` list;
  IndexError `'deque index out of range'`, TypeError
  `'sequence index must be integer, not str'` (byte-exact). New pub face
  `deque_items_list_pub`.
- **co18 OrderedDict `==`** — new dict-backing eq arm in `user_compare_value`
  (interp.rs): both sides dict-derived → order-sensitive entrywise zip
  (OrderedDict semantics); one side plain dict → order-insensitive dict eq.
  Instance handle resolution tries `type_ref` then `class_ref`.
- **co19 OrderedDict popitem message** — vendored `OrderedDict.popitem` raised
  the plain-dict message; now `'dictionary is empty'` (CPython exact).

### json (gh #662)
- **js05 sort_keys comparator** — numeric value compare for Int/Float/Bool
  keys (cmp_ref / partial_cmp) before the type-name fallback; mixed-type
  TypeError face unchanged.
- **js07 default= hook** — new `JSON_USER_DEFAULT` thread_local; `dumps`
  reads `default=`; `dump_value`'s `other` arm consults it first.
- **js09 parse_int= hook** — `JsonParser.parse_int` field; `finish_int` wraps
  the raw token text before any Value mint.
- **js11 `-Infinity`** — THE literal bug: after consuming `-`,
  `parse_lit("-Infinity")` probed at the wrong offset (could never match).
  Now `parse_lit("Infinity", NEG_INFINITY)`.
- **js08 object_hook=** — fully wired (inner-most-first in `finish_object`);
  probe stdout matches. RESIDUAL RED: traceback caret framing when the hook
  raises (oracle shows scan_once frame; apx shows loads frame) — a
  tb_caret frame-fidelity artifact, out of scope.

### typing (gh #663)
- **t06/t07 TypeVar bound/constraints** — the `_typing.TypeVar` ctor parks
  `__bound__` (from `bound=` kwarg, else None) and `__constraints__`
  (positional extras) on the instance; plus repr-only module-qualified
  faces for the TypeVar/ParamSpec/TypeVarTuple interned types
  (`<class 'typing.TypeVar'>`) via the new `MODULE_QUALIFIED_REPR_ONLY`
  table (no metaclass flavor).
- **t08 `__orig_class__`** — the alias mint parks the alias object at
  `slice_parts[2]`; the `_GenericAlias.__call__` arm sets
  `result.__orig_class__` after a successful instantiate.

## Remaining REDs (named)
- **t12 NamedTuple AttributeError message** — needs the did-you-mean
  suggestion machinery (Levenshtein over dir()); risk of collateral greens,
  deferred.
- **t20 `type[<alias>]` repr / t26 Callable ParamSpec repr** — the repr
  render path for nested aliases was not reached by any of three fix
  attempts (parked repr_text absent on the PEP 585 mint; the `__repr__`
  attr face call did not fire from `arg_type_repr`); needs the real mint
  path identified.
- **js08 residual** — hook behavior correct; traceback caret framing differs.
- **js15 iterencode chunking, js16 JSONDecodeError `__class__` face,
  js23 SyntaxWarning, js24 `__mro__` ValueError parent** — untouched.
- **co10** — address artifact (oracle itself nondeterministic).

## Gates
- All FOUR probes re-run against the fresh worktree release binary: see tables.
- Serialized suites (APX_CE_* scrubbed, release): gh650 15/0, gh655 20/0,
  t5_npband 10/0, t5_strdtype 11/0 — all green, no sibling regressions.
- `cargo fmt --check` clean.
