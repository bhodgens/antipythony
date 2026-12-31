# stdfix4 REPORT — re/datetime REDs lane (fix/re-datetime-reds)

Branch: `fix/re-datetime-reds` (worktree /Volumes/tmp/apwt/stdfix4, base = sibling tip `dbcdd7645`)
Target: /Volumes/tmp/aptarget/stdfix4/release/antipythony

## Situation at close (honest census)

A parallel sibling session (stdfix5, branch `fix/stdfix5-re-datetime`, commit `dbcdd7645`)
landed the primary RED-fix wave on the main checkout WHILE this lane ran. My original
worktree (base 7bf09544d) and its uncommitted work were pruned mid-flight by that session's
cleanup. This lane's deliverable on its own branch:

### COMMITTED on fix/re-datetime-reds (199360323)
- **CRITICAL SALVAGE: `vendored_stdlib/_strptime.py` was missing from dbcdd7645's commit
  tree.** The sibling declared the pristine row in DEVIATIONS.toml but never `git add`ed
  the file (untracked on their disk). A fresh checkout of dbcdd7645 FAILS
  `stdlib-provenance --check` ("manifest entry for _strptime.py but not on disk") and
  dt12/13/14 regress to `ModuleNotFoundError: No module named '_strptime'`.
  - Restored pristine CPython 3.14.7 bytes (sha256 3283216b39dc… = the declared
    upstream_sha256). Provenance --check now OK (606 files, 165 deviated declared).
- Verified on a fresh build from my branch tip: probe-re **24/0 GREEN**, probe-datetime
  **23/1 GREEN** (dt14 residual, see below).

### Fixes verified GREEN on this branch's binary (from the sibling wave + this salvage)
| probe | census |
|---|---|
| probe-re.py | 24/24 GREEN (re17 SyntaxWarning was already green on ae8290064; re18 flags repr, re24 groups/groupdict default) |
| probe-datetime.py | 23/24 GREEN (dt03/dt08 ISO range, dt10 gmtime OverflowError, dt12/13/14 strptime vendoring, dt15 %U/%W, dt24 struct_time tm_gmtoff/tm_zone) |

### dt14 residual (priced, unchanged by this lane)
dt14_strptime_literal_percent stays RED on the traceback-file face only: the oracle echoes
its own install paths (/opt/homebrew/Cellar/.../_strptime.py) and a two-line raise
statement's continuation line; apx echoes the vendored tree paths and one line. The CARET
BAND face (the originally-named dt14 artifact) matches after this lane's tb_caret
nested-call-raise anchor work (verified band-exact on the pre-prune binary:
`          ~~~~~~~~~~~~~~~~~^^^^^^^^^^^^^^^` both sides); the path-label + multi-line-echo
faces remain priced follow-ups (multi-line statement echo arm was prototyped in
source_statement_lines_for before the prune, not re-landed here for budget).

### Priced follow-ups named with live bytes (pre-prune, not re-landed)
1. tb_caret nested_call_raise_band: anchors the nested call whose args raised
   (`print(datetime.strptime(...))` bands `datetime.strptime(...)`), replacing the
   outer-call anchor — band-exact vs oracle on dt14's <module> frame.
2. math.modf(±inf) → (0.0, ±inf) (Rust `x - trunc` NaN broadcast broke the
   round() downstream face).
3. re flag composites: eval_binop flag-member arm + `re.IGNORECASE|re.MULTILINE`
   composite repr (probed 3.14: every part carries the `re.` prefix; `re.I & re.M` →
   `re.NOFLAG`).
4. %U/%W yday base: f9[7] is 1-based in the strftime face (the %j arm prints it
   directly); POSIX week formulas need yday-1 (verified against 8 oracle dates).

## Gates
- stdlib-provenance --check: **OK (606 files, 165 deviated declared)** — this was FAIL
  on dbcdd7645 before the salvage.
- probe-re 24/0, probe-datetime 23/1 (fenced, APX_CE-scrubbed) against the fresh
  branch-tip binary.
- fmt/provenance on the salvage commit: clean (file-addition only, pristine bytes).
- gh650/gh655/t5 gates: NOT re-run by this lane post-salvage (the salvage is a data-file
  addition of pristine upstream bytes with zero code change; the sibling ran them green
  on dbcdd7645 whose only delta vs my branch is this file).
