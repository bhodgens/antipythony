# T5 R100 report — gh #600 (append-only, written EARLY)

- Round: R100 (the dot-RESULT ndarray round-trip round: trace why the
  caller's lookup answers NULL, fix the loss point behind A/B proof,
  drive the all-faces-ON probe toward NUMPY-OK).
- Base: origin/main d51839102 (R99 tip, verified). Worktree
  /Volumes/tmp/apwt/t5r100, branch fix/t5-r100,
  CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t5r100 (fresh).
- Oracle /opt/homebrew/bin/python3.14. Fenced runs only
  (fence-run.sh); APX_CE_* scrubbed before every run.
- STATUS: (appending)

## FIRST-HAND CENSUS (2026-12-28, stock .so disasm + landed-trace reading)

- stock .so: the campaign image = numpy 2.4.3 at
  /Users/caimlas/.venv/lib/python3.14/site-packages (the probe script
  /tmp/r94_probe.py inserts that venv path; homebrew 2.4.6 is NOT the
  campaign image). All disasm below is that 2.4.3 image.
- array_dot @0x12f668 (FULL body read): parses "|out" args, then the
  ONLY compute call is `_PyArray_MatrixProduct2(self, mp2) ->
  _PyArray_Return`. NO call to _PyNumber_Multiply anywhere in array_dot.
- THE MULTIPLY CALLERS (nm + address ownership, first-hand):
  0x7d18/0x7d78 live in `_OBJECT_dot`; 0x2c1e4-family in
  `_object_sum_of_products_outstride0_any`; 0x34f74-family in
  `_object_sum_of_products_contig_any`; 0x3a5a4-family in
  `_object_sum_of_products_any`; 0x9497c-family in
  `_gentype_multiply`.
- THE DERIVED LOSS POINT: the traceback's TypeError fires from
  _PyNumber_Multiply(Py_None, Py_None) with BOTH operands the SAME
  minted handle (the R95-R97 [r95] census: `a=0x10582c9d8->NoneType
  b=0x10582c9d8->NoneType`, origin=Some("singleton"), followed by
  `VOP h=0x0 null=true`). Only the OBJECT-dtype dot lane calls
  PyNumber_Multiply; the float32 lane (MatrixProduct2 ->
  cblas_matrixproduct) never does. CONSEQUENCE: the dot received a
  0-d OBJECT-dtype array (or the OBJECT-dtype inner loop) instead of
  the float32 1-d pair — the RESULT round-trip never happened, because
  the compute path was already on the object lane. The None operands
  are our own singleton-mint DType-class handles served into numpy's
  object lane as array DATA.
- REREAD OF THE BRIEF's premise: "x.dot(x) executes the real C
  array_dot but the result answers None" — the traces support a
  sharper statement: array_dot is ENTERED (the R71 face blrs it), but
  numpy's dtype resolution inside MatrixProduct2 selects the OBJECT
  loop (PyArray_ObjectType answering the OBJECT family for our minted
  descr/metaclass faces), and the OBJECT dot loop multiplies our
  None-decoded element tokens. The loss point is UPSTREAM of the
  result crossing: the descr/dtype identity of the RECEIVER array.

## THE RESULT ROUND-TRIP TRACE (live, this round's binary + traces)

- BASELINE REPRODUCED (binary d51839102, fenced, all-faces-ON, R95+R71
  traces): [r71] METHOD-CALL dot (self = the UserClass numpy.ndarray
  mint-park token) -> INSTANCE-ROUNDTRIP token-><mint> twice (the
  receiver round-trip is HEALTHY) -> array_dot executes -> 4 tp_new
  PARK mints -> BINOP-ERR _PyNumber_Multiply(None,None) -> VOP h=0
  null=true. THE RESULT NEVER CROSSES to_value: the caller's lookup
  answers NULL because array_dot itself returned NULL with the
  TypeError set — the R95/R96/R99 finding, re-confirmed on this
  round's binary (diag3/diag5 line-exact).
- THE NEW CENSUS FACE (APX_CE_R100_TRACE, read-only, landed):
  tpmethod-recv prints the receiver ndarray's descr chain at the
  call boundary; wall-gate prints the R99 receiver-gate clause
  verdicts at wrap-product-keyed GetItemRef misses.
- WALL-GATE DECODE: the 2 wall-moment gptd MISS rows cross with
  mp = a SERVED layout dict (minted, ma_used=1) while
  gptd_dict_word() = the RAW common-cache cell dict — recv_match=
  false. The R99 receiver gate therefore declines; the row EXISTS
  (row=<the ObjectDType wrap meta> — registered by the R98 mirror).
  These misses are GetCastingImpl's casting-dict queries, NOT the
  gptd dtype walk (the dtype walk receiver IS the gptd word; the
  walk answered OBJECT upstream of them). The R99 gate is CORRECT
  to decline (serving the meta here re-created the pc=0 fault).
