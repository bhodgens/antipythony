# Lane sl-nameerr — gh #458 NameError .name face + T4 ladder re-run (2026-12-17)

Worktree /Volumes/tmp/apwt/sl-nameerr @ e8ac1e3b (campaign tip), UNCOMMITTED
working tree (never git commit/add per brief; orchestrator gates/commits).
CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-nameerr (debug ap-run-eval + release
antipythony built from this tree; T4 staging copied to .scratch/t4gate).

## Oracle truth table (CPython 3.14.7, pinned FIRST via live python3.14 runs)
- eval/exec/del/module-level function miss -> e.name == the failing id,
  args == ("name 'X' is not defined",), str(e) == that message.
- bare `raise NameError('x')` -> e.name is None (args ('x',)).
- `NameError('m', name='n')` -> e.name == 'n', args stay ('m',) — the kwarg
  NEVER joins args; str(e) == 'm'; repr == NameError('m').
- `NameError(name='n')` -> name 'n', args (). `NameError('m', None)`
  (positional) -> name None. name=5 -> e.name == 5 (stored as-is).
- **`.msg` does NOT exist on NameError** (hasattr False; dir() has only
  `name` beyond BaseException). The issue text's "exc.msg == the formatted
  message" is FALSE vs the 3.14.7 oracle — msg is an ImportError face.
  Pinned; we did NOT fabricate a .msg attr.
- UnboundLocalError: real unbound-local misses keep .name == None (oracle
  surprise vs the brief's "keeps .name" — pinned at None); the name= kwarg
  still lands on it; except NameError catches it (subclass).

## Fix shape (3 seams, ~110 lines)
1. crates/ap-run/src/interp.rs attr_get Exception-payload arm (~:22557):
   `name` read for NameError|UnboundLocalError payloads — instance attrs
   FIRST (ctor-kwarg/user assignment authoritative), else derive from the
   exact "name 'X' is not defined" args[0] the lookup raise sites format,
   else None; UnboundLocalError never derives. Covers the engine-internal
   raise sites (interp.rs:2450/4068, builtins.rs:10337/10739,
   builtins_modules.rs:963) WITHOUT touching any of them — the derivation
   rides the message our sites already format, so JIT/bytecode-tier raises
   get the face too.
2. crates/ap-run/src/classes.rs instantiate (exception arm ~:6657):
   NameError-family MRO accepts `name=` kwarg -> parked as instance attr
   (args unchanged), helper exc_mro_has_nameerror + instance_attr read face
   (~:4565) mirroring seam 1 for UserInstance-flavored exception instances
   (guarded: a real class-MRO `name` attribute wins over the derived face).
3. crates/ap-run/src/interp.rs call_type_ctor EXCS arm (~:13761): same
   name= kwarg parking for the native-type ctor route.

## Pins — crates/ap-run/tests/nameerror_attrs_differential.rs (NEW)
12 tests / 20 differential assertions, live-spawn CPython 3.14.7,
stdout byte-exact: exec-miss, eval-miss, bare-raise None, 2-arg positional,
kwarg name= (incl. name=None, name=5, name-only), msg/message absence,
del-miss + expr-miss, function lookup (never-bound; eval-inside-function),
UnboundLocalError subclass face, forward-ref shape (ForwardRef('...') +
eval -> e.name 'SchemaOrBool' — the pydantic consumption shape byte-exact),
repr/type faces, re-raise identity (name rides the handler), user subclass
(MyNameError + class-attr override).
KNOWN pre-existing tier gaps deliberately NOT pinned/fixed (out of scope,
documented in the suite): engine raises plain NameError where CPython says
UnboundLocalError for LOCAL-slot reads; class-body `del X` then eval('X')
resurrects the class; `in 'name' in dir(NameError-class)`.

## Gates (final code, my target dir)
- nameerror_attrs_differential 20/0 (new suite)
- ap-run lib 37/0; method_surface 37/0; classes 42/0;
  gh457_dictview_tuple 16/0; gh456_generic_alias 18/0;
  namedtuple_strmixin 14/0; ap-cli stdlib_modules 60/0. All green.
- NameError-adjacent neighbors (all green after a fresh release rebuild —
  one ic_invalidation batch had failed on helper_bin SETUP staleness, not
  product): ic_invalidation 17/0, name_resolution 18/0, issue179_del 15/0,
  import_differential 21/0, bughunt_interpfix 34/0.

## T4 ladder re-run (.scratch/t4gate copied from sl-t4, run_gate.sh ours,
BIN=/Volumes/tmp/aptarget/sl-nameerr/release/antipythony, NO APX_EXT_DIR)
- #458 WALL CLOSED: `'NameError' object has no attribute 'name'` no longer
  appears (0 occurrences across runs; base binary at seeds 0/1 still hits
  it -> the face is what unblocked the chain; and pydantic now gets a real
  name='SchemaOrBool' — parity proven by the fwd_ref pin + a from_name_error
  consumption repro, byte-exact vs oracle).
- NEW S1 STOP (stable across 3+ runs): inside class Schema
  (fastapi/openapi/models.py:123), field defs: dict[str, 'SchemaOrBool']:
  `_generate_schema.py:1154 _direct_union_schema -> 1433 _union_schema ->
  871 generate_schema -> 1240 match_type -> 1270 _match_generic_type ->
  485 dict-handler lambda -> 1141 _get_first_two_args_or_any`:
  `TypeError: Expected two type arguments for <class 'dict'>, got 1`.
  NOT fixed per brief. Note the trace shape: the union arm reaches
  _dict_schema on an arg whose get_args yields 1 — the inner
  dict[str,'SchemaOrBool'] GenericAlias arg reaching pydantic after the
  lenient-resolve path (the transient #456 re-surface the sl-t4walls verdict
  predicted). A base-binary run without my fix also lands on this row at
  seed 2 (ordering-dependent which field dies first), so it is the NEXT
  leading wall, not a regression introduced here (identical TypeError tail
  in base + ours; all 6 differential gates unchanged).
- S2-S5 untested behind it (ladder dies in S1). Oracle ladder: RC=0.
