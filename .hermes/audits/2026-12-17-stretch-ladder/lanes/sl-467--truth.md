# gh #467 — Union['X', T] string-arg posture: truth table + measured conversion site

## Oracle truth (live CPython 3.14.7, /opt/homebrew/bin/python3.14; raw probes .scratch/oracle_probe.py, probe2..probe5/probe7/probe13/probe17)

Mechanism: CPython `typing.Union[...]` runs every arg through
`_type_check -> _type_convert -> _make_forward_ref`: a `str` arg becomes
`ForwardRef(arg)` AT CONSTRUCTION (`ForwardRef('X').__forward_arg__=='X'`,
eagerly compiled `__forward_code__`). None -> type(None). Equal members
dedup BY EQUALITY (ForwardRef.__eq__ compares __forward_arg__); a single
surviving arm COLLAPSES to the member itself.

| shape | oracle |
|---|---|
| `Union['X', int].__args__` | `(ForwardRef('X'), int)` — NOT `'X'` |
| `repr(Union['X',int])` | `"ForwardRef('X') | int"` |
| `'X' | int` (bare str PEP604) | RAISES TypeError unsupported operand `|`: 'str' and 'type' (both orders) |
| `ForwardRef('X') | int` / `int | ForwardRef('X')` | valid — `types.UnionType` (annotationlib __or__/__ror__); reprs keep the ForwardRef arm |
| `Union[int,'X',int].__args__` | `(int, ForwardRef('X'))` (dedup keeps first position) |
| `Union['X','X',int]` | `(ForwardRef('X'), int)` (FR dedup via __eq__) |
| `Union[int,int]` | `is int` (collapse) |
| `Union['X']` | `ForwardRef('X')` (collapse; type name 'ForwardRef') |
| `Union[()]` | RAISES TypeError "Cannot take a Union of no types." |
| `Union['X', typing.Union['Y',int]]` | flattened `(FR('X'), FR('Y'), int)` |
| `Union[int,'X'] == Union[int,ForwardRef('X')]` | True |
| `Optional['X']` | `(ForwardRef('X'), NoneType)`; `Optional[Optional[int]]` == `int | None` |
| `typing._eval_type(Union['X',int], {}, {})` | RAISES NameError "name 'X' is not defined" (pydantic defers model) |
| `typing._eval_type(Union['X',int], {'X':str}, {})` | `str | int` (resolves then rebuilds) |
| `isinstance(5, Union['X',int])` | RAISES TypeError arg-2 (FR member reached before match) |
| `isinstance(5, int|ForwardRef('X'))` | True (int matches FIRST — sequential walk) |
| `isinstance('a', int|ForwardRef('X'))` | RAISES TypeError arg-2 (walk reaches FR) |
| `isinstance(u, typing.Union)` (u a union value) | True |
| `dict[str,'X']` (PEP 585) | raw str KEPT (generic_alias.c stores non-type args verbatim — NOT converted at mint; gh459 posture, unchanged) |
| `typing._type_check('X')` | ForwardRef('X') |

## Ours PRE-FIX (tip 3fc7a4b9 binary, .scratch probes)

