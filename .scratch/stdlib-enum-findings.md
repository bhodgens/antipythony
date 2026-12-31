# Vendored-stdlib differential probe: `enum` (pure-Python, vendored_stdlib/enum.py, 2288 lines)

- Probe script: `.scratch/probe-enum.py` (28 cases, self-contained; writes each case to a temp
  `.py`, runs oracle + antipythony, byte-compares stdout+stderr+rc)
- Oracle: `/opt/homebrew/bin/python3.14` — Python 3.14.7 (printed at top of every probe log)
- Product: `/Users/caimlas/git/antipythony/target-r20/release/antipythony` (mtime Dec 28 10:26,
  prebuilt, no cargo run this session), via `fence-run.sh` (8 GB RSS fence, 3600s watchdog)
- Env: `APX_CE_*` scrubbed before every fenced run
- Comparison: byte-exact on (stdout, stderr, rc); fenced output parsed back into the three
  streams (`RC=…` header + `--- stdout` / `--- stderr` markers stripped)

## Verdict table

| Case | Verdict | Divergence |
|------|---------|-----------|
| c01_auto_range | GREEN | — |
| c02_auto_callable (_generate_next_value_) | GREEN | — |
| c03_str_enum | **RED** | print(StrEnum member) renders wrapper repr, not value |
| c04_int_enum_ops | **RED** | IntEnum member + member raises TypeError |
| c05_flag_basic | GREEN | — |
| c06_intflag | GREEN | — |
| c07_flag_boundary (CONFORM) | GREEN | — |
| c08_flag_strict_invert (KEEP) | GREEN | — |
| c09_lookup_by_value | GREEN | — |
| c10_dunder_members | GREEN | — |
| c11_member_lookup | GREEN | — |
| c12_duplicates_alias | GREEN | — |
| c13_unique_rejects_dupes | GREEN | — |
| c14_str_enum_intlike | GREEN | — |
| c15_repr_str | GREEN | — |
| c16_missing_override | GREEN | — |
| c17_base_class_meta | GREEN | — |
| c18_reuse_value_no_alias | GREEN | — |
| c19_flag_zero_member | **RED** | IntFlag member \| int degrades to plain int |
| c20_flag_iter | GREEN | — |
| c21_property_descriptors | GREEN | — |
| c22_mixin_hierarchy | **RED** | str(mappingproxy) uses __repr__, not CPython's str-of-dict |
| c23_value_errors | GREEN | — |
| c24_intflag_repr_str | GREEN | — |
| c25_verify_decorators | GREEN | — |
| c26_member_vs_nonmember | GREEN | — |
| c27_enum_dict_order | GREEN | — |
| c28_global_enum_repr | GREEN | — |

**TOTAL: 28 cases — 24 GREEN, 4 RED**

## RED case byte-level diffs

### c03_str_enum — print(StrEnum member) renders the wrapper repr

- Oracle stdout: `apple banana apple/banana\n` rc=0
- APX stdout:    `<__main__.E object at 0xca0c59f90> banana apple/banana\n` rc=0
- Diff at byte 0 of stdout.

Isolation: `str(E.A)` and `f"{E.A}"` both answer `'apple'` on APX; only the `print()` arg
path diverges, and only for the FIRST member printed (subsequent members in the same print
answer their value — the second arg `E.B.value` and the f-string are fine). `print(E.A)`
uses `py_str_of` (builtins.rs:489→604) whose UserInstance __str__ dispatch (builtins.rs:116-226)
routes the object-virtual `StrEnum.__str__` BuiltinFn marker through `call_value_pub`
(builtins.rs:172); the marker call for a **class-defined** (not `_simple_enum`) StrEnum
member answers the default object form instead of the str payload. The `str()` builtin
builtin_str 1-arg path has the dedicated StrEnum-member `_value_` arm (interp.rs:15139-15168)
that print's path lacks.
Suspected cause file: `crates/ap-run/src/builtins.rs` (py_str_of / print arg conversion,
~lines 42-230 + 583-605) — missing the StrEnum-member value arm that interp.rs:15139 carries.

### c04_int_enum_ops — IntEnum member + member raises TypeError

- Oracle stdout: `3 True True 2\n` rc=0
- APX: stdout `''` rc=1, stderr `TypeError: unsupported operand type(s) for +: 'E' and 'E'`
  (caret at `E.A + E.B`)

