# T5 SCALAR ROUND 27 — SESSION RECORD

Date: 2026-12-09 (MST). Worktree: **fix-t5-r27** @ 585be7a1 (the R26 doc tip;
the repo-global r26 stash applied BY NAME — subject-verified "On fix-t5-r23:
r26 WIP:" before applying; applied NOT popped; stash@{0..4} r26..r22 backups
all intact). Budget: ~150 min. VERDICT: **GATE NOT MET** (probe rc=138 4/4
in every arm; suites unchanged; the priced decref-site namer produced a
DEFINITIVE NEGATIVE — no our-side ce_xdecref crossing touches the numpy
descr band before the stop — plus a NEW GuardMalloc-classified earlier-stop
finding; faces stashed, doc-only commit on fix-t5-r27).

## WHAT WAS DONE

1. FRESH WORKTREE PER THE ROUND BRIEF (wt-r23 is a sibling's dirty WIP —
   untouched): `git worktree add /Volumes/tmp/wt-r27 -b fix-t5-r27
   origin/fix-t5-r23`. The cargo redirect in .cargo/config.toml is RELATIVE
   (target-r20) → a fully fresh target dir scoped inside the worktree
   (~verified; root disk never touched). Both profiles rebuilt: release
   antipythony + dev ap-run-eval. numpy .so sha256 700142ac… verified
   stock before AND after all probing.

