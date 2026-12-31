# Leaf sl-t4fwd verdict — gh #459 dict[str,'X'] forward-ref alias wall

## Issue hypothesis DISPROVEN (oracle bytes)
/opt/homebrew/bin/python3.14: dict[str,'X'].__args__ == (<class 'str'>, 'X')
with type 'str' — CPython 3.14 generic_alias.c stores non-type args AS-IS
(NOT converted to ForwardRef at mint). The issue's "fix shape" (convert
str->ForwardRef in mint_pep585_alias) would have DIVERGED from the oracle.
Our alias face already matched: 2 args, raw str, repr, get_args — verified
ours-vs-oracle probe matrix (.scratch/probe_fwd.py, drv_union.py).

## REAL cause (measured)
Two stacked engine bugs hid a third:
1. VENDORED typing._eval_type:470 reads t.__unpacked__ UNGUARDED on the
   GenericAlias arm. Our minted alias (methods.rs mint_pep585_alias) parked
   no __unpacked__/__typing_unpacked_tuple_args__ members -> AttributeError
   'object' object has no attribute '__unpacked__' inside pydantic's
   _resolve_forward_ref -> eval_type path. (Oracle: both members exist,
   False/None for concrete aliases.)
2. types.GenericAlias(origin, args) CTOR missing: the vendored
   _eval_type re-mint (typing.py:488 GenericAlias(t.__origin__, ev_args))
   NameError'd ('GenericAlias' is not defined inside the ctor call path).
3. ROOT CONVEYANCE (the collapse): tuple(genexp) / set(genexp) /
   dict(genexp) / frozenset / sorted(genexp) / max / join / unpack drained
   the generator via iter::collect, whose generator arm STAGES a body raise
   (W112) and answers None -> collectors silently TRUNCATED to the pre-raise
   partial. That turned (1)'s AttributeError into the bogus
   "Expected two type arguments for <class 'dict'>, got 1": pydantic's
   tuple(genexp2) chain (ForwardRef conversion at _generate_schema.py:1123,
   _resolve_forward_ref pass at :1124) yielded len-1 instead of raising.
   list(genexp)/for-loop/genexp-next already propagated; tuple/set/dict/
   sorted/max/frozenset/join did not (oracle propagates ALL).

## Fix (general, no pydantic special-casing)
- methods.rs mint_pep585_alias: park __unpacked__=False +
  __typing_unpacked_tuple_args__=None (oracle member face).
- interp.rs call_type_ctor: "GenericAlias" arm -> mint_pep585_alias via the
  same normalizer as origin[...] (arity TypeError 'GenericAlias expected 2
  arguments, got N').
- iter.rs drain(): IterState::Generator fibers check
  take_pending_generator_error_for_pub(id) after the loop -> Failed(partial,
  flow) (new pub(crate) helper, per-fiber-slot take, interp.rs).
- builtins.rs/interp.rs/builtins_modules.rs: collectors switched
  collect->collect_result(?) : tuple (both arms), list fallback, dict
  mapping-keys + pairs loops, set, frozenset, min/max, zip, sorted, sum,
  filter, reversed, bytes, bytearray, any, all, namedtuple _make, dict.update
  keys, unpack_targets (body raise now beats "not enough values to unpack").

## Pins
- NEW crates/ap-run/tests/gh459_fwdref_alias_differential.rs: 4 differential
  tests (args-chain no-collapse via pydantic's exact 2-generator shape,
  __unpacked__ face, tuple/set/dict/sorted/max/join genexp raise propagation
  + exhaustion-stays-silent, def-generator raise via tuple). RED on baseline
  binary (collapse + member + swallow repro'd pre-fix), GREEN post.
- gh456_generic_alias_differential.rs: +2 rows (str arg rides raw;
  types.GenericAlias ctor face) -> 20 tests.

## Gates (my target dir, release)
gh459 12/0 (incl common mod tests), gh456 20/0, gh457 16/0, nameerror 20/0,
method_surface 37/0, classes 42/0, gh228 20/0, ap-run lib 37/0, ap-cli
stdlib_modules 60/0, fl6_gen 3/0, iter_i64 9/0, namedtuple_strmixin 14/0.

## T4 ladder re-run (NO APX_EXT_DIR, BIN=/Volumes/tmp/aptarget/sl-t4fwd/
release/antipythony, staging sl-nameerr/.scratch/t4gate) — 3 runs stable
#459 WALL CLOSED: "Expected two type arguments" 0 occurrences. models.py:123
Schema dict[str,'SchemaOrBool'] now resolves through the union path.
NEW S1 STOP (next wall, NOT chain-fixed):
  pydantic _unknown_type_schema -> PydanticSchemaGenerationError:
  "Unable to generate pydantic-core schema for <class 'email.header.Header'>"
  — i.e. a forward-ref named 'Header' (models.py:230
  dict[str, Union["Header", Reference]], Header class defined LATER at :263)
  resolves to the STDLIB email.header.Header instead of raising NameError
  (oracle: NameError -> PydanticUndefinedAnnotation -> deferred model,
  rebuilt once Header exists). Leading suspect: ForwardRef.evaluate/'eval'
  namespace fallback in vendored annotationlib/typing OR sys.modules
  ['email.header'].Header leaking into the resolution scope; also
  annotation identity vs the not-yet-defined local class. S2-S5 untested.