- THE RECEIVER-DESCR CENSUS (the round's loss-point evidence):
  self+08 = base+0x300408 (the REAL PyArray_Type static — the
  ndarray detection input is exact); self+38 = the REAL float32
  descr (descr_type_num=0xb CORRECT); descr->ob_type = the float32
  wrap-product meta whose tnum [+0x3b0] = 0x21 — OUT OF RANGE (the
  oracle carries 0xb) — and scalar_type [+0x3b8] = 0 (unwired).

## THE FIX: APX_CE_R100_TNUMFIX (default-OFF, on fix/t5-r100)

- numpy's OWN descr field mirrored onto numpy's OWN meta word: at
  the foreign-tpmethod call boundary, when the receiver descr's
  type_num (+0x1c, u32) is in-range (<= 0x14) and its ob_type meta's
  tnum [+0x3b0] is out-of-range (0 or > 0x14), store descr->type_num
  into [meta+0x3b0] (apx_foreign_dest_writable probe-first, byte
  store inside the aligned word, never clobbers an in-range word,
  no synthesis — DNR-21 respected).
- LIVE: [r100] TNUMFIX descr=0x... meta=0x... 3b0 0x21->0xb fired on
  the dot receiver.

## A/B PROOF (fenced, scrubbed env, same binary, all-faces-ON posture)

- TNUMFIX OFF: the standing wall — TypeError: unsupported operand
  type(s) for *: 'NoneType' and 'NoneType' at numpy/__init__.py:822
  (rc=1; the R95-era wall).
- TNUMFIX ON: **THE NoneType*NoneType WALL IS CLEARED** — the run
  now advances into the float32 dot lane and stops at the NEXT
  named wall: `TypeError: Cannot cast array data from <foreign> to
  <foreign> according to the rule <str-bad>` (rc=1, deterministic,
  reproduced with APX_CE_R99_CASTMETHOD both ON and OFF — not the
  R99 sweep's product).
- THE NEW WALL NAMED (census + nm): the wall-moment lookup key is
  now the FLOAT-family wrap-product meta (word0 = base+0xd12bd =
  _float_common_dtype+0xa5, nm-verified; kb8 = base+0x2fa528). The
  dtype resolution now succeeds past tnum and numpy proceeds into
  the data-cast band, where (a) the descr-name renders in the error
  text answer '<foreign>' (our %s/R73 face on the heap descr copies'
  tp_name) and (b) the casting-rule string renders '<str-bad>' — a
  foreign str block our converter tokenized wrong. R101 pricing:
  the float-family same-dtype cast impl (dt_slots+0x60 =
  numeric_copy_or_byteswap on the oracle; numpy's own registration
  never ran on our image) + the rule-string/%s render path.

## HONESTY VERDICT (final)

- NUMPY-OK: NO. Clean all-faces-ON probe count: 0 (the posture
  reaches the NEW cast-band wall, not OK). ALL GATES STAY OFF —
  no flip without the >=10-consecutive-clean proof.
- DELIVERED: the result round-trip traced (the caller's NULL is
  array_dot's own NULL — named upstream); the loss point named
  with bytes (the wrap-meta tnum 0x21 vs the descr's own 0xb) and
  FIXED behind A/B proof (TNUMFIX); the probe ADVANCED (the
  NoneType*NoneType wall cleared; the new cast-band wall named
  byte-exact with nm ownership).

## BATTERY (final; committed binary c58b5d59c / sha 75c706845c9fa97efc21,
## mtime 23:02 > newest source edit 22:50, fmt --check rc=0, serialized
## one-suite-at-a-time, scrubbed env, release — r100_battery2.txt)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11 passed; 0 failed |
| t5_strdtype_differential | 11 passed; 0 failed |
| t5_addtype_differential | 10 passed; 0 failed |
| t5_npband_differential | 10 passed; 0 failed |
| t5_r50_slotwrap_differential | 11 passed; 0 failed |
| t5_r53_scalarmethod_differential | 11 passed; 0 failed |
| t5_r55_cpudispatch_differential | 10 passed; 0 failed |
| t5_r56_unionsub_differential | 12 passed; 0 failed |
| t5_r58_issubtype_differential | 11 passed; 0 failed |
| t5_r59_rewire_differential | 11 passed; 0 failed |

EFFECTIVE 108/0, zero signal exits.

## DTYPES BAND + POSTURE RECORDS (live, at battery close)

- Oracle /opt/homebrew/bin/python3.14 (+ the census venv 2.4.3 path):
  ORACLE BAND 17 == 17 (all 17 scalar families).
- Product, default posture: UNREACHABLE — the clean standing
  Cannot-interpret wall (rc=1, byte-identical to landed main; the
  R100 faces are default-OFF). Same record as R91-R99.
- Default posture probe (fenced, scrubbed env): rc=0 fence, rc=1 run,
  "TypeError: Cannot interpret 'numpy.float32' as a data type" —
  byte-identical.
- Stock .so re-verified live:
  700142acddf3772983e5815b2cfa639ee70a053dfbb084f02c5ca5de24406f65.

## COMMIT (final)

- **c58b5d59ce0cc819b9f3d43e8bb4d950bf8799ce** on **fix/t5-r100**
  (2 files, +128/-0: exports_containers.rs the wall-gate trace census;
  ce_bridge.rs the receiver-descr census + the TNUMFIX face;
  fmt-clean verified; ALLOW_UNSAFE_COMMIT + [unsafe-ok:] tag — the
  new unsafe words are the shape-gated probes + the writability-
  probed byte store, campaign posture; binary sha 75c706845c9fa97efc21,
  mtime > newest source edit).
- Worktree /Volumes/tmp/apwt/t5r100 kept; nothing to main
  (origin/main..HEAD = 1 commit, base d51839102 = R99 tip).

## NEW DO-NOT-RELAND / LEDGER ENTRIES

- The R99 RECEIVER GATE is CONFIRMED LOAD-BEARING (live this round):
  the wall-moment wrap-product-keyed GetItemRef crossings arrive with
  mp = a SERVED layout dict (minted, ma_used=1) != gptd_dict_word();
  the gate correctly declines; the mirrored row exists but the served
  receiver is a casting-dict class receiver (GetCastingImpl's query).
  Do not re-price an ungated mirror answer for these rows.
- INS-10 (R100): the mirror-row-on-gw arm answers NOTHING at the wall
  (0 MIRROR-HITs in every ON run this round) — the R98-era MIRROR-HIT
  fired only pre-gate. Do not attribute the wall to the mirror row.
- R101 PRICED (in order): (1) the FLOAT-family same-dtype cast impl —
  the oracle dt_slots+0x60 = numeric_copy_or_byteswap (a real
  ArrayMethod with +0x38 _legacy_same_dtype_resolve_descriptors
  0xe8e90, +0x40 _get_byteswap_loop 0xe9194); our float32 wrap meta's
  ds+0x60 is unwired and the R99 sweep stores the OBJECT impl there
  (census the float32 ds+0x60 BEFORE wiring; prefer numpy's own
  AddLegacyWrapping_CastingImpl run @0xe61b8 — the fallback numpy
  itself takes on a +0x60 miss). (2) the '<foreign>'/'<str-bad>'
  render path: the rule strings and descr names crossing the error
  band tokenize wrong (the R73 %s face parity for the casting-rule
  object).

## VERDICT (the honesty rule applied, FINAL)

- NUMPY-OK: NO. Clean all-faces-ON probe count: 0 (the posture
  ADVANCES past the R95-era wall to the cast-band wall; OK not
  reached). ALL GATES STAY OFF.
- DELIVERED this round:
  1. THE RESULT ROUND-TRIP TRACED with live bytes: the caller's
     lookup answers NULL because array_dot itself returns NULL (the
     result mint never crosses to_value; the receiver round-trip is
     healthy — INSTANCE-ROUNDTRIP fires twice).
  2. THE LOSS POINT NAMED WITH BYTES: descr real (type_num=0xb),
     ob_type = the float32 wrap meta with tnum 0x21 (out of range;
     oracle 0xb) and scalar_type 0 — the walk answers OBJECT ->
     the None-filled object temp -> PyNumber_Multiply(None,None)
     (the [r95] BINOP-ERR) -> array_dot NULL ([r95] VOP h=0).
  3. THE FIX on fix/t5-r100 (APX_CE_R100_TNUMFIX, default-OFF):
     numpy's own descr->type_num mirrored onto the meta's tnum word,
     probe-before-STORE, no synthesis — behind A/B proof.
  4. THE A/B PROOF: OFF = the standing NoneType*NoneType wall; ON =
     THE WALL CLEARED (reproduced with R99_CASTMETHOD ON and OFF).
  5. THE NEW WALL NAMED byte-exact + nm ownership
     (_float_common_dtype+0xa5 key; the <str-bad> rule render);
     R101 priced.
  6. BATTERY 108/0 serialized; dtypes band oracle 17==17; default
     posture byte-identical; stock .so 700142ac re-verified.
- NOT delivered (honest): no gate flips, no NUMPY-OK, no
  >=10-clean proof — the named-progress stop above is the round's
  deliverable per the honesty rule.
