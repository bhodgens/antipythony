# T5 SCALAR ROUND 28 — SESSION RECORD

Date: 2026-12-09 (MST). Worktree: **fix-t5-r28** branched at 6a4b90e4 (the
gh #328 tail-pad fix tip; linear on origin/main 7fbd7e53 + the corruption
fix — the correct post-fix baseline). The repo-global r26 stash applied BY
NAME (subject-verified "On fix-t5-r23: r26 WIP:" = stash@{2}; applied NOT
popped; the r22..r27 entries all intact). Budget: ~150 min. VERDICT:
**GATE NOT MET** (probe rc=-10 in every arm — the same classified
scalar-ctor stop; suites UNCHANGED strdtype 8/3 + numpyexec 10/1 +
numpy189 10/1) — but all three priced instruments produced DEFINITIVE
evidence: the live [LONG_Descr+0x30] word READ (file-equal, no new
writer), the dyld fixup-row audit (exactly ONE DECREF-shaped import in the
whole .so, and it is a lazy-bound __got stub, not a descr-band write), and
the DYLD_INSERT interposer (2333 numpy _Py_Dealloc calls logged, ZERO
descr-band or in-image targets). The DECREF hypothesis is now REFUTED AT
THE RUNTIME LEVEL, and the +0x30 walk-entry decode REWROTE the crash
premise: the crashing transfer goes through **PyLongArrType_Type+0x30**
(live = base+0x8d334 gentype_dealloc, NO fixup row at 0x2f9858, FILE word
0x0 — a RUNTIME writer filled it), not LONG_Descr+0x30 (file 0x8 = the
scalar family's tp_call-adjacent slot word, live-equal, untouched).

## WHAT WAS DONE

1. FRESH WORKTREE PER THE ROUND BRIEF: `git worktree add /Volumes/tmp/wt-r28
   -b fix-t5-r28 6a4b90e4` (NOT wt-r23, NOT wt-r27). The r26 stash found by
   `git stash list | grep 'r26 WIP'` (stash@{2}, subject-verified) and
   `git stash apply 'stash@{2}'` — apply, not pop. Both profiles rebuilt:
   release antipythony + dev ap-run-eval, CARGO_BUILD_JOBS=4, target dir
   scoped via .cargo/config.toml (target-r20, fresh in the worktree). df
   checked (38G free). ONE ROUND TRAP WORTH RECORDING: the session shell
   inherited a SIBLING's `CARGO_TARGET_DIR=/Volumes/tmp/wt-scr2/target-scr2`
   env var — the first rebuilds silently landed in the sibling's scratch
   dir and the release bin "Finished" without relinking. All later builds
   pinned `CARGO_TARGET_DIR=/Volumes/tmp/wt-r28/target-r20` explicitly.
   LESSON: every cargo invocation in a leaf must set CARGO_TARGET_DIR
   explicitly; never trust the inherited env.

2. BASELINE RE-CHECK (post-gh#328, before any new face): probe (min numpy
   import) rc=-10 3/3, same classified stop (last seam line =
   `SCALAR-CTOR signed-block n=0`); suites strdtype **8 passed / 3 FAILED**
   + numpyexec **10/1** + numpy189 **10/1** — ALL UNCHANGED from the
   prior-faces lineage. The gh #328 fix did NOT change chain behavior at
   the suite level. NOTE: rc is now -10 (SIGBUS→SIGSEGV family, the .ips
   decodes as EXC_BAD_ACCESS SIGSEGV / PAC-failure shape at
   0x50000c0000000) — the OLD 138 number was the pre-fix stop; same stop
   class, different signal encoding post-fix. Lineage measured: THIS
   branch (fix-tailpad-ghmint + r26 faces); the sibling fix-stdlib-sweep
   branch is NOT in this base.

3. THE .ips DECODE IS **USER-READABLE THIS SESSION** (R27 was denied). The
   clean stop decodes EXACTLY: faulting pc = 0xc0000000-band garbage via a
   PAC-failed address 0x50000c0000000 — the static-immortal tag VALUE read
   as a code pointer — entered from **PyArray_Pack (np+0xd4df0)** ←
   get_initial_from_ufunc ← PyArray_NewLegacyWrappingArrayMethod ←
   add_and_return_legacy_wrapping_ufunc_loop ←
   PyUFunc_FromFuncAndDataAndSignatureAndIdentity ← InitOperators ←
   initumath ← _multiarray_umath_exec. This is the SAME seam (the
   identity-pack Pack call) with the tag now visible as the jumped-to
   word — evidence the crashing `blr` consumes a word CONTAINING THE
   TAG (a descr word0), not the old "0x0 heap udf" shape.

4. ARM 1 — THE LIVE [LONG_Descr+0x30] WORD (env-gated dump at the seam,
   APX_CE_R28_DUMP on top of APX_CE_TRACE; A/B-gated so the read itself
   can be excluded — A/B identical rc, the read is inert): across 3/3
   seam passes reaching the stop, **[LONG_Descr+0x30] = 0x8 LIVE —
   byte-identical to the file value 0x8**. NO new writer touched it (our
   faces write only +0x8/+0x3a8/+0x3c8). ALSO READ THE SAME PASS:
   **[PyLongArrType_Type+0x30] (base+0x2f9828+0x30) = base+0x8d334 =
   gentype_dealloc LIVE** (nm-TRUE; real aligned fixup-resolved code) —
   while the FILE word there is 0x0 and the dyld fixup table has NO row
   at 0x2f9858: **a RUNTIME writer (numpy's own legacy-wrap
   registration, most plausibly — the slot is tp_dealloc in the
   PyTypeObject layout) fills the arr-type static's +0x30 during
   initumath, before the stop.** And the trace's own SCALAR-CTOR line
   prints `type=0x…828` = THE SAME PyLongArrType_Type static: at the
   stop, the callable IS the arr-type static. The R25 "x0 = LONG_Descr"
   premise is REVISED: the only +0x30 in the descr/type family that
   holds real code is PyLongArrType_Type+0x30 (gentype_dealloc); the
   crashing transfer enters gentype_dealloc THROUGH THAT SLOT (or the
   0x50000c0000000 tag via a descr word0 walk — the .ips PAC shape),
   and gentype_dealloc then walks [x0+8] → the heap wrap block →
   [+0x10] = 0 → the garbage pc. R27's suspect (ii) (method-walk, not
   dealloc) is now the LEADING hypothesis with direct evidence.

