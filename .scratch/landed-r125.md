# R125 landed - the compute census + the LISTWIRE/FLOATBLOCK data faces
(all default-OFF); the extended compute env reaches oracle-exact
sum/mean/max (2026-12-30, main @ 7668ec307)

Landed 7668ec307 (cherry-picked 1beb5ec34, linear, fmt-clean, gh650
15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: two root compute walls named + the data faces
STOCK minimal-11 census (all first-hand): import clean; every reduce op
(x.sum/m.sum/keepdims/prod/mean/max) NameError numpy.ufunc.reduce;
m[0][0] not-subscriptable; x.astype RC=139; argmax empty-seq; x+1
TypeError. TWO ROOT WALLS:
(1) np.array([list]) mints shape (0,)/size 0/nbytes 0 - Value::List
    crossed as payload-slot CeObject, numpy sequence macros read
    ob_size=0 (tuple input mints correctly via the R116 tuple face).
(2) float ITEM data - PyFloat_AS_DOUBLE inline reads payload-slot
    garbage.

THE FACES: R125_LISTWIRE (new, default-OFF, state.rs from_value List
arm) mints the real CPython-layout PyListObject block via the existing
mint_layout_list (the R118 ob_item invariant); R111_FLOATBLOCK (existing
face) is the float data face. EXTENDED SET {LISTWIRE+FLOATBLOCK+
R120_UFUNCCALL+R120_NOVAL+R121_METHODSELF+R121_SCALARDECODE}: x.sum 3.0,
m.sum 10.0 oracle-EXACT, ones.sum/mean/max oracle-exact.

## Named walls (R126 priced)
m.prod 0.0 (multiply reduce: identity i32@0x1c reads
PyUFunc_IdentityValue=-3 for ALL ufuncs, real value in the build-private
identity_value field - declined to synthesize; the R125_UFUNCIDENT
getter-delegation face fires numpy's own identity but is not
load-bearing + interaction hazard - gate stays OFF, recorded); keepdims
repr band; m[0][0] (row-view decline + R121_ITER interaction RC=139);
astype RC=139 dtype-operand decode.

## Verification
Stock NUMPY-OK 2.4.3 RC=0; dtypes band 17==17 3/3 stock runs; numpy .so
700142ac; full #600 chain 10/10 suites GREEN 108 tests. Gates stay OFF
(honesty rule). Cleanup done.
