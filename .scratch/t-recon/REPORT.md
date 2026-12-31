# T3/T4/T5 Wave-0 Recon — fresh origin/main @ 1384fb86 (2026-12-22)

Worktree: /Volumes/tmp/apwt/t-recon (detached @ 1384fb86f97f644e626a894de3e4f3dd80743885)
Target dir: /Volumes/tmp/aptarget/t-recon (ABSOLUTE)
Binary: /Volumes/tmp/aptarget/t-recon/release/antipythony
  (56124576 bytes, mtime 2026-12-22 12:39 MST, sha256
  f45ccaebcf51a13584c626badbb9d152826bb94ea62267144cbd966c4128e2c0)
Reference interpreter: /opt/homebrew/bin/python3.14 → Python 3.14.7
Build: cargo build --release -p ap-cli --bin antipythony — DONE (~3 min, warm registry)
Fence: bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh
  (script not executable; invoked via `bash`, all runs fenced, 8 GB kill / 3600 s wall)

## T3 — t3chat ladder (gh #598)

Command (from worktree root):
  env APX_EXT_DIR=t3chat/deps bash fence-run.sh <binary> run t3chat/t3chat.py

antipythony arm (stdout, rc=1):
  STAGE S0 import pydantic_core
  S0 OK type
  STAGE S1 import pydantic
  S1 OK 2.14.4
  STAGE S2 from pydantic import BaseModel
  --- stderr ---
  Traceback: from pydantic import BaseModel
  ImportError: cannot import name 'BaseModel' from 'pydantic'
  (/Users/caimlas/.cache/antipythony/site-packages/pydantic/__init__.py)

CPython arm — IMPORTANT: the committed t3chat driver's S0 line
(`type(pc.Model).__name__`) does NOT run on CPython either: the real
pydantic_core has no `pc.Model`. Two CPython variants measured:
  1. Bare driver + APX_EXT_DIR: fails identically at S0 (pc.Model missing).
  2. Driver + PYTHONPATH=t3chat/deps_pure (the pure-py pydantic_core shim):
     pydantic_core imports via the shim but `pc.Model` still missing → same
     AttributeError at S0 line 18. The shim itself has no `Model` symbol.
So the committed driver's S0 probe is stale against the current shim; it
cannot pass on EITHER arm byte-for-byte. Byte-identical comparison at the
full driver level is therefore N/A this round.

Isolated-stage probes (driven by the real import chain, not the stale S0 line):
  antipythony: S0 GREEN (pydantic_core ce path), S1 GREEN (pydantic 2.14.4),
  S2 WALL: `from pydantic import BaseModel` →
  NameError: name 'pydantic_core.core_schema.__getattr__' is not defined
  (via pydantic/_internal/_generate_schema → functional_validators.py:527
  `class ModelWrapValidatorHandler(core_schema.ValidatorFunctionWrapHandler, ...)`
  — the class body evaluates a base name through core_schema.__getattr__).
  Root-cause candidate (NOT confirmed by a fix, instrumented-read only):
  the cs module's `__getattr__` row is registered through
  apx_PyModule_AddFunctions → apx_method_register (exports.rs:1722), whose
  mod_key read does a RAW `(*h).payload.borrow()` on the module handle; for a
  mint_layout_module BLOCK the payload lives at +PYMODULE_HEAD_BYTES (48) in a
  co-allocated CeObject, so the raw deref misreads and the MethodRecord is
  keyed under mod_key="" — find_method("pydantic_core.core_schema", "__getattr__")
  misses → call_ce_module_fn returns None → call_builtin_pub raises
  NameError with the FULL marker name as the bare-name text (matches the
  observed bytes exactly). Evidence: eager factory calls on the same module
  (bool_schema()) DO work — their rows came through module_create's md-walk
  (api.rs:246, correct mod_key), while only the AddFunctions-registered
  `__getattr__` row fails. Both arms byte-compared where comparable: S0/S1
  identical, S2 diverges (ImportError-family vs full ladder on CPython).

CPython full ladder (with deps_pure shim staged, S0 line patched to
`pc.ValidationError`): S0-S5 ALL GREEN, rc=0
  S1 OK 2.12.5 (shim pulls typing_extensions' pydantic? no — the
  /opt/homebrew site-packages pydantic 2.12.5 vs venv 2.14.4; both fine)
  S2 OK user hello 1 / S3 OK Client / S4 OK POST + S4B OK 30 bytes /
  S5 OK 123 / DONE True

t3chat deps/ staging (question from brief): deps/ holds REAL FILES, not
symlinks and not a venv site-packages copy: the ce extension
libpydantic_core.so + pydantic_core.so twin (77888 B each) + apx_python.h +
pydantic_core.c + libhdrmod.so. The PURE face is deps_pure/pydantic_core/
as plain .py files. Per t3chat/antipythony.toml comment: pydantic's pure
face is staged manually into ~/.cache/antipythony/site-packages (uv refuses
the wheel set because pydantic_core ships a native component); pydantic_core
rides the ce path via APX_EXT_DIR.

