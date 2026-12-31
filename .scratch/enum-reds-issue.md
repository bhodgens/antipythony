## Verified differential probe (28 cases, 24 GREEN / 4 RED)

Probe: `.scratch/probe-enum.py` (byte-exact stdout+stderr+rc vs /opt/homebrew/bin/python3.14, 3.14.7, product target-r20/release sha-verified). Findings: `.scratch/stdlib-enum-findings.md`. Orchestrator re-ran the probe first-hand and reproduced all 4 REDs.

## RED-1 c03: print(StrEnum member) renders wrapper repr, not value
`print(E.A)` answers `<__main__.E object at ...>`; oracle answers `apple`. Only the FIRST print arg diverges; `str(E.A)`/f-string are fine. print's py_str_of path (builtins.rs:489->604, UserInstance __str__ dispatch builtins.rs:116-226) lacks the StrEnum-member `_value_` arm that builtin_str 1-arg has (interp.rs:15139-15168).

## RED-2 c04: IntEnum member + member raises TypeError
`E.A + E.B` -> TypeError; oracle answers `3` (plain int). `E.A + 1` works. The primitive-side unwrap at interp.rs:8803-8809 deliberately skips member-vs-member (correct for IntFlag composites) but IntEnum needs a both-sides-payload arm.

## RED-3 c19: IntFlag member | int degrades to plain int
`P.R | 0` -> plain int `4`, loses member re-wrap + class name in TypeError (`'int' and 'str'` vs oracle `'P' and 'str'`). Same unwrap site interp.rs:~8807: flag-boundary re-wrap missing on member|primitive.

## RED-4 c22: str(mappingproxy) uses __repr__, not str-of-mapping
`str(MappingProxyType({}))` -> `mappingproxy({})`; oracle `{}`. vendored_stdlib/types.py:30-70 shim lacks CPython's mappingproxy_str face (str(self._mapping)); also `type(mp).__module__` = `types` vs oracle `builtins`.

## Cause classes
- 1 engine gap class: print-path str dispatch (builtins.rs) - fix class = reuse interp.rs:15139 arm.
- 1 binop unwrap class: interp.rs:8803-8809 needs IntEnum-member arm + IntFlag boundary re-wrap + enum-name TypeError face.
- 1 vendored-file deviation: types.py mappingproxy shim (__str__ + __module__).
