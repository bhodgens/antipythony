# R116 REPORT (fix/t5-r116, base fe7853005 = origin/main = R115 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r116 (fresh from origin/main @ fe7853005), branch fix/t5-r116, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r116 (fresh).
- df /Volumes/tmp at start: 34G free (233G total, 86%).
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock numpy .so sha256[:8] 700142ac (re-verify each round).
- APX_CE_* scrubbed before every probe/test run; every antipythony run fenced.

## 1. PARK-VS-SHAPE CENSUS (mission item 1 — TBD)

## 2. THE FIX (mission item 2 — TBD)

## 3. A/B PROOF + WAVE ADVANCE (mission item 3 — TBD)

## 4. PROBE / GATES (honesty rule) — TBD

## COMMIT — TBD

## LESSONS — TBD

## 1. PARK-VS-SHAPE CENSUS (mission item 1 — LIVE, in progress)
- Baseline binary rebuilt from fe7853005 (byte-fresh build, mtime 20:29); stock .so re-verified 700142ac live this round.
- R115 posture re-run LIVE (R115_TAB=1, VECWIRE OFF): RecursionError stands (np.matmul.2d), x@x 'unsupported operand @: type', np.dot.2d 'tuple' — walls byte-equal to R115.
- ARR census LIVE (this binary): a0 blk=0x9dfe49900 ob_type=0x10ba08408 match=true nd_w=0x900000000 data=0x9dfe84720 dims=0x0 strides=0x0 vshape=(empty)
- NOTE: nd_w reads 0x900000000 on THIS binary (R115 report recorded 0xc00000000) — the low u32 @+0x18 is 0 EITHER way (nd=0), the HIGH word differs per-run (heap-tag/refcnt-adjacent noise, not a shape field). dims/strides NULL both rounds.
- vshape EMPTY: the ndarray instance token carries NO 'shape' attr in its attrs map — the runtime Value does NOT carry shape. The census question (does Rust-land ever own the shape?) now narrows to: does the MINTED C block ever get shape-filled by numpy's own C code after the R71 park?

