# Recovery-lane reconciliation sweep — evidence log (binary: ~/.cache/aptarget/recon-main/release/antipythony @ origin/main e9169355; oracle /opt/homebrew/bin/python3.14 3.14.7)

## CE battery (work item 1 + 2)
- Full ce-s1 battery vs release binary: **33 passed / 0 failed / 0 expected-red, 5x stable** (2 anomalies in run 1&2: weakdict false-red = unordered merged-stream stderr interleave; root-caused to output-line interleaving, deterministic binary, 33/0 on re-run with same bin).
- #474 longgc PASS, #475 pydantic_diff PASS, #476 t5efh PASS, #477 t5mddict PASS, #478 t5r4w2 PASS, #479 t5r4w3 PASS, #480 t5small PASS, #473 g6_dynexc PASS, #472 containers PASS -> all LANDED, close with battery evidence.
- #455 ceexc leg PASS (merged stream == ap pin AND stdout == oracle pin) -> LANDED.
- #454 gh454_kw driver: all rows arrive kwargs (nargs/kw/si echo byte-correct) -> LANDED.
- #465: known_red table EMPTY, 11-leg expected-red set = zero -> DISPOSITION COMPLETE, recommend CE_S1_ENFORCE_ALL=1 default.

## weakdict (#461)
- 19/19 lines byte-exact vs committed CPython pin; same 19 lines, same content, ORDER-only interleave flake in the merged-stream capture (error rows W-line-order drift). Recommend close-if-0-with-caveat or keep-open-with-order-flake note.

## #508 split
- generator-qualname face: FIXED (matches oracle; <lambda>.<locals>.<lambda> nested shape also correct).
- OSError face: PARTIALLY landed - str() and 2-arg repr() correct; 3-arg repr() keeps filename where oracle omits it.
- -> comment posted narrowing the issue; NO new issue needed (generator face already attributed to #426).

## T4 stale-premise sweep
- #463 stdlib-shadow eval: NameError OK (LANDED).
- #464 __orig_bases__: present on plain + inherited TypedDict (LANDED).
- #466 add_note/__notes__: works, notes render in traceback (LANDED).
- #467 Union['X', int]: ForwardRef posture + PEP604 TypeError + empty-ns eval NameError all match oracle (LANDED).
- #456 alias nesting: len(__args__)==2, GenericAlias, repr OK (LANDED).
- #457 tuple(view)/tuple(deque): OK incl real type names (LANDED).
- #458 NameError .name: OK (.msg correctly absent per 3.14) (LANDED).
- #459 dict[str,'X'] raw str: matches oracle (raw str, NOT ForwardRef — issue premise corrected by 8bdbee55) (LANDED).
- #450 set |= frozenset: stays set, .add OK (LANDED).
- #470 TypedDict union member identity: (module, qualname) correct (LANDED).
- #481 zero-arg super: deep expr-default chain + wrapped + comprehension shapes all OK (LANDED; commit f380232e).
- #482 _contextvars sentinel: full gh#248 matrix matches oracle (LANDED).
- #483 array: STILL MISSING on origin/main binary -> NOT-LANDED-ON-MAIN (exists on origin/fix/ecosystem-module-walls branch, NOT ancestor of main; verified with the fix-ecowalls worktree binary, face green there).

## New findings (need issues, not filed by this lane per rules)
1. #483 regression-on-main: array module absent from origin/main binary while landed on origin/fix/ecosystem-module-walls (merge-lane disposition, not this lane's to file).
2. weakdict merged-stream line-ORDER flake (same content, different interleave) — matches sl-battletail's "weakdict ordering flake family" root-cause note (unbuffered stderr/stdout interleaving); battery pins may want a sort-normalized weakdict compare.

## CI note
- PR #510 (stretch-ladder-202612 -> main) latest run 50473974829: rust job FAIL is gh418_421_cefaces_battery byte-diff on ONE row (C5: listobject.c:306 ours vs :328 oracle CPython-internal line token) — same class as the #435/#453 internal-C-line-token masking family, NOT a product regression; all other rows byte-exact.
