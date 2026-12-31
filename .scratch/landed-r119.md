# R119 landed - the ctor->instance crossing fixed: np.ones((2,2)) returns
a REAL ndarray instance (x.shape -> (2,2)); the first computed values on
the Python-visible face (2026-12-30, main @ 20c0c33c4)

Landed 20c0c33c4 (cherry-picked 538c8844d, linear, fmt-clean, gh650
15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: REAL ndarray instances on the Python face
THE CROSSING NAMED (live trace): the ndarray ctor result reaches to_value
as a minted heaptype block ([r71] tp_new PARK from pytype_type_tp_new,
the PyArray_NewFromDescr_int tp_alloc route) and the R71 HEAPTYPE-CLASS
bridge answers it a UserClass 'numpy.ndarray' -> type(x)=='type'. The
working _ArrayMethod route differs ONLY in registration: its alloc face
calls note_heaptype_instance; the ndarray ctor mints never did.

## SEVEN faces (all gated APX_CE_R119_INSTANCE, default-OFF), each A/B'd
(a) instance-registration of ndarray-shaped ctor mints (exports_typelayout);
(b) ndarray-scoped instance-token mint in to_value (value_conv) - the
    unscoped cut hijacked the ufunc singleton mints and killed the numpy
    import at _methods.py:18; named + repaired mid-round;
(c) headless-instance getset fetch + setattr park (classes.rs - the
    wrong-arm first cut broke the stdlib import; named + relocated);
(d) UserInstance round-trip in from_value (state.rs - the matmul operand
    rode a fresh opaque block, nd=0);
(e) builtins_modules marker re-park; (f) marker-call zero-arg slice guard;
(g) call_foreign_getset_get - numpy's own tp_getset getter called with
    (self, closure).

A/B HEADLINE: pre = class tokens + '<class __main__.numpy.ndarray>' ->
post = REAL instances: np.matmul(x,x) returns an ndarray with
m.shape==(2,2), x.shape==(2,2) - numpy's own getter bytes, the FIRST
computed values on the Python-visible face.

## Named open walls (R120 priced)
(a) m.sum(): numpy's tp_methods sum row executes end-to-end but the value
decode routes the inner add.reduce through the ufunc-instance marker
'numpy.ufunc.reduce' whose CALL route is unwired (NameError) - the
R46/R113 ufunc band; (b) m[0][0]: 2-D row-index decode declines by
design (1-D shape-gated) - the row-view mint band; (c) iteration
('ndarray' object is not iterable).

Battery: 9/10 suites green serialized, full-green capacity 108/0; the
one r59 flake classified PRE-EXISTING via base A/B rate match (R119 4/70
~5.7% vs base 2/40 = 5%, the R76-era allocator-garbage class). dtypes
band 17==17. Gates stay OFF (honesty rule). Cleanup done.
