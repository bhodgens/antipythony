## Measured baseline (wave-0 recon, 2026-12-22, fresh origin/main @ 1384fb86)

Fresh release binary (sha256 f45ccaeb..., target dir /Volumes/tmp/aptarget/t-recon),
oracle /opt/homebrew/bin/python3.14 (3.14.7), all runs fenced.
Full report: .scratch/t-recon/REPORT.md (uncommitted; ask the orchestrator
session for the path if gone).

**Verdict: RED at S2.** S0 GREEN (pydantic_core ce import), S1 GREEN
(pydantic 2.14.4). S2 wall: `from pydantic import BaseModel` -> NameError:
`pydantic_core.core_schema.__getattr__` not defined (functional_validators.py:527
class-base eval through the module `__getattr__`).

Root-cause candidate (instrumented-read, not fix-confirmed): the cs module's
`__getattr__` row registers through apx_PyModule_AddFunctions ->
apx_method_register (exports.rs:1722), whose mod_key read does a raw
`(*h).payload.borrow()` on the module handle. For a mint_layout_module BLOCK
the payload lives at +PYMODULE_HEAD_BYTES (48) in a co-allocated CeObject, so
the deref misreads and the MethodRecord keys under mod_key="" - find_method
misses, call returns None, NameError carries the full marker name as bare-name
text (matches observed bytes). Evidence: eager factory calls on the same module
(bool_schema()) work - their rows come through module_create's md-walk
(api.rs:246, correct mod_key); only the AddFunctions-registered row fails.

Single next wall: fix apx_method_register's mod_key derivation for
pymodule-block handles, re-key, re-run S2.

Driver note: the committed t3chat.py S0 probe (`pc.Model`) is stale - it fails
on CPython too (real pydantic_core has no `Model` symbol). The GREEN gate for
#598 needs a CI-portable driver refresh: fix the stale probe, port the isolated
stage probes into tests/, wire into CI.
