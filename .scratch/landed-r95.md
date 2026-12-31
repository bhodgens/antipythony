# R95 landed - the dot-result crossing RE-ATTRIBUTED; the R72-era framing
refuted; the real wall named (2026-12-28, main @ 0c2e4496b)

Landed 0c2e4496b (cherry-picked 58af412db, linear, fmt-clean, push
verified). Verified: default posture rc=0 named-wall (unchanged).

## The round's headline: the priced face REFUTED live, the real loss
point named with bytes
The R95-priced result-round-trip theory is REFUTED live:
APX_CE_R95_RESULTBLOCK never fires (zero RESULT-BLOCK lines, face
OFF/ON rc-identical), and the dot RESULT mint ([r71] tp_new PARK)
NEVER crosses to_value because array_dot answers NULL BEFORE converting
the result.

THE REAL LOSS POINT ([r95] BINOP-ERR census, new trace-gated faces in
np_number_binop/number_binop): PyNumber_Multiply(a=NoneType,
b=NoneType) - the _Py_NoneStruct singleton band multiplied INSIDE
array_dot; the TypeError rides take_instance_raise out of value_of_pub's
is_null arm. to_value answering None for Py_None is CPython-correct -
not the defect. RE-ATTRIBUTION: the R72-era result-round-trip framing
is wrong for the current binary.

## The actual wall (two sub-defects, R96 priced)
(1) numpy's OBJECT-dtype dot dispatch: MatrixProduct2 resolves the
OBJECT descr for float32 x float32 on our image (the scalar-family
type-resolution band - same family as the default posture's
Cannot-interpret wall and the R82 heap-minted RESULT descr census
note). (2) the object cast temp's elements are Py_None (the
object-cast write path / ArrFuncs +0x110 setitem side - R94 wired only
+0x118 getitem).

## Landed (all env-gated default-OFF, diagnostics only)
APX_CE_R95_RESULTBLOCK (refuted, kept as negative-evidence),
APX_CE_R95_TRACE TV census, BINOP-ERR operand censuses, VOP census,
from_value mint-park fallthrough (never fired - receiver round-trip
healthy).

Battery 108/0 effective (3 one-run transients green on 2/2 re-runs,
zero signal exits); default posture 3/3 scrubbed; .so stock 700142ac;
dtypes band oracle 17==17. NUMPY-OK: NO - gates stay OFF (honesty
rule). Cleanup done (58G free).

Note: the leaf's run ended in a model-output repetition loop AFTER the
commit, gates, and report were complete - the orchestrator verified the
branch state first-hand and landed the verified commit.
