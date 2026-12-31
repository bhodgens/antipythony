# Leaf report: T3 S2 wall fix (gh #598 first wall) — t3chat S2

Branch: fix/598-cemodkey @ /Volumes/tmp/apwt/t3-s2
Tip: 75417a57 (regression pin) on top of origin/main@05d4ce20
Oracle: /opt/homebrew/bin/python3.14 → Python 3.14.7

## VERDICT

- Root cause CONFIRMED (code-level, plus RED/GREEN pin).
- t3chat S2 ADVANCES past `from pydantic import BaseModel` (bytes below).
- Suites: ap-ce all green except one PRE-EXISTING flaky test
  (w2_minted_handles_never_classify_foreign — fails 10/10 at the PRE-FIX
  baseline rev too, garbage-byte dependent; NOT introduced by this leaf).
  ap-cli stdlib_modules_differential: 60/60 green.

## Root cause (verified)

`apx_method_register` (crates/ap-ce/src/exports.rs:1722; mod_key derivation
1743-1750 at the baseline rev) derived mod_key with a SECOND raw payload
borrow on the module handle: `let o = &*(m as CeHandle); match
o.payload.borrow()...`. For a `mint_layout_module` BLOCK the CeObject lives at
+PYMODULE_HEAD_BYTES=48 (exports_pyfunc.rs:1046/1907-1948); the raw deref at
+0 reads PyModuleObject head words (ob_refcnt@0x0, ob_type@0x8, md_dict@0x10),
never matches `CePayload::Module`, falls to `_ => String::new()`. The
MethodRecord is keyed under mod_key="", so `find_method(module_name, fn)`
(api.rs:312) misses for every AddFunctions-registered fn → the attr face for
`pydantic_core.core_schema.__getattr__`-style markers fails → the S2 import
wall. The eager-factory route (`module_add_function`, api.rs ~246) checks
`is_pymodule_block` and reads via `module_block_ns_arc` — correct mod_key;
only the apx_shim route mis-keys. The function ALREADY held the correct name
via the offset-aware `module_payload_any(h)` at line 1736.

## IMPORTANT: the fix itself was already on origin/main (sibling campaign)

Mid-session, origin/main gained 03ab2db2 "fix(ce) gh #572/#574/#591:
method_register re-borrow of module BLOCK handle self-deadlocks" — the SAME
root cause, framed as the hang face (raw deref reinterprets block bytes as a
PayloadSlot RwLock → futex word garbage → read_contended sleeps forever). The
fix deletes the raw re-borrow: `let mod_key = mn;`. My brief's baseline
(1384fb86 + warm binary f45ccaeb...) PREDATES it. Per repo discipline
(branches cut before a trunk fix silently revert it at merge), fix/598-cemodkey
is cut FROM origin/main@05d4ce20, so the branch carries the landed fix plus
this leaf's deliverable: the RED-first regression pin + S2 proof. NOTHING is
committed to main.

## Gate evidence

### 1. S2 bytes — BEFORE (pre-fix binary @ 1384fb86, mtime Dec 22 12:39)

Run: APX_EXT_DIR=t3chat/deps fence-run.sh <release/antipythony> run
t3chat/t3chat.py → log /Volumes/tmp/apwt/t3-s2/s2_before.log (rc=1,
PEAK_RSS_KB=10960):

```
STAGE S0 import pydantic_core
S0 OK type
STAGE S1 import pydantic
S1 OK 2.14.4
STAGE S2 from pydantic import BaseModel
Traceback (most recent call last):
  File "t3chat/t3chat.py", line 25, in <module>
    from pydantic import BaseModel
ImportError: cannot import name 'BaseModel' from 'pydantic'
```

(The brief predicted a NameError naming
pydantic_core.core_schema.__getattr__; this binary surfaces the ImportError
face of the same marker-lookup failure — the mis-keyed rows make pydantic's
lazy __getattr__ shim fail and the from-import reports "cannot import name".
Same wall, same line 25.)

### 2. S2 bytes — AFTER (tip binary, fresh link 21:25:59, verified mtime)

Log: /Volumes/tmp/apwt/t3-s2/s2_after2.log (re-run confirmed identical to
s2_after.log; rc=1 but PAST the wall):

