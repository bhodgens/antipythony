# gh #567 D2 reader-gate dict lever — A/B report (dict-lever leaf, round 2)

**Date:** 2026-12-29 · **Worktree:** /Volumes/tmp/apwt/dictd2 (branch `fix/567-d2-readgate`,
base = origin/main @ a99e91da2; implementation commit 5f0afc61a — committed ON THE
BRANCH ONLY, nothing to main).
**Harness:** `.scratch/bench-dict-2026-12-28.py` (median-of-5 internal, checksummed),
every run via `fence-run.sh` (RC=0 all runs), `APX_CE_*` scrubbed except
`APX_CE_D2_READGATE` on the AFTER legs.
**Oracle:** the A/B basis is origin/main itself (the leaf gate is vs origin/main
geomean, not vs CPython; CPython reference rows from perf-dict-findings.md still hold:
the whole band stays ≈0.10-0.12x).
**Host:** Mac14,14 arm64 24-core, loadavg 4.9-9.3 during the windows (lighter than
the dictd round; sibling lanes quiet in the final windows).

## Verdict: GATE FAILED — lever under-delivers. Honest negative; implementation kept
on the branch behind the default-OFF `APX_CE_D2_READGATE` flag (no product posture
change; origin/main untouched).

Gate required ≥5% geomean improvement with no phase regressing >2%. Measured across
**three independent windows** (1 sequential + 1 fully interleaved 3-run-pair + 1
sequential 3-run-pair): best estimate **−2.9% geomean**, and **insert regressed
+3.0-4.0% in two of three windows** — failing BOTH gate legs.

## Measured A/B (median ns/op per phase; delta = (AFTER−BEFORE)/BEFORE, negative = faster)

### Window 1 (sequential, 1 run/side)

| phase | BEFORE | AFTER | Δ |
|---|---|---|---|
| insert | 184.0 | 191.2 | **+3.95%** |
| lookup_hit | 192.5 | 187.5 | −2.58% |
| lookup_miss | 267.9 | 248.8 | −7.10% |
| iterate | 136.3 | 134.5 | −1.29% |
| delete | 163.9 | 170.1 | **+3.79%** |
| **geomean** | 184.2 | 182.8 | **−0.73%** |

### Window 2 (fully interleaved B/A ×3, medians)

| phase | BEFORE | AFTER | Δ |
|---|---|---|---|
| insert | 182.8 | 188.4 | **+3.05%** |
| lookup_hit | 196.8 | 191.3 | −2.77% |
| lookup_miss | 263.8 | 248.8 | −5.70% |
| iterate | 138.7 | 134.3 | −3.18% |
| delete | 165.9 | 167.7 | +1.06% |
| **geomean** | 185.3 | 182.4 | **−1.56%** |

### Window 3 (sequential, 3 runs/side, medians)

| phase | BEFORE | AFTER | Δ |
|---|---|---|---|
| insert | 177.6 | 180.1 | +1.42% |
| lookup_hit | 190.7 | 185.1 | −2.92% |
| lookup_miss | 257.2 | 241.9 | −5.94% |
| iterate | 137.1 | 129.0 | −5.90% |
| delete | 162.1 | 160.6 | −0.92% |
| **geomean** | 180.9 | 175.6 | **−2.89%** |

Reproduction within the ≤5% window discipline: windows agree on the SHAPE
(lookup_miss/iterate/lookup_hit improve 2.6-7.1%; insert/delete regress 0-4%)
and the geomean estimate marches −0.7% → −1.6% → −2.9% — directionally real but
nowhere near ≥5%, and the insert regression alone voids the no->2%-regression leg.

## What was implemented (5f0afc61a, flag-gated OFF)

Census first: the per-access lock is `PyDict.state: Mutex<DictState>` (dict.rs).
EVERY read pays it — `read_with_replay`'s full lock, the smi/get-i64 arms'
`try_lock`, `lock_state_bounded` per iterator pull — even on pure-Smi shapes where
the equality terminal provably cannot run user code (#172/#175 structural proofs).
The repo's own Stage C DESIGN NOTE rejects epoch-only raw reads as UB (racing
`Vec` realloc / torn reads), so the sound shape implemented is a **reader-gate**:

- Per-dict `read_gate: AtomicU64` (WBIT writer flag = bit 62, reader count low
  bits) + `gate_state: AtomicU64` publishing the `&DictState` address.
- Readers (`smi_get_arm_gated`, `get_i64_raw_unboxed_gated`, gated iterator
  pulls): `fetch_add(Acquire)`; WBIT on the returned pre-word → bounce to the
  exact locked path; else probe through the published pointer, `fetch_sub(Release)`.
- Writers (smi_set_arm, set_hashed_generic, insert_many_hashed, pop_hashed,
  popitem): under the Mutex, time-bounded WBIT drain (bounded because a
  stale-registered reader reads a complete pre-mutation state the epoch contract
  discards — Mutex-only progress is preserved), publish the state pointer,
  mutate, `bump_epoch` (Release), clear WBIT LAST. pop paths never publish and
  release via `GateRelease` RAII (their guard-released replays run user `__eq__`).
