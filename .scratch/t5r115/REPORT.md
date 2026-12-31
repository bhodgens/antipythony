# R115 REPORT (fix/t5-r115, base 80911a63e = origin/main = R114 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r115 (fresh from origin/main @ 80911a63e), branch fix/t5-r115, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r115 (fresh).
- df /Volumes/tmp at start: 34G free.
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock numpy .so sha256[:8] 700142ac (re-verify each round).
- APX_CE_* scrubbed before every probe/test run; every antipythony run fenced.

## 0. BASELINE + ENV (live)
- Worktree fresh from origin/main @ 80911a63e; branch fix/t5-r115; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r115 (fresh; df 34G free at start).
- Stock numpy .so re-verified: sha256[:8] 700142ac (/tmp/r109np). Oracle /opt/homebrew/bin/python3.14 (3.14.7) used for every differential read below.
- Fenced runs via /tmp/fence-run.sh + /tmp/r115_adv.sh (all landed faces ON + R113_UFUNCCALL + R114_TNUMWIRE); APX_CE_* scrubbed before every run.

## 1. THE TNUMWIRE-ON RE-CENSUS — COMPLETE, THE NEXT DEFECT IS NAMED (bytes)

### The re-census walk (all faces ON, R114_TNUMWIRE=1)
The wire still fires ONCE and persists (`[r114] OPERAND-TNUM-WIRE descr=0x…4e8 0xc->0xd (kind 0x66 type 0x64)`), the RecursionError stands. The R114 question — WHICH check declines/re-routes after a correct type_num — is now answered, and it is NOT in the loop-selection band at all:

### CENSUS FACE 1: THE TP-CALL SLOT IS _PyVectorcall_Call ON BOTH IMAGES
New gated read-only census APX_CE_R115_TAB (interp.rs matmul arm, capped 2 lines): dumps the _UFUNC_API capsule <ptr> word-row and the PyUFunc_Type tp_call window (+0x60..+0x98) with a dladdr owner per word:
- TAB ptr = the LIVE PyUFunc_API table (runtime address == .so vmaddr 0x304328 + slide, cross-run-verified; slot0 = _PyUFunc_Type).
- TPSLOT +0x80 (tp_call) = **antipythony+0xb9d70 = _PyVectorcall_Call** — the SAME word the ORACLE reads live (/opt/homebrew/bin/python3.14 + the stock .so: PyUFunc_Type.tp_call = Python!0x6bcf4 = nm-identified _PyVectorcall_Call). NOT a poisoned slot: numpy 2.4's PyUFunc_Type genuinely binds tp_call to _PyVectorcall_Call (Py_UFUNC_VECTORCALL band).
- TPSLOT +0x88 = _ufunc_repr (so+0x1c88a0, tp_str slot), +0x90/+0x98 = our runtime getattr/setattro cells, +0x38 = 0xa0 = tp_vectorcall_offset.

### THE R113 ARM'S BLR IS THE RE-ENTRY AUTHOR
The R113 arm blrs [PyUFunc_Type+0x80] = _PyVectorcall_Call — OUR OWN export (antipythony nm 'T _PyVectorcall_Call' at image +0xb9d70). OUR _PyVectorcall_Call answers a foreign callable by re-entering runtime_pycall with the SAME token+operands (the R114 BT: runtime_pycall <- call_value <- ... 1000 crossings, same tok/a0/a1), while CPython's _PyVectorcall_Call reads the INSTANCE's vectorcall member at the type's OWN tp_vectorcall_offset and blrs THAT — the CPython-vs-ours behavioral divergence IS the recursion.

### CENSUS FACE 2: THE TOKEN'S OWN VECTORCALL FN (live)
[r115] TOKVEC tok=0x… vcoff=0xa0 vcf=0x…ca8 (_multiarray_umath.cpython-314-darwin.so+0x1c7ca8) — nm-identified **_ufunc_generic_vectorcall**, numpy's OWN vectorcall fn carried ON THE TOKEN at the type's declared offset. This is what CPython's _PyVectorcall_Call reaches; our arm never did.

### CENSUS FACE 3: THE OPERAND BLOCKS ARE SHAPELESS (THE NEXT DEFECT WORD, bytes)
[r115] ARR a0 blk=0x… ob_type=0x…408 match=true **nd_w=0xc00000000 data=0x…e50 dims=0x0 strides=0x0**
- ob_type == numpy's REAL PyArray_Type (_ARRAY_API slot 2, live dladdr) — the type word is correct.
- descr = the float64 band static (R114-named) — post-TNUMWIRE tnum 0xd correct.
- BUT **nd (u32 @[arr+0x18]) reads 0, dimensions @[arr+0x20] = NULL, strides @[arr+0x28] = NULL** on BOTH operands — the ndarray blocks that cross the ufunc boundary are shapeless 0-d shells (data ptr valid, ob_type correct, descr correct). The R71 park (slice_parts[1] = [defining_block, mint_block]) resolves to the SAME shapeless block — the park records a mint-time identity whose shape fields were never filled (an R107 insertion-order park picked a 0-d temp identity, not the 20x20 operand).
- THE SEGFAULT: with APX_CE_R115_VECWIRE the wire blrs numpy's OWN _ufunc_generic_vectorcall(tok, args_array=[ob_item@tuple+0x20], nargsf=2, kwnames=NULL) — numpy walks the shapeless operands and dies SIGSEGV (RC=139, fenced). The wire's first A/B passed the tuple HEADER as the array (npy crash) — corrected to ob_item; the second A/B (correct ABI) still segfaults ON THE SHAPELESS OPERANDS. Wire stays gated default-OFF (honest).

