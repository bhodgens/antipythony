# STDLEAF-JSON-STR (gh #662 + #668) — 662json lane REPORT

Branch: `fix/662-668-json-str` (worktree /Volumes/tmp/apwt/662json, from origin/main @ 1d2c04d59)
Commit: a2b81f160 (fmt-clean, [unsafe-ok:] tagged, nothing pushed to main)
Binary: /Volumes/tmp/aptarget/662json/release/antipythony (mtime 13:54:45, post-commit tree clean)

## Baseline re-probe (findings were STALE)

The original 9 json REDs + st15 RED in .scratch/stdlib-{json,strmethods}-findings.md were
largely already fixed on main. Fresh probe on origin/main @ 1d2c04d59:

- json: 23/24 GREEN — only js08 RED (traceback caret rendering, pre-existing)
- strmethods: 20/20 GREEN (st15 isdigit/isdecimal Nd already fixed)
- NEW real RED found: `import decimal` / `import re` flag arithmetic crashed.

## Root causes found + fixed (commit a2b81f160)

1. **re flag IntFlag semantics** (interp.rs eval_binop): the native re face's flag constants were
   Opaque markers with `<int_value>` (gh #671) but had no `|`/`&`/`^` — `re.VERBOSE|re.DOTALL`
   (which vendored `_pydecimal` does AT IMPORT) raised TypeError. Added a compose arm with CPython
   IntFlag reprs (definition-order members + `0x1` anonymous tail, `re.NOFLAG` zero face); short
   aliases (re.I/L/M/S/U/X/A) now share the long-name marker (were plain ints — `re.DEBUG|1`
   printed `129` vs `re.DEBUG|0x1`); re.DEBUG is a RegexFlag member; int partners participate.
2. **re._constants stub shadowing** (builtins_modules build_re): build_re pre-imports
   re._casefix/_constants/_parser/_compiler, but the native re face had NO `__path__`, so the
   dotted walk failed and a MAGIC-only stub was installed in sys.modules, shadowing the real
   vendored module forever (SRE_FLAG_* rows absent → _pydecimal import died). Fixed: set the
   vendored package `__path__` before the sub-imports. Now `re._constants` execs the real body
   (SRE_FLAG_*, PatternError, OPCODES) and `from decimal import Decimal` is byte-exact GREEN.
3. **int super().__new__ payload** (interp.rs super-scan): `super().__new__(cls, v)` on an
   int-derived class fell through to `object.__new__` (tuple/list arm had no int twin), dropping
   the payload → `int(a)` raised "not object". Added the `__int__new__` marker arm; enum
   `global_enum`/`_simple_enum(IntFlag)` chains (re.RegexFlag) now work.
4. **embedded_stdlib store regenerated** (data.rs + embedded_stdlib.z): the runtime execs the
   re package face rows from the store; regenerated to carry the re/ package faces.

## Gates

- fmt: CLEAN (`cargo fmt --all -- --check`)
- Pins: `gh662_668_json_str_pins` — **12 passed, 0 failed** (4 lane probes: re-flag compose/repr,
  re._constants surface + Decimal import, int super().__new__ payload, str.isdigit/isdecimal Nd)
- Probes on my binary (fence-run, APX_CE scrubbed):
  - probe-json: **23/24 GREEN** (js08 residual, see below)
  - probe-strmethods: **20/20 GREEN**
  - probe-enum (gh650): **28/28 GREEN**
  - probe-re (gh655 class): **24/24 GREEN**
- Full ap-run suite: failure set IDENTICAL to clean main (verified by stash-diff): pre-existing
  single-test failures in fix_pass (12), gh210_time (1), gh249_bytes (2), gh537_subclass_ctor (1),
  re_differential types_and_names (1), add_note gh466 (14, flaky helper-mtime). My branch adds
  ZERO new failures; the earlier contaminated no-fail-fast comparison (lock contention from a
  duplicate concurrent run) was re-verified suite-by-suite clean.
- Helpers: debug ap-run-eval/ap-run-probe + release antipythony all rebuilt fresh in my target dir.

## Residuals (NOT mine / out of lane)

- js08_object_hook: stdout/rc identical; stderr differs only in traceback caret width + the
  missing inter-module (json/decoder.py) frames — tb_caret rendering face, pre-existing on main.
- `type(re.RegexFlag)` prints `<class 'EnumType'>` vs oracle `<class 'enum.EnumType'>` — the
  metaclass __module__ face; pre-existing, out of lane.
- Pre-existing suite failures listed above (same names, same counts, verified on clean main).
- re.RegexFlag `in`-membership on composites (`re.I in (composite)`) raises TypeError vs oracle
  — __contains__ face out of lane scope; excluded from the pin.
