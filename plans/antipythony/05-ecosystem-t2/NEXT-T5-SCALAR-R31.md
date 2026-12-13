# T5 SCALAR ROUND 31 — SESSION RECORD

Date: 2026-12-09 (MST). Worktree: **fix-t5-r31** branched at f725b357
(the R30 doc tip = doubly-fixed gh#328+#329 lineage). The repo-global r30
stash applied BY NAME (subject-verified "On fix-t5-r30: r30 WIP:" =
stash@{0}; applied NOT popped; entries r22..r29 all intact).
CARGO_TARGET_DIR pinned explicitly on every cargo call; both profiles
rebuilt (release antipythony + dev ap-run-eval); df checked (20G free
at round start). numpy .so sha256 700142ac verified stock before AND
after all runs. Budget: ~150 min.

VERDICT: **GATE NOT MET** — the blr source class IS named (a decisive
finding), but the probe does NOT advance (rc identical, suites
unchanged) and the named block is NOT one of our live blocks, so NO
face is landed (per the priced plan: "land a face only if the source
is ours").

## THE FINDING: THE HEAP-BLR SOURCE IS A FREED-AND-REUSED FORMER MINT
## ADDRESS (stale registry hit; live bytes foreign)

Two new instruments (both env-gated, reads only, in the SAME run as the
corrected R30 catcher):

1. **THE READ-GATED FAR-PAGE WORD DUMP** (in the corrected catcher,
   APX_CE_R29_FAULTPC): on the fault, read the 4 words at the pc's
   page-aligned base AND the 4 words of the 32-byte window containing
   pc (+ the preceding 32-byte window) — all through a NEW shim fn
   `apx_read_words` (apx_shim.c): ONE vm_read_overwrite per window,
   fault-free (KERN_INVALID_ADDRESS answers 0, never a handler fault
   loop). Plus the classification read: `[x0+0x3c8]` AT the crash
   instant (x0 = the LONG_Descr static, R30 ground truth) — the LIVE
   descr-tail target in the crash window, immune to seam-staleness.
2. **THE MINT-REGISTRY SNAPSHOT** (state.rs `publish_mint_snapshot` /
   `mint_snapshot_classify`): a lock-free classification table built
   UNDER the registries' locks at the identity-pack seam (every event)
   and published through an AtomicPtr; the handler binary-searches the
   published table WITHOUT locking (async-signal-safe). Entries: the
   identity statics (LONG_Descr / PyLongArrType_Type / PyArrayDTypeMeta
   _Type / ArrayDescr_TypeFull), the walk shells, every minted handle
   with its origin tag (singleton / type_token / new_handle / other),
   the heaptype blocks, the 24-cell walk band, and the live
   [LONG_Descr+0x3c8] target at publish time.
3. **THE LONG-TAIL WALK AUDIT** (APX_CE_R31_WALK, the priced step 2):
   at every identity-pack seam, publish the snapshot FIRST, then dump
   the live [LONG_Descr+0x3c8] -> [blk] -> [+0x0/+0x8/+0x38] chain with
   a per-word registry class.

## GROUND TRUTH (11 instrumented runs, same-run walk+catcher)

- **SEAM DUMP (11/11)**: `[LONG_Descr+0x3c8]` at the LAST seam pass =
  **the walk_meta_shell block** (blk_class=walk_meta_shell), healthy:
  w0 = base+0xd1038 (our repaired discover entry), w8 =
  base+0x302468 (PyArrayDTypeMeta_Type_static), w38 = base+0xd8448
  (the boundarraymethod guard). The chain the repair faces wire is
  LIVE and CORRECT at the seam.
- **CHAIN AT THE CRASH INSTANT (4/4 with the in-handler read)**:
  `[x0+0x3c8]` read INSIDE the handler = **the same walk_meta_shell**
  with the same healthy words. **The descr-tail chain is NOT the blr
  source — the R23/R25-class question ("junk heap word reached from
  the LONG_Descr walk") is CLOSED with same-run ground truth: the
  +0x3c8 word the R30 crash shape walks is OURS and HEALTHY at the
  crash itself.**
- **THE CRASH PC WINDOW (11/11, byte-identical shape)**: the 32-byte
  window containing pc reads `{0x5, heap_ptr(0x10xxxx450), 0x0,
  0xffffffffffffff00}`, preceded by 32 zero bytes. This is NOT
  CeObject-shaped (a live mint reads refcnt/tag + CeKind + payload),
  NOT our shells (walk_meta/walk_slots read discover/meta-static/
  guard), NOT a static (per-run VA, malloc-class heap page), and its
  bytes are a FOREIGN 32-byte small allocation (a control block with
  a constant 0xffffffffffffff00 mask word at +0x18 — not ours, not
  numpy's static encoding).
- **THE CLASSIFICATION (11/11 exact)**: `pc` and `far` EXACTLY equal a
  REGISTERED mint address tagged **new_handle** (the
  `new_handle_sized` alloc_zeroed mint). The registry is append-only
  (no removal on drop), and the live bytes prove the block was
  **FREED and REUSED** by a non-CeObject allocation after the mint
  died: the exact hit is a STALE registration, not a live block of
  ours.
- **THE PAGE-BASE words** (pc's page-aligned base): `{1 |
  0x8000000000000006, heap_ptr, per-run junk, 0x164dcdb29cd30a00}` —
  the CONSTANT 0x164dcdb29cd30a00 at page+0x18 in every process and
  every run marks allocator/zone metadata, not object content. The
  PCWIN window is the authoritative read.
- **CLEAN + INSTRUMENTED rc IDENTICAL**: -10 (SIGBUS family) 3/3
  clean, -10 3/3 instrumented, with the same classified stop (R30 MC
  pc==far==per-run heap, x0 = base+0x2f5218 EXACT, w8=0xc0000000,
  esr=0x8200000f). The instruments cost nothing (read-gated, published
  table, no locks in the handler).

## RESULT: GATE NOT MET (exact counts)

- Gate = blr source NAMED with evidence AND probe advance past the
  stop at baseline suites. The source class IS named with machine
  evidence; the probe did NOT advance (rc -10 3/3 clean AND
  instrumented; suites UNCHANGED below).
- **NO FACE LANDED — the named block is NOT ours.** The plan priced
  "land a face only if the source is ours"; the crash pc is a
  freed-and-reused former mint address whose LIVE bytes belong to a
  foreign allocation. Reseeding it (a word0/code-pointer store) would
  race the reuser and is unsound; the DEAD-faces list's content-seed
  family stays dead. The correct face class is a **LIFETIME face**
  (make numpy's held handle stay alive / never transfer through a
  dropped CeObject address), priced for R32 — not landed blind.
- The finding is still decisive instrument output: it names WHERE the
  transfer target comes from (a dropped CeObject handle address that
  numpy kept in a descr/ufunc-side word AFTER our Value dropped it —
  the transfer word is the ADDRESS ITSELF, blr'd as code) and closes
  the +0x3c8-chain suspicion with a same-crash-instant read.

## SUITES (env-scrubbed, release binary, both profiles rebuilt)

- strdtype **8 passed / 3 failed** (baseline 8/3)
- numpyexec **10 passed / 1 failed** (baseline 10/1)
- numpy189 **10 passed / 1 failed** (baseline 10/1)
- stdlib_modules **60 passed / 0 failed** (baseline 60/60)
- values **53 passed / 0 failed** (baseline 53/53)
- Advance markers NOT re-pinned (corpus-only-grows; no gate pass).

## WHAT WAS DONE

1. WORKTREE + STASH: as briefed (fix-t5-r31 from f725b357; r30 WIP
   applied by name, applied-not-popped; stash chain intact).
2. INSTRUMENTS LANDED IN THE STASH (env-gated, reads only): the
   far-page + pc-window + chain-at-crash dump in the corrected catcher
   (via the new `apx_read_words` shim fn — one vm_read_overwrite per
   window, no fault loop), the mint-registry snapshot
   (publish_mint_snapshot / mint_snapshot_classify in state.rs, the
   AtomicPtr publication pattern), and the seam walk audit
   (APX_CE_R31_WALK). All OFF in clean runs; clean-run rc unchanged.
3. BASELINE RE-VERIFIED before the runs: probe rc -10 3/3, suites all
   baseline-matched (above), numpy .so sha 700142ac stock before AND
   after.
4. Per signal-exit discipline: NO crashing state committed. The R31
   instruments are stashed from THIS worktree as **"r31 WIP"**; this
   doc is the doc-only commit.

## NEXT (R32) — priced

1. **THE HANDLE-LIFETIME AUDIT (primary, now exact)**: the crash
   pc is a dropped CeObject handle address that a numpy-side word kept
   and later blr'd. Find WHICH numpy-side word holds it: at the seam
   (or a new env-gated sweep AFTER the seam dump), scan the LONG
   descr's full tail (0x2f5218+0x0..0x3e8, read-gated per word) for
   any word that (a) is a heap VA and (b) EXACTLY equals a minted
   handle address in the published snapshot — print the offset, the
   class tag, and the word. One run names the holding slot. The R13
   ruling's warning ("the anchor's LONG tail wire writes [LONG+0x3c8]
   = a MINTED heap block") is the historical precedent: audit whether
   ANY current wire/anchor face still stores a drop-able handle into a
   descr word, and whether the +0x3a8 singleton tail's OWN +0x3c8-style
   second hop is the holder.
2. **THE LIFETIME FACE (only if step 1 names OUR slot)**: the holding
   word must carry either a static (image) pointer or an immortal
   mint. If the slot is OURS (a face we own), reseed it with the
   walk_meta shell (the same repair family the +0x3c8 faces use,
   exact-word gated + idempotent). If the slot belongs to numpy's own
   wrap product holding OUR handle, the face is a mint-side pin: keep
   the minted block alive for the process (leak-on-mint for the descr
   band shapes only — bounded count, the shells' existing posture).
   Do NOT land a face against the REUSED block (post-drop bytes are
   foreign; any store races the new owner).
3. **THE REUSE-HARDENING DIFFERENTIAL (secondary, cheap)**: one env-
   gated write arm that fills dropped-mint blocks with 0xdf bytes
   before free (a debug-poison allocator wrapper for new_handle_sized
   only) — if the crash pc's far-page dump then reads 0xdfdfdfdf…,
   the transfer goes through the DEAD block itself (no reuse at all);
   if it reads the foreign control-block shape, reuse is real. This
   distinguishes "numpy holds the dead ADDRESS" from "the block was
   recycled and numpy holds a REUSED word" — they have different
   faces (lifetime-pin vs slot-repair).
4. KEEP: the corrected catcher with the R31 window/chain dumps
   (permanent), the mint snapshot (the classification instrument for
   every future "is X ours" question), APX_CE_R31_WALK. LLDB stays
   walled; GuardMalloc class stays the sibling's.

Marker state: exec_gets_past_ctor_wall / legacy_band_still_registered
/ dtypemeta_face_shapes remain pinned at their R28 values (NOT
re-pinned; corpus-only-grows).
