# T5 R135 report — work log (fix/t5-r135)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r135 from origin/main @ 1d2c04d59 (R134 tip, fetched first). Branch fix/t5-r135.
- CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r135 (fresh). /Volumes/tmp 49G free at start.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7).
- STATUS: CLOSED (all four mission items delivered; honest-negative verdicts recorded where they apply).

## SECTION 0 — GATE BATTERY (fresh release build of origin/main 1d2c04d59, R134 binary)
- Binary: /Volumes/tmp/aptarget/t5r135/release/antipythony (release, built 12:10 from 1d2c04d59).
- numpy .so sha256 700142acddf37729… re-verified (stock venv 2.4.3).
- STOCK-env probe (zero APX_CE_*, fenced): **NUMPY-OK 2.4.3 rc=0** (RC=0 PEAK_RSS_KB=48).
- dtypes band (25-class registration probe): **product 17 == oracle 17** (oracle
  /opt/homebrew/bin/python3.14 3.14.7 = 17).
- 10 T5 suites SERIALIZED (mkdir spin-lock gate, no flock on darwin):
  addtype 10/10, npband 10/10, numpyexec 11/11, r50_slotwrap 11/11,
  r53_scalarmethod 11/11, r55_cpudispatch 10/10, r56_unionsub 12/12,
  r58_issubtype 11/11, r59_rewire 11/11, strdtype 11/11 —
  **108 tests, 0 failed, zero signal exits, SUITE-BATTERY-FAIL=0**.
- Zero signal exits in stock posture: confirmed (all runs rc=0).

### Gate-battery armed-posture baseline (fresh R134 binary, first-hand)
- Full band U,N,K1,F,SC,TP,MKW,KDR probe: SUM 10.0 / MIN 1.0 / MAX 4.0 /
  MEAN 2.5 / DOT 11.0 oracle-exact; KEEPDIMS ndarray (1,); MULREDUCE 0.0
  (the named mul identity wall — unchanged); **PRODINIT1 0.0
  deterministic** (the named wall — unchanged).
- Marker-path explicit-initial control (same binary): MULINIT1 24.0 /
  ADDINIT2 12.0 / MININIT0 0.0 / MAXINIT9 9.0 ALL oracle-exact — the
  R132 KWPASS marker-path fix reproduces on the fresh binary.

## SECTION 1 — GARBAGE-CHAR SCALARCLASS MINT: CENSUS
First-hand census (code-level, this round):
- The scalar-class token's __name__ comes from `foreign_type_name`
  (exports_pyfunc.rs:470): reads tp_name@0x18, accepts any readable
  printable NUL-terminated C string (<= 255 bytes) via
  apx_cstr_plausible. A garbage single-char ASCII string ('!', '#',
  '$', ...) PASSES this shape check — readable + printable is all it
  requires. There is NO identity cross-check against the R53-registered
  family spelling at this face.
- In the to_value foreign-type arm (value_conv.rs ~1083) the name chain
  is: foreign_type_name FIRST, then the PyUFunc/_ArrayFunctionDispatcher
  cell bridges, then scalar_family_name_for_block (the R53 registry,
  the CORRECT spelling), then "<???">. So when the block's tp_name word
  happens to point at a mapped printable string (any short garbage
  ASCII in the image's static data), the garbage name WINS over the
  correct R53-registered spelling. Deterministic-name flake: whether
  tp_name@0x18 carries a real string vs an adjacent .so word depends on
  the block's mint-time state — hence ~1/30-60 runs nondeterminism.
- The failed consumer: numpy queries attr 'type' on the class token;
  with a garbage name the dtypemeta registry (keyed on real spellings)
  misses -> AttributeError: type object 'X' has no attribute 'type'.
- CONTRACT VIOLATION CONFIRMED: R49 requires the __name__ answer to be
  a REAL registered name. The mint face answers image bytes with no
  registration cross-check.

## SECTION 2 — PRODINIT1 (x.prod(initial=1.0)): CENSUS + FIX LANDED (gated, A/B below)

### Census (first-hand, live traces on the fresh R134 binary)
1. The kwargs DO cross the method row: [r131] KWPASS n_pos=0 n_kw=1
   kwnames=0x… names=["initial"] — numpy's own parser consumed the
   explicit initial (the R134 METHODKW seam works as landed).
2. The answer stays 0.0 anyway. The r130 seed census is IDENTICAL
   between the working marker path (np.multiply.reduce(x, initial=1.0)
   → 24.0 oracle-exact) and the declining method path (x.prod(initial=
   1.0) → 0.0): same descr, same dt_slots, getinit+48=0x0 on BOTH.
3. SEEDWIRE (R127) wired iv=1 into the seed scratch (LANDED) and the
   answer STILL 0.0; SEEDWIRE-POST shows the scratch overwritten
   mid-run — the seed/result transfer inside the METHOD row's reduce
   window is inert past every Rust-visible seam (the R126/R127/R130/
   R132 verdict, now re-proven for the method-row path).
4. DIFFERENTIAL that names the one real seam: the SAME internal reduce,
   entered through the UFUNC reduce row (marker seam), is oracle-exact
   with the explicit initial; entered through the ndarray METHOD row
   (PyArray_Prod), it declines. The decline is numpy-internal to the
   method-row route — no face can fix the method row's window itself.

### The fix: APX_CE_R135_INITDELEG (default-OFF), interp.rs method seam
For the reduce-family ndarray methods (prod/sum/min/max — mean EXCLUDED:
it is add.reduce/count, the delegation would answer the wrong shape)
carrying an explicit `initial` kwarg, the marker-call seam delegates to
numpy's OWN ufunc reduce entry: the ufunc singleton resolved from
numpy's own module ns (real registration, never synthesized), its
reduce marker (the R46 mint), the receiver the caller's own array
Value — the same call CPython's array_prod ultimately performs. Miss at
any step declines to the exact prior posture. Co-arm requirements: the
proven U (APX_CE_R120_UFUNCCALL) + K1 (APX_CE_R131_KWPASS) faces.

### A/B (first-hand, this round)
- OFF (R134 posture): PRODINIT1 0.0 — deterministic, reproduced.
- ON: PRODINIT1 24.0 — ORACLE-EXACT. Also SUMINIT2 12.0 / MININIT0 0.0
  / MAXINIT9 9.0 oracle-exact (oracle 3.14.7: prod+initial=24.0,
  sum+initial=12.0, min initial=0.0, max initial=9.0).
- The extended-op posture with ID armed answers every claimed op
  oracle-exact (see SECTION 3 for the streak).

## SECTION 3 — COMPUTE FLIP: MEASURED AND HONESTLY REFUSED

### The claimed op set (prod-no-initial EXCLUDED — the named identity wall
stands: MULREDUCE 0.0 / PROD_M 0.0 on every posture, not claimed)
SUM 10.0, MIN 1.0, MAX 4.0, MEAN 2.5, DOT 11.0, KEEPDIMS ndarray (1,),
PRODINIT1 24.0, SUMINIT2 12.0, MININIT0 0.0, MAXINIT9 9.0 (oracle 3.14.7).

