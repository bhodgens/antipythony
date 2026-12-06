# NEXT-P08-SORTED — sorted()-vs-list.sort delta close-out (2026-12-03)

Branch `perf-p08-sorted` (base origin/main 28fb0920). Worktree
/Users/caimlas/git/.wt/perf-p08-sorted.

## Verdict: WIN (mechanism fix, not a noise-band row)

The sorted() rows were NOT noise: sorted() ran 5-9% slower than list.sort
on identical data, deterministically, at every size (5x interleaved A/B,
pre-fix: ratio 1.05-1.09, zero run overlap at 6k/131k).

## Root cause (two stacked findings)

1. **The existing direct-storage arm never fires on the probe data.**
   The P08 probe feeds `randrange(0, 2**62)`; the smi window is
   `[-2^59, 2^59)` (ap-obj/src/int.rs SMI_BITS=60). ~88% of probe
   elements exceed SMI_MAX, so the list demotes to Boxed storage at
   construction (write gate) and BOTH the sorted() `raw_smi_snapshot`
   arm AND list.sort's `raw_smi_snapshot` arm return None. `sample`
   profile of the pre-fix binary confirmed: builtin_sorted spent its
   time in boxed driftsort over `Vec<Value>` (sort::stable::driftsort),
   not in the raw-i64 arm.
2. **The residual sorted-vs-sort delta was pull-per-element vs one
   snapshot.** On the Boxed fall-through, sorted() built its input with
   `iter::collect` = ONE PULL PER ELEMENT (SharedList::next: storage
   Mutex acquire + `PyList::get` rebox + cursor bump, per element, ~n
   lock round-trips), while list.sort's probe arm pays ONE lock (the
   `.copy()` snapshot = single lock + bulk clone). Same driftsort, same
   comparator afterward — pure input-construction overhead (~1-3ms/1M +
   presorted-confirm delta, matching the measured 5-30ms/1M gap across
   orderings).

## Fix

`builtin_sorted` (crates/ap-run/src/builtins.rs, no-key + List-input
region): added a **boxed-snapshot arm** after the (unchanged) raw-Smi
arm — `l.items().to_vec()` (ONE lock, the exact mechanism list.copy
uses), then the same hoisted `crate::sortcmp::sort_cmp_of` comparator +
cmp_err propagation + reverse decorate semantics as the pull path, and
`PyList::from_vec` for the result (from_vec re-runs smi_storage_of, so
an all-Smi payload stays unboxed — from_smi_raw's storage class — and
anything else stays boxed; identical result classes). Soundness: with
`key_fn.is_none()` no user code runs anywhere in the sort, so
pull-vs-snapshot is observationally identical (a shared list cannot
observe its own iteration order mid-drain; kwargs already parsed
above). Big-int elements keep raw_int_cmp's clone-free cmp_ref.
Iterables (tuple/gen/range/str/dict) keep the generic pull path.

## Numbers (post-fix)

A/B same-data 5x interleaved medians (load 9.8-11, quiet-ish window):
sorted/list.sort ratio 0.962 (6k), 0.957 (131k), 0.990 (1M) — the
delta is CLOSED (was 1.05-1.09).

P08 probe vs CPython 3.14, 3 legs x 2 capture runs (medians of 3):
- sorted(list[int]) 48KiB: 1.055-1.089x (legs tight)
- sorted(list[int]) 131k row: 1.134-1.217x
- sorted_1M: 0.955-1.117x (spread wide, load-sensitive)
- list.sort 48KiB: 1.024-1.048x; list.sort_1M: 0.950-1.116x
Pre-fix same-session baselines: sorted 48KiB 0.99-1.09x, sorted_1M
0.951-0.968x. The sorted rows now sit AT OR ABOVE their sibling
list.sort rows in every leg pair.

## Gates

- fix_sort 42/42 (0 mismatches)
- fix_sort2 90/90 (0 mismatches)
- bughunt_gcfix_slice 13/13 (cargo test --release)
- Custom 30-check differential probe (smi/big/mixed/bool/float/str/
  reverse/key/key=None/tuple/gen/range/str/dict inputs, TypeError +
  bad-kwarg exact texts, cmp error propagation, result mutability,
  50k/100k sorted()==copy+.sort()) — ALL-OK on antipythony AND
  CPython, outputs identical.

## Files

- crates/ap-run/src/builtins.rs (builtin_sorted boxed-snapshot arm
  + comment block)

## Notes / filed observations

- Pre-existing (NOT this leaf): module-exit path raises
  `OverflowError: Python int too large to convert to C ssize_t` on
  probes whose final statement sequence touches >2^63 ints (reproduced
  on the UNPATCHED binary at the base commit; exit-path int
  materialization bug). Probe scripts for this leaf route around it.
- The P08 rows' "noise band" reputation is real for the 1M row under
  load (0.955-1.117x spread across legs at load 9-11) — the 48KiB and
  131k rows are tight. The A/B same-data protocol is the discriminator;
  row-vs-CPython legs need a quiet window.
- list.sort_1M median dipped to 0.950x in one leg pair (CPython's
  list.sort is very fast at 1M); that row is a separate dispatch-floor
  story, unchanged by this leaf.
