# perf-p10-fastpath — parse-local uncontended insert (report)

Branch `perf-p10-fastpath`, worktree
`/Users/caimlas/git/.wt/perf-p10-fastpath`, base origin/main `d4db51c7`,
commit `d04d936b`. Priced follow-up to the nursery leaf
(PERF-P10-NURSERY-REPORT.md). One heavy cargo lane (CARGO_BUILD_JOBS=4,
fresh `target-p10f`), serialized with perf-p09-loop.

## What landed

The nursery removed the resize chain + per-container registration. This
leaf removes what the report priced next: the **per-insert dict-core
floor** (~10-25ns of lock+probe). `PyDict::set` per insert paid:

- `Mutex` try_lock via `lock_state_bounded` (the 10k-spin ladder),
- the #172 guard-safe `probe_safe` walk (`eq_pair_can_block` per probed
  entry),
- the snapshot/replay machinery on any blocking pair (a full
  `DictState` clone = every entry Arc bump),
- a per-insert epoch `fetch_add`,
- `key_v.clone()` twice + a `v.clone()` that `set` dropped.

None of it is needed on the json path: the parse tree is a cycle-free
DAG built by ONE thread, no user code runs mid-parse (hooks resolve at
object CLOSE), and the keys are freshly minted Str handles whose probe
terminal is a pure bytes compare — the #172 guard machinery guards
against conditions that cannot exist during a parse.

### Design: `ParseLocalDict` (ap-obj/src/dict.rs)

A parse-local builder owning PLAIN LOCAL arrays (no Mutex, no atomics):

- `new(hint)` — `capacity_for(hint)` mint, identical to
  `new_sized`/`new_nursery_sized`;
- `insert(key, value, h)` — growth check `(used+1)*3 > cap*2` FIRST
  (`find_or_claim_safe` order; dummies stay 0 — no deletions are
  possible), then CPython's exact probe recurrence
  `i = (i*5 + perturb + 1) & mask`, `perturb >>= 5`. Equality: Arc
  `ptr_eq` fast path (key_memo serves the IDENTICAL handle on recurring
  keys), then PyString bytes compare (exactly `values_eq`'s (Str,Str)
  arm), falling to total `values_eq` defensively (never holds a state
  guard, so even a lock-taking terminal cannot deadlock). Duplicate
  keys: LAST value wins, FIRST key object kept (S-01-21/23 = CPython).
- `grow()` — `resize`/`resize_to` verbatim (rebuild at used*3 pow-2,
  rehash from STORED per-entry hashes).
- `seal(register)` — moves the arrays into a fresh `PyDict` (epoch 0:
  no consumer could have cached an older epoch of a dict that did not
  exist yet); `register=true` = classic-mode registration
  (= `new_sized`), `false` = nursery unregistered (= `new_nursery_sized`).

The post-build table is bit-identical to the growth path: same capacity
policy, same load check, same recurrence, same stored hashes.

### Wiring (builtins_modules.rs)

`parse_object` builds a `ParseLocalDict`; `finish_object` seals it. The
`APX_JSON_NURSERY` flag stays composable and now acts at exactly ONE
site per object (the seal) — the root's single end-of-parse registration
in `json_loads` is unchanged. The DEFAULT (no-hook) path MOVES the
served key handle + value into the dict — zero Arc bumps (the old path
cloned the key twice and cloned a value `set` dropped after storing).

**Why safe** (the full argument): (1) single-threaded parse-tree DAG —
no concurrent access to a dict under construction; (2) no user code
mid-parse on EITHER mode (hooks fire at close) — no re-entrancy; (3)
fresh-key minting — identical pointers cannot alias user objects, and
Str equality locks nothing; (4) the builder holds no state guard, so
the historical #172 self-keyed-dict deadlock class has no foothold.

## Measured (3-run median, loads workload verbatim, best-of-5, load ≤ 7.1)

| row | base OFF (d4db51c7) | fastpath | on/off | vs CPython OFF -> ON |
|---|---|---|---|---|
| json.loads 48KiB | 0.0969 GB/s | 0.1037 GB/s | **1.070** (legs 1.038/1.070/1.073, all >= 1.0) | 0.478x -> 0.512x (+0.034) |
| json.loads 1MiB | 0.1100 GB/s | 0.1209 GB/s | **1.099** (legs 1.050/1.099/1.132, all >= 1.0) | 0.607x -> 0.667x (+0.060) |

Post-commit re-verify (load 11.4, same binary fingerprint): on/off
1.080x / 1.083x — consistent. Full capture:
`nursery2-captures/p10f-capture-20261204.json`.

## Verdict

WIN, honestly priced: +0.034 / +0.060 on the ratios — below the
report's +0.15-0.25 projection but every leg >= 1.0 on both rows in
both captures, and the projection bundled the lock+probe share with the
scanner's residual (~0.10-0.15). This leaf collects the lock+probe
half. The remaining wall is the scanner + mint floor (CPython interns
keys and its `_json` scanner mints compact dicts natively); crossing
1.0x needs tier-1 dispatch or an interned-key path, NOT more nursery
work. File: scanner-interned-keys + `Value::Str` interning pool as the
next priced lever.

## Gates (all on the final tree, commit d04d936b)

| gate | result |
|---|---|
| fix_json corpus (146), default | 146/146, 0 mismatches |
| fix_json with APX_JSON_NURSERY=0 | 146/146, 0 mismatches |
| fix_json with APX_JSON_NURSERY=1 forced | 146/146, 0 mismatches |
| smoke vs CPython 3.14.7 | dup-key/order, unicode+surrogate keys, 50-deep nesting, 100k-key wide object: byte-identical repr |
| cargo test -p ap-obj --release | 92 passed / 0 failed |
| cargo test -p ap-gc --release | 41 passed / 0 failed |
| cargo test -p ap-run --release serial | **673 passed / 0 failed / 1 ignored** |
| gc_differential (+ast_getattr fence) | 10/10 |
| rootscan_gc_shim | 12/12 |
| ap-conform values | 53/53 |
| ap-conform gc corpus | 19/20 — gc018 pre-existing (base-verified via stash) |
| ap-conform stdlib s0* | 48/50 — s016/s031 pre-existing (base-verified via stash) |
| clippy | 22 pre-existing (ap-ce), before == after; zero new |
| rustfmt | leaf regions clean; pre-existing drift untouched (base-verified) |

## Setup gotchas (for the next leaf on this tree)

- `cargo test` with a RELATIVE `CARGO_TARGET_DIR` fails 12 SETUP panics:
  the test process cwd is `crates/ap-run`, so helper_bin's absolutise
  lands on `crates/ap-run/target-p10f` (gh #71 bug-3 shape). Use
  `CARGO_TARGET_DIR="$PWD/target-p10f"` and build the debug helper
  (`cargo build -p ap-cli --bin ap-run-eval`) into that target dir.
- `cargo fmt -p ap-run` sweeps pre-existing drift across interp.rs /
  tests / FUZZ_SEEDS.txt — rustfmt --check the leaf files individually
  and `git checkout --` the sweep victims.
