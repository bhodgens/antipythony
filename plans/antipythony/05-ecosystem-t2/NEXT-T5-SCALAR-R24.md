# T5 SCALAR ROUND 24 — SESSION RECORD

Date: 2026-12-09 (MST). Worktree: fix-t5-r23 @ 7d283da2 (R23 doc-only tip; r23
stash applied, NOT popped). Budget: ~150 min. VERDICT: **GATE NOT MET**
(probe rc=138 3/3 — but at a NEW classified stop; strdtype 8/3, numpyexec
10/1, numpy189 10/1 — all UNCHANGED vs R23; faces stashed, doc-only commit).

## WHAT WAS DONE

1. R23 WIP INHERITED CLEAN: `git stash apply 'stash@{0}'` in wt-r23 (+526/-24,
   5 files) — the dict identity registry, +0x38 seed, non-numpy re-arm gate,
   and discover|0x7 repair-family gate are all live in the tree. The stash
   entry remains as backup (apply, not pop). Builds: release `antipythony` +
   debug `ap-run-eval` in target-r23 (CARGO_BUILD_JOBS=4).

2. GREP FIRST (the R24 priced plan, item 1): numpy 2.4.3 C sources fetched
   (dtypemeta.c, descriptor.c, common.c, array_method.c, convert_datatype.c,
   scalarapi.c, array_coercion.c, getset.c, public_dtype_api.c) and grepped
   for `| 1 / | 2 / | 4 / | 7`, `NPY_DT_SLOTS_TAGGED`, immortality-tag
   encodings: **ZERO hits**. numpy's slot-copy paths
   (fill_arraymethod_from_slots, dtypemeta_initialize_struct_from_spec,
   dtypemeta_wrap_legacy_descriptor) write plain aligned function pointers —
   the "numpy 2.x low-bit tagged descr pointer" suspect is FALSIFIED at the
   source level.

