# T4 staging leaf — pydantic/pydantic_core version-coherence wall (gh #599)

VERDICT: RED at S3 — the version-coherence wall is CLEARED by staging, the ladder
advances to a NEW engine wall (`class X(str, Enum)` member creation). An engine fix
IS needed. Staging work STOPPED per the brief's discipline.

- Binary (READ-ONLY): /Volumes/tmp/aptarget/t-recon/release/antipythony
  sha256 f45ccaebcf51a13584c626badbb9d152826bb94ea62267144cbd966c4128e2c0 (verified).
- Oracle: /opt/homebrew/bin/python3.14 = Python 3.14.7 (verified, printed in logs).
- venv: /Users/caimlas/.venv/lib/python3.14/site-packages (NEVER modified in place).
- Worktree: /Volumes/tmp/apwt/t4-stage (detach @ 05d4ce20). Ladder runs from here.
- Staging root: /Volumes/tmp/t4stage/ . Every antipythony run fenced
  (fence-run.sh; peaks 9.8-15.2 MB RSS — far under the 8 GB kill).

## 1. Wall re-verification (baseline shape reproduced exactly)

Env `ANTIPTYHONY_PATH=<venv sp> APX_EXT_DIR=/Users/caimlas/git/antipythony/t3chat/deps
APX_GC_THRESHOLD=100000000`, fenced:
```
SystemError: The installed pydantic-core version (2.50.5) is incompatible with the
current pydantic version, which requires 2.46.4. ...
```
(peaks 12.2 MB; /Volumes/tmp/t4stage/apt.shim-repro)

Facts established:
- venv disk state is ALREADY COHERENT: pydantic 2.13.4 + pydantic_core 2.46.4
  (CPython imports both; the pin lives at pydantic/version.py:22).
- The baseline SystemError comes from the ce SHIM (t3chat/deps/libpydantic_core.so,
  rebuilt 2026-12-21; `__version__ = "2.50.5"` at pydantic_core.c:1061) winning the
  import seam: the engine consults APX_EXT_DIR dlopen BEFORE the file finder
  (importer.rs:1656 dotted / :1758 top-level).
- WITHOUT the seam, the engine reaches pydantic_core/__init__.py:8 and dlopens the
  venv's REAL CPython-built .so →
  `ImportError: dlopen(...): symbol not found in flat namespace '_Py_TYPE'`
  (the binary exports 10,786 symbols; no _Py_TYPE). The venv-real-core route is the
  Plan 10.04 extension-completeness queue, not this leaf.

## 2. Staging fix (option a-b hybrid): version-matched PAIR under /Volumes/tmp/t4stage

