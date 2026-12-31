# STDLEAF-OSPATH (gh #669) — fix/669-ospath leaf report

## Early status
- Worktree /Volumes/tmp/apwt/669osp branched fix/669-ospath from origin/main @ 1d2c04d59.
- KEY FINDING: the gh #669 posixpath fix ALREADY LANDED on origin/main in 98d0f3cc3
  ("expandvars + defpath join the VENDORED_WINS band", plus the vendored os.py
  _Environ live-env fallback + putenv/unsetenv sync widening). My branch is a
  verification-and-pin leaf on top of that landing: no new fix shape needed.
- Pin suite found in-tree: crates/ap-cli/tests/gh668_gh669_str_ospath_differential.rs
  — covers expandvars_forms (op06 RED-1), defpath_colon_separated (RED-2),
  posixpath_rest_of_face_unchanged (scoped-band guard), posixpath_ospath_identity.
  MISSING per my task contract: a pathlib green-pin. Adding one.
- Gates planned: fmt --check; pin suite; gh650 15/0; gh655 20/20; pathlib pin GREEN.


## FINAL (leaf complete)

### Finding that shaped the leaf
The gh #669 fix shape named in the task (posixpath-scoped VENDORED_WINS band:
expandvars + defpath) ALREADY LANDED on origin/main in commit 98d0f3cc3 —
including the second half needed to make expandvars live (vendored os.py
_Environ.__getitem__ live-process-env fallback, because the engine holds
multiple os faces and the augment exec's `import os` captured a stale env
snapshot) and the os_environ_faces() putenv/unsetenv sync widening. The
findings doc .scratch/stdlib-ospath-findings.md predates that landing.

### What this leaf did
1. Worktree /Volumes/tmp/apwt/669osp, branch fix/669-ospath off origin/main
   @ 1d2c04d59 (fetched first). CARGO_TARGET_DIR=/Volumes/tmp/aptarget/669osp.
2. Verified the landed fix on binaries built FROM THIS BRANCH:
   release antipythony 12:34 + debug ap-run-eval 12:36 (mtimes post-checkout,
   both profiles per the helper-profile trap). Fenced manual differential vs
   /opt/homebrew/bin/python3.14 (3.14.7), APX_CE_* scrubbed (env clean):
   expandvars /a$PXV/b -> '/a/tmp/b', ${PXV}/x -> '/tmp/x',
   $HOME/x == expanduser('~/')+'/x' True, defpath '/bin:/usr/bin' —
   byte-identical both sides, rc=0.
3. Pin audit: in-tree suite gh668_gh669_str_ospath_differential.rs already
   covered expandvars_forms, defpath_colon_separated,
   posixpath_rest_of_face_unchanged (scoped-band guard),
   posixpath_ospath_identity. MISSING: the pathlib green-pin the task
   contract required. ADDED pathlib_face_stays_green mirroring probe cases
   op07-op12 (construction, name/suffix/stem/parents, fs checks, glob over
   an isolated temp-cwd tree, read/write/resolve, exception texts),
   byte-exact vs oracle via the shared assert_differential harness.
4. Commit cd8e3452c on fix/669-ospath ONLY (fmt-clean, [unsafe-ok: none -
   test-only], pathspec-only single file). NOTHING to main.

### Gates (all on this branch's fresh binaries)
- gh668_gh669_str_ospath_differential: 17/17 (16 pre-existing + new
  pathlib pin) — includes all four gh #669 pins.
- gh650_enum_differential: 15/0. gh655_dataclasses_differential: 20/20.
- cargo fmt --all -- --check: clean. Zero signal exits (no FENCE-KILL).

### Residuals (priced, pre-existing, unchanged pre/post fix — per
stdlib-ospath-findings.md and ospath-followup.md)
- op01: zero-arg p.join() TypeError face (stdout byte 18).
- op03/op05: module-qualified AttributeError caret band — tb_caret
  attr_error_name parser only matches "' object has no attribute '";
  module wording "module 'posixpath' has no attribute" never bands
  (tb_caret.rs:1500-1508).
- Multi-os-face duplication root cause (importer seam leaf).
Probe total stays 9/12 GREEN with op06 flipped by the landed fix.