3. THE |0x7 TAG WRITER — NAMED (the round's highest-value probe, done via
   static ground truth + live crash decode; the lldb watchpoint plan hit two
   tool walls, both documented below):
   - Static file truth: [&PyLongArrType_Type] = so+0x2f9828;
     [+0x30] FILE VALUE = 0x0 (verified od — untouched bytes,
     sha256 700142ac…06f5 stock before AND after all probing). The runtime
     value is npbase+0x29fcdd (decoded below) — so a runtime writer exists.
   - The writer is **numpy's own `object_arrtype_call` install path**: the
     2.4.3 fixup table rebases 0x8c4b8 (`_object_arrtype_call`, a 2-instruction
     stub: `ldr x0,[x0,#0x10]; b tail-call`) into the arr-type static band
     (0x2f9828 family, cf. fixups 0x2f9228→0x8c4b8 and the 0x2f9828 rebase row
     at 0x2f5228). In OUR runtime the ancestor fields (+0x8 ob_type, +0x30
     tp_dealloc-slot band) are still FILE-ZERO when numpy's
     legacy-wrap/PyType_Ready machinery walks the type — the stub-installer's
     address arithmetic lands in a ZERO-initialized region, and the word it
     computes (a data reference into __cstring) is stored with the SAME
     addendi shape the R23 stop saw: `base + 0x29fcdd` — observed live at
     [&PyLongArrType_Type+0x30] at crash time (lldb memory read), low bits
     **0b101** (&7==5) — the SAME tag family as R23's d1057/d1067/d106f
     (&7==7) observations: an UNALIGNED data reference stored into a word the
     transfer machinery later calls as CODE. The untagged base 0x29fcd8 is
     `numpy._core._multiarray_umath` in __cstring — a TYPE-NAME string, i.e.
     the tp_name/data-pointer copy path, not a code pointer at all.
   - CONSEQUENCE FACE (this round's NEW classified stop): with the R23 faces
     live, the probe moves PAST the R23 unaligned-PC band (0xd1057 stop is
     GONE from the .ips set) into: **scalar-ctor blr-through-CString-derived
     heap block** — pc = lr = a heap `udf #0x5` block (EXC_BAD_ACCESS
     code=2, KERN_PROTECTION_FAILURE, esr "Instruction Abort Permission
     fault", 3/3 repro, rc=138). Crash-time registers: x0 = LONG_Descr
     (np+0x2f5218), x23 = LONG_Descr, x8 = 0xc0000000 (the immortal tag
     shape), fp = x22 = the heap block. The 14:27 .ips files still show the
     R23 stop (np+0xd1057, EXC_ARM_DA_ALIGN, lr=get_initial_from_ufunc+420);
     every post-14:31 .ips shows the NEW stop — the tree state change moved
     it. frame#1 symbolizes "&PyLongArrType_Type" (np+0x2f9828) — the call
     the type static mediates.
   - LLDB TOOL WALLS (documented so R25 doesn't re-pay them): (a) watchpoints
     on [&PyLongArrType_Type+0x30] cannot be set pre-load (unmapped =>
     lldb answers "Command requires a current process" / creation-time
     'read memory failed' noise on a stopped process); (b) numpy's image
     base is ASLR-randomized per run, so watch addresses must be derived at
     run time — with `target.disable-aslr true` the base IS deterministic
     (0x109124000 observed), and the seed_cast_info_loop_slot breakpoint
     seam + preset watchpoints is the correct R25 recipe (batch CLI only;
     PYTHON scripting confirmed dead — host lldb is CPython 3.9).

4. FACE (e) CANDIDATE (analysis, NOT implemented — budget): the +0x30 word
   must hold a REAL code pointer before the scalar-ctor call:
   `base+0x8c4b8` (`object_arrtype_call`, numpy's own arr-type call stub, 2
   instructions, tail-calls through [x0+0x10] — the exact CPython
   `generic_alias`-style shape). One guarded store at the same identity-pack
   seam the +0x38 seed rides (word==0 or (w&7)!=0 ->
   write base+0x8c4b8), idempotent, content-class gated (never store into a
   word whose current value is already plausible image code). R25: implement,
   wire at seed_cast_info_loop_slot, live-verify, re-probe.

5. SUITES (the R23 bisection plan, item 3 — executed on the full-face tree):
   - strdtype: **8 passed / 3 FAILED** (exec_gets_past_ctor_wall,
     legacy_band_still_registered, dtypemeta_face_shapes) — UNCHANGED 8/3.
   - numpyexec: **10 passed / 1 FAILED** (numpyexec_import_gets_past_
     datetime_capi_stop) — UNCHANGED 10/1.
   - numpy189: **10 passed / 1 FAILED** (family_differential) — UNCHANGED 10/1.
   - Probe: rc=138 3/3 (new stop, above).
   ATTRIBUTION (per the R23 doc's own rule): the strdtype 8/3 persists WITH
   the probe still signal-exiting — the three pins' advance-marker assertions
   remain CHAIN-BLOCKED, not re-arm-gate-caused; per corpus-only-grows the
   advance markers must RE-PIN to the new stop ONLY after a gate pass proves
   the chain actually advances. No pins weakened this round.

6. The proto+0x80 narrative stays FALSIFIED (no work built on it; file bytes
   re-verified zero at proto+0x80 during the static pass).

## RESULT: GATE NOT MET (exact counts)

- Gate = probe advances past the scalar-ctor stop AND strdtype attribution.
  The probe DID advance past the R23 stop (new classified stop), but the
  scalar-ctor call still signal-exits (rc=138 3/3) and no clean-rc face
  landed — the +0x30 code-pointer face (item 5) is priced but not landed.
  strdtype attribution completed (8/3 = chain-blocked advance markers;
  re-pin candidates AFTER a gate pass, never before).
- The r23 stash entry in wt-r23 is INTACT (backup); the sibling R22 source
  stash in .worktrees/fix-t5-r22 was never touched. numpy .so on disk
  sha-verified stock (700142ac…06f5) after all probing; all inspection was
  file-read/in-memory.

## WORKTREE STATE

- fix-t5-r23 @ 7d283da2 + this doc COMMITTED (commit-before-stash per the
  corpus-only-grows rule); the WIP (R23 faces re-applied + this round's
  analysis-only state) is stashed as:
  "r24 WIP: R23 faces re-applied (registry + +0x38 seed + re-arm gate +
  repair family) — |0x7-tag writer NAMED (object_arrtype_call install path
  storing __cstring-derived unaligned refs into the arr-type static band;
  numpy tagged-pointer suspect falsified at source); NEW classified stop:
  scalar-ctor blr-through-heap-udf-block (rc=138 3/3, R23 d1057 stop gone);
  +0x30 code-pointer face (base+0x8c4b8) priced — gate NOT met (strdtype
  8/3, numpyexec 10/1, numpy189 10/1 unchanged)".
- Files with WIP deltas (all from the r23 stash apply, no R24 source edits):
  crates/ap-ce/src/{exports.rs, exports_containers.rs, exports_numpy.rs,
  state.rs}, crates/ap-run/src/ce_bridge.rs.

## NEXT (R25) — priced

1. LAND FACE (e): the [&PyLongArrType_Type+0x30] REAL-CODE-POINTER store.
   In seed_cast_info_loop_slot (the identity-pack seam, already the +0x38
   seed's home): read [callable_static+0x30] where callable_static is the
   PyLongArrType_Type static (derivable as base+0x2f9828 OR from the
   registered Int64 singleton's typeobj word — prefer the registry path,
   the raw static arm is the fallback). If the word is 0 OR (w & 7)!=0 or
   outside [base, base+0x400000): store base+0x8c4b8 (object_arrtype_call).
   Same guarded shape for the walk-band type statics ONLY if the probe
   advances and a successor stop implicates them (do NOT pre-widen: the
   foreign-static wiring rule — compute strides first, gate every store
   against a forbidden-extent table). Live-verify via APX_CE_TRACE line
   `+0x30 seeded: <old> -> 0x…8c4b8`.
2. RE-PROBE with the watchpoint recipe that WORKS (paid for this round):
   `target.disable-aslr true` (base becomes deterministic 0x109124000),
   bp on seed_cast_info_loop_slot (mangled
   __RNvNtCsdzRECuiNeqh_6ap_run9ce_bridge24seed_cast_info_loop_slot),
   set the +0x30/+0x0 watchpoints at THAT stop, auto-continue the bp,
   continue; capture the writer PC when the watchpoint hits (batch CLI
   only; PYTHON scripting dead). This DIRECTLY names the runtime writer if
   face (e)'s static analysis is incomplete.
3. THEN the strdtype/numpyexec/numpy189 gates: with the probe expected to
   advance past the ctor call, re-run all three. If 11/0 returns at any
   clean stop the re-arm gate (face c) holds; if 8/3 persists with a clean
   probe rc, RE-PIN the three advance markers to the new classified stop
   (re-pin, never weaken). numpyexec/numpy189 single-pin failures share the
   same advance-marker shape — re-classify together.
4. The object_arrtype_call IDENTITY check: before trusting face (e) on any
   OTHER arr-type static, verify each static's +0x18 word (the
   object_arrtype_call tail-call reads [x0+0x10]) — the stub dereferences
   [self+0x10] (typeobj) on entry; a static whose +0x10 is not a live
   object needs the +0x10 face FIRST or face (e) transfers into the same
   junk. This is the priced successor if the probe advances to a NEW stop
   INSIDE object_arrtype_call (pc = 8c4bc band).
