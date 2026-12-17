# Integration leaf 10 — closeout battery at campaign tip (2026-12-17)

Branch `sl/integration-10`. Battery tip: **3f64bb2a** (green-up). NOTE:
`git rev-parse HEAD` at run time reported **5187ba64** — one commit above
3f64bb2a, and it is **docs-only** (`plans/stretch-ladder-202612/master.md`,
tracking table; 1 file, +1/-1). Zero product delta vs 3f64bb2a; all results
below apply to 3f64bb2a verbatim.

Binary: `cargo build --release -p ap-cli` at tip,
`CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-int10` — RC=0, 3m16s,
sha256 `162582150ddb3c00…` (`/Volumes/tmp/aptarget/sl-int10/release/antipythony`).
Debug bins built too (`cargo build -p ap-cli --bins`) for the battery + pytest seams.

## 1. T3 GATE — t3chat.py, PURE staging (no APX_EXT_DIR)

Staging: s2verify cache site-packages (sl-buftier donor) rsynced, `pydantic_core`
REPLACED by tip `t3chat/deps_pure/pydantic_core/` members, pydantic face swapped
to the 2.14.4 (`pydantic-2144`) pair to match the tip's 2.50.5 pin (per
79f4e86d pairing note). Staging-only shim: 4 convenience aliases (`Model` etc.)
appended to the staged `pydantic_core/__init__.py` — the tip deps_pure face does
not carry them and the UNMODIFIED driver's S0 line prints `type(pc.Model)`; the
oracle arm needs them too, so both arms ran the identical staged file. Driver
itself untouched. Captures in `.scratch/t3gate/`.

| Stage | ours (pure) | oracle 3.14.7 | verdict |
|---|---|---|---|
| S0 import pydantic_core | `S0 OK type` | same | **GREEN byte-exact** |
| S1 import pydantic | `S1 OK 2.14.4` | same | **GREEN byte-exact** |
| S2 from pydantic import BaseModel | reached, no error | same | **GREEN** |
| S2-instantiate | `S2 OK user hello 1` | same | **GREEN byte-exact** |
| S3 import httpx | `S3 OK Client` | same | **GREEN byte-exact** |
| S4 build request | `S4 OK POST http://127.0.0.1:1/v1/chat` + `S4B OK 30 bytes` | same | **GREEN byte-exact** |
| S5 rich Panel render | **FAIL** rc=1 | `S5 OK 123` / `DONE True` | **RED** |

stdout sha256: ours-pure `fec253cc…`, oracle `649c4bcf…` — diff is EXACTLY the
final two lines (`S5 OK 123`, `DONE True`): **S0→S4B byte-identical, 13/15 lines**.

**S5 wall, classified:** NOT #445 (dict-rebind) — plain property/dataclass shapes
pass on tip (dict_rebind_differential 24/24 green). Minimal repro
(`.scratch/t3gate/probe_slots.py`): on a `__slots__` class, a property READ works
but a property SET raises `AttributeError: 'P' object has no attribute 'y' and no
__dict__ for setting new attributes` (oracle: setter runs). rich's
`Text.from_markup` writes `t.spans` (property with setter on a `__slots__` class)
→ AttributeError → `_title` property fget dies → Panel render fails. Reproduces
identically on **campaign-base binaries (plain-main ce85c1ef, docsperf)** →
PRE-EXISTING engine wall (slots-class property SET route), campaign-inherited,
the true S5 head. Filed-scope: pre-existing divergence, not leaf-10 introduced.

**S2 .so-path probe (APX_EXT_DIR=t3chat/deps, same staging):**
`ours-so.out` sha `aa4f4f41…`; stops at S2
`ImportError: cannot import name 'BaseModel' from 'pydantic'`. Matrix cell as
predicted by 79f4e86d + s2verify: tip probe `.so` registers the TOP-LEVEL
`pydantic_core` namespace, shadowing the pure `__init__.py` face; the shim's
stub-shaped `SchemaValidator` then breaks `pydantic._mock_val_ser`
(`TypeError: unsupported operand type(s) for |`) → main exec drop → ImportError.
Stdout prefix S0→S1 byte-equal the pure arm. Recorded, not force-fixed per brief.

