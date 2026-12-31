# Leaf brief: T7 rich - recon + fix the 4 remaining walls (gh #602)

## Mission
The T7 rich render gate stands at 12/16 byte-identical (the tuple-unpack
fix 49528345 flipped 9). The remaining 4 walls are narrow. Root-cause and
fix as many as reach GREEN, in priority order.

## The 4 walls (each with its case + bytes preserved under /Volumes/tmp/t7rich/, READ-ONLY)
1. **10_syntax_pygments**: pygments lexer class stored as an attribute
   loses its callable face - `type object 'type' has no attribute
   '__call__'` at rich/syntax.py:495. Face: a class VALUE stored as an
   instance attribute must stay callable (class-protocol consult on
   attr-retrieved types).
2. **14_progress_fixed_ticks**: `No module named mmap`
   (rich/progress.py:12). Stdlib surface gap: mmap module face.
3. **15_traceback_fixed**: traceback render shape - overlaps the gh #538
   caret band (PR #560 landed lane 2). Diagnose whether this is the same
   band or a rich-specific shape; if the gh #538 band, document the
   overlap and SKIP (do not re-fix).
4. **11_pretty_dataclass**: pretty.pprint of a dataclass truncates
   mid-line, rc=0, post-fix (a separate pretty-repr face; the silent-drop
   part was the old tuple-unpack wall, now fixed). Repro and fix the
   truncation.

## Ground truth
- Gate corpus + reference bytes: /Volumes/tmp/t7rich/cases/ +
  /Volumes/tmp/t7rich/out/{py,apt}/ (READ-ONLY). Console pin:
  Console(width=80, force_terminal=False, legacy_windows=False,
  _environ={}). rich 14.3.3 from /Users/caimlas/.venv/lib/python3.14/
  site-packages on both arms.
- Binary: main checkout /Users/caimlas/git/antipythony/target-r20/release/
  antipythony (fresh tip build, mtime-verify; NO cargo builds in the main
  tree - if you need to test a fix, build in YOUR worktree).
- Oracle: /opt/homebrew/bin/python3.14 (3.14.7), absolute path.

## Discipline
- Load skill software-development/antipythany first (skill_view). Fence
  every antipythony run (bash ~/.hermes/skills/software-development/
  antipythany/scripts/fence-run.sh).
- Own worktree: git -C /Users/caimlas/git/antipythony worktree add
  /Volumes/tmp/apwt/t7walls --detach origin/main (fetch first; tip >=
  363d5fdb). CARGO_TARGET_DIR=/Volumes/tmp/aptarget/t7walls (absolute;
  disk 100G free). RELEASE only. Branch fix/602-rich-walls; commit on
  YOUR branch only, fmt-clean; nothing to main.
- Per-wall deliverable: root cause + fix + RED-first pin (extend the
  rich differential test style) + the rich case re-run byte-identical.
  Suite gates: stdlib_modules_differential 60/60 + ap-run full release
  green (or explicitly scoped failures).
- Report EARLY+APPEND: /Users/caimlas/git/antipythony/.scratch/t7walls/REPORT.md
- Budget: 2h wall. Land what is solid; a wall priced-not-fixed with exact
  bytes is a valid deliverable.
