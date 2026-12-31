# gh #476 fix lane — progress notes (scratch, not for commit)

## Loss point (pinned)
`PyLong_FromString` added 87692c68 (crates/ap-ce/src/exports.rs), dropped by
merge 3b995349cbd928dcf18ecd2881f22178c45fad31 ("merge(main): resolve
bughunt-opens x main (T5 wave-p) conflicts"). Header declaration
(include/apx_python.h:133) + tests/ce-s1/t5efh.c usage survived; only the
Rust export died -> battery leg t5efh fails at extension import.

## Restore plan
Verbatim-in-shape from 87692c68 exports.rs lines ~86-131, adapted to current
imports (c_char/c_int already imported in current exports.rs; err_set,
new_handle, CeKind, CePayload all live). Insert beside PyLong_FromLongLong.

## Battery status
t5efh row exists in scripts/ce-s1-battery.sh LEGS (line ~88) +
known_red_reason row (line ~120). Driver row needed? t5efh|t5efh| entry uses
default driver t5efh_driver.py — verify exists.
