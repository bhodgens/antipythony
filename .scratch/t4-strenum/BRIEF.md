# Leaf brief: str/Enum synthesized-base identity fix (shared wall of gh #598 T3 + gh #599 T4)

## Mission
Fix `class B(str, Enum)` creation: both reopened ecosystem targets converge
on this one engine bug. T4's fastapi ladder dies at
pydantic/types.py:1949 `class PaymentCardBrand(str, Enum)` (TypeError:
decoding to str: need a bytes-like object); T3's t3chat ladder now dies at
the same shape. Fix it, prove both ladders advance.

## Root cause (localized by the T4 staging leaf - verify, then fix)
- Repro (4 lines): /Volumes/tmp/t4stage/str_enum_probe.py
  `from enum import Enum; class B(str, Enum): A = "a"; print("ok", B.A, B.A.value)`
  CPython 3.14.7 prints `ok B.A a`; antipythony raises the TypeError.
- Localization (spy-patched enum._proto_member.__set_name__): the engine's
  W110 synthesized-builtin-base route MINTS A NEW str face instead of
  reusing the builtin type object: `B.__bases__[0] is str` -> False
  (CPython: True); `enum._member_type_ is str` -> False. So enum.py
  `_find_new_` takes its W110 substitution arm and resolves `_new_member_`
  to the CALLABLE `builtins.str` instead of the `str.__new__` builtin
  method; member creation then calls 2-arg `str(cls, value)`, which hits
  builtin_str's decode-face TypeError (builtins.rs:1347, the gh #537 face).
- Fix shape (from the leaf's pricing): preserve native-base identity in the
  synthesized-base route (reuse the builtin type object so identity checks
  hold) and/or resolve `_find_new_`'s W110 arm to `str.__new__`. Prefer the
  identity-preserving fix; add the W110-arm resolution only if needed.
- Read /Volumes/tmp/t4stage/REPORT.md (T4 staging report) for the full
  trace; assets: spy3.py/spy4.py (localization probes), apt.pure-s2 (engine
  S2b GREEN tail), cpython.staged.out (CPython reference bytes).

## Environment (DISK-CRITICAL)
- /Volumes/tmp ~6G free. NO fresh target dirs, NO debug builds.
- REUSE CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t-recon (absolute; warm
  release artifacts; NOTE a sibling leaf's incremental builds moved it past
  1384fb86 - trust mtimes, and if the incremental state looks inconsistent
  run `cargo clean -p <crate>` for the crate you touched, never the whole dir).
- RELEASE only. Check df before/after every cargo call; stop under 2G free.
- Worktree: git -C /Users/caimlas/git/antipythony worktree add
  /Volumes/tmp/apwt/t4-strenum --detach origin/main (fetch first - main
  moves often; tip >= 09874d70). Branch: git switch -c fix/599-strenum.

## Gate evidence required
1. The 4-line repro byte-identical vs /opt/homebrew/bin/python3.14 (3.14.7;
   absolute path, print version in logs) - print your gate line.
2. RED-first regression pin: a new differential test file pinning
   `class B(str, Enum): A = "a"` (+ at least one int-based Enum control
   case that must keep passing: `class C(Enum): N = one`) wired to run both
   arms; RED at pre-fix tip if you can demonstrate it, else RED-by-inspection
   with the pre-fix failure bytes from the repro run.
3. T4 ladder advance: re-run the reconstructed ladder with the T4 staging
   assets (env recipe in /Volumes/tmp/t4stage/REPORT.md; ANTIPTYHONY_PATH,
   APX_EXT_DIR optional shim route, APX_GC_THRESHOLD=100000000; fence every
   run: bash ~/.hermes/skills/software-development/antipythany/scripts/
   fence-run.sh). Expected: S3 PaymentCardBrand passes; capture the NEW
   stopping point (or full GREEN + byte-compare vs CPython arm).
4. t3chat ladder advance (same class of proof): env APX_EXT_DIR=t3chat/deps,
   `run t3chat/t3chat.py` from your worktree root; capture the new stop.
5. Owned suites (release): cargo test --release -p ap-run (or the crate(s)
   your fix touches) + ap-cli --test stdlib_modules_differential (60/60
   baseline). Zero new failures. Note: ce_t5r4_w2_units::
   w2_minted_handles_never_classify_foreign is a PRE-EXISTING flake
   (fails at baseline too) - not yours.
6. Sweep the bug class: grep the synthesized-builtin-base route for the same
   mint-new-face-instead-of-reuse pattern with OTHER builtin bases
   (int, bytes, dict, tuple) - pin or probe at least one sibling base; if a
   sibling base is broken the same way, fix it in the same commit or file
   the exact follow-up issue body in your report.

## Discipline (binding)
- Skill: software-development/antipythany (skill_view first; follow its
  execution discipline - fence runs, absolute oracle path, absolute
  CARGO_TARGET_DIR, mtime checks before trusting probes).
- Commit your fix ON YOUR BRANCH fix/599-strenum (explicit pathspec);
  commit NOTHING to main. The orchestrator merges.
- Do not touch: the venv, /Volumes/tmp/t4stage (READ-ONLY for you - the
  staging assets), sibling worktrees, t3chat/deps* staging.
- Write your report EARLY and APPEND:
  /Users/caimlas/git/antipythony/.scratch/t4-strenum/REPORT.md
- Budget: 90 min wall, ~150 tool calls.
