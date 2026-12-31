# Issue-truth + CI sweep — 2026-12-28 (READ-ONLY sweep; nothing posted to GitHub)

Baseline: `origin/main = 32e9764a` (≥ required e3a5778e ✓). 18 open issues listed via
`gh issue list --state open --limit 50`. Every verdict below was verified first-hand
against the git history / live test run named in the evidence column. Unknown = unknown.

## Per-issue verdict table

| Issue | Core claim | Verified state on origin/main (evidence) | Action needed |
|---|---|---|---|
| #646 | self-keyed dict probes (`d = c.__dict__; d[c] = 0`) fence-wedge on linux | No gh-#646-tagged commit exists anywhere (`git log --all --grep="#646"` empty); no disposition on main. Claim is neither confirmed nor refuted from local evidence — needs linux-side probe evidence. | stays (unknown-unknown; do not close without linux evidence) |
| #645 | re-land PyErr_Format %s char* face after render-path redesign (#644) | Still accurate. The redesigned face (`400e9bf7`, R73) IS on main, but it explicitly keeps the re-land gate OFF (residual default-posture flake ~3-10%, half-minted-record band unfixed). #645 remains a valid open work item. | stays |
| #644 | PyErr_Format %s face reintroduces intermittent SIGBUS, reverted in 6bfd315c | Revert commit `6bfd315c` exists in history (verified: `git log --oneline 6bfd315c` + branch-contains). Claim holds; superseding redesign `400e9bf7` also on main (so the "needs redesign" half is addressed, but the re-land gate is still off — see #645). | stays (or comment pointing at 400e9bf7; comment preferred over close) |
| #640 | sys.exc_info() leaks stale RuntimeError after repeated raise+catch-in-try | **FIX WRITTEN BUT NOT ON MAIN.** `d2e9c768` (fix(run) gh #640: restore current_exception from BC_PARKED_EXC park at frame exit) is NOT an ancestor of origin/main; it lives on `fix/640-exc-info-leak` / `origin/gh640-excinfo-preserved`. Main-tip claim still holds. | stays (comment: fix exists on fix/640-exc-info-leak, awaiting landing) |
| #639 | gh358_killswitch_off_zero_footprint reds after #635 user_hash change — hash-order sensitivity | **STALE ON TWO COUNTS.** (1) Root cause was re-attributed in `0f0cb1e3` (ON main): NOT hash-order sensitivity — the #578 module-bytecode lane (default-on since 5d891f9c) leaks a `[BC-STATS]` line regardless of the kill-switch; repro is commit-independent (both the #635 branch AND its parent fail). (2) Landed: `88835bc8` follow-up on main. Live test at checkout e3a5778e: `gh358_killswitch_off_zero_footprint ... ok` (1 passed / 0 failed). | comment (title's hash-order mechanism is wrong; red is fixed by 0f0cb1e3+88835bc8 — closing after a green CI confirmation is defensible) |
| #638 | dict probe values_eq (Obj, Obj) default never dispatches a user __eq__ | Fix is in flight, not on main: run 52402036017 (branch `fix/638-dict-user-eq`, commit title "fix(obj) gh #638: dict membership/lookup dispatches user __eq__ (+ __hash__) on dict keys") still in_progress. No gh-#638 commit on main yet. Claim holds at main tip. | stays (comment optional: fix branch exists, CI pending) |
| #635 | str-subclass dict key lookup misses (d.get(S(k)) → None) at main tip | Fix `c1797920` is NOT an ancestor of origin/main (verified `git merge-base --is-ancestor`); carried onto main only via empty commit `8fa4a937` ("carries the gh #635 dict-key fix c1797920 content") whose content status I did not independently diff. Claim may be stale on main but ancestry check says the labeled fix commit itself never landed. | comment (confirm whether 8fa4a937 actually carries c1797920's content before closing) |
| #629 | runtime class __dict__ face — mappingproxy type face + slot rows missing (gh #602 wall) | No contradicting landed commit found for the class-__dict__ face on main; T7 rich band landed (`8df946db`) but that is the render corpus, not the class-slot face. Claim stands uncontradicted. | stays |
| #628 | KeyError escapes except handler inside exec'd-fn dataclass signature walk; latches phantom __context__ | No landed fix found tagged #628; the #640-family exc work (`d2e9c768`) is branch-only. Claim stands uncontradicted. | stays |
| #627 | abc_acm_products + abc_anyio_task_status fence-wedge on linux (asyncio.run + Task path) | Partial progress landed: `e1478b17` (a4_bytearray face), `4ae0060e` (task-cancel throw delegation), `e612f915` (2 linux wedge probes gated behind linux-only skip, "tracked in #627"). The fence-wedge itself remains tracked and the probes are skip-gated, not fixed. Claim holds. | stays |
| #605 | T10 Django full-stack band (stretch tier) | Tier-planning issue; no landing expected. Nothing contradicts it. | stays |
| #604 | T9 PyNum numeric-precision band (stretch tier) | Tier-planning issue; unchanged. | stays |
| #602 | T7 rich byte-exact console render band | Band work landed (`8df946db` feat(t7) gh #602) but the band is stretch-tier and still open by design; #640 (its discovered exc leak) is unfixed on main. | stays |
| #601 | T6 pip offline wheel-install differential gate | Tier-planning issue; unchanged. | stays |
| #600 | T5 comfyui/torch gap-to-GREEN — **ACTIVE CAMPAIGN, DO NOT CLOSE** | R93 landed on main (e3a5778e: GC wedge named+fixed, A/B-proven); R94-priced walls named in the log (second declined impl population, +0x38/+0x40). #644/#645 are its priced sub-issues. Campaign live as of today (updatedAt 2026-12-28T22:45Z). | stays — DO NOT CLOSE (active campaign per owner ruling) |
| #599 | T4 fastapi gap-to-GREEN | No contradicting landed state found; campaign-tier issue. | stays |
| #598 | T3 hermes-agent gap-to-GREEN (byte-divergence label) | No contradicting landed state found; campaign-tier issue. | stays |
| #20 | Plan 05 Ecosystem umbrella (T3/T4/T5 reach + pricing) | Umbrella; its sub-walls (S2 pydantic.main, pydantic_core completeness) remain the live fronts of #598/#599/#600. | stays |

