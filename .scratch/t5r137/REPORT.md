# T5 R137 report — work log (fix/t5-r137)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r137 from origin/main @ eb8ea07e3 (R136 tip, fetched first). Branch fix/t5-r137.
- CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r137 (fresh). /Volumes/tmp 55G free at start.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7).
- STATUS: COMPLETE. Commit b11c6d2f5 on fix/t5-r137 (on top of the recovered flip conversion ceaf29b5d). Nothing to main.

## SECTION 1 — THE STALE-FINITE-F64 RESIDUAL: THE 500-RUN SHADOW CENSUS
Arm: `[r137] SHADOW` in r134_tiny_plaus_decode's V2 (tight) answer path,
census-only, default-OFF (APX_CE_R137_SHADOCEN, answers UNCHANGED — the arm
observes, never decides). After every V2 accept, the neighbor words (+0x18/
+0x20, the legacy sig positions, fault-free probed) are checked for a
COMPETING finite f64 != the answered value — exactly the case a stale finite
neighbor would make the loose posture mis-answer, and the only observable
proxy for "a stale finite sits where the payload would move".

CENSUS (500 fenced stock-env runs, APX_CE_R137_SHADOCEN=1,
.shadow_state.json / shadow_drive.log):
- runs 500, exact-clean 497, rc_bad 3, shadow disagreements 103.
- ALL 103 disagreements are the KNOWN class: competing words at +0x20 are
  stale small-int digits (0x2/0x6/0xe) and ASCII tails ('numpy.li',
  'Support', 'thgardin', '_make_kek') decoding as denormal/magnitude f64 —
  the R136 census bytes, still live in the neighbor positions.
- ZERO disagreements at +0x18; ZERO observations of a stale finite at
  +0x10 itself (the payload position): in every decode the +0x10 word was
  the answer numpy copied.
- The 3 non-clean runs are the PRE-EXISTING numpy-import AttributeError
  band ("type object '=' has no attribute 'type'", 13 lines missing,
  rc=1) — REPRODUCED 1/30 on the untouched control binary (ceaf29b5d
  exact, /Volumes/tmp/aptarget/t5r137ctl) — NOT the stale-finite class,
  NOT introduced by R137.

VERDICT (honest): the residual as stated — "a stale FINITE f64 at +0x10
while the true payload moved" — was never observed in 500 runs (~15,000+
V2 decodes; the ~30 decodes/run x 500). The competing-finite population is
LIVE but lives ONLY in the neighbor positions, which V2 never answers.
The residual is CLOSED as theoretical-only at current arena behavior,
renamed honestly: the +0x10 word is always numpy's own copy in every
observed decode; the standing SHADOW arm remains as the monitor (if a
stale-finite-at-payload ever appears, SHADOW-DISAGREE names it with bytes).

## SECTION 2 — MULREDUCE/PROD_M: THE NO-INITIAL IDENTITY WALL, DRIVEN
CENSUS DELTA (first-hand, live traces): np.multiply.reduce(x) bare crosses
the R120 UFUNCCALL seam ([r120] UFUNC-MARKER-CALL name=reduce flags=0x82
nargs=1) and answers 0.0 — the mission's "verify numpy's own no-initial
reduce answers 24.0 through the seam" premise FAILS: the seam carries the
same dead getinit path (dt_slots +0x48 = 0x0, the R130 census), so the
delegation WITHOUT an identity is oracle-WRONG by construction. The
explicit-initial path (INITDELEG+KWPASS, PyArray_Pack @1c6a28 — a REAL
numpy seed path) stays the only oracle-exact seed route.

