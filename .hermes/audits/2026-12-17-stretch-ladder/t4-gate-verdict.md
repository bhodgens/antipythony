# Leaf 05 — T4 fastapi gate run on merged campaign tip (2026-12-17)

Worktree `/Volumes/tmp/apwt/sl-t4` @ f3650073 (carries #440, #447 W7, #438
stages 0+1+2+3, #441, #445, #450, #448, slice-A). Binary: fresh
`cargo build --release -p ap-cli --bin antipythony` in
`CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-t4` (RC=0, warnings only).
All artifacts under `.scratch/t4gate/` (staging rsynced from
sl-buftier `.scratch/t4prep`, `__pycache__` excluded). No repo files edited
besides this report; no commits.

## VERDICT: T4 NOT GREEN. The expected lazy-BaseModel stub wall is a STAGING
## artifact — it disappears with the correct staging (finding F1) — and the
## real next wall is an ENGINE wall in `tuple(dict-view)` (finding F2,
## stdlib-only repro), behind which a second engine wall in PEP 585
## `__args__` nesting (F3) is already mapped.

## F1 (staging-order fix, proven): drop APX_EXT_DIR — pure face wins end-to-end

The lazy-BaseModel wall was never an engine issue on this tip. With
`APX_EXT_DIR=ext505` the C shim's
`apx_register_module_init("pydantic_core", pc_init)` registration shadows the
staged pure `pydantic_core/__init__.py` (p_pure probe: `__file__ None`,
`type(pc.MISSING).__name__` = `type <class 'errtb.MISSING'>`), pydantic.main
then fails inside `_mock_val_ser` and the ladder dies with
`ImportError: cannot import name 'BaseModel' from 'pydantic'`
(ours-ext505.err). **With NO APX_EXT_DIR** and the tip's
`t3chat/deps_pure/pydantic_core/` members staged
(`__init__.py` + `_pydantic_core.py` + `core_schema.py`, md5-identical to the
prep donor `__init__.py`/`core_schema.py`), the dotted walk prefers the pure
nested `.py` (leaf-04 precedence pin) and the chain is GREEN on our engine:

```
drivers/m6_pydantic_chain.py (ours, no APX_EXT_DIR):
pc file <staged path> ver 2.50.5        (oracle: same)
MISSING type sentinel                    (oracle: same)
SchemaValidator type <class 'type'>
pydantic 2.14.4 / BaseModel / class ChatMessage(role,content,turn) OK
instance user hi 1                       (stderr 0 bytes, RC=0)
```

Documented in `.scratch/t4gate/run_gate.sh` header. S2 version-gate driver is
now byte-identical both arms (`S2 OK 2.14.4 2.50.5` /
`S2 OK pydantic 2.14.4 core 2.14.4` — m7 probe shows oracle reports the same
VERSION/BASE attrs; the `core 2.14.4` row is a driver quirk on BOTH arms, not
a divergence). S3 (`anyio.abc._streams` lazy import) GREEN — W7 fix (29d2c2b9)
confirmed on this tip: `S3 OK <class 'anyio.abc.ObjectReceiveStream'>`.

## F2 (the next wall, exact): `tuple(d.keys())` / `tuple(deque)` not iterable

Ladder S1 fails at `fastapi/_compat/shared.py:43`
`sequence_types = tuple(sequence_annotation_to_type.keys())`:

```
TypeError: 'object' object is not iterable
```
Stdlib-only minimal repro (`.scratch/t4gate/drivers/m5_walls.py`, reproduced
on the tip binary AND the trunk cb242eeb binary AND with no
ANTIPTYHONY_PATH at all — pre-existing engine wall, not campaign-introduced):

| expression | ours | oracle 3.14.7 |
|---|---|---|
| `type(d.keys()).__name__` | `object` | `dict_keys` |
| `tuple(d.keys()/.values()/.items())` | **TypeError** | OK |
| `tuple(collections.deque([1,2,3]))` | **TypeError** | OK |
| `list(view)`, `iter(view)`, `for k in view`, `len`, `bool`, `(*view,)`, `set()`, `sorted()`, `frozenset()`, `sum()` | OK | OK |

Root cause measured: `builtin_tuple` (crates/ap-run/src/builtins.rs:1892)
Opaque arm drains only `<values>`/`<payload>` attrs; live views
(`make_dict_view_of`, builtins_modules.rs:39270) park ONLY the `<dict>`
back-pointer (L05 memperf change dropped the payload snapshot when a
back-pointer exists) and deque parks `<items>`. `len`/`bool` got the `<dict>`
arm; `tuple()` never did. Full draft issue:
`.scratch/t4gate/newissue.md` (first section).

## F3 (unmasked behind F2, mapped): PEP 585 alias `__args__` nests

Applying a one-line staging patch (`tuple(list(...))` in
`sp-patched/fastapi/_compat/shared.py`) advances S1 past F2 into model
construction, where `fastapi/openapi/models.py:89` (`Server`) dies:

```
TypeError: Expected two type arguments for <class 'dict'>, got 1
```
Minimal probe (drivers/m11_multiargs.py): `dict[str,int].__args__` is
`((str, int),)` len **1** on ours vs `(str, int)` len 2 on oracle (single-arg
`list[int]` masks it); ours types the alias `_GenericAlias` (oracle
`GenericAlias`) with generic-object repr. `typing.Dict[str,int]` is correct —
only the builtin `type.__getitem__` mint is wrong. Draft: newissue.md second
section.

## Ladder status (ours / oracle, pure-py staging, run_gate.sh)

| Stage | ours @f3650073 | oracle | note |
|---|---|---|---|
| S1 import fastapi | **FAIL F2** `shared.py:43` | OK 0.165.0 | leading wall |
| S2 pydantic.version gate | OK `2.14.4 2.50.5` | OK | byte-identical |
| S2b pydantic BaseModel chain (m6) | **OK** incl. ChatMessage instantiate | OK | lazy-BaseModel wall GONE with F1 staging |
| S3 anyio `_lazyimport` | OK | OK | W7 closed |
| S4 route define | FAIL (cascades from S1; F3 when patched past F2) | OK `[…, '/ping']` | |
| S5 testclient GET | FAIL (cascades) | OK `200 {'msg': 'pong', 'n': 1}` | |

## Gates

None run (measurement leaf; zero repo-file edits this run beyond this report —
`unsafe_report.sh --diff` trivially zero, no Rust/C shipped). t04 battery was
gate-run first-hand by leaf 04 at merge (17/1skip).

## Files

- `.scratch/t4gate/` — staging (site-packages pure-py + sp-noext +
  sp-patched), `run_gate.sh` (documented staging-order fix), `t4_ladder.py`,
  `drivers/m1..m11 + probe_t4_via_patch`, `logs/ours-*`/`logs/oracle-*`
  per-stage exact bytes, `ours-ladder2.err`, `ours-patched-ladder.err`,
  `newissue.md` (2 draft issues for the orchestrator to file).
- This report: `.hermes/audits/2026-12-17-t4-gate.md`.

## Discovered issues

1. **tuple(dict-view)/tuple(deque) not iterable** — engine, stdlib-only
   repro, pre-existing on trunk; THE T4 leading wall. Draft newissue.md §1.
2. **PEP 585 `dict[str,int].__args__` nests to len-1 + wrong type name/repr** —
   engine; next wall behind #1 (proven via staging patch, not a fix).
   Draft newissue.md §2.
3. (staging, no issue needed) APX_EXT_DIR registration shadows the pure
   pydantic_core `__init__.py` — resolved by dropping APX_EXT_DIR for the
   gate run (F1, pinned in run_gate.sh). The lazy-BaseModel stub wall record
   should be updated: it does NOT occur on the no-shim staging at this tip.
