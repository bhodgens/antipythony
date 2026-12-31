# Plan-vs-Code Gap Report - 2026-12-04

Scope: all 8 plan trees under `plans/` (285 markdown files) + their roll-up
docs, audited against a pristine export of HEAD `489ff823`
(`/tmp/apy-plan-audit-head.ilMTzI`). Method: 7 read-only auditor subagents,
one per tree, static evidence only (no cargo/test runs, per host load
policy). The dirty live checkout (63 staged + sibling WIP) was excluded from
all verdicts; newer sibling work is NOT assessed here.

Headline: **zero fabricated claims found in any tree.** Every "landed" or
"COMMITTED" row traced to real, matching code, tests, corpus pins, or
workflow files. The failure mode is the opposite of phantom completion:
docs systematically UNDER-report (status tables still say PENDING on
fully-landed leaves) or lag reality (one whole tree claims 17 open bugs
that are 16/17 already fixed). Red gates are reported red.

## Per-tree completion (code reality, not doc claims)

| Tree | Doc-claimed state | Code-verified state | Verdict class |
|---|---|---|---|
| antipythony 00 foundation | complete | complete, over-delivered (16 crates vs 10) | GREEN |
| antipythony 01 frontend/IR | complete | complete (36 Expr/24 Stmt/86 builders - code grew past doc numbers) | GREEN |
| antipythony 02 native | complete | complete; binary-mode stdlib slice 40/48 is the only open gate clause | GREEN w/ residue |
| antipythony 03 wasm | complete | complete (exit gate 54 byte-exact rows, 0 mismatch; GE006 53/53) | GREEN |
| antipythony 04 packaging | "closeout in flight" | ALL CLOSED incl. NEXT-04GAPS 4/4 | GREEN (doc stale) |
| antipythony 05 ecosystem | "T3-T5 PENDING (gated)" | T3 pydantic GREEN, T4 unblocked, T5 R1-R14 chain landed, S2 GREEN | GREEN (doc badly stale) |
| antipythony 10 C-ext | "S1 in flight, probe queued" | S1 band + S2 slices + pydantic probe GREEN all landed | GREEN (doc stale) |
| primitive-perf | complete | complete; closing bench 24 PASS/40 FAIL/0 ERROR, all FAILs documented | GREEN |
| memperf | M1-M3 done, A9 open | M1-M3 fixes all in code; A9 ALSO FIXED (see conflict note) | GREEN (A9 doc stale) |
| fast-path | partially landed | infra+core+perf all landed; EXIT GATE RED (0 walk-bound rows >= 1.0x CPython) | YELLOW - real open work |
| hot-path-parity | 01+03 pending in tables | 01-nursery + 03-for-loop LANDED; 02-dispatch + 04-micro correctly OPEN | YELLOW - 02/04 open |
| robustness-ci | waves A-D landed, rest pending | matches; clippy flip, 05.03b, t15 flip, 03.02 re-declare, 01.05 untrack, mdBook, 06-decomposition all genuinely pending | YELLOW - documented-pending |
| bughunt-opens-20261128 | 17 findings PENDING | 16/17 ALREADY FIXED-VERIFIED with pins; only D2 (wasm i64 mul overflow) live | RED-HYGIENE (tree obsolete) |

## Gap report (ranked)

### G1. bughunt-opens-20261128 tree is entirely stale - do not dispatch (HIGH)
Docs claim all 17 findings PENDING/open. Code shows 16/17 FIXED-VERIFIED
with real pins (C1 weakref gcmod.rs:2039; I5 importer.rs:1037; A2
builtins_modules.rs:158; A11 interp.rs:8650; B2/F1 wtf8.rs, 0
from_utf8_unchecked in ap-run; E1 runtime.rs:575; D9/D10/D11/Dnew3 wasm
prelude.rs/lower.rs; G1-G12 full C-API family). Dispatching these leaves
would re-fix landed work. Re-baseline or archive the tree. Only D2 (wasm
i64 mul-wrap/big-literal) is live: bughunt_wasmfix.rs:719-727 still skips
the pins while int_wasm_gate.rs:25-37 expects the same shapes green - one
wasm probe run settles it.

### G2. fast-path exit gate RED + unexplained bench regression (HIGH, real work)
The plan's own gate blocks the default tier flip, correctly:
`TierMode::Tree` remains default (jit_hook.rs:285,360,364,522). 0/14
walk-bound rows >= 1.0x CPython. Worse: the committed bench_report.json
(2026-11-30) shows P09 dict rows at 0.053-0.133x - far below the
documented 0.18-0.28x and the post-shaping 0.32-0.61x claim in
NEXT-FP-PROBES. Report/README still carry the older 28/36 numbers vs the
JSON's 24/40. Needs a quiet-window re-bench + doc/JSON/README/chart sync
before any rollout decision.

### G3. Systematic status-table staleness across every tree (MEDIUM, bookkeeping)
Every orchestrator/master tracking matrix still says PENDING on landed
work: antipythony 02 (tests-first matrices never closed), 03 (rows 2b-7),
04 (single PENDING row vs 4/4 gaps closed), 05 (master row "T3-T5
PENDING" vs S2 GREEN), primitive-perf (all 4 child orchestrators vs
master+TRACKER COMPLETE), fast-path (all 4 groups), hot-path-parity (all
4 groups). A reader of the plan trees alone concludes nothing started;
the truth lives only in AGENTS.md, NEXT-* records, and trackers.

