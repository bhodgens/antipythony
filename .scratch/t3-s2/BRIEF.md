# Leaf brief: T3 S2 wall - ce-module __getattr__ mod_key fix (gh #598 first wall)

## Mission
Fix the S2 wall of the t3chat ladder: `from pydantic import BaseModel`
raises NameError: `pydantic_core.core_schema.__getattr__` is not defined
(functional_validators.py:527 class-base eval). Root-cause candidate already
instrumented (do NOT re-derive from scratch - verify it, then fix it).

## Measured baseline + root-cause candidate
- Baseline comment: https://github.com/bhodgens/antipythony/issues/598
  (2026-12-22). Full report: /Users/caimlas/git/antipythony/.scratch/t-recon/REPORT.md
- Candidate: apx_method_register (crates/ap-codegen-native/src/exports.rs:1722,
  mod_key read ~1743) does a RAW `(*h).payload.borrow()` on the module handle.
  For a mint_layout_module BLOCK the CeObject payload lives at
  +PYMODULE_HEAD_BYTES (48) - the raw deref misreads, the MethodRecord keys
  under mod_key="", find_method("pydantic_core.core_schema","__getattr__")
  misses, call_ce_module_fn returns None, NameError carries the full marker
  name as bare-name text (matches observed bytes exactly).
- Corroborating evidence: eager factory calls on the same module
  (bool_schema()) work - their rows register through module_create's md-walk
  (api.rs:246, correct mod_key). Only AddFunctions-registered rows fail.
- Your job: (1) confirm the misread with a targeted read/instrumentation,
  (2) fix mod_key derivation for pymodule-block handles (payload offset
  aware), (3) prove S2 advances.

## Environment (DISK-CRITICAL - read before building)
- /Volumes/tmp has ~6.2G free. A FRESH build lane needs 13-15G - FORBIDDEN.
- REUSE the warm target dir: CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t-recon
  (absolute; 1.7G of release artifacts already there, matches origin/main
  @ 1384fb86 + the binary sha f45ccaeb...). INCREMENTAL release builds only.
- Check `df -h /Volumes/tmp` BEFORE and AFTER every cargo invocation.
  If free space drops under 2G, STOP and report.
- RELEASE profile only (cargo build --release -p ap-cli --bin antipythony;
  cargo test --release for the suites you own). NO debug builds (size).
- Prebuilt binary: /Volumes/tmp/aptarget/t-recon/release/antipythony
  (sha256 f45ccaebcf51a13584c626badbb9d152826bb94ea62267144cbd966c4128e2c0).
  After your rebuild, verify the binary mtime changed before trusting probes.

## Gate evidence required
1. Repro pin: t3chat S2 line. Worktree: git -C /Users/caimlas/git/antipythony
   worktree add /Volumes/tmp/apwt/t3-s2 --detach origin/main. Run from there:
   env APX_EXT_DIR=t3chat/deps, fence-run.sh, `run t3chat/t3chat.py`.
   BEFORE fix: capture the failing bytes (NameError). AFTER fix: S2 must
   advance (BaseModel import OK) - capture new bytes.
2. Regression suites (release): cargo test --release -p ap-codegen-native
   (or the crate owning exports.rs), plus -p ap-cli --test
   stdlib_modules_differential (48 baseline). Zero new failures. If a suite
   cannot run in release within disk, say so explicitly in the report.
3. A minimal unit/regression pin for the mod_key path (AddFunctions on a
   pymodule-block module, then find_method) - new test file, RED-first if
   possible.
4. Differential vs /opt/homebrew/bin/python3.14 where applicable; print its
   version in logs.

## Discipline (binding)
- Skill: load software-development/antipythany first (skill_view); follow
  its execution discipline (fence every interpreter run:
  bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh;
  oracle by absolute path; CARGO_TARGET_DIR absolute).
- Worktree: /Volumes/tmp/apwt/t3-s2 (OWN worktree; commit NOTHING to main;
  commit your fix ON YOUR BRANCH in the worktree with explicit pathspec is
  ALLOWED - branch first: git switch -c fix/598-cemodkey).
- Do not touch: t3chat/deps* staging, the venv, sibling worktrees
  (/Volumes/tmp/apwt/* except your own), /Volumes/tmp/t4stage (another
  lane's assets).
- Write your report EARLY and APPEND as you go:
  /Users/caimlas/git/antipythony/.scratch/t3-s2/REPORT.md
- Budget: 90 min wall, ~150 tool calls (build ~3-5 min incremental).
