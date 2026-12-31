Split ruling verified on the live release binary at origin/main e9169355 vs CPython 3.14.7 (recovery-lane sweep, 2026-12-19). The two faces of this issue have diverged in status — narrowing:

**Face 1 — generator-qualname repr: FIXED on main** (78a4ac6e / gh #426, as the earlier comment records). Probes byte-exact vs oracle: `<generator object <lambda> at 0x...>`, `<generator object restore at 0x...>` (difflib.restore), and the nested `outer.<locals>.<lambda>` shape all match. No further work.

**Face 2 — OSError errno/str/repr: MOSTLY LANDED, one residual row keeps this issue open.**
- `str(OSError(0, "File is corrupt", path))` -> `[Errno 0] File is corrupt: '<path>'` — byte-exact (the issue's mo-corrupt row face is green).
- `repr()` two-arg shape — byte-exact (`OSError(0, 'File is corrupt')`).
- RESIDUAL: `repr()` on the three-arg shape keeps the filename member where 3.14.7 omits it:
  ours `OSError(9, 'File is corrupt', '/tmp/x.mo')` and `FileNotFoundError(2, 'No such file or directory', '/nonexistent-xyz/f')`
  oracle `OSError(9, 'File is corrupt')` / `FileNotFoundError(2, 'No such file or directory')`
  (probe .scratch/recon/probe_508c.py pattern; deterministic 2x.)

Verdict: keep #508 OPEN narrowed to the single three-arg-OSError repr row; do not file a separate generator-repr issue (already closed by #426).
