# gh #464 — __orig_bases__ on TypedDict classes: truth table + root cause

## Oracle truth (live CPython 3.14.7, /opt/homebrew/bin/python3.14; raw: oracle-raw.txt, oracle-raw2.txt, oracle-raw3.txt, oracle-raw4.txt)

`typing.get_orig_bases` DOES NOT EXIST in CPython 3.14 stdlib typing (and typing_extensions 4.15.0 installed locally has no it either). The issue text's "typing.get_orig_bases on each shape" is moot — truth is via direct `__orig_bases__` + `vars()` membership.

Mechanism (oracle typing.py `_TypedDictMeta.__new__`, ~line 3242):
```
tp_dict = type.__new__(_TypedDictMeta, name, (*generic_base, dict), ns)
if not hasattr(tp_dict, '__orig_bases__'):
    tp_dict.__orig_bases__ = bases
```
i.e. the metaclass sets `__orig_bases__` AFTER class creation — it is a plain attribute assignment on the new class by a metaclass `__new__`, not an interpreter-level slot.

| shape | `__orig_bases__` | in vars(cls) | `__bases__` |
|---|---|---|---|
| `class D(TypedDict): a:int` | `(TypedDict, )` — the FUNCTION object (subclass via `__mro_entries__` → `_TypedDict`) | True | `(dict,)` |
| `class N(TypedDict, total=False)` | `(TypedDict,)` (total=False NOT in tuple; kwargs dropped) | True | `(dict,)` |
| `class Child(Base)` (Base TD) | `(Base,)` — the parent class | True | `(dict,)` |
| chain A<B<Cc (TD) | each own: B→`(A,)`, Cc→`(B,)` (never inherited shadow; each mint sets own) | True | `(dict,)` |
| `class B2(A2, total=False)` | `(A2,)` | True | `(dict,)` |
| `class CTyped(TypedDict, Generic[T])` | `(TypedDict, Generic[T])` | True | `(Generic, dict)` |
| `class CChild(CTyped[int])` | `(CTyped[int],)` — the _GenericAlias | True | `(Generic, dict)` |
| functional `TypedDict('F',{'a':int})` | `(TypedDict,)` — set by the FUNCTION after meta call (`td.__orig_bases__ = (TypedDict,)`), post-mint assignment | True | `(dict,)` |
| `CTyped[int]` alias itself | MISSING (AttributeError; _GenericAlias has `__origin__`/`__args__` not `__bases__`) | — | ERROR |
| `class G(Generic[T])` (non-TD) | `(Generic[T],)` — set by `Generic.__init_subclass__` | True | `(Generic,)` |
| `class GC(G[int])` | `(G[int],)` | True | `(G,)` |
| plain `class P` | MISSING | False | `(object,)` |
| `class NT(NamedTuple)` | `(NamedTuple,)` (mint post-assign) | True | `(tuple,)` |
| mixin orders `new_class('X',(Mixin,TypedDict),...)` / `(TypedDict,Mixin)` | CREATION RAISED `TypeError: cannot inherit from both a TypedDict type and a non-TypedDict base class` (both orders; no order variants exist) | — | — |
| `type('X',(Mixin,TypedDict),{})` direct | RAISED `TypeError: type() doesn't support MRO entry resolution; use types.new_class()` | — | — |

Non-TypedDict basetuple effects: none beyond Generic/NamedTuple — `__orig_bases__` is purely a typing-posture attribute set by metaclass `__new__`/`__init_subclass__`/factory, so ANY engine gap that drops metaclass post-mint attribute writes breaks it.

## Ours (trunk binary /Volumes/tmp/aptarget/docsperf/release/antipythony @ 2026-12-17 01:16, pre-campaign)

1. **`__orig_bases__` is NOT missing on simple shapes.** `class D(TypedDict): a:int` through the vendored typing yields `__orig_bases__ = (<class '__main__.TypedDict'>,)`, in vars, `__bases__=(dict,)` — the vendored metaclass DOES run and DOES set the attr. BUT content differs from oracle: oracle holds the **function** `TypedDict`; ours holds the **class** `_TypedDict`-proxy surfaced as `__main__.TypedDict` (class vs function mismatch = differential row, cosmetic for pydantic: get_bases just iterates).
2. **The REAL wall (why pydantic still dies at models.py:236):** our mint CRASHES before/at attribute parking on realistic shapes. Repro (ours_min vs ours.py):
   - `class Child(Base)` (TypedDict inheritance, the exact fastapi `BaseModelWithConfig` pattern) →
     `SystemError: bad receiver for pydict fn discard (recv=frozenset)` at vendored typing.py:3275 `optional_keys.discard(annotation_key)`.
   - Root cause is a GENERAL set-semantics engine bug, not typing: **`set() | frozenset(...)` returns a FROZENSET on ours** (oracle: `set`), and `set.__ior__(frozenset)` likewise leaves a frozenset. Vendored `_TypedDictMeta.__new__` does `required_keys |= base.__dict__.get('__required_keys__', set())` — on a child of a TD whose `__required_keys__` is a frozenset (oracle parks frozensets at the end of every mint), the union silently freezes the local set; the next `discard`/`add` on it hits a frozenset → bad-receiver SystemError → the TypedDict class never finishes minting → downstream `tp.__orig_bases__` reads (pydantic `_decorators.get_bases:301`) see the half-built/absent attribute or the crash itself.
   - Repro raw (antipythony run of sets.py): `type(s|fs): frozenset`, `s2 |= fs → frozenset`, then `SystemError: bad receiver for pydict fn discard (recv=frozenset)`. Oracle: `set`, `set`, discard ok.
