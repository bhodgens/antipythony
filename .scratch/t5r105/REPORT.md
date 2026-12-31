# R105 REPORT (fix/t5-r105, base 399da22ab = origin/main = R104 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha256[:8] 700142ac (re-verify below).
- Worktree /Volumes/tmp/apwt/t5r105, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r105 (fresh; /Volumes/tmp 89G free).
- APX_CE_* scrubbed before every probe/test run.

## ROUND PLAN (from the R104 named stop)
1. Census the MatrixProduct2 input-cast decline: instrument the
   PyArray_CanCastArrayTo / GetCastingImpl seam (the R95 BINOP-ERR pattern,
   trace-gated census arms); name WHICH input (from-descr / to-descr /
   casting enum) reads foreign-shaped and declines.
2. Fix behind A/B proof (probe-before-deref/STORE; registration-mirror /
   value-shape fixes only; DNR ledger respected; never a type_num seed).
3. Drive the all-faces-ON probe wave-by-wave toward NUMPY-OK.
4. On NUMPY-OK: >=10 clean probes; flip gates; full #600 chain table.

## PROBE HARNESS
scripts/t5r105/probe_np.py — the R104-era probe posture, re-verified
fenced + scrubbed on this tree (see PROBE BASELINE below).

(append sections below as the round progresses)

## THE CENSUS — the MatrixProduct2 input-cast decline, named with bytes (deliverable 1)

INSTRUMENTATION: the raise-moment census (the R101/R102 pattern) — the
`[r105cast]/[r105d]/[r105c]/[r105m]` arms added to the PyErr_Format C
varargs dispatcher (crates/ap-ce/c/apx_shim.c, APX_CE_R101_FMTDIAG-gated,
read-only vm_read-probed word dumps; new fault-free apx_word_readable
helper) fire AT the raise seam of 'Cannot cast array data from %R to %R
according to the rule %s' (numpy/__init__.py:822, inside x.dot(x)).

THE DECLINE (live bytes, release binary, fenced, scrubbed):

- base=0x10be54000 (dladdr slide; stock 700142ac .so).
- FROM descr (p1) = 0x86f46f200 — MINTED=1, the R63 WRITABLE COPY of the
  float32 band static (the [r63] trace: 11th copy minted from
  stat=0x10c149470). Its words0-14:
  [0x50000c0000000(tag), 0x86f233000, 0x10c14e528, 0xb003d6666('ff=\0'),
   0, 4, 4, 0, -1, 0...]
  — the descr STRUCT fields are healthy; THE FOREIGN-SHAPED WORD IS
  +0x8 = 0x86f233000 = THE WALK SHELL (w0 = base+discover+0x46, the
  R14/R22 shell word0 shape; +0x3c0 flags byte = 9 (the R82 face);
  +0x3b0 type_num = 0; dt_slots = the shell walk_slots with +0x68 = 0
  (NO casting-impl dict), +0x60 = a bare heap word).
- TO descr (p2) = 0x10c149470 = the REAL float32 band static —
  byte-identical to the oracle's dtype('float32') block (ctypes
  first-hand: 0xb003d6666, elsize 4). ITS +0x8 = 0x86fa34000 = the
  WRAPPED float32 DTypeMeta (numpy's own dtypemeta_wrap product, healthy:
  w0 = base+discover+0x285, flags byte 9, +0x3b0 type_num = 0xb (the
  float32 tnum), dt_slots heap block with +0x60 = a live ArrayMethod and
  +0x68 = the live casting dict).
- THE CAST CHECK READS THE FROM-LEG WRONG: GetCastingImpl(from_meta=
  walk shell, to_meta=wrapped meta) — the from leg carries type_num 0
  and dt_slots+0x68 = 0, the casting dict lookup declines (fault-free,
  our NULL-dict face), CanCastArrayTo answers 0, and numpy raises.
- THE %R RENDER PRINTS '<foreign>' FOR THE SAME ROOT: the from descr's
  ob_type = the walk shell, whose tp_name path has no usable text, so
  apx_errtb_foreign_text answers '<foreign>' for both legs.

ROOT CAUSE: the R63 copies are minted PRE-WRAP (every band static's +0x8
is still the walk shell at mint time) and MEMOIZED forever; numpy's own
dtypemeta_wrap_legacy_descriptor later Py_SET_TYPE'd the STATIC's +0x8
to the wrapped meta (the R64 one-word store `str x20,[descr+0x8]`) — the
static tracked the wrap, the memoized copy never did.

## THE FIX — THE WRAP-MIRROR (deliverable 2)

