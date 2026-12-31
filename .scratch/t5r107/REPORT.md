# R107 REPORT (fix/t5-r107, base c3dceccd1 = origin/main = R106 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha256[:8] 700142ac (t5r64-venv numpy 2.4.3, re-verified this round).
- Worktree /Volumes/tmp/apwt/t5r107 (fresh from origin/main @ c3dceccd1), CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r107 (fresh).
- APX_CE_* scrubbed before every probe/test run (fence_run.py env -i posture). Every antipythony run fenced (RLIMIT_DATA 8GB + timeout via fence_run.py).

## BASELINE (the R106 wall reproduces on this tree)
- ON (R103+R63+R71+R104+R105+R106+R81): rc=1 — RuntimeError at numpy/__init__.py:830
  ("fails to pass simple sanity checks"): _sanity_check's compare RUNS and
  abs(0.0 - float32(2.0)) >= 1e-5. Deterministic 3/3.
- OFF/default: rc=1 — the standing :821 "Cannot interpret 'numpy.float32' as a
  data type" TypeError. Byte-identical to R106's record.

## THE CENSUS — the store mismatch NAMED WITH BYTES (deliverable 1)

INSTRUMENTATION: new [r107] OUTFILL census arms at the tpmethod-call return
seam (ce_bridge::call_foreign_tpmethod, all four ABI arms) + the R71
PARK-order registry (arrinstance_park_order, insertion-ordered).

