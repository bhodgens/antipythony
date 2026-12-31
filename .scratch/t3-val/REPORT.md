# gh #614 — t3chat S2-instantiate wall: validate_python shim face must populate model fields

**VERDICT: FIXED.** Branch `fix/614-validate-python`, commit `3a2d137c`
(worktree `/Volumes/tmp/apwt/t3-val`, off origin/main `50aee682`).
t3chat ladder FULL S0→S5 RC=0, stdout **byte-identical** vs CPython 3.14.7
(sha `649c4bcf…`, the historic T3-CLOSE gate sha). RED-first differential
pin landed. Zero new failures in the owned release suites.

## Root cause

`ChatMessage(role, content, turn)` → pydantic 2.14.4 `BaseModel.__init__` →
`__pydantic_validator__.validate_python(data, self_instance=self)`, the ce
shim face in `t3chat/deps/pydantic_core.c` (`sv_validate_python`,
self_instance arm). The shim populated the instance via
`PyObject_SetAttr(self_instance, k, v)` **per field**, and only set
`__pydantic_fields_set__` AFTER the loop.

But `PyObject_SetAttr` routes through pydantic's `BaseModel.__setattr__`
override → `_setattr_handler('role', …)` → `_model_field_setattr_handler`
(main.py:109), which does `model.__pydantic_fields_set__.add(name)` — and
`__pydantic_fields_set__` is NOT set yet during the loop →
`AttributeError: 'ChatMessage' object has no attribute 'turn'` escaping the
C call. The ce bridge wraps a C `return 0`-with-exception-set as
`SystemError: <built-in function validate_python> returned a result with an
exception set` — the recorded wall bytes.

CPython's REAL pydantic_core writes the model dict at C level (bypassing
`__setattr__`) and publishes `__pydantic_fields_set__` after. The repo's own
pure-py shim (`t3chat/deps_pure/pydantic_core/_pydantic_core.py:575-583`)
already had that exact shape — only the C face was wrong.

Probe evidence (worktree t3chat/t3probe2..11, uncommitted):
- `_model_field_setattr_handler` on a bare `cls.__new__()` instance raises
  exactly `'ChatMessage' object has no attribute '__pydantic_fields_set__'`;
- post-SystemError attr reads SUCCEEDED (dict was populated; the failure is
  the AttributeError escaping, not missing data);
- fields_set-first ordering → GREEN (ordering proof).

## Fix (commit 3a2d137c)

`t3chat/deps/pydantic_core.c` `sv_validate_python` self_instance arm:
populate `self_instance.__dict__` directly (dict merge, real-core
semantics), then publish `__pydantic_fields_set__`/`__pydantic_extra__`/
`__pydantic_private__` into the same dict. `libpydantic_core.so` rebuilt
via `build-ext`; staged `deps/apx_python.h` refreshed from `include/`.
Same-source copy synced: `tests/ce-s1/pydantic_core.c` (the
`test_copies_of_the_probe_stay_identical` pin).

## CPython-oracle-arm parity fixes (same shim source, compat header)

Re-running the FULL ladder on the oracle arm
(`APX_CPYTHON_BUILD` + tests/ce-spike compat header; real CPython 3.14.7
+ pydantic 2.14.4 staged) exposed five latent shim/compat defects, all fixed:

