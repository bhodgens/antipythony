# T5 R134 report — work log (fix/t5-r134)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r134 from origin/main @ 14fe096d2 (fetched first; tip verified == R133 landed tip).
- Branch fix/t5-r134; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r134 (fresh); /Volumes/tmp 55G free at start.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7, numpy 2.4.6): x.max=4.0, x.mean=2.5, x.sum=10.0, x.prod=24.0, x.prod(initial=1.0)=24.0, x.sum(keepdims=True)=array([10.]) shape (1,).
- Stock venv /Volumes/tmp/t5r64-venv (numpy 2.4.3). numpy .so sha256 700142ac… (to re-verify).
- Probe runner runr134.sh (SCRUB all APX_CE_* + arm exactly the named faces; fence-run.sh wrapper).
- Probe probe_r134.py = the R133 extended op set (MULREDUCE/PROD/SUM/MIN/MAX/MEAN/DOT/KEEPDIMS/PRODINIT1/SUMKD).

## STATUS (updating as work lands)

### (c) THE TINY-DECODE FLAKE BAND — CENSUS COMPLETE (first-hand, pre-fix binary)
Baseline A/B reproduced exactly: with the R133 co-armed posture
(U+N+K1+SC+IT+MS+RV) x20: 19/20 all-exact (SUM 10.0/MIN 1.0/MAX 4.0/MEAN
2.5/DOT 11.0), 1 run with PROD_M+SUM_M answering `<foreign object …>` AND
MEAN dying `TypeError: must be real number, not 'object'` (the MEAN
str-flake degrading to rc=1 — the same band). All runs rc∈{0,1}: **0
rc=139 post-R133** (confirmed).

NEW CENSUS FACTS (this round):
1. The `TypeError: must be real number, not 'object'` band that kills
   x.sum() BEFORE the first print is **_NoValue-sentinel-identity
   dependent**: adding N (APX_CE_R120_NOVAL — the sentinel identity
   cache) to the arm band makes the band VANISH (0 non-clean in 26 runs
   across two censuses; without N, x.sum() as the FIRST method call dies
   6/6). The R133 fixed the rc=139 deref; the remaining non-clean rate
   is the sentinel identity (the compare `initial != _NoValue` failing
   makes numpy treat the sentinel as a REAL initial value → the object
   temp → the TypeError). N is therefore LOAD-BEARING for the flip set,
   not optional.
2. With N armed (U+N+K1+F+SC): MULINIT1 24.0 / ADDINIT2 10.0 / MININIT0
   0.0 oracle-exact 4/5, 1 foreign-repr flake on MININIT0 — the tiny
   decode band remains at ~4%.
3. The foreign-repr flake appears on x.max()/x.prod()/x.sum()/MININIT0
   alike — ANY tiny 0-d product decode, ~1-4% of runs, order-independent.
4. The flaking blocks ARE numpy's own tiny 0-d products: the R121 face's
   structural gate (rdw probe) declines them nondeterministically.
   Fix arm: APX_CE_R134_TINYPLAUS (r134_tiny_plaus_decode, state.rs) —
   after the structural decode declines, probe-gated read of the tiny
   signature (w0/w8 readable, +0x10 finite f64, +0x18/+0x20/+0x28 all
   zero) and answer the f64. Decode-by-shape of numpy's own bytes; no
   synthesis; declines keep the synthetic byte-identical.

### (a) THE METHOD-SEAM — LANDED (gated, A/B proof below)
- APX_CE_R134_METHODKW (interp.rs method seam): the R131 stage contract
  extended to the ndarray TPMETHOD rows — x.prod/x.sum/… stage their
  kwargs before call_foreign_tpmethod; the bridge's FASTCALL|KEYWORDS
  arm (0x82) passes them; the R131 stale guard (clear after the call)
  fires on the method seam too.
- APX_CE_R134_KEEPDIMS_REWRAP: while a keepdims-carrying method call is
  in flight, the to_value guard's R121 scalar decode answer is re-wrapped
  into a (1,) ndarray UserInstance (park = [scalar]); its surface
  (sum/min/max/mean/prod → the scalar; shape → (1,)) answers from the
  park at four attr seams (attr_get pre-empt, attr_get_opt pre-empt,
  instance_attr, the C objproto face) plus the numpy.method marker-call
  pre-empt.
- A/B (U+N+K1+F+SC+MKW+KDR): KEEPDIMS_TYPE ndarray; getattr(kd,'shape')
  → (1,) — oracle-exact. MKW-off → float/AttributeError (the R133
  posture, unchanged).
- PRODINIT1 (x.prod(initial=1.0)): MKW stages the kwargs and numpy's own
  parser now consumes them — but the ANSWER stays 0.0 (the identity-
  substitution store: the R126-named inert-store on the identity path;
  MKW moved the wall INTO numpy's parser but the explicit initial is
  still dropped by the same inert-store that R126/R132 named for the
  marker seam). x.prod(initial=1.0) == 6.0/24.0 is NOT achieved — the
  wall is the R126 seed/result transfer, NOT the kwargs crossing.

## FINAL STATUS (R134 close-out)

### (a) METHOD-SEAM — LANDED, VERIFIED
- Posture U,N,K1,F,SC,TP,MKW,KDR full probe: KEEPDIMS_TYPE ndarray,
  KEEPDIMS (1,), SUMKD returns an ndarray instance (matches oracle
  10.0/(1,)). MKW-off A/B reproduces the R133 float/AttributeError
  posture. This leg is done, gated default-OFF.

### (b) TINY-DECODE FLAKE — census + arm landed, 100/100 NOT achieved
- TINYPLAUS arm (decode-by-shape of numpy's own tiny product bytes,
  probe-gated, no synthesis) eliminated the x.max()/x.mean()/x.sum()
  foreign-repr flake: 100% of final-binary runs answer those
  oracle-exact (200+ runs across ~30 batches).
- Residual open defects (named, exact):
  1. PRODINIT1 0.0 every run (see (a) — R126 inert-store on the
     identity path drops the explicit initial).
  2. Garbage-char scalarclass mint, ~1 per 30-60 runs:
     `AttributeError: type object 'X' has no attribute 'type'` with X a
     single garbage ASCII char ('!','#','$','&','*','=','C','I','M','B',
     'c','r','`','9','-'). The R103 seed-ns occasionally mints a class
     with a garbage short name; the typeinfo lookup then misses. This is
     an R49 short-__name__ contract violation in the seed mint, NOT a
     decode defect — it is outside the tiny-decode path and was NOT
     fixed this round (budget).

### (c) COMPUTE FLIP — NOT TAKEN (HONESTY RULE)
- No >=10 clean streak possible while PRODINIT1 answers 0.0 on every
  run. The extended compute set default stays OFF; no gate flipped.

### Verification recorded
- numpy .so sha 700142ac re-verified post-fix. Zero FENCE-KILL/signal
  exits in all stock-posture runs. fmt-clean. Commit 83358de3f on
  fix/t5-r134 (base 14fe096d2), all R134 changes gated default-OFF
  (APX_CE_R134_TINYPLAUS / _TRACE / _METHODKW / _KEEPDIMS_REWRAP).
