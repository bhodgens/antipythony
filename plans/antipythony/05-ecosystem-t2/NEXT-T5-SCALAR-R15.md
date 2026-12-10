# NEXT-T5-SCALAR-R15 — the walk-band decoded + two new gates implemented, but the
# GATE IS NOT MET: the stop is UNCHANGED from R14 (set_typeinfo+7428, EXC_BAD_ACCESS
# address 0x1a8, rc=139 3/3 deterministic — the R15 faces are stashed, no commit).
# Baseline re-verified green after the stash: probe rc=0 3/3; strdtype 11/0,
# addtype 10/0, numpyexec 11/0, numpy189 10/0, detach 10/0, values 53/53.

Date: 2026-12-07. Branch fix-t5-r15 @ b5101ea3 (worktree
~/.git/worktrees/fix-t5-r15, the worktree's .cargo/config.toml pins
target-0304c). ALL R15 work (+ the re-landed R14 faces +
R15-WIP-NOTES.md) in stash@{0} at close.

## WALK-CHAIN DECODE (all first-hand: disassembly + file bytes)

1. THE R14 STOP CHAIN (set_typeinfo+7428 = file 0xac20): ldr x8,[x22,#0xa80]
   (x22 = the 0x2f5000 page → the cell at 0x2f5a80) → [x8,#0x8] → [x8,#0x3c8]
   → ldr x8,[x8,#0x1a8] with x8 = 0. Cells 0x2f5a10..0x2f5ac8 = a 24-entry
   POINTER TABLE to the descr statics (file-verified; 0x2f5a80 = &CFLOAT).
2. THE WRAP LOOP (set_typeinfo+928..): wraps all 24 legacy descrs IN ORDER
   from those cells. dtypemeta_wrap (0x108608): mints a 0x1f8 class block +
   a 0x3e8 prototype copy (memcpy from 0x302080), stores x25@copy+0x18,
   x24@copy+0x100, x22@copy+0x3c8, PyType_Ready, PyDict_New@[x22+0x68],
   x21@copy+0x3a8, [x21+0x10] refcnt walk, +0x3b8/+0x3b0, memcpy
   (x22+0x70, x23, 0x178), MapPyTypeToDType, `str x20,[x21,#0x8]`
   (Py_SET_TYPE — THE in-place face R14 named). After each wrap:
   [copy+0x30]/[copy+0x58] slots stores.
3. THE WALK BAND: 17 statics at +6132..+9000 plus cells 0x2f5a58..0x2f5a80 +
   0x2f5ac8 later: [cellN]->[+8]->[+0x3c8]->[+0x1a8] (inlined PyType_Ready
   tp_dict lazy creation). +0x3c8 = 0 for every not-yet-wrapped descr —
   the R14/R15 stop.
4. THE 0x78-STRIDE OVERLAP (CRITICAL): the descr statics are 0x78 BYTES
   apart (file-verified; no descr exceeds 0x78). static+0x3c8 lands INSIDE
   THE NEXT DESCR (LONG+0x3c8 = CFLOAT+0x8 = its ob_type!) and inside the
   CELL TABLE (CDOUBLE+0x3c8 = 0x2f5a18 = the BYTE cell; CLONGDOUBLE+0x3c8 =
   0x2f5a90 = the CDOUBLE cell). The R14 LONG-only wire corrupted CFLOAT's
   ob_type; ANY +0x3c8 walk-band store is unsound except for band-tail
   descrs whose tails land in static-free MergedGlobals past 0x2f5ad0.
5. THE PROTOTYPE COPY HAS NO +0x3c8: the wrap's memcpy is 0x3e8 bytes
   (0x302080..0x302468); copy+0x3c8 would read the DTypeMeta band. The
   copy's real tail words are +0x30 (setitem) and +0x58 (unpacksetitem),
   set by numpy right after the wrap; copy+0x1a8 (0x302228) is file-zero.
6. THE +7428 WALK'S NEED: [descr+0x8] must point at something with a
   non-zero +0x3c8 whose +0x1a8 is 0 (lazy-dict cbz fires → PyDict_New
   str's a real dict INTO that word). On real numpy that object is the
   WRAPPED dtypemeta (Py_SET_TYPE landed); on our image descr+0x8 still
   holds the file word (&PyArrayDescr_TypeFull, +0x3c8 = 0) at walk time.

## WHAT WAS IMPLEMENTED (stash@{0})

- wire_numpy_walk_band_tails (state.rs, WALK_ONCE): runs FIRST at the
  pre-exec seam (before the R14 face). Per walk-band cell: reads the descr
  pointer (implausible skipped), re-asserts [descr+0x8] (final form: the
  MINTED indirection meta), stores the PROTOTYPE at [descr+0x3c8] ONLY when
  the target is OUTSIDE the forbidden extent base+0x2f4ec8..0x2f5ad0
  (descr band ∪ cell table) and the live word is 0 or image-internal.
- THE CELL-TABLE GATE (first R15 bug, found live): the first cut's
  forbidden extent ended at 0x2f5920 — CDOUBLE+0x3c8 (0x2f5a18, the BYTE
  cell) and CLONGDOUBLE+0x3c8 (0x2f5a90) slipped through; the store replaced
  a descr POINTER and the wrap loop crashed at call #2 with a non-pointer
  descr arg (lldb: fault `ldr w9,[x8]` x8=0 at wrap+348). Fixed (0x2f5ad0);
  wrap crashes GONE — exec reaches the late walk band 3/3.
- THE MINTED INDIRECTION SHELLS: the recorded-meta registry is EMPTY at the
  pre-exec seam (live: indirection meta=0x0), so the face mints two
  process-lifetime heap shells: walk_meta (0x400 zeroed; +0x3c8 =
  walk_slots) and walk_slots (0x200 zeroed; word0 = the rebased discover fn
  base+0xd1038, blr-safe). Every still-unwrapped descr's +0x8 = walk_meta →
  the +7428 walk reads [meta+0x3c8] = walk_slots, [walk_slots+0x1a8] = 0 →
  PyDict_New mints a dict into the heap shell (never a strided-static word).
- wire_dtypemeta_static_tail: NEW gate — a recorded meta whose +0x3a8 word
  lands 8-aligned inside the cell table is SKIPPED (cells are pointer
  slots; wiring one writes [cell+0x8] = the heap meta, corrupting the wrap
  loop's descr args).

## RESULT / THE WALL

- Wrap-call-2 crash: GONE (cell-table gate; exec reaches the late walk band
  3/3).
- THE +7428 STOP IS BACK AND UNCHANGED: rc=139 3/3, same PC, same address
  0x1a8. Live lldb at the stop: x8 = [CFLOAT] → [CFLOAT+0x8] → [+0x3c8] = 0.
  The descr ob_type words read RANDOM NON-POINTER DATA at walk time (live:
  CFLOAT+0x8 = 0xa9bb67fad65f03c0 — neither our walk_meta, nor the file
  word, nor a wrapped meta) — SOMETHING INSIDE EXEC SCRIBBLES THE DESCR
  BAND between the pre-exec wire and the late walk. The walk-band +0x8
  store demonstrably landed pre-exec, so the scribbler runs after the
  pre-exec seam and before +7428 — prime suspect: the wrap loop's own
  memory traffic (the 0x1f8/0x3e8 PyMem_Malloc'd blocks, or a mis-relocated
  memcpy/memmove destination), walking the band's 0x78-stride neighbors.
- exports_containers.rs tuple regions untouched.

## GATE (env -u CARGO_TARGET_DIR, target-0304c release)

- R15 faces live: probe rc=139 3/3 (set_typeinfo+7428, unchanged; no
  advance). GATE NOT MET → stashed, no commit.
- Baseline post-stash (rebuilt clean from b5101ea3): probe rc=0 3/3;
  strdtype 11/0, addtype 10/0, numpyexec 11/0, numpy189 10/0, detach 10/0,
  values 53/53. ALL >= baseline.

## NEXT stop (R16)

(a) The descr-band SCRIBBLER: watchpoint base+0x2f55e0 (CFLOAT+0x8) at
    exec entry (the R14 pattern: bp PyInit__multiarray_umath, wp on the
    slid word); the writer runs between the pre-exec wire and +7428. If it
    is the wrap's own copy traffic, the fix is in OUR PyMem_Malloc face or
    a gate on the wrap — not more wiring.
(b) If the band is transient during init (numpy-faithful), move the
    +0x3c8/+0x8 wire POST-exec again (the R13 seam) and use the R14
    per-event repair arm for the identity-pack Pack walk.
(c) If a wrapped meta SURVIVES exec (Bool's — call #1 completes), point the
    walk's +0x8 at that instead of a minted shell.

## Files (stash@{0})

- crates/ap-ce/src/state.rs (walk-band face + cell-table gate + minted
  indirection shells + wire_dtypemeta_static_tail cell gate + comments)
- crates/ap-ce/src/exports_dlopen.rs (walk-band face FIRST at the pre-exec
  seam)
- crates/ap-ce/c/apx_shim.c, exports_t5small.rs, exports_pyfunc.rs,
  value_conv.rs, crates/ap-run/src/ce_bridge.rs (re-landed R14 faces +
  incidental touches, unchanged semantics)
- plans/antipythony/05-ecosystem-t2/R15-WIP-NOTES.md (mid-round notes)
- plans/antipythony/05-ecosystem-t2/NEXT-T5-SCALAR-R15.md (this file)
