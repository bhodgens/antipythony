# T5 SCALAR ROUND 37 — SESSION RECORD

Date: 2026-12-13 (MST). Worktree: **fx-t5r37** (`/Volumes/tmp/apwt/fx-t5r37`,
branch `fix-t5-r37` = origin/fix-189 tip 2fe09ca3, the R36 record). Own
target dir `/Volumes/tmp/aptarget/fx-t5r37`, CARGO_BUILD_JOBS=4. This round
executed the R37 priced arms of NEXT-T5-SCALAR-R36.md — (1) the kind-cell
identification, (2) the mint-producer census, (3) the unscanned-slot walk —
and they answered ALL THREE priced questions in one pass, which DECODED the
wall and priced the face; the face landed-in-stash and **THE STOP MOVED**
(rc 138 → 139, SIGBUS-at-mint → SIGSEGV inside numpy's own BOOL_to_STRING,
3/3 release AND debug at the same new classified stop). **GATE NOT MET**
(signal exit — faces + instruments stashed as "r37 WIP"; this doc is the
doc-only commit).

## EXECUTED — the R37 priced arms (all first-hand, 3/3 each)

Instruments in `crates/ap-ce/src/{state.rs, exports_alias consumers}` +
`crates/ap-run/src/ce_bridge.rs` (UNCOMMITTED, in the stash), all
read-gated through the fault-free `apx_read_words` shim, env
`APX_CE_R29_FAULTPC` + `APX_CE_R31_WALK` + `APX_CE_R36_MINTTRACE` +
`APX_CE_TRACE`:

