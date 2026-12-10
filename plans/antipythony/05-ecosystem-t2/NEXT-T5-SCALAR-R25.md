# T5 SCALAR ROUND 25 — SESSION RECORD

Date: 2026-12-09 (MST). Worktree: fix-t5-r23 @ c3800aa4 (R24 doc-only tip;
r24 stash applied, NOT popped). Budget: ~150 min. VERDICT: **GATE NOT MET**
(probe rc=138 3/3 — SAME classified stop, now FULLY DECODED to its transfer
chain; strdtype 8/3, numpyexec 10/1, numpy189 10/1 — all UNCHANGED; faces
stashed, doc-only commit).

## WHAT WAS DONE

1. R24 WIP INHERITED CLEAN: `git stash apply 'stash@{0}'` in wt-r23 (+526,
   5 files). Both profiles rebuilt in target-r23 (CARGO_BUILD_JOBS=4).

2. FACE (e) LANDED at the priced seam (seed_cast_info_loop_slot,
   ce_bridge.rs): registry-path static resolution (Int64 DTypeMeta ->
   singleton @+0x3A8 -> typeobj @+0x10) with the nm fallback
   (base+0x2f9828); +0x10 LIVE pre-check before any store; content-class
   gate (0 / &7!=0 / outside [base,base+0x400000) => store
   base+0x8c4b8); trace line `+0x30 seeded: …`; idempotent; NO
   pre-widening to the walk band.

3. FACE (e) GATED OFF ON THE LIVE IMAGE — correctly. Trace
   (APX_CE_TRACE): `+0x30 SKIP: static +0x10 not live (0x0) — stub would
   fault`. BOTH the registry singleton's typeobj word AND the nm static's
   +0x10 read 0x0 at the identity-pack seam. object_arrtype_call loads
   [x0+0x10] on entry — seeding the stub against a 0/+0x10 would re-create
   the crash one frame deeper. The +0x10 face (wire the static's ob_type
   first) is now the PREREQUISITE, priced below.

4. THE WATCHPOINT RECIPE — REPAIRED and the WRITER QUESTION CLOSED.
   R24's recipe assumed `disable-aslr` pins numpy's base (0x109124000).
   MEASURED THIS ROUND: it does NOT — 10+ lldb runs under
   `settings set target.disable-aslr true` produced a DIFFERENT numpy
   base every run (0x10909c000/0x109138000/0x109134000/0x109164000/…).
   Batch-CLI-only workarounds paid this round: (a) lldb's expression
   evaluator MIS-SLIDES symbol arithmetic on this host
   (`(char*)&PyLongArrType_Type + 48` evaluated to non-canonical
   0x10919d333/&7==3 — do not trust slide+addend expressions);
   (b) plain `&PyLongArrType_Type` DOES resolve correctly (verified
   against image-list base); (c) a watchpoint literal must therefore be
   derived from the SAME run's `image list` line — a two-RUN shell
   recipe (run A prints the base, run B watches base+0x2f9858), which
   still races the per-run slide. DESPITE this, the watchpoint question
   is CLOSED by direct crash-stop memory decode (self-consistent runs):
   - AT THE SEED STOP: [&PyLongArrType_Type+0x30] = 0x0 (matches S11);
     [LONG_Descr+0x3c8] = 0x0 pre-wire.
   - AT THE CRASH STOP: [static+0x30] = np+0x8d334 = **_gentype_dealloc**
     (nm ground truth; real, ALIGNED numpy code: `ldr x8,[x0,#8]; ldr
     x1,[x8,#0x10]; br x1`). NOT the R24 read (base+0x29fcdd, &7==5) —
     the R24 "unaligned __cstring ref at +0x30" premise is FALSIFIED on
     the live seam (R24's lldb read was likely mis-slid; its own recipe
     assumed the deterministic base that this round proves wrong).
   - The failing transfer: `blr [x0+0x30]` with x0 = LONG_Descr enters
     gentype_dealloc, which loads x8 = [LONG_Descr+8] = a FOREIGN/HEAP
     block (crash-run live read: 0x8fa4de000, outside the image — our
     re-minted ob_type product), then `br [x8+0x10]` = 0x0/junk => the
     heap udf-block pc. FULLY DETERMINISTIC CHAIN, no runtime writer of
     +0x30 exists in the window: the value is the dyld FIXUP bind of
     numpy's OWN tp_dealloc-adjacent slot — real code, aligned, correctly
     bound. No writer to name.
   - CONSEQUENCE: face (e)'s content-class gate (never rewrite aligned
     in-image code) was CORRECT to also refuse this word had +0x10 been
     live. The priced repair was aimed at the wrong word: +0x30 is NOT
     junk; the broken link is [LONG_Descr+8] (the descr's ob_type chain
     the dealloc helper walks) and its [+0x10].

