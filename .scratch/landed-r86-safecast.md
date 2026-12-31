# R86's SafeCast fix landed (2026-12-28, main @ 86ba43ca)

The second R86 leaf (deleg_81668f43, the SafeCast round - a different
leaf from the R87 census leaf, both dispatched as "R86") delivered the
casting-dict identity registration + the +0x70 wire face. Its commit
31a0b0f4 is now cherry-picked onto main as 86ba43ca (linear, fmt-clean,
push verified).

Verified first-hand on the landed tip: all-faces-ON + R86_CASTFN 6 runs
= 6 clean named-wall TypeErrors, 0 SafeCast garbage-pc crashes (was 3/3
deterministic pre-fix). The battery pins (r50/r59) also pass isolated.

The face: PyDict_SetItem registers the ORIGINAL item block unconditionally
when the receiver is the walk_slots casting dict + pydict_setitem_served
registers unconditionally - the wrap impl stops round-tripping through a
junk-slotted re-mint; lookups answer numpy's real block.

The R86 leaf also named the NEXT stop: `pc=0 (NULL fn slot) at
raw_array_assign_array+0x23c <- PyArray_AssignArray <- PyArray_FromArray
<- array_dot` - the +0x70-class window face, priced R87 in its report
(the per-family walk_slots children round, also dispatched as R87/R88 by
the other leaf).

Cleanup: fix/t5-r86 branch + worktree reclaimed. The fix/t5-r86 branch
had 3 commits (the merge + the census + the SafeCast fix); the census
commit's content (22d35fba) was already cherry-picked to main separately.
