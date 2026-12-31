## Verified differential probe (12 cases, 8 GREEN / 4 RED)

Probe: `.scratch/probe-ospath.py` (byte-exact stdout+stderr+rc vs /opt/homebrew/bin/python3.14, 3.14.7, binary rebuilt this session from main @ a29d62a9a→a9753ce9f). Findings: `.scratch/stdlib-ospath-findings.md`. pathlib is FULLY GREEN (construction, name/suffix/stem/parents, fs checks, glob, read/write/resolve, exception texts) - every RED is an os.path-layer defect.

## The 4 REDs
- op01 join/split/splitext/base/dirname: stdout byte 18 divergence + missing rc=1 on an error case.
- op03 normpath/abspath + the caret band: stderr caret-band divergence.
- op05 exists/isfile/isdir/mkdir-rmdir: stderr caret-band divergence (shared root cause class with op03).
- op06 expandvars is the IDENTITY function (no expansion) + defpath=':' where CPython has '/bin:/usr/bin'.

## Cause (named in the findings file)
posixpath is NOT in the importer's `wholesale` vendored list (importer.rs:3975-4012), so every namesake not on `VENDORED_WINS` keeps the NATIVE marker - expandvars has no native arm (identity) and defpath stays ':'. Fix shape: add a posixpath-scoped VENDORED_WINS band (expandvars + defpath) or flip the wholesale predicate for posixpath - the vendored body already runs clean under this engine.
