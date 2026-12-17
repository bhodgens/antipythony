# T4 prep walls — post-#438 gate staging (leaf-05 prep, 2026-12-17)

Binary: `.scratch/t4prep/bin/antipythony` (copy of `/Volumes/tmp/aptarget/sl-wave1/release/antipythony`,
sha256 `cb242eeb…53fd81`, trunk @754cc335). Never re-read the artifact dir; sibling sl-shim may replace it.

## Staging (`.scratch/t4prep/site-packages`)

`uv pip install --python /opt/homebrew/bin/python3.14 --target site-packages --no-deps`
- fastapi==0.165.0, starlette==1.10.0, pydantic==2.14.4, typing_extensions==4.16.0,
  annotated_types==0.8.0, typing_inspection==0.4.5, anyio==4.16.0, idna==3.22, sniffio==1.3.1
- **NEW deps NEXT-T4 (2026-11-23) didn't stage**: `annotated-doc==0.0.7` (fastapi/applications.py:7) and
  `opentelemetry-api==1.46.1` (fastapi/telemetry/_api.py:9) — fastapi 0.165 now imports both eagerly.
  Without them even the **CPython oracle** fails S1.
- gh443 cache (`/Volumes/tmp/apwt/stretch-ladder/.scratch/gh443/cache/site-packages`) only covered
  the anyio/typing/inspection layer + testclient transitives (httpx/h11/httpcore/certifi, copied from it).
  It carries pydantic-2.14.**1** dist-info only (no package dir, wrong pin) — not reusable for the pin.
- **pure-py pydantic_core layout** per gh438-enumeration stage-1: `pydantic_core/__init__.py` (5,883 B)
  + `core_schema.py` (175,868 B) copied from donor `/Users/caimlas/.cache/uv/archive-v0/JXc6fCfF7ZtcZdGp/pydantic_core/`
  (2.50.5 cp314, matches pydantic 2.14.4 pin). Native `_pydantic_core.cpython-314-darwin.so` EXCLUDED
  from the default layout; kept in `.scratch/t4prep/oracle-native/` for the oracle arms
  (copy in, run, copy out — oracle PYTHONPATH then passes `from ._pydantic_core import …`).
- Shims in `ext/`: trunk probe (`t3chat/deps/pydantic_core.so`, registers `__version__="2.50.1"`) and
  `ext505/` = same source with 2.50.1→2.50.5 sed, built via `./bin/antipythony build-ext` (no cargo).

## Run recipe

```
cd /Volumes/tmp/apwt/sl-buftier/.scratch/t4prep
# ours arm (shim variant: ext = 2.50.1 probe, ext505 = pinned shim)
ANTIPTYHONY_PATH=$PWD/site-packages APX_EXT_DIR=$PWD/ext505 APX_GC_THRESHOLD=100000000 \
  ./bin/antipythony run --no-cache t4_ladder.py
# oracle arm (native .so temporarily in site-packages/pydantic_core/)
PYTHONPATH=$PWD/site-packages /opt/homebrew/bin/python3.14 t4_ladder.py
```
Per-stage drivers in `drivers/`, logs in `logs/` (`ours-*.log`, `oracle-*.log`).
W5 GC re-entrancy workaround (`APX_GC_THRESHOLD=100000000`) still required on trunk — unchanged from NEXT-T4.

## CURRENT T4 wall table (trunk binary, pure-py layout + ext505 shim)

| Stage | ours (trunk) | oracle (py3.14.7) | verdict |
|---|---|---|---|
| S1 `import fastapi` | **FAIL** `ImportError: cannot import name 'ObjectReceiveStream' from 'anyio.abc'` (via `_lazyimport.py:47`) | OK `0.165.0` | **W7 — new leading wall** |
| S2 pydantic.version gate | OK `2.14.4 / 2.50.5` with ext505; **SystemError** (pin 2.50.1≠2.50.5, version.py:94) with the shipped `ext/` probe | OK | enum stage-0 confirmed: one-line version pin; but see shadow note below |
| S3 anyio `_lazyimport` | **FAIL** `ModuleNotFoundError: No module named 'abc._streams'` | OK | W7 (same root cause, direct probe) |
| S4 route define (`FastAPI` + GET + BaseModel) | FAIL (cascades from S1 — never reached) | OK `[…, '/ping']` | blocked by W7 |
| S5 testclient run GET | FAIL (cascades) | OK `200 {'msg': 'pong', 'n': 1}` | blocked by W7 |