- Iterator pulls: gated serve requires size AND epoch match; epoch drift
  (del+reinsert size restoration) falls to the locked body ONCE (its under-guard
  re-stamp absorbs the drift; slot identity across a shrink/compaction is only
  epoch-clean). Pull returns the SERVED slot (hole-skip accounted — the
  double-yield bug this caught is pinned by dict_cursor_exact).
- Flag-off: fields mint zeroed; every gate call sits behind a OnceLock bool
  short-circuit; the Mutex remains the only synchronization on every path.

## Why the lever is capped on this workload (measured, consistent with dictd)

1. **The gated arms only de-lock reads; writes keep Mutex + drain.** insert/delete
   are write phases — they not only keep the lock, they now pay the drain CAS on
   every mutator entry (+1-4% measured). The win arm (lookup_miss, −5.7-7.1%)
   rides the gate, but misses still walk the whole probe chain to DKIX_EMPTY.
2. **lookup_hit on this harness is already served by the gh #358/#359 Stage C
   probe-cache ladder** (TLS row validated by epoch, no Mutex) — the D2 gate adds
   nothing to the row-hit shape, so its ceiling is the miss/iterate rows only.
3. **iterate improves ≤5.9%** because the per-pull lock was already
   `lock_state_bounded` (spin-bounded try_lock, uncontended ≈ 15-25 ns) — the
   gate replaces an uncontended lock, not a contended one. Single-threaded, an
   uncontended `os_unfair_lock`-backed Mutex lock+unlock is ~11 ns; the gate's
   fetch_add+fetch_sub pair is ~8-12 ns. The recoverable delta per op is
   single-digit ns against a 130-260 ns/op row — structurally <3% per phase.
4. The dominant floor remains what dictd pinned: ~30-40% global-name traffic
   (StoreGlobal + scalar-family consults) and the interpreter-loop floor — not
   dict-probe locking.

## Gates (all run SERIALIZED, scrubbed env, release)

| suite | flag OFF | flag ON (APX_CE_D2_READGATE=1) |
|---|---|---|
| ap-obj (all 17 binaries, 162 tests) | 162 passed; 0 failed | 162 passed; 0 failed (no hangs) |
| dict_cursor_exact (D1 pins) | 13/0 | 13/0 |
| dict_smi_terminal | 11/0 | 11/0 |
| cpython_differential | 25/0 | 25/0 |
| issue172_dict_reentrancy | 5/0 | 5/0 |
| issue175b_popitem | 7/0 | 7/0 |
| gh638_dict_user_eq_differential | 14/0 | 14/0 |
| t5_strdtype_differential | 11/0 | 11/0 |
| t5_npband_differential | 10/0 | 10/0 |
| cargo fmt --all --check | clean | — |

Flag-on debugging surfaced and pinned three real correctness hazards (all fixed,
all covered by the flag-on runs): recursive never-published fallback (self-tail
call), del+reinsert size-restoration double-yield (gated pull must return the
served slot, not advance by one), and a leaked-WBIT drain spin (time-bounded
drain + RAII release on every retry-loop exit). The pre-commit unsafe gate
required `ALLOW_UNSAFE_COMMIT=1` + the `[unsafe-ok: …]` tag (3 unsafe sites,
each with a SAFETY block; the entire mechanism is kill-switched OFF by default).

## Honest conclusions

1. **The D2 reader-gate as priced does NOT clear the ≥5% geomean bar on the
   checked-in harness** — best window −2.9%, and the write-side drain cost makes
   insert/delete regress up to +4%. Both gate legs fail. Reverted to
   findings-only on the product posture: the branch keeps the flag-gated
   implementation for the record and any future multi-threaded (contended)
   reconsideration, but nothing lands on main.
2. The remaining dict-band floor is NOT the read lock (single-threaded
   uncontended lock ≈ gate cost). The next real levers are the ones dictd
   already priced: (a) the module-lane StoreGlobal + scalar-family consult tax
   (~30-40% of these rows), (b) routing the default posture through the fast AOT
   lane. A dict-probe-shaped lever cannot move this band ≥5% alone.
3. Artifacts: `.scratch/dictd2/interleaved_raw.json` (window 2, all 6 runs),
   `.scratch/dictd2/window3_raw.json` (window 3). Binaries: BEFORE =
   origin/main release at `/Volumes/tmp/aptarget/dictd2-before/release/antipythony`;
   AFTER = branch 5f0afc61a release at `/Volumes/tmp/aptarget/dictd2/release/antipythony`.

## Reproduction

```
bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh \
  /Volumes/tmp/aptarget/dictd2-before/release/antipythony run .scratch/bench-dict-2026-12-28.py
APX_CE_D2_READGATE=1 bash ~/.hermes/skills/software-development/antipythany/scripts/fence-run.sh \
  /Volumes/tmp/aptarget/dictd2/release/antipythony run .scratch/bench-dict-2026-12-28.py
```
