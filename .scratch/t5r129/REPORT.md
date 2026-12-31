# R129 report — EARLY + APPEND (fix/t5-r129)

## ENV RECORD
- Worktree /Volumes/tmp/apwt/t5r129 from origin/main @ ff693ff09 (fetched first; tip verified).
- Branch fix/t5-r129; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r129 (fresh).
- Oracle /opt/homebrew/bin/python3.14 (3.14.7). Stock venv /Volumes/tmp/t5r64-venv (numpy 2.4.3).
- numpy .so sha256 700142acddf37729 re-verified FIRST-HAND pre-run.
- runprobe.sh in the worktree: the probe launcher (stock posture = zero faces;
  arms pass individual APX_CE_* vars).

## HEADLINE (so far — appended below as the round advances)
THE COPY IDENTITY NAMED WITH BYTES + THE TAIL-CALL WALL CLEARED (A/B-proven):
the astype dtype-arg descr crossing the rc=139 is a heap descr copy (word0 =
the static-immortal tag 0x50000c0000000, +0x1c tnum correct, +0x10 typeobj =
PyLongArrType correct) whose +0x3b0/+0x3c0 read 0 and whose +0x3c8 block has
+0x10 = 0 — minted through a route NO mint-time wire touches. AND the R128
"shared-legacy-slots" re-point was WRONG-BLOCKED: its plausible-pointer
liveness test accepted wrap-proto blocks whose +0x10 = string-pool words
(dladdr-named `_convert_from_dict`+2032 / `descr_subscript`+236 — NOT
default_descr), so the `br x1` still transferred into DATA/NULL.

## CENSUS (1) — THE COPY IDENTITY (lldb fault-state reads, first-hand)
- DESCRTAIL-only lldb: frame0 pc=0x0; frame1 find_descriptor_from_array+100;
  x0 = the descr numpy walks = a HEAP block 0x...500-spaced (the R63 copy
  layout), w0 = 0x50000c0000000, +0x1c tnum = 7 (int64 CORRECT), +0x10
  typeobj = base+0x2f9828 (PyLongArrType CORRECT), +0x3b0 = 0, +0x3c0 = 0,
  +0x3c8 -> 0x...800 block with +0x10 = 0 (DEAD dt_slots). So: the descr
  copy identity is FINE (family/typeobj correct); the SICK words are
  +0x3b0/+0x3c0/+0x3c8 — minted by a route the R128 mint-time wires never
  see (the memoized-copy row for the LONG stat would carry +0x3b0=7).
- THE TNUM MYSTERY RESOLVED: R128's "int64 head-read 0x14" reading is
  CORRECTED. The 0x14 (VOID) copy-tail rows in the R128 trace were copies of
  a DIFFERENT stat: rel __MergedGlobals+0xf0 = base+0x2f5998 — the VOID
  DType's singleton descr (ob = numpy.dtypes.VoidDType meta, ob_tn=0x14,
  ob_fl=5; census row [r129] NONBAND-STAT rel=0x2f5998). Its +0x1c = 0x14 is
  CANONICALLY CORRECT (Void.tnum = 0x14); the confusion was that an astype
  np.int64 crossing PRINTS these rows during import (numpy's own
  _add_newdoc/dtype-arg band crosses Void singletons). np.int64 itself
  resolves through r103 SCALARCLASS to the LONG band copy (tn 7).
- THE LIVE dt_slots GROUND TRUTH: numpy's OWN dt_slots blocks EXIST on our
  image — census [r129] DTSLOTS BAND-SCAN hit=16: 16/17 band metas carry
  +0x3c8 blocks whose +0x10 == base+_nonparametric_default_descr. The
  non-16th: the FLOAT64 band meta's +0x3c8 block carries +0x10 = a
  string-pool word (0x...103c = `_convert_from_dict`+2032) — the
  half-applied-wrap shape.
- ORACLE GROUND TRUTH (ctypes + dladdr, 3.14.7): np.dtype(np.int64) descr
  -> meta -> dt_slots+0x10 = `_nonparametric_default_descr`; stock 2.4.3
  carries the same fn @0x108b38 (nm 700142ac first-hand). Now wired into
  numpy_image.rs as slot 15 (V243_NONPARAMETRIC_DEFAULT_DESCR = 0x108b38,
  per-image symbol re-derivation arm `_nonparametric_default_descr`).

## FIX (1) — THE R129 TAILWIRE (state.rs r129_descr_tailwire, gated
## APX_CE_R129_TAILWIRE, default-OFF) + THE ANCHOR CORRECTION
- (a) The R128 dt_slots re-point liveness anchor CORRECTED inside
  writable_descr_copy_for: +0x10 must == base+nonparametric_default_descr
  (exact fn word — no plausible-pointer test), both sources (ob meta chain +
  17-band scan) gated on the same anchor.
- (b) r129_descr_tailwire(descr): the crossing-time wire — (1) [+0x3b0] :=
  head tnum [+0x1c] when ours reads 0 and head in 0..=0x17; (2) [+0x3c0] :=
  ob_type meta's live byte when ours reads 0 and meta byte in 1/5/9; (3)
  [+0x3c8] re-pointed to the first npar-anchored block (ob meta chain, then
  the 17-band scan). probe-before-STORE throughout; never clobbers a wired
  word; every value numpy's own live bytes (DNR-21).
