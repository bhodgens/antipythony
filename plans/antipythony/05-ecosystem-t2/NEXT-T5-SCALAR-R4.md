# NEXT-T5-SCALAR round 4 — the token SIGSEGV killed; all T5 suites back to
# baseline green; the -1 OverflowError advance KEPT (this session's record)

Date: 2026-12-06. Branch fix-t5-strdtype (worktree
~/.git/worktrees/fix-t5-strdtype, CARGO_TARGET_DIR target-strd,
CARGO_BUILD_JOBS=4, one heavy lane). Base: ae9fd197 (the predecessor's
identity-packing scalar-construction arm + its regressions).

## What regressed and why (predecessor's state, confirmed first-hand)

The predecessor's token-mint face (from_value UserClass -> a Type TOKEN
block for the round-tripped numpy DType class) left three suites red:
t5_strdtype 8/3, t5_addtype 9/1, t5_numpyexec 10/1 (baselines 11/0, 10/0,
11/0), and `import numpy` SIGSEGVed rc=139 5/5-stable. First-hand LLDB
ground truth on the live image (this session, no inherited assumption):

- PyArray_Pack+100 `ldr x8,[x8]` — x8 = [x23+0x3C8] (the descr's dt_slots
  word), x23 = descr0 = 0x102593138 = a FROM_VALUE-MINTED TYPE TOKEN of
  the class (w1 = the PyType_Type cell 0x102593138-family ob_type, w3 =
  the leaked "numpy.dtypes.Int64DType" CString tail). numpy's
  default_descr path stored the token as descriptors[0]; the discover
  walk read its ZEROED PyArray_DTypeMeta tail => dt_slots NULL => blr 0.
- This call shape evades BOTH answering faces: the token is UNMINTED
  (is_minted false — runtime_pycall's DTMETA-GATE never fires on it) and
  the call enters through PyObject_Vectorcall on the token's tp_call
  slot @0x30 (the minted noop face), never through type_call/tp_new
  (heaptype_tp_new never sees it).

## The fix (two faces, both cheap; the predecessor's direction (a) token
## tp_call face — implemented and verified)

1. crates/ap-ce/src/exports_pyfunc.rs — `dtype_class_tp_call`: a
   DType-aware tp_call slot face, seeded on `mint_type_token_block_named`
   tokens ONLY when the token's class name is a REGISTERED numpy DType
   class (`dtypemeta_class_block(name).is_some()`). Arms:
   - 1 numeric arg (get_initial_from_ufunc's identity conversion):
     answers the RAW numeric value via from_value (CPython np.int64(-1)
     posture; numpy's own safe_pyint_setitem stays the OverflowError
     authority — no added range check).
   - 0 args / NULL (use_new_as_default): answers the registered
     dtypemeta block's SINGLETON descr @0x3A8 (a real, fully-wired numpy
     descr — the exact object CPython's legacy_dtype_default_new
     returns; never a runtime mint).
   - anything else: CPython-plausible TypeError + NULL (err face).
   Non-DType tokens keep the noop call face byte-exactly (every other
   chain on this slot family is verified on the noop).
2. crates/ap-ce/src/state.rs — `dtypemeta_singleton_for_class(name)` +
   the from_value UserClass arm: a REGISTERED numpy DType class answers
   ITS SINGLETON DESCR, never a token. This is the identity-economy half
   of the predecessor's direction (b): the token mint (the zeroed-tail
   block) never reaches numpy's descriptor caches at all for DType
   classes — from_value hands numpy the same real descr CPython would.
   Every NON-DType class keeps the token mint unchanged (pybind's
   gh #100/#87/95 identity economy untouched).

3. crates/ap-run/src/ce_bridge.rs — scalar_type_ctor_value answers the
   RAW from_value int for the -1/0/1 identity set BEFORE the
   mint_pylong_layout_block face (round 5): the layout-block mint is
   DEAD — its +0x18 word (the PyLongScalarObject data word numpy's setitem
   reads) carried the co-allocated CeObject pointer, so numpy's setitem
   dereferenced garbage (EXC_BAD_ACCESS at 0x50000c0000000, the second
   crash face hit AFTER fix 1+2). CPython ground truth (probed): plain
   PyLong(-1) discovery -> SIGNED Int64 -> clean setitem -> low-byte cast
   = the same 0xFF bytes; the raw mint is what CPython's pack consumes.
   The layout-mint face stays (unreached) for provenance.

## Verdict (all first-hand, release binary mtime-verified target-strd)

- SIGSEGV GONE: `import numpy` rc=139 5/5-stable => rc=0 5/5-stable,
  terminating at numpy's OWN clean ImportError boilerplate ("Importing
  the numpy C-extensions failed... Original error was: extension
  '_multiarray_umath' exec slot failed").
- REGRESSIONS CLOSED: t5_strdtype 11/0 (was 8/3), t5_addtype 10/0 (was
  9/1), t5_numpyexec 11/0 (was 10/1).
- THE -1 ADVANCE KEPT: the exec-slot chain still terminates at
  `OverflowError: Python integer -1 out of bounds for <foreign object at
  0x…>` (numpy's own UBYTE safe_pyint_setitem firing on the identity
  against the FIXED UBYTE descr — the classified identity-range-check
  wall; 3/3-stable under APX_CE_TRACE; zero "created class without
  payload", zero "Info must be a tuple", zero "int() argument must be").
- Baselines held: t5_numpy189 11/0, t5_detach 10/0, ap-conform values
  53/53, ap-ce 168 passed / 0 failed, t5_docstr 10/0, t5_descfunc 10/0,
  t5_heaptype 9/0.
- Constraint respected: exports_containers.rs tuple regions untouched
  (git diff --stat: only ce_bridge / exports_pyfunc / state + this doc).

## NEXT stop (classified)

`OverflowError: Python integer -1 out of bounds for <foreign object at
0x…fc0>` — the %S formats the UInt8DType dtypemeta-class name (the FIXED
UBYTE descr's typeobj), i.e. numpy's safe_pyint_setitem range check on
the raw -1 identity. CPython never sees this because its conversion
produces a REAL np.int64 scalar whose discovery maps to the SIGNED Int64
descr (clean setitem -> low-byte cast 0xFF). Ours answers a raw PyLong
whose discovery pins the FIXED unsigned descr. LANDABLE face (priced
one arm): make the dtype_class_tp_call 1-numeric-arg arm (and/or the
scalar_type_ctor_value face) mint a block whose ob_type IS numpy's
PyLongArrType_Type static so numpy's scalar-type discovery classifies
it as Int64 — the predecessor's mint_pylong_layout_block shape, but with
the +0x18 data word preserved (the round-5 crash was the minted block's
own layout, not the concept). NOT structural. NUMPY-OK remains the
kill-criterion; expect the ndarray-machinery and SetItemObject walls
after this one.
