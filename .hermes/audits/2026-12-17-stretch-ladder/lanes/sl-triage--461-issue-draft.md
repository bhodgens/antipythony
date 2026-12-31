# [draft issue, from sl-triage / gh #461 disposition] weakdict 5 divergent rows = 3 silent regressions (PrintEx swallow, pydict.clear watcher fire lost, token type-name); ready patches verbatim in git

All 5 gh #461 rows classified (leaf sl-triage; evidence in the #461
comment draft, .scratch/triage/461-comment.md). Pin re-verified valid: the
CPython arm of tests/ce-s1/weakdict.c is byte-exact vs
expected/weakdict_cpython314_stdout.txt on 3.14.7. Three fixable
regressions:

## Fix A — restore PyErr_PrintEx print-and-clear (rows 1-2)
crates/ap-ce/src/exports_pydantic.rs:1985 is back to the f056ccb8
swallow-and-clear body; 9ab9673c's correct body was lost in the
4412a874 revert / fa6093c7 re-land of the tier. Restore verbatim:
`git show 9ab9673c -- crates/ap-ce/src/exports_pydantic.rs` (err_take +
println!("{class}: {msg}") on STDOUT — the driver merges streams; do NOT
route to stderr). Also review PyErr_Print (crates/ap-ce/src/exports_t5r4.rs:310)
which keeps the same swallow posture. Blast radius: previously-silent
errors start printing — re-run the full ap-ce release battery (185/0
baseline) + stdlib 60 + every ce-s1 differential.

## Fix B — re-add the CLEARED watcher fire on the pydict.clear builtin route (rows 4-5)
crates/ap-run/src/builtins_modules.rs:38035 ("pydict","clear") pops keys
with no fire; the twin at crates/ap-run/src/methods.rs:3501-3507 has it.
Present at fa6093c7 (grep count 1), lost in later merge sweeps (8f1e5de4 /
76e2fd25 / 6be64e5e class). One-line restore, mirroring methods.rs —
before `return Ok(Value::None);`:

    crate::weakrefs::fire_dict_watch(&Value::Dict(d.clone()), None, None, 4);

(CLEARED=4, key=NULL, fired after the pops per the probed order; the
slice-3 report calls this "the second clear route the first differential
round missed" — it regressed precisely because no CI gate covers it.)

## Fix C — W4 token type-name = "object" (row 3)
Shared root with the g10 cached-instance issue (see the 453 issue draft —
file ONE behavior issue for both; state.rs:3443 "refined via spec name at
bridge" refinement is the suspect site).

## Gate to wire after fixes
tests/ce-s1/weakdict is manual-only (no CI reference to ce-s1 drivers).
Once the differential is byte-exact again, wire the leg (or port its rows
into a self-differential build_ext_gate-style test) so these silent
regressions can't recur.

## Definition of done
antipythony arm of the weakdict differential byte-exact vs the committed
pin (all 19 lines), ap-ce release battery >= baseline, stdlib 60/0.
