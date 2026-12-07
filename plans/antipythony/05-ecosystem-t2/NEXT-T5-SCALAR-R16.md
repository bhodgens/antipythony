# NEXT-T5-SCALAR-R16 — THE DESCR-BAND SCRIBBLER NAMED AND DEFEATED: it was OUR OWN
# R14 LONG_Descr repair arm. The +0x3c8 store value base+0x2ffd78 (_pylongdtype_slots)
# lands ON CFLOAT_Descr+0x8 (ob_type) via the 0x78-stride overlap — the same word the
# +7428 walk reads. Gate MET: probe rc=0 3/3 (the set_typeinfo+7428 stop is GONE; new
# classified stop = a NAMED TypeError inside exec). Suites: strdtype 11/0, addtype 10/0,
# numpyexec 11/0, numpy189 10/0, detach 11/0, values 53/53 (ap-conform corpus run
# manually: 53/53). R15 faces re-landed from the fd8dfa44 stash commit + R16 gates on top.

Date: 2026-12-07. Branch fix-t5-r16 @ <commit> (worktree
~/.git/worktrees/fix-t5-r16, .cargo/config.toml pinned to target-r16 — fresh
target dir, no shared-target SIGBUS).

## THE WATCHPOINT CAMPAIGN (lldb batch CLI + Python scripting via /tmp scripts)

The R15 brief's watchpoint plan needed TWO corrections before it produced data:
1. BASE FORMULA: base = pc - 0x135bcc ONLY at the PyInit breakpoint stop (an
   earlier round evaluated `$pc-0x135bcc` at the CRASH stop — set_typeinfo+7428 —
   and "corrected" to pc-0x115bcc, compounding a bogus +0x20000 shift; both
   early WP runs watched the wrong word, which is why "no hits").
   GROUND TRUTH for base derivation: module __DATA section load/file-offset
   (sbSection.GetLoadAddress/GetFileOffset) or FindSymbol at the bp stop.
2. PYTHON SCRIPTING WORKS this shape: bp at PyInit, delete, then
   `command script import` a module that arms SBTarget.WatchAddress(addr, 8,
   False, False, err) and loops Continue — every stop's stop-description is
   filtered for 'watchpoint' (crash stops re-loop otherwise).

## THE WATCHPOINT RESULT (the negative that named it)

