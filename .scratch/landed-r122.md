# R122 landed - the infix-@ operator-slot face: x @ x computes
oracle-exact through numpy's own matmul delegation; blas_fpe_check
PASSES on the all-faces posture (2026-12-30, main @ 3af1261a1)

Landed 3af1261a1 (cherry-picked aab8c82ca, linear on e5204b799,
fmt-clean, gh650 15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: THE COMPUTE GAP NAMED AND FELLED
THE CENSUS (164 walked TPMETHOD-ROW registrations, first-hand): numpy's
ndarray tp_methods carries ZERO matmul rows - CPython 3.14 routes
ndarray @ via tp_as_number->nb_matrix_multiply (array_matrix_multiply,
matrix.c), a SLOT fn, so the R112 tp_methods-row face declined by
construction and the :878 TypeError answered. The R115/R116 compute path
past _ufunc_generic_vectorcall was already proven; only the operator
entry was missing.

THE FACE (APX_CE_R122_MATMUL, default-OFF, interp.rs +53): infix a @ b
with either operand a numpy.ndarray UserInstance resolves numpy's OWN
matmul ufunc token (sys_modules_get + attr_get, no synthesis) and
re-enters call_value - the exact CPython slot->ufunc delegation into the
R113-proven PyUFuncObject compute path.

A/B: OFF = stock TypeError bytes; ON = x @ x -> REAL ndarray shape (2,2)
sum 8.0 [0][0] 2.0, 20x20-ones sum 8000.0 - oracle-exact; **10/10
consecutive clean fenced all-faces-ON probes**.

## Probe ADVANCED (first time past :878)
With R122 ON the stock-venv import gets past the :878 infix-@ wall: 3/20
full NUMPY-OK imports (control 0/20, 19/20 signal both sides - the
signal band is pre-existing, .so hashes identical). New walls named with
bytes: (a) pointer-auth kill at _multiarray_umath+0xe26b0 + the
+0xede8c small-address deref (the numerictypes/_type_aliases deep-import
band); (b) AttributeError 'type object I has no attribute type' at
_type_aliases.py:41 (the scalar-type token attr face); (c) STALE PIN
strdtype:315 - its probe prints NUMPY-OK now, needs the mechanical
superset amendment; (d) unchanged R121b walls: keepdims NoneType, prod
0.0, astype dtype-operand decode.

Battery: all-faces+R122 serialized - addtype 10/0, npband 10/0, r55
10/0, r56 12/0, r58 11/0 (dtypes 17==17), r59 11/0, r50+r53 flake-class
hits, numpyexec green isolated; strdtype pin3 red = the stale pin.
Gates stay OFF (honesty rule - not stable NUMPY-OK; no full #600 chain
table).
