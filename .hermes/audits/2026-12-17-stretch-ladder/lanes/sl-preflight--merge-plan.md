# Stretch-ladder-202612 → main — merge-order recommendation (pre-flight 2026-12-17)

## Drift census (verified after `git fetch origin --prune`)
- origin/main = ce85c1ef = merge-base(origin/main, stretch-ladder-202612).
- stretch-ladder-202612..origin/main = **0 commits** (main has NOT moved; the campaign
  merged main in earlier, and origin/stretch-ladder-202612 does not exist — branch is
  local-only).
- origin/main..stretch-ladder-202612 = **60 commits**, 107 files changed.
- Conflict candidates (files changed on BOTH sides): **NONE** — merge is a strict
  fast-forward of origin/main.
- Hot campaign-side files for context only: crates/ap-run/src/{interp,builtins,
  bytecode_interp,importer}.rs, ap-ce exports — no concurrent main-side edits.
- Note: LOCAL `main` ref is stale (2928cb6e, 16 behind origin/main; it is an ancestor
  of the campaign branch). Do not merge against local `main`; use origin/main.

## Gate snapshot on tip 82e1e7a2 (read-only, no builds; load 9-11, 5 lanes live)
| Gate | Result | Detail |
|---|---|---|
| gh #247 sibling-staged | PASS | main repo 0 staged (on fix/91-sharedtarget); all 23 sl-* worktrees: 0 staged |
| scripts/unsafe_report.sh --diff | PASS | "no changed .rs files to check" (clean worktree) |
| corpus-traceability pytest | PASS | 736 passed, 1 skipped, 0.74s |
| cargo fmt --all --check | **FAIL** | 4 diffs in crates/ap-run/src/interp.rs + methods.rs (confirmed under pinned 1.94.0 rustfmt) → CI fast-lints/rust job would go RED |
| unsafe-ratchet drift (baseline vs HEAD) | **FAIL** | docs/unsafe-baseline.txt total 872 vs HEAD 899 (ap-ce +25, ap-codegen-native +1, ap-run +1 total-col) — the "#448 ratchet baseline re-recorded by CI drift job" note was aspirational; baseline was NOT re-recorded → CI RED |
| xtask notices --check / stdlib-provenance --check | SKIPPED | `cargo run -p xtask` = a build; /Volumes/tmp 93% + 5 lanes live. Cheap proxy VERIFIED: `git diff --name-only origin/main..stretch-ladder-202612 | grep -E 'vendored_stdlib|THIRD_PARTY|NOTICES'` → none touched, so both drift gates are low-risk at this merge |

## Recommended merge sequence — DIRECT MERGE, after one 2-line green-up commit
Zero drift ⇒ no rebase batch, no per-leaf replay needed. A PR is still the right
delivery vehicle ONLY for CI coverage of the two gates that failed locally (fmt +
ratchet will be red on GitHub Actions exactly as here, so fix first).

1. **Green-up commit on the branch** (owner-approved, trivial):
   `cargo fmt --all` (touches interp.rs/methods.rs) +
   `scripts/unsafe_report.sh > docs/unsafe-baseline.txt` (regenerate ratchet baseline
   in the same commit, per issue #18 rule). Commit message: `chore(stretch-ladder):
   fmt + re-record unsafe ratchet baseline pre-merge`.
2. **Push branch + open PR** stretch-ladder-202612 → main (branch is currently
   local-only — a force-push-safe first push of `refs/heads/stretch-ladder-202612`),
   let `fast lints` + `rust 1.94.0` jobs run full (they cover notices/stdlib-provenance
   xtask gates we skipped for disk/load reasons).
3. **On CI green: merge origin/main ← branch** (fast-forward or --no-ff merge commit;
   --no-ff keeps the campaign lineage visible for the 60 commits).
4. **Close the 16 READY issues** from close-list.md with a closing comment referencing
   the merge SHA (all already carry landed/evidence comments).
5. **Keep OPEN**: #451 #455 #460 #461 #462 #463 — successors of the ladder; #451/460/
   462/463 have uncommitted WIP in their lanes. Do NOT `git worktree prune` sl-451,
   sl-460, sl-463, sl-regr until those waves land (the dirty trees are the only copy).

### Why NOT the alternatives
- Per-leaf rebase batch: pointless — 0 behind, tree already linear-mergeable.
- Merge without PR: skips the only full-run coverage of notices/stdlib-provenance +
  clippy gates; the two known-red gates (fmt, ratchet) make a no-PR CI auto-red anyway.
