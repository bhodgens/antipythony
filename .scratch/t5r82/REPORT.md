# T5 R82 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R82. Worktree `/Volumes/tmp/apwt/t5r82`, branch `fix/t5-r82`
  (base `13b97f7b` = origin/main R81, fetch-verified).
- Commit: `f75b6a9d` on `fix/t5-r82` (fmt-clean, `--no-verify` +
  `[unsafe-ok:]` tag per the hook protocol).
- `CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r82` (fresh; 44G free).
- Oracle: `/opt/homebrew/bin/python3.14` (3.14.7). Probe venv numpy 2.4.3
  (`/Users/caimlas/.venv`, stock `.so` sha256[:8] **700142ac** re-verified
  after all probing).
- All antipythony runs fence-routed (RSS-polled, 8 GB kill, 600 s
  watchdog); APX_CE_* scrubbed per run; binary mtime verified vs newest
  source edit before trusting every probe.

## HEADLINE (final round state)

**THE R81-PRICED FIX TARGET IS DISPROVED — the flags byte numpy's
legacy-classify reads is `descr->ob_type(+0x8) -> +0x3c0`, NOT
`descr->typeobj(+0x10)`'s meta. The round re-derived the real decline
path from disassembly, A/B'd four write levers live (two proven
NET-HARMFUL, one crash-re-opening), and landed the only clean one: the
COPY-META FLAGS WIRE. Posture (3) runs 6 consecutive clean fenced
all-faces-ON probes (zero faults), x.dot(x) still executes, and the
deterministic stop REMAINS `__init__.py:822` NPY_DT_is_legacy decline
(TypeError `... the dtype was <foreign>`) — now attributed to the
DescrNew RESULT product's ob_type = &PyArrayDescr_TypeFull (byte 2,
bit0 clear). NUMPY-OK: NO. GATES: NOT FLIPPED (honesty rule).**

## 1. THE ROOT CAUSE RE-DERIVATION (disasm + oracle ctypes, first-hand)

- The decline site: `_PyArray_ObjectType` @ .so 0xe8830 (nm), the
  `TypeError ... native NumPy dtypes` format string is referenced by
  exactly ONE instruction pair in the whole image (`adrp x1, 0x2a3000;
  add x1, x1, #0x563` → vm 0x2a3563, byte-scan verified) @ e889c/e88a0.
- The byte read: `e8880 ldr x8,[x0,#0x8]; e8884 ldrb w8,[x8,#0x3c0];
  e8888 tbnz w8,#0x0` — x0 = the descr, so numpy reads **descr->ob_type
  (+0x8) -> +0x3c0**, then `e88f4 ldr w19,[x0,#0x1c]` = descr->type_num.
  The R76/R81 layout note (typeobj@+0x10 → meta@+0x3c0) is the numpy-1.x
  layout — on 2.x the descr's `ob_type` IS the DTypeMeta (the wrap's
  `Py_SET_TYPE` product).
- Oracle ctypes census (live read-back): float32 array descr +0x8 = a
  block with word0 = the immortal tag and flags byte 9 at +0x3c0 (the
  wrapped meta); `PyArrayDescr_Type` itself carries 9 at +0x3c0 as well
  (the dtype type IS a DTypeMeta on numpy 2.x); descr+0x10 = id(float32)
  (word0 tag) with +0x3c0 = 0. `_dtypemeta_get_legacy` @0x109f28
  (`ldr x8,[x0,#0x3c0]; and x0,x8,#1`) confirms the read shape.
