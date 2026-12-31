# Stdlib differential probe: `typing` — findings

- **Probe**: `.scratch/probe-typing.py` (28 cases, byte-exact stdout+stderr+rc compare)
- **Oracle**: `/opt/homebrew/bin/python3.14` — Python 3.14.7
- **Product**: `/Users/caimlas/git/antipythony/target-r20/release/antipythony` — REBUILT from main `a29d62a9a` (`env -u CARGO_TARGET_DIR cargo build --release -p ap-cli --bin antipythony`; no-op freshness check confirmed binary is current-main).
- **Fencing**: every APX run through `fence-run.sh`, `APX_CE_*` scrubbed pre-run (same harness as `.scratch/probe-dataclasses.py`).

## Verdict table

| Case | Surface | Verdict |
|---|---|---|
| t01_list_bare | `List` / `List[int]` repr | GREEN |
| t02_dict_optional_bare | `Dict` / `Optional[int]` | GREEN |
| t03_union_basic | `Union[int, str]` ctor + `__args__` | GREEN |
| t04_union_or_syntax | `int \| str \| None` (PEP 604) | GREEN |
| t05_any_callable | `Any` / `Callable` / `Callable[[int], str]` | GREEN |
| t06_typevar_bound | `TypeVar('T', bound=int)` `__bound__` | **RED** |
| t07_typevar_constraints | `TypeVar('T', int, str)` `__constraints__` | **RED** |
| t08_generic_class | `Box[int](3)` instance `__orig_class__` | **RED** |
| t09_generic_subclass | `class Child(Base[str])` + `__orig_bases__` | GREEN |
| t10_protocol_runtime_checkable | `@runtime_checkable` isinstance | GREEN |
| t11_protocol_nonruntime | non-runtime Protocol isinstance TypeError | GREEN |
| t12_namedtuple_fields | `NamedTuple` class attrs / `__defaults__` AttributeError | **RED** |
| t13_namedtuple_instance | instance repr, `_asdict`, eq | GREEN |
| t14_newtype | `NewType` ctor/call/`__supertype__` | GREEN |
| t15_classvar_final | `ClassVar[int]` / `Final[str]` | GREEN |
| t16_annotated_basic | `Annotated` `__metadata__`/`__origin__` | GREEN |
| t17_get_type_hints | `get_type_hints(f)` | GREEN |
| t18_get_type_hints_annotated | `get_type_hints(..., include_extras=True)` | GREEN |
| t19_get_origin_args | `get_origin`/`get_args` matrix | GREEN |
| t20_type_class_getitem | `type[X]` where X is a typing alias | **RED** |
| t21_list_param_repr | repr/str of `List[int]`, `Optional[int]` | GREEN |
| t22_tuple_literal | `Tuple[int, ...]` | GREEN |
| t23_sequence_mapping | `Sequence[int]` / `Mapping[str, int]` / `Iterable[float]` | GREEN |
| t24_typevar_generic_method | `G[int].__origin__ is G`, `__parameters__` | GREEN |
| t25_optional_none_sugar | `Optional[int] == Union[int, None]` identity | GREEN |
| t26_callable_param_spec | `Callable[P, int]` (ParamSpec) repr + `__args__` | **RED** |
| t27_type_alias | `TypeAlias` annotation | GREEN |
| t28_hash_eq_aliases | alias eq/identity/hash cache | GREEN |

**TOTAL: 28 cases | GREEN 22 | RED 6**

## Byte-level RED diffs

### t06_typevar_bound / t07_typevar_constraints (same root cause)
- Oracle stdout: `~T <class 'int'> ()` (t06) / `~T None (<class 'int'>, <class 'str'>) ~T` (t07), rc 0
- APX: rc 1, `AttributeError: 'object' object has no attribute '__bound__'`
- Minimal repro (`min_m06_bound.py`): `T=TypeVar('T', bound=int); print(type(T), T.__bound__)` → oracle `<class 'typing.TypeVar'> <class 'int'>`, APX AttributeError.

### t08_generic_class
- Oracle stdout: `3 __main__.Box[int] __main__.Box[int]`, rc 0
- APX: rc 1, `AttributeError: 'Box' object has no attribute '__orig_class__'`
- Minimal repro: `Box[int](3)` → setattr of ordinary attrs works, but reading `b.__orig_class__` fails ⇒ the `result.__orig_class__ = self` in vendored `typing.py:1257` (`_GenericAlias.__call__`) silently died inside its `try/except Exception: pass` guard.

