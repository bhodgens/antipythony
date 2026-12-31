# R104 landed - the heaptype-dot wall CLEARED; class-subscription
descriptor binding fixed (a real gh #655-family defect); the run
advances to a deterministic value wall at :822 (2026-12-29, main @
399da22ab)

Landed 399da22ab (cherry-picked 0162efc41 onto post-658/659 main,
fmt-clean, gh655 20/20 + gh650 15/0 re-verified on the merged tree,
push verified).

## The round's headline: x.dot RESOLVES and array_dot COMPUTES
TWO faces landed:
(1) CLASS-SUBSCRIPTION DESCRIPTOR BINDING (methods.rs, the gh #655
arm): a class-body __class_getitem__ = classmethod(GenericAlias) row
is a Descriptor object; the subscription face called the descriptor
OBJECT raw -> 'object' object is not callable. Fixed per descr_kind:
classmethod -> bind cls as the first arg (the CPython
_PyObject_LookupSpecial contract), staticmethod -> plain call. C[int]
and Sequence[int] now byte-identical to oracle 3.14.7. This UNMASKED
the dot wall (a fresh-tree probe had been stopping EARLIER at
numpy/_typing/_shape.py:8).
(2) WALK-SHELL SLOTS-BRIDGE RE-ARM (state.rs, APX_CE_R104_SLOTSBRIDGE,
default-OFF): the init-time +0x10/+0x18 dt_slots bridge declined when
numpy_walk_shells ran BEFORE PyInit wrapped the float32 static (the
OnceLock served the half-wired shell forever). Re-run the SAME bridge
at the tpmethod-call boundary - probe-before-STORE, never clobber,
numpy's OWN slot words. A/B: OFF = pc=0 3/3 (CommonDType blr); ON 3/3 -
[r71] METHOD-CALL name=dot handled=true, MatrixProduct2 executes
end-to-end, the dot COMPUTES and returns.

## NEW named stop + R105 priced
Deterministic VALUE wall: 'Cannot cast array data from <foreign> to
<foreign> according to the rule safe' (3/3, rc=1, zero signal exits) -
the MatrixProduct2 input-cast decline. R105 priced: census the exact
cast decline at the MatrixProduct2 seam (never a type_num seed - DNR).

## New do-not-co-arm hazards recorded
+R102_DESCRREPR(+R82_RESULTFLAGS) rc=139 GC-drop crash; +R76_METAFACE
moves the wall earlier (InitOperators tag-blr); +R78_TYPEOBJ dies at
_type_aliases (DNR-05 family); the R93-verbatim stack minus
R81_DESCRTOKEN breaks numpy site discovery.

Battery 108/0 serialized; default posture byte-identical 3/3; .so
stock 700142ac; fmt clean. Gates stay OFF (honesty rule).
