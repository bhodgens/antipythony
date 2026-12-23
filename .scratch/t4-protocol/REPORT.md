# T4 Protocol wall (gh #613) — root-cause + fix + pins (SOURCE-ONLY, uncompiled)

Branch: **fix/613-protocol** (worktree /Volumes/tmp/apwt/t4-protocol, cut from origin/main 50aee682).
Binary probed: /Users/caimlas/git/antipythony/target-r20/release/antipythony
sha256 8651b8d55580573184ca8796e59e9aed34861ff277ae027c92cd499a001ce8d7 (pushed tip 50aee682).
Oracle: /opt/homebrew/bin/python3.14 = Python 3.14.7 (printed in every probe log).
All antipythony runs fenced (fence-run.sh; peak RSS ≤ 18.2 MB).
**fix uncompiled, build-verify deferred** — §6 has the exact orchestrator commands.

## 1. Root cause — CONFIRMED via live probes on the prebuilt binary

The check lives in `vendored_stdlib/typing.py` `_ProtocolMeta.__new__`
(lines 2018-2034, byte-identical text to CPython 3.14's own). When
`Protocol in bases`, every base must satisfy one of:

1. `base in {object, Generic}`
2. `base.__name__ in _PROTO_ALLOWLIST[base.__module__]`
3. `issubclass(base, Generic) and getattr(base, "_is_protocol", False)`

pydantic's `functional_validators.py:527` (2.14.4; :521 in the venv's 2.13.4):

```python
class ModelWrapValidatorHandler(core_schema.ValidatorFunctionWrapHandler, Protocol[_ModelTypeCo]): ...
```

**Which check the shim type fails:** the ce-shim's EAGER path
(`t3chat/deps/pydantic_core.c` `cs_type_names[]` loop) minted
`ValidatorFunctionWrapHandler` via `add_type()` → `PyType_FromSpec` → a plain
object-rooted type. That face fails ALL THREE arms:

- not object/Generic (arm 1),
- `__module__` = `pydantic_core.core_schema`, not allowlisted (arm 2),
- `issubclass(V, Generic)` False + `_is_protocol` MISSING for a FromSpec type
  the typing Generic machinery never saw (arm 3) —
  live-probed: `pydantic_core.SchemaValidator` (same FromSpec face):
  `__mro__=(SchemaValidator, object)`, `issubclass(V, Generic)=False`,
  `_is_protocol=MISSING` → `TypeError: Protocols can only inherit from other
  protocols, got <class 'pydantic_core.SchemaValidator'>` (rc=0 fenced run,
  RED arm locked in probe arm E / the SchemaValidator probe).

Not `__protocol_attrs__`, not non-callable members — the failed check is
specifically **arm 3's `issubclass(base, Generic)` + `_is_protocol`** for a
FromSpec-minted type. CPython passes because its real
`pydantic_core._pydantic_core` mints `ValidatorFunctionWrapHandler` as a
genuine `typing.Protocol` subclass: probed on 3.14.7 →
`type(V)=typing._ProtocolMeta`, `__mro__=(V, Protocol, Generic, object)`,
`_is_protocol=True`, `issubclass(V, Generic)=True`.

### Why the wall does NOT reproduce on tip 50aee682 (issue body is stale on this point)

The shim already carries `cs_protocol_type()` (pydantic_core.c:366), and
`cs_getattr` (:403) answers `Handler`-suffix / `WhenUsed` misses through it.
Live probes on tip 50aee682, fenced:

- pure route (deps_pure `core_schema.py` → `from typing import Protocol`):
  V is `_ProtocolMeta`-minted, `issubclass(V, Generic)=True` → subclass OK;
  `import pydantic.functional_validators` (2.14.4 staged) GREEN; fv:527 class
  creation GREEN; `typing_extensions` route GREEN; venv-2.13.4-shaped fv
  import blocked only by the version-coherence SystemError (pre-existing).
- shim route (`APX_EXT_DIR=t3chat/deps`, venv-only path): `pydantic_core`
  resolves to the shim (`__file__=None`); `V.__mro__` Protocol-rooted,
  `_is_protocol=True` → subclass OK.
- The only RED face constructible today is a bare FromSpec type (arm E /
  SchemaValidator probe) — which **CPython also rejects** (dict control arm:
  `TypeError: Protocols can only inherit from other protocols, got <class 'dict'>`
  on 3.14.7) — so that rejection is CORRECT parity, not a bug.

Conclusion: **`_ProtocolMeta` itself is CPython-exact; the defect was
shim-side** (plain FromSpec mint for a name pydantic subclasses under
Protocol). The issue's recorded TypeError matches the plain-mint face (its
`repr` shows the full dotted FromSpec spec name
`<class 'pydantic_core.core_schema.ValidatorFunctionWrapHandler'>`); the lazy
`cs_protocol_type` mint names the type bare
(`<class 'ValidatorFunctionWrapHandler.ValidatorFunctionWrapHandler'>`).

## 2. The fix — t3chat/deps/pydantic_core.c (where the defect lives)

In the eager `cs_type_names[]` loop: names pydantic subclasses under Protocol
(`Handler` suffix + `WhenUsed`) are now minted through `cs_protocol_type()`
(the same typing.Protocol-rooted mint the lazy hook uses) instead of plain
`add_type(..., plain_empty_slots)`; all other names stay plain FromSpec types
(CPython rejects plain non-protocol bases too — arms B/C/E lock that).

- `issubclass(V, Generic)` then True + `_is_protocol` True → arm 3 accepts,
  byte-identically to CPython's acceptance of its Protocol-rooted mint.