1. `core_schema.__getattr__` ns-hit is a **dict lookup** now — a module-attr
   read that misses re-enters the PEP-562 hook on CPython and looped forever
   in `cs_getattr` (sampled: pure `cs_getattr/PyObject_GetAttr` recursion,
   99% CPU; the engine's module attr walk masked the shape).
2. Compat FromSpec impl installs nested spec names under the **BARE member
   name** (`strrchr`; was `strchr` → `core_schema.X` keys) and routes
   `pydantic_core.core_schema.*` into the cs module (matches the engine's
   dotted-name install route).
3. Minted cs types are **parameterized-Generic subclasses**
   (`types.new_class(nm, (Generic[T],))`) — pydantic annotates
   `ValidationInfo[Any]` (functional_validators.py:637); FromSpec'd types
   aren't subscriptable and `setattr(__class_getitem__)` on them
   **bus-errored** (sampled, bisected).
4. cs factory fns + `validate_python`/`validate_json`/`validate_strings`
   are **METH_KEYWORDS on the oracle arm** (the trailing-dict kwargs
   contract exists only on the engine bridge — kwargs were dropped, so
   e.g. `model_schema(..., ref=…)` lost `ref` → `KeyError: 'ref'`).
5. `CoreConfig` has a kwargs-accepting tp_init on the oracle arm storing
   config onto the type (`.get()` face reads it) — `_config.py:218` calls
   `CoreConfig(title=…)`.

Oracle-arm staging (uncommitted, reproducible):
`t3stage-cpy/site-packages` = pydantic 2.14.4 chain (from
`~/.cache/antipythony/site-packages`) + httpx 0.28.1/anyio 4.16.0/certifi
2026.11.20/h11 0.16.0/httpcore 1.0.9/idna 3.20/rich 15.0.0/pygments 2.21.0/
markdown_it 4.4.0/mdurl 0.1.2 (uv archive leaves) + the CPython-built shim
as `pydantic_core/pydantic_core.so` with a re-exporting `__init__.py` that
also registers the dotted submodule names in `sys.modules`. Product arm
staging: `t3stage/site-packages` (same wheels; shim rides `APX_EXT_DIR`).

## RED-first differential pin

- Driver `tests/ce-s1/gh614_validate_python_driver.py`: ChatMessage
  instantiate ×2, field round-trip, `__pydantic_fields_set__`/extra/private.
- Committed fixture `tests/ce-s1/expected/gh614_validate_python_cpython314_stdout.txt`
  (CPython 3.14.7 arm, real core).
- `tests/t04_fastapi_reach/test_gh614_validate_python_populate.py`:
  fixture check + oracle-replay + product arm.
  **RED proof (pre-fix binary, recorded in the run before the fix):**
  `test_shim_face_populates_fields_byte_exact` FAILED with the exact wall —
  `AttributeError: 'ChatMessage' object has no attribute 'turn'` →
  `SystemError: <built-in function validate_python> returned a result with
  an exception set`, RC=1. **GREEN post-fix** (byte-exact vs fixture).

## Gates (executed, not claimed)

| gate | result |
|---|---|
| t3chat FULL ladder S0–S5 (worktree release binary, fenced) | RC=0, `S2 OK user hello 1` … `DONE True` |
| byte-compare vs CPython 3.14.7 oracle arm | **identical**, sha `649c4bcfd44a44d922851e2b99b0e8cc87bebe804ef026af69fe81278988f9d0` both sides |
| ap-run full (release, worktree target-r20) | **113 suites, 1757 passed / 0 failed, RC=0** |
| ap-cli `stdlib_modules_differential` | **60 passed / 0 failed** |
| t04_fastapi_reach pin suite (incl. new pin) | **13 passed / 0 failed** (8 skips: donor-venv/staging-absent guards) |
| `cargo fmt --all --check` | clean |
| unsafe delta | none (C shim + test staging only, zero Rust delta) |

`wall_still_present_at_tip`: TRUE — reproduced live at origin/main
`50aee682` with the warm target-r20 binary before branching (exact #614
bytes). `works_at_dispatch_tip`: FALSE pre-fix; TRUE post-fix on the branch.

## Honest scope / notes

- The ladder's S3–S5 need staged httpx/rich (file-cache wheels staged per
  the leaf-10 posture); staging dirs are uncommitted by convention.
- The oracle-arm shim fixes are production shim code (shared source,
  `#ifdef APX_CPYTHON_BUILD`-split where behavior legitimately differs by
  runtime); the compat-header changes live in `tests/ce-spike/`.
- The ce-s1 probe copy sync also refreshed `tests/ce-s1` — the pairing pin
  (`test_copies_of_the_probe_stay_identical`) caught the drift exactly as
  designed (one transient RED, fixed by syncing).
- transient red during the wave: `ap-run` full needed debug helpers
  (`ap-run-eval`, `ap-run-probe`) built in the fresh worktree target —
  broken-SETUP failures, not product regressions (helper_bin.rs panics name
  the missing binary).
- Disk: /Volumes/tmp stayed ≥ 78G free throughout; worktree target-r20
  incremental ~16G total (fresh tree incl. debug helpers).
