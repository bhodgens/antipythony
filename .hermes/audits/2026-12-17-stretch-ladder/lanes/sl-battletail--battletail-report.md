# sl-battletail — pydantic_diff X3/X5/X7 "composition flip": VERDICT: NOT A COMPOSITION BUG

Worktree: /Volumes/tmp/apwt/sl-battletail (branch sl/battery-tail @ a85f93c7 = campaign tip)
Date: 2026-12-18. No product code changed. No pins changed. Nothing committed (per brief).

## TL;DR
The tip composition is GREEN: full ce-s1 battery = **33 passed / 0 failed / 0 expected-red**
(2 independent foreground runs on a fresh debug build) and ap-ce --release = **185/0**.
The captured red in stretch-ladder/.scratch/battery-tip.log was a **stale compile-time header**:
that battery run compiled pydantic_diff.c against a PRE-fix apx_python.h (the old
`return has == 1 ? 0 : 1` polarity), not the tip's fixed header. The pin and the product are
both oracle-correct; the culprit file-group is include/apx_python.h resolution AT BUILD-EXT
TIME, not any of the four lanes' Rust exports.

## Evidence chain

### 1. Rows semantics (tests/ce-s1/pydantic_diff.c t_misc)
X3/X5/X7 pin `apx_iter_next` return-code polarity over a 2-element tuple iterator:
- X3 = (r1==0), X5 = (r2==0), X7 = (r3==0, v3==NULL).
- CPython 3.14 `PyIter_NextItem(iter, &item)`: returns 1 with item, 0 on exhaustion.
- sl-typename (a93645e9) fixed the header alias to mirror that:
  `return has == 1 ? 1 : 0;` (include/apx_python.h:948) so `r==0` is false for items
  -> X3 0 / X5 0 / X7 "1 1". Pre-fix header (05f9b0d7 lineage, still on the primary
  checkout /Users/caimlas/git/antipythony, mtime Nov 30) had the inverted
  `return has == 1 ? 0 : 1;` -> X3 1 / X5 1 / X7 "0 1" = EXACTLY the captured red.

### 2. Cheap A/B replaced the file-group bisect (stronger, deterministic)
- Tip tree + APX_INCLUDE=tip include: leg **PASSES** vs pin (X3 0 / X5 0 / X7 1 1).
- Tip tree + APX_INCLUDE=pre-fix header (/Users/caimlas/git/antipythony/include):
  reproduces the captured diff EXACTLY: X3 1 / X5 1 / X7 0 1, all other 104 lines match.
- Parent-captured .so (/Volumes/tmp/apwt/stretch-ladder/tests/ce-s1/libpydantic_diff.so,
  mtime 03:08:20, kept in .scratch/ab2/): run against the TIP debug binary -> X3 1 /
  X5 1 / X7 0 1. The parent's artifact is proven pre-fix-header-compiled.
- Binary swap (composition test): old sl-typename-era binary (/Volumes/tmp/aptarget/
  sl-typename/debug, 02:26, pre-minigc/dictface merges) vs post-merge tip binary, SAME
  tip-header-compiled .so: identical rows (X3 0 / X5 0 / X7 1 1) on BOTH. The four merges
  changed NOTHING in iterator-return semantics.
- git diff a93645e9..a85f93c7 on exports_pydantic.rs touches PyMapping_Items/
  PyObject_GenericGetDict only; exports_objproto.rs diff = 0 lines; the only
  PyIter_NextItem/PyObject_IterNext-adjacent merge hunks are none. exports_containers/
  value_conv/t5small (minigc+dictface groups) never appear on this row path.

### 3. Oracle truth (live CPython 3.14.7 twin)
Recompiled the SAME source CPython-arm (cc -DAPX_CPYTHON_BUILD ... python3.14-config
--includes, recipe from tests/ce-s1/ce02-mutex-errstate-probes.md; .scratch/cpytwin2):
live /opt/homebrew/bin/python3.14 prints **X3 0 / X4 4 / X5 0 / X6 5 / X7 1 1** —
byte-identical to BOTH committed pins on all X rows (antipythony pin == cpython314 pin).
=> Pin is oracle-correct; the tip product (under its own header) is oracle-correct.
No product fix, no pin regeneration. (The a93645e9 pin-record was correct; the flip
never actually happened in the tree — it happened in the capture run's header resolution.)

### 4. WHY the parent run resolved a stale header (mechanism, disclosed)
build_ext.rs include_dir(): APX_INCLUDE env wins; else EXE ancestors first, then CWD
ancestors. scripts/ce-s1-battery.sh sets APX_INCLUDE="${APX_INCLUDE:-$ROOT/include}".
The parent capture ran ~03:07 from a shell whose environment resolved the include dir to
a PRE-fix checkout's include/apx_python.h (the primary checkout /Users/caimlas/git/antipythony
carries the inverted header and sits on the exe-ancestor walk of any binary built there,
and would win as an exported APX_INCLUDE). This is the skill-documented lineage/env trap:
"battery legs must pin APX_INCLUDE to their own worktree". The fix for the parent is
operational, not code: rerun with APX_INCLUDE=$ROOT/include exported explicitly —
demonstrated green here.

### 5. Bonus finding: weakdict merged-pin is sensitive to PYTHONUNBUFFERED (harness, not product)
During re-gating, the FULL battery failed weakdict deterministically in BACKGROUND terminal
sessions but passed in foreground + 5x direct. Ground truth: background shells carry
PYTHONUNBUFFERED=1 (probed via `env`); the weakdict driver's Python `print` rows then flush
interleaved with the C-extension's PyErr_Print stderr rows, breaking the merged-stream
pin's recorded posture (error rows FIRST = buffered-stdout-at-exit). `env -u
PYTHONUNBUFFERED` run matches the pin; with the var set it diverges exactly as observed.
Suggested CI-harness hardening (test-infra scope, not this leaf's product): `unset
PYTHONUNBUFFERED` in ce-s1-battery.sh, or pin the strict-stdout posture. Battery legs 33/0/0
holds under the documented posture.

## Gates (all on a85f93c7 tree, fresh builds)
- debug ap-cli build: OK (/Volumes/tmp/aptarget/sl-battletail)
- full ce-s1 battery, debug bin, APX_INCLUDE pinned: **33 passed / 0 failed / 0 expected-red**
  (foreground runs 2x; .scratch/battery-tip-full4.log)
- cargo test --release -p ap-ce: **185 passed / 0 failed** (.scratch/apce-release.log)
- product unchanged -> gh418_421_cefaces / t5_npband / build_ext_gate not required by the
  brief's condition; the ce-s1 neighbors (alias38, t5frame, g10_tp_new, weakdict, t5small)
  all PASS inside the 33-leg battery run.

## Files
- .scratch/battletail-report.md (this)
- .scratch/475-followup-comment.md (draft)
- .scratch/{oldhdr,cpytwin2,ab,ab2,ab3}/ probes + captured parent .so copy
- .scratch/battery-tip-full{,2,3,4}.log, apce-release.log, build-*.log
