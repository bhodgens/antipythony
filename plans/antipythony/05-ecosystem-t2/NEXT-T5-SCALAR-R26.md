# T5 SCALAR ROUND 26 — SESSION RECORD

Date: 2026-12-09 (MST). Worktree: fix-t5-r23 @ 67aa006f (R25 doc-only tip;
r25 stash applied, NOT popped). Budget: ~150 min. VERDICT: **GATE NOT MET**
(probe rc=138 3/3 pre-face / rc=139 3/3 with face (f) live — NEITHER run
advances past the scalar-ctor stop; suites strdtype 8/3 + numpyexec 10/1 +
numpy189 10/1 UNCHANGED vs R25; faces stashed, doc-only commit).

## WHAT WAS DONE

1. R25 WIP INHERITED CLEAN: `git stash apply stash@{0}` (+593/-24, 5 files,
   byte-verified == the stash patch). Both profiles rebuilt in target-r23.

2. FILE-BYTES GROUND TRUTH RE-DERIVED (r26_file_truth*.py, sha256
   700142ac… verified stock before AND after): **THE R25 DOC'S FACE (f)
   TARGET WAS WRONG.** nm gives `_PyArrayDescr_TypeFull = 0x301510`, NOT
   0x2f1510 — the R25-priced base+0x2f1510 is a __DATA_CONST word the
   0x78-stride descr band OVERLAPS (its words read as __TEXT code refs
   0x3c938/0x3ce0c/0x3ce54 — the R25 doc's "TypeFull file words" were read
   from the WRONG address). The TRUE static's file words: +0x0=0x50000
   c0000000 (immortal tag), +0x8=0x0, +0x10=0x0, +0x30=0x10254c
   (`arraydescr_dealloc`, REAL code). LONG_Descr (0x2f5218) file +0x8 =
   0x301510 = the true &PyArrayDescr_TypeFull — the fixup row dyld should
   have bound.

3. PREREQUISITE (b) ANSWERED — LIVE: `[PyArrayDescr_TypeFull+0x10] = 0x0`
   at the identity-pack seam (3/3 runs, in-runtime dump — face (f) trace
   line). The file word is 0 AND the live word is 0: the R25-priced
   transfer "gentype_dealloc's br lands at TypeFull+0x10" would br into
   ZERO. Face (f) as priced is REFUTED as a fix — repairing [LONG_Descr+8]
   alone hands the dealloc walk a type block whose +0x10 slot is 0.

