# R116 landed - the park-vs-shape census (the park is FAITHFUL); the
shape-tuple macro-parity fix; the shapeless-operand wall FELL (2026-12-29,
main @ ef646473b)

Landed ef646473b (cherry-picked 7aace466e, linear, fmt-clean, battery
108/0 serialized, gh650 15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the shapeless-operand wall FELL
THE PARK-VS-SHAPE ORDER NAMED WITH BYTES: the R71 park happens at MINT
TIME before numpy's C fill and is FAITHFUL (same block numpy fills). The
shapeless operands were caused UPSTREAM of the park: np.empty((2,3))'s
SHAPE TUPLE crossed from_value(Value::Tuple) as a plain CeKind::Tuple
CeObject (PayloadSlot@0x10, no ob_item) and numpy's compile-time
PyTuple_GET_SIZE/GET_ITEM macros read ob_size=0 -> numpy's own C empty
ran with nd=0 -> dims/strides NULL on the very block the park records.
(Live census: scalar np.empty(3) FILLS nd=1; ALL tuple shapes nd=0.)

THE FIX (APX_CE_R116_SHAPEWIRE, default-OFF): from_value Value::Tuple
mints the REAL CPython-layout macro-parity tuple block (the same mint
args_to_handle publishes since R60) - the tuple is the runtime's own
value, only the C-layout block is published. A/B: ON = np.empty((20,20))
nd=2 dims/strides FILLED; the VECWIRE operand census flips to
shape-correct (nd=2, descr type_num=13 kind 'f', ob_type match) and the
compute path RUNS inside numpy's _ufunc_generic_vectorcall.

## Remaining SIGSEGV named with bytes (R117 priced)
numpy's _ufunc_generic_fastcall tuple-fill loop (pc=so+0x1c8c30) walks
the ndarray block's word0 = our mint's PY_IMMORTAL_SHARED_REFCNT
0x0005_0000_C000_0000 where the ORACLE carries plain 0x1. R117 priced:
A/B minting ndarray-shaped blocks with w0=1 (oracle-exact), then re-run
the A/B toward x@x computing through blas_fpe_check.

## Also verified
Oracle-grounded ufunc-token layout (nin/nout/nargs@0x10, identity@0x1c,
functions@0x20, data@0x28, ntypes@0x30=19, name@0x38 'matmul',
types@0x40) - the token is fully filled; R81_DESCRTOKEN untouched.

Battery 108/0 serialized; .so stock; fmt clean; default posture
byte-equal stock. Gates stay OFF (honesty rule). Cleanup done.