## W7 (exact): `importlib.import_module` relative resolution off-by-one for dotted packages

`crates/ap-run/src/builtins_modules.rs` ~L39593: `pkg_str.rsplit('.').take(level)` keeps **level**
trailing components; CPython `_resolve_name` treats level 1 = **the package itself** (only extra dots
drop components). Direct evidence (`drivers/p_off.py`, ext505):
- `import_module('.warnings','pydantic')` → resolves `pydantic.warnings` correctly (1-comp pkg — coincidence)
- `import_module('._streams','anyio.abc')` → tries **`abc._streams`** (should be `anyio.abc._streams`)
- `import_module('.._core','anyio.abc')` → tries **`anyio.abc._core`** (should be `anyio._core`)

Every call is exactly one dot short of CPython for multi-component packages. NEXT-T4's leaf fixed this on
`tier1-t4` (W-list bullet 90-95); the fix as merged to trunk is off-by-one. Fix: `take(level - 1)` after
dropping the last package component (i.e. level1 = pkg verbatim), or replicate `_resolve_name` recursion.
This is the first thing leaf-05 dispatch must land — it is an engine wall, not a shim wall.

## Pure-layout shadow finding (matters for #438 stage-1 design)

The ext505 run **does not execute the staged pure `pydantic_core/__init__.py` at all**: the shim's
`apx_register_module_init("pydantic_core", …)` makes `module_registered("pydantic_core")` win the
package import, and the whole face is the probe's (`pc.__file__ is None`, `type(pc.MISSING)` = an
exception class not `sentinel`, `core_schema.int_schema` = shim built-in). Oracle comparison:
`type(pc.MISSING).__name__` = `sentinel`, `__file__` = the staged path.
So stage-1 done for real means the shim must register **only** nested `pydantic_core._pydantic_core`
(and stop registering the top-level + `core_schema`/`_schema_gather` names). Proof the seam needs the
nested name: pure-only layout with no shim fails exactly at
`ModuleNotFoundError: No module named 'pydantic_core._pydantic_core'` (`logs/ours-s2-noshim.log`) —
after first tripping an unrelated `typing.__getattr__` re-entry frame in the traceback.
Also note `ext_seam_exists`/`module_registered` is the documented nesting hook (ce_bridge.rs:3425);
`lib<name>.so`/`<name>.so` file candidates never match dotted names.

## What leaf-05 gate dispatch is now one command away from

1. Land W7 fix (importlib relative off-by-one) → S1/S3 expected green with ext505 shape.
2. Land #438 as stage-1 restructure (shim registers ONLY `pydantic_core._pydantic_core` nested;
   pure `__init__.py`+`core_schema.py` stay as staged here — pin 2.50.5 == pydantic 2.14.4 gate).
3. Re-run `bash run_ladder.sh ours` / oracle arms; S4/S5 unblock expected (testclient needs the
   gh443-cache httpx/h11/httpcore/certifi already staged; deprecation warning
   "install httpx2 instead" observed on BOTH arms — not a divergence).

## Files

- `.scratch/t4prep/t4-prepwalls.md` (this file)
- `.scratch/t4prep/bin/antipythony` (trunk copy), `run_ladder.sh`, `t4_ladder.py`, `drivers/*.py`
- `site-packages/` (pure layout), `site-packages-oracle` attempt removed; `ext/`, `ext505/`,
  `oracle-native/` (real cp314 .so), `logs/` (exact stderr per stage both arms)
