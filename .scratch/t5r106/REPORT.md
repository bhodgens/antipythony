# R106 REPORT (fix/t5-r106, base c084843f5 = origin/main = R105 tip)
# Report EARLY + APPEND. Honesty rule: no gate flip without >=10 consecutive clean fenced all-faces-ON probes.

## ENV RECORD
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7). Stock .so sha256[:8] 700142ac (re-verify below).
- Worktree /Volumes/tmp/apwt/t5r106, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r106 (fresh; /Volumes/tmp 82G free at start).
- APX_CE_* scrubbed before every probe/test run (`env -i` posture on every fence run).

## ROUND PLAN (from the R105 named stop)
1. Census the scalar allocation: PyArray_Return->PyArray_Scalar's result
   block at value_of_pub entry — shape, classification, registry path.
2. Fix behind A/B proof: register the raw-path scalar block with a
   classifiable head so to_value resolves it to the float32 scalar VALUE.
3. If _sanity_check COMPLETES: NUMPY-OK -> >=10 clean probes; flip gates;
   full #600 chain table.
4. If walls remain: drive wave-by-wave; every new wall NAMED with bytes.

## THE ADVANCING POSTURE (this round's A/B base, all faces ON)
APX_CE_R103_SCALARCLASS + APX_CE_R63_WRITABLE_DESCR + APX_CE_R71_ARRMETHODS
+ APX_CE_R104_SLOTSBRIDGE + APX_CE_R105_WRAPMIRROR + APX_CE_R81_DESCRTOKEN
(the R105-final posture verbatim; +R106 gates as they land).

## BASELINE (the R105 wall reproduces on this tree, pre-fix binary)
- ON (advancing posture), probe_np.py, fenced, scrubbed, release:
  rc=1 — `TypeError: unsupported operand type(s) for -: 'str' and
  'object'` at numpy/__init__.py:822 (x.dot(x) - float32(2.0)).
  Deterministic. The wrap-mirror sweep fires 4x every run. Reproduced 2/2.
- OFF (default posture): the standing :821 Cannot-interpret wall (rc=1).

## THE CENSUS — the scalar-result crossing, named with bytes (deliverable 1)

INSTRUMENTATION: the R105_TRACE [r105] SCALAR-RESULT word dump at the
value_of_pub seam + the stock 700142ac disasm of numpy's own return path.

- PyArray_Return (0x1504c0) for a 0-d float32 result: `ldr x0,[x19,#0x10]`
  (PyArray_DATA of the result array), `ldr x1,[x19,#0x38]`, `bl
  0x15012c` PyArray_Scalar @0x15057c.
- PyArray_Scalar numeric band (type_num != 0x13 path): allocates the
  scalar block via `ldr x9,[x21,#0x130]` @0x150328 + `blr x9` @0x15033c
  (the descr->ob_type typeobj's +0x130 alloc slot — OUR seeded
  pytype_type_tp_new answers a ZEROED block on our image), then copies
  the payload through `[dt_slots+0x130]` @0x150320 (x27) called
  @0x1503a4 with dest=&ret+0x10 (scalar_value @0x14f50c computed the
  address: `add x0,x19,#0x10`).
- LIVE BYTES (3/3 runs, deterministic): the block at value_of_pub entry
  words16 = [0,0,0,0, <freelist text>...], minted=false origin=None —
  head ZERO (ob_refcnt/ob_type never written), tail = malloc freelist
  text. THE REGISTER-TIME payload read (added this round): saved
  f32 bits = 00000000 (0.0f) 3/3 — numpy's setitem copy ran with a
  ZEROED SOURCE.