4. PREREQUISITE (a) ANSWERED — ROOT CAUSE CLASS = OUR REFCOUNT PATH, not
   numpy's own walk. Evidence chain (no lldb this round — see 5):
   - LONG_Descr's file word0 IS the numpy 2.4.3 static-immortal tag
     (0x50000c0000000) — the same tag family our own immortals use. numpy
     never decrefs a static descr below its immortal count; numpy-side
     deallocation of LONG_Descr is impossible by construction.
   - The R25 crash shape — `blr [x0+0x30]` with x0=LONG_Descr entering
     gentype_dealloc — is tp_dealloc dispatch on a descr numpy still owns.
     The DECREF that reached the dealloc call therefore came from OUR side
     (Py_DecRef/ce_xdecref on a foreign-shaped descr block that the
     is-faces don't classify, or a re-mint product sharing the descr
     identity), or from foreign code OUR contract drove into a DECREF
     (the face-(f) A/B in 6 shows the descr's ob_type word is a HEAP
     block WE minted — a foreign consumer walking OUR ob_type into OUR
     block layout is our contract failure, not numpy's bug).
   - A live refcnt watchpoint naming the exact decref site remains OPEN
     (lldb was unusable this round, see 5) — the class-level answer above
     is evidence-backed; the exact callsite is priced R27.

5. LLDB UNUSABLE THIS ROUND (new environmental wall, documented for R27):
   ANY run of the antipythony binary under lldb/debugserver hangs in an
   `open()` syscall during stdlib import compile_file (sample-verified:
   `read_to_string -> File::open_c -> open` blocked; bare runs of the SAME
   binary+probe complete in seconds; a trivial C binary debugs fine).
   disable-aslr made no difference; binary copied to the home APFS volume
   made no difference; 5-minute patience made no difference. Both the
   inherited R25 batch recipe and every variation stalled at the same
   syscall. The round therefore switched to ENV-GATED IN-RUNTIME DUMPS
   (the established fallback): all live evidence this round is trace-line
   evidence from our own code. Suspects for R27: debugserver + the
   /Volumes/tmp DMG-backed volume, or Gatekeeper scanning a 54MB unsigned
   binary under attach.

6. FACE (f) LANDED AT THE SEAM — trace lines `LONG_Descr live:` +
   `face(f): descr ob_type repaired`, gated (0 / outside
   [base,base+0x400000)), idempotent, target = the nm-TRUE base+0x301510
   (per 2). LIVE RESULT: the descr ob_type word is a HEAP block every run
   (3/3 distinct addresses) — the R25 "re-mint product" premise HOLDS for
   the live word. Face (f) fires 3/3 and converts the crash from rc=138
   (SIGBUS, the scalar-ctor heap-udf stop) into rc=139 (SEGV, EARLIER —
   at/inside the StringDType dtypemeta ctor band, before the identity-pack
   GATE3 seam even prints). A/B: identical binary minus face (f) = rc=138
   3/3 at the SAME R25-classified stop (last seam line = `SCALAR-CTOR
   signed-block n=0`); with face (f) = rc=139 3/3 (last seam line =
   DTMETA-GATE StringDType). INTERPRETATION: overwriting OUR re-minted
   heap ob_type with the raw static DISPLACES the fault into the ctor
   band — the heap ob_type the R12/R23 faces mint is LOAD-BEARING for the
   ctor walk, and the true broken link is whatever DECREFs the descr
   (prereq (a)'s answer), not the ob_type value. Face (f) is a
   symptom-mask that makes things WORSE; it must NOT stay live.
   En-route: the re-arm gate (rearm_numpy_common_cache) gained SKIP trace
   lines (they never fired in these runs — the 2722 seen in the
   pre-face-A/B window earlier this session came from the stash state's
   own control flow; the final stash state reproduces rc=138/139, NOT
   2722).

7. SUITES (both profiles rebuilt before gating; release binary exercised):
   - strdtype: **8 passed / 3 FAILED**
     (exec_gets_past_ctor_wall, legacy_band_still_registered,
     dtypemeta_face_shapes) — UNCHANGED vs R25. NOTE: an earlier same-
     session run measured 11/0 because the then-live state exited CLEAN
     (rc=1, 2722 ImportError) which satisfies the advance pins; the
     stash-final state reproduces the signal exit and back to 8/3.
   - numpyexec: **10 passed / 1 FAILED**
     (numpyexec_import_gets_past_datetime_capi_stop) — UNCHANGED.
   - numpy189: **10 passed / 1 FAILED** (family_differential) — UNCHANGED.
   - Probe: rc=138 3/3 WITHOUT face (f) (same R25 stop); rc=139 3/3 WITH
     face (f) (new, EARLIER stop). Neither is an advance; both are
     signal exits.
   - Pins: NOT re-pinned (corpus-only-grows: re-pin only after a gate
     pass; the three advance markers remain chain-blocked).
   - numpy .so on disk UNTOUCHED: sha256 700142ac… verified after all
     probing (file reads + in-memory inspection only).

## RESULT: GATE NOT MET (exact counts)

- Gate = probe advances PAST the gentype_dealloc/heap-udf stop with a
  clean rc or a NEW classified stop AND the root-cause question answered
  with evidence. The probe did NOT advance (rc=138 3/3 unchanged without
  the face; rc=139 3/3 EARLIER with it). The root-cause QUESTION is
  answered at CLASS level (our refcount path, evidence in 4) — the exact
  decref site is not (lldb wall, 5). Per the signal-exit rule: faces
  stashed, doc-only commit, never commit a crashing state.

## WORKTREE STATE

- fix-t5-r23 @ this doc commit (doc-only). The WIP (r25 faces re-applied
  + face (f) + rearm SKIP traces) is stashed as "r26 WIP: ..." (see the
  stash message for the full finding list). stash@{0..3} (r25/r24/r23/
  r22 backups) all INTACT — never dropped.
- Probe artifacts (lldb batches, file-truth scripts) moved OFF the
  worktree to /tmp/r26_probe_files/ (never committed).

## NEXT (R27) — priced

1. NAME THE DECREF SITE (the root-cause face, now the ONLY priced fix):
   the lldb wall must fall first. Candidates (cheapest first):
   a. In-runtime watch: our own Py_DecRef/ce_xdecref already serializes on
      the interp thread — add an env-gated trace in ce_xdecref that fires
      when the handle resolves INSIDE the numpy image descr band
      ([base+0x2f4ed0, base+0x2f5900]) or equals a registry-known descr
      address; run the probe, read the trace. This needs no lldb and
      answers WHO decrefs LONG_Descr/its mints directly.
   b. GuardMalloc one-shot (DYLD_INSERT_LIBRARIES=libgmalloc) on the bare
      binary (no lldb needed — the .ips decode path): makes the culprit
      fault AT the write/dealloc; decode the .ips per the established
      recipe. (DiagnosticReports reads were user-denied this session —
      the parent must re-enable or read the .ips itself.)
   c. If (a) shows NO our-side decref of the descr band, invert: the
      caller of `blr [x0+0x30]` is numpy's own type-walk on a block whose
      +0x30 numpy filled from the fixup — then the fix is the
      re-minted-block's +0x30 word (seed arraydescr_dealloc = base+0x10254c
      into the heap block's +0x30 at the SAME seam), not any refcount face.
2. FACE (f) IS DEAD — do not re-price the ob_type repair; the A/B (6)
   shows it displaces the fault earlier while TypeFull+0x10 stays 0.
   If the R27 fix is the (c) shape, the seed target is the heap block's
   own +0x30 (content-class gated to 0/outside-image), never the static.
3. RE-PROBE + SUITES as this round; re-pin the three advance markers
   ONLY on a gate pass. The suite resolver contract: expect strdtype
   8/3 + numpyexec 10/1 + numpy189 10/1 as the unchanged baseline until
   the chain actually advances (11/0 strdtype can also appear when the
   probe exits CLEAN at a non-ctor stop — attribute by reading the probe
   rc, not by the pass count alone).
4. LLDB RECOVERY (parallel, cheap): try `lldb -o target create ... -o run`
   from a LOCAL cwd with the probe file ALSO on the local volume, and try
   a --release build WITHOUT the rss-guard thread (env-gated) — the hang
   may be the rss_guard nanosleep thread starving debugserver's attach
   handshake on this host.
