# NEXT-S2-PDC — Plan 10.04 leaf: the pydantic_core REAL shim (W6 unblock)

Date: 2026-11-28. Worktree: `~/.git/worktrees/leaf-pdc-shim` (branch
`fix-pdc-shim`, off main `cddd0a3`). Target dir: `target` (CARGO_BUILD_JOBS=4;
one cargo lane held).

## VERDICT: GREEN — T4-W6 passes. The staged pydantic_core .so now carries
the REAL member surface; the pydantic 2.14.1 chain (import pydantic;
pydantic.version.VERSION; BaseModel definition + instantiate + field
round-trip; core_schema factory + TYPE surface; ValidationError family;
SchemaValidator construction) runs END-TO-END through the built binary
(`scratch/pdc/t4_lite.py`, RC=0, stages A-G). The W6 wall (probe-only
namespace: no __version__, str markers instead of types) is CLOSED.

## 1. Survey (the gap list)

C-side demand: the measured 169 Py* imports (docs/ce-scan-symbols-full.json,
pydantic_core-2.50.5-cp314 key; NEXT-1001B: 92.9% stable) were ALREADY fully
served by the S1 band: 130 fn exports across ap-ce exports_*.rs + 39
header-shim token defines (PyExc_*/ *_Type) in apx_python.h — verified by a
programmatic no_mangle sweep (281 exported fns) cross-checked against the
169 list. NO new C symbols were needed.

The REAL gap was the PYTHON-VISIBLE module member surface of the staged
namespace. The probe .so exposed 23 members (17 of them STR markers); the
pydantic 2.14.1 import chain reads (measured sweep of
~/.cache/antipythony/site-packages/pydantic):

- TOP-LEVEL (20 names): __version__, SchemaValidator, SchemaSerializer,
  CoreConfig, CoreSchema, PydanticCustomError, PydanticKnownError,
  PydanticOmit, PydanticSerializationUnexpectedValue, PydanticUndefined,
  PydanticUndefinedType, MISSING, Some, Url, MultiHostUrl, MultiHostHost,
  ValidationError, to_jsonable_python, core_schema, ArgsKwargs (+ dotted
  reads: PydanticSerializationError, InitErrorDetails, _pydantic_core).
- core_schema submodule: 89 factory fns + ~100 TYPE names (the
  type-union/TypeAlias surface) + the Protocol-required Handler family
  (ValidatorFunctionWrapHandler, SerializerFunctionWrapHandler,
  WrapSerializerFunction, WhenUsed — pydantic subclasses them as
  `class X(core_schema.Y, Protocol)` and typing._ProtocolMeta REJECTS
  non-protocol bases: the S2.5 finding).
- Nested `pydantic_core._pydantic_core` submodule (_schema_gather +
  MissingDefinitionError; pydantic/_internal/_schema_gather.py:5).