2. FACE (g) — THE PRICED IN-RUNTIME DECREF-SITE NAMER (primary
   instrument, no lldb): an env-gated trace in ce_xdecref
   (APX_CE_DECR_TRACE; separate from APX_CE_TRACE so the noisy default
   trace doesn't drown it). Fires when the DECREF handle resolves (a)
   inside the numpy static descr band [base+0x2f4ed0, base+0x2f5900],
   (b) == LONG_Descr (base+0x2f5218), (c) a registry-known singleton
   descr (any dtypemeta_class_blocks +0x3A8 tail), (d) any block whose
   ob_type == &PyArrayDescr_TypeFull (base+0x301510, nm-TRUE), or (e) any
   block whose word0 is inside the numpy image (descr-identity-linked
   re-mints). On fire it prints the handle, live rc, match reasons, and a
   backtrace-lite (the stable Backtrace Display form filtered to our
   frames — the unstable frames()/symbols() API E0599'd on this
   toolchain). A one-shot ARMED canary line distinguishes a zero-hit run
   from a dead gate.

3. INSTRUMENT VALIDATION: the canary prints on the probe run (armed 1/1);
   during numpy's full import a large population of ce_xdecref calls
   flows through ce_bridge (foreign-consumer traffic) — the instrument
   demonstrably gates and reports. The w0-in-image arm alone captures
   every numpy-linked block; the descr-band arms cover the priced band
   exactly as written. A tagged-value caveat is recorded: only LONG and
   the +0x3A8 registry tails are compared EXACTLY (a tagged descr
   pointer like LONG|0x7 would evade `a == ld` — noted for R28; the
   w0-in-image arm would still catch the referent block itself).

4. **THE DEFINITIVE NEGATIVE (the round's root-cause result)**: across
   3/3 instrumented probe runs reaching the rc=138 stop
   (trace-only + face(f)+face(h) + noface_f variants), **ZERO descr-band
   DECREFs fired** — no Py_DecRef crossing our FFI seam ever resolved to
   LONG_Descr, any static band descr, any registry singleton, any
   TypeFull-typed block, or ANY numpy-image-linked heap block, from
   process start to the crash. Combined with the exhaustively verified
   geometry of our own decref surface (ce_xdecref's ONLY entries are the
   Py_DecRef FFI shim, PyBuffer_Release, and a #[cfg(test)] call; no
   hidden drop paths, no GC edge into ce_xdecref), the R26 class-level
   answer upgrades to a NAMED-CLASS exclusion: **the decref that
   dispatches gentype_dealloc on LONG_Descr's shape CANNOT be flowing
   through our ce_xdecref.** The remaining suspects narrow to (i) numpy
   machine code reaching Py_DecRef/ob_decref through a fixup-bound
   symbol resolution OUR dlopen/dyld contract shaped (the statics are
   __DATA_CONST — dyld private-automatically applied fixups vs real
   CPython's lazy bindings; a refcnt decrement CAN still live behind an
   unexamined fixup row), or (ii) the gentype_dealloc ENTRY itself is
   mis-attributed — i.e. the R25 `blr [x0+0x30]`-with-x0=LONG_Descr
   crash shape is a TYPE-WALK entry, not a dealloc entry: +0x30 is
   tp_dealloc only in the PyTypeObject layout, but numpy's dt_slots /
   ArrayMethod descriptor structs ALSO carry callable words at small
   offsets; a walk that ldr's [descr+0x30] as a METHOD pointer and
   blr's it lands in gentype_dealloc (which then brs [x8+0x10] with
   x8=[LONG_Descr+8]) without any DECREF ever happening. Suspect (ii)
   is now the PRICED hypothesis (see R28) — it explains every recorded
   register shape with NO our-side refcount involvement.

5. FACE (h) — THE PRICED INVERTED HEAP-BLOCK +0x30 SEED (last-resort
   fix, landed + A/B'd): at the identity-pack seam
   (seed_cast_info_loop_slot), seed base+0x10254c (arraydescr_dealloc,
   nm-TRUE file code) into [ [LONG_Descr+8] + 0x30 ] — the HEAP block's
   own tp_dealloc slot — content-class gated (only when the word is 0 or
   outside-image: never a word numpy itself filled; the static's own
   +0x30 already holds arraydescr_dealloc from the file fixup so the
   gate is a no-op on it by construction). An A/B env gate
   (APX_CE_R27_NOFACE_F) kills face (f) (the R26-refuted symptom-mask,
   kept only for reproduction parity) so the (h)-only answer is
   readable. RESULT: face (h) fires 1/1 per run (the block's +0x30 word
   IS 0 live — numpy never filled it), in BOTH arms — and the probe
   STILL stops at the SAME SCALAR-CTOR signed-block band: rc=138 4/4
   ((f)+(h)) and 4/4 ((h)-only). **The +0x30 inversion is REFUTED as a
   fix**: seeding arraydescr_dealloc into the heap block's +0x30 does
   not advance the chain — the crashing transfer does not consume
   [LONG_Descr+8]+0x30 as a tp_dealloc slot (or consumes it at a
   different block than the one our seam sees live). This also
   independently CORROBORATES suspect (ii): the crash shape is a
   non-dealloc walk, not a real dealloc.

6. GUARDMALLOC FALLBACK (priced second instrument; bare binary, NO
   lldb): DYLD_INSERT_LIBRARIES=/usr/lib/libgmalloc.dylib — the fault
   RELOCATES: rc 138 → **139 (SEGV) EARLIER, during stdlib import
   (ensure_loaded(math) is the last emitted line; before any numpy
   seam)**, 5/5 across (f)/(f)+(h)/noface_f arms. The relocated crash's
   .ips landed at
   ~/Library/Logs/DiagnosticReports/antipythony-2026-12-09-191610.ips
   (17512 bytes, parentProc-matched) — but the decode READ WAS
   USER-DENIED this session (leaf-agent denial, per the standing rule).
   Per protocol the .ips PATH is saved here for the parent to read; the
   libsystem_malloc top-frame rule says this earlier fault is an OOB
   write/free in our OWN import path (stdlib loading), INDEPENDENT of
   the numpy descr chain — a NEW classified stop for the parent to
   route (it reproduces bare, no lldb needed: any GuardMalloc run of the
   release binary + this probe).

7. SUITES (both profiles rebuilt before any run; release binary
   exercised; load kept < 8, sibling lane co-running at jobs=4):
   - strdtype: **8 passed / 3 FAILED** (exec_gets_past_ctor_wall,
     legacy_band_still_registered, dtypemeta_face_shapes) — UNCHANGED.
   - numpyexec: **10 passed / 1 FAILED**
     (numpyexec_import_gets_past_datetime_capi_stop) — UNCHANGED.
   - numpy189: **10 passed / 1 FAILED** (family_differential) —
     UNCHANGED.
   - Probe (min numpy import): rc=138 in every non-GuardMalloc arm
     (4/4 (f)+(h); 4/4 (h)-only; 3/3 with the face-(g) trace on —
     trace-only never perturbs). Same R26-classified stop (last seam
     line = `SCALAR-CTOR signed-block n=0`). No clean exits, no 2722
     anomalies this round.
   - Pins: NOT re-pinned (corpus-only-grows; the three advance markers
     remain chain-blocked — no gate pass occurred).
   - numpy .so UNTOUCHED: sha256 700142ac… verified after all runs.

## RESULT: GATE NOT MET (exact counts)

- Gate = probe advances PAST the gentype_dealloc/heap-udf stop AND the
  exact decref site is named. The probe did NOT advance (rc=138 in every
  arm). The decref site is named at EXCLUSION level: our ce_xdecref
  NEVER sees a descr-band handle (zero hits 3/3 instrumented runs,
  instrument-armed canary verified) — the priced in-runtime instrument
  is exhausted; the site is behind a dyld fixup binding or the stop is
  not a dealloc at all (suspect (ii), priced R28). Face (h) — the priced
  inverted fix — is A/B-refuted (fires, no effect, 4/4 + 4/4). Face (f)
  remains dead (kept stash-parity only, off in the (h)-only arm). Per
  the signal-exit rule: faces stashed, doc-only commit on fix-t5-r27,
  never commit a crashing state.

## WORKTREE STATE

- fix-t5-r27 @ this doc commit (doc-only). The round's faces (the
  inherited r26 WIP re-applied + face (g) ce_xdecref trace + face (h)
  inverted +0x30 seed + the APX_CE_R27_NOFACE_F A/B gate) are stashed as
  "r27 WIP: ..." from THIS worktree (see the stash subject for findings).
- The repo-global stash chain r22..r26 (stash@{1..5} after the r27
  push-order insert) ALL INTACT — never popped, never dropped.
- Probe artifacts moved OFF the worktree to /Volumes/tmp/r27_probe/
  (never committed). NO probe files named after stdlib modules.
- NEW crash evidence for the parent:
  ~/Library/Logs/DiagnosticReports/antipythony-2026-12-09-191610.ips
  (GuardMalloc-relocated earlier stop, stdlib import band; user-denied
  to this leaf — parent reads it).

## NEXT (R28) — priced

1. SUSPECT (ii) FIRST — THE +0x30 WALK-ENTRY DECODE (cheap, in-runtime):
   the crash `blr [x0+0x30]` with x0=LONG_Descr entering gentype_dealloc
   need not be a dealloc at all. Instrument the PRECISE moment: an
   env-gated dump AT the seam of the descriptor words numpy actually
   consumes — read [LONG_Descr+0x30] LIVE at the seam (we never printed
   it; the file value base+0x10254c = arraydescr_dealloc was read from
   the FILE, but the LIVE word after our wire faces ran may differ —
   print it every seam pass), plus [LONG_Descr+0x38..0x60]. If the live
   +0x30 is NOT base+0x10254c, name what wrote it (our wire faces only
   write +0x8/+0x3a8/+0x3c8 — a live non-file +0x30 would name a NEW
   writer, likely numpy's own wrap via a fixup-bound path).
2. THE FIXUP-ROW AUDIT (suspect (i), cheap, file-read only): dump every
   dyld fixup chain whose bind target lands in the gentype_dealloc /
   _Py_Dealloc / ob_decref neighborhood (rebase/bind opcodes in the
   .so's LC_DYLD_INFO chains — python-stdlib decode of the load
   commands; authorized file reads only, sha-verified). Any chain that
   binds a DECREF-shaped import into numpy's statics names the foreign
   writer R26/R27 could not see.
3. THE .ips DECODE (GuardMalloc relocated stop): the parent reads
   antipythony-2026-12-09-191610.ips (JSON from line 2, parentProc
   match) — the libsystem_malloc top frame names the earlier OOB
   writer; that is a SEPARATE bug class from the scalar chain (stdlib
   import path) and may be its own leaf.
4. IF (1) shows the live [LONG_Descr+0x30] IS arraydescr_dealloc at the
   seam: the blr entry is a METHOD-table walk consuming a DIFFERENT
   descriptor (x0 = LONG_Descr only at the SECOND frame). Price an
   in-runtime lr/x30 capture: a tiny env-gated wrapper is impossible
   without the FFI seam (numpy calls numpy) — price a one-shot DYLD
   interposing face instead: DYLD_INSERT a 20-line dylib interposing
   `gentype_dealloc` is impossible (static), but interposing
   `_Py_Dealloc`/`Py_DecRef` AT THE DYLD LEVEL catches every fixup-bound
   decref call site numpy makes (no lldb needed; the interposer prints
   the RETURN ADDRESS = the exact callsite, then tail-calls the real
   decref). This is the only remaining instrument that can name a
   non-our-code decref callsite given the lldb wall.
5. Face (f) stays DEAD. Face (h) stays REFUTED (do not re-price without
   the (1) evidence). The face-(g) trace stays LANDED but env-gated OFF
   (zero-cost when unset — the gate reads the env once per call; keep
   or drop freely in the next WIP).