FIX (APX_CE_R137_MULDELEG, default-OFF on the branch tree, =0 opts out;
DNR-21: the staged value IS numpy's own identity — the R126 decode of the
LIVE PyUFuncObject's tag @+0x1c / identity_value @+0xd0, probe-before-deref
inside):
1. UFUNC-SEAM ARM (interp.rs, the numpy.ufunc. marker-call face): a BARE
   reduce call (exactly 1 positional arg, ZERO kwargs — the
   np.<ufunc>.reduce(x) shape) stages initial=<identity> through the
   proven R131 KWPASS bridge. Identity Int (Zero/One) -> Float(i); None
   identity (minimum/maximum — seed-independent) stages NOTHING. The
   7-positional-arg inner umr_* calls and every kwarg call are
   shape-guarded OUT (staging initial against a positional collides:
   "argument for reduce() given by name and position" — named and
   excluded; that collision was caught and fixed WITHIN this round's A/B).
2. METHOD-SEAM ARM (the numpy.method. face, the INITDELEG shape): x.prod()
   / x.sum() with no args and no kwargs delegate to numpy's own
   <ufunc>.reduce(recv, initial=<identity>) — the ufunc token resolved
   from numpy's own module ns, its real PyUFuncObject block from the
   token name, the identity the R126 decode.

A/B (fresh binary, stock env + ANTIPTYHONY_PATH only, fenced):
- MULDELEG=1: MULREDUCE 24.0, PROD_M 24.0, and ALL prior ops stay
  oracle-exact (SUM_M 10.0 MIN_M 1.0 MAX_M 4.0 MEAN_M 2.5 DOT_M 11.0
  KEEPDIMS ndarray (1,) PRODINIT1 24.0 SUMINIT2 12.0 MININIT0 0.0
  MAXINIT9 9.0, RC=0).
- MULDELEG=0: the R136 wall reproduces EXACTLY (MULREDUCE 0.0 PROD_M 0.0,
  every other op unchanged).
- TRIPLE: absent == all-1 answers IDENTICAL (address-normalized).
- Also control-verified against ceaf29b5d exact (pre-R137): MULREDUCE/
  PROD_M 0.0 there, everything else exact — the delta is only the fix.

## SECTION 3 — THE REFRESHED FLIP VERIFICATION TABLE (for the owner)
Branch tree = ceaf29b5d (the 10-gate default-ON conversion) + b11c6d2f5
(the R137 fix, default-OFF; flip posture = + APX_CE_R137_MULDELEG=1 or
flip the gate with the 11-gate set).
Binary: /Volumes/tmp/aptarget/t5r137/release/antipythony (mtime Dec 31
15:22, source = b11c6d2f5; the 14:30 build of the same source ran the
census + first streak).

| Gate | Result |
|---|---|
| Streak (honesty rule) | 14-consecutive-clean fenced zero-env stock runs (first batch) re-verified 12/12 on the final binary; op set EXTENDED with MULREDUCE 24.0 + PROD_M 24.0; ZERO garbage in ANY op in both batches (.scratch/t5r137/streak.json) |
| A/B triple | absent == all-1 IDENTICAL; =0 shows the exact R136 wall (MULREDUCE 0.0 PROD_M 0.0) |
| 10 T5 suites SERIALIZED | addtype 10/10, npband 10/10, numpyexec 11/11, r50_slotwrap 11/11, r53_scalarmethod 11/11, r55_cpudispatch 10/10, r56_unionsub 12/12, r58_issubtype 11/11, r59_rewire 11/11, strdtype 11/11 = 108/0, SUITE-BATTERY-FAIL=0, zero signal exits (/tmp/t5r137_suites.log) |
| dtypes band | product DTYPES-REGISTERED 17 == oracle 17 |
| Stock NUMPY-OK | 2.4.3 rc=0 (probe_dtypes, zero APX_CE_*) |
| numpy .so sha | 700142acddf37729... pre+post unchanged |
| fmt | cargo fmt --all --check clean |

CLAIMED OP SET (oracle 3.14.7, all exact on every clean run):
MULREDUCE 24.0 (NEW), PROD_M 24.0 (NEW), SUM_M 10.0, MIN_M 1.0, MAX_M 4.0,
MEAN_M 2.5, DOT_M 11.0, KEEPDIMS ndarray (1,), PRODINIT1 24.0, SUMINIT2
12.0, MININIT0 0.0, MAXINIT9 9.0.

FLIP SUBSTANCE NOTE: the extended set is clean on the branch tree with the
stock streak AND the 500-run census showing the only remaining non-clean
band is the pre-existing numpy-import AttributeError (present on the
untouched control too, ~1-6% per-run, orthogonal to the compute gates).
The posture decision remains the OWNER's: main stays default-OFF; the
conversion + the R137 fix live on fix/t5-r137 only (do-not-reland ledger
respected).

## SECTION 4 — COMMITS (fix/t5-r137 only; nothing to main)
1. ceaf29b5d — the R135 flip conversion recovered (cherry-pick of
   cbe901515 from the R136 transcript; the flip-evaluation base).
2. b11c6d2f5 — THE R137 FIX: the shadow-census arm + the MULDELEG arms
   (fmt-clean, ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag).

## SECTION 5 — NEXT ROUND (R138 entry)
1. The numpy-import AttributeError band ("type object '=' has no attribute
   'type'" in _type_aliases.py:41) is now the ONLY observed non-clean band
   (~0.6-3% per run) — pre-existing, orthogonal to compute, and the flip's
   last observable dirt. A census of that band would complete the picture.
2. int-band tiny scalars route through the same guard (the R136 entry) —
   unchanged, not in the claimed band.
3. MININIT0/MAXINIT9 with where=/out= kwargs bands untouched (excluded by
   the shape guard).
