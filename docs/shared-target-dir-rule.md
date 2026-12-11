# Ops rule: shared-target-dir binaries are untrustworthy (gh #91)

Status: ACTIVE · Owner: fleet orchestrators · Guards: `scripts/check-target-bin.sh`

## Diagnosis (2026-12-10, gh #91)

Two independent causes were conflated under "shared target dir causes SIGBUS":

1. **The SIGBUS itself was a code bug, already fixed on main.** The deterministic
   `rc=138 mfm_alloc` heap corruption on the g10new/heaptype probes was the
   undersized Type-token mint block (write past `size_of::<CeObject>() + 64`,
   C-walk face writes `tp_flags@0xa8`). Fixed by the `21f1daac` → `6a4b90e4`
   (#328 tail-pad) → `7076e147` (#329 static cells) lineage. Re-verified live
   2026-12-10: the shared-dir debug binary runs `heaptype_probe.py` byte-exact
   (rc=0, `HT HT htmod / isinstance True / v 42 / v2 -7 / DONE`). The 2026-12-02
   full-workspace gate on the shared `target-0304c` (176 targets, no SIGBUS)
   matches. **A fresh-worktree build was never "less corrupt" — it was built
   from a newer tip that already contained the fix**, while the shared-dir
   binary predated it. That asymmetry, not object-file mixing, produced the
   "shared SIGBUS, fresh clean" pattern.

2. **The shared target dir IS operationally hazardous — for provenance, not
   corruption.** Verified live on `target-0304c` (2026-12-10): both the debug
   and release `antipythony` binaries' dep-info (`*.d`) name 662/662 source
   paths under `/private/tmp/fix-196get` — a **deleted sibling worktree**. The
   binary provably predates every source edit since that worktree died, yet
   cargo in any tree considers the dir fresh (fingerprints satisfied) and will
   NOT relink it. Related live state: `deps/` was swept while `incremental/`
   fingerprints remain, so freshness decisions across trees are unpredictable.
   The repo-local `target-0304c/` is an empty husk while `.cargo/config.toml`
   redirects to `/Volumes/tmp/target-0304c` — every hardcoded `target-0304c`
   fallback in test helpers resolves through a path that is not what it looks
   like. Plus the documented classes: host/container cross-writes (mac-built
   Mach-O dies `Exec format error` rc=126 in linux containers), and
   stash/restore mtime-rewinds satisfying fingerprints against stale objects.

## The rule

1. **One absolute `CARGO_TARGET_DIR` per worktree, never shared across
   concurrent builds or sessions.** Export it once per session; a sibling's
   env var leaking into your shell silently redirects your rebuilds (recorded
   2026-12-09, R28 ops trap).
2. **Before ANY gate, probe, or verdict trusts a target-dir binary, run
   `scripts/check-target-bin.sh <bin> [expected-source-root]`** (exit 0 =
   trustworthy; 1 = stale-root/foreign-tree; 2 = foreign-binary/missing/
   not-a-binary). Gate scripts should fail closed on non-zero.
3. **Never `cargo clean` or delete a shared dir in place** — its writer may be
   live (existing AGENTS.md rule, unchanged). Prove the product path through a
   fresh dir instead.
4. **A RED gate on a binary that fails the check is NOT code evidence.** Re-run
   the gate on a fresh-worktree build of the same commit; only that verdict
   attributes RED to code.
5. **The check is cheap (<1s, no cargo); run it in the fresh-dir gate protocol
   itself** so the "fresh" comparison arm can never itself consume a stale
   artifact.

## What was NOT found

No evidence of concurrent-write corruption inside a single target dir producing
bad binaries (cargo's own lock serializes builds; the 96 `incremental/*` dirs
show multiple source states coexist, but no mislinked artifact was produced by
that). If a future SIGBUS appears on a binary that PASSES
`check-target-bin.sh`, that is a real code/regression finding — treat it as
such, not as build-env.