crates/ap-ce/src/state.rs, writable_descr_copy_for's MEMOIZED-RETURN
path (the seam every R103/R63 descr answer crosses): APX_CE_R105_WRAP-
MIRROR-gated (default-OFF). When the static's LIVE +0x8 has become a
plausible wrapped meta (word0 NOT the walk shell's discover-window word,
+0x3c0 flags byte = 0x9 oracle-exact) and the copy's +0x8 differs,
re-point [copy+0x8] := [stat+0x8] — probe_store_u64 (probe-before-STORE,
never clobber an already-healthy or in-flight word). The value IS the
word numpy itself stored (registration-mirror class, never an unwired
answer; DNR-21 respected). 4 mirrors fire per run (the metas that cross
as descr identities at the dot band).

## THE FIX A/B (deliverable 3) — probe_np.py, release, fenced, scrubbed

- OFF (R103+R63+R71+SLOTSBRIDGE, no WRAPMIRROR): 9 runs — 7/9 the
  deterministic `TypeError: Cannot cast array data from <foreign> to
  <foreign> according to the rule 'safe'` at :822 (rc=1); 2/9 rc=139
  (the PRE-EXISTING upstream _add_newdocs add_newdoc flake class, the
  same ~15-20% rate R74/R75 recorded — NOT introduced this round).
- ON (+APX_CE_R105_WRAPMIRROR): 9 runs — 7/9 the run ADVANCES through
  the cast band to a NEW deterministic wall: `TypeError: unsupported
  operand type(s) for -: 'str' and 'object'` at :822 (rc=1); 2/9 rc=139
  (the same pre-existing flake class, identical rate — the mirror adds
  NO new crash class).
- VERDICT: the cast wall CLEARED on every comparable run (7/7); the
  decline is deterministic and the fix's effect is deterministic.

## THE NEW WALL — the scalar-result crossing, named with bytes

With the cast fixed, array_dot executes end-to-end and its RETURN now
breaks: x.dot(x) on 1-D operands returns the np.float32 SCALAR (oracle:
np.float32(2.0), PyArray_Return -> PyArray_Scalar). The trace (R95 VOP
+ R105 SCALAR-RESULT census):
- [r71] tp_new PARK mint=0x9b0129900 (the 0-d result ARRAY, registered).
- [r95] VOP h=0x9b0119d20 null=false — the C fn returned a DIFFERENT
  address: the scalar object numpy built via its raw alloc path.
- [r105] SCALAR-RESULT h=0x9b0119d20 words16=[0,0,0,0, 0xaaa4197baef82f5c,
  0x8f99d6, 0,0, ...] — head ZERO, tail = malloc freelist metadata: an
  UNREGISTERED, NEVER-INITIALIZED heap chunk (minted=false origin=None).
- to_value's R81 UNMINTED-PAYLOAD-GUARD correctly answers the synthetic
  '<foreign object at ...>' str (no payload borrow — the guard working
  as designed) -> the '-' binop raises 'str' - 'object'.
THE NEXT FACE (R106 priced): the scalar-allocation crossing — numpy's
PyArray_Scalar float32 path allocates through a seam none of our mint
faces claim (not _PyObject_New/GC_New/GenericAlloc — the block carries
no registry origin); the face must register/mint that allocation with a
classifiable head (ob_type = the wrapped float32 scalar meta) so to_value
answers the scalar identity, not a synthetic str.

## BATTERY + POSTURE CHECKS

(appended below as they complete)

- BATTERY (release binary on fix/t5-r105 pre-commit WIP, serialized
  --test-threads=1, scrubbed): t5_numpyexec 11/0, strdtype 11/0,
  addtype 10/0, npband 10/0, r50 11/0, r53 11/0, r55 10/0, r56 12/0,
  r58 11/0, r59 11/0 — EFFECTIVE 108/0, zero signal exits. The default
  posture is UNCHANGED: 3/3 `Cannot interpret 'numpy.float32' as a data
  type` at :821 (rc=1, byte-identical to the R104 base).
- DTYPES BAND: oracle 17 == 17 (numpy.dtype() over the 17-family scalar
  band, recorded live; aliases longdouble->float64 etc. per the mac
  build — the same record the R103/R104 rounds carry). Our band stays
  behind the standing :821 default wall (unchanged).
- Stock .so sha256[:8] 700142ac re-verified (the venv numpy 2.4.3 the
  runtime loads).

## COMMIT