## Spot-checks requested by the mission

- **gh #650** — verified **CLOSED** (closedAt 2026-12-28T21:18:52Z). Fix `4221b237` confirmed ancestor of origin/main; closing comment claims 28/28 GREEN, pin 15/15 on merged main.
- **#574, #578, #579, #587** — all verified **CLOSED already** (not in the open list; closedAt 2026-12-22/23). No action. The "#578/#579 perf fronts" concern is moot: closed with landed levers (module-bytecode lane default-on since 5d891f9c per the #639 re-attribution log).

## CI section (newest COMPLETED failed run: 52387677916, main @ pre-32e9764a tip, 2026-12-28T21:18Z)

3 newer runs are `in_progress` (main @ 4ef82cba, main @ 32e9764a, fix/638) — outcomes unknown.

Failing jobs and first error bytes:

1. **`rust 1.95.0 (fmt / clippy-info / build / test)`** — exit 101.
   First error bytes: `test uneq_493_hash_agreement_pairs ... FAILED` →
   `panicked at crates/ap-run/tests/union_equality_differential.rs:44:5: ap-run-eval failed: ap-run-eval: cannot read /tmp/ap_uneq_49846_1798495932836522505.py: No such file or directory (os error 2)` (13 passed, 1 failed — missing-temp-file flake shape, not an assertion red).
2. **`fast lints (traceability + notices)`** — exit 1.
   First error bytes: `stdlib-provenance: STALE DECLARATION: deviated types.py matches neither upstream nor deviated_sha256 (b9d64c1a…) — re-declare` / `stdlib-provenance: FAIL (605 files, 165 deviated declared, 1 problem(s))`.
3. **`conformance pytest (ubuntu-latest)`** — exit 1 (2613 passed, 1 failed).
   First error bytes: `AssertionError: GIL-free scaling REGRESSION (release, sized leg): floor >=1.0x per the 2026-12-15 owner ruling (release gate, quiet window); got 0.65x (serial 2.741s / parallel 4.210s)` at `tests/t10_threading/test_t10_threading.py:667` — this is the #587-class quiet-window gate tripping on the shared runner (the exact phenomenon #587 was closed over).

## Honesty notes

- #646, #629, #628, #605, #604, #601, #599, #598, #20 verified only as "no contradicting landed evidence found in git history" — I did not run their probes.
- The #639 live test ran at local checkout e3a5778e (main 4 commits ahead); a run at exact origin/main was not executed, but 88835bc8 is the follow-up fix itself, so green is expected to hold.
- Nothing was posted to GitHub; all reads only.
