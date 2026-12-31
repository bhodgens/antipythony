# Leaf brief: T3 CI wiring - port the t3chat ladder into a CI-gated pytest suite (gh #598)

## Mission
The t3chat ladder (S0-S5) now passes byte-identical vs CPython 3.14.7 on
macOS (landed 2120f9a3 + 363d5fdb, verified first-hand). gh #598's GREEN
definition requires a REPEATABLE pytest differential suite in CI, not a
hand-run ladder. Build it.

## What exists
- The ladder: t3chat/t3chat.py (S0-S5; deps/ staging = the ce .so +
  apx_python.h; deps_pure/ = the pure-py pydantic_core shim; pydantic's
  pure face staged into the cache site-packages).
- Pins already on main: tests/t04_fastapi_reach/
  test_gh614_validate_python_populate.py, tests/ce-s1/
  gh614_validate_python_driver.py + expected bytes.
- The known stale probe: t3chat.py S0's `pc.Model` line fails on CPython
  too (real pydantic_core has no Model symbol) - the CI suite must use
  the corrected probe shape (pc.ValidationError or the isolated-stage
  probes from the campaign).
- Historic evidence: the 2026-12-22 landing run's stdout sha256
  (both arms) is in the #598/#614 comments and .scratch/t3-val/REPORT.md.

## Tasks
1. Author tests/t03_hermes_chat/test_t3chat_differential.py: drives
   t3chat/t3chat.py under BOTH arms (antipythony release binary + oracle
   /opt/homebrew/bin/python3.14, absolute paths per repo discipline),
   byte-compares stdout + rc, with the corrected S0 probe. Reuse the
   driver pattern from tests/ce-s1/gh614_validate_python_driver.py and
   the binary-resolution pattern from
   tests/t04_fastapi_reach/test_t4_reach_regress.py.
2. Stage management: the suite must set up its own staging (copy deps/ +
   deps_pure/ into a tmpdir or point APX_EXT_DIR at the repo tree), set
   ANTIPTYHONY_PATH for the venv site-packages, APX_GC_THRESHOLD=100000000,
   and fence the antipythony arm
   (bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh).
   No network.
3. Handle the pydantic-version coherence the T4 leaf taught us: the shim
   .so (libpydantic_core.so in deps/) must match the pydantic version
   staged. Verify S1 prints 2.14.4 as the campaign runs did; if the venv
   drifted, pin via ANTIPTYHONY_PATH ordering (t3chat/deps_pure shim
   route) as the t4-stage leaf proved GREEN.
4. Mark linux-gated rows with pytest.skipif (gh #574 asyncio pins) so the
   suite is macos-green now and ubuntu-ready later.
5. Wire into CI: read .github/workflows/ci.yml, add the suite to the
   pytest differential track (follow how t04_fastapi_reach is wired).
6. Gate: the suite passes locally 2 consecutive runs (GREEN definition
   counts CI runs; local repeats are the pre-flight), and existing suites
   unaffected (stdlib_modules_differential 60/60).

## Discipline
- Load skill software-development/antipythany first (skill_view). Fence
  every antipythony run. Oracle absolute path.
- Own worktree: git -C /Users/caimlas/git/antipythony worktree add
  /Volumes/tmp/apwt/t3ci --detach origin/main (fetch first; tip >=
  363d5fdb). Branch fix/598-ci-wiring; commit on YOUR branch only
  (pathspec, fmt-clean for any rust); nothing to main.
- NO cargo builds needed (pytest + existing binaries). Binary resolution:
  target-0304c/target-r20 fallback chain like test_t4_reach_regress.py,
  plus target-r20 explicitly.
- Report EARLY+APPEND: /Users/caimlas/git/antipythony/.scratch/t3ci/REPORT.md
- Budget: 90 min.
