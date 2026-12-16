# T5 SCALAR ROUND 34 — SESSION RECORD

Date: 2026-12-12 (MST). Worktree: **fix-t5-r34** at 2d19ec63 (= the R33
record tip). Dispatch note: the parent's brief priced R22 (quiet-host A/B
+ wire-seam byte face + 0x3b audit) — ALREADY EXECUTED in prior rounds
(030d6c11/b04bce0c R22; successors r23..r33 on their own branches). This
round executed the CURRENT priced step: R34 of NEXT-T5-SCALAR-R33.md.

## EXECUTED — the R34 priced arms (both, one round)

Env-gated, read-only, all reads through the fault-free `apx_read_words`
shim (ARM A re-resolves it via dlsym — its scope predates the handler's
own binding). Instruments in `crates/ap-run/src/ce_bridge.rs`
(UNCOMMITTED, stashed as "r34 WIP" per the signal-exit face rule):

- **ARM A — THE SAVE-SLOT PROVENANCE FRAME CHAIN** (priced step 1):
  sweep [sp .. sp+0x2000] per-word at the crash instant; print every
  numpy-image word. Result (identical 3/3 + the 3 R33 runs): 50 image
  words resolve into a TIGHT, complete chain:
  `PyUFunc_FromFuncAndDataAndSignatureAndIdentity+0x898 →
  add_and_return_legacy_wrapping_ufunc_loop+0x50 →
  get_wrapped_legacy_ufunc_loop → PyArray_NewLegacyWrappingArrayMethod
  (+0x2a0) → get_initial_from_ufunc (+0x1a4) → PyArray_Pack`.
  Plus `InitOperators+0x4b38`, `initumath+0x28`,
  `_multiarray_umath_exec+0x918`, `PyInit__multiarray_umath`.
  This names the FOREIGN caller chain that carries our handle.
- **ARM B — THE MINT-SHAPE AUDIT** (priced step 2): the pc block's
  words [0x0..0x40] + its origin tag, every run:
  `origin=Some("new_handle") words: 5 <heap_ptr> 0 ffffffffffffff00 |
  0 0 0 0` — rc=-10 release 3/3 AND debug 3/3, byte-identical shape
  across all 6 instrumented runs + R33's 5.

## THE DECODE (new, machine-grounded — supersedes R33's step-1 wording)

Disassembly ground truth (stock .so 700142ac, nm/objdump first-hand):

- `get_initial_from_ufunc` calls `PyArray_Pack` TWICE (d4750 direct,
  d47a8 via the fresh `Py_GenericArrType` object at +0x828). The
  return address INTO the faulting frame (STACKSCAN sp+0x18, all runs)
  is **get_initial_from_ufunc+0x1a4** = the return site of the SECOND
  call: `x2 = x22` = an object `Py_GenericArrType`-typed by the
  `+0x15c` branch (the `x21 == [_PyBaseObject/Object slot]` identity
  check) right before the call.
- `PyArray_Pack+0x2b0 (d49a0)`: `ldr x8,[x23,#0x3c8]; ldr x8,[x8];
  blr x8` — THE FAULTING TRANSFER. Register state (w1=x21's payload
  heap pointer in R29's 4/4; x0=x23=LONG_Descr; w8=0xc0000000):
  x23 IS the descr (x0), its +0x3c8 tail word is read live, then that
  word's word0 is blr'd.
- **THE CONTRADICTION**: R31's CHAIN_AT_CRASH read
  `[x0+0x3c8]=walk_meta_shell` HEALTHY in the same instant — yet the
  blr landed on a minted_new_handle block. The two observations
  reconcile ONLY if the blr's x8 load did NOT read [x23+0x3c8] as the
  catcher's read did — i.e. **Pack's x23 is NOT x0** (register drift
  between the two reads) or the walk shell's OWN word0
  (`discover_descriptor_from_pylong+0x18`, image+0xd1050) was
  *executed* first and tail-called through our mint block
  (w0=discover at STACKSCAN sp-0x28 = the shell's first word AS A CODE
  WORD in the frame — the shell's word0 sits on the stack because the
  blr INTO the shell put it in x30, and the shell's own prologue saved
  it).
- **THE PRICED REFRAME (R35)**: our `walk_meta_shell` is REACHED (its
  word0 is on the stack as a saved-x30), executes, and ITS dispatch
  (`discover_descriptor_from_pylong` prologue) forwards through
  `[x8]`/reg to OUR minted block — i.e. the shell's answer path hands
  a minted CeObject handle where numpy expects a C-callable. The face
  class is now NARROWED from "foreign stack slots" (R33) to "the
  walk_meta_shell's answer path returns/forwards a minted block as a
  code pointer": the shell must answer with a CODE pointer (the
  descr's real discover fn, per its file layout) or a genuine descr,
  NEVER a minted CeObject base.

## GATE RULING: **NOT MET** (probe rc=-10 3/3 release AND debug at the
same classified SCALAR-CTOR stop; signal-exit face rule — instruments
only, NO face landed, NO crashing state committed)

## SUITES (env-scrubbed, sequential, own target dir)

- probe rc **-10 3/3** release + **-10 3/3** debug, mtime-verified
  binaries (target/aptarget/fx-t5r34, rebuilt after every tree flip)
- BASE A/B on the committed tip (no instruments), same worktree, own
  target: rc=-10 3/3, silent stdout — the instruments are
  behaviorally neutral (rc identical every run)
- strdtype **8 passed / 3 failed** (baseline 8/3)
- numpyexec **10 passed / 1 failed** (baseline 10/1)
- numpy189 **10 passed / 1 failed** (baseline 10/1)
- stdlib_modules **60 passed / 0 failed** (baseline 60/60)
- values **53/53 PASS** (probes/values_corpus_gate.py, AP_VALUES_BIN
  = fresh release bin)
- ap-ce units **168 passed / 0 failed** sequential (--tests, 24 binaries)
- numpy .so sha256 **700142ac** stock verified BEFORE and AFTER all runs.

## EXIT: doc-only commit + stash (signal-exit discipline)

The R34 instruments are stashed from THIS worktree as **"r34 WIP:
R33 three-arm + R34 FRAMECHAIN/MINTSHAPE arms..."**. This doc is the
doc-only commit. r34logs/ stays untracked (probe evidence + the numpy
symbol maps used for the offline resolution).

## NEXT (R35) — priced

1. **THE WALK-SHELL ANSWER-PATH AUDIT (primary)**: instrument OUR
   walk_meta_shell code (not numpy's): log every forwarding/blr the
   shell performs between entry and the stop, with the target word's
   class (minted/heap/image). The R34 evidence says the shell (or its
   discover callee) forwards a minted block where a code pointer is
   due; the forwarding SITE is in OUR face code and IS writable.
2. **THE R32 CROSS-CHECK TIGHTEN (hygiene, one-liner)**: live-bytes
   test `w0 < 0x1000` accepts 0x5 (the foreign control-block window
   shape) as "refcnt-class". A real new_handle mint always has word0=1
   (ob_refcnt init). Tighten to `w0 == 1 || immortal-tag shape` so a
   foreign-shaped resident can never re-classify as "(live)".
3. IF (1) names the shell's return slot as OUR writable slot, the R23
   repair family becomes landable AT THE SHELL (answer with the file
   descr's discover code pointer, content-class gated). Only then.

Marker state: exec_gets_past_ctor_wall / legacy_band_still_registered /
dtypemeta_face_shapes remain pinned at their R28 values (NOT
re-pinned; corpus-only-grows).