**T3 verdict: 6/7 stages byte-green; S5 red = pre-existing slots+property-setter
wall (new finding); .so path = documented cross-pairing caveat.**

## 2. T4 GATE — fastapi ladder, pure staging (no APX_EXT_DIR)

Runner: sl-463 `.scratch/t4gate` copied to `.scratch/t4gate/`, BIN pointed at
the tip release binary; `bash run_gate.sh both`.

| Stage | ours @tip | oracle | note |
|---|---|---|---|
| S1 import fastapi | **FAIL** | OK 0.165.0 | stop below |
| S2 pydantic.version | (cascades) | OK `2.14.4 core 2.14.4 / pydantic_core 2.50.5` | oracle full-ladder green through S5 `200 {'msg':'pong','n':1}`, stderr 262 B (both-arm httpx2 warning) |
| S3 anyio _lazyimport | (cascades) | OK | |
| S4 route define | (cascades) | OK | |
| S5 testclient GET | (cascades) | OK | |

**Exact stop: `__orig_bases__`** — ladder dies inside S1 at
`fastapi/openapi/models.py:236` (`class MediaType(BaseModelWithConfig)`) →
pydantic `_decorators.py:301 get_bases` →
`AttributeError: 'type' object has no attribute '__orig_bases__'` (TypedDict/
alias base walk). sl-463's #463 forward-ref wall is CLOSED on this tip (fwdref
pin 14/0 green; models.py:230 late-binding no longer errors). The next stop is
EXACTLY what sl-463's commit message predicted for post-#464. **sl-464 has NOT
merged**: branch `sl/origbases-464` points at e02bd897 (zero commits ahead of
HEAD) and `/Volumes/tmp/apwt/sl-464` still carries the fix as UNCOMMITTED
working-tree changes (`classes.rs`, `interp.rs`, new
`orig_bases_differential.rs`) — sibling lane still in flight. Per brief:
REPORTED, not fixed. T4 remains NOT-GREEN pending sl-464.

## 3. T5 LEGS — zero signal exits required

| Leg | arm | named stop | rc |
|---|---|---|---|
| numpy import (homebrew np 2.4.6) | oracle | OK `NUMPY 2.4.6` | 0 |
| numpy import (venv np 2.4.3) | oracle | OK `NUMPY 2.4.3` | 0 |
| numpy import | ours **both images** | graceful `NUMPY-FAIL AttributeError 'type' object has no attribute '__ge__'` at `numpy/_core/_add_newdocs.py:6659` (`add_newdoc(...,'dtype',('__ge__',…))` — dtype slot-wrapper `__ge__` face, R48 `b7e22cf1` territory NOT on main) | **0** |
| torch r8 stage import | oracle | OK `TORCH-IMPORT-OK 2.13.0` | 0 |
| torch r8 stage import | ours | graceful `TORCH-FAIL RuntimeError Internal error: pybind11::error_already_set called while Python error indicator not set.` — chain now reaches `torch/__init__.py:445 from torch._C import *` (torch._C load band) | **0** |

**Zero rc=138/139 signal exits across all legs → T5-legs gate PASS (graceful-stop
criterion).** The 2026-11-29 SIGSEGV band (`seed_cast_info_loop_slot`, t5-prewalls)
is GONE on this tip — numpy's import now stops gracefully one module earlier at
the `__ge__` docstring row, and the torch chain advances to `torch._C` with a
pybind11 RuntimeError. Named stops recorded; both images behave identically.

## 4. FULL BATTERY

