# NEXT — fp-join-fast leaf (03-rollout)

Branch `fp-join-fast`, worktree
`/Users/caimlas/.git/worktrees/leaf-fp-join-fast`, base `1bee323`.
Owned files only: `crates/ap-run/src/methods.rs` (the `str.join` arm and a
shared writer helper), `crates/ap-run/tests/join_fastpath_differential.rs`
(new), and this note. No bench_report.json, probes, HANDOFF doc, or other
Rust files touched.

## What changed

`methods.rs:1767` `Value::Str(s), "join"`:

- `Value::List(l)` fast path calls `l.items()` directly (boxing snapshot for
  the unboxed Smi arm under one lock), borrows `&str` pieces into a
  `Vec<&str>` with no `iterable_of_public` / `iter::collect` /
  `Vec<Value>` materialization, and feeds the EXISTING pre-sized `String`
  writer. No new deps; generic iterable path is otherwise unchanged.
- Shared `str_join_writer(sep, &strs, total)` helper below `one_arg` so the
  fast and generic paths cannot diverge in output bytes.
- The pre-existing hard-coded TypeError item index (always `0`) is now the
  real enumerate index in BOTH paths — a conformance improvement toward
  CPython; gate below confirms byte-exact CPython parity for all non-str
  item cases. Arity and non-iterable error text are unchanged (verified
  against the pre-change binary at `target-0304c/release/antipythony`).

## Gates (env `env -u APX_TIER_STATS -u APX_TIER`; absolute CARGO_TARGET_DIR)

- NEW `cargo test -p ap-run --release --test join_fastpath_differential`:
  **8 passed / 0 failed**, covering list basic/empty, unicode, embedded empty
  strings, TypeError index+text (list and generic, incl. unboxed Smi list),
  generators/tuple/dict, str-subclass list-vs-generic parity, non-iterable
  and arity parity — each CPython-compared in tree0 and bytecode where the
  runtime is CPython-conformant.
- `fix_bytecode.py --other <fresh bin>`: **13 cases / 0 mismatches**.
- `ap-conform run --corpus 'tests/corpus/values/*.py'`: **50/50** in tier 0
  AND bytecode; stdlib: **48/48** in tier 0 AND bytecode.
- `cargo test -p ap-run --release`: all 20 suites pass except
  `tier_seam_differential` (3 tests) — see honest failure below. Every other
  suite green, including the new one; no failures attributable to this change.
- Fresh release binary `target-fp-join-fast/release/antipythony`,
  mtime `2026-11-27 23:49:57 -0700`, 46,301,328 bytes, built with
  `CARGO_BUILD_JOBS=4 CARGO_TARGET_DIR=/Users/caimlas/.git/worktrees/leaf-fp-join-fast/target-fp-join-fast`.

### Honest failure: `tier_seam_differential` 0/3 (host preflight, not a regression)

All three tests panic before any probe at
`crates/ap-run/tests/tier_seam_differential.rs:78`:
`memory-pressure preflight: machine under critical memory pressure`.
That gate's macOS branch reads `vm_stat` "Pages free" and refuses below 2 GB;
this host shows 3,700-4,000 free pages (~60 MB) while reporting pressure
level 1 and 1.4M inactive pages (ample reclaimable memory). The SAME failure
was reproduced on the untouched main worktree at HEAD
(`/Users/caimlas/git/antipythony`, 1bee323, prebuilt target-0304c) with the
identical 0/3 result and identical panic. It is independent of the fast path
and no gate was weakened. Re-run in a lower-memory-pressure window to close.

## Focused str.join A/B (before vs after)

Command (both legs, from the worktree root), env sanitized:

```
env -u APX_TIER_STATS -u APX_TIER \
  target-fp-join-fast/release/antipythony run \
  tests/bench/primitive/probes/p06_str.py
```

Filtered to `str.join` JSON rows (5 best-of iterations per size, 3 runs per
leg). Same host, same probe source, only `methods.rs` changed:

| size | BEFORE best_s (3 runs) | AFTER best_s (3 runs) | median speedup |
|------|------------------------|-----------------------|----------------|
| 49,152 B | 1.821e-05 / 1.754e-05 / 1.800e-05 | 6.71e-06 / 6.37e-06 / 6.71e-06 | **2.68x** |
| 1,048,576 B | 3.2296e-04 / 3.2675e-04 / 3.3038e-04 | 9.696e-05 / 9.738e-05 / 9.975e-05 | **3.36x** |

BEFORE binary: `target-fp-join-fast/release/antipythony` @ 23:47:00 -0700
(pre-change build, verified by running the A/B before editing `methods.rs`).
AFTER binary: same path @ 23:49:57 -0700 (post-change rebuild).
The audit's 0.193/0.230x `str.join` rows are unchanged in the committed
`bench_report.json` (this leaf does not own that file); a follow-up leaf must
re-run the full 64-row bench to roll the gain into the report.

## Known pre-existing divergences (documented, not introduced)

- `class S(str)` instances are `Value::Obj` in this runtime, so join rejects
  them with `sequence item N: expected str instance, object found` where
  CPython accepts them. Both the list fast path and generic iterable path
  behave identically; the differential test pins that parity rather than
  weakening a CPython comparison.
- Zero-argument `str.join()` and non-iterable inputs keep their pre-existing
  error text; unchanged by this leaf (verified against the pre-change binary).

## Reproduce

```
cd /Users/caimlas/.git/worktrees/leaf-fp-join-fast
export CARGO_BUILD_JOBS=4 CARGO_TARGET_DIR=$PWD/target-fp-join-fast
env -u APX_TIER_STATS -u APX_TIER cargo build --release -p ap-cli --bin antipythony
env -u APX_TIER_STATS -u APX_TIER cargo test -p ap-run --release --test join_fastpath_differential
env -u APX_TIER_STATS -u APX_TIER python3.14 tests/bench/primitive/fix_bytecode.py --other $CARGO_TARGET_DIR/release/antipythony
```
