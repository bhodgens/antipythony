# R133 landed - the KWPASS x SCALARDECODE co-arm rc=139 FIXED at its root;
0 rc=139 in ~230 co-armed runs post-fix (2026-12-30, main @ 14fe096d2)

Landed 14fe096d2 (cherry-picked d44407880 + 163359e86 + f9833b271 from
fix/t5-r133, linear, fmt-clean, gh650 15/0 + gh655 20/20 re-verified,
push verified).

## THE ROOT NAMED WITH BYTES
The rc=139 band requires the ufunc seam live (U+N armed) and is
amplified by R126-band walk volume, NOT by the decode arm itself - the
decisive cell U+N+FB answered 8/60 rc=139 with SCALARDECODE=1 AND 8/60
with SCALARDECODE=0 (identical rate). THE FAULT: the failing runs' last
face line is `[r121] SCALARDEC-GATE ... descr=0x726568` - ASCII 'her', a
foreign layout-str tail word passing the face's >=0x1000/align-8 shape
check but NOT a descr pointer. r121_scalar_from_block probe-gates every
read through rdw EXCEPT the descr-plausible branch, which read
descr+0x18/descr+0x28 with raw read_unaligned - the unmapped deref IS
the rc=139. KWPASS amplifies the RATE via walk volume (kwnames/kw-value
handles change which unminted blocks reach the to_value guard).

## THE FIX (state.rs +16/-2, inside the default-OFF SCALARDECODE face)
The two ungated descr reads routed through rdw (the face's own
fault-free probe-before-deref; a false probe declines to None instead of
dereferencing). A/B PROOF: pre-fix ~13-20% co-armed rc=139 -> post-fix 0
rc=139 in ~230 co-armed runs (60 minimal U+N+KWPASS+SC; 100 the R132
five-face flip set, 96/100 all-exact SUM 10.0/MIN 1.0/MAX 4.0/MEAN
2.5/DOT 11.0; 40 full R126 band + KWPASS). The R131 do-not-co-arm hazard
is fixed at its root - the ledger entry can retire once the compute flip
lands.

## Named walls remaining (R134 entry)
(1) the tiny-decode flake band (~4% foreign-repr decode; trace-armed
census of a flaking run's declining block then a plausibility arm,
target 100/100 all-exact); (2) the method-seam stage-gate extension
(sum/prod method rows never stage kwargs - the fix shape named with
bytes) + keepdims (1,) re-wrap; (3) then the stock-env streak -> the
compute flip.

Battery 108/0 serialized; stock NUMPY-OK rc=0; dtypes 17==17; .so
700142ac; fmt clean. Gates stay OFF (honesty rule).
