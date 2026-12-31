# R101 landed - the multi-conversion va_list render bug FIXED
(oracle-exact rule string); the float +0x60 row named runtime-only
(2026-12-29, main @ a36209c60)

Landed a36209c60 (cherry-picked f1db5afc5, linear, fmt-clean, push
verified). Verified: default posture rc=0 named-wall (unchanged).

## The round's headline: a REAL shim bug found via isolation-repro
THE RENDER ROOT CAUSE (isolation-repro proven, /tmp/r101_vatest.c):
darwin/arm64 passes va_list BY VALUE into helpers - the R73
apx_fmt_walk->apx_fmt_one shape advanced a throwaway COPY, so every
conversion of a multi-conversion format read vararg #1
(<foreign>/<foreign>/<str-bad> = from-descr thrice). Single-conversion
formats never exposed it. THE FIX: the whole walk in ONE frame
(apx_fmt_walk consumes every conversion inline; apx_fmt_one removed;
R73b semantics verbatim).

A/B (same tree, same posture, both fenced): PREFIX = 'according to the
rule <str-bad>'; FIXED = "according to the rule 'safe'" - ORACLE-EXACT
bytes (the oracle renders the identical quoted literal).

## The census (also first-hand)
FLOAT-family dt_slots+0x60 = 0 IN THE FILE; numpy fills it at runtime
via InitializeCasts @0xe9a60 (runtime registration-mirror class);
post-R99 our float32 row carries object_to_any_cast (WRONG-FAMILY,
cast=false). Also named the InitOperators PyArray_Pack crash posture
(pc=0x50000c0000000, blr [ds+0x0]) when APX_CE_R81_DESCRTOKEN is off -
keep R81_DESCRTOKEN in every all-faces-ON run (documented posture
rule).

## Named stop + R102 priced
numpy/_sanity_check:822 x.dot(x) still raises rc=1: 'Cannot cast array
data from <foreign> to <foreign> according to the rule 'safe'' (zero
signal exits). Remaining: (1) the descr-identity repr face (CPython
renders %R on a descr as dtype('float32') via tp_repr); (2) mirror
numpy's own @0xe9a60 runtime registration for the float row (wrong-
family method swap); (3) keep R81_DESCRTOKEN until the Pack band is
fixed.

Battery 108/0 serialized; dtypes band oracle 17==17; .so stock 700142ac;
default posture byte-identical. Cleanup done (36G free). Gates stay OFF
(honesty rule).
