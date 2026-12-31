# R106 landed - the scalar-result crossing REGISTERED; _sanity_check now
RUNS its compare; the output-buffer fill decline priced (2026-12-29,
main @ c3dceccd1)

Landed c3dceccd1 (cherry-picked 1097d80ab onto post-658/659 main, linear,
fmt-clean, gh650 15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the scalar crossing REGISTERED
THE CENSUS: PyArray_Return -> PyArray_Scalar allocates the scalar via
the descr-typeobj +0x130 alloc slot (our seeded allocator answers a
zeroed block); the setitem copy chain then copies from the result
array's data buffer - which reads 0.0f. The block arrives at value_of_pub
unminted, head-zeroed -> the R81 UNMINTED-PAYLOAD-GUARD correctly
answered synthetic str.

THE FIX (APX_CE_R106_SCALARRESULT, default-OFF): registration at the 4
tpmethod-call return ABI arms (shape-gated: unminted/zeroed-head/
probe-readable/family-cross-checked) + payload bytes SAVED at register
time (the block dies with the result array) + to_value decodes by
numpy's own type_num + the scalar-ctor value face (float32(2.0)
answered numerically).

A/B: ON 3/3 advance past the R105 'str'-'object' TypeError - _sanity_check
now RUNS its compare; OFF 2/3 the TypeError + 1/3 the pre-existing
upstream rc=139 flake. Default posture byte-identical.

## NEW named wall + R107 priced
The MatrixProduct2 OUTPUT-BUFFER FILL DECLINE: the dot's computed 2.0f
never reaches the result buffer (setitem faithfully copies zeros), so
_sanity_check raises its own RuntimeError (abs(0.0-2.0)>=1e-5). R107
priced: the output-buffer fill face (watchpoint the buffer word,
face-bisect the compute store).

Battery 108/0 serialized clean; dtypes band oracle 17==17; stock .so
700142ac; zero signal exits; fmt clean. Gates stay OFF (honesty rule).
