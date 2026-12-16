# ap-codegen-cpyc: CPython 3.14 `.pyc` emitter (leaf #351, v1)

Status: **v1 scoped, corpus-gated**. Branch `feat/351-cpyc`. Never pushed.

## 1. Goal

Emit CPython-3.14-loadable `.pyc` artifacts from antipythony's front end
(ap-parse → ap-ir), so precompiled ecosystems (site-packages `.pyc` caches,
zipimport) can consume antipythony-compiled modules and cold-start can skip
source parsing. The exit gate is a **roundtrip differential**: every corpus
file compiled by ap-codegen-cpyc must (a) LOAD in the live oracle
`/opt/homebrew/bin/python3.14` (3.14.7, `importlib.util.MAGIC_NUMBER`),
(b) RUN there with stdout/exit-code byte-exact vs. running the source
directly, and (c) in the stretch mode, marshal-reproduce the oracle's own
compilation byte-for-byte.

## 2. Ground truth (probed live on the 3.14.7 oracle, 2026-12-12)

Everything below was verified against the live interpreter, not from memory:

- Magic: `importlib.util.MAGIC_NUMBER = b'\xcb\x0e\x0d\xna'`-shaped, exactly
  `2b 0e 0d 0a` (LE u16 = **3627**), followed by 12 bytes: u32 flags,
  u32 mtime (or source hash), u32 source size. Direct `python3.14 file.pyc`
  execution works with a zero flags/mtime/size header (probed).
- Code object marshal order (confirmed against CPython 3.14.7
  `Python/marshal.c` fetched from the v3.14.7 tag):
  `argcount, posonlyargcount, kwonlyargcount, stacksize, flags` (5× i32 LE),
  then objects: `co_code` (bytes), `co_consts`, `co_names`,
  `co_localsplusnames`, `co_localspluskinds` (bytes), `co_filename`,
  `co_name`, `co_qualname`, i32 `co_firstlineno`, `co_linetable`,
  `co_exceptiontable`.
