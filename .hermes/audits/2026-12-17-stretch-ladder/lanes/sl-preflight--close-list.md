# Stretch-ladder-202612 — open sub-issue close-readiness (pre-flight, 2026-12-17)

Epic gh #20, 25 sub-issues, 22 still OPEN (closed on GitHub already: #437 #442 #443).
Campaign tip: 82e1e7a2 (= stretch-ladder-202612 local). origin/main = ce85c1ef = merge-base (zero drift).

| Issue | Landed commit (branch) | Evidence comment | Readiness |
|---|---|---|---|
| #438 pydantic_core shim | c271a214 → f3650073 (stages 2-3); 2ee57fb9 (stage0/shim) | YES 13:46Z "Stages 2-3 landed…f3650073" | READY — close at main-merge |
| #439 buffer slices | 699b6993→1ab88652 (A); c7f917dc→af1e972d (B+C) | YES 17:20Z "Slices B+C LANDED" | READY — close at main-merge (residuals moved to #460/#461) |
| #440 add --pure | dab15f07 → c0e3d4dc | YES 09:36Z "Landed…close #440 at main-merge" | READY — close at main-merge |
| #441 traceback lifecycle | f98e4a6f → 849ce00b | YES 10:53Z | READY — close at main-merge (residuals → #451) |
| #444 PyInit multiphase | 9a66bce9 → 710c06fe | YES 15:00Z | READY — close at main-merge |
| #445 __dict__ rebind | 7b48878a → 95415aa7 | YES 11:54Z | READY — close at main-merge |
| #446 httpx url repr | fec86792 → 3736516c | YES 15:18Z "FIXED + landed" | READY — close at main-merge |
| #447 W7 off-by-one | 637db39b → 29d2c2b9 | YES 13:47Z (follow-up; fix merge = 29d2c2b9) | READY — close at main-merge |
| #448 numpy band | a640fc0c → 1be28928 | YES 13:34Z | READY — close at main-merge |
| #449 inspect.getargs | fec86792 → 3736516c | YES 15:18Z | READY — close at main-merge |
| #450 set \|= rebind | bb0262bb → 644c97b0 | YES 11:19Z | READY — close at main-merge |
| #451 bc-tier tb propagation | NONE (no merge commit mentions #451) | NO COMMENTS | BLOCKED — successor filed only; lane sl/sl-451 has UNCOMMITTED WIP (bytecode_interp.rs, classes.rs, interp.rs), branch 0-ahead |
| #454 ce kwargs forwarding | 934784f9 → 82e1e7a2 (tip) | YES 20:30Z "RESTORED + landed" | READY — close at main-merge |
| #455 PyErr_SetObject remint | NONE | NO COMMENTS | BLOCKED — filed as finding from leaf-04 probes; no fix commit, no evidence |
| #456 PEP 585 aliases | e9d843b2 → e8ac1e3b (+5e8c51d2 follow) | YES 15:53Z | READY — close at main-merge |
| #457 tuple(dict_view) | e9d843b2 → e8ac1e3b | YES 15:53Z | READY — close at main-merge |
| #458 NameError .name | 6499b59b → 94f9635b | YES 16:51Z | READY — close at main-merge |
| #459 fwd-ref/Unpack | c9f19149 → 5e8c51d2 | YES 18:14Z | READY — close at main-merge |
| #460 memoryview() slots | NONE | NO COMMENTS | BLOCKED — lane sl/sl-460 has UNCOMMITTED WIP (exports_buffer.rs, buffers.rs), branch 0-ahead |
| #461 weakdict divergences | NONE (triage only: 5 rows = product regressions) | YES 17:50Z (disposition, not fix) | BLOCKED — triage landed via sl/triage merge into af1e972d?; FIX not landed; rows 1-2 root-cause = #462 band |
| #462 PyErr_PrintEx swallow | NONE | NO COMMENTS | BLOCKED — lane sl/regr-462 has UNCOMMITTED WIP (8 files incl exports_pydantic.rs, builtins.rs); branch 0-ahead of tip's ancestor af1e972d |
| #463 stdlib-shadow fwd-ref | NONE | NO COMMENTS | BLOCKED — lane sl/sl-463 has UNCOMMITTED WIP (builtins.rs, interp.rs, edited 13:02 today); branch 0-ahead |

## Summary
- 16/22 ready to close at main-merge (all have landed merge commits + evidence comments).
- 6 blocked: #451 #460 #463 #462 have live-but-UNCOMMITTED lane WIP (4 lanes dirty, all branches 0-ahead → work exists only in the worktrees); #455 and #461's fix have no WIP lane at all (#461 triage done, fix depends on #462).
- ⚠️ The 4 dirty lanes (sl-451, sl-460, sl-463, sl-regr) hold the ONLY copy of that work — none staged (gh #247 rule satisfied), so nothing will be swept by a merge, but they can be lost by a worktree prune. Do not prune those worktrees before the fix waves land.
