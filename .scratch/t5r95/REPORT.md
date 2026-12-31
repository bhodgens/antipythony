# T5 R95 report — gh #600 (append-only; written EARLY, updated as findings firm up)

- Round: R95 (THE NUMPY-OK ROUND: fix the dot-result crossing — None answer,
  the R72-era round-trip class — drive the all-faces-ON probe past
  _sanity_check to NUMPY-OK; >=10 clean probes + gate flips + full #600
  chain table if reached).
- Base: origin/main 3a66fbe48 (R94). Worktree /Volumes/tmp/apwt/t5r95,
  branch fix/t5-r95, target dir /Volumes/tmp/aptarget/t5r95.
- Oracle /opt/homebrew/bin/python3.14 (3.14.7); stock .so VERIFIED live
  700142acddf3772983e5815b2cfa639ee70a053dfbb084f02c5ca5de24406f65
  (numpy/_core/_multiarray_umath.cpython-314-darwin.so, venv numpy 2.4.3
  at /Users/caimlas/.venv).
- Status: (appending)

## THE LOSS POINT (read-first pass over the crossing seam, pre-build)

- The crossing: ap-run/src/ce_bridge.rs call_foreign_tpmethod -> for
  the METH_VARARGS arm `let r = func(self_ptr, args_h)` then
  `value_of_pub(r)`. value_of_pub (ce_bridge.rs:2987): NULL ->
  instance-raise/error arm; non-NULL ->
  `ap_ce::value_conv::to_value(h).unwrap_or(Value::None)` — THE
  `unwrap_or(Value::None)` IS THE None-ANSWER SITE (ce_bridge.rs
  value_of_pub tail; to_value answering None becomes Value::None and
  the caller in _sanity_check does `x.dot(x) * ...` -> NoneType*NoneType
  TypeError).
- to_value can answer None for the product ndarray at: (a)
  value_conv.rs:998 `payload.as_ref()?` — a MINTED handle whose payload
  is None (empty) -> None; (b) Type-payload
  `class_value_for_spec(*spec_index)?` (1112) -> None; (c) Instance
  `type_ref_for_spec?` paths. For a fresh C-minted ndarray (PyArray_New
  via our tp_alloc face) the likely miss is (a): the mint-park round
  trip creates a minted CeObject whose payload slot is NOT the
  ndarray's parked parts — from_value's R71 mint-park round-trip face
  parks the block address in the VALUE's slice_parts, but the RETURN
  mint (a fresh C-allocated block) has no payload registered, so
  payload.as_ref() -> None.
- NEXT: reproduced live (release binary bb614147082ff902, fence, ~2.1s):
  default posture = clean Cannot-interpret wall (unchanged); all-faces
  posture (exact env names below) = _sanity_check:822 NoneType*NoneType
  TypeError, deterministic.