| Gate | expected | actual | verdict |
|---|---|---|---|
| cargo fmt --check | clean | clean (RC=0, zero diff) | **PASS** |
| scripts/unsafe_report.sh --diff | zero | "no changed .rs files to check" | **PASS** |
| unsafe baseline ratchet | 899 @ green-up | 899 matches HEAD; full report TOTAL 1055 count / 900 baseline-aligned | **PASS** |
| xtask notices --check | up to date | OK (337 deps, canonical) | **PASS** |
| xtask stdlib-provenance --check | green | **FAIL** — 1 problem: `_pydecimal.py` stale declaration (file matches neither upstream nor declared `ba859245…`). `_pydecimal.py` and `DEVIATIONS.toml` have ZERO delta base→tip → **pre-existing at origin/main**, not campaign-introduced | **RED pre-existing** |
| cargo test -p ap-run (ALL suites) | green | 467 passed / 0 failed across 29 suites + lib 37/0 + 2 reds (below) | **2 RED** |
| — fix_pass_differential | 20/0 | first run 8/12 SETUP-red (missing debug `ap-run-eval` helper — broken test setup, not product); after `cargo build -p ap-cli --bins`: **20 passed / 0 failed / 1 ignored** | **PASS (env-fixed)** |
| — gh226_locale_differential | 20/0 | **20/2 red** (`locale.getpreferredencoding` case `utf-8` vs oracle `UTF-8` + locale.str row). Reproduces on plain-main/docsperf base binaries → **pre-existing** (suite is on main; env/reference drift, not campaign) | **RED pre-existing** |
| cargo test -p ap-ce --release | 185/0 | **185 passed / 0 failed** (RC2=0) | **PASS** |
| cargo test -p ap-cli (--no-fail-fast) | green | suites alphabetically up to gh429 all ok (42 suites, 503 tests, incl. build_ext_gate 17/0 with the weakdict pin leg GREEN) + tail batch run separately: **stdlib_modules_differential 60/0**, gh454_ce_kwargs 9/0, t5 npband/numpy189/numpyexec/mphase/heaptype all green, gh460 memoryview **9/9 green in isolation** (one red under parallel load on the CPython-ORACLE leg only, rc=-999 fence kill — matches the leaf-disclosed transient chain-leg flake, unreproducible alone) + **1 red** | **1 RED** |
| — gh429_bytesfmt_differential | 10/0 | **9/1 red**: rows b05 (`b'%s' % memoryview-slice` ours `b'ab'` vs oracle `b'b'`) and %a (ours `ValueError unsupported format character 'a'` vs oracle `b"b'hi'"`). Both rows reproduce IDENTICALLY on the campaign-base lineage binary (docsperf ce85c1ef) → the suite was red at base under this reference → **pre-existing/environmental (reference-python drift), NOT campaign-introduced** | **RED pre-existing** |
| 9 campaign pin suites (ap-run) | green | bc_tb 16/0, dict_rebind 24/0, fwdref_namespace 14/0, fix_pass 20/0, ascii_str_fastpath 17/0, classes_differential 37/0, dict_smi_terminal 11/0, gh460 memoryview + gh454 kwargs legs (ap-cli) ok, build_ext 17/0 | **PASS** |
| scripts/ce-s1-battery.sh (debug bin) | 19+ green, 11 informational reds, 0 enforcing reds | **19 PASS / 11 EXPECTED-RED (as designed) / 2 enforcing FAIL** (below) → script exits 1 | **2 ENFORCING REDS** |
| — g1_vectorcall enforcing leg | green | **FAIL in full run** `ModuleNotFoundError: No module named 'g3_doubleconv'` — LEG-ORDERING BUG IN THE NEW SCRIPT (landed c6175283 this campaign): g1's driver imports Box from g3_doubleconv, whose .so is (re)built in the LATER g3 leg; passes **PASS** when run alone (`CE_S1_LEGS=g1_vectorcall`) on debug AND release bins. Classification: **campaign-introduced script defect** (battery harness, not product) | **RED script-ordering** |
| — weakdict enforcing leg | green | **FAIL stdout posture**: pin `weakdict_cpython314_stdout.txt` leads with `TypeError: cannot create weak reference to 'int' object` + `SystemError: Objects/weakrefobject.c:1015…`; on tip those two lines land on **stderr** (the disclosed #462 `eprintln` posture deviation, c290dcd9) so stdout-only diff goes red. Same posture on plain-main base → **pre-existing divergence vs a stdout-posture pin**; the cargo-side `build_ext_weakdict_tier_byte_exact_vs_cpython` leg (two live arms) is **GREEN 17/17**. Fix is a weakdict `_antipythony_stdout.txt` pin or battery stderr-join, NOT a product change | **RED pin-posture** |
| conform corpus (CI runner, reference self-check) | report-only | values 53/53, classes 33/33, exceptions 20/20, gc 20/20, stdlib 55/55, threading 22/22, tier1-transparency 19/19, fstrings/cases 35/35 → **257/257 = 100 %** | **PASS** |
| cli_corpus_gate.py (wasm ap-host dump) | — | needs `logs/wasm-corpus` dumps (not present; `crates/ap-codegen-wasm/tests/cli_corpus_dump.rs` not run in this battery; not wired into ci.yml) | **N/A** |
| pytest t04_fastapi_reach | 17/1skip | **17 passed / 1 skipped** (bin on PATH) | **PASS** |
| pytest s2-chain | — | probe dir, no pytest items (`tests/s2-chain` = README+probe+shim) | **N/A** |
| pytest tests/corpus_traceability | green | **736 passed / 1 skipped** | **PASS** |

## 5. Red classification summary

| Red | class |
|---|---|
| T3 S5 Panel (slots property-setter) | **pre-existing** engine wall (repro on ce85c1ef-base binaries); NEW precise minimal repro: property SET on `__slots__` class |
| T3 .so-path S2 | documented cross-pairing caveat (79f4e86d), staging artifact of top-level shim registration |
| T4 S1 `__orig_bases__` | **expected open wall** — sl-464 fix branch not yet merged; campaign plan has it landing post-tip |
| T5 numpy `__ge__` / torch pybind11 stops | named graceful stops — gate criterion (no signals) MET |
| gh226_locale 2/22 | **pre-existing** (base-binary repro) |
| gh429_bytesfmt 1/10 | **pre-existing** (base-binary repro, reference drift on b05/%a) |
| ce-s1 g1_vectorcall full-run | **campaign-introduced SCRIPT defect** (leg ordering, sl-ciwire c6175283) — 1-line fix: build g3_doubleconv before g1 or reorder LEGS |
| ce-s1 weakdict enforcing | **pre-existing product/pin posture mismatch** (stderr vs stdout); cargo twin-leg gate green |
| stdlib-provenance `_pydecimal` | **pre-existing at origin/main** (zero campaign delta on the file/declaration) |

## 6. GO/NO-GO

**NO-GO for main-merge as-is**, with a short, mostly-trivial gate list —
everything campaign-AUTHORED is green except one script-ordering defect:

1. **sl-464 must merge first** (T4 ladder stops exactly at its wall; the
   campaign's stated T4 acceptance is models.py:236+ past, which this tip
   reaches only with sl-464).
2. **Fix the ce-s1 battery g1/g3 leg ordering** (campaign-introduced; one-line
   LEGS reorder in scripts/ce-s1-battery.sh) — the CI job this script gates
   would go red on the enforcing leg.
3. weakdict enforcing pin posture + stdlib-provenance `_pydecimal` staleness are
   **pre-existing-main** conditions: they block a "CI must be green" merge ONLY if
   they also fail on main today; both reproduce at main/base lineage, so they are
   merge-independent, but should get same-turn issues (provenance one may already
   be known — CI drift job history).
4. gh226/gh429 reference-locale/bytes-format rows: pre-existing, file for triage;
   not attributable to the 21 campaign leaves.

Product evidence is strong: 467+185+503 cargo tests green, 257/257 corpus, T3
pure chain green S0→S4B byte-exact (13/15 lines, S5 = pre-existing wall), T5 legs
all graceful (zero signal exits), fmt/unsafe/notices green. All campaign pin
suites pass. No commits made; all artifacts under `.scratch/` of this worktree.
