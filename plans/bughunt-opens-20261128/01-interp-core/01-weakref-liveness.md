# 01-weakref-liveness — leaf (C1)

## DISPATCH INSTRUCTION

Any agent: implement the tasks below in the isolation worktree
`.hermes/worktrees/bughunt-opens`. Do NOT commit. Do NOT run git add.

## Meta

- Branch: see parent orchestrator (this leaf's directory)
- Worktree: .hermes/worktrees/bughunt-opens
- Reference CPython: /opt/homebrew/bin/python3.14 (3.14.7)
- Finding source: .hermes/audits/2026-11-27-fixwave-incident.md
Write code, run tests, report results. You own the cargo lane
(CARGO_BUILD_JOBS=4).

Parent: plans/bughunt-opens-20261128/01-interp-core/orchestrator.md
Finding: C1 — weakref to a collected object returns an unrelated live
object when the allocator reuses the address (50/50 false hits vs CPython 0).
Files you own: crates/ap-gc/src/gcmod.rs, crates/ap-run/src/gcsupport.rs,
crates/ap-run/tests/bughunt_gcfix.rs (extend the ignored c1 pin — flip it
to a real assert once fixed).

## Root cause (verified 2026-11-27)

- gcmod.rs `weakref_alive(target_addr)`: returns true whenever the registry
  contains the address. After collection + address reuse, this answers for
  the NEW object.
- The WeakState entries (weak_state()) carry a per-entry `dead` flag, but
  sweep_weakrefs_post_pass only marks entries whose target is in the
  current pass's garbage set. A target freed by REFCOUNT (no cycle) is
  never in any sweep set, so its entry never flips dead and the stale
  registry entry survives.
- Two prior attempts that did NOT work (do not repeat):
  1. Gating weakref_alive on entry.dead — probe stayed 50/50 because dead
     is never set for refcount-freed targets.
  2. Same gate inside weakref_call — identical reason.

## Goal

Fix finding C1 — weakref to a collected object returns an unrelated live

## Tasks

1. Add to ap-gc a liveness API the sweep and weakref reads share. Required
   semantics: a weakref entry is DEAD when (a) entry.dead is set, OR (b)
   the registry no longer holds an entry for target_addr, OR (c) the
   registry entry for target_addr exists but its strong count equals the
   registry's own clone count (no external holder). For (c) you may need
   strong_count_of / Arc::strong_count on the stored Value — read
   gcmod.rs's existing helpers first.
2. Wire weakref_alive (or replace its call sites in gcsupport.rs
   weakref_call/token_alive/weakmethod_call) with the new semantics.
3. Flip the ignored pin in bughunt_gcfix.rs (c1_weakref_dead_stays_none_
   after_addr_reuse) from #[ignore] to a real assertion:
   repro = for 200 iters: o=Obj(); r=ref(o); del o; gc.collect();
   assert r() is None. Then a second loop asserting the ref never returns
   a successor object.
4. Prove RED/GREEN: revert your fix, run the pin (must FAIL), restore, run
   (must PASS). Record both outputs.
5. Regression gates: cargo test -p ap-gc (36 tests), bughunt_gcfix,
   bughunt_gcfix_slice, gc_differential, and the C1 probe battery script
   at ~/.git/worktrees/bughunt-verify/recheck1.py (C1 row must flip SAME;
   no other row may change).

## Interface contract

ap-run consumes only `ap_gc::weakref_alive(addr)` today. If you add a new
function, keep weakref_alive's signature stable or update all three
gcsupport call sites in the same change — no stale middle state.

## Self-Verification Checklist

- [ ] Pin flipped to real assert, RED/GREEN proven
- [ ] cargo test -p ap-gc: 36+ tests green
- [ ] gc_differential 2/0
- [ ] recheck1.py: C1 SAME, other rows untouched
- [ ] No debug eprintln left
- [ ] Report: file:line changes, pin name, RED/GREEN evidence

## Review checklist (orchestrator)

- [ ] Liveness rule covers the refcount-freed case (the actual root cause)
- [ ] No regression in sweep path for cycle garbage
- [ ] WeakEntry invariant (index agrees with linear scan) still holds
- [ ] Differential pins byte-exact vs CPython 3.14.7