WP on base+0x2f55e0 (CFLOAT+0x8, the R15-briefed word) at exec entry: ZERO
real watchpoint stops before the crash — NOTHING writes CFLOAT's ob_type
between PyInit and set_typeinfo+7428. WP on the cell base+0x2f5a80: same.
Live reads AT the crash: cell intact (0x2f5a80 → CFLOAT static ✓), BUT
[CFLOAT+8] = base+0x2ffd78 — OUR wire value, not garbage, not walk_meta.
THE CHAIN: [x22+0xa80] → CFLOAT; [CFLOAT+8] = 0x2ffd78; [0x2ffd78+0x3c8] = 0;
ldr [x8,#0x1a8] with x8 = 0 → EXC_BAD_ACCESS 0x1a8.
⟹ THE SCRIBBLER IS OURS: state.rs wire_numpy_static_descr_tails' R14
FALLBACK REPAIR ARM stores base+0x2ffd78 at [LONG_Descr+0x3c8] — and
LONG+0x3c8 = base+0x2f55e0 = CFLOAT+0x8 (nm: LONG 0x2f5218 + 0x3c8;
CFLOAT 0x2f55d8 + 8). The per-event repair (fired at every identity-pack
wire) kept re-stomping CFLOAT's ob_type after numpy's in-place wrap had
Py_SET_TYPE'd it. The R15 walk-band face's 0x78-stride overlap decode named
the overlap but only gated the walk-band face — the R14 arm predates it.

## THE FIX (three faces, all in state.rs)

a. SHARED WALK SHELLS — numpy_walk_shells(): process-lifetime
   OnceLock<(walk_meta, walk_slots)>:
   walk_meta  0x400 zeroed: word0 = the rebased discover fn (Pack blr-safe),
              +0x8 = &PyArrayDescr_TypeFull, +0x3c8 = walk_slots,
              +0x30 = the REAL setitem fn (seeded from _pylongdtype_slots+0x30),
              +0x3a8 = the LONG static (the canonical singleton — see face c).
   walk_slots 0x200 zeroed ([+0x1a8] = 0 → the +7428 lazy-dict cbnz fires and
              PyDict_New mints INTO the shell — pure heap words).
   ONE identity for every tail-chain consumer. The R15 walk-band face now
   uses it (was: its own two allocs per process).
b. THE R14 FALLBACK REPAIR ARM RE-TARGETED: [LONG_Descr+0x3c8] = walk_meta
   (was 0x2ffd78 — the scribbler). Trigger = EITHER half (a8 != ld OR
   c8 != walk_meta) — the intermediate a8-only trigger was a live bug this
   round (a8 already == ld on every later call → the tail re-assert never
   ran → Pack blr'd numpy's copy: word0 = discover with the FIRST BYTE
   scribbled (0x…d106f vs 0x…d1038, a 1-byte delta, bytes 1..7 identical)
   → unaligned blr → SIGBUS code=257 rc=138 3/3). Numpy's wrap copies are
   NEVER safe to blr through — only our shell is.
c. THE SHELL IS DTYPEMETA-SHAPED (the InitializeCasts face): numpy's own
   code reads [+0x3a8] (the singleton descr) off descr->f — live ground
   truth: PyArray_InitializeCasts+340 = ldr x27,[x8,#0x28] with
   x8 = [x25+0x3a8] = 0 when x25 = walk_meta → NULL+0x28 fault rc=139 3/3.
   The shell now carries +0x3a8 = the LONG static (canonical singleton,
   [singleton+0x28] = 8 non-NULL). The wrap's f-copy is dtypemeta-shaped —
   descr->f IS treated as a dtype by numpy's casting machinery.
d. THE BULK PASS GATE (wire_dtypemeta_static_tail): a +0x3c8 store whose
   target lands inside base+0x2f4ec8..0x2f5ad0 (descr band ∪ cell table) is
   redirected: write walk_meta only when the live word is a dead-end
   (0 / descr_type_full / 0x2ffd78), never fight numpy's own wrap products.
   Dead meta/slots scan blocks removed from the fallback arm (they fed the
   removed stores).

## RESULT

- set_typeinfo+7428 (EXC_BAD_ACCESS 0x1a8, rc=139 3/3): GONE.
- The intermediate stops crossed en route (both classified, both fixed):
  1. SIGBUS code=257 at discover_descriptor_from_pylong+0x37 (rc=138 3/3) —
     the a8-only trigger face (face b trigger).
  2. InitializeCasts+340 NULL+0x28 (rc=139 3/3) — the shell lacking +0x3a8
     (face c).
- NEW CLASSIFIED STOP (the gate's "new classified stop", clean rc=0 3/3):
  exec slot fails with `TypeError: ArrayMethod provided object
  '<foreign object at 0x…>' is not a DType.(method: <str failed>)` — the
  ufunc ArrayMethod registration receives a non-DType foreign object where
  a real DType identity is expected. This is an IDENTITY face (the
  dtypemeta class-block identity bridge family, gh #95 lineage), not a
  memory-corruption wall. Next leaf: find WHICH object (trace the
  ArrayMethod registration args; prime suspect a shell or a minted block
  reaching numpy's DType-identity check).

## GATE (env -u CARGO_TARGET_DIR, target-r16 release; mtime-verified binaries)

- Probe (release antipythony, /tmp/t5r16_probe.py): rc=0 3/3 (was rc=139
  3/3 at the R14/R15 stop) — ADVANCE MET with a classified stop.
- Suites (both profiles built fresh): strdtype 11/0, addtype 10/0,
  numpyexec 11/0, numpy189 10/0, detach 11/0 (R14 recorded 11 — ours is 11),
  values 53/53 (manual ap-conform-style corpus run over
  tests/corpus/values/*.py, 53 files, all rc=0).
- exports_containers.rs tuple regions untouched.

## Files

- crates/ap-ce/src/state.rs (numpy_walk_shells + walk-band face refactor +
  fallback arm re-target + trigger fix + bulk-pass band gate + shell
  +0x3a8/+0x30 faces + R16 ground-truth comments)
- plans/antipythony/05-ecosystem-t2/NEXT-T5-SCALAR-R16.md (this file)
- (the R15 stash faces re-landed: crates/ap-ce/c/apx_shim.c,
  exports_dlopen.rs, exports_pyfunc.rs, exports_t5small.rs, value_conv.rs,
  crates/ap-run/src/ce_bridge.rs — merged from the fd8dfa44 lost stash
  commit unchanged)

## NEXT stop (R17)

The `ArrayMethod ... is not a DType` TypeError: instrument the
PyArray_NewLegacyWrappingArrayMethod/AddLoop registration path (APX_CE_TRACE
around the identity-pack events) to identify the exact foreign object —
check whether walk_meta (now dtypemeta-shaped with a real singleton)
passes/should pass numpy's DType identity check, or whether a minted
class block is reaching it. The gh #95 lineage applies: mint-time token
enrichment is FORBIDDEN; identity must come from the bridge.