5. ARM 2 — THE DYLD FIXUP-ROW AUDIT (file-read only; .so sha256
   700142ac… verified stock before AND after all runs): the .so is a
   classic LC_DYLD_INFO_ONLY bundle (no chained-fixups LC). Decoded the
   FULL fixup table with `xcrun dyld_info -fixups` (5813 rows; saved at
   /Volumes/tmp/r28_probe/fixups_full.txt for the parent). **The ENTIRE
   .so contains exactly ONE DECREF-shaped import row: a lazy-bind
   `__Py_Dealloc` into `__DATA __la_symbol_ptr 0x2f4800`** — the classic
   lazy stub, NOT a bind into any descr/type static, NOT into
   LONG_Descr+8/+0x30 or PyArrayDescr_TypeFull+0x30/+0x10/+0x8. The
   fixup table AT the priced words reads: LONG_Descr+0 file
   0x50000c0000000 (the immortal tag), +0x8 file 0x301510 (TypeFull —
   the face-(f) target was right), +0x30 file **0x8** (NOT
   arraydescr_dealloc — that word lives at TypeFull+0x30, file
   0x10254c, rebase-confirmed); PyLongArrType_Type+0x30 file 0x0 with
   NO rebase row (the runtime writer above). THERE IS NO FIXUP-BOUND
   DECREF PATH INTO THE DESCR BAND: suspect (i) is closed. (Note: this
   audit required `xcrun dyld_info`, whose -fixups mode handles the
   format correctly; hand-decoding the classic opcodes failed twice on
   toolchain-specific layout quirks — the raw dyld_info dump is the
   ground truth artifact.)

6. ARM 3 — THE DYLD_INSERT INTERPOSER (no lldb): a 190-line
   interposing dylib (/Volumes/tmp/r28_probe/r28_interposer.c +
   r28_interposer.dylib) on the libgmalloc mechanism — a
   `__DATA,__interpose` table {my_dealloc, _Py_Dealloc}; dyld rewrites
   numpy's flat-namespace binds (numpy 2.4.3's ONLY DECREF import is
   __Py_Dealloc; Py_DecRef interposition was attempted and REMOVED: the
   3.14 Py_DecRef→_Py_Dealloc chain stack-overflowed — recorded
   pitfall). The ORIGINAL implementation cannot be dlsym'd (dyld rebinds
   even dlsym-on-executable-handle lookups to the interposed symbol —
   measured: real_dealloc == my_dealloc); the working solution parses
   the executable's LC_SYMTAB from its FILE and adds the live slide.
   RESULT across runs reaching the stop: **2333 numpy _Py_Dealloc calls
   logged (callers np+0x1ba23c/0x1ba19c — the Pack/heap-free
   neighborhood, np+0xe99f4, np+0x1c5xxx — the ufunc band), ZERO with a
   target in the numpy image, ZERO in the descr band
   [np+0x2f4ed0,0x2f5900], ZERO targeting LONG_Descr.** numpy's
   fixup-bound decref path NEVER touches its own statics (they are
   immortal-tagged; it never even decrefs them). Combined with R27's
   ce_xdecref zero-hit: **NO decref of ANY kind reaches the descr band
   before the stop — the "someone DECREFs the descr" hypothesis is
   REFUTED AT THE RUNTIME LEVEL.** The stop is a CALL-SHAPE event (the
   .ips: PyArray_Pack transferring through a tag-bearing word), not a
   refcount event. The interposer source + logs are preserved at
   /Volumes/tmp/r28_probe/ for R29.