`Union['X',int].__args__ == ('X', int)` — raw STR rode the union (the
sl-464 T4-ladder probe's "Union resolving 'Header'->str" — the issue's
"str coercion" was RIGHT: the native engine-built union never converted).
`repr` said `str | int`; `args0=='X'` True; equality vs
`Union[ForwardRef('X'),int]` False; `_eval_type` with empty ns returned
the union WITHOUT raising (no FR member to defer on); dedup/collapse/
empty-union raises all absent (Union[int,int] -> `int | int`,
Union[()] -> empty marker); FR arms repr'd `<annotationlib.ForwardRef
object at 0x..>` (marker builders used default_repr); bare `ForwardRef|
int` TypeErrored; isinstance short-circuited False through a str arm
instead of raising.

## Measured conversion site (real cause)

typing runs VENDORED (Python), but `typing.Union` itself is the native
BuiltinFn marker "Union"/"_typing.Union": its **subscription is engine-
handled** — crates/ap-run/src/methods.rs (Value::Obj BuiltinFn, name
"Union") `__getitem__` arm builds the marker directly via
`crate::interp::make_union_pub`, and the executor PEP-604 BitOr arms
(interp.rs eval_binop) build via the private `make_union` — BOTH bypass
vendored `typing._type_check`/`_type_convert`. make_union/_Union arms ARE
the conversion site: no str->ForwardRef wrap existed there. (typing.List
/Optional etc. produce the same marker shape through these two builders,
which is why their str rows were ALSO wrong pre-fix while `_type_check`
itself — called directly from Python — was already right.)

## Fix (engine-side; zero vendored edits)

1. `make_union_pub` (interp.rs; the private `make_union` now delegates to
   it — single conversion site for both builder shapes):
   a. str arms -> `typing._make_forward_ref(str)` (exact CPython seam —
      wraps + eagerly compiles; lazy-resolved ONLY when a str arm exists,
      so the all-types hot path pays nothing and never re-enters the
      importer/lock paths that the 23905 deadlock note warns about).
   b. dedup-by-== via `compare_values_pub` (vendored ForwardRef.__eq__
      governs FR rows; pointer-identity shortcut for same-GC-node arms).
   c. single-arm collapse (lone arg returns the member; post-dedup len==1
      returns it) — Union[int,int] IS int, Union['X'] IS the FR.
   d. repr arms: ForwardRef (UserInstance) arms render through
      `py_str_of` (the vendored `ForwardRef('X')` __repr__), other
      markers keep repr_text-aware default_repr.
   e. None arms stay Value::None in slice_parts (isinstance posture) and
      normalize to NoneType only in __args__ (unchanged contract).
2. methods.rs Union-marker subscript: `Union[()]` -> TypeError "Cannot
   take a Union of no types." (CPython raise before any build).
3. BitOr classlike arm (interp.rs eval_binop): ForwardRef UserInstance
   joins `|` unions (annotationlib __or__/__ror__ posture; the vendored
   stub declares neither, so it's engine-side) — `fr | int` / `int | fr`
   build like types, still TypeErrored for a bare str.
4. isinstance union walks (interp.rs fast path BOTH marker shapes +
   classes.rs value_isinstance): SEQUENTIAL non-type-member posture —
   a ForwardRef arm reached mid-walk raises the arg-2 TypeError (matches
   the Oracle's 5-in-int|fr True vs 'a'-in-int|fr raise asymmetry).
5. classes.rs value_isinstance: union VALUE against the Union marker fn
   answers True (mirrors the interp.rs s026 arm) — WITHOUT this the
   vendored `_eval_type` isinstance(t, (_GenericAlias, GenericAlias,
   Union)) dispatch never recursed into the _Union arms, so
   `_eval_type(Union['X',int], {}, {})` skipped the FR member instead of
   raising NameError (the pydantic-defers-model contract).

## Post-fix truth (diff of all probe scripts vs oracle)

Union str-arg/pipe/nested/dedup/collapse/eval/isinstance/equality rows:
ALL byte-consistent. Remaining probe deltas are PRE-EXISTING documented
skews, out of scope: `type(int|str).__name__` 'UnionType' vs 'Union'
(gh456 pin comment: "the pre-existing tip face — the oracle's vendored-
types name is a separate, documented skew"), engine-wide binop TypeError
dialect ('int' and 'str' vs 'type' and 'str'), ForwardRef __class__ /
member_descriptor renderings (fwdref #463 face).

## Adjacent gaps recorded (NOT fixed this leaf — out of #467 acceptance)

- `type(union).__name__` is 'UnionType' on ours vs 'Union' on the oracle,
  and `union.__class__` answers `<class 'object'>` vs `<class 'typing.
  Union'>` — the gh456 pin comment already documents the tip face ("the
  pre-existing tip face — the oracle's vendored-types name is a separate,
  documented skew"). The engine UnionType interned Type is shared with the
  types.py `UnionType = type(int | str)` derivation; renaming ripples.
- Engine-wide binop TypeError dialect: `'int' and 'str'` vs CPython's
  `'type' and 'str'` for builtin-Type operands.
- `type(fr)` / `fr.__class__` render `ForwardRef(<member_descriptor ...>)`
  (fwdref #463 face).

## Pins

crates/ap-run/tests/union_fwdref_differential.rs — 7 live-spawn
differential tests (t1 str-posture, t2 PEP604 pipe shapes, t3 flatten/
dedup/collapse/empty, t4 get_args/get_origin, t5 _eval_type resolve/defer,
t6 isinstance sequential, t7 equality+repr+model-defer): **15 passed / 0
failed** (with the common-module's built-in aux rows). RED pre-fix: the
same suite on the pre-fix binary failed t1 (kinds ['str','type']), t3
(collapse/empty rows), t5 (no NameError defer), t6 (no arg-2 raise), t7
(eq False + object-at repr).

## Composition status (vs sl-466)

sl-466 (exception add_note face) is UNMERGED at 3fc7a4b9 base; full T4
ladder (fastapi S1 composition) NOT run per brief — sequencing: this
leaf's Union posture closes the #467 half of the wall; the ladder must
re-run after sl-466 lands (add_note -> _typing_extra -> this conversion).
fastapi-shaped probe inside t7 (Union['Header', str] defer/resolve)
stands in for the composition row and is green.
