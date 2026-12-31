# it22tb REPORT — gh #658 it22 residual: module-bytecode traceback line attribution

Branch: `fix/it22-traceback-line` (worktree `/Volumes/tmp/apwt/it22tb`, base origin/main @ a99e91da2)
Binary: `/Volumes/tmp/aptarget/it22tb/release/antipythony` (rebuilt after the diagnostic cleanup; final probe sweep on the committed code)
Oracle: `/opt/homebrew/bin/python3.14` — 3.14.7
Date: 2026-12-29 (MST)

## Verdict

| Probe / suite | Before | After |
|---|---|---|
| probe-itertools | 23/24 (it22 RED on stderr bytes) | **24/24 GREEN (it22 flipped)** |
| probe-functools | 24/24 | **24/24** |
| probe-enum | 28/28 | **28/28** |
| probe-dataclasses | 27/28 | **27/28** (c23 address-only residual, unchanged) |
| gh650_enum_differential | 15/0 | **15/0** |
| gh655_dataclasses_differential | 20/20 | **20/20** |
| t5_npband_differential | 10/0 | **10/0** |
| t5_strdtype_differential | 11/0 | **11/0** (see flake note) |
| ap-bytecode/ap-run unit tests | green | **green (66 + 46)** |
| fmt / stdlib-provenance | clean / OK | **clean / OK (605 files, 165 deviated)** |

## Census — where the wrong line came from

The it22 probe case (`print(list(batched(...)))` at line 3 after an import at
line 1, uncaught) reported **line 2**; `APX_NO_MODULE_BC=1` (tree tier) reported
line 3. Census of the module-bytecode lane found **TWO stacked defects**, both
in `crates/ap-bytecode`, plus the priced caret-span gap in the renderer:

1. **`lower_module_body`'s per-statement rollback truncated the SPARSE LINE
   TABLE with the wrong key** (`lower.rs` `retain_before(line_mark)`).
   `line_mark` is the line table's ENTRY COUNT, but `LineTable::retain_before`
   treats its argument as an INSTR INDEX. Whenever a statement FAILED to lower
   (a try whose `except ... as e` bind has no module slot → per-statement
   ExecTree fallback — exactly the probe's try tail), the rollback deleted
   every sparse entry at `instr_idx >= count`, i.e. PREVIOUS statements' line
   anchors. Minimal repro (`repro105`-shape): `import` + `print(len(...))` +
   `print(int('zz'))` + try-with-bind tail → the sparse table lost the
   `(8, 3)` anchor of the line-3 statement; its instrs resolved to line 2
   through the dense map; the uncaught raise reported line 2. This ALSO
   explains why removing the try tail (no fallback statement) always looked
   correct.

2. **`LineTable::from_remapped` (peephole rebuild) lost line-CHANGE anchors**
   (`linetable.rs`). The sparse table records an entry only where the line
   CHANGES; rebuilding through `record` after the fusion remap re-seeded the
   dedup with wrong anchors (co-mapped slots carried the first leg's line),
   smearing statement lines across fused boundaries. Fixed with a two-pass
   rebuild: co-mapped slots take the LAST leg's line, then only line-change
   anchors are kept (the same entries plain emission would have recorded).

Fix 1 is the load-bearing one; fix 2 hardens the same invariant for fused
streams. Both are `ap-bytecode`-local — no runtime behavior outside the line
table changed.

3. **Caret span (renderer, `tb_caret.rs`)**: the it22 oracle underlines the
   call whose drain raised (`list(batched(...))`: `~` over `list`, `^` from
   its paren through the statement's final `)`), not the whole `print(...)`
   call the plain call-anchor arm banded. Added the drain-raise band family
   (`drain_raise_band`), gated on `ValueError` + `incomplete batch` (the only
   parked-raise producer today — extend the gate when future parked raisers
   land). Oracle-verified byte-exact on print-wrap, assign-wrap,
   nested-call (`print(len(list(batched(...))))`), and bare-statement shapes.

Also landed (`bytecode_interp.rs` ExecTree arm): per-ExecTree sync of the
frame's line cells to the tree statement's marker line (`ModuleTree::
prev_marker_line`) — the bc lane previously ran `touch_line` once at frame
entry, leaving the tree-walker attribution cells (exec_module's Err arm,
exec_try's W112 arm, Stmt::Raise `raise_line`) stale for fallback-routed
statements. Idempotent with the walker's own Stmt::Line arm.

## Files changed

- `crates/ap-bytecode/src/lower.rs` — rollback `retain_before(start)` for the line table (was the entry count)
- `crates/ap-bytecode/src/linetable.rs` — `from_remapped` two-pass change-anchor rebuild
- `crates/ap-bytecode/src/tests.rs` — regression tests: overwrite semantics, co-mapped last-leg, distinct slots, change-anchor anchoring
- `crates/ap-run/src/tb_caret.rs` — drain-raise caret band family
- `crates/ap-run/src/bytecode_interp.rs` — ExecTree marker-line cell sync

Probe files retargeted to the worktree binary for the runs, then REVERTED —
committed tree touches only the 5 files above.

## Honest caveats

- `t5_strdtype_differential` shows a pre-existing intermittent flake (failing
  test name varies per run; reproduced from the parent main worktree invoking
  the same target dir — same code both sides). Serialized re-runs went green
  (final pass 11/0). Matches the shared-flock spawn nondeterminism documented
  in the AGENTS playbook / itfix REPORT.
- The drain-raise caret band is gated on the batched-strict message text; a
  future parked raiser with a different message needs the gate widened (named
  in the code comment).
- `dataclasses` 27/28 unchanged: c23's diff is the `_MISSING_TYPE` repr
  address (oracle itself non-deterministic), untouched by this round.