3. `type('X',(Mixin,TypedDict),{})` / functional `TypedDict('F', ...)` — probe on ours after build.

## Seam verdict
- Vendored posture: vendored typing ALREADY sets `__orig_bases__` exactly like CPython (lines 3229-3230, 3426) — **no vendored edit needed for #464 itself**.
- Engine seams to fix (general, no TypedDict special-casing):
  - **A (blocker):** `set | frozenset` / `set.__ior__(frozenset)` result-type wrong (returns frozenset; oracle set) → kills every TypedDict SUBclass mint. Fix at the set binop seam in builtins set/type machinery.
  - **B (truth rows):** post-mint metaclass attribute writes (`tp_dict.__orig_bases__ = bases`, functional `td.__orig_bases__`) — verify they stick and are per-class in vars (probe shows they stick for D; verify for chain/functional after build).
  - **C (content):** ours records `TypedDict` as a class where oracle records the function — differential byte-exactness row; decide whether vendored functional mint parks the function name (`(TypedDict,)` where TypedDict is the module-level function) — vendored line 3426 does reference the function object; on ours `TypedDict` resolves to class?? probe post-build.

## T4 stop-byte evidence (pre-fix)
Crash traceback through fastapi import chain previously: pydantic get_bases AttributeError. Our direct cause on models.py-shaped code = the SystemError above fires FIRST at class mint (`class MediaType(BaseModelWithConfig)` inherits TD-ish chain... actually BaseModelWithConfig is a plain class; the get_bases scan reads __orig_bases__ on every base incl. TD ones minted by pydantic internals — any TD subclass mint explodes via seam A).

## RESOLUTION (2026-12-17, this leaf)

The set-poison (seam A) was ALREADY closed on the campaign tip by gh #450 (bb0262bb, LHS-type result rule) — the pre-campaign docsperf binary predates it; tip mints all TypedDict shapes fine. The REAL #464 gap on tip was GENERAL and interpreter-level:

**Root cause:** CPython's `__orig_bases__` for alias/function-base shapes is parked by `__build_class__` itself (Python/bltinmodule.c):
```
if (bases != orig_bases)   /* update_bases() substituted something */
    PyMapping_SetItemString(ns, "__orig_bases__", orig_bases)
```
AFTER the class body ran and BEFORE the metaclass call — NOT by typing (the vendored/CPython typing guards `if not hasattr(...)` only fill where substitution did NOT happen; Generic.__init_subclass__/NamedTuple functional/TypedDict functional paths each park their own). Our `exec_class_def` (crates/ap-run/src/classes.rs) performed __mro_entries__ substitution but never parked the statement bases — so Generic[T]/List[int]/NamedTuple/TypedDict class-statement shapes lost __orig_bases__ wholesale, and pydantic's `_decorators.get_bases` read absent attrs on the fastapi model MRO scan.

Secondary general gap found in the same truth table: the None-receiver object-virtual marker arm (crates/ap-run/src/interp.rs ~21775) served `__object_virtual_orig_bases__/__bases__/__parameters__` markers on `Value::None` (hasattr(None,'__orig_bases__') was True; oracle False) — poisoned any getattr-with-default scan over MRO entries containing None placeholders.