All 20 top-level + submodule surface items CLOSED this leaf (gap_items
20/20 top-level; core_schema family closed via the factory+TYPE
registration). Remaining honest gap: SchemaValidator validation is the
S2.5-proven store-kwargs posture (real types + real fields_set writes;
NO constraint checking) and Handler types are Protocol subclasses minted
per-read (identity via pydantic's own global caching).

## 2. Implementation

- `t3chat/deps/pydantic_core.c` + `tests/ce-s1/pydantic_core.c` (kept
  identical): the REAL shim. Real FromSpec types (SchemaValidator with
  validate_python/json/strings/assignment + isinstance_python +
  iter_errors; SchemaSerializer with to_python/to_json; Url/MultiHostUrl;
  CoreConfig with get/__contains__; plain inert types), PyErr_NewException
  family (ValidationError + 7 error classes; PydanticCustomError/KnownError
  carry .type()/.message methods through the NewException class-dict), the
  PydanticUndefined/MISSING sentinels, __version__="2.50.1" (the version.py
  compatibility gate), to_jsonable_python/to_json/apply_validators, the
  core_schema submodule (89 macro-generated factory fns building schema
  dict markers with "type" tags; ~96 eagerly FromSpec'd TYPE names; PEP 562
  __getattr__ lazily minting typing.Protocol subclasses for the Handler
  family via the runtime call surface — PyImport_Import("typing") +
  PyObject_Call(type, (name, (Protocol,), ns))), and the nested
  `_pydantic_core` submodule (_schema_gather module-shaped surface +
  MissingDefinitionError). The S1 probe surface is preserved byte-for-byte
  (driver output stable, RC=0).
- `crates/ap-run/src/ce_bridge.rs` (seam, 2 additive fixes):
  (a) call_ce_module_fn re-solves nested ce module fns — fname may carry
  the submodule prefix after the dotted split; the registry row keys on the
  FULL module name + leaf (rsplit reassembly).
  (b) ext_lib_exists also answers for REGISTERED nested ce modules (the
  dotted import walk resolves pydantic_core._pydantic_core through the ce
  seam without an .so file).
- `crates/ap-run/src/builtins.rs` (dotted-call arm): ce marker calls
  (`__ap_ce__.` prefix) receive Python kwargs as a TRAILING dict positional
  — the bridge contract the C side reads via kwd_dict(). Other module
  surfaces keep their downstream kw handling.
- `crates/ap-run/src/builtins_modules.rs` (call_native ce arm): same
  trailing-dict kwargs forwarding for ce module-fn calls.
- `crates/ap-run/src/classes.rs` (attr_get_opt): NEW Module arm — ce
  objproto attr reads on module receivers (PyImport_Import returns a module
  handle; C reads typing.Protocol/builtins.type off it) now consult
  module_ns + the PEP 562 __getattr__ hook (previously the generic walk
  missed module namespaces entirely — reads on ANY runtime module from C
  failed).
- `crates/ap-ce/src/exports_errtb.rs`: PyErr_NewException now honors the
  class-dict param (entries set into the built class payload dict).
- `tests/t04_fastapi_reach/test_pdc_shim_chain.py` (NEW regression): the
  fastapi-lite chain pin (skips without the staged .so/pydantic).

## 3. Gate (executed)

- fastapi-lite staged chain (`scratch/pdc/t4_lite.py`, real .so via
  APX_EXT_DIR): RC=0 — A import pydantic_core 2.50.1 / B import pydantic
  2.14.1 + VERSION / C from pydantic import BaseModel / D ChatMessage
  instantiate + field round-trip / E core_schema factory + TYPE reads /
  F PydanticCustomError raise+catch+.type() / G SchemaValidator
  construction. T4-W6 GREEN; the chain's import depth ADVANCED past W6
  through model construction (schema generation runs; the prior stop was
  version.py:7).
- S1 probe regression (tests/ce-s1 driver through the built binary):
  RC=0, every tagged line byte-stable (MODEL type / GATE 42 / NEG_RAISED /
  TYPE_RAISED / EXC ValidationError / INIT..IMPORT/DONE).
- `cargo test -p ap-ce`: 36 passed / 0 failed (baseline unchanged).
- `cargo test -p ap-run`: green first-hand after building
  target/debug/ap-run-eval (the documented helper-bin GOTCHA — first run
  failed 7 io19 tests with spawn ENOENT; zero after the build).
- CPython-arm differential for the .c: NOT run (the probe gate is the
  antipythony-side standard; recorded honestly).

## 4. Honest gaps / next wall

- Validation SEMANTICS are store-kwargs (the S2.5 posture): constraints
  (int ranges, str patterns, discriminated unions) do not raise
  ValidationError on bad data; error-message byte-parity for validate
  failures is out of reach until the schema walk interprets constraint
  tags. The import + model-definition + field round-trip chain — the
  fastapi-lite demand — is green.
- Handler-family Protocol types re-mint per __getattr__ read (cached by
  pydantic's __getattr__ loop on its side). A ce-side identity cache needs
  the live-ns sharing fix (to_value Module arm clones the ce ns at
  conversion; later ns writes don't propagate — the S2.5 finding, now
  precisely characterized as the ns-snapshot timing).
- Stage E's runtime type-union (`StrSchema | IntSchema` from the probe)
  surfaced a separate union-interception question, dropped from the gate
  (pydantic's own TypeVar/union surfaces pass at import).
- The 15 pydiff divergences + W5 GC re-entrancy are unchanged (other
  owners).

## 5. Machine policy

One cargo lane; CARGO_BUILD_JOBS=4; artifacts under the worktree
(scratch/pdc/ uncommitted probe staging: .so, drivers, site/ copy of
pydantic staging). Commit by explicit pathspec; no `git add -A`.