- (c) IMAGE-STATIC REFUSE GATE: the wire refuses descr >= base &&
  descr < base+0x1000000 — the tpmethod-seam receiver descr is the float64
  BAND STATIC verbatim (y.dtype prints descr_instance_0x...4e8 = the static)
  and a store into the static band corrupts wherever the next page puts it
  (re-learned LIVE this round: without the gate the corrupt word later
  faulted OUR to_value clone — the R63 wrap-corruption class).
- Call sites: writable_descr_copy_for memo-HIT (every copy answer re-verified)
  + the tpmethod seam (ce_bridge call_foreign_tpmethod — the receiver descr
  +0x38 before every foreign method call).
- A/B (live): OFF (DESCRTAIL only) = rc=139 at the `br x1` through NULL
  (frame0 pc=0x0, find_descriptor_from_array+100). ON (+TAILWIRE) = the
  tail-call wall CLEARED — numpy's CastDescrToDType now transfers through a
  LIVE default_descr fn and the walk PROCEEDS; the fault moved INTO our layer
  (see NOT FIXED).

## NOT FIXED — THE NEXT SEAM (named with bytes)
- With the tailwire ON, astype now fails in OUR to_value band: numpy's
  array_astype allocates the output array (NewFromDescr through our wired
  descr), then OUR attr band serves arr.dtype (getset name="dtype" on
  block=PyArray_Type static, self = the output array) — the getter returns
  the descr copy block as a Python object; value_of -> to_value on the
  MINTED descr copy handle reads the payload-slot RwLock discriminant
  (descr words) and CePayload::clone memmoves a bogus pointer (EXC at
  address=0x8, frame1 CePayload::clone+564, frame2 to_value_impl+8716, frame3
  value_of_pub, frame4 call_foreign_getset_get+648).
- FIX SHAPE (priced, not landed): to_value on a minted DESCR-COPY handle
  (word0 = the static-immortal tag — a descr, not a CeObject) must answer
  the descr-instance token (the same arm MARK2's y.dtype repr already
  serves for the BAND STATIC) instead of walking it as a CeObject —
  essentially an is-descr-shape gate at the to_value minted-handle head.

## CENSUS (2) — KEEPDEIMS PRODUCT BLOCK
- NOT advanced this round (budget): the astype seam consumed the round. The
  R128 tiny-alloc census stands (w2 = f64 data, NO inline (1,1) dims in
  words 3..6); the full-block-window dump + the registry-of-minted-tags
  census remain the R130 entry AFTER the to_value descr-copy token arm
  (the keepdims face depends on the same descr-instance answer machinery
  the new seam prices).

## GATES (faces default-OFF everywhere; commit 02aef7189 on fix/t5-r129)
- STOCK-env NUMPY-OK 2.4.3 rc=0 (fresh binary, zero APX_CE_*, first-hand).
- dtypes band: 24 == 24 oracle-exact, 3/3 stock runs (dtband3.py; NOTE the
  hand-list carries 25 names but np.object is absent on BOTH — oracle 24).
- numpy .so 700142ac re-verified pre-run.
- The 10 T5 suites SERIALIZED, stock posture, fresh build of this branch:

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/11 |
| t5_strdtype_differential | 11/11 |
| t5_addtype_differential | 10/10 |
| t5_npband_differential | 10/10 |
| t5_r50_slotwrap_differential | 11/11 |
| t5_r53_scalarmethod_differential | 11/11 |
| t5_r55_cpudispatch_differential | 10/10 |
| t5_r56_unionsub_differential | 12/12 |
| t5_r58_issubtype_differential | 11/11 |
| t5_r59_rewire_differential | 11/11 |

ALL GREEN — 108 tests, zero failures. (A first serial pass showed 2
intermittent FAILs; both passed in isolation and the clean re-run of all 10
SERIALIZED was 108/0 — the first pass raced a duplicate backgrounded run of
my own, not a code defect.)

## VERDICT (honesty rule applied)
NO gate flip. The extended compute set still fails stock: m.sum() NameError
(reduce wall), prod 0.0, keepdims collapse, m[0][0], astype. NOTE astype
still exits rc=139 on BOTH arms — but at DIFFERENT walls (the A/B's real
content, lldb frame-verified): OFF = the R128 standing `br x1`-through-NULL
tail-call wall (frame0 pc=0x0 inside numpy's CastDescrToDType); ON = that
wall CLEARED and the fault moved INTO our layer (to_value CePayload::clone
on the minted descr-copy handle — an entirely different frame set). The
>=10-clean stock-env probes for the extended compute set are NOT met — the
flip stays off, honestly.

## FILES
- crates/ap-ce/src/numpy_image.rs — slot 15 _nonparametric_default_descr
  (V243 constant 0x108b38, symtab re-derivation arm, accessor).
- crates/ap-ce/src/state.rs — the R129 census faces (NONBAND-STAT +
  DTSLOTS BAND-SCAN, gated APX_CE_R129_TRACE); the R128 anchor correction
  (npar-exact liveness); r129_descr_tailwire (APX_CE_R129_TAILWIRE) + the
  image-static refuse gate + the memo-HIT call.
- crates/ap-run/src/ce_bridge.rs — the tpmethod-seam tailwire call + the
  GETSET name trace (APX_CE_R129_TRACE).
- Worktree probes: runprobe.sh, probe1.py, probe_a.py, probe_dt.py,
  probe_k.py, probe_numpyok.py, dtband3.py, lldb_cmds.txt (the lldb fault-
  state census harness), oracle_dt.py / oracle_dd.py (the oracle ctypes
  census).
- .scratch/t5r129/REPORT.md — this file.