- THE SETITEM CHAIN IS HEALTHY (the setitem-chain census, 3/3):
  descr = the family descr (type_num 11, elsize 4), descr->ob_type
  meta -> dt_slots -> [dt_slots+0x130] setitem = a REAL in-image numpy
  fn (base+offset). The copy executed; the SOURCE (the dot RESULT
  ARRAY's data buffer) held zeros.

## THE NEW NAMED WALL — the MatrixProduct2 output-buffer fill decline

x.dot(x) on 1-D float32 computes 2.0f, but the RESULT ARRAY's data
buffer reads zeroed at PyArray_Return time: the compute's final store
into the PyDataMem_NEW'd output buffer never lands (the inner write
band declines fault-free — the same silent-decline class the cast band
showed before R105). Downstream facts named live:
- receiver x (ones(2)) data ptr @+0x10 = a live heap buffer (its words
  dumped; the RECEIVER buffer is fine — the wall is specific to the
  dot RESULT array's buffer).
- numpy's setitem (dest=&scalar+0x10, src=result-array data) faithfully
  copies the zeros: the scalar payload 0.0f is the RESULT BUFFER's
  content, not a crossing defect.
CONSEQUENCE: with R106 ON, `_sanity_check` RUNS its compare and raises
its OWN RuntimeError (`abs(0.0 - float32(2.0)) = 2.0 >= 1e-5` ->
AssertionError -> the "fails to pass simple sanity checks" RuntimeError
at numpy/__init__.py:830). The next round's face: the MatrixProduct2
output-buffer fill (why the compute's store misses the buffer — the
sdot/cblas lane vs the descr-method lane on this image).

## THE FIX — THE SCALAR-RESULT REGISTRATION (deliverable 2)

- crates/ap-ce/src/state.rs: `r106_scalar_results` registry
  (addr -> (type_num, elsize, saved[16])) +
  `r106_scalar_result_register(self_ptr, ret, family_hint)` +
  `r106_scalar_payload_value(addr)` + the binary16 widening helper.
  Registration shape-gates: unminted, aligned, vm_read-probed readable,
  head words 0x0/+0x8 zero, receiver descr type_num <= 0x14, family
  cross-check against the bridge's hint (float32->float64 upcast pair
  accepted). THE PAYLOAD-SAVE: the REAL bytes numpy's setitem wrote are
  copied OUT at register time (the block memory dies with the result
  array — the payload-dead census named that loss); to_value decodes
  the saved bytes by numpy's own type_num (bool 0; int band 1..8 by
  elsize 1/2/4/8; half 10; float 11; double 12-13) — never a guessed
  family (unknown = decline, the guard's synthetic stays).
  GATE: APX_CE_R106_SCALARRESULT (default-OFF).
- crates/ap-run/src/ce_bridge.rs: `r106_family_hint` (the receiver
  descr type_num, the same live read the R100 census proved) + the
  registration call at all FOUR tpmethod-call return ABI arms
  (VARARGS/NOARGS/O/FASTCALL), before the value conversion.
- crates/ap-ce/src/value_conv.rs: the R106 arm at the TOP of
  to_value_impl (before the unminted-synthesis arms — the block head is
  zeroed; the R81 guard would answer the synthetic str).
- WAVE B (same gate), crates/ap-run/src/classes.rs instantiate: the
  foreign-class-token ctor arm answers the NUMERIC VALUE for a
  registered scalar-family token called with exactly one numeric arg
  (Bool->Int mirror of the C-side scalar_type_ctor_value token face) —
  the 'object'-typed right operand at :822.

## THE FIX A/B (deliverable 3) — probe_np.py, fenced, env -i scrubbed

- OFF (R105-final posture, no R106): 3 runs — 2/3 the deterministic
  `TypeError: unsupported operand type(s) for -: 'str' and 'object'`
  at :822 (rc=1); 1/3 rc=139 (the PRE-EXISTING upstream add_newdoc
  flake class, the recorded ~15% rate — not round-introduced).
- ON (+APX_CE_R106_SCALARRESULT): 3/3 ADVANCE — no TypeError; the run
  reaches the `_sanity_check` COMPARE and raises its own RuntimeError
  (rc=1, the value wall above). [r106] REGISTER + decode -> value +
  SCALAR-CTOR -> numeric fire every run (3/3 deterministic).
- DEFAULT posture (all faces off): 2/2 byte-identical :821
  Cannot-interpret wall (rc=1); (post-commit re-verify saw 1/2 rc=139 —
  the same pre-existing flake class).

## BATTERY (final binary, serialized --test-threads=1, scrubbed)

t5_numpyexec 11/0, strdtype 11/0, addtype 10/0, npband 10/0, r50 11/0,
r53 11/0, r55 10/0, r56 12/0, r58 11/0, r59 11/0 — 108/0 CLEAN, zero
signal exits. No flakes this pass (single serialized run, no retries
needed).

## DTYPES BAND + STOCK .so

- oracle 17 == 17 (numpy.dtype() over the 17-family scalar band,
  recorded live on 3.14.7; aliases longdouble->float64 etc. per the mac
  build — the same record R103/R104/R105 carry). Our band stays behind
  the standing :821 default wall (unchanged).
- stock .so sha256[:8] 700142ac re-verified (the venv numpy 2.4.3 the
  runtime loads).

## COMMIT

- fix/t5-r106 @ 1097d80ab (single commit on the round branch, parent
  c084843f5 = origin/main = R105 tip; fmt-clean rc=0, [unsafe-ok: ...]
  tag, nothing pushed to main). Files: crates/ap-ce/src/state.rs,
  crates/ap-ce/src/value_conv.rs, crates/ap-run/src/ce_bridge.rs,
  crates/ap-run/src/classes.rs. Post-commit re-verify on the committed
  binary: ON 2/3 advance + 1/3 rc=139 flake (pre-existing class), DEF
  1/2 :821 + 1/2 rc=139 (pre-existing class) — consistent with the
  recorded upstream flake rate.

## POST-ROUND NOTE (origin/main moved mid-round)

origin/main advanced to a29d62a9a (a sibling's gh #658 it22 traceback
fix, unrelated files: ap-bytecode linetable/lower, ap-run
bytecode_interp/tb_caret) AFTER this branch's base was fetched. Our
commit 1097d80ab's parent is c084843f5 (the brief's required tip at
round start); the branch diff vs OUR base is exactly the 4 round files,
309 insertions, 0 deletions. No merge to main was attempted (per brief:
commit on YOUR branch only). The next round should cherry-pick
1097d80ab onto the new main (no file overlap with a29d62a9a — clean
pick expected).

