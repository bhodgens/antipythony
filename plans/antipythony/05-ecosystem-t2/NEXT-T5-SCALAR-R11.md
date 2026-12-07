# NEXT-T5-SCALAR round 11 — face (a) IMPLEMENTED and GROUND-TRUTHED: the
# static descr tails are now WIRED on our image (bulk deferred pass over
# all 21 registered DTypeMetas at the identity-pack entry; +0x3a8 self,
# +0x3c8 live dt_slots, +0x8 = the meta). The R9 faces re-landed on top
# still regress the probe to rc=139 3/3 — but the crash has MOVED PAST the
# wired walk (the descr-tail blr is structurally gone; the crash is at the
# NEXT wall, most likely the stale __common subtype walk). GATE NOT MET
# (the OverflowError stop did not advance); stashed per discipline, no
# code commit. Baseline re-verified green after the stash.

Date: 2026-12-07. Branch fix-t5-strdtype @ e3e9854f (worktree
~/.git/worktrees/fix-t5-strdtype, CARGO_TARGET_DIR target-strd,
CARGO_BUILD_JOBS=4). Working tree CLEAN at close; all r11 work in
stash@{0} ("r11 face (a) wiring (bulk deferred, ob_type incl) + R9 faces
re-landed; probe rc=139 3/3 — crash past the wired walk (next wall:
stale __common subtype walk); gate not met") — exports_dlopen.rs +21,
state.rs +100, ce_bridge.rs +87 (incl. the R9 faces re-applied).

## THE FACE (a) ANSWER (all first-hand, this session)

1. WHERE NUMPY'S IN-PLACE REWIRING STORES GO ON OUR IMAGE: NOWHERE.
   Ground truth by direct probe (env-gated dladdr dump in
   dlopen_and_run_pyinit, since removed): after the _multiarray_umath
   exec slot completes, the static descr tails are BYTE-IDENTICAL to the
   .so file — [static+0x3c8] = base+0x301510 (&PyArrayDescr_TypeFull,
   the file's unrelocated neighbor-static word, rebased only) and
   [static+0x3a8] = 0. R10's hypothesis (stores landing on a copy /
   COW) is DISPROVEN: the stores never execute.
2. REAL-CPYTHON GROUND TRUTH (ctypes live probes under python3.14 +
   numpy 2.4.3, /Users/caimlas/.venv): id(np.dtype("int64")) ==
   dladdr-base + 0x2f5218 EXACTLY (the raw static IS the descr), AND
   post-import [static+0x3a8] = 0x106602968 (HEAP canonical singleton,
   immortal-tagged) and [static+0x3c8] = 0x7792a9400 (HEAP dt_slots;
   deref word1 = the meta). numpy's init writes heap words INTO the
   0x78-spaced static band — deliberate, UB-tolerant tail wiring.
3. THE FACE IMPLEMENTED (state.rs): wire_dtypemeta_static_tail(block) —
   per recorded DTypeMeta: singleton = [meta+0x3a8] (the static), slots
   = [meta+0x3c8] (live dt_slots); stores [singleton+0x3a8] = singleton,
   [singleton+0x3c8] = slots, AND [singleton+0x8] = block (ob_type: real
   numpy's Py_SET_TYPE(descr, dtype_class) — another dropped store; the
   Pack setitem walk dereferences descr->ob_type->dt_slots[0x30]).
   Plausibility gate (8-aligned, >0x10000, high-word 0) — live-crash
   grounded (the first gate-less build str'd through 0x72616c616373241a
   = ASCII name-tail garbage: some recorded blocks are NOT dtypemetas).
   Bulk: wire_numpy_static_descr_tails() over the registry, called ONCE
   (OnceLock) from scalar_type_ctor_value entry (ce_bridge) — the first
   identity-pack scalar-type call: registrations complete AND numpy's
   early set_typeinfo walks done.
4. EAGER-WIRING LESSON (cost one 3/3 regression): wiring at record time
   (note_dtypemeta_class) Bus-errors 3/3 INSIDE numpy's set_typeinfo
   (ldr [x8+0x1a8] of tagged garbage) — set_typeinfo interleaves with
   the wrap band and reads static words my +0x3a8 store overwrites.
   DEFERRED (first-Pack-entry) is the correct phase; verified no Bus
   error at the deferred face (wiring dumps 21 statics, chain proceeds
   to the OverflowError stop with R9 faces OFF).

## GATE (all first-hand, release target-strd, mtime-verified)

- Wiring face ALONE (no R9): probe rc=0 3/3 at the classified
  OverflowError stop (wiring live — [descr-wire] bulk pass over 21
  blocks; no behavior change visible at the stop because the identity
  classification is unchanged — face (a) alone is necessary-not-
  sufficient, exactly as R10 priced).
- Wiring + R9 faces: rc=139 3/3. The signed-block mint FIRES
  (SCALAR-CTOR signed-block n=0 type=0x…828 = the real scalar-type
  static) — the crash is PAST the old static-tail blr (the wired
  dt_slots/discover chain ran; pc = 0xc0000000 via a blr through a
  0x50000c0000000-tagged word again, but now reached with the walk
  alive — the R9 stale-__common subtype walk is the leading suspect,
  unverified within budget).
- GATE NOT MET (stop did not advance past OverflowError). Stashed; no
  commit. Baseline re-verified: probe rc=0 3/3 at the classified stop
  (binary rebuilt 01:29 post-stash).
- The ~1-in-20 sporadic crash: NOT latched (2/12 standalone on the
  baseline binary this session — more frequent than R10's ~1-in-47
  estimate; lldb-attached runs never reproduce it, 6/6 clean).
  Unresolved.

## NEXT stop (classified)

The identity-pack chain now runs: signed-block answer → discover reads
the WIRED static tail → slots[0] discover → singleton — and dies in the
subtype/typecheck walk against numpy's `_global_pytype_to_type_dict`
(the __common cache at so+0x32c9c8, R7/R9/R10's stale-pointer face).
Priced faces:
 (a) IDENTITY-STABLE __common: the dict face (R10) minted layout-backed
     dict BLOCKS for PyDict_New, but the cache entries stored via
     PyDict_SetItem may still route a CeObject token; dump the cache
     word at wire time (the r11 stash has the probe scaffolding: base =
     LONG static - 0x2f5218, cache = base+0x32c9c8) and make the stored
     value the identity-stable dtypemeta block.
 (b) If the cache is clean, trace the ACTUAL faulting walk (the r11
     crash is past the tail; get lr/x23 via a breakpoint at PyArray_Pack
     — the CLI register-read plumbing in /tmp/lldb_*.py needs a working
     frame-0 register dump after the blr; lldb script-mode Launch lost
     the crash stop this session — use `process attach` or bp-then-run).
Expected wall after: ndarray-machinery / SetItemObject (R4 forecast,
unchanged). exports_containers.rs untouched throughout r11.

## Files (stash@{0}, this round)

- crates/ap-ce/src/state.rs (+100: wire_dtypemeta_static_tail with
  plausibility gate, wire_numpy_static_descr_tails bulk pass)
- crates/ap-run/src/ce_bridge.rs (+87: the OnceLock bulk-wire hook at
  scalar_type_ctor_value entry; the R9 signed-block face re-applied)
- crates/ap-ce/src/exports_t5small.rs (+44: R9 _PyObject_New descr-
  instance arm, re-applied via stash apply)
- crates/ap-ce/src/exports_dlopen.rs (+21: env-gated descr-tail dump —
  the probe harness that produced ground truth items 1–2; kept gated,
  removable)
- plans/antipythony/05-ecosystem-t2/NEXT-T5-SCALAR-R11.md (this file)
