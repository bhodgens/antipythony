# R124 report — EARLY + APPEND (fix/t5-r124)

## ENV RECORD
- Fresh worktree /Volumes/tmp/apwt/t5r124 from origin/main @ 66eec922e (fetched first; tip verified).
- Branch fix/t5-r124; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r124 (fresh).
- df /Volumes/tmp at start: 97G free. Oracle /opt/homebrew/bin/python3.14 (3.14.7).
- Fence: fence-run.sh on EVERY run; APX_CE_* scrubbed before every probe/test run.

## STATUS (appended live)


### STALE-BINARY INVALIDATION (lesson)
Every probe through /tmp/r123p/antipythony_{ON,OFF} this round was INVALID: those
binaries embed vendored_stdlib paths under /Volumes/tmp/apwt/t5r123, and that worktree
has been deleted - their vendored execs fail silently (typing.py exec dies -> stale
native faces bind), so `import typing` failed at typing.py:2708
(defaultdict(partial) TypeError) on both postures. Reproduced on the fresh t5r124
binary: typing imports clean, defaultdict(int) works. Rule reinforced: probe binaries
must be built from a worktree that still exists; a deleted worktree poisons vendored
faces and the failure mode is a WRONG EARLIER WALL, not a crash.

### FRESH-BINARY STOCK CENSUS (first-hand, t5r124 release 1a0854ba, zero APX_CE_*)
- Full stock-venv import: RC=0, stops at `TypeError: Cannot interpret 'numpy.float32'
  as a data type` (NUMPY-PAST-CAPSULE) - the R123-named wall, now on a valid binary.
- typing OK, defaultdict OK, collections vendored augment OK under stock env.

### BISECT (wave 1, first-hand A/B, fresh t5r124 binary, sanity.py probe)
- STOCK none-ON: TypeError 'Cannot interpret numpy.float32' at numpy/__init__.py:821
  _sanity_check ones(2, dtype=float32) via numeric.py:232. RC=0 (probe catches).
- All-faces (31 vars) ON: NUMPY-OK (import passes; DTYPES 33 via dir() count).
- HALF-A/B split: HALF-A (R103,R63,R71,R104,R105,R106,R107,R81,R108,R109K,R109M,R110,
  R111CN,R111FB,R111PM,R85) passes the float32 wall to a LATER wall (sanity RuntimeError);
  HALF-B all fail at the float32 wall. The dtype-interpretation faces live in HALF-A.
- A1 first-8 {R103,R63,R71,R104,R105,R106,R107,R81} alone: past float32 wall (sanity
  RuntimeError). A2 last-8: still float32 wall.
- Singles R63/R71/R104/R85/R78/R82/R97 alone: all still float32 wall.
  R103 ALONE: RC=139 SIGSEGV (co-arm hazard - R103 unpaired crashes at import).
  R103+R71, R103+R104, R103+R63+R71, R103+R63+R81: RC=139 SIGSEGV (more co-arm rows).
- {R103+R63} PAIR passes the float32 wall -> NEW WALL AttributeError: type object
  'heaptype' has no attribute 'dot' (the x.dot(x) sanity line, numpy/__init__.py:823).
  Also past dtype wall: {R103+R63+R104}, {R103+R63+R105}.
- A1a quad {R103,R63,R71,R104}: further - 'Cannot cast array data from <foreign> to
  <foreign> according to the rule safe' (a later sanity line).

### THE MINIMAL 11-FACE SET (found by greedy elimination + interaction back-off,
### every member single-drop verified load-bearing)
{R103_SCALARCLASS, R63_WRITABLE_DESCR, R105_WRAPMIRROR, R106_SCALARRESULT, R108_FILL,
 R112_COPYTO, R113_UFUNCCALL, R116_SHAPEWIRE, R115_VECWIRE, R119_INSTANCE, R122_MATMUL}
- 11-set ON (stock env, fresh binary): NUMPY-OK. 21 other all-faces faces REMOVED.
- Interaction note: the 20-face bulk drop left a 12-set that FAILED; adding R105 back
  fixed it (R105 is co-load-bearing with the reduced set - in the full set it was
  individually removable, in the 12-set it is required). R121MS/R121RV dropped OK
  from the 13-set.
- Per-face A/B (single-drop wall bytes, 11-set minus X):
  - minus R103_SCALARCLASS: TypeError Cannot interpret 'numpy.float32' as a data type
    (numpy/__init__.py:821 ones(2,dtype=float32)) - THE stock wall this round names.
  - minus R63_WRITABLE_DESCR: RC=139 SIGSEGV (import crash).
  - minus R105_WRAPMIRROR: RC=139 SIGSEGV (import crash).
  - minus R106_SCALARRESULT: TypeError unsupported operand type(s) for -: 'str' and 'object'.
  - minus R108_FILL: RuntimeError fails-to-pass-simple-sanity-checks (x.dot(x) returns
    0.0 instead of np.float32(2.0) - dot value wrong => AssertionError => RuntimeError).
  - minus R112_COPYTO: RuntimeError fails-to-pass-simple-sanity-checks (same class).
  - minus R113_UFUNCCALL: TypeError 'object' object is not callable.
  - minus R116_SHAPEWIRE: ValueError matmul: Input operand 0 does not have enough
    dimensions (has 0, gufunc core signature (n?,k),(k,m?)->(n?,m?)).
  - minus R115_VECWIRE: RecursionError maximum recursion depth exceeded.
  - minus R119_INSTANCE: AttributeError type object 'heaptype' has no attribute 'dot'
    (x.dot(x) line - method lookup on the ndarray face).
  - minus R122_MATMUL: TypeError unsupported operand type(s) for @: 'object' and 'object'
    (the blas_fpe_check x@x line).
