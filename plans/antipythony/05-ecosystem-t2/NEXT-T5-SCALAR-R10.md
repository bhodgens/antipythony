|# NEXT-T5-SCALAR round 10 — the `__common` registry face LANDED as the
|# layout-backed PyDictObject BLOCK (PyDict_New mints a stable block, all
|# dict ABI routed through it). Suites all >= baseline. The probe does NOT
|# advance past the OverflowError stop on the face alone; the R9 stash faces
|# were re-applied on top and STILL REGRESS to the identical `_LONG_Descr`
|# static-tail blr SIGSEGV (rc=139 3/3, now fully decoded). R9 faces
|# re-stashed; the dict-block face is committed alone.

Date: 2026-12-07. Branch fix-t5-strdtype @ 87099c4b (worktree
~/.git/worktrees/fix-t5-strdtype, CARGO_TARGET_DIR target-0304c for the
leaf binary, suites built under target-strd, CARGO_BUILD_JOBS=4). This
leaf RESUMED an interrupted predecessor (API retry storm, session crash)
whose WIP survived uncommitted: the PyDict_New block face (+194 lines
across exports.rs / exports_pyfunc.rs / exports_containers.rs /
value_conv.rs).

## Inherit-and-review verdict on the WIP

- The pivot from the watchpoint plan to the PyDict_New block face is
  EVIDENCE-BACKED, not whimsy: the watchpoint capture mechanically failed
  (lldb arg error, 0 stops — transcript line 186), but the SOURCE
  evidence stands (numpy array_coercion.c:
  `_global_pytype_to_type_dict = PyDict_New()` cached in a .so static for
  the process lifetime; nm: `__global_pytype_to_type_dict` @ so+0x32c9c8,
  `_prime_global_pytype_to_type_dict` @ so+0xd460c). A CeObject-token
  dict makes that static hold a word foreign code walks as a
  PyDictObject head — the R7/R9 stale-cache face. The block face is the
  correct continuation (the proven tuple/list/pylong block pattern).
- WIP review found NO defects: PyDict_New routes to mint_layout_dict
  (CPython-exact head, co-allocated payload CeObject, block registry);
  every dict C-ABI accessor funnels through dict_of (now block-aware);
  PyDict_SetItemString routes through the block payload + ma_used sync;
  PyDict_SetItem syncs ma_used post-set; to_value_impl classifies blocks
  BEFORE any PayloadSlot borrow (the head is never a RefCell).
  is_plausible_handle (null+align only) admits the block start, so the
  classify arm is reachable. exports_containers.rs +17 touches ONLY
  dict_of and PyDict_SetItem — the tuple-layout regions (~1560+,
  PyTuple_GetSlice) are untouched: NO isolation needed.

## Ground truth gained this round (all first-hand)

1. THE CRASH IS FULLY DECODED (lldb SBLaunchInfo script, 3/3 identical):
   `_multiarray_umath_exec -> initumath -> InitOperators ->
   PyUFunc_FromFuncAndDataAndSignatureAndIdentity ->
   add_and_return_legacy_wrapping_ufunc_loop ->
   PyArray_NewLegacyWrappingArrayMethod -> get_initial_from_ufunc ->
   PyArray_Pack` blr's through a word containing 0x50000c0000000
   (pc = 0xc0000000 = the tag's low 32 bits). x23 = slide+0x2f5218 =
   numpy's static `_LONG_Descr` (Int64) — the EXACT address R9 recorded.
   The static descr's unwired tail (file bytes = adjacent-static garbage;
   R9 ground truth) holds the immortal-refcnt TAG WORD where a CODE
   pointer belongs; numpy's Pack slot-walk transfers through it. The
   0x50000c0000000 family seen across R6/R7/R9 is ONE mechanism: the
   unwired STATIC descr tail, not a dying heap block.
