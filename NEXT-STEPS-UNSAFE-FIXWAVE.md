# NEXT-STEPS — unsafe-soundness + bughunt fixwave session (2026-11-29/12-01)

State: the integration branch `fixwave-unsafe-soundness` IS merged into local
`main` (merge commit `74ad3955`). The README status is updated (`020978a1`).
Main has since advanced 15+ sibling T5 commits.

## LANDED (done)

- Unsafe-Rust soundness audit: 7 UNSOUND fixed; 23 staged Send/Sync markers
  retired to compiler-proven auto traits; AoT manifest walk alignment-proof.
- Bughunt opens: A2 A11 B2F1 C1 I5 G1 G3 G8 G10 G12 + wasm D9 / D10-D2 /
  dynamic-float repr / 3+-limb bigint print — all byte-exact vs CPython 3.14.7.
- generators.rs fiber-stack MemoryError: closed (already fixed).
- tier_seam_differential: GREEN (3/3).
- G12 de-flake: deterministic stale-free counter (`dba5f516`).
- README status refresh on main (`020978a1`).

## OPEN — regressions on main (filed)

1. **Issue #97 — ABC isinstance/issubclass ignores `_abc_registry`.**
   `issubclass(list, collections.abc.Sequence)` -> False (CPython True).
   Pinpoint: `Sequence.__subclasscheck__(list)` -> False; registry contains
   `list`; subhook is NotImplemented (correct). `ABCMeta.__subclasscheck__`
   is misresolved to a Rust stub that ignores the registry.
   Corpus: `s016_collections_abc_isinstance`, `s031_numbers_abc` fail
   (stdlib slice 47/49).
   Attribution: `main@020978a1` (pre-park) PASSES s016; merged main FAILS.
   Suspect site: the virtual-dunder dispatch arm in
   `crates/ap-run/src/interp.rs` rewritten by the park.
   Fix direction: make `ABCMeta.__subclasscheck__` run `_py_abc`'s registry
   scan (or replicate it), not a registry-blind stub.
2. **Issue #41 — errno -> OSError-subclass mapping.** Its suite
   `crates/ap-run/tests/gh41_errno_subclass_differential.rs` is RED on main
   (11 tests) — TDD state; the mapping is unimplemented. This makes
   `cargo test -p ap-run` red. (Comment added to #41.)

## ROOT CAUSE of both (for the record)

The 2026-11-29 merge required parking the main worktree's uncommitted
sibling WIP (`755863d0`, `68bed27a`) to free the tree. That worktree was
DIVERGENT (neither cleanly ahead nor behind HEAD), so parking it authored a
partial revert of landed code and introduced the RED gh41 suite.

Lesson: the `dcc53ba` "park the WIP" precedent parked work that was AHEAD of
HEAD; parking a divergent tree can author a partial revert. Prefer a stash or
merging in a clean window.

## PROCEDURAL REMAINING

- Issue **#53** — E1 root cause + fix live on sibling branch `plan/bh-e1`
  (`2a77d538`); not yet integrated.
- Prune merged branches (fully merged into `fixwave-unsafe-soundness`):
  `fix-bh-wasm fix-bh-I5-G7-G1 fix-bh-B2F1-C1 fix-bh-G3G8G10G12 fix-bh-wasm2`.
- Remove throwaway worktrees: `/tmp/ap-merge-try` (branch `trymerge`),
  `/tmp/ap-prepark` (detached `020978a1`).
- Re-attempt tier_seam in a quiet window if further cargo work lands.
