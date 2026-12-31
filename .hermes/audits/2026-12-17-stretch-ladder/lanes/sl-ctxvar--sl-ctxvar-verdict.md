# sl-ctxvar (gh #482) verdict — T4 S4 wall CLOSED, next stop S5 `array` (cext)

Tree: /Volumes/tmp/apwt/sl-ctxvar @ f2b77aff + uncommitted leaf changes (never commit per brief).
Binary: /Volumes/tmp/aptarget/sl-ctxvar/release/antipythony (built from this tree).

## Fix (vendored_stdlib/_contextvars.py — repo-authored stub, SPECIAL AUTHORIZATION)
- `_MISSING = object()` sentinel; `__init__(self, name, default=_MISSING)`.
- `get()`: unset + `_default is not _MISSING` -> default returned (incl. None);
  unset + no default -> `LookupError("no context value set for '<name>'")`
  (stub's pinned gh #248 message kept; live CPython 3.14.7 uses the repr-based
  message — deviation documented in header). Caller `get(d)` returns d verbatim.
- set/reset/token + single-global-slot v0 posture unchanged.
- Stub re-verified against the full truth matrix (.scratch/cv/truth.md,
  .scratch/cv/stub_check.py: ALL ASSERTS PASS under /opt/homebrew/bin/python3.14).

## Provenance
- New file sha256: 591df2673ca0835e9fb183f97c1f1da143496552c20d5f8030f4eed2a77de079
- DEVIATIONS.toml row re-declared (deviated_sha256 updated + gh #482 note appended;
  upstream_path stays "" — no byte-exact CPython counterpart).
- `stdlib-provenance --fix` run: OK (also canonicalized the manifest — header
  prose + entry order; zero path/row content changes except stringprep re-sort;
  604 -> 605 rows verified identical, my re-declaration preserved).
- `--check`: FAILS ONLY on the pre-existing `_pydecimal.py STALE DECLARATION` —
  verified IDENTICAL at base before my edits (orchestrator-noted; parity-with-base).
  _contextvars row itself is green.
- Embedded store regenerated: `python3.14 xtask/gen_embedded_stdlib.py` + rustfmt
  (data.rs + embedded_stdlib.z updated; `_contextvars` row 2024 -> 2394 bytes).
  Necessary: binary falls back to the embedded store, ladder trace shows the
  vendored path so fs-tree wins, but AoT/embedded runs must carry the fix.
- `cargo fmt --check -p ap-run` shows one PRE-EXISTING diff in interp.rs
  (HEAD-not-clean vs local rustfmt; NOT mine — untouched, not committed).
  data.rs itself fmt-clean (rustfmt --edition 2021 --check: rc 0).

## T4 ladder (staging copied from sl-super t4gate; NO APX_EXT_DIR, APX_GC_THRESHOLD=100000000)
- Oracle arm: GREEN S1->S5 (`S5 OK 200 {'msg': 'pong', 'n': 1}`, LADDER DONE).
- Ours: S1 OK, S2 OK, S3 OK, **S4 OK routes ['/openapi.json','/docs',
  '/docs/oauth2-redirect','/redoc','/ping']** — the gh #482 wall
  (routing.py:1326 LookupError 'fastapi_effective_route_context') is CLOSED:
  ContextVar(..., default=None).get() now returns None, fastapi proceeds.
- **NEW NEXT-STOP (S5, exact bytes)**: `client.get('/ping')` ->
  starlette portal -> `import_module('anyio._backends._asyncio')` ->
  `ModuleNotFoundError: No module named 'array'`
  (anyio/_backends/_asyncio.py:3 `import array`), surfacing as
  `LookupError: Backend 'asyncio' is not available. Install it with: pip install anyio[asyncio]`
  (anyio/_core/_eventloop.py:68 wraps the ImportError).
  Direct proof: drivers/x_backends.py -> `ModuleNotFoundError: No module named 'array'`.
  `array` is scope_table-pinned ("cext", S-05-19) — an engine/vendoring cext gap,
  NOT a stub-conflation wall. NOT chain-fixed (per leaf protocol).
- 2 runs sha-STABLE: ours-ladder.out `1e9b3ee6c252ef614aa357f3cda1ca668bb5449283eb6505fdde7175a1f1a7d9`
  (8 lines, through S5-testclient-run stage marker), ours-ladder.err
  `d50de65e7b459b383f78c298a3acd2caa1e5b63592f7a925b7472ece8717b16d` (49 lines).
  Captures: .scratch/t4gate/logs/{ours-run1.*,nextstop-array.*}.
- **T4 verdict: NOT closed** — sole remaining known stop is `array` (cext).
  TestClient-200 unblocked past routing; successor leaf = array cext face.

## Gates (all on this tree, release)
- ap-run lib: 37/0 PASS
- faces_batch (gh #218/#246/#248 Decimal-context pins — THE #248 consumer suite): 9/0 PASS
- proptype_slots_differential: 31/0 PASS
- nameerror_attrs_differential: 20/0 PASS (first run 12 setup-FAILs = missing
  debug helper bin; built `cargo build -p ap-cli --bin ap-run-eval` per the
  harness's own SETUP-error text, then green — NOT a product regression)
- gh428_adaptive_context_chain: 9/0 PASS
- ap-cli stdlib_modules_differential: 60/0 PASS
- ap-cli gh422_stdlib_faces_differential: 13/0 PASS

## Files
- Modified: vendored_stdlib/_contextvars.py, vendored_stdlib/DEVIATIONS.toml,
  crates/ap-run/src/embedded_stdlib/{data.rs,embedded_stdlib.z}
- Scratch: .scratch/cv/{truth.md,truth_raw.txt,probe.py,stub_check.py,
  sl-ctxvar-verdict.md}, .scratch/t4gate/** (staging + logs)
- No git add/commit/push performed.
