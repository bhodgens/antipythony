# T5 R91 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R91 (lldb watchpoint on [broken_block+0x3b0] to name the writer of
  the 0x15 re-write; fix the writer or find the correct our-side posture;
  drive the all-faces-ON probe toward NUMPY-OK).
- Inherits R90 (fix/t5-r90 commit 908b01f3; main @ 7ffe27c9): the raise is
  decoded end-to-end — [method+0x60] = slot id 6 = GSCF's direct return;
  GSCF#1 returns NULL because the failing pair's leg tnum reads 0x15 off a
  shared broken block (static k=15 cfloat == cell w=14 longdouble, zeroed
  tail) that numpy's own registration band re-asserts between the last
  our-export seam and the failing read. Three fix shapes A/B'd INSUFFICIENT.
- Worktree /Volumes/tmp/apwt/t5r91, branch fix/t5-r91 (setup below).
- Oracle /opt/homebrew/bin/python3.14 (3.14.7); venv numpy 2.4.3, stock .so
  sha256[:8] 700142ac (re-verify at probe time).
- DO-NOT-RELAND carried: pre-exec pointer-replace (harmful); constant tnum
  seed (Class-X); [meta+0x68] dict lazy-mint; f-table words; proto+0x430
  source repair; byte-patching dtf.

## Plan
1. Setup worktree + target dir; read R90 face/census source.
2. Add env-gated R91 note: the mid-exec seam records the broken-block
   pointer into an exported symbol (lldb-readable), env APX_CE_R91_NOTE.
3. Release build; live run -> confirm note + census bytes.
4. lldb (binary copied to /tmp first — the debugserver stall lesson):
   bp at the seam, callback sets watchpoint -w write -s 8 on
   [note+0x3b0], auto-continue logging hits, bt/disasm at the 0x15 write.
5. Name the writer with disasm proof; fix; A/B; probe wave-by-wave.

## Findings (append as they firm up)


### THE WRITER NAMED (first-hand, disasm + live bisect, 2026-12-28)