Next wall (T3): S2 — the nested ce-module `__getattr__` marker dispatch
(NameError). Single next wall = instrument apx_method_register's mod_key
derivation for pymodule-block handles, re-key the row, re-run S2.

## T4 — fastapi GET gate (gh #599)

Campaign recipe from plans/stretch-ladder-202612/05-t4-gate.md →
plans/antipythony/05-ecosystem-t2/NEXT-T4.md:
  ANTIPTYHONY_PATH=<site-packages> APX_EXT_DIR=<ext> APX_GC_THRESHOLD=100000000
Campaign driver scratch/t4/t4_probe.py is NOT in the main tree (scratch/ not
committed) — reconstructed minimal driver per the brief:
  fastapi app, one GET /ping route returning {"msg": "pong", "n": 1},
  TestClient GET, byte-compare both arms.

antipythony arm (env as above, ANTIPTYHONY_PATH=venv site-packages):
  S1 FAIL SystemError The installed pydantic-core version (2.50.5) is
  incompatible with the current pydantic version, which requires 2.46.4.
  rc=1. (peaks at the pydantic/version.py check — S2/S3 unreachable.)

CPython arm (same venv site-packages): full ladder GREEN rc=0
  S1 import fastapi OK 0.141.1 / S2 TestClient import OK
  S3 GET OK 200 {'msg': 'pong', 'n': 1} / T4 DONE
  (plus one StarletteDeprecationWarning about httpx vs httpx2 on stderr)

Verdict: RED — earlier wall than the 2026-11-23 record (that round reached
pydantic/version W6 with the probe .so; the venv has since moved to real
pydantic_core 2.50.5 via the ce path, and the version-mismatch check now
fires first). Byte comparison N/A (arms diverge at S1).

Next wall (T4): the pydantic↔pydantic_core version coherence check — either
stage a matched pydantic_core (2.46.4) into the APX_EXT_DIR seam, or teach
the ce path to satisfy pydantic/version.py's `_ensure_pydantic_core_version`.
Single next wall = version-match staging, NOT an engine gap.

## T5 — numpy import probe (gh #600)

Campaign staging (from fx-t5r53/r53logs/probe.py, matching NEXT-T5-SCALAR-*):
probe does sys.path.insert(0, "/Users/caimlas/.venv/lib/python3.14/site-packages")
inline; numpy 2.4.3 stock from that venv; no APX_EXT_DIR. (The sl-*/.scratch
guess in the brief was wrong — the staging lives in the fx-t5r5N worktrees'
r53logs probe scripts.)

antipythony arm (fresh binary, fenced):
  NUMPY-FAIL AttributeError AttributeError("type object 'numpy.dtype' has no
  attribute '__ge__'")
  rc=0 for the probe process (probe catches), fence rc=0, PEAK_RSS_KB=8800.
  Pre-stop noise (stderr, informative): 20+ "add_newdoc was used on a
  pure-python object" UserWarnings from numpy/_core/_add_newdocs.py — the
  dtype class attrs (fields/flags/hasobject/.../newbyteorder/__class_getitem__)
  all attach as pure-python builtins rather than C faces.

CPython arm: NUMPY-OK 2.4.3, rc=0.

Verdict: unchanged vs the R49 record (NEXT-T5-SCALAR-R49.md, 2026-12-16):
the stop is the slot-wrapper rich-comparison band — `numpy.dtype.__ge__`.
The brief's "named docstring row inside InitOperators" was an EARLIER round
(ADDLOOP-era Wall C / R10-R20 records); the current documented and freshly
measured stop is the `__ge__` slot-wrapper face on numpy.dtype. Probe output
is byte-identical to the R49 stop line (AttributeError, same class+message).

Next wall (T5): land the slot-wrapper rich-comparison face (tp_richcompare
discriminators) priced in NEXT-T5-SCALAR-R50 — foreign-token class Value +
R47-style registry entry, BuiltinFn-kind marker numpy.slotwrapper.<name>,
respecting the R48B SIGBUS constraints (doc-attach descriptor-kind crash,
set_typeinfo deref, short-block tp_dict@0x108).

## Worktree / disk

- Worktree left in place for the orchestrator: /Volumes/tmp/apwt/t-recon
  (clean; probes written as dotfiles .t3_*/.t4_*/.t5_* inside it, untracked).
- df -h /Volumes/tmp at finish: 233G total, ~23G avail (91% used) — build
  consumed ~15G in /Volumes/tmp/aptarget/t-recon; above the 6G stop floor
  the whole run (started at 7.4G free, dipped, then older aptarget dirs
  freed space mid-run).
