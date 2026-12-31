# R111 landed - the Pack-band zero writer named; IsSubtype corrected +
the PyFloat block mint; fill().dot() now oracle-exact on f32/f64
(2026-12-29, main @ 13197e8d6)

Landed 13197e8d6 (cherry-picked 175c0ecf8, linear, fmt-clean, gh650
15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the zero writer named to two stacked defects
THE CENSUS (APX_CE_R111_PACKCENSUS + otool disasm of stock 700142ac):
the receiver descrs' meta dt_slots are LIVE and family-correct
(_LONG_setitem/_DOUBLE_setitem mapped first-hand) - the decline is NOT
a missing slot word. THE ZERO WRITER, two halves:
(1) PyType_IsSubtype(our float cell, PyDoubleArrType) answered
    WRONG-TRUE (the layout cells' tp_base face + the generic foreign
    base-chain walk) -> the fast arm read the PayloadSlot RwLock state
    word (0 bits = 0.0) as ob_fval;
(2) with the slow path armed, PyNumber_Float SUCCEEDED but returned a
    plain mint whose +0x10 is the lock word - the slow path still
    stored 0.0.
Int band works because IsSubtype(int_cell, PyLongArrType) is FALSE =>
the PyNumber_Long arm (correct payload).

## THE FIXES (both default-OFF)
- APX_CE_R111_CELLNOTGENERIC: in PyType_IsSubtype, when a is one of our
  layout cells and b is an in-image numpy ArrType-family static, answer
  0 by pure address identity (CPython-faithful: builtin types are not
  numpy scalar subclasses).
- APX_CE_R111_FLOATBLOCK: mint_pyfloat_layout_block - a CPython-layout
  PyFloatObject block with ob_fval@0x10 = the f64 bits, payload
  CeObject co-allocated, registry + to_value arm; PyNumber_Float's
  success answer re-minted as the block.

A/B deterministic 3x: OFF = F-DOT 0.0/F0 0.0 (the R110 wall);
ON = empty(2,f64).fill(7.0).dot == 98.0, f[0] == 7.0,
empty(2,f32).fill(7.0).dot == 98.0, fill(3.5).dot == 24.5 - ALL
ORACLE-EXACT; E-DOT 98/E0 7 unchanged; zero signal exits.

## Remaining walls named + R112 priced
NUMPY-OK NOT reached (honesty rule: 0 clean stock all-faces-ON probes;
gates stay OFF). REMAINING WALLS NAMED WITH BYTES:
(1) the copyto/ones band: copyto's scalar assign goes through the
    GDTF/casting-impl transfer loop, NOT setitem - no PyNumber_Float
    crossing, so the setitem-band fix cannot reach it (the :830 seat);
(2) np.full raises KeyError b'NPY_PROMOTION_STATE' (numpy's
    _global_promotion_state static unwired);
(3) creation-band-wide float decline: arange(2,f64).dot == 0.0;
(4) the advancing-posture intermittent flake persists (hazard bisect:
    each face alone and paired clean - not a deterministic new-face
    author).
R112 PRICED: the copyto/GDTF transfer band + NPY_PROMOTION_STATE +
creation-band float writes.

Battery 108/0 clean serialized; dtypes band 17==17 stands; stock .so
700142ac; fmt clean. Cleanup done.
