# LOW-LEVEL PERF: correction + completion plan (2026-11-28)

## State of record (verified this session)

### Primitive-perf campaign (docs/primitive-perf-report.md, tracker)
- Closing bench 64799d4: 64 rows = 28 PASS / 36 FAIL / 0 ERROR (post-W9).
- Issue #33 = the exit gate: 18 walk-bound rows must reach >=1.0x CPython
  before the bytecode-default flip. Post-shaping best: 0 of 18 at parity.
- Root floors (corrected root cause on #33): BoundMethod mint ~1.5us,
  registry insert ~985ns (dict), no homogeneous int-list compare,
  random regeneration inside timed regions.
- Queued-not-dispatched W9: hp-inlinecache (tier-0 JIT surface; the
  bytecode-mode fp-inlinecache2 IS merged - distinct surface), hp-typeddict
  (gated), hp-micro (BE to_bytes + split/join fast paths).
- W8 all merged: pp2-int (to_bytes 2.97-3.79x), pp2-sort, pp2-memchr
  (salvage: gate only, integration NOT landed), pp2-crc, pp2-bz2/lzma.
- Correctness re-verification (this session, release bin @1bee323):
  from_bytes(list) FIXED, format-spec zero-fill FIXED, binascii
  except-leak FIXED (RSS plateau). Filed NEW: #34 (lambda-in-comprehension
  closure NameError, bughunt A9), #35 (default-args: late binding +
  mutable-default re-mint).

### Memperf consolidated (2026-11-07): 21 OPEN rows M03/M05/M07/M12/M13/
M14/M16/M29/M40 + L01-L12. Correction pass running (2 auditors); verdicts
per row: STILL-LIVE / FIXED-ELSEWHERE / STALE-REFACTORED.

## Completion waves (dispatch after correction verdicts)

- Wave C (correctness-perf, small): #34 comprehension closure + #35
  default-args. One leaf, ap-parse/ap-ir + ap-run call binder. Unblocks
  real-world callbacks; both are silent-wrong-answer class.
- Wave P (parity, the big lever): #33's 18 rows. Ordered levers:
  1. homogeneous int-list sort/compare raw arm (priced in tracker,
     pp2-sort follow-up) -> moves list.sort 0.14x + sorted 0.87x
  2. dict registry-insert batching (nursery landed 3d3cd61 - re-measure
     first; tracker says mint 1119->7?ns; dict.build 0.18-0.46x may move)
  3. BoundMethod mint fast path (lazydunders landed 2b19e4c, 3488->2400ns
     - re-measure vs CPython; still the #33 floor)
  4. str.join/split fast paths (hp-micro QUEUED leaf)
  5. json.loads bulk scan (W6b ppfix-json region)
- Wave M (memperf): rows confirmed STILL-LIVE by the correction pass,
  severity order from the consolidated doc's wave plan.
- Re-bench protocol per fleet: fresh CARGO_TARGET_DIR release build,
  run_bench.py 64 rows, verify 18-row identities per #33's corrected
  list (P09 rows are ALL labelled 48KiB - use row identity not size label).

## Rules
- Corpus only grows; byte-exactness gates never weakened.
- One heavy cargo lane (bigint continuation leaf owns it until done).
- Every fix leaf: RED-first pins from live CPython 3.14.7, gates
  first-hand, session record in plans/.