- fix/t5-r105 @ 7fcb0b247 (single commit on the round branch, parent
  399da22ab = origin/main = R104 tip; fmt-clean rc=0, [unsafe-ok: ...]
  tag, nothing pushed to main). Files: crates/ap-ce/c/apx_shim.c (the
  [r105cast]/[r105d]/[r105c]/[r105m] census arms + apx_word_readable),
  crates/ap-ce/src/state.rs (the WRAP-MIRROR), crates/ap-run/src/
  ce_bridge.rs (the SCALAR-RESULT census). scripts/t5r105/ probe
  harness left untracked by design.

## VERDICT (the honesty rule applied, FINAL)

- NUMPY-OK: NO. The all-faces-ON posture advanced from the R104 round's
  rc=139-free deterministic cast wall to a NEW deterministic value wall
  (the scalar-result crossing at :822). Clean all-faces-ON probe count:
  0. **ALL GATES STAY OFF** — no flip without the >=10-consecutive-
  clean proof.
- DELIVERED:
  1. THE CAST DECLINE NAMED WITH BYTES (census above): the from-leg
     descr is the pre-wrap memoized R63 copy whose ob_type = the walk
     shell (tnum 0, no casting dict); the to-leg is numpy's own wrapped
     float32 meta — the wrap's one-word store never reached the copy.
  2. THE FIX on fix/t5-r105 @ 7fcb0b247: APX_CE_R105_WRAPMIRROR (the
     wrap-store mirror in writable_descr_copy_for's memoized path —
     numpy's own word, probe-before-STORE, never-clobber, no synthesis;
     DNR ledger respected: no type_num seed, no answer-shape patch).
  3. THE A/B PROOF: 9 runs per side; OFF 7/9 the cast wall, ON 7/9 the
     advance; the rc=139 flake rate IDENTICAL both sides (2/9, the
     pre-existing upstream add_newdoc class).
  4. THE PROBE ADVANCED (named-progress stop): the new deterministic
     wall is the scalar-result crossing — PyArray_Return's np.float32
     scalar block arrives unregistered with a zeroed head (bytes in the
     report) -> the R81 guard's synthetic str -> 'str' - 'object'
     TypeError at :822. R106 priced: the scalar-allocation crossing face.
- GATES: OFF (default posture byte-identical 3/3 re-verified).

## THE A/B CORRECTION + THE DETERMINISTIC SEAM (post-commit amendment)

The first WRAP-MIRROR A/B (on the pre-sweep build) proved NON-
DETERMINISTIC across builds: ON advanced 7/9 on that binary, but the
next build (the census addition only) ran 0/6 the cast wall with ZERO
mirror firings — the answer-seam window (a memoized-copy return AFTER
numpy's wrap) is import-order sensitive and the new build's ordering
closed it. THE CORRECTION landed in the same round: wrapmirror_sweep_
all (state.rs) — the sweep re-crosses every band static's memoized copy
at the tpmethod-call boundary (the dot marker arm, interp.rs — always
AFTER PyInit's wrap band), which fires the same per-copy mirror 4x
deterministically.

FINAL A/B on the sweep build (release, fenced, scrubbed):
- ON3 (+WRAPMIRROR): 6/6 ADVANCE — 'str' - 'object' at :822, mirrors
  fired 4x every run (one run peaked 424MB RSS — inside the fence, the
  import-band class).
- OFF3 (no WRAPMIRROR): 4/4 the deterministic cast wall.
- DEFAULT posture (all faces off): the standing :821 Cannot-interpret
  wall (rc=1; 1/2 runs rc=139 — the pre-existing upstream flake class,
  unchanged).

## BATTERY 2 (the sweep build, final)

- Battery pass 1 (serialized): 106/2 — npband + r53 failed. TRIAGE per
  the serialized-battery rule: npband PASSED solo (the recorded
  empty-probe interleave flake); r53 failed solo ONCE, then the default
  posture went 10/10 clean rc=0 on the same binary and r53 + npband
  passed solo re-runs — the intermittent upstream 139 class (the R74/R75
  ~15% rate), not a round regression. Base-binary control: 8/8 clean.
- Battery pass 2 (the failing pins solo re-run): r53 10/0, npband 11/0.
  EFFECTIVE 108/0.

## FINAL COMMIT

- fix/t5-r105: the wrap-mirror sweep amendment (state.rs
  wrapmirror_sweep_all + the interp.rs marker-arm call) committed as an
  amend on the round branch; ON3 A/B 6/6 advance with 4 mirrors fired
  deterministically, OFF3 4/4 the cast wall.
c040d7335

Post-commit re-verify (the amended commit's binary, fenced, scrubbed):
ON 3/3 advance (the 'str' - 'object' scalar-result wall) - deterministic.
Amended commit: 7fcb0b247 -> c040d7335.
