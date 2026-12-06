# NEXT-T5-SCALAR round 6 — the FIXED-unsigned wall did NOT open; the
# landable mint face SIGSEGVs one stop deeper. STASHED (incomplete — gate
# not met), root-cause chain recorded for the next session.

Date: 2026-12-06. Branch fix-t5-strdtype (worktree
~/.git/worktrees/fix-t5-strdtype, CARGO_TARGET_DIR target-strd,
CARGO_BUILD_JOBS=4). Base: 00123e29 (round 4/5 state, all suites green,
import numpy rc=0 at numpy's own ImportError, the -1 identity stops at
OverflowError "Python integer -1 out of bounds for <foreign object…>").

## What this round attempted (the R4/R5-priced face)

Implemented exactly the priced fix in ce_bridge.rs
`scalar_type_ctor_value`: for the identity set (-1/0/1) route the answer
through `mint_pylong_layout_block(callable, n)` — ob_type @0x8 = the
intercepted scalar-type static (numpy's PyLongArrType_Type, Int64's
registered scalar_type => discovery maps SIGNED), BOTH payload words
(@0x10 obval AND @0x18 data) = the VALUE bytes (the R5 pointer-in-data-
word crash face is structurally fixed: the CeObject payload now rides at
+0x28, past the full 4-word PyLongScalarObject window, and the runtime
CeObject face's ob_type is the PyLong_Type cell so to_value still answers
Value::Int). The raw-int early-return was removed for the identity set.

## Ground truth gained this round (all first-hand, live image)

1. THE R5 RAW-INT ANSWER NEVER REACHED PACK'S DISCOVER. Disassembly of
   _multiarray_umath (this session): numpy's
   `_get_initial_from_ufunc` (so+0x1c5608) collects the identity into a
   TUPLE and the OverflowError path is `PyNumber_Index`-family on the
   tuple's LAST element — whose ob_type is the plain PyLong
   (PyLong_Type cell). The `<foreign object at 0x…fc0>` in the message is
   the FIXED UBYTE descr; the block face (ob_type = the scalar type) that
   Pack's discover would classify SIGNED is never consulted on that path.
   Classification refinement: the -1 OverflowError wall is NOT a
   descr-discovery wall at all — it is numpy's own
   `_get_initial_from_ufunc` range check reading the RAW identity long it
   packed itself. `np.int64(-1)` (the ctor call) is answered BEFORE that
   (our face), but the check numpy then runs on the RESULT (and on the
   packed tuple elements) still sees an unclassified plain PyLong.
2. WITH THE BLOCK MINT LIVE the chain dies at the SAME crash face R4/5
   killed, one call deeper: PyArray_Pack+116 (so+0xd49b0) — the inner
   `blr x8` where x8 = [[x23+0x3C8]] with x23 = LONG_Descr (so+0x2f5218).
   NOT descr0 walking (x23 is the SIGNED descr — discovery WORKED: with
   the scalar-typed block present, Pack discovers Int64/LONG and takes
   the setitem slot of the LONG descr). The fault: `ldr x8, [x23,#0x3c8]`
   loads `&PyArrayDescr_TypeFull` (so+0x301510) — i.e. offset 0x3c8 in
   the STATIC descr's own struct is the `typeobj`-adjacent word region
   whose stored value is a pointer to the descr's TYPE OBJECT — and the
   second load `ldr x8, [x8]` reads THAT TYPE OBJECT's word0 = our
   PY_IMMORTAL_SHARED_REFCNT (0x0005_0000_C000_0000, stamped by our
   heaptype/mint faces), which as a code pointer = 0xc0000000 => PC in
   the unmapped sub-4GB hole (EXC_BAD_ACCESS 0x50000c0000000, 3/3-
   stable).
   READING: PyArrayDescr_TypeFull's word0 carries the static-immortal
   refcnt TAG, not a callable address. On a real CPython image word0 of a
   type object is its refcount (a small int) — so this `blr` path in
   numpy reads a FUNCTION POINTER from a slot our runtime reinterpreted;
   our static-type images (numpy's own .so statics, loaded via dlopen)
   are byte-original — the 0x50000c0000000 word is OUR runtime's own
   write into the numpy image's PyArrayDescr_TypeFull (some face
   INCREF/stamped it) OR numpy's own INCREF through our Py_IncRef export
   (bump_refcnt writes the emulated word into foreign memory when the
   handle gate misses).
