# R112 landed - the copyto transfer band named; THE STOCK :830 _sanity_check
WALL FELL for the first time since R103 (2026-12-29, main @ 13828f8dc)

Landed 13828f8dc (cherry-picked d70fbafb2, linear, fmt-clean, gh650
15/0 + gh655 20/20 re-verified, battery 108/0 twice, push verified).

## The round's headline: THE STOCK :830 WALL FELL
With APX_CE_R112_COPYTO the stock-tree import PASSES _sanity_check
(ones(2,float32) fills 1.0f, dot computes 2.0f, the compare passes) and
stops at :878 blas_fpe_check x @ x - TypeError @ 'type'/'type' (the
matmul ufunc band; np.matmul token not callable - R57-class; np.dot 2-D
returns 'tuple'; AR-F arange f64 fill [descr+0x168] still 0.0 -
R113-priced with the ufunc-call band).

## The census + fixes
THE COPYTO SEAM: multiarray.copyto NEVER crosses call_ce_module_fn (the
_ArrayFunctionDispatcher C tp_call delegates C-to-C; the R108 ce_bridge
copyto arm was double-dead). The ONLY our-side crossing is the interp.rs
dispatcher-delegation seam (live census row [r112] IDISPATCH imp=copyto
args=dispatcher,ndarray,int). THE FIX (APX_CE_R112_COPYTO default-OFF):
r112_copyto_fill at that seam - scalar form rides the R108 economy;
ndarray form is dtype-aware per-element value conversion (the raw-bit
copy A/B-caught in-round: 0x1 bits stored as a 5e-324 subnormal).

The R111 KeyError NPY_PROMOTION_STATE DISPROVED as a wall: the chained
secondary frame of numpy/_core/__init__.py:17 env __contains__ miss;
os.environ.get answers 'weak' first-hand.

A/B: OFF = G-DOT 0.0/GD 0.0/CT-SC 0.0/CT-ARR 0.0 (the wall); ON =
G-DOT 2.0 / GD-DOT 2.0 / CT-SC0 7.0 / CT-SC-DOT 98.0 / CT-ARR-DOT 1.0 /
AR-I 1 - ALL ORACLE-EXACT.

Battery 108/0 clean serialized TWICE; dtypes band 17==17; .so stock;
default posture byte-identical; fmt clean. Gates stay OFF (honesty rule
- 0 clean stock all-faces-ON probes; NUMPY-OK NO; named-progress stop
at :878).
