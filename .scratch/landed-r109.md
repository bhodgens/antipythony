# R109 landed - the CE bridge kwargs drop named; the generalized
wrap-mirror landed; int-band fill/compute now oracle-exact (2026-12-29,
main @ 8668ad88e)

Landed 8668ad88e (cherry-picked 4d1599247, linear, fmt-clean, gh650
15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: THE CE MODULE-FN BRIDGE DROPS KWARGS
THE DECLINE ROOT NAMED WITH BYTES: every dtype=-arg array's descr
carried THE FLOAT64 identity ('f','d','=', tn=12, es=8 for
i64/i32/f64/f32/i8/u8/i16 ALIKE) because np.empty(2, dtype=X) reached
numpy's C empty as nargs=1 kwnames=NULL - the CE module-fn bridge
dropped kwargs. ones() worked only because numeric.py passes (shape,
dtype, order) positionally. dtype=None defaults through the walk-shell
default_descr arm to DescrFromType(12)=float64. The R108 float-creation
SIGSEGV did not reproduce (superseded by the kwargs face).

## THE FIXES (both default-OFF)
(1) APX_CE_R109_KWARGS: the CPython vectorcall contract at the
FASTCALL|KEYWORDS module-fn arm (kw values after positionals, kwnames =
a real CPython-layout tuple block of name strings, nargsf = positional
count; the offset flag PROVEN harmful - garbage-far crash) + the
stale-kwargs guard (clear-after-call).
(2) APX_CE_R109_MIRROR: the GENERALIZED WRAP-MIRROR - R105's body
uncapped: every answered R63 copy re-checks the static's live
wrapped-meta word; fresh-mint seam + full-band sweep at numpy module-fn
seams; gate widened for mid-band metas.

A/B (census door, deterministic): ON = empty(2,dtype=i64).fill(7).dot
== 98 ORACLE-EXACT with the array descr carrying the int64 identity,
numpy's own band doing ALL the work ([r108] FILL silent); per-family
i64/i32/i8/u8/i16 all DOT 2 oracle-exact; OFF = byte-identical to the
R108 wall.

## Named walls + R110 priced
NUMPY-OK: NO - 0 clean stock all-faces-ON probes; gates stay OFF. R110
walls named with bytes: (1) the float-band GDTF no-op -
empty(dtype=f64)/ones(f32) still dot 0.0 while the identical int flow
computes (the copies' casting-impl tables walk_slots+0x60/+0x68 unwired
for float families); (2) the minted ndarray token has no subscript
surface (a[0] -> 'numpy.ndarray' object is not subscriptable) blocking
per-element A/B.

Battery 108/0 clean serialized (r58 incl. dtypes_band_holds 17==17);
default posture :821 wall unchanged; .so stock; fmt clean. Cleanup done.