## 1. PARK-VS-SHAPE ORDER — NAMED WITH BYTES (mission item 1, COMPLETE)
- THE ORDER: the R71 park happens at MINT TIME (exports_typelayout.rs pytype_tp_new / heaptype_alloc_pub — `note_arrinstance_defining_block(raw, caller_type)`) — BEFORE numpy's own C code fills the ndarray fields. The park itself is FAITHFUL: the parked block address is the same block numpy later fills.
- THE SHAPE WAS NEVER ABSENT FROM THE PARK — IT WAS NEVER FILLED BECAUSE THE INPUT SHAPE TUPLE WAS SHAPELESS. Live census (APX_CE_R116_CREATE, gated, capped 24):
  - [r116] SHAPE cret empty blk=... nd_w=0x?00000000 data=... dims=0x0 strides=0x0 — np.empty((2,3))/((20,20))/zeros()/ones() ALL return nd=0 (numpy's own C ran with an empty shape!)
  - [r116] SHAPE cret array/arange blk=... nd_w=0x?00000001 dims!=0 strides!=0 — nd=1 (scalar shape 3/0 works!)
  - np.empty(3) (SCALAR shape) → nd=1 FILLED; np.empty((2,3)) (TUPLE shape) → nd=0. The tuple is the defect.
- ROOT CAUSE (named): the ARGS tuple of a C-module call crosses macro-parity (ce_bridge.rs args_to_handle mints mint_pytuple_block — the R60 face), but a tuple INSIDE the args — the shape tuple — crossed from_value(Value::Tuple) → new_handle(CeKind::Tuple, CePayload::Tuple) = a plain CeObject with PayloadSlot@0x10 and NO ob_item. numpy's creation band reads the shape with the COMPILE-TIME PyTuple_GET_SIZE/GET_ITEM macros (inline struct reads: ob_size@0x10, ob_item@0x20 — no call boundary a shim export can intercept): the CeObject's payload-discriminant word reads as ob_size=0 → numpy's own C empty ran with nd=0 → dims=NULL, strides=NULL on the very block the R71 park then records. THE R115 ARR CENSUS WORDS ARE THIS DEFECT'S PRODUCT, NOT A PARK DEFECT.
- Fix choice: (b)-shaped but upstream — the shape is mirrored from numpy's OWN consumption path by minting the macro-parity tuple block at from_value (the park needs no change; the park is faithful).

## 2. THE FIX (mission item 2) — APX_CE_R116_SHAPEWIRE (default-OFF, state.rs from_value Value::Tuple arm)
- Mint the REAL CPython-layout tuple block (crate::exports_pyfunc::mint_pytuple_block — the same mint args_to_handle publishes; ob_size@0x10, header@0x18, ob_item@0x20) when the crossing gate is set. No synthesis of shape — the tuple IS the runtime's own value; only the C-layout block is published. CePayload::Tuple fallback stays for the OFF posture.

## 3. A/B PROOF (mission item 3 — live, fenced, scrubbed)
- OFF (all faces OFF): four stock walls byte-equal (np.matmul.2d RecursionError, x@x 'unsupported operand @: type', np.dot.2d tuple, dot00 not-subscriptable), zero signal exits, RC=0.
- OFF+census: SHAPE cret empty nd_w=...0 dims=0x0 strides=0x0 (shapeless product).
- ON (SHAPWIRE): SHAPE cret empty nd_w=0x?00000002 dims=0xac2e1d1e0 strides=0xac2e1d1f0 — numpy's OWN C empty FILLS nd=2+dims+strides. np.empty((20,20)) = a REAL 2-d block. The park then records a SHAPE-CORRECT block (park post-shape-fill for free — the park address is the same block).
- ON (SHAPWIRE+R115_VECWIRE): the wire's operand census flips from the R115 shapeless words (nd=0/dims=0/strides=0) to nd=2 dims!=0 strides!=0 descr type_num=13 kind='f' ob_type match=true — THE OPERANDS ARE SHAPE-CORRECT. The wire now REACHES numpy's _ufunc_generic_vectorcall and the compute path RUNS (was: instant SIGSEGV inside numpy on shapeless operands pre-fill; was-2: RecursionError on the tp_call route — that route is unchanged and honestly still recursing).
- NEW WALL (named with bytes, R117 pricing): SIGSEGV (RC=139, fenced) inside numpy's _ufunc_generic_fastcall, pc=_multiarray_umath.so+0x1c8c30 (the tuple-fill loop `ldr x10,[x27,x8]; ldr w11,[x10]`), far=0x50000c0000000, x27=<the ndarray block itself>, x8=0 — the first entry of the array numpy iterates IS the ndarray block's word0.
- THE WORD-0 ROOT (oracle-grounded): every numpy-created ndarray block on our image carries w0=0x0005_0000_C000_0000 (= our tp_new mint's PY_IMMORTAL_SHARED_REFCNT constant, exports_typelayout.rs:588) where the ORACLE (3.14.7 + stock .so, id(np.ones((2,2)))) carries w0=0x1 (plain refcnt) — live-dumped both sides. numpy's generic path walks the block words as pointers somewhere in that tuple-fill and the immortal-encoded word0 breaks it.
- R117 pricing: (a) census whether numpy's own fill or the mint writes w0 (dump at cret is ALREADY post-write; add a pre-write read inside the tp_new face) + (b) A/B minting ndarray-shaped blocks with w0=1 (oracle-exact) behind a gate; then re-run the VECWIRE A/B — the tuple-fill deref should pass and x@x should compute through blas_fpe_check.

## 4. np.dot 3-TUPLE + AR-F ARANGE — unchanged (not reached; both cross the same seam and remain priced behind the operand-word band).

## 5. PROBE / GATES (honesty rule)
- NUMPY-OK: NO. 0 clean all-faces-ON probes (the ON posture still SIGSEGVs in numpy's own generic path). ALL GATES STAY OFF: APX_CE_R116_SHAPEWIRE / APX_CE_R116_CREATE / APX_CE_R116_UFUNCTOK all default-OFF; nothing flipped; default posture byte-equal to origin/main (gated-only insertions: the census faces + the from_value tuple arm, all gate-guarded).
- Battery: see the BATTERY section below (10 suites SERIALIZED scrubbed on the committed tree).

## BATTERY (10 T5 suites SERIALIZED, scrubbed, committed tree 7aace466e)
- t5_numpyexec 11/0, t5_strdtype 11/0 (incl dtypes band guard), t5_addtype 10/0, t5_npband 10/0, t5_r50 11/0, t5_r53 11/0, t5_r55 10/0, t5_r56 12/0, t5_r58 11/0 (incl dtypes_band_holds — the 17==17 band guard), t5_r59 11/0. TOTAL 108/0. Log /tmp/r116_battery.log.
- dtypes band: 17==17 recorded via dtypes_band_holds (r58 suite green; the band rides behind the parent-import wall and the count is recorded through it per the test's own protocol).
- Default posture (all gates OFF): the four stock walls reproduced byte-equal (matmul RecursionError, x@x type, dot tuple, dot00 not-subscriptable), zero signal exits, RC=0.
- Stock numpy .so re-verified live: sha256[:8] 700142ac. Oracle /opt/homebrew/bin/python3.14 (3.14.7) used live for: PyUFuncObject layout ground truth (name@0x38 bytes 'matmul', types@0x40, ntypes@0x30=19, functions@0x20, data@0x28, nin/nout/nargs@0x10/identity@0x1c) and ndarray-block word0 ground truth (w0=0x1 vs ours 0x0005_0000_C000_0000).
- fmt --check clean; binary mtime verified (21:07) before every probe round.

## COMMIT
- fix/t5-r116 @ 7aace466e, single commit on top of fe7853005 (= origin/main R115 tip). Files: crates/ap-ce/src/state.rs (r116_arr_shape_census face + the APX_CE_R116_SHAPEWIRE face in from_value's Value::Tuple arm), crates/ap-run/src/interp.rs (R116_UFUNCTOK census: token 24 words, OPDESCR, WIREINPUT, UFUNCTYPES, ARGS_TUPLE/ARGS_ITEM — all inside the R115_TAB block, gated, capped 2), crates/ap-run/src/ce_bridge.rs (two cret census call sites in call_ce_module_fn + R30 fault handler x8/x27 dump). Nothing to main.

## R117 PRICING (the named next wall, in bytes)
1. THE WORD0 ENCODING: our tp_new/tp_alloc ndarray mints (and every numpy-created array block, via the same face) carry w0 = PY_IMMORTAL_SHARED_REFCNT = 0x0005_0000_C000_0000 (exports_typelayout.rs:588) where the oracle carries 0x1. numpy's generic_fastcall tuple-fill derefs a slot holding exactly that value (pc=so+0x1c8c30, x27=<arr block>, x8=0, far=0x50000c0000000). Face: A/B minting ndarray-shaped blocks with w0=1 (oracle-exact; probe-before-STORE discipline for any wire variant), then re-run the SHAPEWIRE+VECWIRE A/B — x@x should compute through blas_fpe_check.
2. After the wall: the np.dot 3-tuple IDISPATCH result crossing + AR-F arange fill [descr+0x168] (unchanged pricing).

## VERDICT (honesty rule)
- NUMPY-OK: NO. The shapeless-operand wall FELL (numpy now fills nd/dims/strides; the wire walks shape-correct operands); the remaining wall is numpy's own tuple-fill vs our word0 encoding — named with bytes, priced R117. NO gate flips; 0 clean all-faces-ON probes; the named-progress stop is the deliverable.

## LESSONS (this round)
- otool disassembly of the .so at (pc - numpy_slide) names the exact faulting instruction — cheaper and more reliable than lldb (which hangs on this binary); the R30 fault handler now also prints x8/x27 for loop-context faults.
- nm offsets are vmaddr-relative: subtract the SLIDE (vcf - its known +offset), not the file offset — the first wall mis-read (half_remainder vs generic_fastcall) came from a wrong slide guess.
- The ufunc token layout was verified against the SHIPPED HEADERS (/tmp/r109np/numpy/_core/include/numpy/ufuncobject.h) + oracle ctypes word dump — do both, never guess struct offsets.
- The mint's PY_IMMORTAL_SHARED_REFCNT word0 is CPython-tuple/str/func-parity but NOT ndarray-parity: stock numpy writes plain 1. Block-kind-sensitive refcnt encodings are the R117 face.
- The patch tool's fuzzy match duplicated census blocks twice this round (identical anchors); always grep-count occurrences after patching generated code, and prefer unique surrounding context.