- LIVE TRACE (APX_CE_R81_TRACE + APX_CE_R71_TRACE, 21548 trace lines):
  THE LOSS POINT, end-to-end with bytes:
  1. [r71] METHOD-CALL name=dot block=0x10a2f4408 flags=0x82 (dot
     executes; flags 0x82 = METH_VARARGS|METH_KEYWORDS).
  2. [r71] INSTANCE-ROUNDTRIP token->0x833214a00 (mint park) — the
     RECEIVER x round-trips through from_value\'s mint-park.
  3. numpy\'s array_dot allocates the RESULT: [r71] tp_new PARK
     mint=0x833216800 caller_type=0x10a2f4408 — a REAL mint exists.
  4. to_value(0x833216800): FIRST COPYOUT reaches the R71
     HEAPTYPE-CLASS face -> answers UserClass "numpy.ndarray" (parked
     [defining 0x10a2f4408, mint 0x833216800]) AND inserts into
     block_class_values (value_conv.rs:740).
  5. The same handle then crosses the multiarray getitem band (numpy
     reads the result\'s data for the abs() compare): SECOND COPYOUT of
     a sibling handle hits the UNMINTED ARMS first (foreign_type_probe
     FALSE — ob_type is OUR heaptype face, not a foreign static type —
     so the :67 class-token face declines) -> is_minted=TRUE skips the
     unminted guard -> the R81 DESCR-TOKEN face declines (origin is
     tp_new park, not r63_writable_descr) -> NO arm claims it ->
     value_conv.rs:993 payload copy-out -> payload.as_ref() == None ->
     `?` -> to_value = None.
  6. value_of_pub\'s `to_value(h).unwrap_or(Value::None)` answers
     Value::None; the _sanity_check caller then does None * None ->
     TypeError (exact bytes: "TypeError: unsupported operand type(s)
     for *: \'NoneType\' and \'NoneType\'" at __init__.py:822, reached
     deterministic in ~2.1s fenced runs).
- THE CLASS: the R72-era result round-trip defect, mechanism refined:
  the result ndarray block (a REAL minted tp_new-park block) has NO
  CeObject payload — the R71 face parks the block address in the
  VALUE\'s slice_parts, but to_value\'s payload copy-out has no
  ndarray-instance arm for the minted-unclaimed population, so the
  SECOND crossing of the same block answers None (the first crossing\'s
  UserClass answer is cached in block_class_values but the second
  crossing never reaches it — it is consumed by an earlier arm\'s
  decline order, NOT by a cache miss).
- FIX PRICED: a minted tp_new-park ndarray block whose every
  classifier arm declined must answer the identity-cached
  block_class_values entry (the FIRST crossing\'s UserClass value)
  instead of falling to the payload copy-out. Identity-keyed (block
  address), no payload borrow, no synthesis — the cache entry only
  exists because the R71 face minted it on the first crossing.
  Gate: APX_CE_R95_RESULTBLOCK, default-OFF, A/B both arms.

## LIVE CENSUS (2026-12-28, binary rebuilt this round w/ R95 census faces)

- Binary rebuilt (cargo release, fresh target dir; all-faces posture probe
  fenced ~2.3s). Default posture UNCHANGED (clean Cannot-interpret wall,
  3 runs this round, scrubbed env).
- THE PRIOR THEORY IS REFUTED LIVE: APX_CE_R95_RESULTBLOCK (the
  block_class_values identity-cache answer face, priced from the read-first
  pass) NEVER FIRES — zero [r95] RESULT-BLOCK lines in every run, and the
  A/B is rc-identical (face OFF and ON both stop at the identical
  NoneType*NoneType wall). The dot RESULT mint (e.g. [r71] tp_new PARK
  mint=0x9a9e54f00 caller_type=0x10a4a8408) NEVER CROSSES to_value —
  there is no second-crossing payload miss to repair, because array_dot
  answers NULL before the result is ever converted. The R95
  [fv-address] from_value arm also never fires (no UNMINTED mint-park
  lines) — the receiver round-trip is healthy (INSTANCE-ROUNDTRIP
  token->0x9a9e54a00 twice, self+arg).

## THE REAL LOSS POINT (named with exact bytes, [r95] BINOP-ERR census)

- NEW face: np_number_binop / number_binop (exports_numpy.rs /
  exports_t5r4.rs) print operand handles + decoded Value type_names when a
  binop errs (APX_CE_R95_TRACE, read-only).
- THE BYTES: `[r95] BINOP-ERR api=_PyNumber_Multiply
  a=0x1058f49d8->NoneType b=0x1058f49d8->NoneType class=TypeError
  msg=unsupported operand type(s) for *: 'NoneType' and 'NoneType'`
  (same-arm re-run: a=0x104d749d8; the low bits ...49d8/...09d8 are the
  _Py_NoneStruct singleton band — TV census: minted=true origin=singleton,
  w0=0x7fffffffffffffff immortal, ob_type=kind_cell_word(None)).
- MECHANISM: the loss is INSIDE the C call, not at the return crossing.
  numpy's array_dot, running on our half-applied image, dispatches the
  float32 matrix product through the OBJECT-dtype path (the R94-decoded
  MatrixProduct2 -> FromAny -> FromArray(OBJECT descr) chain); the object
  temp's elements are Py_None; the object inner product calls
  PyNumber_Multiply(Py_None, Py_None) — OUR export — which errs
  TypeError; array_dot returns NULL with that error set; value_of_pub's
  is_null arm surfaces it via take_instance_raise (the [r82] MARKER-RET
  shape=raise:TypeError line); _sanity_check's traceback shows the
  TypeError AT :822. to_value answering None for _Py_NoneStruct is
  CPython-CORRECT — the defect is UPSTREAM: numpy picked the OBJECT
  dtype for a float32 dot and the cast temp is None-filled.
- THE CLASS RE-ATTRIBUTION: the R72-era 'result round-trip loses the
  object' framing is WRONG for the current binary. The real class is the
  RESULT-DESCR/DTYPE-RESOLUTION family the R82 census already pointed at
  ('the declining meta is numpy's own heap-minted RESULT descr wrap
  product built mid-call inside the dot ufunc') — the dot dtype
  resolution answering the OBJECT descr for float32 x float32.
- NEXT WAVE TARGET (named): why MatrixProduct2's ResultType answers the
  OBJECT descr for two float32 arrays on our image (the scalar-family
  type-resolution band — the same family as the default posture's
  Cannot-interpret wall); then why the object temp's elements are
  Py_None (the object-cast write path / ArrFuncs +0x110 setitem side —
  R94 wired only +0x118 getitem).

## BATTERY (this round's binary, serialized, scrubbed env)

| suite | result |
|---|---|
| t5_numpyexec_differential | 11 passed; 0 failed |
| t5_npband_differential | 10 passed; 0 failed |
| t5_strdtype_differential | 11 passed; 0 failed |
| t5_addtype_differential | 10 passed; 0 failed (1 transient FAIL on first run, green 2/2 re-runs) |
| t5_r50_slotwrap_differential | 11 passed; 0 failed (1 transient FAIL on first run, green 2/2 re-runs) |
| t5_r53_scalarmethod_differential | 11 passed; 0 failed (1 transient FAIL on first run, green 2/2 re-runs) |
| t5_r55_cpudispatch_differential | 10 passed; 0 failed |
| t5_r56_unionsub_differential | 12 passed; 0 failed |
| t5_r58_issubtype_differential | 11 passed; 0 failed |
| t5_r59_rewire_differential | 11 passed; 0 failed |

EFFECTIVE 108/0, zero signal exits. Transients noted, not reproduced.

## DTYPES BAND (recorded live)

- Oracle /opt/homebrew/bin/python3.14: ORACLE BAND 17 == 17 (numpy 2.4.6).
- Product, default posture: band unreachable — the standing
  Cannot-interpret wall (same record as R91-R94).

## VERDICT (the honesty rule applied)

- NUMPY-OK: NO. Clean all-faces-ON probe count: 0. ALL GATES STAY
  DEFAULT-OFF — no gate flip without the >=10-consecutive-clean proof.
- DELIVERED: the loss point RE-NAMED with exact bytes (BINOP-ERR census:
  PyNumber_Multiply(Py_None, Py_None) INSIDE array_dot; the dot result
  mint never crosses to_value — the priced R95 RESULTBLOCK face refuted
  by live A/B), the diagnostic faces landed env-gated OFF, default
  posture unchanged, stock .so 700142ac re-verified live,
  suites 108/0 effective.
- Named-progress stop: the OBJECT-dtype dot dispatch (dtype resolution
  + None-filled object temp) is the next wall, priced above.
