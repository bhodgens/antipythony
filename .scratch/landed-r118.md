# R118 landed - the ufunc->_loops resolver walk named (NOT the
out-operands band); the ob_item array + tp_flags type-mirror fixes;
np.matmul(x,x) COMPLETES; the ctor->instance crossing priced R119
(2026-12-29, main @ 394f92957)

Landed 394f92957 (cherry-picked dfff39997, linear, fmt-clean, gh650
15/0 + gh655 20/20 re-verified, push verified).

## The round's headline: the R117 wall REFRAMED + np.matmul COMPLETES
THE R117 WALL REFRAMED WITH BYTES: pc=so+0x1c2bec is NOT the
out-operands band - it is the ufunc->_loops resolver walk
(promote_and_get_info_and_ufuncimpl): [ufunc+0xd8]=_dispatch_cache
GetItem (MISS), [ufunc+0xe0]=_loops, PySequence_Size=19 registered
loops, then PySequence_Fast_GET_ITEM's RAW INLINE ob_item[i] read with
the [ob_type+0xab] flag-byte bit1 picking list-inline vs tuple-+0x20
arms. THE NULL ITEM was our own 0x40-byte minted list block read
out-of-bounds through the old ob_item@0x18 SELF-POINTER marker. The
out=None crossing proven BENIGN (Py_CLEARs op_dtypes[i]>=nin).

## THE FIXES (registration-mirror class, our own mints only)
(a) THE OB_ITEM ARRAY FIX: the list BLOCK mint carries the real
PyListObject invariant (ob_item@0x18 = a real C-contiguous slot array,
allocated@0x20, kept in lockstep by append/replace/SetItem/Insert via
list_block_sync_slots with realloc growth); (b) THE TP_FLAGS
TYPE-MIRROR: the PyList/PyTuple/PyDict/PyUnicode layout cells carry the
live-probed real 3.14.7 tp_flags words (numpy classifies list-vs-tuple
by the flag byte at [ob_type+0xab] bit1 and was walking our list AS A
TUPLE - the intermediate face x25=0x26 far=0x46 named live).

A/B: pre = RC=139 0x1c2bec deterministic (5/5) -> intermediate
face-named -> post = np.matmul(x,x) COMPLETES RC=0 8/8 armed + 5/5
final; numpy's own promotion + loop-selection runs to completion
(np.add/np.sqrt now return numpy's own byte-exact TypeErrors).

## NEW named wall + R119 priced
The ndarray CONSTRUCTOR->INSTANCE crossing: np.ones/np.empty/np.zeros/
np.array return the ndarray CLASS TOKEN on the Python-visible face
(type(x).__name__=='type', x.shape AttributeError), so matmul walks a
class operand and returns the class token; np.dot returns a 3-tuple of
class tokens. Frontier named: np.dtype('i8') and np.float64(1.0) DO
return real instances - the gap is ndarray-instance-shaped blocks only.
R119: the R71 instance-token mint face fires for _ArrayMethod tokens
but the ndarray ctor result never reaches it (classified as class
earlier).

## FLAKE FLAG DISCHARGED as pre-existing with base A/B
pristine a9753ce9f 30x = 1 SIGSEGV vs R118 30x = 1 SIGSEGV, same
allocator-garbage signature (the documented R76-era class); rate
unchanged.

Battery: full-green capacity 108/0 (two sweeps each hit ONE ~3%
pre-existing allocator-garbage flake; all suites green isolated); stock
.so 700142ac; fmt clean. Gates stay OFF (honesty rule).