### t12_namedtuple_fields
- Both rc 1, stdout empty, diverge only in the AttributeError message text at byte 246:
  - Oracle: `AttributeError: type object 'P' has no attribute '__defaults__'. Did you mean: '__delattr__'?`
  - APX: `AttributeError: 'type' object has no attribute '__defaults__'` (no `type object '<name>'` qualifier, no did-you-mean suggestion)
- Minimal repro showed a plain `class P: pass` IS byte-exact (`type object 'P' has no attribute '__defaults__'`) — so the NamedTuple class-creation path (vendored `typing.py` NamedTuple machinery) builds a class whose attribute errors come from a different raise site with the degraded message.

### t20_type_class_getitem
- Oracle stdout: `typing.Type[int] type[typing.Type[int]]`
- APX stdout: `typing.Type[int] type[<typing._GenericAlias object at 0xb8cf3e690>]` (address — nondeterministic across runs)
- Minimal repro: `type[List[int]]` → oracle `type[typing.List[int]]`, APX `type[<typing._GenericAlias object at …>]`.

### t26_callable_param_spec
- Oracle stdout: `~P typing.Callable[..., int] typing.Callable[~P, int]`
- APX stdout: `~P typing.Callable[..., int] typing.Callable[[~P], int]`
- `__args__` itself is byte-exact (`(~P, <class 'int'>)`); only the alias repr flattening differs.

## Cause classification (gh #655 cause-class format)

| RED | Suspected cause file(s) | Mechanism |
|---|---|---|
| t06, t07 | `crates/ap-run/src/importer.rs` (`typing_stub_module`, ~line 3562) | `_typing.TypeVar` is minted as a `marker_fn` callable with repr parked to `<class 'typing.TypeVar'>`; the real `_typing.py` C-accelerator surface (`__bound__`, `__constraints__`, `__covariant__`, …) has no backing implementation — documented "v0" gap in the stub's own comment. Any attribute probe on a TypeVar instance falls to the `'object' object has no attribute` catch-all. |
| t08 | `crates/ap-run/src/methods.rs` (Opaque `typing._GenericAlias` subscript/call path, ~line 1565+) + `crates/ap-run/src/ce_objproto.rs` | `Box[int]` is an Opaque `typing._GenericAlias` placeholder; when called, vendored `typing.py:1257` sets `result.__orig_class__ = self` inside a bare `try/except Exception: pass` — that instance-setattr fails silently on the UserClass instance store, so the later read raises. Needs the alias-call path to persist `__orig_class__` on the instance (or the setattr to succeed). |
| t12 | `vendored_stdlib/typing.py` (NamedTuple class construction) → `crates/ap-run/src/classes.rs` (attribute-error message mint, line ~556) | NamedTuple-built classes route attribute misses through a raise site that emits the degraded `AttributeError: 'type' object has no attribute 'X'` instead of the qualified `type object 'P' has no attribute 'X'. Did you mean: …` form; plain user classes take the correct site (minimal repro byte-exact). |
| t20 | `crates/ap-run/src/methods.rs` (`arg_type_repr`, ~line 258; `mint_pep585_alias`, line 303) | `type.__getitem__` mints a PEP 585 alias and renders args via `arg_type_repr`, which only handles `ObjKind::Type`/`UserClass`; an Opaque `typing._GenericAlias` arg falls through to plain `repr()` → `<typing._GenericAlias object at 0x…>`. CPython `_type_repr` renders `typing.List[int]` / `typing.Type[int]`. |
| t26 | `crates/ap-run/src/methods.rs` (typing alias repr parking) vs `vendored_stdlib/typing.py` `_CallableGenericAlias.__repr__` (line ~1620) | CPython flattens `Callable[~P, int]` (ParamSpec is a param expr ⇒ super().__repr__ single-arg form); APX renders the stored `(args_tuple, result)` shape as `[[~P], int]`. The repr is parked by the runtime, not produced by the vendored `_CallableGenericAlias.__repr__`. |

## Notes

- Probe-harness fix during the run: original t28 imported `from typing import list` (an error on BOTH runtimes with only the traceback's file path differing — environment artifact, not a typing divergence). Replaced with a fair alias eq/identity/hash case → GREEN.
- The APX `type[<typing._GenericAlias object at 0x…>]` repr embeds a heap address ⇒ t20 output is nondeterministic run-to-run in the product.
- No code changes made; read-only + probe files only.
