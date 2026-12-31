# T6 pip: offline wheel install (new stretch tier, owner ruling 2026-12-21)

Parent: #20. New stretch-ladder target. Rationale: pip is the largest
stdlib-surface-per-effort target available - one install exercises
zipfile, tarfile, email, ssl, hashlib, platform, ctypes, configparser,
logging, and the vendored `packaging` library, all through a deterministic
offline gate.

## Gate definition (GREEN)

GREEN = `pip install <one small pinned pure-Python wheel>` completes
offline into a temp prefix under antipythony with the same result as
CPython 3.14, gated in CI:

1. Offline harness: pip's `--no-index --find-links <dir>` mode against a
   pre-staged wheel directory (no network; the ssl band is exercised
   through pip's vendored paths, not live TLS).
2. Differential verdict: exit code, pip's stdout/stderr (with
   `--no-cache-dir --disable-pip-version-check` for determinism), and
   the resulting install-tree file list + file hashes identical vs the
   CPython arm.
3. Stretch depth after GREEN: `pip download` + `pip check`, and a
   dependency-resolving install (2 wheels with a version constraint).

## Known walls to survey first

- html.parser / email.parser surface depth (pip's vendored six/packaging)
- file locking (pip uses fcntl on posix - the fcntl band landed via #496,
  verify offline-lock paths)
- subprocess-heavy paths (build isolation must be disabled:
  `--no-build-isolation`; pip never compiles in this gate)
- gh #580 startup warnings-import leak (pip imports warnings eagerly)

## Exit criterion

pytest differential suite green in CI on two consecutive main runs; suite
scope statement names the pip version pin and wheel set.