- marshal v5 (FLAG_REF 0x80, TYPE_REF 'r', interned-string always
  ref-flagged). TYPE_CODE 'c' gets FLAG_REF only when the object is not
  uniquely referenced — nested code consts observed both as `0xe3` (ref'd)
  and `0x63` (single-ref). Since our writer decides statically, the writer
  flags code consts `0xe3` uniformly; the loader accepts either.
- localsplus kinds byte flags (confirmed by marshalling
  `def f(a, b=2, *args, c, d=4, **kw)`): `ARG_POS=0x02, ARG_KW=0x04,
  ARG_VAR=0x08, HIDDEN=0x10, LOCAL=0x20, CELL=0x40, FREE=0x80`.
- 3.14 opcode numbers (`opcode.opmap` probed): RESUME=128,
  LOAD_SMALL_INT=94 (oparg 0..255; otherwise LOAD_CONST of an int const),
  STORE_NAME=116, LOAD_NAME=93, LOAD_GLOBAL=92 (oparg = idx<<1 | push_null),
  LOAD_ATTR=80 (oparg = idx<<1 | method_flag), LOAD_CONST=82, PUSH_NULL=33,
  CALL=52 (3 cache units), CALL_KW=55 (3 cache units, names tuple on TOS
  in **call order**), BINARY_OP=44 (5 caches; NB_ opargs 0=+ 5=* 6=% 11=/
  13=+= 23=-=, per `dis` argrepr), COMPARE_OP=56 (1 cache; oparg per
  `cmp_op` table: `<` 2, `==` 88 = bool() hint encoding — probed
  `bool(<)`=18, `bool(==)`=88), POP_JUMP_IF_FALSE=100 (1 cache),
  POP_JUMP_IF_TRUE=103, JUMP_FORWARD=77, JUMP_BACKWARD=75 (1 cache),
  GET_ITER=16, FOR_ITER=70 (1 cache; END_FOR=9 + POP_ITER=30 at loop exit),
  BUILD_TUPLE=51/BUILD_LIST=46/BUILD_SET=48/BUILD_MAP=47, LIST_EXTEND=79,
  STORE_SUBSCR=38, DELETE_SUBSCR=8, STORE_ATTR=110 (4 caches),
  STORE_FAST=112, LOAD_FAST_BORROW=86, LOAD_FAST_BORROW_LOAD_FAST_BORROW=87
  (packed two-operand), STORE_FAST_LOAD_FAST=113, LOAD_FAST_AND_CLEAR=85,
  MAKE_FUNCTION=23, SET_FUNCTION_ATTRIBUTE=108 (attr: 1=defaults,
  2=kwdefaults, 8=closure), IMPORT_NAME=73, IMPORT_FROM=72,
  LOAD_BUILD_CLASS=21, LOAD_LOCALS=22, STORE_DEREF=111, LOAD_DEREF=83,
  MAKE_CELL=97, COPY_FREE_VARS=60, SWAP=59, COPY=59-family=59,
  UNPACK_SEQUENCE=119 (1 cache), RETURN_VALUE=35, RETURN_GENERATOR=34,
  YIELD_VALUE=120, RESUME=128 (oparg 0 entry / 5 after yield),
  CALL_INTRINSIC_1=53 (INTRINSIC_STOPITERATION_ERROR=3 at generator end),
  PUSH_EXC_INFO=32, POP_EXC_INFO-family POP_EXCEPT=29, CHECK_EXC_MATCH=6,
  RERAISE=105, TO_BOOL=39 (3 caches), CONTAINS_OP=57, IS_OP=74,
  NOT_TAKEN=28, NOP=27.
- **Cache units**: 3.14 superinstructions reserve 2-byte inline-cache slots
  after: LOAD_GLOBAL 4, BINARY_OP 5, CALL 3, CALL_KW 3, LOAD_ATTR 9,
  STORE_ATTR 4, COMPARE_OP 1, CONTAINS_OP 1, POP_JUMP_IF_* 1,
  JUMP_BACKWARD 1, FOR_ITER 1, UNPACK_SEQUENCE 1, STORE_SUBSCR 1, SEND 1,
  TO_BOOL 3 (`opcode._inline_cache_entries` probed). Jump/call targets and
  the line table count in **code units** (2 bytes incl. caches).
- Line table (`co_linetable`) format re-derived and **byte-exact verified**
  against oracle output for two probe programs: entry byte
  `0x80 | code<<3 | (len-1)`; kinds SHORT0..9 (col group ×8, low nibble
  delta), ONE_LINE0..2 (absolute col pair, line delta +0..+2),
  NO_COLUMNS=13, LONG=14 (signed-varint line delta, varint endline delta,
  varint col+1, varint endcol+1; 6-bit varint, cont bit 0x40), NONE=15.
  Base line = `co_firstlineno`; ONE_LINE/LONG update the running line,
  SHORT does not. Consecutive instructions sharing one location are fused
  into one entry covering their combined unit count (chunked at 8).
- Exception table (`co_exceptiontable`) format verified byte-exact by
  re-encoding the oracle's try/except/else/finally table: 6-bit varints
  (cont 0x40), first item's first byte carries the 0x80 start marker;
  items are `start(units), size(units), target(units), depth<<1|lasti`.
- String interning: `co_names` / attr / global strings are always interned
  (TYPE_SHORT_ASCII_INTERNED 'Z' / TYPE_ASCII_INTERNED 'A' / TYPE_INTERNED
  't', +FLAG_REF). String constants: ASCII → interned variants observed;
  non-ASCII → plain TYPE_UNICODE 'u'. Bytes consts → TYPE_STRING 's'.
  Ints in [-2^31, 2^31) → TYPE_INT 'i'; larger → TYPE_LONG 'l' (u32 digit
  count with sign in the count's sign, then 15-bit digits LE, verified
  against the 41-digit const). Floats → TYPE_BINARY_FLOAT 'g'. Tuples < 256
  elements → TYPE_SMALL_TUPLE ')'. Singletons N/T/F/'.'.

## 3. Architecture

New crate `crates/ap-codegen-cpyc` (workspace member), dependency shape
mirrors ap-codegen-wasm:

```
source → ap_parse::parse → ModuleAst (ruff AST + source)
       → ap_parse::lower → (ap_ir::Module, ScopeInfoModule)
       → ap_codegen_cpyc::compile_module(...)
       → Vec<u8> (.pyc: 16-byte header + marshal payload)
```

- **Input**: the ap-ir module (same front end as `run`, so accepted-language
  parity is the interpreter's), plus `ScopeInfoModule` for
  cell/free/global classification, plus the `ModuleAst` ruff AST for
  **byte spans** (line/end-line/col/end-col per node — ap-ir carries only
  1-based lines, and the linetable needs 0-based columns and end positions,
  probed as load-bearing for byte-exact linetables).
- **Two-phase emitter**: walk the IR and emit `(Instr, position)` pairs
  with placeholder jump targets into a per-scope `Unit`; then a fixup pass
  computes unit offsets (opcode + its cache units), patches jumps
  (forward JUMP_FORWARD / backward JUMP_BACKWARD), computes
  `co_stacksize` (per-instruction max stack delta + cache-safe bound),
  builds the line table and exception table, then marshals.
- **Fail-closed**: like ap-codegen-wasm's `CodegenError::Unsupported`, any
  construct outside the v1 slice is named and refused; never a silent
  miscompile. Refusal granularity: the whole module (v1).

## 4. v1 scope (what the writer supports)

Per-scope code objects, module scope + def/lambda/class scopes:

- **Statements**: ExprStmt, Assign (Name/Tuple/Subscript/Attribute
  targets), AugAssign, AnnAssign (value form), Return, If/Elif/Else,
  While (with else), For (with else, tuple targets), Break/Continue/Pass,
  Global/Nonlocal (via scope info), Import/ImportFrom (incl. `as`),
  Del (name/subscript/attr), LocalDef (nested def/lambda), LocalClass,
  docstrings, Assert.
- **Class defs** in the full 3.14 shape: LOAD_BUILD_CLASS sequence, class
  body prologue (`__name__/__module__/__qualname__/__firstlineno__`,
  `MAKE_CELL __classdict__`, `LOAD_LOCALS/STORE_DEREF __classdict__`),
  epilogue (`__static_attributes__` tuple of assigned attrs,
  `__classdictcell__`), methods with CO_METHOD flag (0x8000000, probed
  `0x8000003`).
- **Expressions**: literals (int small/big, float, str, bytes, bool, None,
  Ellipsis, f-strings only if already lowered to joins — not in v1), Name,
  BinOp, UnaryOp, BoolOp (and/or), Compare (chained), Call (positional +
  keyword + `*`/`**`), Attribute (load/store/method), Subscript,
  List/Tuple/Set/Dict displays (incl. `**` unpack and starred), Slice,
  conditional expressions, comprehensions (list/set/dict/gen-expr as
  nested scopes with the 3.14 LOAD_FAST_AND_CLEAR/SWAP cleanup shape),
  lambda, yield/yield-from (generators: RETURN_GENERATOR prologue,
  RESUME 5 resumes, CALL_INTRINSIC_1 STOPITERATION_ERROR epilogue).
- **Scope handling**: localsplus layout = args (pos-only, pos-or-kw,
  vararg, kw-only, kwarg) then locals then cells then frees, kinds bytes
  per the probed flag table; COPY_FREE_VARS n at function entry; MAKE_CELL
  for cellvars in class bodies (functions get implicit MAKE_CELL via the
  localsplus kinds — probed: function bodies did NOT emit explicit
  MAKE_CELL for cell locals, class bodies DID for `__classdict__`).
- **Marshal writer**: full v5 subset needed above (codes, ints, big ints,
  floats, strings with the interned/ascii/unicode split, bytes, small
  tuples, tuples, singletons, refs table with the interned-string rule).
- **Header**: magic 3627 (`2b 0e 0d 0a`), flags=0, mtime=0, size=0 —
  byte-stable output (same property as the wasm backend's no-timestamps
  rule). A follow-up leaf can thread real mtime/size for cache
  compatibility; zero-header is loadable by direct execution (probed) and
  by importlib when `check_source` flags are absent.

## 5. Out of v1 (named refusals)

`async def`/await/async-for/async-with, match statements, try/except/finally
(exception-table arcs are specified in §2 but deferred to v1.1 to bound the
first landing — the corpus excludes try), `import *`, decorators with
arguments beyond the supported call slice, star-imports, `nonlocal` at
class scope, dict/set comprehensions beyond the probed shape, `type
params` (PEP 695). Each refusal is an explicit error naming the construct.

## 6. Differential harness

`tests/cpyc_roundtrip.rs` + a Python driver `scripts/cpyc_roundtrip.py`:

1. For each corpus file `corpus/cpyc/*.py`: run under the oracle
   (`/opt/homebrew/bin/python3.14`, ABSOLUTE path per the skill rule),
   capture stdout+rc.
2. `antipythony build --pyc <file>` → `<file>.pyc` (new CLI verb next to
   `build --wasm`, same fail-loud string conventions).
3. Load the .pyc **in the oracle** (marshal from the payload, exec the
   code object in a fresh namespace) — capture stdout+rc. Loads = no
   exception during unmarshal/exec compile stage.
4. Byte-exact diff of stdout and rc; `byte_exact = (stdout == oracle
   stdout) && (rc == oracle rc)`.
5. Stretch check per file: `marshal.dumps(compile(source))` in the oracle
   vs our payload — byte-identity is recorded per file but is NOT the v1
   gate (execution equivalence is); reported in notes.

Corpus (12 files, `tests/cpyc-corpus/`): arith (int/float/bigint),
strings (concat/format-free, slicing), dict ops, list ops, function
(args/defaults/kwonly/varargs/kwargs), recursion (fib), closures, class
(methods/__init__/attributes/inheritance-free), imports (math, os,
sys.arguments-free), generators, comprehensions, boolop/compare control
flow. All prints chosen to pin values, not just exit codes.

## 7. Gates

| gate | definition |
|---|---|
| cpyc-roundtrip | every corpus file: loads, runs, stdout+rc byte-exact vs oracle 3.14.7 |
| stdlib_modules | 60/60 unregressed (`cargo test -p ap-run` stdlib slice on the branch build) |
| fmt/clippy | `cargo fmt --all --check`, `cargo clippy -p ap-codegen-cpyc` (workspace lints, unwrap_used=warn) |

## 8. Risks / notes

- The oracle's `compile()` positions come from ruff-compatible AST spans;
  CPython uses its own parser but spans agree on the probe corpus. Any
  span disagreement shows up as a linetable diff, caught by the stretch
  check, not by the run gate.
- LOAD_SMALL_INT only for oparg ≤ 255; negative and >255 ints are consts
  (probed: `-5` → LOAD_CONST, `300` → LOAD_CONST).
- CALL emits the callee's NULL *before* args (probed order: LOAD_NAME
  f, PUSH_NULL, args..., CALL n). Class-call sites push LOAD_BUILD_CLASS,
  PUSH_NULL, body-code MAKE_FUNCTION, name const, CALL 2.
- Generator frames start with RETURN_GENERATOR, POP_TOP, RESUME 0; each
  yield resumes with RESUME 5; a `return` in a generator ends with
  CALL_INTRINSIC_1 3 (STOPITERATION_ERROR), RERAISE 1 (probed).
- Byte-stability: identical input → identical bytes (no timestamps, no
  HashMap iteration in any table — BTreeMap/Vec only), matching the
  wasm backend's determinism contract.
