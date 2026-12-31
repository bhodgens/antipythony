# stdlib-pynum findings — PyNum band (numeric parse/format), oracle 3.14.7 vs antipythony

Binary: fresh build of origin/main 1d2c04d59 (`/Volumes/tmp/aptarget/probe-ext/release/antipythony`).
Probe: `.scratch/probe-ext/probe-pynum.py` (24 cases). **GREEN 18 / RED 6.**

## GREEN (18)

pn01 int str/repr roundtrip; pn02 int extremes; pn03 int leading-zero parse; pn04 int bases
parse (hex/oct/bin/base-36); pn05 hex/oct/bin format; pn06 int format specs (x/X/b/o/c, #);
pn07 int padding/fill (d, 0-, <, ^); pn09 float repr roundtrip; pn10 float specials
(inf/nan/-0.0); pn11 float parse; pn12 float shortest-repr (1/3, 0.1+0.2 family); pn13 float
fixed format (.f); pn14 float sci/sig (e/E/g/G); pn15 general/g/percent; pn16 float<->int
conversions + round(); pn17 divmod/floor/ceil/trunc; pn18 complex repr; pn20 bool-is-int.

## RED (6) — 2 distinct causes

### RED cluster A — `_` thousands-separator groups with `,` (1 case: pn08)

- oracle: `format(1234567, '_')` → `1_234_567`; apx: `1,234,567`.
- Cause site: `crates/ap-run/src/format.rs:666-669` — the `(gsep, gsize)` match honors
  `grouping == Some('_')` only when `radix_t` (x/X/o/b); for decimal arms (t = None/d/`_`/`,`)
  it falls to `(',', 3)`. Also `format.rs:683` hardcodes `Some(',')` in the
  `Some(',') | Some('_')` type-char arm. CPython: `_` groups decimal with `_` (3-wide) and
  radix with `_` (4-wide).
- Note: the ValueError `Cannot specify ',' with 'x'.` text and traceback position diverge
  only in caret placement (oracle points at `format(1234, ',x')`, apx points at the f-string
  span) — secondary, same case.

### RED cluster B — `re.RegexFlag` missing → decimal/fractions import crash (4 cases: pn21, pn22, pn23, pn24)

- Every `import decimal` / `import fractions` dies at module import:
  - `_pydecimal.py:6142` → `TypeError: unsupported operand type(s) for |: 're.VERBOSE' and 'object'`
  - `fractions.py:68` → same for `re.VERBOSE | re.IGNORECASE`
- First-hand root: `re.VERBOSE`/`re.DOTALL`/etc (long names) on the native `re` face are
  `ObjKind::Opaque` markers (type name `object`) with no `__or__`; short aliases (I/S/M/X/A/U)
  are plain ints. Hand-built in `crates/ap-run/src/builtins_modules.rs:2119-2147`
  (`re_flag_obj`, gh #671 repr-face pattern) — `build_re` at `builtins_modules.rs:2104`.
- Why the vendored re/ machinery doesn't rescue: `build_re` pre-imports `re._constants`
  (`builtins_modules.rs:2363-2386`); that import execs the vendored
  `vendored_stdlib/re/_constants.py`, whose body aborts with `NameError: name 'LITERAL' is not
  defined` (its `_makecodes()` injects opcode names via `globals().update()` at
  `_constants.py:74`, and subsequent loads — `OP_IGNORE` at `_constants.py:158` — cannot see
  them; see the globals-inject cause below). The failed import falls back to the STUB arm
  (`builtins_modules.rs:2376-2383`) minting a module with only `MAGIC`. With the enum path
  dead, `re/__init__.py`'s IntFlag RegexFlag never materializes and decimal/fractions cannot
  import at all.
- Underlying runtime cause (first-hand repro, `/tmp/gup2.py` probe): a `globals().update(...)`
  call inside a function during module-body exec does not propagate into the module global
  namespace — `exec(src, g)` leaves `OPCODES` in `g` but not `LITERAL`. CPython: visible.
  This is the same failure that would hit any stdlib module using the `_makecodes` idiom.

### RED cluster C — complex is an Opaque pair without numeric protocol (1 case: pn19)

- `abs(complex(3,4))` → `TypeError: bad operand type for abs(): 'object'`; also
  `type(3+4j).__name__` == `'object'` (oracle `complex`), no `.sqrt()`-adjacent surface,
  `f'{c:.2f}'` unreachable (crash upstream).
- Cause site: `crates/ap-run/src/builtins_modules.rs:43742` `make_complex_value` — complex is
  an Opaque (re, im) pair with repr/real/imag attrs only (documented v1 value-model gap,
  comment at 43739-43741). `crates/ap-run/src/builtins.rs:2593-2604` `builtin_abs` handles
  Int/Bool/Float only, no Opaque-complex arm; complex arithmetic (__add__ etc. for 3.75-style
  sums) likewise absent.

## Version note

Oracle 3.14.7; no version-skew masking observed in this band (all deltas reproduce as
first-hand minimal repros against the apx binary).