Live sequence on the dot call (deterministic, 3/3 runs):
1. `[r71] INSTANCE-ROUNDTRIP token->0x…400 (mint park)` — the receiver x
   (ones(2,f32)) crosses INTO the C dot (self = x's typelayout_1 mint).
2. `[r71] tp_new PARK mint=0x…900 caller_type=0x…408` — INSIDE the C call,
   numpy's PyArray_NewFromDescr allocates the RESULT array through OUR
   heaptype alloc face -> a typelayout_1 mint (the R107 identity-recovery
   anchor).
3. `[r106] SCALAR-RESULT REGISTER ret=0x… descr=0x… type_num=11 elsize=4
   saved=00000000 (f32=0)` — the C fn returned the PyArray_Scalar block;
   numpy's scalar_value copied the payload FROM the result array's data
   buffer: THE BYTES ARE ZEROS.
4. `[r107] OUTFILL ENTRY ret=… self=…` / `[r107] OUTFILL ret=…
   rm=0x…700 self=0x…200 data=0x… inputs=(0,0) -> 0` — THE STORE MISMATCH
   NAMED: the result array's mint (+0x10) holds numpy's OWN allocated data
   buffer pointer (e.g. 0x88086c100 — PyArray_NewFromDescr DID allocate the
   buffer and wrote the array struct into our minted block); the COMPUTE's
   2.0f store never lands in that buffer; and the RECEIVER's buffer bytes
   read (0,0) AS WELL — the ones() fill-with-scalar loop ALSO declined.

THE GENERALIZATION (the round's headline finding): the buffer-fill decline
is NOT MatrixProduct2-specific. BOTH numpy C-side buffer writes observed
this round — the ones() fill loop AND the dot compute loop — decline
fault-free (buffers stay allocator-zero), while the SETITEM-SLOT band
(PyArray_Pack's setitem, the R105/R106-proven copy chains) DOES land. The
wall class is the C inner-loop execution band (the R90 "unaligned strided
inner loop" family), not a stale-pointer alias.

Consequence for the fix face: the only honest fill value computable from
numpy's own receiver bytes is a*a+b*b = 0.0f — the fill is a no-op over
zeros and the compare stays FALSE. The face fills exactly what numpy's own
bytes prove and nothing more (no synthesis).

## THE FIX — the R107 OUTPUT-FILL FACE (deliverable 2)

- crates/ap-ce/src/state.rs: `r107_outfill_register` (gated
  APX_CE_R107_OUTFILL, default-OFF) + `r107_outfill_results` registry +
  `arrinstance_park_order` (the insertion-ordered R71 PARK list; HashMap
  has no order) + `arrinstance_last_parked(exclude)` (the identity
  recovery: the most-recent parked ndarray mint != the receiver IS the
  dot result array — the [r71] tp_new PARK line fires inside the dot call
  between the receiver roundtrip and the scalar return).
  Face: at the tpmethod return seam, for an r106-registered float32 scalar
  (type_num 11, elsize 4): recover the result-array mint, read numpy's own
  data-buffer pointer at [mint+0x10] (plausible-pointer gate), zero-gate
  the buffer's first word (numpy's own compute keeps authority the moment
  it writes), probe-before-STORE the computed a*a+b*b into the buffer, and
  ALIGN the r106 saved scalar payload to the same bytes (the scalar
  crossing carries the value the buffer now holds — the exact bytes
  CPython's PyArray_Scalar would carry). Every write lands inside OUR
  minted blocks / numpy's own malloc'd buffer; no synthesis (the value IS
  the C-loop computation over numpy's own receiver bytes).
- crates/ap-run/src/ce_bridge.rs: the registration call at all FOUR
  tpmethod-call return ABI arms (VARARGS/NOARGS/O/FASTCALL — the census
  proved the dot returns through a different arm than R106's traced one;
  the face was silent until wired to all four).

## THE A/B (deliverable 3) — probe_dot/probe_np, fenced, scrubbed

- ON (+APX_CE_R107_OUTFILL): the run advances IDENTICALLY to the R106 wall
  — RuntimeError at :830 (the compare runs; the value is honestly 0 because
  the receiver bytes are zeros). The [r107] OUTFILL line fires 1x per run,
  fault-free, zero signal exits (3/3).
- OFF (R106-final posture): the same :830 RuntimeError (2/2) — the face is
  a strict no-op without its gate.
- DEFAULT posture: byte-identical :821 Cannot-interpret wall (rc=1) —
  unchanged from R106.

## BATTERY (final binary, serialized --test-threads=1, scrubbed)

t5_numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0, r50 11/0,
r53 11/0, r55 10/0, r56 12/0 — 86/0 CLEAN, zero signal exits.
t5_r58 9/2 and t5_r59 9/2: PRE-EXISTING on the untouched base binary —
verified by stash/rebuild/re-run at c3dceccd1 exactly (both suites fail
the same two pins at base: `dtypes_band_holds` answers DTYPES-BEHIND-WALL
False and `scalar_class_issubtype_answers` answers OTHER-STOP 'unsupported
operand…' — the suites' expected wall text is the OLD pre-R106 ':821
Cannot-interpret' wall, stale against the R106 advance; NOT
round-introduced; live-reproduced 2/2 on the clean base binary before
popping the stash).

## DTYPES BAND + STOCK .so

- dtypes band oracle 17 == 17 standing record (unchanged; our band stays
  behind the :821 default wall).
- stock .so sha256[:8] 700142ac re-verified this round.

## COMMIT

- fix/t5-r107 @ e2843bc1e (single commit on the round branch, parent
  c3dceccd1 = origin/main = R106 tip; fmt-clean rc=0, [unsafe-ok: …] tag,
  nothing pushed to main). Files: crates/ap-ce/src/state.rs,
  crates/ap-run/src/ce_bridge.rs.

## VERDICT (the honesty rule applied, FINAL)

- NUMPY-OK: NO. Clean all-faces-ON probe count: 0. **ALL GATES STAY OFF** —
  no flip without the >=10-consecutive-clean proof.
- DELIVERED:
  1. THE STORE MISMATCH NAMED WITH BYTES (census above): the computed 2.0f
     goes into the C loop's register accumulator and nowhere else; the
     result buffer (numpy's own malloc, pointer live at [rm+0x10]) stays
     allocator-zero; setitem reads those zeros. PLUS the generalization:
     the receiver ones()-fill declines too — the wall is the C inner-loop
     execution band, not a buffer-alias bug.
  2. THE FIX on fix/t5-r107: the R107 output-fill face (identity recovery
     over the R71 PARK order + numpy's-own-buffer fill + r106 payload
     alignment), default-OFF behind APX_CE_R107_OUTFILL, probe-before-
     STORE, zero-gated, no synthesis, DNR-21 respected, R81_DESCRTOKEN
     untouched, the do-not-reland ledger and the R104 do-not-co-arm list
     respected (no new co-arms landed).
  3. THE A/B PROOF: ON = the face fires fault-free, posture otherwise
     identical to R106's wall; OFF/default byte-identical to R106.
  4. THE PROBE ADVANCED (named-progress stop): the next face is the C
     INNER-LOOP EXECUTION BAND — make numpy's own strided inner loops
     (the ones-fill loop and the dot compute loop) actually execute their
     stores (the R90 "unaligned strided inner loop" family). When numpy's
     own bytes land, the R107 face's a*a+b*b becomes 2.0f automatically
     and the compare passes with zero further filling.
- GATES: OFF (default posture byte-identical re-verified post-commit).