```
STAGE S0 import pydantic_core
S0 OK type
STAGE S1 import pydantic
S1 OK 2.14.4
STAGE S2 from pydantic import BaseModel
Traceback (most recent call last):
  File "t3chat/t3chat.py", line 28, in <module>
    class ChatMessage(BaseModel):
  File ".../pydantic/fields.py", line 24, in <module>
    from . import types
  File ".../pydantic/types.py", line 1949, in <module>
    class PaymentCardBrand(str, Enum):
TypeError: decoding to str: need a bytes-like object, type found
```

S2 import SUCCEEDS (line 25 passed; `BaseModel` imported); execution now dies
at the class-body's pydantic/types.py:1949 — a NEW, different wall (str
decode of an Enum member), the next T3 item beyond this leaf's scope.

### 3. RED-first regression pin (the mod_key path)

File: crates/ap-ce/tests/ce_598_modkey_units.rs (committed 75417a57 on
fix/598-cemodkey). Written against pre-existing public faces
(mint_layout_module / apx_method_register / find_method) so the pre-fix tree
compiles it.

- RED at baseline 1384fb86 (run in the pristine t-recon worktree, same warm
  target dir): `mod_key_survives_pymodule_block_register` FAILED exactly as
  predicted — "method registered via apx_method_register on a
  mint_layout_module BLOCK must be find_method-addressable under the module's
  own name (pre-fix bug: raw payload deref mis-keyed the row under
  mod_key=\"\")". A registry dump at that rev confirmed the row literally
  keyed ("", "probe_fn").
- GREEN at tip: both tests pass (2 passed; 0 failed).

### 4. Suites (release, warm target dir, absolute CARGO_TARGET_DIR)

- cargo test --release -p ap-ce --no-fail-fast: all suites green EXCEPT
  ce_t5r4_w2_units::w2_minted_handles_never_classify_foreign (7/8). Verified
  PRE-EXISTING FLAKE: fails 10/10 runs at the pre-fix baseline rev in the
  t-recon worktree (identical binary lineage, no test-file changes there).
  Mechanism: the C shim's apx_foreign_cpython_type reads +0x18 of the
  PyModule_New handle (md_dict word = py_none() address for a block) and
  apx_cstr_plausible classifies garbage CeObject head bytes as a "plausible C
  string" nondeterministically — allocation-content dependent, unrelated to
  the mod_key path and untouched by both the sibling fix and this leaf.
  Candidate follow-up issue for the owner; NOT fixed here (not my wall).
- cargo test --release -p ap-cli --test stdlib_modules_differential: 60
  passed / 0 failed (suite has grown from the brief's 48 baseline — all
  green).
- Zero NEW failures attributable to this branch: the branch's only delta vs
  origin/main is the added test file.

### 5. Differential / oracle

Python 3.14.7 (oracle /opt/homebrew/bin/python3.14) — the S0/S1 stage bytes
match prior recon (pydantic 2.14.4 staged). The new S2 wall
(types.py:1949 PaymentCardBrand str-decode) is a CPython-passing shape to
file against the oracle in a follow-up leaf.

## Environment / disk discipline

- Worktree: /Volumes/tmp/apwt/t3-s2 (own; branch fix/598-cemodkey; nothing
  committed to main).
- CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t-recon (warm, release-only,
  incremental). df tracked around every cargo call: 6.2G before → 3.5G after
  (never under 2G; the stdlib differential run consumed ~0.8G of artifact
  growth).
- Every interpreter run fenced (fence-run.sh); no bare runs.

## Gotchas discovered (for the skill/library)

- Two worktrees sharing one CARGO_TARGET_DIR hit a cargo fingerprint
  collision for TEST binaries: after switching worktrees with an unchanged
  relative source path, cargo reused the OTHER rev's test executable (same
  dep hash path) and the pin "failed on the tip" until sources were touched,
  forcing recompile. The antipythony BINary link was correct (verified by
  mtime). If a pin result contradicts the source you're standing on, touch +
  rerun before believing it.
- The brief's predicted NameError face was actually an ImportError face on
  this binary — same root cause, different error surface; don't gate on the
  exception TEXT when confirming this wall.

## Files

- Added: crates/ap-ce/tests/ce_598_modkey_units.rs (commit 75417a57,
  branch fix/598-cemodkey, worktree /Volumes/tmp/apwt/t3-s2)
- Logs: /Volumes/tmp/apwt/t3-s2/s2_before.log, s2_after.log, s2_after2.log
  (untracked, on purpose)
- This report: /Users/caimlas/git/antipythony/.scratch/t3-s2/REPORT.md
