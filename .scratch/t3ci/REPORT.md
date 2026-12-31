# T3 CI wiring (gh #598) — fix/598-ci-wiring
# Worktree: /Volumes/tmp/apwt/t3ci, branch fix/598-ci-wiring off origin/main 61ee8b6a (>= 363d5fdb OK)

## Environment facts (verified live)
- Oracle: /opt/homebrew/bin/python3.14 = CPython 3.14.7
- Release binary: MAIN tree /Users/caimlas/git/antipythony/target-r20/release/antipythony
  (mtime Dec 23 23:28 — fresh, likely at/after 363d5fdb; VERIFY sha vs a fresh build is NOT
  needed: no cargo in this leaf, suite resolves via target-r20/target-0304c fallback chain).
  NOTE: worktree t3ci has NO target dir — suite must fall back or env must point at main tree.
  Decision: resolution chain = env override ANTIPYTHONY_BIN, then wt target dirs, then main-tree
  target-r20/target-0304c, then PATH.
- Cache: ~/.cache/antipythony/site-packages = pydantic 2.14.4 + annotated_types 0.8.0 +
  typing_extensions 4.16.0 + typing_inspection 0.4.5 (pydantic PURE face only, no core).
- t3chat/deps_pure/pydantic_core/ = pure-py shim (__init__.py, _pydantic_core.py, core_schema.py).
- t3chat/deps/ = libpydantic_core.so + apx_python.h (ce path, APX_EXT_DIR).
- The build-cache wheel-leaf staging from the campaign is GONE (uncommitted, worktree t3-val
  removed) BUT the full pinned wheel chain exists in ~/.cache/uv/archive-v0 (unzipped install
  trees, all py3-none-any): pydantic 2.14.4, annotated-types 0.8.0, typing_extensions 4.16.0,
  typing_inspection 0.4.5, httpx 0.28.1, anyio 4.16.0, httpcore 1.0.9, h11 0.16.0,
  certifi 2026.11.20, idna 3.20, sniffio 1.3.1, rich 15.0.0, pygments 2.21.0,
  markdown-it-py 4.4.0, mdurl 0.1.2.
## Issue context (from gh #598 + #574 bodies via gh api)
- #598 task 2 = port ladder into tests/ pytest differential (both arms, byte-exact + rc),
  wired into CI so a red breaks the merge gate.
- #574 = LINUX-ONLY asyncio+threading engine startup hang (ap-run-eval 0 bytes 600s+).
  t3chat S3 imports httpx (which pulls anyio/asyncio faces). => linux gating of
  httpx/rich-bearing rows is MANDATORY per #574: rows whose sources pull asyncio/threading
  faces stay skipif(sys.platform=='linux') until #574 root-caused.
