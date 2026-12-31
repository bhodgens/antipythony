# gh #567 Stage-D unwrapped-int-key dict lever — A/B report (dict-lever leaf)

**Date:** 2026-12-28 · **Worktree:** /Volumes/tmp/apwt/dictd (branch `fix/567-stage-d`, base = origin/main @ 32e9764ac)
**Harness:** `.scratch/bench-dict-2026-12-28.py` (median-of-5 internal, checksummed), every run via `fence-run.sh`, `APX_CE_*` scrubbed, oracle `/opt/homebrew/bin/python3.14` (3.14.7).
**Host:** Apple M2 Ultra-class arm64, loadavg 11-20 (sibling cargo lanes present in every window, both sides equally).

## Verdict: GATE FAILED — lever under-delivers. Branch reverted to findings-only (no product change committed).

Gate required ≥5% geomean improvement with no phase regressing >2%. Measured best
estimate across two independent A/B windows: **−3.3% to −4.6% geomean** (negative =
improvement; ratio basis = antipythony ns/op ÷ CPython ns/op, so smaller is faster).
No phase regressed >2% (worst: lookup_miss +1.4% in the interleaved window). Clean,
green, and real — but short of the gate, so per the leaf contract the working-tree
changes were reverted and only this report is committed.

## Implementation attempted (all reverted; described for the record)

Four arms in the unwrapped-int-key family (D1.md read/store/delete-arm scope,
D2.md tri-state replay contracts, both existing kill switches respected):
1. **insert** — `methods::subscript_set` Dict arm: gate the existence probe
   (`contains_hashed`: one full state-lock + probe walk per store) on
   `dict_has_watchers`, since its only consumer is the watch event code.
2. **lookup_miss** — `dict_get_terminal`: Smi-band arm routing `.get` through
   `get_i64_raw_arm` (skips the full `ops::hash` Value dispatch).
3. **lookup_hit** — bytecode `Subscript` Smi arm: `get_i64_raw_unboxed` terminal
   before the boxed `get_hashed` preamble.
4. **delete** — `PyDict::smi_pop_arm`: Smi-key pop twin of `smi_get_arm`
   (bounded try_lock, pure i64 payload equality, generic-body commit sequence).

All byte-exactness checks passed (hand battery vs CPython: `-1`/`-2` keys,
`d[1.0]` collapse, KeyError text, del/reinsert, `True` keys); ap-run dict/enum
suites 140+ passed; ap-obj 162 passed; t5_npband/strdtype/numpyexec green;
`cargo fmt --all --check` clean.

## Measured A/B

Window methodology: `before_raw.json` = origin/main binary (3 runs) with its own
paired CPython oracle; `ab/after*_raw.json` = branch binary; final check =
fully interleaved B/A/B/A/B/A with one shared oracle
(`.scratch/ab/interleaved.json`). Per-phase cells are medians of the runs; both
sides reproduced within ≤5% run-to-run (worst spread: iterate 147.6→140.2 = 5.0%).

### Interleaved window (canonical, 3 runs/side, shared oracle)

| phase | BEFORE ns/op | AFTER ns/op | BEFORE ×CPy | AFTER ×CPy | Δ ratio |
|---|---|---|---|---|---|
| insert | 189.4 | 178.1 | 9.324 | 8.766 | −6.0% |
| lookup_hit | 198.4 | 191.5 | 8.859 | 8.551 | −3.5% |
| lookup_miss | 252.8 | 256.3 | 8.448 | 8.563 | **+1.4%** |
| iterate | 140.7 | 139.1 | 9.244 | 9.141 | −1.1% |
| delete | 160.2 | 149.2 | 10.128 | 9.430 | −6.9% |
| **geomean** | | | **9.184** | **8.884** | **−3.27%** |

### Window 1 (sequential, 3 runs/side, paired oracles)

| phase | BEFORE ns/op | AFTER ns/op | BEFORE ×CPy | AFTER ×CPy | Δ ratio |
|---|---|---|---|---|---|
| insert | 193.4 | 174.3 | 9.767 | 8.803 | −9.9% |
| lookup_hit | 194.6 | 193.1 | 8.459 | 8.396 | −0.7% |
| lookup_miss | 255.1 | 250.9 | 8.476 | 8.336 | −1.6% |
| iterate | 141.5 | 138.7 | 9.824 | 9.634 | −1.9% |
| delete | 160.5 | 146.9 | 9.849 | 9.012 | −8.5% |
| **geomean** | | | **9.251** | **8.824** | **−4.62%** |

(Second sequential leg with the post-window oracle measured −3.50%. All three
estimates < 5%.)

## Why the lever is structurally capped on this workload (measured, sampled)

`sample` profiles of the hot loops on both binaries show the module-body
bytecode lane spends its samples roughly:

- **~30-40% in global-name traffic, not dict ops**: every `s += d[k]` /
  `total += 1` iteration at module level pays `StoreGlobal` →
  `Frame::store_global`, whose per-store `scalar_*_family` consults +
  `PyString` hashing + globals-dict `PyDict::set` dominate the profile. This
  is the name-binding lane (gh #578 shape), not the dict probe.
- **~15-20% in `ForNext`/iterator dispatch** (pull machinery, `Option` wrap,
  Value mints).
- **The dict probe itself (`smi_get_arm`/`smi_set_arm`) is already the cheap
  part** after the gh #358/#359 smi terminals: one bounded try_lock + pure
  payload probe ≈ 15-25 ns of the ~140-260 ns/op rows. The four arms above
  shave 8-16 ns on insert/delete and single digits on the lookup rows — real
  but bounded by what remains outside the probe.
- The remaining ~8-10× vs CPython is the interpreter-loop floor plus the
  per-access `Mutex` on `DictState` (the D2 reader-gate/descriptor work), which
  this leaf deliberately did not attempt (sound wiring touches every mutator
  site; out of a 2h leaf budget, and the repo's own record rejects the
  epoch-only shortcut as UB).

## Honest conclusions

1. The Stage-D *cheap* arms (watcher-gated existence probe, Smi-band
   `.get`/subscript terminals, raw pop arm) buy **~3-5% geomean** on this
   harness — positive, byte-exact, but below the ≥5% gate. Reverted per
   contract; the numbers above are the resumption record.
2. To move this band ≥5%, the next lever must attack the shared floor the
   profile pins: (a) the reader-gate/published-descriptor probe (D2 proper,
   removes the per-access mutex), or (b) the module-lane `StoreGlobal` +
   scalar-family consult tax, which is ~a third of these rows and is not
   dict-probe work at all.
3. Artifacts: `.scratch/ab/interleaved.json` (interleaved raw runs + oracle),
   `.scratch/before_raw.json`, `.scratch/cpython_raw.json`, `.scratch/ab/`
   (after legs + second oracle window). Binaries: BEFORE = origin/main
   release build in `/Volumes/tmp/aptarget/dictd-before`, AFTER = branch build
   in `/Volumes/tmp/aptarget/dictd` (both retained for re-verification).

## Reproduction

```
bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh \
  /Volumes/tmp/aptarget/dictd-before/release/antipythony run .scratch/bench-dict-2026-12-28.py
bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh \
  /Volumes/tmp/aptarget/dictd/release/antipythony run .scratch/bench-dict-2026-12-28.py   # branch build, pre-revert
```
