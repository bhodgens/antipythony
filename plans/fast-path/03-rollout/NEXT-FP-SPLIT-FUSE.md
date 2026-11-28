# NEXT-FP-SPLIT-FUSE — str.split double-materialization fusion (leaf record)

Branch `fp-split-fuse` @ `1bee323` (+ this leaf). Worktree
`/Users/caimlas/.git/worktrees/leaf-fp-split-fuse`.

## What changed

`crates/ap-run/src/builtins_modules.rs`, `("pystr","split") | ("pystr","rsplit")`
arm: the intermediate `Vec<String>` was removed. All four arms (whitespace
split, whitespace rsplit, explicit-separator split, explicit-separator
rsplit) now push `Value::Str(PyString::new(piece))` straight into one
`Vec<Value>`; the final call is `Ok(list(parts))` instead of
`Ok(list(parts.into_iter().map(s).collect()))`.

Byte-exact behavior is unchanged by construction: the same `&str` slices
(`rest[..p]`, `rest[p+1..]`, `v.split*`) are fed to `PyString::new` that were
previously fed to `String::from`; ASCII/unicode representation selection,
ValueError text (`"empty separator"`), maxsplit math, `rsplit` reversal,
trailing separator and empty-input shapes are untouched. The generic
fallback (`_ => ValueError`) is kept.

## New differential pin

`crates/ap-run/tests/split_fuse_differential.rs` — 3 tests, each running the
same source under CPython 3.14.7 and under antipythony in BOTH `APX_TIER=0`
and `APX_TIER=bytecode` with byte-exact comparison of stdout, stderr and
exit code:

1. `split_fuse_core_shapes` — explicit separator, trailing separator, empty
   input, whitespace/default, Unicode pieces, maxsplit 0/negative/positive,
   split vs rsplit ordering.
2. `split_fuse_error_shapes` — empty separator ValueError text on empty,
   ASCII and Unicode receivers; `None` separator stays whitespace mode.
3. `split_fuse_receiver_shapes` — literal receivers and pieces returned from
   a prior split (plain `str`), re-split to prove the fused output participates
   in the same arm.

### Deliberately NOT pinned (pre-existing, verified on untouched trunk binary)

These shapes diverge from CPython at trunk `1bee323` as well, i.e. they are
NOT regressions from this leaf, and fixing them is outside the owned file:

- wrong-type separator (`"abc".split(1)` / `b","` / `[]` / `object()`) raises
  `ValueError "empty separator"` instead of CPython's `TypeError` — the
  `sep: Option<&str> = match &sep_v { Some(Value::Str(x)) => ..., _ => None }`
  coercion above the fused arm.
- str-subclass instance method lookup (`class S(str): pass; S("a").split("-")`)
  raises `AttributeError: 'S' object has no attribute 'split'`, and
  `str.__dict__["split"]` is missing; `str(S(...))` returns the subclass
  object rather than a plain str. All reproduce with the trunk release binary.

These are filed here as adjacent-shape gaps; the new test file documents them
in its header rather than pinning them (a pin would gate code this leaf may
not edit).

## Gates (all with `env -u APX_TIER_STATS -u APX_TIER`)

| gate | result |
|---|---|
| `cargo test -p ap-run --release --test split_fuse_differential` | **3 passed / 0 failed** |
| `cargo test -p ap-run --release --no-fail-fast` (all suites) | all suites green EXCEPT `tier_seam_differential` (environmental preflight, see below); 1 ignored elsewhere |
| `fix_bytecode.py --other <fresh release antipythony>` | **13 cases / 0 mismatches** (RC 0) |
| `ap-conform values` `--tier 0` / `--tier bytecode` | **50/50 / 50/50** |
| `ap-conform stdlib` `--tier 0` / `--tier bytecode` | **48/48 / 48/48** |

Two setup gaps were found and cleared correctly (no product edits):
1. First full-suite run: 7 `fix_pass_differential` tests panicked
   `spawn fenced cmd: No such file or directory` because `CARGO_TARGET_DIR`
   overrides the expected debug-bin path — fixed by building
   `cargo build -p ap-cli -p ap-run --bins` into the same target dir. Those 7
   then passed.
2. `tier_seam_differential` (3 tests) panics at
   `common/mod.rs:78 memory-pressure preflight: machine under critical memory
   pressure` in 0.02s. `vm_stat` showed `Pages free` ~4k-54k (64KB-880MB,
   under the suite's 2GB floor) with load 3.5-8.5 and a sibling cargo build
   running. The UNTOUCHED trunk binary
   `/Users/caimlas/git/antipythony/target-0304c/release/deps/tier_seam_differential-4fec973693b24360`
   fails the same 3 tests with the same preflight message on this host.
   This is an environmental refusal, not a semantic failure; the suite is
   NOT weakened or skipped. It must be re-run in a quiet window by the
   orchestrator before merge if a fully-green full-suite line is required.

## Fresh build / mtime

```
CARGO_BUILD_JOBS=4 CARGO_TARGET_DIR=/Users/caimlas/.git/worktrees/leaf-fp-split-fuse/target-fp-split-fuse \
  cargo build --release -p ap-run -p ap-cli -p ap-conform --bins
```

Log `/tmp/fp-split-fuse-build-after.log` ends `Finished release profile ... in
2m 29s`, RC 0. Binary
`/Users/caimlas/.git/worktrees/leaf-fp-split-fuse/target-fp-split-fuse/release/antipythony`
mtime `2026-11-27 23:51:49`, size 46,303,024 — newer than the edited source.
Debug `ap-run-eval` also built into the same target dir for the fenced suites.

## Focused str.split A/B (before → after)

Command (identical both arms, 3 runs each):

```
env -u APX_TIER_STATS -u APX_TIER python3.14 \
  tests/bench/primitive/run_bench.py \
  --antipythony <fresh target-fp-split-fuse/release/antipythony> \
  --python /opt/homebrew/bin/python3.14 --only P06 \
  --out /tmp/fp-split-fuse-{before,after}-<run>.json
```

`tests/bench/primitive/probes/p06_str.py::str_split` = `_TEXT.split()` on a
named module-level function, 48KiB and 1MiB. Antipythony GB/s (mean of 3,
best-of-5 inner runs per probe):

| size | before | after | CPython | ratio (after) |
|---|---|---|---|---|
| 48KiB | 0.7183 (0.7345, 0.7072, 0.7132) | 0.7009 (0.7102, 0.6807, 0.7119) | ~1.59 | ~0.44x |
| 1MiB | 0.8271 (0.8367, 0.8549, 0.7897) | 0.8104 (0.8006, 0.8299, 0.8006) | ~1.65 | ~0.49x |

**Honest verdict: NO demonstrated throughput win** — the before/after spread
is inside run-to-run noise, and both arms remain ~0.44-0.51x of CPython. The
fusion removes one `String` allocation/copy per piece, but the dominant cost
reported by `docs/primitive-perf-report.md` is per-piece `Value`/Gc allocation,
which this leaf does not remove. This is a correctness-preserving cleanup,
not a parity win; no bench_report.json was regenerated or edited.

## Files

- modified: `crates/ap-run/src/builtins_modules.rs` (only the split/rsplit arm)
- new: `crates/ap-run/tests/split_fuse_differential.rs`
- new: this note
- NOT touched: `bench_report.json`, probes, HANDOFF doc, other Rust files.
