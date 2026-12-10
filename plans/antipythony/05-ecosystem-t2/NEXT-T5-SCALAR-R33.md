# T5 SCALAR ROUND 33 — SESSION RECORD

Date: 2026-12-10 (MST). Worktree: **fix-t5-r33** at e7186dc6 (= the R32
record tip = origin/fix-t5-r32). RESUMED mid-round: the prior R33 leaf
stalled (host disk pressure + tool timeouts) leaving UNCOMMITTED
ce_bridge.rs instrument work + partial r33logs/. Salvage-reviewed
(not cleaned): the stalled leaf's instrument was CORRECT but
INCOMPLETE — its runs (r33logs/scan_1..5) carried the x0-tail arm
(R33) and the GPR-tail arm (R33b: w15/w21/w22) but NOT the stack arm
(R33c): scan_4/5 show R33b output and NO STACKSCAN lines because the
stalled leaf's binary predated its own R33c edit. This round finished
the leaf's three-arm instrument as written, rebuilt BOTH profiles
(CARGO_TARGET_DIR pinned target-r20 on every cargo call; df checked,
39G free at start / 37G after; no sibling cargo processes touched —
the only running build belonged to wt-stdlib-fix2/target-sf2), and
re-ran the probe 3x.

## SALVAGE VERDICT + THE INSTRUMENT (final, 3 arms, env APX_CE_R29_FAULTPC + APX_CE_R31_WALK + APX_CE_R32_MINTS)

All reads, in the corrected catcher (SIG_DFL restored, true signal
preserved — rc unchanged). Arms:

1. **R33 — the x0-tail scan** (as priced in NEXT-T5-SCALAR-R32.md
   step 1): [x0+0x0..0x3e8] per-word at the crash instant, read-gated
   via the apx_read_words shim (vm_read_overwrite, 32-byte windows),
   each word classified against the LIVE mint snapshot + the image
   base + tag/small-int/zero/foreign classes. RESULT (3/3 runs this
   round + scan_1/2 from the leaf): **NO x0-tail slot equals pc** —
   the blr source is NOT any word of the LONG_Descr object itself.
   The tail's interesting words are unchanged from R31/R32: +0x000
   word0 = 0x00050000c0000000 (immortal-band refcnt), +0x008
   ArrayDescr_TypeFull_static, +0x010 PyLongArrType_Type_static,
   +0x3c8 walk_meta_shell HEALTHY at the crash.
