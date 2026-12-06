# Landing Readiness Assessment — fix-189 stack vs sibling staged set

Date: 2026-12-06 ~ (MST). Author: landing-readiness assessment subagent (read-only task;
no writes to main, no rebase, no checkout of main).

## Scope of this assessment

- **Stack side:** `fix-189` tip `0a8d5b53` (7 numpy walls + gh #201 bytes-pad + #202
  base64 + #203 eager exc registration, every merge gate-verified per the landing
  queue). Notice-recorded base for "since the notice": `3731094e`.
- **Sibling side:** the staged 63-file DOCSTR-revert index in the PRIMARY checkout
  (`/Users/caimlas/git/antipythony`, checked out at `keep-probes` HEAD `5f8bf9aa`,
  NOT at main). `git diff --cached --name-status` = 63 files.
- **main:** local `refs/heads/main` = `70cf218b`. NO worktree currently holds main
  (`git worktree list` shows the primary checkout on `keep-probes`, all other
  worktrees on fix branches) — main is landable by ref-move without disturbing any
  live checkout.

## Geometry (verified with git, not assumed)

| Fact | Value |
|---|---|
| merge-base(main `70cf218b`, fix-189 tip) | `0ffa4e99` |
| merge-base(keep-probes HEAD `5f8bf9aa`, fix-189 tip) | `4888e2af` (older!) |
| main is ancestor of fix-189 tip | **NO** (`merge-base --is-ancestor` rc=1) |
| keep-probes HEAD ancestor of fix-189 tip | NO |
| commits main→fix-189 / fix-189→main | 56 ahead / 14 behind (diverged) |
| merge-tree(fix-189 tip, main) | **CLEAN** (no conflicts, tree `9120b6ac`) |
| main-only delta since merge-base | 14 commits, 27 files, **0 files overlap** the stack's 167-file delta since that base |

⚠️ Key subtlety found during this audit: the staged index is anchored to the
PRIMARY CHECKOUT's HEAD (`5f8bf9aa`, keep-probes), not to main (`70cf218b`).
keep-probes sits at merge-base `4888e2af` with fix-189 and is 154 commits behind
main. Any "apply the staged set to main" plan must therefore be a 3-way operation
(base `5f8bf9aa` → theirs `70cf218b`), never a fast-forward of the index.

## Classification of the staged set (base = keep-probes HEAD `5f8bf9aa`)

32 of 63 staged files are ALSO changed on the fix-189 side since that base; 31 are
untouched by the stack. All 32 overlapping files were re-touched by the stack AFTER
the notice base `3731094e` (none are "resolved by pre-notice-only history") — so
under the task's taxonomy: **still-blocked: 32, resolved: 0, untouched-by-stack: 31**.

### A. Textually clean even where both sides changed (20 files)

3-way merge-file (base `5f8bf9aa`, ours=index, theirs=tip) = 0 conflicts. Both
sides changed these files, but in disjoint regions:

```
crates/ap-ce/src/exports_alias.rs          crates/ap-run/src/builtins.rs
crates/ap-ce/src/exports_dlopen.rs         crates/ap-run/src/builtins_modules.rs
crates/ap-ce/src/state.rs                  crates/ap-run/src/ce_bridge.rs
crates/ap-cli/src/main.rs                  crates/ap-run/src/classes.rs
crates/ap-cli/tests/common/mod.rs          crates/ap-run/src/gcsupport.rs
crates/ap-codegen-native/src/cfg.rs        crates/ap-run/src/generators.rs
crates/ap-codegen-native/src/osr.rs        crates/ap-run/src/iter.rs
crates/ap-codegen-native/src/runtime.rs    crates/ap-run/src/methods.rs
crates/ap-obj/src/int.rs                   crates/ap-run/src/scheduler.rs
crates/ap-obj/src/ops.rs                   crates/ap-run/tests/bughunt_surrogate_repr.rs
```

### B. Real same-region conflicts if the staged set merges WITH the stack (12 files)

