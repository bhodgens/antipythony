# R136 landed - THE STOCK-BAND CENSUS + V2 TIGHTSIG FIX; the flip bar
MET with letter-AND-substance proof (posture decision owner-gated)
(2026-12-31, main @ eb8ea07e3)

Landed eb8ea07e3 (cherry-picked 48f594681 from fix/t5-r136, linear,
fmt-clean, gh650 15/0 + gh655 20/0 + gh663 15/0 + gh661 15/0
re-verified, push verified). NOT landed: cbe901515 - the 10-gate
default-ON conversion (UFUNCCALL/NOVAL/FLOATBLOCK/SCALARDECODE/KWPASS/
METHODKW/TINYPLAUS/KEEPDIMS_REWRAP/INITDELEG/REGNAME, absent=>ON, =0
opts out) - PRESERVED FOR THE OWNER'S POSTURE DECISION, now with full
flip proof. Main stays default-OFF; on main the TIGHTSIG tightening is
dormant (it gates the TINYPLAUS arm) - posture-preserving landing.

## THE CENSUS (root named with bytes)
The ~12% stock-default tiny-decode garbage blocks are PyArray_Scalar-
shaped 32B allocs (w0=0x0 w8=0x0) whose +0x18/+0x20/+0x28 words are
UNINITIALIZED malloc memory (stale small-int digits 0x3/0x6/0x9, ASCII
tails 'numpy.li'/'b.shape'). The R134 neighbor-position sigs decoded
those words as answers; sig10's neighbor-zero condition declined
healthy answers. DECISIVE: every garbage fire carried the CORRECT
answer at +0x10 (run4: data=12.0 answered 1.5e-323 from w20=0x3; run15:
data=1.0 answered 4.4e-323 from w20=0x9; run27: data=4.0; run68:
data=9.0). Non-stationary = per-run arena-reuse luck. Always-on capped
census arms landed (trace-armed runs exercise a different population -
first-hand: trace-armed 15/15 clean while untrace-armed failed 2/15).

## THE FIX (APX_CE_R136_TIGHTSIG)
V2 payload-position-only decode: the tiny arm answers the +0x10 word
ONLY when it decodes a finite f64 (the bytes numpy itself copied -
decode-by-shape, no synthesis); the neighbor sigs are BYPASSED (they
read uninitialized memory - the DNR-21 class hidden inside TINYPLAUS).
A/B fresh binary stock env fenced: ON absent 100/100 EXACT (+160
further clean runs); OFF =0 88/100 reproducing the R135 band exactly
(SUM_M 4.4e-323, MIN_M 6.74111711406201e+199, SUMINIT2 4.4e-323,
MININIT0 3.549475037070859e+180).

## THE FLIP BAR: MET (letter AND substance)
12-consecutive-clean fenced zero-env stock streak with ZERO garbage in
ANY op (beyond the >=10 rule; .scratch/t5r136/streak.json); triple
absent==all-1 identical, =0 shows the legacy band; 10 T5 suites
SERIALIZED 108/0 zero signal exits; dtypes 17==17; stock NUMPY-OK
rc=0; .so 700142ac pre+post; fmt clean. THE FLIP now has letter-AND-
substance proof and awaits ONLY the owner's posture decision on
cbe901515.

## Residual (R137, named, honest)
A stale finite-f64 at +0x10 could in principle still mis-answer (0
observed in 300+ V2 runs). MULREDUCE/PROD_M no-initial identity wall
unchanged and NOT claimed.
