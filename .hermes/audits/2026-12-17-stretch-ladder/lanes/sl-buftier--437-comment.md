# Draft comment — gh #437 (F-STRUCT-1 re-entrant lazy import / T3 S2 wall)

Leaf sl-s2verify re-scored S2 on trunk `ce85c1ef` via the **pure-py
pydantic_core shim** path (reconstructed `deps_py` per
NEXT-T3-S25.md — the 2026-11-26 shim was uncommitted; rebuilt as a
staged package, 3 files). Full evidence:
`.hermes/audits/2026-12-17-stretch-ladder/s2-dataclass-verify.md`,
probes `.scratch/s2verify/`.

**The recorded F-STRUCT-1 mechanism no longer reproduces on trunk.**
`probe_s2py.py` (no `APX_EXT_DIR`) runs GREEN through every stage the
issue describes as blocked: `import pydantic_core` → `import pydantic`
→ `import pydantic._internal._model_construction` (the 11-26 wall d) →
**`from pydantic import BaseModel` GREEN** → model class body +
instantiation + field read-back GREEN, stderr 0 bytes. The PEP-562
`__getattr__` → `import_module('.main','pydantic')` re-entrant chain
completes — the 3b85af76 F-STRUCT-1 seam fixes + ff138ad/37495a5d
type-protocol fixes are ancestors of ce85c1ef and hold.

**What DOES still reproduce:** with `APX_EXT_DIR=t3chat/deps` (the
probe `.so`), the real driver still dies at S2 with the exact recorded
`ImportError: cannot import name 'BaseModel'` (stdout sha256 byte-
identical to the gh443 re-score). Root cause is unchanged and is
extension-surface, not importer: the probe `.so` exposes
`SchemaValidator` as a str marker → `_mock_val_ser.py:17`
`TypeError: unsupported operand type(s) for |` inside `pydantic.main`'s
body → exec_compiled drops `main` → the ImportError is a SECONDARY
effect through `__getattr__`.

**Re-scope proposal:** retarget #437 from "interp re-entry guard" (done)
to the extension-surface family — real pydantic_core types on the ce
path (gh #438 / Plan 10.04). One caveat: reaching *instantiation* also
requires the interp-side `instance.__dict__ = d` rebind fix — see
#445 (re-scoped there; same root cause, and it is NOT a dataclasses
bug). No re-entry guard beyond CPython's partial-module-in-sys.modules
pre-insertion exists in importer.rs, and Q-A shows none is needed for
this shape.
