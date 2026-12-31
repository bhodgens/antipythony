# gh #465 leg: longgc — antipythony arm SIGSEGV (rc=139) on PyLong_Export(str)

## Classification
LIVE-BUG (engine/ap-ce crash, not a pin issue). Pin is fresh: the committed
`expected/longgc_cpython314_stdout.txt` (2d484faa, 2026-11-23) is BYTE-EXACT
against a live CPython 3.14.7 twin compile of `longgc.c`
(`.scratch/465/cpyrun/oracle_longgc.txt`, rc=0). The antipythony arm crashes.

## Minimal repro (built against tip 7333db03 debug bin)
`.scratch/465/minigc.c` — the same three seams; each crashes standalone:

- `PyLong_Export(PyUnicode)` → HANG (rc=124). Driver legs that hit it:
  `export_compact("x"/"not an int"/1.5)` — v5.py/v8.py hang; the battery
  log's rc=139 is the timeout-kill variant of the same wedge.
- `PySequence_DelItem(list, oob)` → SIGSEGV after `PySequence_DelItem(lst, 0)`
  succeeds (deloob rc=139; "before ok-del" printed, nothing after).
  t5r4w3 prefix-bisect: crash at `probe5()` = exactly this face.
- `PyDict`/`PyList` teardown after those failures → SystemError cascade
  (t5small: `_PyType_Lookup: object has no type dict`).

## Evidence
- Battery-final log: `longgc [FAIL(rc=139)]`, 0 stdout lines.
- Prefix bisect: fail first appears at the X1 block
  (`m.export_compact("not an int")` + `except TypeError` — the raise arm
  inside `PyLong_Export`'s `expect_int` path, crates/ap-ce/src/exports_long_gc.rs:201).
- The CPython arm proves the C source/driver contract is sound.

## Suspect seams
1. `exports_long_gc.rs PyLong_Export` non-int arm: `expect_int` →
   `type_name_of(h)` on a str handle, then `err_set("TypeError", ...)`:
   the hang (not crash) shape suggests the error-set path re-enters the
   int-parse or the driver's except-handler raise wedges the flow.
2. `PySequence_DelItem` oob error arm: raises IndexError with a stale/
   invalid receiver state → SIGSEGV (post #420 d02ac15e list-block route).

## Notes
Pin stays as-is (it is the oracle pin and remains correct). Leg stays
known-red until the engine fix lands; table reason updated from
"crash: driver rc=139" to "LIVE-BUG: PyLong_Export(str)/DelItem-oob wedge
(see .scratch/465/longgc-issue-draft.md)".
