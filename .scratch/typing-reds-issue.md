## Verified differential probe (26 cases, 22 GREEN / 6 RED)

Probe: `.scratch/probe-typing.py` (byte-exact stdout+stderr+rc vs /opt/homebrew/bin/python3.14, 3.14.7, binary rebuilt this session from main @ a29d62a9a). Findings: `.scratch/stdlib-typing-findings.md`.

## The 6 REDs (cause file:line per the gh #655 format)
- t06+t07 TypeVar __bound__/__constraints__: importer.rs typing_stub_module mints _typing.TypeVar as an inert marker_fn (documented v0 gap; no C-accelerator attribute surface).
- t08 instance __orig_class__: vendored typing.py:1257 sets result.__orig_class__ inside try/except-pass but the instance setattr silently fails on UserClass instances (methods.rs Opaque typing._GenericAlias call path).
- t12 NamedTuple AttributeError message: NamedTuple-built classes take a degraded raise site (classes.rs ~556) emitting "'type' object has no attribute" instead of "type object 'P' has no attribute ... Did you mean".
- t20 type[<typing alias>] repr: methods.rs arg_type_repr (~258) only handles ObjKind::Type/UserClass; Opaque _GenericAlias args fall to repr() giving an object address instead of typing.Type[int].
- t26 Callable[ParamSpec, int] repr: runtime-parked repr renders stored [[~P], int]; vendored _CallableGenericAlias.__repr__ (~1620) flattens and is not exercised.

## Cause class
typing stub-module surface (importer.rs) + Opaque-alias repr/classmethod faces.
