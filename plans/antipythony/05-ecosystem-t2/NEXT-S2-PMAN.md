# NEXT-S2-PMAN — Plan 05 leaf: S2 pydantic.main re-entrant lazy-import wall (issue #20)

Date: 2026-11-28. Worktree: `~/.git/worktrees/leaf-plan5-s2` (branch
`fix-plan5-s2`, off main `7b148a5`). Target dir: `target/` in-worktree
(CARGO_BUILD_JOBS=4; one heavy cargo lane held politely — a sibling
classx-small lane was mid-build at session start, waited for it to drain).

## VERDICT: S2 GREEN — the staged pydantic 2.14.1 chain imports THROUGH the
documented S2 wall (`from pydantic import BaseModel`) and completes model
instantiation + field round-trip (D stage), stdout byte-identical vs
CPython 3.14.7. All engine gates green first-hand.

## Wall re-verification (mandatory first step — findings)

The issue #20 dependency chain named the S2 wall as "pydantic's PEP-562
module `__getattr__` re-entrantly imports pydantic.main from a
partially-initialized pydantic module" (engine fix expected). Re-verified
against CURRENT main first, as instructed:

1. **The re-entrant lazy-import mechanism is ALREADY FIXED on main.** The
   F-STRUCT-1 core fix (3eae982, NEXT-STRUCT1.md) — `import_module` seam
   order so from-imports consult sys.modules + module `__getattr__`
   without re-entering the importer — plus the T3-S2/S2.5 fixes (65051a1,
   ff138ad..4a270b5, all merged) cover the recorded shape. The committed
   minimal repro (tests/struct1/P/ re-entrant lazy import of a
   partially-initialized package) passes byte-identical on this leaf's
   base. NEXT-TOPLEVEL-COMPLETION's "F-STRUCT-1 was the next leaf" note
   was stale for this shape; no importer restructuring was needed.
2. **The REAL S2 blocker on current main was a DIFFERENT engine bug + a
   stale shim staging**: re-running the staged chain reproduced
   "cannot import name 'BaseModel'" as a SECONDARY surface (exactly the
   NEXT-T3-S2 CORRECTIONS posture).

## The engine bug found + FIXED (aadc0ae)

**Module-scope `except X as e` binding poisoned later rebinding of the
same name with UnboundLocalError.**

- The except-handler bind site (interp.rs exec_try) wrote the caught
  exception into `frame.store_local` EVEN at module scope. The implicit
  post-handler unbind (`frame.delete_name`) then left an EMPTY
  `Loc::Slot` in the locals map (the F9 empty-slot rule from the
  2026-11-27 bughunt — correct for FUNCTION co_varnames semantics).
- At module scope, `store_name` writes assignments to GLOBALS. Every
  later `e = ...` hit the dead locals slot first in `frame.lookup` →
  UnboundLocalError, forever, with the globals write invisible.
- This is the actual root cause of the stdlib gate's a3_oserror
  differential failure (`except FileNotFoundError as e:` ... then
  `e = OSError(1, ...)` at module level) AND of the ImportError surface
  in the pydantic chain (its dataclasses/annotationlib walk rebinds
  except-as names at module scope inside the vendored stdlib).
- Fix: (1) bind site uses `store_global` when `frame.is_module &&
  class_ns.is_none()`, `store_local` otherwise; (2) `delete_name` at
  module scope REMOVES the locals entry (module frames have no
  co_varnames classification to preserve); function-scope F9 unchanged.
- Pinned corpus-first: `import_differential::except_as_module_scope_
  rebinding` (byte-exact vs CPython 3.14, covers the two-handler +
  module-level rebinding shape).

## Chain progress (staged pydantic 2.14.1 + pure-py pydantic_core shim)

Staging under `tests/s2-chain/` (driver + shim committed; wheel copies
reproducible from the uv cache per README — never committed). Shim
upgrades over NEXT-T3-S2.5's spec, each driven by a real wall:

- `PydanticUndefinedType`, `CoreConfig`, `MISSING`, `Some`, `CoreSchema`,
  `PydanticCustomError/KnownError/Omit`, `Url`, `MultiHostUrl`,
  `to_jsonable_python` on the `_pydantic_core` namespace (2.14.1 reads
  these at import).
- `MissingDefinitionError` via a `_schema_gather` namespace object +
  `gather_schemas_for_cleaning` returning the GatherResult TUPLE
  `({}, [])` (pydantic._internal._schema_gather unpacks it; the shim's
  empty definitions mean zero collected references).
- Dynamic Protocol-shaped Handler classes need `_is_protocol: True` in
  the type() namespace — CPython typing checks
  `getattr(base, "_is_protocol", False)` on EVERY Protocol subclass
  base; issubclass is NOT enough. Also `__class_getitem__` on the
  generic shim classes (ValidationInfo[Any] subscription at
  functional_validators.py:637).
- `SchemaValidator.validate_python(self_instance=...)` must seed
  `__pydantic_fields_set__` BEFORE assigning fields — pydantic's own
  `_model_field_setattr_handler` reads it on every field set (the
  readback-after-assign order crashed 'ChatMessage' object has no
  attribute '__pydantic_fields_set__').

Result: S0 (import pydantic_core) OK → S1 (import pydantic) OK → S2
(from pydantic import BaseModel) OK → D (instantiate ChatMessage,
read fields) OK; stdout byte-identical with CPython 3.14.7, RC=0 both.

## Gates (executed first-hand, final tree)

- `cargo test -p ap-run`: 23 suites, **256 passed / 0 failed** (includes
  tier_seam_differential 3/0 — NOTE: its memory-pressure preflight
  (vm_stat Pages free × 16KB > 2GB) REFUSED to start 3x while sibling
  sessions held host RAM at ~1.4GB free; retry after pages freed =
  green. This is an environment gate, not a code gate; on a pressured
  host expect refusals.)
- `cargo test -p ap-run --test import_differential`: **7 passed / 0
  failed** (incl. the new pinned probe).
- `cargo test -p ap-cli --test stdlib_modules_differential`: **48 passed
  / 0 failed** (a3_oserror_str_format_differential — red at session
  start — now green from the engine fix).
- `scripts/unsafe_report.sh --diff`: zero new unsafe.
- rustfmt clean on changed files.
- Debug helper bins rebuilt in `$CARGO_TARGET_DIR/debug` (ap-run-eval +
  ap-run-probe via `cargo test -p ap-run` / `cargo build -p ap-cli
  --bins`) — GOTCHA repeated: `cargo test -p ap-run` does NOT rebuild
  ap-cli bins; differential suites silently test a STALE ap-run-eval.

## Honest scope

- D stage passes through the PURE-PY pydantic_core shim (store-kwargs
  validation; no real schema evaluation). The REAL pydantic_core
  extension surface is Plan 10.04, unchanged.
- Deeper pydantic surfaces (model_config deprecation walk, serialization
  round-trips beyond to_python vars() dump) exercised only as far as the
  D-stage probe reaches.
- T4 fastapi W6's pydantic-import face: the version.py `from
  pydantic_core import __version__` face is now satisfiable through the
  shim staging (S1 green); full fastapi import still needs the staged
  chain extended (starlette/anyio env) — not attempted in this leaf.
- FUZZ_SEEDS.txt modification in the worktree is a SIBLING's side
  effect — reverted, not committed (same convention as NEXT-T3-S2).

## Machine policy

One cargo lane; CARGO_BUILD_JOBS=4; CARGO_TARGET_DIR=$PWD/target; work
under `~/.git/worktrees/leaf-plan5-s2` (branch fix-plan5-s2, heads
aadc0ae + 25a24a7). No push, no merge.
