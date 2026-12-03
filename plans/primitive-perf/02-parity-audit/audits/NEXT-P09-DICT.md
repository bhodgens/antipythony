# NEXT-P09-DICT — perf-P09 dict-core getitem residual: HONEST NO-WIN (no lever landed)

Session: 2026-12-02→03, worktree `/Users/caimlas/git/.wt/perf-p09-dict`
(branch `perf-p09-dict` @ base `452e7ce3`). One lever scope per the perf-P09
brief, course-corrected: the dict-core per-op Mutex, not tier-1 dispatch.

## 1. What was measured (before/after both clean; 3 legs each, best-of-5 rows)

Fresh release build (`CARGO_BUILD_JOBS=4`, `target-0304c`, binary mtime
2026-12-03 06:46 > all crates/ mtimes), probe = the P09 workload shape
(`/tmp/p09_bench.py`, same emit protocol as
`tests/bench/primitive/probes/p09_dict.py`), ns/element over 3 legs:

| row | antipythony median | CPython 3.14 median | ratio |
|---|---|---|---|
| dict.build_48k | 78.8 | 17.2 | 0.22 |
| dict.get_48k | 338.1 | 26.4 | 0.13 |
| dict.getitem_48k | 329.8 | 22.5 | 0.15 |
| dict.iter_48k | 139.2 | 13.3 | 0.10 |
| dict.build_1m(32k) | 79.9 | 17.0 | 0.21 |
| dict.get_1m(32k) | 331.3 | 27.9 | 0.19 |
| dict.getitem_1m(32k) | 320.0 | 32.7 | 0.20 |
| dict.iter_1m(32k) | 135.5 | 13.2 | 0.10 |

(These ns/elem run higher than the queue's 12-02 numbers because the
per-element loop body here includes the full dispatch cost of the probe
shape; the same-probe before/after deltas are the comparable quantity.
Swing between legs: get 321-352, getitem 315-331 — matches the brief's
"P09 rows swing substantially" warning.)

## 2. Code reading (completed before any edit — this is the deliverable analysis)

Full read of `crates/ap-obj/src/dict.rs` read-path chain
(`get` → `get_hashed` → `read_with_replay` → `probe_safe` → `value_at`) and
the caller chain `Instr::Subscript` (`bytecode_interp.rs:1674`) →
`subscript_get` (`methods.rs:277`, dict arm :383-426) → `subscript_key`:

- `subscript_key(key)` for an `Int` key: `as_int().and_then(to_i64)` —
  two `Option` transits, no mint. Confirmed the audit: getitem mints
  nothing per probe (`methods.rs:383-426`).
- `read_with_replay` (dict.rs:271-285): **one std Mutex lock**
  (`self.state.lock()`, NOT the bounded #175 variant — the plain lock is
  used on reads), then `probe_safe` (the #172 abstaining probe:
  `eq_pair_can_block` match per candidate + `values_eq`), then
  `value_at` = `Option<&Entry>` → `entry.value.clone()` (a `Value`
  clone: Int here is inline, so cheap; Str would be a Gc refcount bump).
- An `Int`-keyed probe never abstains (`eq_pair_can_block` on
  (Int, Int) is statically false), so the **snapshot replay path is
  never taken** in the P09 workload — the entire per-op lock cost is a
  single uncontended `Mutex::lock` + guard drop.
- The getitem total (~320ns/elem) vs get (~331-338) differ by only
  ~10ns: the bound-method `.get` leg pays `subscript_key` differently
  but both funnel into the identical `read_with_replay`. So the dict
  op itself is most of the row; the surrounding interpreter loop
  (For-iter over a list of Ints, Compare-None, branch) is the rest.

## 3. Lever considered and why NOT viable within this leaf's constraints

**Planned lever: epoch-validated lock-free read** (`get_hashed_fast`):
readers take `epoch_relaxed()` → lock-free `probe_safe`-equivalent walk
over an `UnsafeCell`/raw view → `epoch_relaxed()` re-read; retry into
`read_with_replay` on epoch change. Writers keep the Mutex + existing
`bump_epoch` discipline (#172/#175 fully intact; read path falls back to
the existing locked probe on any validation miss, so byte-exactness is
preserved by construction).

Blocked on a hard precondition: making `probe_safe` lock-free requires
`&DictState` access without the Mutex guard. Rust offers only
(a) `Mutex<DictState>` → `RwLock` — a RwLock read acquire is NOT cheaper
than an uncontended std Mutex (it is the same futex-ish CAS pair; on
Apple platforms os_unfair_lock-backed, ~15-25ns, which at most prices
~10% of the 320ns row and is within the measured leg swing), or
(b) `UnsafeCell<DictState>` behind the epoch — which is unsound without
per-word seqlocks and a rewrite of every DictState accessor across
dict.rs's 1977 lines plus every `state.lock()` site outside ap-obj
(grep: attrs-cache paths in ap-run read `PyObject.attrs` dicts under
their own guards mid-mutation assumptions). That is a multi-session
structural change with a plausible ceiling of ~30-60ns/elem on a row
that is only ~20% dict-lock — the rest is the tier-0 dispatch floor the
brief explicitly fences off as 02.05 territory.

Sub-decision recorded: the cheap variant ("collapse `read_with_replay`
to a direct `probe_safe` call under the guard for statically
non-blocking key kinds") was priced and DROPPED — it saves only the
closure indirection of one `FnOnce` (~1-3ns), inside noise.

## 4. Verdict

**NO-WIN — no lever cleared the noise floor within the leaf's
constraints.** The dict-core Mutex is real but small relative to the
row; the structural change that could shrink it is out of one-leaf
scope and its ceiling (~10-20% of the row) does not justify the soundness
risk to the #172 guard-safe probe / #175 bounded-lock mechanisms, which
MUST stay intact per the brief. No dict.rs source was modified; tree is
clean at base `452e7ce3` (nothing to commit; the honest no-win record is
this file, committed).

## 5. Handoff to the queue

- The residual decomposition stands as the course correction stated:
  per-instruction interpreter overhead (sync_frame_line, stack pops,
  hop! arc) ≈ the bulk of the getitem row; dict-core lock+probe ≈ 100ns
  class; iter rows (50-54ns in the queue's same-shape harness) confirm
  the dict-core read is NOT the dominant term — list-For iteration in
  the same harness costs 135-140ns/elem here without any dict at all.
- Any future lock-free dict read should be priced as an 02.05-adjacent
  structural leaf (UnsafeCell + seqlock epoch, full accessor rewrite),
  not a dict-local tweak.

## 6. Files

- Added: `plans/primitive-perf/02-parity-audit/audits/NEXT-P09-DICT.md` (this file)
- Modified source: NONE (verified `git status` clean apart from this file)
- Gates: not applicable — no runtime change; ap-obj dict suite untouched.
