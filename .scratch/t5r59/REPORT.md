# T5 R59 — the dtypemeta singleton-tail REWIRE face + the descr-consumer bytes (gh #600)

STATUS: LANDED (face ON proves the wall FALLS; face ships env-gated OFF — the next round's named faces are priced with bytes)
Branch: fix/t5-r59 (parent: origin/main 804d6c81 = R58 tip, verified; NOTHING pushed to main)
Worktree: /Volumes/tmp/apwt/t5r59 ; CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r59 (absolute, fresh)
Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Probe: venv sys.path.insert + import numpy; numpy 2.4.3, `_multiarray_umath.cpython-314-darwin.so` sha256[:8] 700142ac STOCK (verified after every run).

## Final probe (fenced, DEFAULT posture, committed-tip binary — 6/6 runs)

```
STOP TypeError Cannot interpret '<class 'numpy.float32'>' as a data type
DONE
RC=0
```

The named wall stands at the default posture (byte-identical to R58's
recorded stop). With `APX_CE_R59_REWIRE=1` the wall FALLS — see THE PROOF.

## THE PROOF (face ON, this round's deliverable — the wall is dead at the answer layer)

`rewire_dtypemeta_singleton_tails` (state.rs, wired at the post-exec wire
seam, default OFF):

- BLOCK IDENTITY (live trace bytes): the R53 registry blocks are numpy's
  OWN heap wrap products — the WRAPPED scalar TYPES (0x10a96xxxx, outside
  the image base 0x109c9c000). Their +0x10 is ob_size (0) — the first
  attempt's typeobj-chain face read 0 for every family (A/B, dead).
- THE WORKING IDENTITY — descr->typeobj: every band descr static carries
  [+0x10] = its scalar typeobj, and numpy's own late in-place wrap
  Py_SET_TYPE'd those words to the HEAP wrapped types. Scan the 24 band
  statics (base+0x2f4ed0 + 0x78*k, word0 == the 0x50000c0000000 tag, all
  24 verified tagged live), match [stat+0x10] == block EXACTLY:
  21 families matched (Bool + the int/uint/float/complex/str families;
  the 3 non-scalar slots never match).
- THE REPAIR: [block+0x3A8] = stat (the registry tail from_value's
  singleton face reads) + the dt_slots seed [block+0x3c8] = the R16
  walk_slots shell (when 0; see THE 0x50 FAULT below).
- LIVE RESULT (APX_CE_R58_TRACE): from_value singleton HITs for
  float16/float32/float64/longdouble/clongdouble (s = the band statics:
  0x…3f8/0x…470/0x…4e8/0x…560 — FLOAT_Descr = base+0x2f5470 exact), numpy
  PASSES `numpy/__init__.py:821 _sanity_check -> ones(2, dtype=float32)`
  and proceeds through `_add_newdocs` into the dtype-attr faces
  (`numpy.dtype.attr=itemsize resolved … __value__=numpy.int64`),
  peaking at ~625MB RSS. **The dtype-resolution wall is answered at the
  from_value layer.**

## WHY THE FACE SHIPS OFF (the two named next-round walls, bytes in hand)

1. THE 0x50 FAULT (SOLVED this round, kept as the seed face):
   PyArray_NewFromDescr_int+0xa4 walks `ldr x8,[descr+0x8];
   ldr x8,[x8,#0x3c8]; ldr x8,[x8,#0x50]; cbz x8` — the descr's ob_type
   (the registry block) must carry a READABLE dt_slots at +0x3c8. numpy's
   wrap left it 0 → NULL+0x50 SEGV (crash report antipythony-
   2026-12-25-014827.ips: EXC_BAD_ACCESS 0x50, PyArray_NewFromDescr_int ←
   PyArray_Empty_int ← array_empty ← our ce_bridge call). FIXED by the
   walk_slots seed; the fault disappeared from every later crash report.
2. THE PAC-BITS VALIDATOR FAULT (HARDENED, residual instability):
   descr_singleton_plausible took an upper-garbage ob_type word through
   the unguarded `let w0 = read(ob_type)` (old gate checked only the
   lower bound) — crash report antipythony-2026-12-25-015120.ips:
   EXC_BAD_ACCESS 0xa9017bfda9be4ff4 ("possible pointer authentication
   failure"), descr_singleton_plausible+112 ← classes::instantiate. The
   fn is now range-gated at BOTH ends (the R52/R48 posture). With the
   hardening the runs got much deeper (625MB) but SEGV still fires
   intermittently downstream of the answer (no report — macOS dedup).
   Next round: identify the remaining descr consumer (candidates: the
   descr-instance cluster walkers reading seeded +0x3c8 shells, and the
   instantiate face's singleton handling) and re-wire per family
   probe-first.
3. THE SELF-SINGLETON CORRUPTION (found and REMOVED this round — the
   round's cautionary bytes): the first build also stored
   [stat+0x3a8] = stat ("harmless" per R13's LONG precedent). On the band
   statics that word lands at descr_{k+7}+0x60 — INSIDE the next descr's
   body (the 0x78-stride overlap rule; 0x3a8 = 7*0x78 + 0x60). 21
   neighbor fields corrupted → deterministic mid-import SEGV 5/5. The
   store is GONE; the R14/R15 "never store at +0x3c8" rule extends to
   +0x3a8 for every band static (LONG's R13 store writes descr_14+0x60 —
   tolerated there, not sound as a general face).

## HAZARD LEDGER (R58's A/B list — every item respected)

- H1 (metaclass-TRUE → PyArray_Empty SEGV): untouched — no IsSubtype
  posture change; from_value answers a descr before that band matters.
- H2 (static-descr answer → SEGV): the R58 static fallback stays gated
  default-OFF; the R59 face ships OFF too (this round re-proved H2's
  downstream face live through the rewire shape — the wall fell, the run
  faulted downstream, and the face was gated OFF rather than landed
  half-stable).
- H3 (whole-band tail wiring → SIGBUS): no +0x3c8 store on ANY band
  static anywhere; the only +0x3c8 writes are the HEAP block seeds
  ([block+0x3c8] = the R16 walk_slots shell — heap words, probe-gated on
  the live 0).
- H4 (value_of without minted-handle probe): no value_of call in the
  rewire face; pure mapped-image reads/writes, all in-image/tag/align
  gated. The descr_singleton_plausible hardening extends the same rule
  to the validator's ob_type deref.

## LANDED (branch fix/t5-r59)

- `crates/ap-ce/src/state.rs`:
  - `rewire_dtypemeta_singleton_tails` — the identity + repair face
    above. Gates: APX_CE_R59_REWIRE (default OFF), APX_CE_R59_REWIRE_OFF
    (A/B), APX_CE_R59_TRACE (bytes). Idempotent (gated on the 0 tail).
  - wire-seam call in `wire_numpy_static_descr_tails` BEFORE the
    fallback arm (non-reentrant map lock — the R57 lesson).
  - descr_singleton_plausible HARDENING (both-ends range gate on
    ob_type; the .ips 015120 fault site).
- `crates/ap-cli/tests/t5_r59_rewire_differential.rs` — the R59 pin:
  (a) default-posture no-crash pin (named wall or NUMPY-OK, run to DONE),
  (b) the FACE-OFF/FACE-ON differential pin — OFF == the R58 posture
  byte-for-byte; ON == the named wall MUST fall ("Cannot interpret" must
  NOT be the stop) — this is the round's RED→GREEN evidence that the
  answer shape works, (c) the oracle sanity row.

## Band gates (committed-tip binary, release, ALL GREEN — 108 passed, 0 failed)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11/0 |
| t5_strdtype_differential | 11/0 |
| t5_addtype_differential | 10/0 |
| t5_npband_differential | 10/0 |
| t5_r50_slotwrap (R50 pin) | 11/0 |
| t5_r53_scalarmethod (R53 pin) | 11/0 |
| t5_r55_cpudispatch (R55 pin) | 10/0 |
| t5_r56_unionsub (R56 pin) | 12/0 |
| t5_r58_issubtype (R58 pin) | 11/0 |
| t5_r59_rewire (R59 pin, NEW) | 11/0 |

`cargo fmt --all --check` clean. Binary mtime (02:02) newer than the
newest touched source (01:56 + test file, both verified). numpy .so
sha256[:8] 700142ac stock (verified post-run). Default-posture probe
6/6 RC=0 clean. /Volumes/tmp: 6.3G free at commit time.

## NEXT ROUND (the priced fix, in order)

1. Name and fix the remaining downstream descr consumer: run the face ON
   under APX_CE_TRACE + R43/R44 traces, bisect the last trace line
   before death (currently: the numpy.dtype attr faces resolve fine; the
   fault fires after them, intermittently — timing-sensitive: traced runs
   survive to 625MB, untraced die at ~14MB).
2. If the consumer is the descr-instance cluster walkers reading the
   seeded +0x3c8 shells: give the seed a dedicated dt_slots block whose
   word0 is NOT blr-able by our own walkers (data-word0 variant), or key
   the seed on the consuming walk's identity.
3. Only then flip the face ON by default and re-run the full #600 chain
   (all 9 T5 suites + t5_npband) for the NUMPY-OK verdict table.

## Round log

- [t0] worktree cut at 804d6c81; build 4m16s; baseline probe = the named
  wall RC=0 (2 clean runs).
- [t1] face v1 (+0x10 chain): dead — all metaptr=0x0 (the blocks' +0x10
  is ob_size). Kept as A/B bytes.
- [t2] face v2 (band scan + descr->typeobj identity): 21 families
  REWIRED, singleton HITs live, wall FELL — then SEGV 5/5 mid-import
  (self-singleton store corrupted descr_{k+7}+0x60: the 0x78 overlap).
  Store removed.
- [t3] crash-report triage: .ips 014827 = the 0x50 fault (PyArray_New-
  FromDescr_int) → dt_slots seed landed → that fault gone. .ips 015120 =
  the PAC-bits validator fault → descr_singleton_plausible hardened.
- [t4] residual intermittent SEGV downstream of the answer → face gated
  default OFF; full battery re-run: 108/0 green, fmt clean, probe 6/6.
- [t5] R59 pin test landed (face-off == R58 posture; face-on == wall
  falls); commit on fix/t5-r59 only; nothing to main.

## Commit

fix/t5-r59 @ 57c748f8 (2 files: state.rs + the R59 pin; nothing to main; worktree kept for the next round)