### G4. AGENTS.md status block itself carries stale bug claims (MEDIUM)
AGENTS.md lists #34 (lambda-in-comprehension closure NameError) and #35
(loop default-args) as live open bugs. The export contains both fixes
with pins: def/lambda-time default evaluation (interp.rs:990,4601,11113)
and the A9 comp-scope cell fix (interp.rs:12442-12452 + :11440), pinned in
bughunt_interpfix.rs:145 and name_resolution_differential.rs:226. NEXT-M3
likewise admits A9 RED on a tree where it is fixed. Same staleness class
as G1.

### G5. robustness-ci: documented-pending work that has stayed pending (MEDIUM)
All genuinely open, all honestly disclosed: (a) CI clippy strict flip
(02.01) - ci.yml clippy still informational exit 0; (b) 05.03b never
dispatched - ap-run excluded from the cargo-doc gate; (c) t15 XFAIL_0403
flip blocked on a stale rationale - release.yml:63-77 now carries exactly
the required 4-target matrix, so the blocker is likely liftable; (d)
stdlib-provenance --check HELD at FAIL (10 problems) with no resolution
record; (e) bench_report.json tracked while gitignored (01.05 untrack
pending); (f) 05.05 mdBook + 06-decomposition OPEN by design. Also: ZERO
remote-green evidence - every CI leaf proven locally only; branch
protection is a documented-but-unapplied human step, so "CI enforced" is
unproven end-to-end. Master.md's "no continue-on-error" rule is violated
by 7 commented instances (2 ci.yml, 5 nightly-fuzz) without an amendment.

### G6. Plan 05 has no orchestrator and PROGRESS frozen at 2026-10-25 (MEDIUM)
The entire T3/T4/T5 campaign (60+ NEXT files, T5's 14-round chain) is
reconstructible only from session records. Worst possible place for roll-up
debt given T5's size.

### G7. Orphaned leaves, pins, and phantom files (LOW-MEDIUM)
- Orchestrator 10.04 ("wasm extensions or documented not-in-v2 verdict"):
  no record, no verdict anywhere; label reused by the NEXT-1004 S1-bridge
  leaf (numbering collision).
- t5_modattr_pin.py / t5_qualname_pin.py wired to no suite; NEXT-T5-
  QUALNAME says "UNLANDED" while PyType_GetQualName landed
  (exports_pydantic.rs:846).
- master.md (hot-path-parity) lists 03-jit-for-loops/02-osr-liveness.md -
  file does not exist (work bundled into leaf 01).
- probes/m3_gen_hyg.py cited by NEXT-M3, missing from export.
- docs/fast-path-rollout-matrix-design.md cited by NEXT-FP-TIER-SEAM +
  HANDOFF-FAST-PATH, absent from export.
- docs/tier-model.md (fast-path 03-rollout/01 owned) does not exist -
  consistent with that leaf being OPEN.
- round2_fixwave_repro.rs authored, never executed (declared source-only).

### G8. Numeric drift and stale premises (LOW)
- NEXT-NURSERY-DESIGN 3b: doc ratio 0.985 vs committed capture 0.971
  (verdict FAIL unchanged; arithmetic slip).
- Three conflicting closing-bench counts: TRACKER 28/36 vs dispatch-queue
  + AGENTS.md 26/38 vs report+JSON 24/40 (report reconciles; tracker line
  stale).
- primitive-perf report P10 honest-gap row still cites ~985ns registry
  insert as the dominant json.loads residual; PERF-DISPATCH-QUEUE and the
  report's own P09 row measured it dead (~3ns/mint, issue #66). P10 row
  needs re-issue.
- 02-parity-audit measured-ratio columns never backfilled ("PENDING W2").
- fast-path 02-perf absolute ns targets unmet (global 56-59ns vs 30ns;
  attr 135-139ns vs 60ns) - honestly documented, routed to tier-1.
- Doc-number drift (benign, true-at-commit): 01.02 counts, lowering
  "1400 lines" vs 1950, vendored_stdlib "58 files" vs 503, STALE-XFAIL
  ledger counts vs t08's current 16 tests.
- antipythony 02.09 orchestrator:113 still asserts the T121 >=3x gate as
  exit expectation; re-baselined to 1.10x hard-fail / 1.33x aspirational
  (tests/t10:640-660). Dead prose, needs amendment.

### G9. Correctly-open work (not gaps - the honest ledger)
- antipythony 02.08 binary-mode stdlib slice 40/48 (7 fail + 1 timeout,
  documented family gaps: metaclass bodies, singledispatch, V016).
- hot-path-parity 02-dispatch (both leaves not dispatched; region.rs:111
  confirms Subscript region-INELIGIBLE) and 04-micro BE single-pass
  (int.rs:725,809,838 - BE still the slow fallback).
- NEXT-NURSERY-DESIGN round 2: 0/8 rows, gate default-OFF, unmerged -
  honest lever miss; L11 cell-arena design-only, premise needs repricing
  post NameMap/FxHash (issue #66).
- tier1-true-deopt-design.md and C-33 CI corpus-integrity check: both
  disclosed optional/aspirational, both absent.

## Cross-cutting observations

1. Honesty discipline held everywhere: every missed target (nursery
   <=100ns, lazy-dunders <=300ns, IC ns targets, fast-path exit gate,
   nursery2 round) is reported as missed in its own report.
2. The docs trust hierarchy is inverted from what a reader assumes:
   AGENTS.md > TRACKERs > master.md child-index rows > orchestrator
   status tables. Only the first two are reliable.
3. Nothing executable was verified in this audit (load policy): all
   verdicts are static (code + committed test/pin/bench artifacts).
   Several differential pins skip silently without python3.14 on PATH.
4. Audit boundary: HEAD 489ff823 only. Sibling sessions' uncommitted work
   (2026-12-01/02 fixwaves visible in the dirty checkout) is not judged.