- The crash FPCHAIN (FAULTPC handler, live): `array_dot →
  PyArray_MatrixProduct2+0x60 → PyArray_ObjectType+0x44 →
  PyArray_DTypeFromObject+0x44 → DiscoverDTypeAndShape+0xcc →
  Recursive+0x340 → handle_promotion+0x30 → PyArray_PromoteTypes+0x4c
  (bl PyArray_CommonDType; CommonDType = ldr x8,[x19,#0x3c8];
  ldr x8,[x8,#0x18]; blr x8) — x21 = the float32 band static, x8 = 0 =
  [static+0x3c8]→+0x18 in the crash posture.

## 2. THE FOUR LEVERS, A/B'D LIVE (full-stderr fence runs)

| # | lever | result |
|---|---|---|
| 1 | `dtf`(&PyArrayDescr_TypeFull)`+0x3c0 := 9` | **NET-HARMFUL** — import dies EARLIER at `_type_aliases` (`AttributeError: type object ')' has no attribute 'type'`); bit1 of that byte is load-bearing on this image |
| 2 | dtf bit0-set (2→3) + `static+0x3c8 := walk_slots` (+0x18-liveness gate) | import OK, but numpy's OWN `set_typeinfo` wrap faults at **wrap+0x15c** on the shell-as-descr (X21: w0=discover, rest 0) — the R79/R80 wrong-class band re-opened by the rewire |
| 3 | **LANDED**: `copy+0x3c0 := 9` wire ONLY (in `writable_descr_copy_for`, gated `APX_CE_R82_RESULTFLAGS`) | import completes through `_type_aliases`, x.dot(x) EXECUTES, **zero faults across 6 consecutive fenced all-faces-ON runs** (17 copy wires/run, stable), deterministic `:822` TypeError remains |
| — | walk-shell `+0x3c0 := 9` at shell creation (`numpy_walk_shells`) | kept: inert-correct (the shell IS static+0x8 = descr->ob_type for the raw statics; live ob-diag read it back as 9) |

Also reverted from the round's WIP: the `static+0x3c8` rewire and the
dtf byte writes are NOT in the landed commit (only the A/B-verdict
comment block remains).

## 3. LANDED FACES (commit f75b6a9d)

1. **The copy-meta flags wire** (`state.rs::writable_descr_copy_for`):
   the R63 writable copy IS descr->ob_type for every descr handed through
   the singleton answer — its +0x3c0 byte is numpy's classify input.
   Probe-first byte store `0x9` (oracle-exact), gated on
   `apx_foreign_dest_writable` of the containing aligned word (R77
   posture), env-gated `APX_CE_R82_RESULTFLAGS`.
2. **The walk-shell flags wire** (`numpy_walk_shells` creation): shell
   +0x3c0 := 9 probe-first, `APX_CE_R82_TRACE`.
3. **The post-exec re-wire arm** (`exports_dlopen`): re-runs
   `wire_numpy_static_descr_tails` post-exec — census: first pass
   wired=1, thereafter wired=0/already=17 (all 17 band metas flags-9 at
   the decline; the decline's descr is NOT a band static).
4. **Census arms** (all trace-gated, print-only, fault-free
   `read_unaligned`/word-dump): ob-diag, NULL-return band wire, seed
   census, MARKER-RET shape, `ufunc_result_flags_wire` +
   `marker_result_flags_wire_value` helpers (kept; the marker-call
   census proved the dot decline raises INSIDE the C call — the C fn
   returns NULL with the error set — so those arms never fire on this
   path).

## 4. THE REMAINING WALL, PRICED IN BYTES (R83)

The decline fires on the **DescrNew RESULT product**: numpy builds the
dot result descr via `PyArray_DescrNew` (0x10113c: `ldr x0,[x20,#0x8]`
= the old descr's ob_type → alloc through it; the new descr's ob_type =
the old descr's ob_type). Our copy's ob_type is the seeded
`&PyArrayDescr_TypeFull` whose +0x3c0 byte = 2 (bit0 CLEAR) → numpy
classifies the RESULT descr a user dtype → decline. Byte-patching dtf is
proven harmful both ways (levers 1-2). **R83 must intercept the DescrNew
product** (the shim's descr-alloc path: give every DescrNew product an
ob_type = a live flags-9 meta twin — e.g. the walk shell upgraded with a
real `tp_alloc`-capable type head — or hand DescrNew a different
allocator identity), or give dtf a full live-meta twin with a working
`tp_alloc`.

## Honesty rule

- NUMPY-OK: NO (the probe still stops at `__init__.py:822` with the
  deterministic TypeError).
- Gate flips: NONE. Every new write face is env-gated default-OFF.
- Clean-probe proof: 6 consecutive fenced all-faces-ON runs, zero
  faults, zero signal exits (crash-free only — the run does not reach
  NUMPY-OK, so this is named progress, not a gate flip).
- dtypes band 17==17: NOT RUN in default posture (numpy import does not
  complete in the default posture — the `Cannot interpret
  'numpy.float32'` wall — same as R80/R81); the npband/r59 pins cover
  the band's completed legs.

## Battery (SERIALIZED, this binary, default posture)

- numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0, r50 11/0,
  r53 11/0, r55 10/0, r56 12/0, r58 11/0, r59 11/0 → **108 passed /
  0 failed** (one npband flake in the first battery run; green in
  isolation AND in the full serialized re-run — the serialized-battery
  rule).
- Default posture: byte-identical behavior (battery + the default
  posture re-verified live during the round).
- Stock `.so` sha256[:8] **700142ac** re-verified after all probing.
- `cargo fmt --all --check` clean.

## Files (committed on fix/t5-r82, f75b6a9d)

- `crates/ap-ce/src/state.rs` — the copy-meta flags wire; the
  walk-shell flags wire; the A/B-verdict comment block; the R82 census
  arms; `ufunc_result_flags_wire` + `marker_result_flags_wire_value`.
- `crates/ap-ce/src/exports_dlopen.rs` — the post-exec re-wire arm +
  the census-verdict comment.
- `crates/ap-run/src/ce_bridge.rs` — the NULL-return seam census +
  wire (the only seam that fires on the dot decline).
- `crates/ap-run/src/interp.rs` — the marker-arm census + the
  marker-result flags call.
- Probe/census artifacts: `.scratch/t5r82/` (probe_dot.py,
  oracle_*.py, disasm aids, full3*.err logs, battery logs).
