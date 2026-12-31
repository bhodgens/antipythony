# auditfixB #490 — dict_items/dict_values sibling arms for the #481 view matrix

## Finding (CONFIRMED-COVERAGE, fixed)
fbfc35fe (#481) added block-aware set-op arms for dict_keys only;
dict_items/dict_values kept pre-fix behavior on the same & | - (and the
missing ^) rows of the t6 matrix: items/values partners raised the
generic operand TypeError naming the Opaque receiver as 'object'
(CPython names 'dict_items'/'dict_values'), items lost the set-like ops
it has (CPython: ItemsView IS set-like), and keys lost ^ and the
list/str/other-view partners.

## Oracle truth (t6 matrix, live 3.14.7, .scratch/ob/p490m.py — 84 rows)
- dict_keys / dict_items: FULLY set-like — & | - ^ against set/frozenset/
  dict/list/tuple/str and other views; positional elementwise over each
  side's own kind (dict contributes KEYS = CPython set(d); items views
  contribute (k,v) TUPLES; values contribute values passively); result is
  always a plain set. Non-iterable partners (int/None) raise
  `TypeError: 'int' object is not iterable` inside the dunder's set()
  conversion — NOT the operand-type text.
- dict_values: NOT set-like (ValuesView has no nb_and/or/sub/xor):
  every concrete-value partner (set/frozenset/dict/list/int/None/view)
  raises `unsupported operand type(s) for {op}: 'dict_values' and ...`
  with the REAL kind names; it rides passively ONLY through the set-like
  side (keys|values, items&values, values|keys...).
- keys|keys, keys&dict etc. keep their #481 rows (legacy arms untouched
  for all-dict_keys/plain-set & | - combinations — guarded off via
  legacy_covered so the fast block-arms below stay byte-identical).
- set repr ordering is hash-seed-dependent (PYTHONHASHSEED unseeded
  oracle): all pins normalize set rendering via sorted(repr).

## Fix (crates/ap-run/src/interp.rs)
- New `dict_view_kind` / `view_elements` (all three kinds, live <dict>
  back-pointer first, creation snapshot fallback — same resolution as
  view_keys) and `view_elements_of` for the non-view partners.
- New `dict_view_setop(a, op, b)`: the whole view matrix resolves in ONE
  place, consulted at the top of eval_binop ahead of the legacy arms and
  the builtin dunder fallback (whose message names Opaque views
  'object'). Guards: both-non-view = None (zero blast radius); the #481
  all-keys & | - rows = None (legacy block keeps its exact rows);
  non-view Obj partners = None (user __rand__/__ror__ / iterator rows
  stay on the generic walk).
- Items-tuple elements ride the existing Value::Tuple(Gc<Tuple>) mint
  (same shape as the `in`-arm view elements, so hash/eq against literal
  tuples works in eval_compare).

## Pins
New suite gh490_dictview_siblings_differential.rs (4 tests / 44 rows):
items full matrix, values not-setlike refusals, keys sibling rows (^ +
list + int-not-iterable), live-back-pointer dynamic-view rows. All green
against live 3.14.7. Existing gh457_dictview_tuple_differential stays
8-test green (its rows include the #481 keys behavior — unregressed);
set_inplace / face suites unaffected (no arm removals).