7. SUITES (both profiles rebuilt before any run; the R28 live-word dump
   is env-gated OFF by default — the committed binary is behaviorally
   the stash state): strdtype **8/3** + numpyexec **10/1** + numpy189
   **10/1** — UNCHANGED, gate re-verified after all instrument runs.
   numpy .so sha256 700142ac… verified after all runs. Load kept < 8
   (single-shot sleep + re-check between probe runs).

## RESULT: GATE NOT MET (exact counts)

- Gate = a named writer/caller + probe advance past the stop (NEW
  classified stop or rc=0) at baseline suites. The probe did NOT advance
  (rc=-10 3/3 final re-verify; the interposer runs also land at the same
  stop, ± one run at rc=-11 from leak-forwarding nondeterminism). What
  WAS named: (a) the live +0x30 words (LONG_Descr file-equal; arr-type
  runtime-filled with gentype_dealloc), (b) the fixup census (one
  DECREF-shaped row total — the lazy stub), (c) the interposer census
  (zero descr-band decrefs). Advance markers NOT re-pinned
  (corpus-only-grows; no gate pass occurred). Per the signal-exit rule:
  the R28 faces (the env-gated live-word dump + A/B gate only — a pure
  diagnostic, kept deliberately minimal) are stashed as "r28 WIP", and
  this doc is the doc-only commit. No crashing state committed.

## WORKTREE STATE

- fix-t5-r28 @ this doc commit (doc-only). Faces stashed from THIS
  worktree as "r28 WIP: ..." (see the stash subject).
- Stash chain r22..r27 INTACT (never popped, never dropped).
- Probe artifacts OFF the worktree at /Volumes/tmp/r28_probe/
  (fixups_full.txt = the full dyld fixup dump; r28_interposer.c/dylib;
  ip_ring.log = the 2333-call census; probe .py files). NO probe files
  named after stdlib modules.
- Crash evidence for the parent (READABLE this session — R27's denial
  did not recur):
  - ~/Library/Logs/DiagnosticReports/antipythony-2026-12-09-195405.ips —
    the CLEAN post-fix stop: SIGSEGV/PAC at 0x50000c0000000 (the
    immortal-tag value as a pc), from PyArray_Pack ←
    get_initial_from_ufunc (identity-pack band, InitOperators).
  - ~29 antipythony .ips files from today (many interposer-arm aborts;
    the 195405 one is the clean decode).

## NEXT (R29) — priced

1. THE +0x30 CALL-SHAPE DECODE (suspect (ii) now primary, cheap,
   in-runtime): the crashing transfer consumes a word as a METHOD. The
   two candidate words are now EXACTLY known: PyLongArrType_Type+0x30
   (live gentype_dealloc, runtime-filled) and any descr word0
   (0x50000c0000000 tag — the .ips fault address). Instrument the
   Pack-entry moment: env-gated dump at the SCALAR-CTOR seam of
   [PyLongArrType_Type+0x30..0x40] AND the minted layout block's words
   (the R9 mint carries ob_type = the arr static — numpy's discovery
   walk reads the block, hits ob_type = the static, and may consume the
   STATIC's type-slots as if it were the descr's dtypemeta →
   offset-confusion walk). Price: dump [mint+0x0..0x20] and
   [arr_static+0x8/+0x10/+0x30/+0x38] at every seam pass; if the walk
   reads arr_static+0x30 as a CALL slot, the face is to seed
   object_arrtype_call (base+0x8c4b8, the R25-named 2-instruction
   stub — its +0x10 pre-check failed BEFORE, re-check live) into that
   slot gated on content-class.
2. THE WORD0-TAG WALK FACE (the .ips says the pc IS the tag): if (1)
   shows Pack consumes a descr's word0 (identity/tag) as a code word,
   the fix class is our R12-anchored __common cache path feeding Pack a
   descr-shaped block whose word0 the walk mistook for a pointer —
   price a dump of Pack's actual x0/descr argument AT the stop via the
   interposer (extend r28_interposer.c with a one-shot hook on
   PyArray_Pack's first instruction? NOT interposable — static. Use the
   existing seam: the SCALAR-CTOR line already fires 1 call before
   death; dump the minted block's full first 0x40 bytes there).
3. KEEP the interposer (arm 3) in the toolkit: it works, logs, and
   survives; Py_DecRef interposition must NOT be re-attempted
   (stack-overflow, measured). If a future round needs Py_DecRef, hook
   only numpy's la_symbol_ptr stub (0x2f4800) via in-runtime patching at
   the seam, not dyld interposition.
4. The GuardMalloc relocated stop (stdlib-import OOB, R27 finding) is a
   SEPARATE bug class — the sibling fixer owns the PyType_Ready-band
   crash; do not re-price here unless the sibling reports it fixed and
   the wall moves.

Face (f) stays DEAD. Face (h) stays REFUTED. The face-(g) trace stays
env-gated OFF.
