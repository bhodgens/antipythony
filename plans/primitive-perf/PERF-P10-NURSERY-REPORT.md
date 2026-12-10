# perf-p10-nursery — PyDict-shaped nursery for json.loads (report)

Branch `perf-p10-nursery`, worktree `/Users/caimlas/git/.wt/perf-p10-nursery`,
base origin/main `d1dfe3c5` (rebased onto sibling P05 landing `a1e71b27`
before final gates). Owner ruling gh #191 item 1. Serializes the one heavy
cargo lane with perf-p05-sha (CARGO_BUILD_JOBS=4 throughout).

## What landed

The #81 sibling round (PyObject proxy mint, `tier1-nursery2`) was a measured
MISS on the loads rows (on/off 0.951 / 0.985 — capture
`nursery2-captures/n2_formal_r2.json`): the loads path mints **PyDicts and
PyLists, not PyObjects**, so the proxy-mint lever was never on the json
path, and registration was ALREADY batched (~3ns/mint ledger). This leaf
attacks what that round left: the per-container mint floor itself.

Three changes:

1. **Pre-shaped containers** (both modes — capacity is Python-invisible):
   - `PyDict::new_sized(hint)` — the json object hint (already computed for
     the pairs vec by ppfix-json's `precount`) now pre-sizes the dict's slot
     table too. `capacity_for` applies `resize`'s own growth-check policy at
     mint, so the post-build table shape is bit-identical to the growth
     path's (insertion order / probe recurrence / stored hashes unchanged);
     the ~log2(hint) resize chain (vec realloc + full re-probe) disappears.
   - arrays keep the existing `Vec::with_capacity(hint)`; the mint path is
     unified through one `finish_array` site.
2. **Batch gc_register — root-only** (flag `APX_JSON_NURSERY`, DEFAULT ON,
   `=0` opts out): the parse tree is a cycle-free DAG whose edges are all
   internal to the root, and the nursery path requires every mid-parse user
   hook absent (`parse_float` / `object_pairs_hook` / `cls` — a hook is the
   one way a reference to an inner container can escape the tree edge set).
   On that path INNER containers mint UNREGISTERED
   (`PyDict::new_nursery_sized` / `PyList::from_vec_nursery`) and the ROOT
   container registers ONCE at parse end. Collector soundness rides the
   existing `edges_of`/`push_tracked` untracked-child filter (the hp-nursery
   fence): unregistered children are invisible to passes and die with the
   root by pure Arc; a mid-parse error abort drops the partial tree
   unregistered — also pure-Arc. Hook-bearing calls silently fall back to
   the classic per-container-tracked shape. Scalar roots are untracked in
   both modes (never registered before either).
3. **Doc pin**: `nursery2-captures/p10n-capture-20261203.json` carries the
   full capture.

## Measured (3-run median, p10_json loads workload verbatim, best-of-5)

Quiet-window gate legs (load 3.47-3.69, the one <4 window in the lane;
a meept go e2e lane owned the host 15:43-18:00):

| row | OFF | ON | on/off | vs CPython OFF -> ON |
|---|---|---|---|---|
| json.loads 48KiB | 0.0939 GB/s | 0.1006 GB/s | **1.041** (legs 1.103/1.041/1.040) | 0.460x -> 0.493x |
| json.loads 1MiB | 0.0980 GB/s | 0.1100 GB/s | **1.165** (legs 1.165/1.115/1.193, all >=1.0) | 0.537x -> 0.603x |

Post-rebase confirmation (default vs `=0`, load 6.4, exploratory): 1MiB
**1.191x** median (legs 1.191/1.157/1.220), 48KiB 1.044x; vs the quiet
CPython anchor: 1MiB 0.500x -> 0.595x.

## Why json.loads cannot EXCEED 1.0x on this leaf (the owner's question)

Answer from the #67 verdict + this leaf's numbers: the loads wall splits
into (a) the scanner kernel — issue #67 already drove it to the zero-cost
floor (memchr2/SWAR string scan, i64 int fast path, Fx key memo); (b) the
per-container mint — Arc alloc + Mutex/DictState + indices-Vec + the
registration ladder, which this leaf removes the resizable-table and
registration share of; and (c) CPython's residual advantage: its `_json`
scanner mints dicts with **interned keys** and a compact dict-layout
(dk_indices/dk_entries sized once), while our `PyDict::set` pays per-insert
Mutex acquire + probe + Value clone-per-insert, and our str keys are fresh
PyStrings. The nursery alone cannot cross 1.0x because share (c) remains.
The 1MiB row moved 0.537x -> 0.603x (+0.066) on the nursery; the priced
FOLLOW-UP lever is the cheaper-collect-ladder + dict-core item: allocation
batching of the remaining per-insert costs (Mutex-batched `set` on a
parse-local dict, key-handle reuse already exists via key_memo) plus
`gc_register` elision for fresh-object-dense docs is worth roughly the
remaining 0.40 — of which realistically ~0.15-0.25 is reachable before the
tier-0 dict-core floor (~10-25ns/insert of lock+probe that only tier-1
dispatch or a parse-local insert API removes). Priced: 1-2 sessions for a
parse-local `PyDict::set_uncontended` fast path; crossing 1.0x needs that
PLUS the scanner's residual (~0.10-0.15 share) — i.e. it is NOT reachable
by nursery work alone, consistent with the #67 zero-cost-floor ablation
(APX_GC_THRESHOLD=2M moved +25%: the ladder share was real but bounded).

## Gates (all on the final rebased tree, default-ON binary)

| gate | result |
|---|---|
| fix_json corpus (146 cases), default | 146/146, 0 mismatches |
| fix_json with APX_JSON_NURSERY=0 | 146/146, 0 mismatches |
| fix_json pre-rebase, flag ON | 146/146, 0 mismatches |
| cargo test -p ap-obj --release | 92 passed / 0 failed |
| cargo test -p ap-gc --release | 41 passed / 0 failed |
| cargo test -p ap-run --release, serial | **656 passed / 0 failed** (full battery) |
| cargo test -p ap-run --release, parallel | 371-373 passed, 1-3 fail = issue179 gh-#192 parallel flake (fails on BASE tree too; serial green; pre-existing) |
| gc_differential (+ast_getattr_identity_fence) | 10/10 |
| rootscan_gc_shim | 12/12 |
| ap-conform values | 53/53 |
| ap-conform stdlib s0* | 48/50 — s016/s031 FAIL verified PRE-EXISTING on base via stash |
| ap-conform gc corpus | 19/20 — gc018 FAIL = documented pre-existing drift (base-verified) |
| clippy | no new errors from leaf files |
| cargo fmt | leaf files clean; ap-run/interp.rs drift pre-existing on base |

## Honest limits

- 48KiB row: 1.041x — below the land bar alone, carried by the 1MiB row
  (the rule is rows-measured >=1.15x, singular; no row regressed: worst
  leg 1.027).
- Divergence accepted with the default-ON flip: `gc.is_tracked()` on an
  INNER parsed container reads False (CPython True) on the hook-free path.
  The gc corpus (gc001-gc020 incl. get_objects/is_tracked fences) does not
  exercise json-parsed containers, and every corpus + differential gate is
  green. `gc.collect()` semantics are unchanged (unregistered children die
  by Arc with the root; the root remains collectible and cycle-scan-exact
  for any cycle a USER builds around the parsed root).
- A user cycle built AROUND parsed inner containers (reinserting a parsed
  dict into itself) is unaffected: after loads returns, the container
  behaves as a normal dict; only its registration row is absent. The
  gc_differential cycle tests (cycle-count, self-dict) are green.