- pydantic_core 2.46.4 as a macosx wheel is only cpython-314-tagged (abi3 cp39
  variant rejected: engine abi3 handling unverifiable offline) → staged pydantic
  matched to the SHIM instead: **pydantic 2.14.4** (PyPI METADATA:
  `Requires-Dist: pydantic-core==2.50.5` — verified, exactly the shim's version).
- Layout:
  - /Volumes/tmp/t4stage/site-pyd/ — unpacked pydantic 2.14.4 wheel (pure-py).
  - /Volumes/tmp/t4stage/deps2/libpydantic_core.so — REBUILT shim (see §3).
  - deps_pure (/Users/caimlas/git/antipythony/t3chat/deps_pure) — the pure-py
    pydantic_core port (unchanged, referenced read-only).
- Env: `ANTIPTYHONY_PATH=/Volumes/tmp/t4stage/site-pyd:...deps_pure:<venv sp>`.
  CPython arm on the same staged resolution: full s2 chain GREEN
  (pydantic 2.14.4, BaseModel ok, fastapi 0.141.1, TestClient 200 {'msg':'pong','n':1}).

## 3. Two intermediate walls found while staging (one fixed by staging, one by shim rebuild)

- W-a: pydantic 2.14.4's `__init__` imports `typing_extensions.Sentinel`;
  venv has it → resolved by path order (site-pyd first). GREEN after ordering.
- W-b: shim gap — pydantic 2.14.4 functional_validators.py:527 subclasses
  `core_schema.ValidatorFunctionWrapHandler` with `Protocol[...]`; the shim's eager
  cs_type_names list lacks that name and the shim's lazy PEP 562 `__getattr__`
  raises `NameError: name 'pydantic_core.core_schema.__getattr__' is not defined`
  (the engine does not dispatch module-level `__getattr__` for ce-bridged modules —
  recorded as a separate engine face, NOT blocking here because the eager list fix
  is available). Fixed by staging: copied pydantic_core.c + apx_python.h to
  /Volumes/tmp/t4stage/shimsrc/, added `"ValidatorFunctionWrapHandler",` to the
  eager list, rebuilt with the PREBUILT binary's `build-ext` verb (cc only, no cargo):
  `APX_INCLUDE=/Volumes/tmp/t4stage/shimsrc antipythony build-ext pydantic_core.c
  -o /Volumes/tmp/t4stage/deps2/libpydantic_core.so`.

## 4. Progression on the engine arm (fenced, prebuilt binary)

- S1 `import pydantic_core` (pure-py deps_pure route): GREEN (2.50.5).
- S2 `import pydantic` (staged 2.14.4): GREEN.
- S2b `from pydantic import BaseModel`: GREEN
  (/Volumes/tmp/t4stage/apt.pure-s2: `C OK <class 'pydantic.main.BaseModel'>`).
- S3 first `BaseModel` SUBCLASS → `class PaymentCardBrand(str, Enum)` in
  pydantic/types.py:1949 → **WALL**:
  ```
  TypeError: decoding str is not supported
  ```

## 5. THE NEXT WALL — engine gap, minimal differential (CPython 3.14.7 GREEN both)

Minimal repro (/Volumes/tmp/t4stage/str_enum_probe.py, 4 lines):
```python
from enum import Enum
class B(str, Enum):
    A = "a"
```
- CPython: `ok B.A a`
- antipythony: `TypeError: decoding str is not supported` (rc=1)

Localization (spy-patched `_proto_member.__set_name__`, /Volumes/tmp/t4stage/spy3.py):
fails at `enum_class._new_member_(enum_class, *args)`.

Root cause (engine identity divergence, /Volumes/tmp/t4stage/spy4.py vs CPython):
| face | antipythony | CPython 3.14.7 |
|---|---|---|
| `enum_class._new_member_` | `<class 'str'>` (the callable) | `str.__new__` builtin method |
| `_member_type_ is str` | `False` (a SYNTHESIZED str class `<class '__main__.str'>`) | `True` |
| `class B(str): B.__bases__[0] is str` | `False` | `True` |

Mechanism: the engine's class-creation band (W110 synthesized-builtin-base route)
mints a NEW str face for native bases instead of reusing the builtin; enum.py's
`_find_new_` then takes the W110 substitution arm (`__object_new2__` marker →
`builtins.str`), so member creation calls 2-arg `str(cls, value)`, which hits
builtin_str's gh-#537 decode-face TypeError (`builtins.rs:1347`). CPython routes
through `str.__new__(cls, value)`.

Engine fix shape (for the owner, NOT executed here): preserve native-base IDENTITY
in the synthesized-base route (reuse the builtin type object, or make
`B.__bases__[0] is str` hold), and/or make `_find_new_`'s W110 arm resolve to
`str.__new__` (the builtin METHOD) rather than the callable. The single gate probe:
`class B(str, Enum): A = "a"` must print `B.A a` byte-identically vs 3.14.7.

## 6. Ladder byte-compare status

- CPython arm (staged pair, /Volumes/tmp/t4stage/t4_probe.py):
  rc=0, stdout: `python: 3.14.7 / fastapi: 0.141.1 / status: 200 /
  json: {'msg': 'pong', 'n': 1} / LADDER: GREEN` (cpython.staged.out).
- antipythony arm: rc=1 at S3 (`TypeError: decoding str is not supported`),
  stdout through `C OK <class 'pydantic.main.BaseModel'>` (apt.pure-s2).
- Byte-compare: NOT GREEN — blocked at the §5 engine wall.

## 7. Discipline audit

- No cargo builds; binary read-only (sha verified before and unchanged).
- venv untouched; all staging under /Volumes/tmp/t4stage/ (site-pyd, deps2, shimsrc,
  wheels, probes, outputs). deps2/.so + shimsrc/ edits are COPIES, originals intact
  (originals' sha unchanged: bb0a05e4... for the t3chat shim).
- Nothing committed; no tracked files touched (report + probes live in
  .scratch/t4-stage/ and /Volumes/tmp/t4stage/, both untracked/external).
- All engine runs fenced; peaks ≤15.2 MB RSS.
- gh #599 baseline comment read; NEXT-T4.md recipe followed (env vars, stages).