- **ARM 1 — THE KIND-CELL IDENTIFICATION** (priced step 1, the primary):
  new `kind_cell_name` (state.rs) — the full 33-cell reverse map (every
  LAYOUT_NAMES cell, not kind_of_word's 12) + a cell-adjacent off-center
  decode — wired into the crash handler as `R37 KINDCELL`. Result
  (3/3 release): `pc_block word1=0x103846480 kind=PyLong_Type` (all
  3 runs, per-run slid cell address, IDENTICAL kind every run).
  **THE PC MINT IS A CeKind::Int new_handle** — a plain `from_value(
  Value::Int)`-class mint, NOT a FunRec/pycfunc block, NOT the scalar
  layout block (whose ob_type is the PyLongArrType static), NOT a Str.
- **ARM 2 — THE MINT-PRODUCER CENSUS** (priced step 2): `mint_census_
  record/drain` (state.rs) appends (addr, tag) at EVERY note_minted_tag
  site (bounded 4096); the identity-pack seam drains and prints the tail
  as `R37 CENSUS`. Result: the window saturates (4096 mints between seam
  events — str_block/pydict_block/new_handle traffic), so the pc mint
  itself (minted before the crash event's seam) is NOT in the printed
  tail — the census bounds the producer SET (plain-new_handle sites)
  and ARM 1 narrows it to the Int-kind sites
  (PyLong_FromLongLong / PyLong_FromString family / PyLong_FromByteArray
  / PyModule_AddIntConstant / from_value(Value::Int)). The exact producer
  is pinned indirectly by ARM 3's frame attribution instead — see below.
- **ARM 3 — THE UNSCANNED-SLOT WALK** (priced step 3): `R37 SLOTWALK` —
  the FULL faulting-frame sweep [sp .. sp+0x2000] per-word through the
  shim, printing every slot whose value EQUALS the crash pc. Result
  (3/3 release, byte-stable offset set): **SEVEN pc-holding slots** —
  `sp+0x20, sp+0x2a8, sp+0x2c8, sp+0x2e8, sp+0x330, sp+0x4b0, sp+0x4e8`
  — the SAME seven offsets in all 3 runs (and in the debug binary's
  equivalent window). The lowest, `sp+0x20`, sits in **PyArray_Pack's
  OWN saved-register window** (Pack's prologue `stp x24,x23,[sp,#-0x40]!`
  → [sp+0x20] = saved **x20** = Pack's ORIGINAL x0 = **descr0**) —
  numpy passed OUR Int mint block AS descr0.

## THE DECODE (new ground truth, all first-hand this round)

Cross-referencing ARM 1+3 with a fresh disassembly of the stock .so
(700142ac, nm/objdump first-hand) and the R31 seam dump:

- **descr0 IS our Int mint.** Pack (0xd4940) receives x0 = descr0 = the
  pc-address mint (saved x20 = [crash_sp+0x20] = pc, 6/6). The mint is a
  prior identity event's `SCALAR-CTOR` product retained as the ufunc's
  cached initial (get_initial_from_ufunc holds it across events — the
  `stp x22,x21,[sp,#0x20]` frame keeps the object alive; ARM 3's
  sp+0x2a8..0x4e8 slots are the SAME pointer spilled in the caller
  frames above).
- **Pack classifies it plain-int and walks [LONG_Descr+0x3c8]**:
  descr0's +0x1c ≠ 0x11 (not StringDType), so Pack calls
  discover_dtype_from_pyobject, which classifies the mint
  (ob_type = the PyLong_Type CELL per ARM 1) as plain `int` and answers
  x23 = the LONG_Descr static (R30 ground truth: x0 = image+0x2f5218 at
  the crash). Then `Pack+0x2b0 (d49a0): ldr x8,[x23,#0x3c8]; ldr x8,
  [x8]; blr x8`.
- **THE SMOKING GUN — the walk shell's word0 is DRIFTED +8.** Shell
  creation prints `word0=0x109fd9038` (= base+0xd1038, the aligned
  discover ENTRY our wire writes). The LAST seam dump before the crash
  prints `blk_w0=0x109fd9040` (= base+0xd1040, entry+8). The R22 repair
  trace shows the drift timeline live: `d1067` (tagged — repaired) →
  `d1040` (ALIGNED — the tagged-gate `w0&7==7` SKIPS it) → crash. The
  R22 family gate has a HOLE exactly one word wide: the aligned
  mid-prologue variant.
- **THE TRANSFER MECHANISM, end to end**: `blr` into discover+0x8
  (`add x29,sp,#0x10`) enters discover_descriptor_from_pylong with BOTH
  `stp` prologue pairs skipped — x29/x30 and x20/x19 never spilled, the
  frame is unbalanced. Discover's `b PyArray_DescrFromType` tail path
  RETs through the garbage x30 loaded by the skipped-prologue epilogue —
  one of those stack words holds the spilled descr0 (our Int mint,
  Pack's saved x20) — the ret transfers to the MINT ADDRESS: pc = lr =
  the mint, SIGBUS, exactly the R30–R36 classified stop.

## THE FACE (landed-in-stash) + ITS RESULT

`repair_numpy_long_descr_block` (state.rs) gains the aligned-variant arm:
any live shell word0 strictly inside `(entry, entry+0x78)` — tagged or
ALIGNED — rewrites to the aligned entry `base+0xd1038` (the same
idempotent content gate, one new clause: `mid_entry = untagged > entry
&& untagged < entry + 0x78`).

Result (3/3 release + 3/3 debug, fresh mtime-verified binaries): the
repair fires on the `d1040` variant every event, the SIGBUS-at-mint stop
is **GONE** (no KINDCELL line — the crash no longer involves the mint
block at all), and the probe now dies at a NEW stop:

- rc **139** (SIGSEGV) release 3/3 + debug 3/3, pc = BOOL_to_STRING+0x6c
  (numpy's own image code — the bool/STRING cast loop's PyArray_Scalar
  return path), far = **0x30**, esr = 0x92000006, identical every run.
  The wall ADVANCED from our-mint-transfer into numpy's internal
  setitem/cast machinery — one band deeper.

## GATE RULING: **NOT MET** (signal-exit face rule — the new stop is
still a signal exit, rc=139 3/3 rel+dbg; faces + instruments stashed as
"r37 WIP" from THIS worktree; doc-only commit only). Base-A/B: the
stock r36 binary re-run in-session reproduced rc=138 at the OLD stop
under the identical env — the rc 138→139 delta is the face's, not env.

## SUITES (sequential, own target dir, fresh binaries, mtime-verified)

- probe rc **139 3/3** release (54MB binary, Dec 13 13:18) + **139 3/3**
  debug (214MB binary, Dec 13 13:23)
- strdtype **8 passed / 3 failed** (baseline 8/3)
- numpyexec **10 passed / 1 failed** (baseline 10/1)
- numpy189 **10 passed / 1 failed** (baseline 10/1)
- stdlib_modules **60 passed / 0 failed** (baseline 60/60)
- values **53/53 PASS** (probes/values_corpus_gate.py, AP_VALUES_BIN =
  fresh release bin)
- numpy .so sha256 **700142ac** stock verified BEFORE and AFTER all runs.

## EXIT: doc-only commit + stash (signal-exit discipline)

The R37 instruments (KINDCELL + CENSUS + SLOTWALK) AND the aligned-
variant repair face are stashed from THIS worktree as **"r37 WIP: …"**.
This doc is the doc-only commit. `r37logs/` stays untracked.

## NEXT (R38) — priced

1. **THE BOOL_to_STRING far=0x30 DECODE** (primary): the new stop is
   numpy's own BOOL_to_STRING loop (`ldr x8,[x20,#0x38]` /
   `bl PyArray_Scalar` region) faulting at far=0x30. Price: which
   pointer is NULL+0x30 — x20 (the array/descr iterator Pack handed the
   cast loop) or a shell slot. One catcher line: dump x20/x4/x8 + the
   [x+0x30..0x40] words at the crash. If it is OUR shell's +0x38
   (`walk_slots` is zeroed past word0 — the setitem family reads
   descr->f@0x38 and walks [f+0x28]), seed the shell's +0x38 with the
   real `_pylongdtype_slots` static (base+0x2ffd78) the R15 face already
   grounds.
2. **THE INT-MINT descr0 SHAPE** (paired): descr0 = a bare CeObject mint
   reaches numpy's cast machinery expecting a real descr
   (elsize@0x1c, aligned-8@0x38, f@0x38...). Price the minimal descr
   fields the UBYTE/BOOL pack-cast needs on the mint itself (the
   R14 walk-shell shape at the MINT, not the static).
3. **THE CENSUS CAP** (cheap): raise the census cap to 64K or drain per
   GATE event so the producer census covers the pc mint directly —
   closes the ARM 2 gap for the record.
