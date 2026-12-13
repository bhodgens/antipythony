# T5 SCALAR ROUND 29 — SESSION RECORD

Date: 2026-12-09 (MST). Worktree: **fix-t5-r29** branched at 7076e147 (the
gh #329 dangling ob_type/tp_base fix tip — the doubly-fixed lineage: gh
#328 tail-pad + gh #329 static-cell in-place fill). The repo-global r28
stash applied BY NAME (subject-verified "On fix-t5-r28: r28 WIP:" =
stash@{0}; applied NOT popped; entries r22..r27 all intact). Budget: ~150
min. VERDICT: **GATE NOT MET** (probe rc=138 3/3, the same classified
SCALAR-CTOR stop; suites UNCHANGED strdtype 8/3 + numpyexec 10/1 +
numpy189 10/1; stdlib_modules 60/60 + values 53/53; advance markers NOT
re-pinned) — but the priced question is ANSWERED DEFINITIVELY:

**THE +0x30 CALL-SHAPE IS DECIDED: NEITHER candidate shape as priced. The
word0-tag NEVER BECOMES A PC. The crashing transfer is Pack's OWN
compiler-inserted null/tag CHECK (`tbnz w8,#0x1f` + `brk #0x62`), whose
x0 is the MINT BLOCK — the crash is a BAD-INPUT crash (the mint block is
not a PyLongScalarObject numpy accepts), not a bad-CALLABLE crash.**

## WHAT WAS DONE

1. WORKTREE + STASH: as briefed. CARGO_TARGET_DIR pinned explicitly on
   every cargo call (the R28 trap respected); both profiles rebuilt
   (release antipythony + dev ap-run-eval); df checked (30G free).
   numpy .so sha256 700142ac… verified stock before AND after all runs.

2. RE-BASELINE (post-gh#328+#329, faces applied): probe rc=**138 3/3**
   — NOTE: the brief predicted the signal encoding might differ from
   R28's rc=-10; it is 138 (Bus error family) on THIS lineage, same
   classified stop (last seam line `SCALAR-CTOR signed-block n=0`).
   Attribution was by probe rc + last-line, per the brief. Suites:
   strdtype **8/3** + numpyexec **10/1** + numpy189 **10/1**,
   stdlib_modules **60/60**, values **53/53** — all baseline-matched.

3. THE R29 INSTRUMENTS (all env-gated; committed in the r29 WIP stash):
   - **Arm D** (`APX_CE_R29_DUMP` part 1): live arr-static slots at the
     seam — `[arr+0x8]=0`, `[arr+0x10]=0`, `[arr+0x30]=base+0x8d334
     gentype_dealloc` (LIVE, re-confirming R28's runtime-writer
     finding), `[arr+0x38]=0`. 3/3 runs. The +0x10 word that
     object_arrtype_call ldrs on entry is **0 at the seam** (same
     answer as R25's pre-check — the seed-face gate would stay OFF).
   - **Arm E** (`APX_CE_R29_DUMP` part 2): THE MINTED-BLOCK DUMP at the
     stop pass — `[mint+0x0..0x40]` = `word0=0x50000c0000000` (the
     immortal tag), `ob_type=arr_static`, `obval=0(n)`, `+0x18=0`,
     `+0x20=1` (CeObject kind), `+0x28=arr_static` (CeObject type cell),
     rest 0. 3/3. **The mint block's word0 IS the tag value the .ips
     names.**
   - **Arm P** (`APX_CE_R29_POISON`): THE WORD0-POISON DIFFERENTIAL —
     overwrite the mint's word0 with 0x5000_0b00_0000_0000 (one digit
     off) before returning it to numpy. 3/3 runs: fault signal (10),
     stop line, and machine state **IDENTICAL** to baseline.
   - **Arm F** (`APX_CE_R29_FAULTPC`): THE FAULT-PC CATCHER — an
     in-runtime sigaction(SSEGV/SBUS) handler printing pc/far + 33
     mcontext words, then SIG_DFL + re-raise (signal-exit discipline:
     rc unchanged, nothing masked). NEEDED because the .ips stream is
     crash-reporter-deduped this session: a fresh poison run produced
     NO new .ips within 60s (the four R29 .ips files are the baseline
     dump runs at 20:24/20:31; timestamps + identical GPR-free shape
     prove it). The catcher is the session's ground-truth instrument.

4. THE DECODE (arm F + E + P together, 4 instrumented runs + 2 .ips):
   - **far = mint+0x20 EXACTLY, in every run** (all four arm-F runs:
     e.g. mint 0xb09161ec0 → far 0xb09161ee0; mint 0x8f919df80 → far
     0x8f919dfa0; both poison runs likewise). The register dump names
     **w1 = mint+0x20** and **w15 = mint** — Pack's LIVE working words
     ARE the mint block (the +0x20 CeObject payload is what the fault
     is "at").
   - **pc = 0x120001000 in EVERY instrumented run** (base and poison
     alike), w19 = 0x120001000. The kernel's .ips decodes the same
     event as "KERN_INVALID_ADDRESS at 0x50000c0000000 → PAC failure"
     with the crash thread frame at `PyArray_Pack+0x4b0`. Disassembly
     ground truth: PyArray_Pack+0x4b0 (0xd4df0) =
     `tbnz w8, #0x1f, 0xd4e00` → the brk at 0xd4e00 — i.e. **Pack's
     own tagged-refcount probe**: load [x0], test the immortal-tag
     bit, and `brk #0x62` (BRKimm16=98 = the compiler's trap for a
     refcount that must never hit a plain DECREF path). The "PAC at
     0x50000c0000000" was the KERNEL's pc-splat presentation of that
     brk, NOT a runtime `blr` through the tag word.
   - **THE POISON RESULT + THE PC TOGETHER SETTLE THE CALL-SHAPE**: if
     Pack (or anything) had transferred through the word0 VALUE as a
     pc, the poisoned runs would fault at the poisoned value (or one
     digit off); they fault IDENTICALLY. word0-as-pc is FALSIFIED.
     Equally, "Pack consumes arr_static's tp_dealloc as a call slot"
     is FALSIFIED: the crashing frame never consumes [+0x30] as a
     pc — it CONSUMES x0 = the mint block as an OBJECT whose first
     word Pack reads as a refcount/tag. w2 = base+0xf2944 (numpy
     .text, a Pack-internal pointer) and w17/w14 = heap block
     pointers complete the picture: **the mint block does not satisfy
     Pack's object-precondition probe** (its word0 is OUR
     PY_IMMORTAL_SHARED_REFCNT encoding; numpy's probe wants either a
     plain refcnt or numpy's own immortal encoding semantics).
   - **w20 = 0x3030303030303030 = ASCII "00000000"** in Pack's
     callee-saved slot in every dump: a hex-ASCII render product (a
     ce-seam repr/format buffer of digits) is live in Pack's frame —
     the mint path's own digit-buffer products are adjacent to the
     crash; likely same-class evidence for why the mint reaches Pack
     at all (the to_value/from_value round trip is feeding Pack a
     non-object).
   - **x0 IS MISSING from every GPR dump** (w0 = junk stack-garbage
     pattern): the handler's prologue clobbers x0 before the mcontext
     read. x1 (= mint+0x20, exact), x2, x14-x18 all survived; only
     x0 is unreliable. Recorded so R30 doesn't over-read w0.

5. THE TWO IsSubtype-CRASH .ips (antipythony-…-203104.000/.0002 —
   poison-loop runs whose post-Pack behavior survived LONGER): the
   crash thread is **our own `_PyType_IsSubtype` (antipythony
   +0x69b78/+0x69b8c, symbolLocation 356/376)** called from numpy's
   BOOL_setitem ← get_initial_from_ufunc — the SAME chain one step
   FURTHER than the Pack brk. Our IsSubtype walks `ldr x8,[x8,#0x100]`
   (the tp_base chain) and the faulting VA is a **junk heap word**
   (0x895486eb6e1d / 0x51a8b9b9b46c — different every run, not a tag,
   not an image pointer). The walk STARTS from a register whose chain
   contains an un-anchored block: the same non-identity/un-anchored
   object class as the Pack input. **These runs show the wall can
   advance to a NEW classified stop (our IsSubtype walk) when Pack's
   probe passes** — that advance is the R30 wall, and its face class
   is the x8-walk SOURCE (the tp_base/ob_type chain of whatever
   object numpy holds), NOT the Pack +0x30 slot.

## RESULT: GATE NOT MET (exact counts)

- Gate = call-shape decided with evidence AND probe advance past the
  SCALAR-CTOR stop at baseline suites. The call-shape IS decided
  (with direct machine evidence), but the probe did NOT advance in
  the gated configuration: rc=138 3/3 final re-verify, suites
  UNCHANGED (8/3, 10/1, 10/1; stdlib 60/60; values 53/53). The
  two-run IsSubtype advance is NOT reproducible on demand (2 of ~10
  instrumented runs; the Pack brk dominates) and predates no face —
  it cannot carry a gate. Advance markers NOT re-pinned
  (corpus-only-grows; no gate pass occurred).
- **FACE (e)-class seed: NOT LANDED — the evidence refutes its
  premise.** The plan's step 2 said seed object_arrtype_call into the
  arr-type slot IF Pack consumes it as a call slot; Pack consumes
  x0-as-OBJECT, not the slot-as-pc. Also the seed's own +0x10 gate
  would stay OFF (arm D: live +0x10 = 0 at the seam). Dead.
- Faces (f) and (h) stay DEAD; face (g) stays an exclusion.
- Per signal-exit discipline: the R29 instruments (arms D/E/P/F —
  three env-gated read dumps, one env-gated single-word poison write,
  one env-gated fault catcher that restores SIG_DFL and re-raises)
  are stashed as **"r29 WIP"** from THIS worktree; this doc is the
  doc-only commit; no crashing state committed.

## WORKTREE STATE

- fix-t5-r29 @ this doc commit (doc-only). Faces stashed as "r29 WIP:
  ..." (see the stash subject). Stash chain r22..r28 INTACT.
- Probe artifacts OFF the worktree at /Volumes/tmp/r29_probe/ (the
  gpr/dump/poison/faultpc run outputs; the .ips copies; the reader
  scripts). /Volumes/tmp/r28_probe/ untouched (fixups_full.txt and
  the interposer reused by reference).
- .ips READS: the four 2026-12-09 R29-window files ARE readable
  (copied to /Volumes/tmp/r29_probe/latest*.ips). NEW crash reports
  were NOT generated for post-203104 runs within this session's
  window (dedup/throttle) — the arm-F catcher replaces .ips as the
  ground truth for R30.

## NEXT (R30) — priced

1. **THE MINT-BLOCK OBJECT-PRECONDITION FACE (primary, now exact)**:
   Pack's brk fires because [x0] (the mint's word0) fails the
   tagged-refcount probe. numpy's own scalar ob_refcnt encoding for
   immortal objects differs from OUR PY_IMMORTAL_SHARED_REFCNT
   (0x50000c0000000). Read numpy's live PyLong scalar refcnt encoding
   (a real np.int64(1) object's +0x0, via the same seam dump) and
   mint the block with THAT word0. Gate: word0 only; idempotent;
   content-class = "the word equals our PY_IMMORTAL_SHARED_REFCNT".
   Suite gate: probe rc past the Pack brk (expect the NEW IsSubtype
   stop or further), suites unchanged elsewhere.
2. **THE x0-CAPTURE FIX (instrument debt, cheap)**: re-order the arm-F
   handler to read the mcontext BEFORE any write/format work (or
   capture x0 into a static in the first instruction). The w0 slot
   must carry Pack's real x0 — it names the exact object Pack
   rejects and would confirm/refute face 1's target word in one run.
3. **THE IsSubtype WALK-SOURCE FACE (secondary, the post-Brk wall)**:
   when the Pack probe passes (2/10 runs today), the crash moves to
   our IsSubtype tp_base walk on a junk x8. Price: dump [x0+0x100]
   and [x0] at IsSubtype entry via the same catcher mechanism
   (pc-filtered: only when the faulting pc is inside OUR binary's
   IsSubtype range), name the chain head, then decide whether the
   face is an ob_type/tp_base repair (mirror of face (f) but for the
   block numpy actually holds) — do NOT land blind.
4. KEEP arm F (the catcher) permanently: it is the session's working
   ground truth and .ips generation is throttled. KEEP the poison
   arm pattern for future "is X the pc/source" questions — one digit
   off, differential read, decisive.
5. LLDB stays walled (not re-attempted this round; nothing changed).
   The GuardMalloc-relocated stdlib-import stop stays the sibling's
   bug class (untouched, not re-priced).

Marker state: exec_gets_past_ctor_wall / legacy_band_still_registered
/ dtypemeta_face_shapes remain pinned at their R28 values (NOT
re-pinned; corpus-only-grows).
