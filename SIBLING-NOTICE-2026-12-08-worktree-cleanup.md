# SIBLING NOTICE — 2026-12-08 (worktree/branch cleanup + landing status)

To the sibling session(s) sharing this repo.

## What landed on main (2026-12-07/08, origin/main @ 96c99701+)
- Stdlib wave: gh #230 shutil (vendored wholesale), #232 tempfile (vendored + wholesale-augment
  namespace-share + io.open opener= + SpooledTemporaryFile detach), #226 locale (full native face),
  #228 platform (vendored pristine + 4 engine fixes: NamedTuple-kind dispatch, descriptor protocol,
  TextIOWrapper fd-inherit, ctor fd-transfer deadlock), #236 codeop (vendored + tri-state seam),
  #233 operator verified-closed, gh #206 random (distributions/state/SystemRandom).
- _random C-module face (unblocks vendored random.py exec truncation) + gh-randommod marker
  routing (functools.update_wrapper getattr repro fixed).
- os.supports_* rewritten as per-face frozensets (set<=frozenset subset tests in vendored
  shutil/tempfile were dying on the old Lists).
- Wholesale-augment list repaired: tempfile/shutil/random/platform all wholesale; tempfile
  removed from early-serve (it flows through wholesale augment now).

## Branches we believe you own — NOT merged/deleted by us
- perf/faces-batch (51489e5a): carries _contextvars fix + dir() faces. gh #228's platform work
  interacted with your dir() approach (we used full oracle surfaces; yours used a filtered
  projection). When you land it, expect conflicts in the dir() tables — ours supersede (they
  cover dunder+full-surface; yours filtered).
- fix/187-finally (55cf723b): issue187 tree-raising-finally pins (+477).
- fix/bc-bugs (2ac85358): gh180/gh164 bytecode pins (+459).
These three are UNABSORBED (not on main). Their worktrees live in .git/worktrees/leaf-* and
are yours to merge or delete.

## Worktree cleanup we did (cargo clean, no work loss)
Cleaned target/ dirs (70GB) from 10 COMPLETED+ABSORBED worktrees: fix-216-218, fix-208, fix-236,
fix-238, leaf-187-finally, leaf-faces-batch, leaf-bc-bugs, fix-t5-r13, fix-t5-r16, fix-t5-r18.
Their branches are intact; only build artifacts removed. If you need a rebuild, check out the
branch — the code is in git.

## Standing invitations
- gh #247 (landing): main is now the stdlib-wave tip (96c99701+). The old "fix-189 stack" is
  fully absorbed into main except: (a) gh #208 hashlib faces + gh #234 missing operator faces
  (branch fix-208, being landed), (b) R22 numpy face (in fix-t5-r20 stash), (c) your 3 branches
  above.
- gh #267: consolidated benchmark + chart regen (owner directive — do not run concurrent heavy
  benches; coordinate via load check).