2. **R33b — the GPR-tail scan**: the inner walk's heap descr blocks
   (w21 == w22 == fp, the discover-descr receiver; w15 near it) get
   the same per-word classified scan. RESULT: w21/w15 tails are NOT
   stable holders — the pc-equal hit appears only in ONE of 3 runs
   (+0x240 in w15, +0x260 in w21/w22, scan6_1 only; 0/3 in runs 2-3,
   0/5 in the leaf's runs): a transient scratch copy, not the
   load-bearing source.
3. **R33c — THE STACK SAVE-SLOT SCAN** (this round's completion of the
   leaf's edit; lr == pc == far and fp clobbered to a heap data block
   = the epilogue frame-restore shape): scan [sp-0x40 .. sp+0x400]
   per-word. **RESULT 3/3 SHAPE-IDENTICAL**: the pc-word sits in
   stack slots at **sp-0x8, sp+0x20, sp+0x2a8, sp+0x2c8, sp+0x2e8,
   sp+0x330** (identical offsets in every run; sp-0x8 is the
   saved-x30 slot of the frame ABOVE — the exact `ldp fp,lr,[sp,#-N];
   ret` restore pair slot that re-arms the blr).

## THE HOLDER IS NAMED (R33 primary question ANSWERED)

The blr-sourced word's LIVE holder = **THE C STACK ITSELF** (the
crash instant's machine stack), in fixed frame-relative save slots —
NOT the x0 descr tail, NOT the walk shells, NOT any single object
slot of ours. The pc-value (a LIVE minted_new_handle block — the
catcher's live-bytes cross-check) was stored into caller save slots
(x30-saves) by numpy/CPython frames ABOVE the faulting frame; the
epilogue restore chain loads it into x30/pc. The per-run abs coords
move with ASLR; the FRAME-RELATIVE offsets are exact 3/3.

## GATE RULING: **NOT MET — no face landed, none priced as landable**

The face precondition was "the holder is OUR writable slot" (reseed
with the walk_meta shell, R23 pattern). The named holder is the
machine stack of FOREIGN (numpy/CPython) frames — stack slots are
neither ours nor writable-by-face (they are foreign activation
records; a store would corrupt live frames and race the return path).
The mint-word0 rewrite is DEAD (R30 arm-L: live word0 EQUALS ours) —
re-verified consistent: the block is LIVE with refcnt-class word0.
The transient w21/w15 copies are scratch, not causal (0/3 stable).
Never land blind: NO face. The instruments stay UNCOMMITTED-to-main
and are stashed (below); NO crashing state committed.

Cross-reference (priced step 2): the pointed-to block == pc itself =
a LIVE minted_new_handle descr-band block whose ADDRESS (not its
word0) is the blr operand — i.e. the transfer blrs the block BASE as
code, the same shape R31 named; with the R32 pin live the block is
proven OURS-and-live, so the chain stores a LIVE CeObject handle into
stack save-slots where CPython stores CODE pointers — a
confused-deputy ABI-shape bug class in OUR handle-exposure path
(what minted block's address reaches a saved-x30 slot is R34's
priced question, below).

## SUITES (env-scrubbed, release binary, both profiles rebuilt)

- probe rc **-10 3/3** at the SAME classified SCALAR-CTOR stop
  (x0 = LONG_Descr base+0x2f5218 exact, w8=0xc0000000,
  esr=0x8200000f, [x0+0x3c8] walk_meta_shell healthy at crash,
  pc_class=minted_new_handle (live)) — the stop does NOT advance.
- strdtype **8 passed / 3 failed** (baseline 8/3)
- numpyexec **10 passed / 1 failed** (baseline 10/1)
- numpy189 **10 passed / 1 failed** (baseline 10/1)
- stdlib_modules **60 passed / 0 failed** (baseline 60/60)
- values **53/53 PASS** (probes/values_corpus_gate.py,
  AP_VALUES_BIN = fresh release bin)
- ap-ce crate units **168 passed / 0 failed** sequential (2 ignored,
  pre-existing).
- numpy .so sha256 700142ac stock verified BEFORE and AFTER all runs.
- Advance markers NOT re-pinned (corpus-only-grows; probe unchanged).

## EXIT: doc-only commit + stash (signal-exit discipline)

The R33 instruments (the finished three-arm scan) are stashed from
THIS worktree as **"r33 WIP"** (chain r22..r30 + r31 intact). This
doc is the doc-only commit. r33logs/ stays untracked (probe evidence).

## NEXT (R34) — priced

1. **THE SAVE-SLOT PROVENANCE AUDIT (primary)**: name WHICH call path
   stores the minted block's address into the saved-x30 slots. Cheap
   arm: env-gated (APX_CE_R34_STACKTRACE) frame-walk in the catcher
   using fp-chain reads (read-gated via apx_read_words, fp/lr pairs,
   bounded 32 frames) + classify each frame's lr against the image
   base symbol map — names the FOREIGN caller chain that saved our
   handle as a return address, in ONE run.
2. **THE MINT-SHAPE AUDIT (secondary)**: the pc block is
   minted_new_handle LIVE. Print its full word0..word7 + which mint
   KIND tag it carries (state.rs snapshot tags) — decides whether the
   block is a descr-instance product (R26 lineage) that some FFI
   consumer CASTS to a fn pointer. If the kind tag names the producer,
   the face class = make the producer's handle EXPOSE shape
   code-compatible (a tp_word/guard slot where CPython expects a
   callable) — priced AFTER provenance.
3. **IF provenance names a slot OUR wire owns** (e.g. our tuple/info
   product holding the handle where numpy copies it into a C local
   then save-slots it): the R23 repair family becomes landable AT THE
   PRODUCER (reseed the wire's slot, not the stack). Only then.
4. KEEP: the catcher with live-bytes cross-check + the three-arm scan
   (permanent instruments), the mint snapshot, APX_CE_R31_WALK,
   APX_CE_R32_MINTS.

Marker state: exec_gets_past_ctor_wall / legacy_band_still_registered
/ dtypemeta_face_shapes remain pinned at their R28 values (NOT
re-pinned; corpus-only-grows).