## 2. THE FIX (mission item 2 — the wire face landed, gated; wall NOT cleared)
APX_CE_R115_VECWIRE (default-OFF, interp.rs matmul arm): re-walks the _UFUNC_API table for PyUFunc_Type, reads the type's OWN tp_vectorcall_offset (+0x38 -> 0xa0), reads the token's vectorcall fn at that offset, dladdr-owner-verifies it lives in a DIFFERENT image than the tp_call owner (numpy's fn, never our seam) AND the image name contains _multiarray_umath, then calls the vectorcall ABI with the tuple's ob_item array. A/B: OFF = RecursionError (unchanged); ON = SIGSEGV INSIDE numpy's own code on the shapeless operands (see census face 3). Identity economy intact: the fn is numpy's own registration, no synthesis; every gate default-OFF.

## 1. THE TNUMWIRE-ON RE-CENSUS (mission item 1 — TBD)

## 2. THE FIX (mission item 2 — TBD)

## 3. A/B PROOF + WAVE ADVANCE (mission item 3 — TBD)

## 4. np.dot 3-TUPLE + AR-F ARANGE (mission item 4 — TBD)

## 5. PROBE / GATES (mission item 5 — TBD)

## LESSONS (this round)


## 3. A/B PROOF (mission item 3 — honest, deterministic, fenced)
- OFF (all faces OFF): np.matmul.2d TypeError 'object' object is not callable; x@x TypeError 'type'; np.dot.2d tuple; zero signal exits (RC=0).
- TNUMWIRE ON (R114 posture): RecursionError stands; wire fires once and persists.
- VECWIRE+TNUMWIRE ON: SIGSEGV (RC=139, PEAK_RSS 32-13MB, fenced) INSIDE numpy's own _ufunc_generic_vectorcall on the shapeless operands. NO wall cleared — no NUMPY-OK claim.

## 4. np.dot 3-TUPLE + AR-F ARANGE (mission item 4 — NOT REACHED)
Both re-verified UNCHANGED live this round (np.dot.2d 'tuple' with m[0][0] dying 'numpy.ndarray' object is not subscriptable; arange-f64.dot 0.0 faces-ON). Priced behind the operand-shape band: both cross the same shapeless-identity seam (the dot 3-tuple is the dispatcher result crossing; arange fill [descr+0x168] unchanged since R110).

## 5. PROBE / GATES (honesty rule)
- NUMPY-OK: NO. 0 clean all-faces-ON probes. ALL GATES STAY OFF (R115_VECWIRE default-OFF; R115_TAB census default-OFF; nothing flipped).
- Battery: 10 T5 suites SERIALIZED scrubbed on the committed tree = 108/0 (numpyexec 11, strdtype 11 incl dtypes_band_holds 17==17, addtype 10, npband 10, r50 11, r53 11, r55 10, r56 12, r58 11, r59 11). Log /tmp/r115_battery.log.
- Stock .so re-verified live this round: sha256[:8] 700142ac; oracle /opt/homebrew/bin/python3.14 (3.14.7) — used live for the slot ground truth (oracle PyUFunc_Type.tp_call = _PyVectorcall_Call; PyArray_API slot2 = PyArray_Type).
- fmt --check clean; binary mtime + new-marker strings verified before every probe round.
- Default posture (all gates OFF): the four stock walls reproduced (matmul TypeError/object, dot tuple+not-subscriptable, x@x type) — byte-equal to origin/main by construction (diff = gated-only insertions in interp.rs, 403 insertions, no default-path edits).

## COMMIT
- fix/t5-r115 @ 422560263, single commit on top of 80911a63e. Files: crates/ap-run/src/interp.rs (R115_TAB census face + R115_VECWIRE wire face in the matmul arm; the ARR/TOKVEC/TPSLOT census reads).

## R116 PRICING (the named wall, in bytes)
1. THE OPERAND-SHAPE WIRE: the operand ndarray blocks crossing the ufunc boundary carry nd=0 (@+0x18 u32), dims=NULL (@+0x20), strides=NULL (@+0x28) with valid data/ob_type/descr. Two candidate fixes, both census-gated: (a) fix the PARK (the R71/R107 insertion-order park records a 0-d temp identity, not the operand — park the block AFTER numpy's shape-fill, or re-shape the parked block from the runtime Value's own shape); (b) shape-wire the minted block probe-before-STORE (nd, dims buffer, strides buffer minted from the runtime ndarray's shape/strides — synthesis-free if read from the runtime's own ndarray payload). Then re-run the VECWIRE A/B: _ufunc_generic_vectorcall on shape-correct numpy-owned operands is the exact CPython compute path — x@x should compute, blas_fpe_check passes, the import CONTINUES.
2. After the wall: the np.dot 3-tuple IDISPATCH result crossing + AR-F arange fill [descr+0x168].

## LESSONS (this round)
- lldb --batch hangs on this binary (SEGV stop + batch quit ordering); use the fence + RC=139 + census faces instead, and nm+offset on the stock .so for fn identity (PyArray_API slot2, PyUFunc_API vmaddrs, _ufunc_generic_vectorcall).
- The vectorcall ABI wants the args C-ARRAY (tuple ob_item @+0x20), not the tuple object — the first wire A/B segv'd feeding the tuple header as an array.
- The tp_call slot value must be OWNER-checked (dladdr image), not assumed poisoned: _PyVectorcall_Call in that slot is LEGITIMATE on both images; the divergence is in the _implementation_ behind the symbol name.