3. The probe-gate metric (import numpy) CANNOT advance until that
   write-face is found: with the mint live the chain is
   scalar-ctor-block -> discover OK (SIGNED!) -> Pack setitem slot walk
   -> blr through a stamped-refcnt word. The identity question
   (FIXED-unsigned vs Int64 discovery) IS ANSWERED BY THE MINT — the
   discovery face works. The remaining wall is one INCREF face
   stamping the immortal tag into numpy's PyArrayDescr_TypeFull word0.

## Suite state at stash time (release target-strd, mtime-verified)

Round-6 tree (stashed as stash@{0}): strdtype 11/0, addtype 10/0,
numpyexec 11/0, numpy189 11/0, values 53/53 — but t5_detach 9/1 (its
`antipythony()` helper resolves `target-0304c` and that dir's binary
round-6 build SIGSEGVs at import; the env -u CARGO_TARGET_DIR run passed
10/0 but then addtype failed on the same stale-0304c binary). Gate NOT
met (probe never advances — crash, not a classified stop) => stashed per
discipline.

Baseline (00123e29, re-verified this session): probe rc=0 3/3 (numpy's
clean ImportError stop), all six suites green under `env -u
CARGO_TARGET_DIR` (0304c stale-binary artifact avoided — SEE ops note).

## OPS NOTE (cost this session 30+ min; do not repeat)

`t5_detach_differential` / `t5_addtype_differential` spawn
`../../target-0304c/release/antipythony` when CARGO_TARGET_DIR is unset
IN THE TEST PROCESS (cargo does not forward it). The worktree's
target-0304c binary is a STALE tree-state build (Dec 6 15:28 — round-5
code) that SIGSEGVs; the suite then fails with "spawn antipythony
build-ext: NotFound" or a band-registration assert. RUN THE SUITES WITH
`env -u CARGO_TARGET_DIR` AND a FRESH target-0304c build, or fix the
helper to prefer target-strd. The campaign's "CARGO_TARGET_DIR=target-strd"
export in the session shell is what makes cargo builds land in target-strd
while the test helper looks in target-0304c — the two must be reconciled
before any suite verdict is trusted.

## NEXT stop (classified, one face priced)

Find the face that writes PY_IMMORTAL_SHARED_REFCNT (0x0005_0000_C000_0000)
into numpy's `PyArrayDescr_TypeFull` word0 (so+0x301510 — the descr TYPE
OBJECT, not the descr). Candidates ranked:
 (a) our `Py_IncRef`/`bump_refcnt` handling an UNCLASSIFIED handle whose
     address collides with the numpy static (the heaptype/gate lists miss
     foreign statics in numpy's own .so — every other block family is
     registered, numpy's is not);
 (b) `foreign_type_ready_and_add`/PyType_Ready stamping word0 on the
     image it readies (numpy readies its own statics through OUR export);
 (c) the tuple_of_one/tp_bases mint writing into the wrong base word.
Fix shape: make Py_IncRef no-op on any address inside a mapped dylib
__DATA segment (the vm_region probe the shims already use), not only on
registered block faces. With word0 clean, `ldr x8,[x8]` loads the descr
type's real tp_vectorcall/word0 content and Pack's setitem walk proceeds;
then the R6 mint face lands the SIGNED discovery end-to-end and the -1
identity packs 0xFF.
Expected next walls after this one: the ndarray-machinery and
SetItemObject walls (unchanged from R4's forecast).