```
crates/ap-bytecode/src/lower.rs          (3 hunks: #178-finally comment/shape edits)
crates/ap-ce/src/exports_pydantic.rs     (gh #105 CE-06 doc rewrite vs SAFETY-doc rewrite)
crates/ap-ce/src/exports_pyfunc.rs       (gh #106 CE-07 additions vs staged deletions)
crates/ap-ce/src/exports_typelayout.rs   (comment reindent vs staged edit)
crates/ap-ce/src/value_conv.rs           (gh #105 transient-payload comment vs weakref-tier comment)
crates/ap-codegen-native/src/aot.rs      (L2 iterator insts vs staged `_ => TempId(0)` line)
crates/ap-gc/src/gcmod.rs                (6 hunks: OBJ-M3 FlushingGuard RAII vs staged thread-local manual set/reset)
crates/ap-run/src/frame.rs               (2 hunks: stdout_unbuffered arm; recursion-limit lock→atomic conversion — SEMANTIC conflict class)
crates/ap-run/src/interp.rs              (1 hunk, 186L vs 26L: gh #99 __context__ rewrite vs T2-gate finding-2 region — SEMANTIC conflict class)
crates/ap-run/src/mbc.rs                 (13 hunks: the whole decode-errors= handler band the stack's fixwave merged vs the staged DOCSTR-era delete)
crates/ap-run/tests/common/mod.rs        (21L helper added by stack vs staged delete)
plans/robustness-ci/04-fuzz/FUZZ_SEEDS.txt (1 hunk, seeds append vs seeds edit)
```

Severity split inside B:
- **Trivial-comment/adjacent-line hunks** (resolvable in minutes):
  lower.rs, exports_typelayout.rs, exports_pydantic.rs, exports_pyfunc.rs,
  value_conv.rs, aot.rs, tests/common/mod.rs, FUZZ_SEEDS.txt.
