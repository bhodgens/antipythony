# gh #476 sibling lost-export sweep (lane sl-t5efh, 2026-12-18)

Method: for every revert/WIP-era commit in `87692c68..HEAD -- crates/ap-ce`
(matched by `git log --oneline ... | grep -iE 'revert|WIP'` plus the known
wipe-line pair 755863d0/d8cf0e5b and the losing merge 3b995349), extracted
the full `#[no_mangle] pub extern "C" fn` set from all `crates/ap-ce/**/*.rs`
sources at that commit and diffed against the same set at tip (05f9b0d7).
512 `#[no_mangle]` exports live at tip.

| commit  | what it is                                             | exports | lost vs tip |
|---------|--------------------------------------------------------|---------|-------------|
| 755863d0| WIP (parked 2026-11-29) sibling-session state, verbatim | 266     | 0           |
| fd8dfa44| On fix-t5-r15: r15 WIP (incl. plan notes)               | 505     | 0           |
| ecaa1742| [unsafe-ok: WIP commit] ce_bridge shutdown-thread work  | 506     | 0           |
| 1393e488| fixup: drop gh347 pycfunc_doc_for stub dup             | 508     | 0           |
| 3b995349| merge(main) resolving bughunt-opens x main             | 439     | 0           |
| d8cf0e5b| restore(ce): the 755863d0 wipe-line losses (wsfix audit)| 439     | 0           |
| 87692c68| t5 efh differential (the pin window start)             | 437     | **1: PyLong_FromString** |

## Findings

- **No sibling losses found.** PyLong_FromString (gh #476 — restored in this
  lane) is the ONLY ap-ce `#[no_mangle]` export present anywhere in the
  revert-era window that is missing from tip.
- Removal point pinned exactly: `git rev-list` bisect over exports.rs-touching
  commits shows `PyLong_FromString` was dropped by the merge
  **3b995349cbd928dcf18ecd2881f22178c45fad31** ("merge(main): resolve
  bughunt-opens x main (T5 wave-p) conflicts") — the fourth data point for the
  fa6093c7-era revert-churn pattern (cf. #454 e4914d55, #462 9ab9673c, #476).
  Main's side of that merge predates 87692c68's addition and the conflict
  resolution took main's file wholesale in that region.
- False positives checked and cleared:
  - `PyErr_WarnExplicit` looked lost in a naive grep sweep (its `#[no_mangle]`
    attribute sits separated by doc comments in the region my first
    head-windowed extractor clipped); it is live at tip in
    `crates/ap-ce/src/exports_t5r4.rs:369` (restored by e00c6f8d,
    "restore the T5 C-face band (reprdef-trunk restore, fixwave union)").
  - `__error` hits in the first sweep were `git grep -A3` context bleed, not
    function names.
- `d8cf0e5b` ("restore(ce): the 755863d0 wipe-line losses the wsfix audit
  found") is itself evidence an earlier audit already swept the 755863d0 wipe
  — consistent with that commit showing 0 losses. The 3b995349 merge loss
  slipped through because it landed AFTER the d8cf0e5b restore pass.
