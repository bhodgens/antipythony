# NEXT-T5-SCALAR round 7 — the R6 "stamped static" wall is DISPROVEN:
# nobody writes into numpy's .so. Word0 of PyArrayDescr_TypeFull (and
# every ArrType/descr static) is 0x0005_0000_C000_0000 IN THE FILE.
# The real crash face: Pack's setitem walk blrs through UNWIRED ADJACENT
# STATIC MEMORY because the discovered descr is the RAW static singleton
# (whose 0x3c8 tail does not exist in the file) instead of a wired descr
# INSTANCE. The R6 stash face (block mint) was popped, built, gated:
# SIGSEGV 3/3 => FAILED the gate => reverted (face content documented
# below; do not re-land without the registry fix).

Date: 2026-12-06. Branch fix-t5-strdtype @ 7c32c4cc (worktree
~/.git/worktrees/fix-t5-strdtype). All six suites re-verified green on
clean HEAD after the revert: strdtype 11/0, addtype 10/0, numpyexec
11/0, numpy189 11/0, detach 10/0, values 53/53; probe rc=1 3/3 (numpy's
clean ImportError stop — baseline intact). STASH NOTE: stash@{0} was
POPPED this session (clean apply) and its face REVERTED after failing
the gate — it is NOT in the stash anymore. The face is a small,
self-contained delta to scalar_type_ctor_value + mint_pylong_layout_block
in ce_bridge.rs (0x28 window, both payload words = value, CeObject at
+0x28 with ob_type=PyLong_Type cell); re-derivation is cheap from this
file.

## Ground truth (all first-hand this session, file + live lldb)

1. THE R6 PREMISE IS WRONG. `PyArrayDescr_TypeFull` word0 in the numpy
   2.4.3 .so ON DISK (0x301510, file offset == vmaddr in __DATA) is
   ALREADY 0x0005_0000_C000_0000, and so is every static: all ~40
   Py*ArrType_Type statics, LONG_Descr/UBYTE_Descr/every descr static
   word0. numpy 2.4.3 is compiled against CPython 3.14's
   static-immortal ABI (_Py_STATIC_IMMORTAL_INITIAL_REFCNT =
   0xC0000000 | 5<<48). NO face of ours writes into numpy's image —
   there is no INCREF-stamp writer to find, and a Py_IncRef __DATA
   no-op guard would fix nothing (the word is SUPPOSED to be that
   value; under real CPython the same blr would crash identically).
2. THE ACTUAL CRASH (lldb, live, 3/3): PyArray_Pack+116
   (so+0xd49b0): `ldr x8,[x23,#0x3c8]; ldr x8,[x8]; blr x8` with
   x23 = LONG_Descr (so+0x2f5218). LONG_Descr is 0xF0 bytes in the
   file; +0x3c8 = so+0x2f55e0 = CFLOAT_Descr+8 — ADJACENT STATIC
   MEMORY, whose value happens to be &PyArrayDescr_TypeFull (the
   descr statics' ob_type field). `ldr x8,[x8]` reads
   PyArrayDescr_TypeFull word0 = numpy's own static-immortal refcnt
   => blr to 0xc0000000 => EXC_BAD_ACCESS 0x50000c0000000. Under
   REAL CPython this same code runs because x23 is a HEAP descr
   INSTANCE (wired by numpy at import: 0x3c8 = the legacy-descr tail
   with the arr-funcs/setitem table), never the raw static.
3. HOW THE RAW STATIC BECAME x23 (the divergence chain, traced live):
   - get_initial_from_ufunc packs the identity scalar and calls
     PyArray_Pack(descr0=LONG_Descr, value=scalar, NULL).
   - Our minted scalar block (ob_type = the PyLongArrType_Type
     static, so+0x2f9828, tp_name "numpy.int64", word0 immortal,
     ob_type word 0) reaches discover_dtype_from_pyobject.
   - discover's known-scalar checks (python_builtins /
     signed_integers_is_known_scalar_types) compare the scalar's
     ob_type against GOT-imported CPython types (PyLong_Type etc. =>
     OUR layout cells) — all MISS (the mint's ob_type is the numpy
     static, not PyLong) — then PyObject_TypeCheck against
     numpy's __common cache pointer at so+0x32c9c8, which on OUR
     image reads 0x8b78138e0: a STALE, UNREADABLE heap pointer
     (numpy's scalar-type registration cache was populated at import
     against a block our runtime has since moved/freed — never
     identity-stable).
   - The typecheck family still routes into
     PyArray_DescrFromScalar -> Py_TYPE(scalar) = the ArrType static
     -> (subtype walk; our PyType_IsSubtype base-chain walk answers
     it) -> returns &_LONG_Descr — the RAW STATIC SINGLETON — as the
     discovered descr. numpy's own static is fine as an ANSWER for
     dtype-identity purposes, but Pack then reads its 0x3c8 tail,
     which the file does not contain (the tail only exists on a
     heap/legacy-wired descr instance) => the blr through whatever
     adjacent static sits at +0x3c8.
4. THE BLOCK-MINT FACE (R6 stash, popped + built + gated) does NOT
   fix this: with the mint live the same chain still classifies
   through the stale registry walk and still answers the raw static
   descr => SIGSEGV 3/3 (probe rc=139, 3 consecutive). GATE NOT MET
   => reverted per discipline; no commit.
5. numpy's own dead ends excluded: Pack's static-descr fast paths
   (x0==GOT_PyNone at d4990, x23==[descr0+8] at d499c) are correctly
   NOT taken; the blr path at d49a0 is numpy's generic descr-setitem
   dispatch, correct on real CPython.

## NEXT stop (classified, fix shape priced)

The stale numpy scalar-type registry (the __common cache at so+0x32c9c8
holding 0x8b78138e0, unreadable) and/or the descr INSTANCE answer:
numpy's import-time registration (add_and_return_legacy_wrapping_ufunc_loop
-> get_initial -> discover) expects the ArrType->descr mapping to be
served from live memory. Two priced faces (in order):
 (a) IDENTITY-STABLE REGISTRY: whatever block our runtime hands numpy
     at registration must keep its address for the process lifetime
     (the identity economy). Find who allocates the block that ends
     up cached at so+0x32c9c8 (trace writes to that word via lldb
     watchpoint) and make it leaked/static — then the TypeCheck
     succeeds and numpy's own code takes a wired path.
 (b) WIRED DESCR-INSTANCE ANSWER: when discover would answer a raw
     static descr singleton, answer instead a heap descr INSTANCE
     minted from the static's head (0xF0 words copied) PLUS the
     legacy tail (0x3c8+ = arr-funcs table wired to numpy's own
     _LONG_setitem @so+0x4ec0) — the shape CPython's
     PyArray_DescrNew produces. This directly unblocks Pack's
     setitem walk without touching the registry.
Expected walls after: ndarray-machinery and SetItemObject walls
(unchanged from R4's forecast). exports_containers.rs untouched.