## VERDICT (the honesty rule applied, FINAL)

- NUMPY-OK: NO. The all-faces-ON posture advanced from the R105
  TypeError wall (the scalar crossing answered a synthetic 'str') to
  the VALUE wall (the compare RUNS; the dot's computed value reads
  0.0f instead of 2.0f — the output-buffer fill decline). Clean
  all-faces-ON probe count: 0. **ALL GATES STAY OFF** — no flip
  without the >=10-consecutive-clean proof.
- DELIVERED:
  1. THE CROSSING NAMED WITH BYTES (census above): PyArray_Scalar's
     alloc through the descr typeobj +0x130 slot, the zeroed-head block
     bytes, the setitem copy chain (healthy) reading a zeroed SOURCE.
  2. THE FIX on fix/t5-r106 @ 1097d80ab: the R106 scalar-result
     registration face (register + payload-save + type_num decode +
     scalar-ctor value face) — probe-before-register, no writes into
     numpy's blocks, no synthesis (the decode answers only numpy's own
     type_num families), DNR-21 respected (a declined decode keeps the
     R81 guard's synthetic), R81_DESCRTOKEN untouched, the do-not-reland
     ledger and the R104 do-not-co-arm list respected (no new co-arms
     landed; the advancing posture is the R105-final set + R106).
  3. THE A/B PROOF: ON3 3/3 advance past the TypeError to the value
     wall; OFF3 2/3 TypeError + 1/3 pre-existing flake; default
     posture byte-identical.
  4. THE PROBE ADVANCED (named-progress stop): the new deterministic
     wall is the MatrixProduct2 output-buffer fill decline — the dot's
     computed 2.0f never reaches the result buffer; every byte named
     above. R107 priced: the output-buffer fill face (why the compute's
     store misses the PyDataMem buffer: the BLAS/sdot lane vs the
     descr-method lane; watchpoint the buffer word, face-bisect the
     store).
- GATES: OFF (default posture byte-identical re-verified post-commit).