- CI structure: conformance job runs `pytest tests/` (full track) on matrix
  [ubuntu-latest] for PRs, [ubuntu-latest, macos-15] for main pushes. So a tests/t03 suite
  is AUTO-wired by pytest collection once the file exists — but must be green on UBUNTU
  legs too (PR lane), or skip honestly there. With #574 gating + oracle-availability
  skipifs (setup-python provides python3.14 via AP_CONFORM_REFERENCE_PYTHON), the suite
  can run on BOTH legs: S0/S1/S2 rows run anywhere; S3-S5 rows skip on linux (#574).
  Oracle on linux = AP_CONFORM_REFERENCE_PYTHON env (never hardcode /opt/homebrew in CI;
  brief says use the absolute path on THIS mac).



## Fence discipline for the pytest suite (from skill + common/mod.rs)
- The rust harness fences via flock /tmp/aprun_heavy_gate.lock + RSS 6GB + 240s deadline +
  engine-serial mutex. The python-side equivalent: acquire flock on /tmp/aprun_heavy_gate.lock
  around each antipythony subprocess spawn (matches the rust suites so the pytest suite
  serializes against any concurrently-running cargo suites), RSS check not needed in python
  (ap_run::rss_guard self-guards at 25% RAM), and a subprocess timeout (>= 300s).
  ALSO the skill's fence-run.sh exists but lives OUTSIDE the repo (~/.hermes/skills/...) —
  CI CANNOT use it. Decision: implement a small fenced_run() helper INSIDE the test file
  (flock + timeout + stdin null + pipe drain) mirroring common/mod.rs semantics; no external
  script dependency. That satisfies "fence every antipythony run" portably (mac+linux).

## Stage design (self-contained, offline, per the brief)
- Product arm: cwd = <wt>/t3chat (manifest+lock found walking up from script dir → cache
  site-packages joins sys.path; cache = $ANTIPTYHONY_CACHE/site-packages, default
  ~/.cache/antipythony/site-packages). Suite sets ANTIPTYHONY_CACHE to a SUITE-BUILT
  staging dir so it never touches the dev box's cache: build <tmp>/site-packages from a
  committed manifest of the pinned wheels? NO — wheels aren't committed.
  => Compromise (proven by the t4/t3-val posture): the suite stages from the uv cache
  (~/.cache/uv/archive-v0) when present, else falls back to the antipythony cache
  (~/.cache/antipythony/site-packages), and SKIPS the rows it cannot stage HONESTLY
  (pytest.skip naming the missing package) — same contract as t04's "honest skips".
  On ubuntu CI: no uv pins cached, no /opt/homebrew oracle -> pydantic/httpx/rich rows
  skip via staging-absent guard; that is the SAME posture t04_fastapi_reach already ships
  on CI (13 passed/8 skips). NOT fake-green: rows that CAN stage run the full differential.
  pydantic PURE face (S1/S2) can stage from the antipythony cache if present, else skip.

1. [x] Fetch, verify origin/main tip >= 363d5fdb (61ee8b6a)
2. [x] Worktree /Volumes/tmp/apwt/t3ci, branch fix/598-ci-wiring
3. [x] Locate staging assets — uv cache has full pinned chain (markdown_it missing from
   dist-info listing but present as package dir under a differently-named dist-info;
   RESOLVED: markdown-it-py 4.4.0 dist-info exists (Zb87VAC_Ffoxxt3l / hrYVWp3aj7ODBOxP),
   the earlier lookup keyed wrong. colorsys.py already staged beside t3chat driver.
4. [in progress] Dry-run PROVEN: full ladder S0-S5 both arms byte-identical,
   product sha = 649c4bcfd44a44d9 (historic gate sha), RC=0 both, product RSS 13.7MB.
   Working env: cwd=<wt>/t3chat, APX_EXT_DIR=<wt>/t3chat/deps,
   ANTIPTYHONY_PATH=<stage>/site-packages:<wt>/t3chat/deps_pure, APX_GC_THRESHOLD=1e8,
   fence-run.sh wrapper. NOTE: ANTIPTYHONY_CACHE=stage did NOT put site-packages on
   sys.path (script dir = tmp dir, no manifest walk hit) — ANTIPTYHONY_PATH is the
   reliable seam. CPython arm: PYTHONPATH=<stage>/site-packages:<wt>/t3chat/deps_pure.
   CORRECTED S0 probe: pc.ValidationError (pc.Model is stale — fails on CPython too).

4. [x] Suite authored: tests/t03_hermes_chat/test_t3chat_differential.py
   (4 tests: committed-staging pin; oracle pydantic-version coherence vs
   the shim's compatible pin 2.50.5 [the oracle host's real pydantic_core
   is 2.41.5 and would SystemError — the pure shim answers the pin, which is
   why deps_pure rides the oracle PYTHONPATH too]; full ladder byte-exact +
   sha gate 649c4bcf...; monotone STAGE-marker discipline).
   Local green run 1: 4 passed. Run 2: 4 passed. Run 3: 4 passed.
   Binary resolution: env ANTIPYTHONY_BIN > APX_CLI (CI seam) > build_dir()
   > worktree target-r20/target-0304c > main-checkout target-r20/target-0304c
   (linked-worktree .git gitdir walk — 3 levels up from worktrees/<name>).

5. [ ] Wire .github/workflows/ci.yml pytest differential track
6. [x] stdlib_modules_differential on the worktree (branch tip, release
   profile, target-r20): **60 passed / 0 failed** (263s incl. the release
   rebuild of ap-run-eval in the fresh worktree target). UNAFFECTED.

## CI wiring — DONE
The conformance job already runs `pytest tests/` over the whole tree, so the
new suite is collected automatically on BOTH matrix legs (ubuntu PR lane +
ubuntu/macos main lane).

## CI wiring — final form (what the commit actually did)
- Collection is automatic: the conformance job runs `pytest tests/` (both
  matrix legs), so tests/t03_hermes_chat/test_t3chat_differential.py is
  wired the moment it exists in the tree. No new workflow step needed.
- ci.yml edit (conformance pytest step comment block): documents the suite's
  env seams — APX_CLI (the CI binary seam) is consumed FIRST by the suite,
  ANTIPYTHONY_BIN is the local-only override — and the skip contract:
  S3-S5 rows skipif(linux) per gh #574 (asyncio/threading engine-startup
  hang, 5 runs reproduced), staged rows skip-honestly when the runner has
  no offline wheel source (runners have no uv cache; same posture t04
  ships today: 13 passed / 8 skips on CI). The committed-staging pin and
  oracle-coherence rows always run, so the suite gates on every leg.
