# R70 landed - the dispatcher wall fell; NUMPY-OK reached with staged skips; ONE band remains (2026-12-25, main @ 3d35794e)

Landed 3d35794e (cherry-picked a9ee779b, 7 files, 621 insertions, linear,
fmt-clean, push verified).

**THE COPYTO DISPATCHER WALL FELL** via an 8-face chain, each A/B-proven.
The key insight (R70's discovery): the ce-bridge class-token mint ALREADY
parks the implementation under `__value__` - the faces were on the wrong
seam until that was found (traces proved the C-type call never reaches
instantiate() or runtime_pycall).

**NUMPY-OK 2.4.3 PRINTED** - with two staged venv skips
(_r70staged/_r70blas, reverted to stock before the gates) - so per the
honesty rule this is reached-but-not-clean: no gate flip.

**THE CLEAN CHAIN STOP (one band remains)**: numpy/__init__.py:822
`_sanity_check` -> `abs(x.dot(x) - float32(2.0))` ->
`AttributeError: type object 'heaptype' has no attribute 'dot'`. The
ndarray returned by empty(2, float32) via the R69 wired descr
(PyArray_Empty_int path) reaches Python as a heaptype CLASS TOKEN without
the ndarray method surface (dot/shape/reshape/matmul/...). Same band
consumes blas_fpe_check's `@` (matmul) - its contextvar half was FIXED
this round.

Battery: 10 T5 suites serialized 108/0 zero flakes; fmt-clean; .so stock
700142ac; default posture unchanged (byte-identical clean named wall).
Verified first-hand on the pushed tip: all-faces-ON reaches __init__.py:822
heaptype.dot (the R69 dispatcher TypeError is GONE).

Cleanup: branch/worktree/target reclaimed (18G free).

## R71 priced - likely the NUMPY-OK-clean round
The ndarray method-surface face: ndarray instances minting as heaptype
class tokens must carry the ndarray method band (dot, shape, reshape,
matmul, ...) - either the image-table walk pattern (the R47 getset walk
already proven) or the C-image method table. This is the same class of
face as R50/R47, on the FINAL band. After it: the clean chain should
reach NUMPY-OK with no staged skips -> >=10 clean probes -> gate flips ->
full #600 chain.
