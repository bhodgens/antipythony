# gh #476 — draft fix comment (lane sl-t5efh, worktree /Volumes/tmp/apwt/sl-t5efh @ 05f9b0d7 + uncommitted fix)

## Restored
`PyLong_FromString` re-exported from `crates/ap-ce/src/exports.rs`,
verbatim-in-shape from its 87692c68 original (same insertion point beside
`PyLong_FromLongLong`; CPython contract: str/bytes int-repr parse incl.
underscores + base prefixes via `Int::parse_base`, base-0 prefix dialect,
`pend` out-slot write, NULL arg -> ValueError "PyLong_FromString: NULL
string", parse failure -> NULL + ValueError "invalid literal for int() with
base {base}").

## Exact loss point (pinned this lane)
Added by **87692c68** ("t5 efh differential"), dropped by merge
**3b995349cbd928dcf18ecd2881f22178c45fad31** ("merge(main): resolve
bughunt-opens x main (T5 wave-p) conflicts") — the merge's conflict
resolution took main's exports.rs region, silently deleting the 87692c68
addition. Header decl (`include/apx_python.h:133`) and the t5efh.c usage
survived, so the leg now fails at extension import, exactly as triaged.
Fourth landed-then-lost regression of the fa6093c7-era revert churn (cf.
#454 e4914d55, #462 9ab9673c, #476).

## Sibling sweep (report-only, per task)
Every revert/WIP-era commit in `87692c68..HEAD -- crates/ap-ce` had its full
`#[no_mangle]` ap-ce export set diffed against tip (05f9b0d7, 512 exports).
**No sibling losses found** — PyLong_FromString was the only window-era
export missing at tip. False positives checked: `PyErr_WarnExplicit` is live
at tip in `exports_t5r4.rs` (restored by e00c6f8d; naive grep clipped it).
Note: d8cf0e5b already swept the 755863d0 wipe-line losses; the 3b995349
merge loss landed AFTER that restore pass, which is why it survived audits.
Full table: `.scratch/t5efh/sibling-losses.md`.

## Battery wiring
- `t5efh` leg row already exists in scripts/ce-s1-battery.sh LEGS
  (`t5efh|t5efh|`, default driver t5efh_driver.py — coverage of the face
  itself: t5efh.c S5/S6 are the PyLong_FromString big-int clamp rows; the
  leg IS the face's pin, no extra ce-s1 driver row needed).
- known_red_reason `t5efh` row: REMOVAL prepared (diff staged in this
  worktree once the leg is proven green).

## Gates — ALL PASS (2026-12-18, /Volumes/tmp space freed mid-lane)
Debug bin built in-lane (`CARGO_TARGET_DIR=/Volumes/tmp/aptarget/sl-t5efh
cargo build -p ap-cli`, Finished dev profile):
1. **t5efh leg**: `CE_S1_LEGS=t5efh scripts/ce-s1-battery.sh <debug-bin>` ->
   `PASS t5efh`, 1 passed / 0 failed / 0 expected-red — byte-exact vs
   tests/ce-s1/expected/t5efh_cpython314_stdout.txt. Also enforced-arm
   (`CE_S1_ENFORCE_ALL=1`): PASS. `nm -gU <debug-bin> | grep
   PyLong_FromString` -> export present.
2. **full ce-s1 battery**: `scripts/ce-s1-battery.sh <debug-bin>` ->
   **25 passed, 0 failed, 8 expected-red** (t5efh joined the enforcing set;
   its known_red_reason row REMOVED, diff clean — pydantic_diff row verified
   untouched).
3. **ap-ce tests**: `cargo test -p ap-ce` (debug) 25 suites, 0 failed;
   `cargo test -p ap-ce --release` (full battery arm) 25 suites, **185
   tests passed, 0 failed** — log:
   .scratch/t5efh/release-test.log.
4. **ap-cli stdlib 60**: `cargo test -p ap-cli --test
   stdlib_modules_differential` -> **60 passed, 0 failed**.

## Diff (uncommitted in worktree, per lane rules — no git add/commit)
- crates/ap-ce/src/exports.rs: +46 (restored export)
- scripts/ce-s1-battery.sh: -1 (t5efh known_red_reason row)
