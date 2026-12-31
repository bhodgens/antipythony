# Hermes session recovery - disk-full incident (2026-12-06/07)

Verified 2026-12-07. Sources: ~/.hermes/state.db async_delegations + messages,
~/.hermes/cache/delegation/live transcripts, git worktree tips.

## Recovered - completed work, delivery was cut off (results saved in this dir)

deleg_3fc4a875 (dispatched 2026-12-06 19:29, from session 20261205_171749_af0816
"Implement NEXT-TIER1-LOOPBODY.md with subagents") - 413 KB result, state=completed,
delivery_state=pending. 4 of 5 lanes DONE:
  - lane 0: gh #164 + #180 (try/except/else spans, wtf8 verify) -> branch fix/bc-bugs
    @ 2ac85358, worktree leaf-bc-bugs. VERIFIED in git.
  - lane 1: gh #187 raising-finally -> branch fix/187-finally @ 55cf723b, worktree
    leaf-187-finally. 20-test pin suite, ap-run 750/0. VERIFIED in git.
  - lane 2: gh #248 + #218 + #246 -> branch perf/faces-batch @ 51489e5a, worktree
    leaf-faces-batch. VERIFIED in git.
  - lane 3: gh #256 format(big,'x') 10.5ms -> 59us -> branch fix/256-hexradix @
    51782afb, worktree leaf-256-hexradix. VERIFIED in git.
  - lane 4: INTERRUPTED (API retry 15/17) - see task-4.log (600 KB transcript).

## Not recoverable as results - interrupted mid-run (transcripts only)

- deleg_d3908710 (WS59 V100 8-arm ladder): interrupted after 11831s. task-0.log.
- deleg_dd84d597 (gh #19 LoRA core+coda): interrupted at 91s model wait, 64 calls.
- deleg_51e090f4 (KVQ leaf 02b Volta kernels): interrupted at 65s model wait, 68 calls.
- deleg_9859bea7: owner session died before recording a terminal result.

Per skill pitfall 5: check each lane's git worktree before re-dispatching - partial
work may be structurally complete and green.

## Still open (ended_at IS NULL, resumable via `hermes --resume <id>`)

- 20261205_171749_af0816  Implement NEXT-TIER1-LOOPBODY.md with subagents
- 20261204_162444_fcf9fb  Implement kvq plan with subagents (qwen3.8-flash)
- 20261202_124046_abdecd  Review git worktrees for pruning
- 20261201_012141_dbc1df  antipythony T5 chain (origin of 4 running delegations)
- 20261206_224035_3a9216  orphan subagent (qwen3.8-flash)

Profiles borg/local/socrates/vanilla: no recent losses; their open sessions are old.

## Live transcripts intact

/Users/caimlas/.hermes/cache/delegation/live/deleg_3fc4a875/task-{0..4}.log
(599 KB task-4 transcript preserves the interrupted lane's full work history).