5. SUITES + PROBE (both profiles built; release binary exercised):
   - strdtype: 8/3 (exec_gets_past_ctor_wall, legacy_band_still_registered,
     dtypemeta_face_shapes) — UNCHANGED.
   - numpyexec: 10/1 (numpyexec_import_gets_past_datetime_capi_stop) —
     UNCHANGED. numpy189: 10/1 (family_differential) — UNCHANGED.
   - Probe: rc=138 3/3, SAME stop (pc=lr=heap udf block, frame#1 =
     np+0x2f9828+0x1a0 band, x0=x23=LONG_Descr, x8=0xc0000000,
     esr 0x8200000f instruction-abort).
   - Pins: NOT re-pinned. The corpus-only-grows rule re-pins only after a
     gate pass (probe advances with clean/suite-green); the probe still
     signal-exits at the same stop, so the three advance markers remain
     chain-blocked, not stale. No pins weakened.
   - numpy .so on disk UNTOUCHED: sha256 700142ac… verified stock after
     all probing (file reads + in-memory inspection only).

## RESULT: GATE NOT MET (exact counts)

- Gate = probe advances PAST the scalar-ctor blr stop with no suite
  regression. The probe did NOT advance (rc=138 3/3 at the same stop);
  strdtype 8/3 unchanged; no re-pin (per rule). Face (e) landed but is a
  live no-op (correct +0x10 skip). Value delivered: the stop is decoded
  to a NAMED 3-instruction chain with file+live evidence, and the R24
  +0x30 premise is falsified — R26 starts from a precise target.

## WORKTREE STATE

- fix-t5-r23 @ c3800aa4 + this doc COMMITTED (doc-only). The WIP (r24
  faces re-applied + the R25 face (e) code) is stashed as:
  "r25 WIP: R24 faces re-applied + face (e) landed at seed_cast_info_
  loop_slot (registry static + +0x10 live pre-check + content-class gate
  -> base+0x8c4b8); live-gated OFF (+0x10==0 at seam); watchpoint recipe
  REPAIRED (disable-aslr does NOT pin the numpy base on this host —
  per-run slide; two-run shell recipe; symbol+addend expressions
  mis-slide); crash chain DECODED: +0x30 = gentype_dealloc (real code,
  fixup-bound) -> br [x8+0x10] with x8=[LONG_Descr+8]=FOREIGN heap block,
  [+0x10]=0x0 => heap udf pc; R24 0x29fcdd-at-+0x30 premise FALSIFIED;
  suites unchanged 8/3/10/1/10/1, probe rc=138 3/3 — gate NOT met
  [unsafe-ok: doc-only commit, no code]" — no: doc-only COMMIT carries
  the faces? NO: faces stashed, doc committed (commit-before-stash rule).
- Probe artifacts (lldb batches, decode scripts) moved OFF the worktree
  to /tmp/r25_probe_files/ (never committed).

## NEXT (R26) — priced

1. FACE (f): REPAIR [LONG_Descr+8] (the descr's ob_type word). File
   truth: LONG_Descr's FILE ob_type word = 0x301510 = &PyArrayDescr_
   TypeFull (nm-verified; the fixup dyld should have bound). The live
   word at the seam is a FOREIGN heap pointer (the R12/R23 mint product).
   Face: in seed_cast_info_loop_slot (same seam), read w8 =
   [LONG_Descr+8]; if w8 is 0 or outside [base, base+0x400000): store
   base+0x2f1510 (PyArrayDescr_TypeFull). Content-class gated, idempotent,
   heap-store class (the static band write path is proven by faces
   (a)-(e)). Expected: gentype_dealloc's x8 becomes a REAL in-image type
   block; its br [x8+0x10] then transfers to PyArrayDescr_TypeFull+0x10.
2. PREREQUISITE-CHECK (priced with face (f), same probe run): read
   [PyArrayDescr_TypeFull+0x10] (np+0x2f1520) live BEFORE trusting the
   transfer — file word = 0x3ce54 (a mid-image ref). If the live word is
   not aligned image code, face (f) transfers into a second fault one
   frame deeper; in that case extend the face to seed +0x10 as well
   (target: numpy's real descr-type dispatch entry — resolve via the
   CPython PyTypeObject field map: +0x10 in a 3.14-era PyTypeObject is
   tp_name (char*), so br x1 through it CANNOT be right — the walk into
   gentype_dealloc may itself be a MIS-DISPATCH: verify who calls
   [x0+0x30] with x0=LONG_Descr (tp_dealloc slot is +0x30 in the classic
   layout) and whether the caller is OUR refcount path (a DECREF of
   LONG_Descr reaching 0 inside the identity-pack) rather than numpy's
   — lldb watchpoint on [LONG_Descr+0] (refcnt) write hits at the seam
   would name it; batch recipe: two-run shell recipe from this round,
   watching base+0x2f5218 with -s 8 write.
3. RE-PROBE + SUITES as this round; re-pin the three advance markers
   ONLY on a gate pass. numpyexec/numpy189 single-pin failures share the
   advance-marker shape — re-classify together on the pass.
4. If face (f) lands and the probe advances to a NEW stop inside
   gentype_dealloc's tail (pc = 8d334-band), price the +0x10 wire from
   the same lldb evidence; do NOT pre-widen the face to the whole static
   band (foreign-static wiring rule).