Isolation: `E.A + 1` and `1 + E.A` both work (answer 2); only member-vs-member fails.
The int-payload binop unwrap (interp.rs:8770-8810) deliberately skips member-vs-member
("The OTHER side must be a PRIMITIVE ... IntFlag `IF.C | IF.A` composites keep the instance
dispatch", interp.rs:8803-8807) — correct for IntFlag composites, but IntEnum member+member
must DELEGATE BOTH sides to their int payloads (CPython: `E.A + E.B == 3`, result is a
plain int). The instance-dispatch fallback then finds no `__add__` on the enum class and
raises the user-slot TypeError.
Suspected cause file: `crates/ap-run/src/interp.rs` (~line 8803-8809) — the primitive-side
gate needs an IntEnum-vs-IntEnum arm (delegate both payloads, plain-int result) distinct
from the IntFlag composite path.

### c19_flag_zero_member — IntFlag member | int degrades to a plain int

- Oracle stderr: `TypeError: unsupported operand type(s) for |: 'P' and 'int'` (caret `~~~~^~~`,
  byte 237)
- APX stderr: `AttributeError: 'int' object has no attribute 'name'` (caret `^^^^^^^^^^^^^^`)
- Both rc=1; stdout both empty; divergence at byte 237 of stderr.

Isolation (micro-probes): `P.R | 0` → oracle `<P.R: 4>`, APX `4` (plain int, class name
`int`, no `.name`); `P.R | 2` → oracle `<P.R|2: 6>`, APX `6`; `P.R | "x"` → oracle
TypeError `'P' and 'str'`, APX TypeError `'int' and 'str'`. The same interp.rs:8807
primitive-side unwrap converts the whole expression to `int | int` and returns a raw int,
losing (a) the member re-wrap for in-range results (CPython boundary semantics reclassify
`P.R|0` as member `P.R`, `P.R|2` as composite `P.R|2`), and (b) the type name in the
TypeError message. Note c06/c07/c08 GREEN because they exercise member-vs-member composite
ops which keep instance dispatch.
Suspected cause file: `crates/ap-run/src/interp.rs` (same ~8803-8809 unwrap site) —
IntFlag member|primitive must run the flag-boundary re-wrap instead of delegating to the
bare int op; the TypeError face must report the ENUM class name, not the payload type.

### c22_mixin_hierarchy — str(mappingproxy) uses __repr__ instead of CPython's str-of-dict

- Oracle stdout: `E.A True True {}\n`
- APX stdout:    `E.A True True mappingproxy({})\n` (diff at byte 14)

Isolation (micro-probes): `repr(MappingProxyType({}))` matches (`mappingproxy({})` both);
`str(MappingProxyType({}))` diverges — oracle `{}`, APX `mappingproxy({})`. Also
`type(mp).__name__` = `mappingproxy` both, but `type(mp).__module__` = oracle `builtins`,
APX `types` (second-order divergence, not on the c22 byte diff but observed in isolation).
The vendored `types.mappingproxy` shim (vendored_stdlib/types.py:30-70) defines only
`__repr__`; CPython's C `mappingproxy_str` answers `str(self._mapping)` (`{}`), and the
shim's `__module__` resolves to its defining module `types` instead of `builtins`.
Suspected cause files: `vendored_stdlib/types.py` (mappingproxy shim missing the
CPython `__str__` = str-of-mapping face and the `builtins` module attribution) — a
vendored-file deviation, not an engine gap.

## Method notes

- Fenced-output parsing: fence emits `RC=<rc> PEAK_RSS_KB=<kb>\n--- stdout\n<OUT>--- stderr\n<ERR>`
  with no separator newline; the probe recovers OUT/ERR byte-exactly by splitting on the
  last `--- stderr\n` marker (rfind, since the only newline preceding it can belong to OUT).
- Two earlier probe-authoring bugs were fixed before scoring: (1) c25 originally had a
  dangling `try` (SyntaxError on both interpreters — discarded, rewritten); (2) the first
  parser draft ate stdout's trailing `\n` and produced 28 phantom REDs.
- First micro-observation: empty-stdout runs parse identically on both sides (the parser
  re-verified against c19's stdout-empty/rc-1 shape).
- No code changes; probe + findings only.

## Environment

- Oracle: `/opt/homebrew/bin/python3.14` → Python 3.14.7
- Product: target-r20/release/antipythony, sha-checked mtime (Dec 28 10:26, predates session;
  no source edits this session so no rebuild required per the mtime rule)
- APX_CE_* scrub verified before each fenced run (probe does the scrub in its run_cmd)