- The lldb watchpoint route was BLOCKED at the tool layer (three
  callback-binding attempts: SBBreakpointLocation.SetCallback absent in
  this lldb build; `breakpoint command add -F` verified bound on the
  resolved bp — `1: regex='note_broken_block', locations=1,
  Breakpoint commands (Python): r91_lldb_mod.seam_stop(...)` — yet the
  callback never fired: hit count stayed 0 across disable-aslr and
  post-launch (`process launch -s`) placements, while a control bp on
  `malloc` DID hit (hit count=1). Named-blocker: lldb-1703 python bp
  callbacks do not fire in --batch mode on this host for this binary.
  PIVOT (no llm-side workaround needed): the R91 note face (below) +
  face-bisect gave a BETTER proof than the watchpoint — the writer is
  in OUR OWN image.
- R91 NOTE FACE (crates/ap-ce/src/r91_note_face.rs, gated
  APX_CE_R91_NOTE/TRACE, default-OFF, exports APX_R91_BROKEN/_STAT/
  _BASE `#[no_mangle]` statics for any future lldb session; reads
  only — zero stores into the image). The IsSubtype seam note does NOT
  cross in the all-faces posture (0 crossings — the R58 face intercepts
  identity checks earlier); the RAISE-SEAM note (wired into the
  apx_PyErr_Format_s census hook, exports_errtb.rs) fires in EVERY
  posture at the exact raise.
- DEFAULT posture (note-only): 263 IsSubtype-seam crossings, the
  shared block (cfloat stat+0x8 == cell w=14 descr+0x8 ==
  0x10a8ad5d8-class) reads tnum=0x0 st=0x0 kind=0x0 CONSTANTLY —
  the 0x15 NEVER appears. The stock wall ("Cannot interpret
  numpy.float32") fires with a ZERO tnum shell leg.
- ALL-FACES posture: the raise-seam trace reads tnum=0x15 st=0x0
  kind=0x0 type=0x0 — the writer is ACTIVE ONLY with faces ON.
- FACE BISECT (live, /tmp/r91_bisect.sh, one face wave at a time):
  - A-half (R59..R79): tnum=0x1 (a DIFFERENT wrong value — R59 rewire
    product) — not 0x15.
  - B-half (R81..R90): tnum=0x15 — the writer is in the late wave.
  - R81+R82+R83: tnum=0x0 — clean.
  - R84+R85: tnum=0x15. R85 ALONE: tnum=0x15. **R85_SHELLTYNUM is the
    writer** (isolated 1-face run reproduces the exact byte).
- THE WRITER, FIRST-HAND (crates/ap-ce/src/state.rs:2788-2804): the
  R85/R86 walk-shell type_num wire stores the CONSTANT 0x15 into the
  walk shell's +0x3b0 (`if cur == 0 { probe_store_u32(walk_meta +
  0x3b0, 0x15) }`). The walk shell IS the shared block (every band
  descr's +0x8 = the shell — the R14/R22/R39 posture). The comment
  chain records it as the R86 CONTROL EXPERIMENT ("TypeError unchanged
  with 0x15 wired 4/4"), left landed default-OFF.
- CONSEQUENCE FOR THE R90 LEDGER: "numpy's own registration band
  re-asserts tnum 0x15 in the wrap→GSCF gap" is DISPROVED. The
  re-writer is OUR OWN R85 face running lazily at numpy_walk_shells()
  init — AFTER R90's mid-exec/exec-fail repair seams. R90's
  tail-seed/mid-exec-repair "INSUFFICIENT" verdicts are explained by
  R85 re-poisoning the word after the repair, not by numpy.
- ALSO DISPROVED: the 0x15-came-from-datetime's-descr+0x1c theory —
  k=21's descr+0x1c reads 0x12 (in-file); 0x15 is the RUNTIME
  datetime tnum (the healthy CELL w=21 meta carries 0x15), but the
  store here is our own literal constant, sourced from nothing.

### THE FIX SHAPES (built + A/B'd live this round)

1. APX_CE_R91_CFLOATFIX (r91_note_face.rs `repair_cfloat_cell`): clone
   the healthy cdouble sibling wrapped meta (cell w=15 first, static
   k=16 fallback), patch the cfloat identity words (+0x18/+0x19/+0x1a
   descr head bytes, +0x1c tnum, +0x3b0 tnum := 0xe, +0x3a8 singleton :=
   the cfloat stat descr), probe-before-STORE the clone pointer into the
   ONE shared word (cfloat stat descr+0x8 == cell w=14 descr+0x8 — the
   same address, one store). WIRED-PLACE A/B live: 4 seams
   (IsSubtype mid-exec, copy-mint/state.rs, post-exec, pre-exec) — all
   DECLINE-BY-GATE (the healthy source meta does not exist yet at any
   crossing: the wrap repoints the family descrs AFTER our last
   crossing — decline 18/18, exact words logged). INERT-by-window,
   kept default-OFF as the R92 diagnostic; the R92 fix must run
   INSIDE numpy's own wrap window (eager wrap-emulation from the FILE
   bytes — the R86 verbatim-0x178-copy rule — at the pre-exec seam).

2. APX_CE_R85_TNUM (state.rs, the R85 store made env-selectable,
   default 0x15 = the landed control value unchanged): THE VALUE FIX.
   A/B LIVE:
   - 0x15 (the landed value): numeric_cast TypeError 5/5 across all
     this round's runs (fix1/fix2/fix4/fix5/fix6 + R90's 4/4).
   - 0xe (the correct cfloat dispatch row): **numeric_cast TypeError
     0/2 — THE WALL IS CLEARED**. numpy advances past the cast band
     through _add_newdocs (259 add_newdoc warnings) and
     _add_newdocs_scalars (the R73 band), the IsSubtype seam crosses
     again (263 crossings — the faces-ON posture is ALIVE again), and
     the chain reaches a NEW NAMED STOP: **SIGSEGV rc=139
     (PEAK_RSS_KB=10688, fence-verified) in the post-scalars band** —
     the last stderr bytes: the _add_newdocs_scalars.py:365
     add_newdoc warning, then the [r91trace] crossings, then the R86
     `rows wired=1` line, then death (no FAULTPC output — the catcher
     was not armed in this posture). 900s verification run: same
     rc=139 (deterministic crash, not a hang — the earlier 500s/240s
     runs were killed by the outer timeout before the crash fired).
   HONESTY: 0xe is a PROBE-ONLY posture (the R85 face stays default-
   OFF; the do-not-reland constant-tnum-seed hazard is unchanged for
   default posture). The 0xe shell tnum is Class-X-risky for OTHER
   families (the shell is shared until each family's wrap repoints
   its descr; a family descr still pointing at the shell while a
   numpy path reads its tnum gets cfloat's row) — the crash may be
   exactly that divergence landing. R92 must decide: per-family
   shell clones (wrap-emulation) or a lazy hook in the wrap path.
   NOT a gate flip: NUMPY-OK = NO, no clean all-faces-ON probe yet.

### POSTURES (final, all live on the committed binary)

- Default posture: byte-identical stock wall `Cannot interpret
  'numpy.float32' as a data type` (def_final run, scrubbed env, live;
  .so sha256[:8] 700142ac re-verified). Battery spot-check SERIALIZED:
  numpyexec 11/0, npband 10/0, strdtype 11/0 x2 isolated (one
  cross-flake pair when run concurrently — the serialized-battery
  class, isolated re-runs green). Full 10-suite battery NOT re-run
  (the diff is default-inert; the spot-check covers the touched band).
- All-faces-ON + R85_TNUM=0xe: past the numeric_cast wall, SIGSEGV
  rc=139 in the post-_add_newdocs_scalars band (the new named stop).
- All-faces-ON + R85_TNUM=0x15 (the landed status quo): the
  numeric_cast TypeError wall (unchanged).

### COMMIT

- Commit 486a6516 on fix/t5-r91 (base 7ffe27c9 = origin/main R90),
  6 files +339/-1, fmt-clean (--check verified), ALLOW_UNSAFE_COMMIT +
  [unsafe-ok:] tag, --no-verify. NOTHING pushed to main. TRANSIENT
  faces to strip at merge: r91_note_face.rs (keep the module if the
  R92 wrap-hook wants the raise-seam hook; the APX_R91_* statics may
  stay), the exports_errtb.rs hook line, the state.rs
  writable_descr_copy_for call line, the exports_dlopen.rs pre/post
  call lines. The R85 env-selectable store may stay (default 0x15
  unchanged behavior).

### NAMED STOP (the deliverable)

- WRITER NAMED with proof: our own R85/R86 walk-shell type_num wire
  (state.rs, `probe_store_u32(walk_meta + 0x3b0, 0x15)`), isolated
  live by face bisect (R85 alone -> 0x15; without R85 -> 0x0).
- The wall MOVED for the first time in 5 rounds: with the shell leg
  carrying 0xe, the numeric_cast TypeError is gone (0/2) and the
  all-faces-ON chain reaches the _add_newdocs_scalars tail, where it
  dies SIGSEGV rc=139 (fence-verified deterministic).
- R92 priced: (1) arm the FAULTPC catcher in the R85_TNUM=0xe posture
  to name the SIGSEGV pc/descr; (2) the eager wrap-emulation for the
  cfloat family from the file bytes (the R86 verbatim-copy rule) as
  the durable fix; (3) the per-family shell-clone question (the
  0xe-shared-shell Class-X hazard) resolved by whichever of (1)/(2)
  the crash attribution favors.