- **Structural rewrites of the same block** (real reconciliation work, semantic
  risk): `gcmod.rs` (FlushingGuard RAII replaces exactly the pattern the staged
  side hand-rolls), `frame.rs` (Mutex→AtomicUsize recursion-limit + issue #179
  ceiling predicate vs staged `.lock().unwrap_or_else(into_inner)` variant),
  `interp.rs` (gh #99 finally-__context__ rewrite vs staged 186-line T2
  caught-exception-traceback region — same try/except handler block, opposite
  architectures), `mbc.rs` (the staged DOCSTR revert wants the pre-fixwave decoder;
  the stack merged the fixwave that restored errors= handlers — the notice itself
  flagged exactly this: "applying your staged set as-is would undo f86bc64d and
  83284d12 content").

### C. Delete/modify hazards (independent of the stack — block ANY landing of the staged set)

The staged set deletes 6 files; the stack side leaves them unchanged, so these are
not stack conflicts, but three of the deletions collide with ALREADY-LANDED main
content and with live untracked shadow files in the working tree:

- `crates/ap-codegen-wasm/tests/round2_fixwave_repro.rs` staged D, but the pin file
  exists untracked on disk AND f86bc64d landed the round-2 wasm content it pins —
  applying the deletion would strip a live regression pin.
- `crates/ap-cli/tests/t5_docstr_differential.rs` and
  `plans/antipythony/05-ecosystem-t2/NEXT-T5-DOCSTR.md` staged D, both ALSO present
  untracked on disk (delete/modify ambiguity for any merge driver).
- `tests/t17_closures/test_t17_closures.py` staged D — check owner intent; nothing
  in the notice documents this deletion.

## Could fix-189 land as a MERGE (not rebase) right now?

**Yes — trivially — because the staged set is not part of any commit.**

- `git merge-tree --write-tree 0a8d5b53 70cf218b` (the committed trees only):
  **zero conflicts**. The stack's 167-file delta since `0ffa4e99` and main's
  27-file delta since the same base share **0 files**. The committed-side merge is
  textually and (by file-disjointness) semantically clean.
- The 12-file conflict list in §B applies ONLY if/when the sibling's staged INDEX
  content is later committed and merged. Nothing in that index is reachable from
  any ref, so it cannot block the stack merge itself.
- The only way the staged set physically blocks a merge is mechanical: a merge
  performed IN the primary checkout would (a) refuse on the dirty index, and (b)
  risk sweeping the staged snapshot (the multi-agent-git-coordination skill's
  "sibling merge sweeps your STAGED snapshot" class). Solution: land the merge by
  ref-move or from a clean detached worktree — no write ever touches the primary
  checkout's index.

Semantic-conflict check for the committed merge: because main's 14 new commits
(P09 dict perf work) and the stack's delta touch disjoint file sets, there is no
"both sides changed the same region" case on the committed side. Residual risk is
the usual type-shape integration risk (the skill's "clean merge can still leave
the integration branch uncompilable") — the post-merge gate must be a fresh-tree
`cargo test --workspace`, not a reuse of either side's pre-merge green.

## Verdict

The 2026-12-02 notice's premise — "main cannot ff until your staged frame.rs/
interp.rs state is committed or dropped" — is TRUE for fast-forwarding main to the
fixwave tail, but is NO LONGER the binding constraint for the fix-189 STACK: the
stack has diverged far enough that the landing form is a merge of two committed
trees, and those trees merge clean with zero file overlap against main's new
commits. The staged 63-file set is a blocker to the SIBLING's own work landing,
not to the stack landing.

## Recommendation

**Land now via merge — from a clean worktree or by ref-move, never in the primary
checkout.** Specifically, in order:

1. Merge `fix-189` tip `0a8d5b53` into main (or move the ref after rehearsing the
   merge in a detached scratch worktree). It is a merge, not a rebase: the branch
   carries merge commits and 56 stacked commits; the owner's option A (contact the
   sibling session) is NOT required for this step.
2. Immediately after the merge, run the full gate on the merged tree in a fresh
   CARGO_TARGET_DIR (known stale-fingerprint gotcha): `cargo test --workspace` +
   pytest differential + `xtask notices --check`. Machine load policy applies (one
   heavy lane; CARGO_BUILD_JOBS=4).
3. Do NOT touch the sibling's staged index or worktree files in the primary
   checkout. After the merge lands, append an update to
   SIBLING-NOTICE-2026-12-02-docstr-index.md telling the sibling session that (a)
   the stack landed, (b) their staged set's real merge base is `5f8bf9aa`
   (keep-probes), NOT main — applying it against current main needs a 3-way
   rebase of the index, and (c) §B above lists the exact 12 files that will
   conflict, with the mbc.rs/gcmod.rs/frame.rs/interp.rs semantic-conflict warning:
   applying the staged DOCSTR revert as-is would undo landed fixwave content
   (f86bc64d, 83284d12) — the notice's own warning, still accurate.
4. The in-flight gh #204 leaf (fix-199 `041db677`, NOT yet in the stack tip —
   verified `merge-base --is-ancestor 041db677 0a8d5b53` fails) and the
   identity-packing leaf can follow as additional merges; #199's parent is on main's
   line (e03102a6), so it will merge independently of the staged set.

**Partial landing set: not needed.** There is no subset of the stack that must be
held back — the clean/staged conflict surface lives entirely in the sibling's
uncommitted index, which the stack merge does not consume.

**Waiting for the sibling: not required for the stack,** but IS required before the
sibling's staged DOCSTR revert itself can land (its 12 conflicting files need a
human/owner decision per the notice: commit-then-reconcile or drop-and-restage).

## Evidence commands (reproducible)

```sh
git -C ~/git/antipythony diff --cached --name-status   # 63 files
git merge-tree --write-tree 0a8d5b53 70cf218b          # clean tree 9120b6ac
git rev-list --count 70cf218b..0a8d5b53                # 56
git rev-list --count 0a8d5b53..70cf218b                # 14
comm -12 <(git diff --name-only 0ffa4e99..70cf218b|sort) \
         <(git diff --name-only 0ffa4e99...0a8d5b53|sort)  # empty
# per-file conflict count (12 files with >0):
git merge-file -p <(git show :FILE) <(git show 5f8bf9aa:FILE) <(git show 0a8d5b53:FILE)
```