- R103 co-arm hazard rows (RC=139) recorded this round: R103 alone, R103+R71, R103+R104,
  R103+R63+R71, R103+R63+R81, 11-set minus R63, 11-set minus R105.
- Stock-env census extras: numpy.blas_fpe_check (x@x under errstate) needs R122_MATMUL;
  numpy's hugepage/_mac_os checks pass on this host. The stripped-numpy-copy census
  (/tmp/r124np) shows x.sum() answers 5.3e-315 garbage in some reduced postures -
  compute-band depth beyond the sanity gate is NOT claimed fixed.
### STOCK-ENV PROBE STREAK (the honesty bar) - see next append

### THE GATE FLIP (default-ON, code) - landed on fix/t5-r124
- New module crates/ap-ce/src/chain_gates.rs: `r124_gate_on(var)` - absence => ON,
  explicit `=0` => OFF (opt-out kept for A/B); other values => ON. 24 gate sites across
  ap-ce (r103_scalarclass.rs, state.rs, value_conv.rs, exports_typelayout.rs) and ap-run
  (classes.rs, interp.rs, builtins_modules.rs, methods.rs) switched from
  var_os().is_some()/is_none() to the helper (16 sites found in the first pass + 8 more
  found by a second full grep - the first pass used head-truncated greps and MISSED 8
  R63/R119 sites; lesson recorded).
- First flip build was INERT: the helper used matches!(env::var(var), Ok(v) if v != "0")
  so ABSENCE matched Err => OFF - proved by the =1/=0 A/B (gates responded, stock didn't).
  Fixed to Err(_) => true; stock run then went NUMPY-OK.
- FLIPPED BINARY STOCK-ENV (zero APX_CE_*): NUMPY-OK + DTYPES-REGISTERED 17 (17==17 band).
- A/B on the flipped binary: all-11 =1 => NUMPY-OK; all-11 =0 => the float32 wall (both
  postures behave as the gate value says - the flip is live and linear).

### STOCK-ENV PROBE STREAK (the >=10 honesty bar) - running next

- STOCK-ENV STREAK: 12/12 consecutive clean fenced probes (fence-run.sh, zero APX_CE_*,
  binary 18:10 flip build) - the >=10 honesty bar is MET in the STOCK posture.

### COMMIT
- 42e11ca42 on fix/t5-r124 (nothing to main). numpy .so re-verified 700142ac (campaign
  copy AND stock venv identical bytes) before the chain run.
### FULL #600 CHAIN (10 suites, SERIALIZED, stock default posture - no env)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/11 |
| t5_strdtype_differential | 11/11 |
| t5_addtype_differential | 10/10 |
| t5_npband_differential | 10/10 |
| t5_r50_slotwrap_differential | 11/11 |
| t5_r53_scalarmethod_differential | 11/11 |
| t5_r55_cpudispatch_differential | 10/10 |
| t5_r56_unionsub_differential | 12/12 |
| t5_r58_issubtype_differential | 11/11 |
| t5_r59_rewire_differential | 11/11 |
ALL 10 suites GREEN (110 tests) - STOCK default posture (no env, no launcher).

### DTYPES BAND + BANNER (stock default posture, flipped binary 18:10)
- dtypes band 5/5 runs: NUMPY-OK + DTYPES-REGISTERED 17 (17==17, oracle-exact).
- Version banner: NUMPY-OK 2.4.3 (stock env).
- numpy .so re-verified after all runs: 700142ac (campaign copy AND stock venv identical).

### VERDICT (the gate-flip question, ANSWERED)
The stock-env rule PASSES with the minimal 11-face set flipped default-ON: 12/12
consecutive clean fenced STOCK-env NUMPY-OK probes + the full #600 chain 10/10 suites
GREEN (110 tests) + dtypes band 17==17, all in the STOCK default posture (no env, no
launcher). The flip is committed on fix/t5-r124 (42e11ca42); nothing to main. The
owner decision reduces to: land this flip (rebase/cherry-pick) or keep main's default-OFF.

### LESSONS (for the skill)
- A gate-flip helper whose absence-arm returns via matches!(env::var(..), Ok(v) if ..)
  is INERT for the stock posture: absence is Err, the guard never fires ON. A/B with
  explicit =1 AND =0 to prove the flip is live BEFORE trusting a stock run.
- head-truncated greps when censuring gate sites MISS sites (8 missed this round; found
  by a re-grep without head). Census gate sites with a full per-gate grep, no head.
- A probe binary built from a DELETED worktree poisons vendored faces (vendored_stdlib
  path dead => silent exec failures bind stale native faces) and produces a WRONG
  EARLIER WALL - all /tmp/r123p binary probes this round were invalidated by this.
- numpy stock walls this round, first-hand: __init__.py:821 ones(2,float32) dtype-
  interpretation wall (R103+R63 pair minimally passes it); :823 x.dot(x) (R119 instance
  face + R108 fill value); :878 blas_fpe_check x@x (R122_MATMUL); R108_FILL load-bearing
  for dot returning np.float32(2.0) (minus R108: dot returns python 0.0).
