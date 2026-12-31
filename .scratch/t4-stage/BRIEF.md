# Leaf brief: T4 version-coherence staging (gh #599 first wall)

## Mission
Clear the pydantic <-> pydantic_core version-coherence wall blocking the T4
fastapi ladder, then run the full reconstructed T4 ladder and report the
verdict. This is a STAGING leaf - the wall is not an engine gap.

## Measured baseline (do not re-derive)
- Fresh origin/main @ 1384fb86 release binary ALREADY BUILT at
  /Volumes/tmp/aptarget/t-recon/release/antipythony
  (sha256 f45ccaebcf51a13584c626badbb9d152826bb94ea62267144cbd966c4128e2c0,
  mtime 2026-12-22 12:39 MST). USE IT READ-ONLY. Do NOT run cargo build
  (disk: /Volumes/tmp has ~8G free; a build needs 13-15G).
- Wall: fastapi ladder dies at S1 - SystemError: installed pydantic-core
  version (2.50.5) incompatible with pydantic (requires 2.46.4). The venv
  site-packages (/Users/caimlas/.venv/lib/python3.14/site-packages) has
  pydantic-core 2.50.5 + a pydantic version pinning 2.46.4.
- CPython arm with the same venv: full ladder GREEN (fastapi 0.141.1,
  TestClient GET 200 {'msg':'pong','n':1}).
- Env recipe: ANTIPTYHONY_PATH=<site-packages>, APX_EXT_DIR=<ext dir>,
  APX_GC_THRESHOLD=100000000 (plans/antipythony/05-ecosystem-t2/NEXT-T4.md).
- Baseline comment: https://github.com/bhodgens/antipythony/issues/599
  (measured-baseline comment, 2026-12-22).

## Tasks
1. Read the baseline comment + the NEXT-T4.md recipe. Re-verify the wall
   first (run the ladder once, confirm the S1 SystemError) before touching
   anything.
2. Preferred fix: stage a version-MATCHED pair. Either
   (a) find/download pydantic_core 2.46.4 (pure wheel via `uv pip download`
       or pip download --no-deps into a staging dir under /Volumes/tmp) and
       point APX_EXT_DIR / ANTIPTYHONY_PATH at a coherent set
       (pydantic version that requires 2.46.4 = pydantic 2.x whose
       METADATA pins ==2.46.4 - check which pydantic version the venv's
       pin targets and stage THAT pydantic too if the venv's is newer), or
   (b) stage pydantic 2.12.x matched to the installed core 2.50.5 if (a)'s
       wheel is unavailable offline.
   NEVER modify the venv in place - stage copies under /Volumes/tmp/t4stage/.
3. Re-run the reconstructed T4 ladder (fastapi app, GET /ping ->
   {'msg':'pong','n':1}, TestClient) on BOTH arms, byte-compare stdout+rc.
4. If GREEN: capture both arms' exact bytes. If a NEW wall appears (S2+):
   minimal repro + exact bytes + the single next wall.
5. Write your report EARLY and APPEND as you go:
   /Users/caimlas/git/antipythony/.scratch/t4-stage/REPORT.md
   (command, env, staging layout, both arms' output tails, verdict).

## Discipline (binding)
- Skill: load software-development/antipythany first (skill_view).
- Oracle: /opt/homebrew/bin/python3.14, absolute path, print version in logs.
- Route every antipythony run through the fence:
  bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh
- Worktree: git -C /Users/caimlas/git/antipythony worktree add
  /Volumes/tmp/apwt/t4-stage --detach origin/main ; do your ladder runs from
  there (fastapi/pydantic staging paths absolute). If worktree add fails,
  run from a scratch dir under /Volumes/tmp/t4stage/ instead.
- CARGO_TARGET_DIR: irrelevant (no builds allowed).
- Commit NOTHING. Touch NO tracked files. If you believe an engine fix is
  needed instead, STOP staging work and report it as the finding.
- Budget: 40 min wall, ~80 tool calls.