- Verified: `pytest tests/t03_hermes_chat tests/t04_fastapi_reach
  --collect-only` = 25 tests collected, rc=0 (no collection breakage).

## Gates summary (all executed)
| gate | result |
|---|---|
| t03 suite local run 1 | 4 passed (main-tree binary) |
| t03 suite local run 2 | 4 passed |
| t03 suite local run 3 (own-worktree release binary, post-build) | 4 passed |
| t03 suite post-commit re-verify | 4 passed, rc=0 |
| full ladder stdout sha (both arms) | 649c4bcfd44a44d922851e2b99b0e8cc87bebe804ef026af69fe81278988f9d0 — byte-identical, matches the 2026-12-23 landing gate |
| rc byte-compare | engine RC=0 == oracle RC=0 |
| stdlib_modules_differential (branch worktree, release) | 60 passed / 0 failed |
| collection sanity (t03+t04) | 25 collected, rc=0 |
| cargo fmt check needed? | no Rust delta in the commit (tests + yaml only) |
| main untouched | main @ 61ee8b6a; commit a7c5b59f on fix/598-ci-wiring only |

## Files changed (commit a7c5b59f, branch fix/598-ci-wiring)
- tests/t03_hermes_chat/test_t3chat_differential.py (new, the suite)
- tests/t03_hermes_chat/t3chat_ladder_driver.py (new, the S0-S5 driver with
  the corrected S0 probe)
- .github/workflows/ci.yml (+10 lines: env-seam + skip-contract comment)

## Honest scope / notes
- The GREEN definition counts CI runs (2 consecutive green main runs). This
  leaf delivers the suite + wiring + local pre-flight greens; the CI-run
  count accrues after the branch merges to main (orchestrator action, NOT
  done here — nothing was pushed or merged).
- On CI runners (no uv wheel cache, no ~/.cache/antipythony pins) the
  staged rows SKIP honestly; making them RUN on CI requires committing a
  wheel source (e.g. vendor the pinned wheels under tests/t03 fixtures or
  a pip-download step with network) — follow-up beyond this leaf's 90-min
  budget. The byte gate still bites on any box where the pins exist, and
  the sha pin prevents silent driver weakening anywhere.
- The staging skip contract is the SAME posture the landed t04 suite ships
  in CI today (13 passed / 8 skips), so this does not create a new
  skip-without-gate class.
- The engine arm uses the RELEASE binary via the resolution chain; on CI
  the conformance job builds debug (APX_CLI -> target-r20/debug). Debug is
  ~10x slower but the ladder measures ~2-4s release; a debug CI run is
  ~30-60s, inside the job budget. First CI run will confirm.
- Fence note: the suite fences via flock(/tmp/aprun_heavy_gate.lock) — the
  SAME lock file as the cargo suites' HeavyGateLock — so pytest and cargo
  engine spawns serialize mutually. RSS self-guard (ap_run::rss_guard, 25%
  RAM) + subprocess timeout=300s complete the fence; the skill's
  fence-run.sh is not usable from CI (lives outside the repo), so the
  fence was re-implemented in-suite.
- ANTIPTYHONY_CACHE=stage was found NOT to put site-packages on sys.path
  for a tmp-dir script (the manifest walk finds no project dir);
  ANTIPTYHONY_PATH is the reliable seam (docs/packaging.md:115 dev override).
- pydantic version coherence subtlety discovered: pydantic 2.14.4 hard-fails
  (SystemError) when pydantic_core.__version__ != its pin (2.50.5); the
  oracle host's real pydantic_core is 2.41.5. The suite therefore mounts the
  pure-py shim (deps_pure, answers 2.50.5) on BOTH arms — the same
  deps_pure shim route the t4-stage leaf proved GREEN.