**Fix (engine-side, general — zero vendored edits, zero TypedDict special-casing):**
1. classes.rs exec_class_def: track `statement_bases` (the raw bases list, incl. class bases — CPython's orig_bases is the full statement tuple) + `bases_replaced` (set on the _GenericAlias-origin arm AND on any __mro_entries__ substitution); after body execution + mangle-alias pass, park `ns["__orig_bases__"] = tuple(statement_bases)` iff bases_replaced. (types.py new_class/resolve_bases carry the identical posture — vendored types.py:145 `ns['__orig_bases__'] = bases` — matching the same rule on the dynamic path.)
2. interp.rs None-arm: exclude `__orig_bases__`/`__bases__`/`__parameters__` from the None-dunder marker fallback (NoneType has no typing surface in CPython).

**Post-fix truth (diff of tt.py arms, ours vs oracle):** all __orig_bases__ rows match modulo module-prefix rendering (`__main__.Generic` vs `typing.Generic` — pre-existing module-identity divergence, out of scope) + `__parameters__` rows (Generic.__init_subclass__ hook is C-implemented in CPython's _typing module; our engine-minted Generic carries no _generic_init_subclass wiring — pre-existing adjacent gap, NOT #464's wall: pydantic's get_bases reads __orig_bases__ only). NamedTuple class-shape ob + functional ob + chain per-mint own-dict + plain-class absence + alias absence: all byte-consistent after the fix.

**Pins:** crates/ap-run/tests/orig_bases_differential.rs — 5 live-spawn differential tests (t1 TD basic, t2 TD-generic, t3 generic/NamedTuple, t4 none-surface, t5 pydantic get_bases emulation incl. the exact MediaType(BaseModelWithConfig) shape): 13 passed / 0 failed.

**RED proof:** pre-fix (docsperf binary): `G ob: False, NTF ob: False, hasattr(None,'__orig_bases__'): True` / post-fix: `True, True, False` — oracle identical.

## typing.get_orig_bases row — MOOT (recorded for orchestrator)
Neither CPython 3.14.7 typing NOR typing_extensions 4.15/4.16 exposes `get_orig_bases` (the issue text misremembers the API). The real face is `typing_extensions.get_original_bases` (4.16, t4gate site-packages). On ours it agrees with oracle for direct TD shapes (D→['TypedDict'], GT→['TypedDict','Generic']) but the TD-CHAIN row diverges (B→['Protocol'] vs ['D']): typing_extensions' OWN _TypedDictMeta mints with `type.__new__(_TypedDictMeta, "Protocol", ...)` then post-writes `tp_dict.__name__ = name` — and a SEPARATE pre-existing engine gap drops metaclass post-mint `__name__`/`__qualname__` writes (probed: class Meta(type) doing tp.__name__=name keeps "WRONG" on ours; plain `Cls.__name__=` rename also no-ops; oracle both stick). NOT #464's wall (pydantic never reads it on the crash path); recommend its own issue (general "metaclass/class-level __name__ write" face).

## T4 ladder NEW STOP (3x byte-stable, runs 1-3, sl-464 release bin)
#464 wall CLOSED — models.py:236 mints; pydantic's DecoratorInfos.build/get_bases scan proceeds into schema generation. New stop (deeper, S1 fastapi import, first schema build):
pydantic/_internal/_typing_extra.py:393 `e.add_note(message)` -> `AttributeError: 'TypeError' object has no attribute 'add_note'`.
Composition of the next issue: (1) BaseException.add_note (3.11+ face) MISSING on ours (probe: hasattr(exc,'add_note')=False, oracle True); (2) the masked inner TypeError itself, raised from pydantic eval_type on MediaType's `examples: dict[str, Example | Reference] | None`-family annotation — standalone nextchar probe shows ours resolving `eval_type("dict[str, Union['Header', Reference]] | None")` to `dict[str, str | Reference] | None` (ForwardRef('Header') evaluated to STR — wrong) where oracle gives `dict[str, Header | Reference] | None`; in the ladder context the shape raises TypeError instead. Both need a fresh truth-table leaf; do NOT chain-fix here per instructions.

## Gate results (all on sl-464 tree + build)
- NEW orig_bases_differential: 13/0 (5 live-spawn rows byte-exact vs /opt/homebrew/bin/python3.14)
- ap-run lib: 37/0 | classes_differential: 37/0 | method_surface: 42/0
- gh456: 20/0 | gh457: 16/0 | gh459: 12/0 | fwdref_namespace (gh463-suite): 14/0 | nameerror: 20/0 | set_inplace: 16/0
- ap-cli stdlib_modules_differential: 60/0 (debug helper-bin rebuilt AFTER final engine edit — freshness rule honored)
- vendored_stdlib: ZERO edits (git diff clean)

## Files
- crates/ap-run/src/classes.rs (+38): statement_bases/bases_replaced tracking + __orig_bases__ park (CPython __build_class__ mirror, general)
- crates/ap-run/src/interp.rs (+9): None-receiver marker exclusion for __orig_bases__/__bases__/__parameters__
- crates/ap-run/tests/orig_bases_differential.rs (NEW, 5 tests)
- .scratch/ob/: truth.md (truth table + resolution), probe*.py, oracle-raw*.txt, ours-tt*.txt, tt.py, redcheck.py, nm.py (name-write gap repro), gob*.py (te get_original_bases face), hooks.py, sets.py
- .scratch/t4gate/: staging copy + logs/ours-ladder{,2,3}.{out,err} (3x stable new stop)
