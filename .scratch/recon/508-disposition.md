#508 split ruling — recovery-lane verification (live release binary at
origin/main e9169355 vs CPython 3.14.7 oracle, 2026-12-19):

**Row 1 — generator-qualname repr: FIXED on main (Landed).**
`<generator object <lambda> ...>`, `<generator object restore ...>`, and the
nested `outer.<locals>.<lambda>` shape are all byte-exact vs the oracle
(probes: .scratch/recon/probe_508.py, probe_508b.py, probe_508_gen.py).
Matches the existing #508 comment attributing this to 78a4ac6e / gh #426.
No new issue needed — the split is confirmed.

**Row 2 — OSError errno/str/repr face: PARTIALLY-LANDED, narrow residual.**
- str(): `[Errno 0] File is corrupt: '/tmp/x.mo'` — byte-exact incl. the
  issue's mo-corrupt row face. FIXED.
- repr(), two-arg shape: `OSError(0, 'File is corrupt')` — byte-exact. FIXED.
- repr(), three-arg shape (the residual): ours keeps the filename member —
  `OSError(9, 'File is corrupt', '/tmp/x.mo')` and
  `FileNotFoundError(2, 'No such file or directory', '/nonexistent-xyz/f')`;
  oracle 3.14.7 OMITS it — `OSError(9, 'File is corrupt')` /
  `FileNotFoundError(2, ...)`. (CPython drops filename from repr in 3.14;
  probe .scratch/recon/probe_508c.py, deterministic across runs.)

Ruling: #508 stays OPEN narrowed to the single repr-face residual
(three-arg OSError repr includes filename where oracle omits it); the
generator-qualname face is closed by #426 and must NOT be re-filed.
