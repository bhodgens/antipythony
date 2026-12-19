# Leaf 06 - traceback library-frame attribution (gh #441)

**DISPATCH INSTRUCTION**: Implement all tasks below in the campaign worktree named in your brief. Do NOT commit. Do NOT run git add. Write code, run the gates, report results + a `## Discovered issues` section (empty allowed). Re-fetch origin/main at dispatch; re-verify your wall against CURRENT main FIRST - a measured verified-negative naming the closing commit is a VALID deliverable.

**Parent**: `plans/stretch-ladder-202612/master.md`
**Issue**: bhodgens/antipythony#441
**Scope**: Fix frame attribution so library frames report their own filename/lineno in tracebacks (F-INTERP-2; PROGRESS.md names the interp.rs frame sites: driver-line frames shown for every library frame). No tier-0 semantic changes; pin with nested-import-chain repros.
**Dependencies**: survey
**Budget:** 50m | 150 | full (wall | tool calls | thinking tier)
**Estimated Context**: 90K
**Files to Touch**: crates/ap-run/src/interp.rs (attribution arm), crates/ap-run/tests/ new traceback differential

## Meta

- Backend: direct delegate_task dispatch (hermes).
- Dialect: spec-imperative tasks; TDD pin-first.

## Goal

RECLASSIFIED by the 2026-12-17 pre-audit
(.hermes/audits/2026-12-17-stretch-ladder/441-preaudit.md): file attribution
is CORRECT on trunk; the live defects are four frame-lifecycle bugs. This
leaf lands them all, pins-first:

1. Chained-render: `render_traceback` (interp.rs:486; sections 526/534)
   renders the GLOBAL deque for cause/context links -> each link must
   render from ITS exception's `exc.tb`.
2. Doubling: catch-arm `tb_frames.push_front` (interp.rs:25857) unguarded
   -> gate with `!already`.
3. Truncation: `split_off(tb_snapshot)` (interp.rs:25925) inverted for
   push_front writers -> `split_off(len - snapshot)`.
4. Module frames dropped: no tb hook in run_loaded (importer.rs:1102) ->
   prepend in exec_compiled's Err arm.

`fn_entry_file` stays the canonical file getter. CPython 3.14 caret anchors
(`~~~^^`) OUT of scope - recorded, not shipped here.

A raise through a 3-deep library chain renders per-section-correct frames,
byte-exact vs oracle for the pinned repros.

## Interface Contract

See master.md Interface Contracts (GATE-SUITES, ORACLE, MACHINE POLICY, none new).
Anchors: `.scratch/survey-anchors.md` (survey @ ce85c1ef) sections Q6; re-anchor to current main at dispatch.

## Tasks

1. Copy the pre-audit probes (probe_{a..k} under sl-buftier .scratch/441audit/) into the pin suite - live-spawn differential vs /opt/homebrew/bin/python3.14, basename-tuple frame comparison per the platform rule.
2. RED-first per defect: four pin groups (chained-section source, duplicate-triple absence, handled-path outer-frame retention, module-frame presence) all RED on base.
3. Implement the four fixes at the anchored sites; one commit-shaped change each so review can bisect.
4. Battery: re_differential, classes_differential, method_surface, traceback-touching suites, ap-run lib, ap-cli stdlib (48), corpus runner. Every wall hunt since 2026-11 depends on this - no partial shipped silently.

## Self-Verification Checklist

- [ ] All GATE-SUITES re-run with exact counts in the report; zero new failures.
- [ ] Byte-exact oracle diff present for every behavior claim.
- [ ] No edits outside Files to Touch (report deviations).
- [ ] New pins land RED-first or GREEN-with-repro; no test weakened.
- [ ] `scripts/unsafe_report.sh --diff` zero delta (or listed in report).
- [ ] Discovered issues section present.

## Review Checklist (for orchestrator)

- [ ] Diff-purity vs base: only declared files.
- [ ] Gate counts verified first-hand on the leaf's tree.
- [ ] Contract honored (oracle byte-exact traceback shape).
- [ ] No vendored_stdlib edits without leaf ownership.
