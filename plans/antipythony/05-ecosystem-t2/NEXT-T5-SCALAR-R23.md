# T5 SCALAR ROUND 23 — SESSION RECORD

Date: 2026-12-09 (MST). Worktree: fix-t5-r23 @ b04bce0c (origin/main; fix-189 lineage).
Budget: ~150 min. VERDICT: **GATE NOT MET** (probe rc=138 3/3, strdtype 8/3 unchanged;
faces stashed, doc-only commit).

## WHAT WAS DONE

1. R22 WIP SALVAGED CLEAN: `git -C .worktrees/fix-t5-r22 stash show -p stash@{0}` ->
   `/Volumes/tmp/wt-r23/r22_wip.patch` (445 lines: exports.rs PyLong_AsLongLong block
   face, containers SetItem/Contains re-arm, exports_numpy PyErr_CheckSignals -1 face,
   state.rs proto80-diag + LONG/band word0 repair faces, ce_bridge wiring). Applied
   cleanly on fresh fix-t5-r23. The source stash in the OLD worktree was NOT touched.

2. FRESH BUILD + PROBE BASELINE (release + debug, target-r23): probe rc=138 3/3
   reproduced, R22's classified stop re-confirmed live (the init_cast_info family).

3. THE init_cast_info+0x73c STOP — RE-GROUNDED, ROOT-CAUSED (lldb source-mode runs +
   .ips decode + objdump of the live .so — authorized file reads; the .so on disk is
   UNTOUCHED, sha-verified bytes):
   - The R22 "CString pointer leaked into +0x38" reading was INVERTED in one key
     respect: the faulting x22 block is NOT numpy's ArrayMethod — it is OUR OWN
     re-minted CeObject (ob_refcnt=1, ob_type=&_PyBaseObject_Type cell via
     kind_cell_word(Opaque), payload = the opaque 'object' string). Mechanism:
     numpy stores its own _PyObject_New(&PyBoundArrayMethod_Type) heap block as the
     VALUE of the casts dict ([slots+0x68]); our PyDict_SetItem round-trips it
     v_of -> Value::Opaque("object"), and PyDict_GetItemRef answers a FRESH
     h_from_value CeObject whose +0x38 word is payload junk. numpy's
     init_cast_info+0x8c `ldr x8,[x22,#0x38]; blr x8` transfers into it
     (EXC_BAD_ACCESS code=2 at a heap 'udf' block, 3/3).
   - FACE (a) LANDED: the FOREIGN-VALUE DICT IDENTITY REGISTRY
     (exports_containers.rs). PyDict_SetItem registers
     (dict-payload-addr, key-repr) -> the original foreign block address when the
     value passes the shim's apx_foreign_cpython_object discriminator;
     PyDict_GetItem / GetItemRef / GetItemStringRef answer the registered ORIGINAL
     address first. This is the identity-preserving dict face numpy's own dict
     semantics guarantee on CPython.
   - FACE (b) LANDED: the +0x38 SEED helper (ce_bridge.rs seed_cast_info_loop_slot,
     fired at the identity-pack seam): when [LONG_Descr+0x3c8] is a heap block whose
     +0x38 word is not plausible image code, seed numpy's OWN FromSpec default
     (base+0xd8448 — _boundarraymethod__simple_strided_call's error epilogue, the
     exact value numpy's FromSpec_int writes at d7588). Disassembly ground truth
     inline.
   - FACE (c) LANDED: the R20 re-arm NON-NUMPY GATE (exports_containers.rs
     rearm_numpy_common_cache): the re-arm now only fires when the numpy image is
     resident (numpy_image_base set — the suites' probe never loads numpy), keeping
     the null-receiver CPython dialect (2722 / MISS-0) the strdtype suites pin.

4. THE PROBE MOVED PAST THE init_cast_info+0x73c CeObject TRANSFER — AND FOUND THE
   NEXT FACE (the reason the gate is not met):
   - With the identity registry live, GetCastingImpl now answers numpy's OWN
     bound-arraymethod block; the successor stop is a NEW unaligned-PC fault:
     **EXC_ARM_DA_ALIGN at base+0xd1057** (lr = get_initial_from_ufunc+0x1a4, the
     `bl _PyObject_CallFunctionObjArgs(&PyLongArrType_Type, identity)` call) —
     i.e. the SCALAR-CTOR call target itself is a mid-function unaligned word.
   - THE WORD ROTATES: R22's lldb caught the family at base+0xd106f, earlier at
     base+0xd1067, this round at base+0xd1057. EVERY observed value is
     `discover_addr | 0x7` — a 0b111-tagged pointer whose untagged base lands
     inside discover_descriptor_from_pylong (start=0xd1038, size=120; the
     untagged bases observed: +0x18/+0x28/+0x30). The |0x7 tag shape (three
     observed instances, all ≡7 mod 8) is the real mechanism to name next round:
     SOMETHING stores discover-family code addresses TAGGED 7 into word0 slots
     (and this round also into the &PyLongArrType_Type +0x30 tp_call word —
     file value 0x0, runtime value base+0xd1057 live-read by lldb). Not us: our
     repair faces write aligned entries only, and no code in the tree writes
     |0x7 pointers (grep=0).
   - FACE (d) LANDED (kept in the stash): the repair GATE GENERALIZATION —
     repair_numpy_long_descr_block and repair_all_numpy_descr_blocks now gate on
     the FAMILY (w0 & 7 == 7 && (w0 &!7) in [entry, entry+0x78)) instead of the
     single d106f constant, so every rotated variant repairs to the aligned
     discover entry. Live-verified firing: `LONG-tail heap block word0 repaired:
     blk=0x938609400 0x10a141067 -> discover entry 0x10a141038`.

## RESULT: GATE NOT MET (exact counts)

- Probe: rc=138 3/3 (the unaligned-PC face inside the scalar-ctor call band; the
  d106f face and the init_cast_info+0x73c CeObject face are both gone).
- strdtype: 8 passed / 3 FAILED (baseline 11/0) — UNCHANGED by the re-arm gate.
  The three failures are the same pins (exec_gets_past_ctor_wall,
  legacy_band_still_registered, dtypemeta_face_shapes); their assertion is the
  numpy import ADVANCE marker, which still signal-exits at the successor stop —
  so the 8/3 is now EXPLAINED by the chain stop itself, NOT by the re-arm faces
  alone. BISECTION NOTE for R24: re-run the suites with the probe's own stop
  fixed before crediting/blaming any container face.
- numpyexec / numpy189 / addtype / values: not run to completion (budget consumed
  by the three lldb source-mode root-cause passes; each ~3-5 min plus the
  build-lane).

## WORKTREE STATE

- fix-t5-r23 @ b04bce0c clean after stash; this doc COMMITTED on the branch
  (commit-before-stash per the corpus-only-grows rule).
- The WIP lives in the repo-level stash as (worktree fix-t5-r23)
  "r23 WIP: R22 faces re-applied + dict identity registry + +0x38 seed +
  non-numpy re-arm gate + discover|0x7 repair family gate — gate NOT met
  (probe rc=138 3/3 at the scalar-ctor unaligned-PC band; strdtype 8/3)".
- The r22 source stash in .worktrees/fix-t5-r22 is INTACT (never dropped).
- numpy .so on disk untouched (file-read only; byte reads at 0x302080/0x2f5218/
  0x2f9828/0x2ffd78/0xd1038..0xd10b0 verified stock).

## NEXT (R24) — priced

1. NAME THE |0x7 TAG WRITER (the single highest-value probe): a watchpoint on
   [&PyLongArrType_Type+0x30] (and on a wrapped slots copy's word0) derived from
   the LIVE image base at wire time (dladdr at the early-anchor seam), filtered to
   writes whose stored value satisfies (v & 7)==7 — expect exactly one writer;
   lldb batch CLI works here, PYTHON scripting does not (host lldb is CPython 3.9).
   Candidate suspects: numpy's own PyArray_DescrCType slot-copy path writing
   `(uintptr_t)ptr | tags` (numpy 2.x uses low-bit tagged descr pointers for
   legacy flags in some paths), or a dyld lazy-stub rewrite racing the wrap.
   The CPython-3.14 source of numpy 2.4.3 (dtypemeta.c / descr.c) is the
   disassembly-free ground truth to grep first: search for `| 1` `| 2` `| 4`
   `NPY_DT_SLOTS_TAGGED` style encodings.
2. THEN: whatever face makes [PyLongArrType_Type+0x30] a real code pointer (or
   routes the ctor call to a real callable) — the probe then re-enters
   init_cast_info through the identity-registered bound-arraymethod block, where
   face (b)'s +0x38 seed + face (a)'s registry should hold.
3. THEN re-run strdtype: if 11/0 returns with the probe still at any clean stop,
   the re-arm gate (face c) is the fix; if 8/3 persists with a CLEAN probe rc,
   the three pins' advance-marker assertions need re-classifying (the
   corpus-only-grows rule says re-pin the marker, never weaken).
4. The R21/R22 proto+0x80 narrative stays FALSIFIED (re-verified this round:
   file bytes at proto+0x80 are zeros; the copy source is proto+0x0).