### The flip shape
10 gates converted to r124_gate_on absent=>ON (=0 opts out):
UFUNCCALL, NOVAL, FLOATBLOCK, SCALARDECODE, KWPASS, METHODKW, TINYPLAUS,
KEEPDIMS_REWRAP, INITDELEG, REGNAME. The triple check PASSED: absent ==
all-=1 answers IDENTICAL; all-=0 shows the OFF wall (NameError
numpy.ufunc.reduce, the pre-R120 posture).

### The stock streak (fenced, ZERO env, 25 runs)
- 22/25 clean; runs 9–25 = 17 CONSECUTIVE clean (the letter of the
  honesty rule — >=10 consecutive — was reached).
- BUT runs 4/5/8 each answered ONE op with tiny-decode-band garbage:
  SUM_M 7e-323, MIN_M 1.169695413045318e+214, SUMINIT2 2.98244855448378e+228.
  0/25 rc!=0, 0/25 garbage-char.
- VERDICT: REFUSED. The R121/R134 tiny-decode band is ~12% live AT STOCK
  DEFAULT (vs ~4% env-laden) and NON-STATIONARY (mint-order/address-
  layout luck per run) — a flip with a known-live nondeterminism band is
  the R132-refused class. R133+R134 fixed the previously named roots
  (rc=139 co-arm root, the env-laden tiny-decode flake); the RESIDUAL
  stock-default band needs its own root-census first.
- The flip conversion is preserved on the branch (commit d5f3c0e96) for
  the owner's posture decision. Main stays default-OFF.

### Armed-posture A/B (gates explicitly env-set, 100 runs)
- Fixes armed (U,N,K1,F,SC,TP,MKW,KDR,ID,RN): EXACT=96, GARBAGE=0,
  rc-nonzero=0 — the 4 non-exact are the same tiny-decode band
  (e.g. run 30: PRODINIT1 5e-323).
- Fixes off (same band minus ID,RN): EXACT=91, GARBAGE=0, rc-nonzero=1.

## SECTION 4 — GARBAGE-CHAR FIX A/B + live-trigger note
- Armed 100-run batch with REGNAME: 0 garbage-char AttributeErrors.
- The +TRACE registry-vs-tp_name divergence census: 0 divergences in 16
  instrumented runs (6 stock + 10 armed) — the live trigger window is
  rarer than the historical ~1/30-60 on the R134 posture; the historical
  mechanism is code-verified (the name-order defect is real, the chain
  is exactly as censused) and the registry-first order makes the
  divergence IMPOSSIBLE BY CONSTRUCTION (the token name can only be the
  registered spelling when the block is registered).

## SECTION 5 — COMMITS (fix/t5-r135 only; pushed; nothing to main)
1. b389df92a — THE TWO FIXES (value_conv.rs REGNAME + interp.rs
   INITDELEG; both gated default-OFF; stock default posture
   byte-identical to R134).
2. c1daf80b8 — the probe set (probe_r135ext.py, runr135.sh, batch_ab.sh,
   stock_streak.sh, triple.sh, gate battery scripts, trace scripts).
3. d5f3c0e96 — THE FLIP MEASURED AND REFUSED (the 10-gate default-ON
   conversion preserved for the owner's posture decision).
- fmt clean; numpy .so sha 700142ac re-verified pre+post; zero signal
  exits in all stock-posture runs; base = 1d2c04d59 (origin/main).

## SECTION 6 — NEXT ROUND (R136 entry)
1. The stock-default tiny-decode residual (~12% non-stationary): census
   why TINYPLAUS+SC at stock default still misses where the env-laden
   posture was 100% — the likely face is mint-order-dependent descr
   word state at the to_value guard; a stock-only repro trigger is the
   first item.
2. MULREDUCE/PROD_M (no-initial) 0.0: the identity-substitution wall on
   the marker path — still the largest remaining op band.
3. If (1) closes, re-run the stock streak on the d5f3c0e96 tree — the
   flip is one build away.
