# Draft comment for gh #475 (pydantic_diff leg) — post four-lane merge status check

Re-gated at campaign tip a85f93c7 (all four battery-lane merges landed: sl-minigc
878006a2, sl-t5efh bf108e8e, sl-typename a93645e9, sl-dictface 4134d10f):

**pydantic_diff leg: PASSING, pin byte-exact. Full ce-s1 battery 33/0/0 (debug, fresh
build, CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-battletail). ap-ce --release 185/0.**

The X3/X5/X7 "flip" seen in .scratch/battery-tip.log was NOT a composition regression.
It is header-resolution drift at build-ext time: the capture run compiled
tests/ce-s1/pydantic_diff.c against a PRE-a93645e9 include/apx_python.h (the old inverted
`return has == 1 ? 0 : 1;` polarity in apx_iter_next_impl), which reproduces the captured
rows exactly (X3 1 / X5 1 / X7 0 1) — verified by A/B:

- tip header, tip binary -> X3 0 / X5 0 / X7 1 1 (== pin == live CPython 3.14.7 twin
  recompile of the same source; oracle-proven, all three rows).
- pre-fix header (/Users/caimlas/git/antipythony/include, mtime 2026-11-30, inverted
  polarity), same tip binary -> the exact captured diff, zero other row changes.
- the stale-captured .so itself, re-run under the tip binary -> still X3 1 / X5 1 /
  X7 0 1 (the .so bakes the header decision; binary swap proves the Rust side is inert
  for these rows: exports_objproto.rs and the PyIter_NextItem face are untouched by
  a93645e9..a85f93c7 — git diff is empty on the iterator faces).

Cause candidates for the capture: build_ext's include_dir() ladder
(APX_INCLUDE env > exe ancestors > cwd ancestors) resolved a stale checkout when the
battery ran with an inherited APX_INCLUDE or an antipythony binary whose ancestors hit
/Users/caimlas/git/antipythony/include first. Hardening (successor chore, harness-side):
scripts/ce-s1-battery.sh should hard-pin APX_INCLUDE="$ROOT/include" (export, no :-
fallback on an inherited value) so legs always compile against the worktree's own header.

Pins unchanged; product unchanged. a93645e9's rc-polarity fix + antipythony pin stand.