2. CONSEQUENCE (this round's classification): the __common dict
   identity face is NECESSARY but NOT SUFFICIENT. With the dict face
   live, the probe holds at the classified OverflowError (numpy's own
   UBYTE safe_pyint stop, rc=0, deterministic — traced via
   APX_CE_TRACE: "[gh189] exec slot rc!=0: OverflowError: Python
   integer -1 out of bounds"). The wrap loop still packs the -1
   identity through the RAW static UBYTE/SIGNED descr; only a face
   that serves WIRED descriptor data for the statics (or reroutes the
   wrap's type_descrs to CPython's SIGNED ordering) can advance it.
3. The R9 faces (signed-scalar block mint + _PyObject_New descr arm)
   were re-applied on top of the dict face and REPRODUCED rc=139 3/3
   with the identical stop — the R9 stash note's warning stands: they
   require a WIRED-DESCR face first, not just registry identity. The
   signed-block mint's ob_type = meta+0x3a8 = the raw static whose own
   tail is unwired; discovery walks INTO the static and dies.

## Verdict (all first-hand)

- Dict-block face ALONE: probe rc=0, classified OverflowError stop
  (= baseline), ~1-in-20 sporadic SIGSEGV remains (unlatched in ~47
  runs; not gated on, not fixed). Suites: strdtype 11/0, addtype 10/0,
  numpyexec 11/0, numpy189 11/0, detach 10/0, values 53/53 (env -u
  CARGO_TARGET_DIR, fresh target-strd builds) — ALL >= baseline.
  COMMITTED (gate: baseline holds; the advance metric is unchanged, so
  the R9 faces could be re-tested honestly on top).
- R9 faces re-test WITH dict face: rc=139 3/3 — GATE NOT MET,
  re-stashed (`r9 faces re-applied for gate re-test`), no commit.

## NEXT stop (classified)

THE UNWIRED STATIC DESCR TAIL (numpy's own _LONG_Descr et al at
slide+0x2f5218): numpy's init REWIRES the static descrs in place on real
CPython (R9 ground truth: [descr+0x3c8] reads a heap pointer only after
wiring); on our image the tail keeps file-static garbage, and Pack's
slot walk transfers through it (pc=0xc0000000 with the refcnt tag in the
word). Priced faces, in order:
 (a) THE WIRING FACE: make _PyObject_New / the descr-instance
     allocation face WRITE the numpy descr-tail fields
     ([descr+0x3c8] dt_slots, [descr+0x3a8] self-singleton, +0x40 hash
     -1) into the STATIC descr blocks during numpy init — i.e. honor
     numpy's own rewiring writes instead of dropping them (find where
     numpy's stores into the static land on our image and why the
     values are wrong: likely the _multiarray_umath exec slot's writes
     through PyObject_GenericSetAttr-family land on a COPY of the
     static, not the .so data segment).
 (b) THE WRAP-ORDER FACE (R8's alternative): serve the wrap loop
     SIGNED descriptor ordering so the -1 identity packs through
     Int64, never reaching the UBYTE check — but this needs (a)'s
     wiring to survive the setitem walk.
Expected wall after (a): the same ndarray-machinery band (R4
forecast). The sporadic rc=139 in the dict-face-alone build is a
separate, unlatched thread — if it reproduces, latch it BEFORE (a).

## Files (this leaf)

- crates/ap-ce/src/exports_pyfunc.rs (+144: mint_layout_dict,
  pydict_block_registry, is_pydict_block, pydict_block_payload/_ns,
  pydict_block_sync_used, PYDICT_HEAD_BYTES=0x28) — COMMITTED
- crates/ap-ce/src/exports.rs (+25: PyDict_New block route,
  PyDict_SetItemString block route) — COMMITTED
- crates/ap-ce/src/exports_containers.rs (+17: dict_of block
  classify, PyDict_SetItem ma_used sync; tuple regions untouched) —
  COMMITTED
- crates/ap-ce/src/value_conv.rs (+10: to_value dict-block classify
  arm) — COMMITTED
- plans/antipythony/05-ecosystem-t2/NEXT-T5-SCALAR-R10.md (this file)
- crates/ap-run/src/ce_bridge.rs (+78) and
  crates/ap-ce/src/exports_t5small.rs (+44): R9 faces, RE-STASHED,
  gate failed (rc=139 3/3) — do not re-land before face (a).
