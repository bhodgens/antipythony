# stdfix4 salvage landed - vendored_stdlib/_strptime.py restored (822
lines, pristine 3.14.7 bytes); the empty-file blob replaced (2026-12-30,
origin/main @ e5204b799)

Landed e5204b799 (the stdfix4 leaf's salvage commit, pushed via
HEAD:main after diagnosing a branch-vs-HEAD mixup in the shared main
worktree - the leaf had checked out fix/stdfix5-re-datetime IN the main
worktree, so plain `git push origin main` pushed the stale main ref).

## The defect this fixes
The stdfix5 commit dbcdd7645 declared _strptime.py in DEVIATIONS.toml
but NEVER git-added the file: origin/main carried an EMPTY
_strptime.py blob, so any fresh checkout FAILED stdlib-provenance
--check ('manifest entry for _strptime.py but not on disk') and
regressed dt12/13/14 to ModuleNotFoundError.

## Verification
- landed blob = pristine CPython 3.14.7 bytes (822 lines, sha
  3283216b = the declared upstream_sha256), verified first-hand on
  origin/main after push.
- strptime works on a fresh build: datetime.strptime('2026-12-30
  15:50', '%Y-%m-%d %H:%M') -> 2026-12-30 15:50:00 (fenced, scrubbed).
- stdlib-provenance --check OK (606 files, 165 deviated).
