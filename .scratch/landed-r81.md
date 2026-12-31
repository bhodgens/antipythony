# R81 landed - the to_value handle-word 0x4 wall fixed; x.dot(x) EXECUTES (2026-12-27, main @ 13b97f7b)

Landed 13b97f7b (cherry-picked 03bb0d1b, linear, fmt-clean, push
verified). Verified first-hand on the landed tip with all faces ON
(+ APX_CE_R81_DESCRTOKEN=1): the chain now **executes x.dot(x)** and
advances past `_sanity_check`'s dot line - stopping at the NPY_DT_is_legacy
decline on the dot RESULT descr's heap-wrapped meta (flags@0x3c0 = 0, the
R76-named class on a meta our faces never wire - priced R82).

## Root cause (the handle-word 0x4)
The descr handle numpy's `_try_convert_from_dtype_attr` fetch crosses is
an UNMINTED foreign block (numpy's own half-initialized heap mint:
census h=... minted=false, ob_type=0x0) whose +0x10 word to_value's
payload copy-out borrowed as a PayloadSlot and cloned as a garbage
CePayload - its fat pointer (0x4, an align-4 dangling word) became the
memcpy src. TWO populations share the hole: numpy's mid-exec descr
mints, and the R63 writable descr copies (layout descr blocks minted
WITHOUT a co-allocated CeObject payload) - the G11 aligned-garbage hole
reaching our synthesis layer.

## Three faces landed (APX_CE_R81_DESCRTOKEN, default-OFF)
1. The UNMINTED-PAYLOAD-BORROW GUARD (value_conv.rs): an unminted handle
   no classifier arm claimed never payload-borrows; answers the opaque
   synthetic (CPython's miss semantics; the converter answers
   NotImplemented).
2. The LAYOUT-DESCR-MINT TOKEN FACE: r63_writable_descr-origin handles
   answer the identity-cached numpy.descr_instance_{#x} token (the R43
   prefix - from_value's bridge round-trips the SAME block and the interp
   descr C-field face serves the reads).
3. THE COPY OB_TYPE SEED (writable_descr_copy_for): the R63 copy's +0x8
   carried numpy's wrap-rewritten heap word (the _convert_from_any EXACT
   compare vs &PyArrayDescr_TypeFull failed) - seed [copy+0x8] :=
   &PyArrayDescr_TypeFull probe-first.
Companion: the .dtype attr face in get_attr_impl + the FAULTPC
dladdr(pc) PCIMAGE diagnostic.

## A/B
Faces-ON 3/3 ZERO faults, x.dot(x) EXECUTES, advance to the NPY_DT_is_legacy
decline; the same posture MINUS the R81 faces 2/2 reproduces the far=0x4
crash. Battery 108/0; fmt-clean; .so stock; default posture
byte-identical.

Cleanup: branch/worktree/target reclaimed (44G free).

## R82 priced
Wire flags@0x3c0 := 0x9 (LEGACY|NUMERIC, oracle-verified) at the
ufunc-result seam using the R77 probe-before-STORE posture verbatim (a
first attempt hung off the post-exec warm seam and was REVERTED - the
branch carries only the A/B-proven fix set). After the result descr's
flags wire: _sanity_check should COMPLETE -> the version banner ->
NUMPY-OK.
