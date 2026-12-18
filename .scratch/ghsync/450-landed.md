Landed 2026-12-17 on branch stretch-ladder-202612 (merged 644c97b0; reaches main at campaign closeout).

## Root causes fixed (three engine bugs behind the repro)
1. interp.rs eval_binop (~7119): binary set-algebra result type now follows the LHS per nb_* contract (was: `(Set,Set)->Set else Frozen`, so `set | frozenset` returned a frozenset and the augop rebound x to the frozen face).
2. New Set-LHS MUTATING aug-assign arm (`|= -= &= ^=`): returns the SAME object (aliasing `b=a; b|=y` updates a), dict_keys views included, self-op snapshot-safe; frozenset LHS correctly falls back to binary-rebind-fresh (frozenset has no inplace slots - virtual __ior__ marker now skipped in user_binop_inplace).
3. Collateral family bugs from the truth-table sweep: builtin_id returned a CONSTANT for Value::Frozen (two distinct frozensets were id-equal -> payload pointer now); `set *= set` raised sequence phrasing (ops.rs unsupported_binop now gates on a real sequence operand, names the non-sequence side); aug TypeError texts now use AUGSYMBOL (`for |=:`).

## Evidence (orchestrator re-ran first-hand on the merged tip)
- crates/ap-run/tests/set_inplace_differential.rs 16/0 (live-spawn CPython 3.14.7 oracle: n5 shape, full truth table, identity, aliasing, result types, phrasing, self-op/views, downstream mutation chain).
- Gates: ap-run lib 37/0, method_surface 42/0, classes 37/0, fix_pass 20/0, ap-cli stdlib_modules_differential 60/0, traceback_lifecycle 15/0 (merge-composition check vs the #441 landing).
- Pre-existing unrelated failure disclosed: fw2_misc posix face pin stale vs _readlink_flags (ancestor commit; not this diff) - owned by the posix-face lane.

## Consequence
gh #438 stage-1 E2E PROVEN: pure pydantic_core __init__ executes end-to-end (PC_FILE_REAL True, 2.50.5, MISSING is the sentinel instance, pydantic 2.14.4 imports, 153/1 name sweep - the 1 miss RootModel is a pre-existing schema-gen gap, filed status in #438). T4 ladder next stop moves to the validator stages.