- NO change to `vendored_stdlib/typing.py`: a speculative structural-face arm
  was drafted during this leaf and **deliberately reverted** — probes proved
  it would accept a face CPython rejects (bare object-rooted type stamped
  `_is_protocol`/`__protocol_attrs__` post-mint: 3.14.7 REJECTS, live-probed)
  → it would have introduced a NEW divergence.
- Diff: +16 lines, one hunk. `gcc -fsyntax-only` rc=0, zero new warnings;
  pre-existing `-Wincompatible-pointer-types` warnings unchanged file-wide.

## 3. Probes (all in .scratch/t4-protocol/ of the branch)

- `probe_gh613_product_arm.py` / `probe_gh613_ref_arm.py` — byte-compare
  differential, arms A-E. VERIFIED BYTE-IDENTICAL today (prebuilt binary +
  CPython 3.14.7, both rc=0):
  A Protocol-lineage mint subclass OK; B dict base TypeError; C non-protocol
  base TypeError; D MRO-face-only mint OK; E plain FromSpec face TypeError.
- `probe_gh613_shim_face.py` — arm F, product-only: resolves pydantic_core
  through the CE shim (`APX_EXT_DIR=t3chat/deps`, venv-only path, top-level
  import first) and runs the fv:527 subclass. GREEN today (lazy mint);
  RED-first semantics: any future shim regression that drops the Protocol
  mint (e.g. a rebuilt .so from unpatched source landing in the eager-ns
  face) flips F_subclass to TypeError.

## 4. RED-first evidence trail (this session, fenced)

| probe | engine (prebuilt 50aee682) | CPython 3.14.7 |
|---|---|---|
| fv:527 exact class (pure route) | OK | OK |
| fv:527 exact class (shim route) | OK | n/a (real mint) |
| fv import 2.14.4 staged | GREEN | GREEN |
| plain FromSpec base + Protocol[T] | TypeError | TypeError (parity) |
| dict base + Protocol[T] | TypeError | TypeError |
| bare-type stamped `_is_protocol` + Protocol[T] | TypeError | TypeError (why the drafting patch was reverted) |
| `class M(BaseModel)` creation | OK (50aee682 str/Enum fix) | OK |
| `M(n=1)` validate_python | SystemError (pydantic_core bridge — SEPARATE face, NOT this issue) | OK |

## 5. Status

- Root cause: CONFIRMED (live, fenced, prebuilt binary).
- Fix: WRITTEN (t3chat/deps/pydantic_core.c, one hunk), **UNCOMPILED** —
  the shim .so rebuild + full verify are deferred to the orchestrator.
- Pins: WRITTEN; arms A-E verified byte-identical today; arm F is the
  RED-first shim-face guard.
- typing.py: intentionally unchanged (check is CPython-exact; speculative
  patch reverted with probe evidence).
- Residual T4 wall for the ladder (NOT gh #613): `SchemaValidator.validate_python`
  bridge (`'M' object has no attribute 'n'` → SystemError) — file separately.

## 6. Build + test commands for the orchestrator (deferred — NOT run here)

```bash
cd /Volumes/tmp/apwt/t4-protocol
export CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t4-protocol

# 1. rebuild the ce shim .so from the patched source (cc only, via build-ext;
#    APX_INCLUDE needs the shim's own header dir + repo include):
APX_INCLUDE=/Volumes/tmp/apwt/t4-protocol/t3chat/deps:/Volumes/tmp/apwt/t4-protocol/include \
  $CARGO_TARGET_DIR/release/antipythony build-ext t3chat/deps/pydantic_core.c \
  -o /Volumes/tmp/apwt/t4-protocol/t3chat/deps/libpydantic_core.so
#    (if the release binary is not built yet: cargo build --release -p ap-cli --bin antipythony
#     — incremental into a WARM target dir only; a fresh lane needs 13-15G.)

# 2. shim-face pin (the RED-first guard; must print VERDICT F_subclass: OK):
env ANTIPTYHONY_PATH=/Users/caimlas/.venv/lib/python3.14/site-packages \
    APX_EXT_DIR=/Volumes/tmp/apwt/t4-protocol/t3chat/deps APX_GC_THRESHOLD=100000000 \
  bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh \
  $CARGO_TARGET_DIR/release/antipythony run .scratch/t4-protocol/probe_gh613_shim_face.py

# 3. byte-compare differential (must exit 0, verdicts identical):
/opt/homebrew/bin/python3.14 .scratch/t4-protocol/probe_gh613_ref_arm.py > /tmp/gh613_ref.out
env CARGO_TARGET_DIR=$CARGO_TARGET_DIR \
  bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh \
  $CARGO_TARGET_DIR/release/antipythony run .scratch/t4-protocol/probe_gh613_product_arm.py
diff <(grep VERDICT /tmp/gh613_ref.out) <(grep VERDICT <product stdout>)

# 4. regression gates:
cargo test -p ap-run --release typing
cargo test -p ap-ce --release      # shim source changed — ce suite must stay green
cargo test -p ap-cli --release protocol

# 5. T4 ladder spot (staged pair):
env ANTIPTYHONY_PATH=/Volumes/tmp/t4stage/site-pyd:/Volumes/tmp/apwt/t4-protocol/t3chat/deps_pure:/Users/caimlas/.venv/lib/python3.14/site-packages \
    APX_EXT_DIR=/Volumes/tmp/apwt/t4-protocol/t3chat/deps APX_GC_THRESHOLD=100000000 \
  bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh \
  $CARGO_TARGET_DIR/release/antipythony run /tmp/t4_fv.py   # fv import probe; GREEN
```

Note: no Rust files changed → `cargo fmt --all --check` is clean on the branch
(verified).
