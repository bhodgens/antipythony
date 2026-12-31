# Bughunt report — object storage, garbage collection, concurrency

**Scope:** `crates/ap-obj`, `crates/ap-gc`, `ap-sched` (`crates/ap-run/src/scheduler.rs`)
plus `runtime_state` / `gcsupport` plumbing.
**Revision under audit (HEAD):** `1ed079e011ececaebe07c5d1e928438beb1c7e98`
(worktree `bughunt-20261201-round2/objects`, clean, detached).
**Base revision:** `7a6d1365`. **Window:** the two weeks preceding HEAD (915 commits
touching 23 in-scope files, +3556/-305).
**Method:** READ-ONLY source inspection. No cargo, build, test, interpreter, or
resource-exhaustion probe was run. Every finding below is source-only and carries
"no live probe was run." Nothing was edited, committed, or pushed; no `gh` call.
**Dedupe:** findings were checked against the 70 open issues in `/tmp/open-issues.json`.
None duplicates a filed issue; matches are noted inline. This report partially
retires the coverage debt tracked by issue **#134** (objects scope never audited).

Severity is the auditor's. Items marked **VERIFIED** were re-read by the parent at
the exact cited lines in the pinned worktree.

---

## HIGH

### H1. `sys.intern()` / `input()` / str-error paths abort the process on a lone-surrogate `str` — VERIFIED
**File:line (HEAD):** `crates/ap-obj/src/ops.rs:593-598` (fence at
`crates/ap-obj/src/value.rs:291-299`).
**Trigger:** any unguarded `ops::to_str` / `py_str_of` caller receiving a `Value::Str`
whose repr is `Wtf8` (a lone surrogate, e.g. `chr(0xd800)`). Confirmed live paths:
`crates/ap-run/src/builtins.rs:4240` `sys.intern(chr(0xd800))` and the `input()` prompt
arm both call `py_str_of`, whose scalar fallback at `builtins.rs:270` is
`ap_obj::ops::to_str(v)`.
**Evidence:**
```
ops.rs:593  pub fn to_str(v: &Value) -> Result<String, PyException> {
ops.rs:595      Value::Str(s) => Ok(s.as_str().to_string()),   // <- calls as_str
value.rs:291 pub fn as_str(&self) -> &str {
value.rs:294     StrRepr::Wtf8(_) => panic!("B2/F1: PyString carries a lone surrogate ..."),
```
`py_str_of` (`builtins.rs:42`) only special-cases containers / UserClass / Type /
UserInstance; a bare surrogate `str` falls through to `builtins.rs:270`
`ap_obj::ops::to_str(v)` → `as_str()` → `panic!`. The panic is a Rust abort of the
interpreter process, not a Python exception.
**Provenance:** NEW. The `Wtf8` repr and the `as_str` panic branch landed in this
window (new `crates/ap-obj/src/wtf8.rs`); the fence is incomplete — `print`, `str()`,
`format` were guarded, `to_str`/`py_str_of` were not.
**Fix:** make `ops::to_str` return the WTF-8 carrier (route through `ops::to_wtf8` /
`as_str_opt`) for the `Wtf8` arm, and audit every `ops::to_str` / `py_str_of` caller
(`intern`, `input`, `exc_hier` strerror, `exports_errtb`) for the same guard.
**Coverage:** no live probe was run.

### H2. GC seed-skip for capsules and transient-CE payloads is unsound when the object's only strong ref is a frame local — VERIFIED
**File:line (HEAD):** `crates/ap-gc/src/gcmod.rs:1033-1038, 1053-1059, 1067-1077`;
falsifying root feed at `crates/ap-run/src/gcsupport.rs:1945-1951`.
**Trigger:** a registered `Opaque`/`PyCapsule` object, or any object ever projected
through a CE handle (`ap-ce/src/value_conv.rs` → `transient_ce_note`), held only by a
Python frame local / native stack temporary and not stored in a root dict or module
namespace.
**Evidence:**
```
gcmod.rs:1019-1023  // seed loop: an entry seeds iff sc > internal + 1
gcmod.rs:1054-1056  if is_capsule(&t.value) { continue; }
gcmod.rs:1057-1059  if transient_ce_fronted(*addr) { continue; }
gcsupport.rs:1945   fn weakbridge_frame_values() -> Vec<Value> {
gcsupport.rs:1950       Vec::new()   // <- frame locals are NOT enumerated as roots
```
The subtract-refs seed is the **only** mechanism that catches "live frame, native
stack temporary" (the module header says so at `gcmod.rs:9-16`); frame locals are not
otherwise fed as roots. Skipping the seed for capsules / CE-fronted objects removes
that catch for exactly those objects. The in-code justification (`gcmod.rs:1024-1050`)
argues capsules can't participate in cycles and are only reachable through roots — but
that does not cover a capsule referenced solely by a frame local.
**Impact:** premature finalization / deregistration of a still-referenced object
(destructor or `__del__` fires early). The Arc keeps memory alive, so this is a
liveness/finalization defect, not a use-after-free.
**Provenance:** NEW (introduced with the L10-S2 capsule/weakref tiers in this window;
base contains neither symbol).
**Fix:** do not skip the seed outright. Either enumerate live frame locals in
`weakbridge_frame_values`, or gate the skip on an independent liveness proof, or key
the transient set on object identity with an explicit release on handle-refcount drop.
**Coverage:** no live probe was run.

### H3. Scheduler panic path never sets the done flag → `Thread.join()` hangs forever — VERIFIED
**File:line (HEAD):** `crates/ap-run/src/scheduler.rs:669-681` (`finalize_done` body
`:690-704`); contrast `finalize_failed` `:708-722`.
**Trigger:** any Rust panic propagating out of a task fiber body before the body's own
`mark_done(self_addr)` at `crates/ap-run/src/threading.rs:972` (e.g. a panic inside
`call_value_pub` / `invoke_excepthook` / the pre-target timer wait). `run_slice`
catches it at `:657` and calls `finalize_done`.
**Evidence:**
```
scheduler.rs:669  Err(_panic) => { ... finalize_done(task, Some(fiber)); }   // :680
scheduler.rs:690  fn finalize_done(...) {
scheduler.rs:694      task.state.store(TaskState::Done ...);
scheduler.rs:702      crate::threading::notify_join_waiters();
                      // NO mark_done_pub  <-- the done ATOM is never flipped
scheduler.rs:713  crate::threading::mark_done_pub(task.spec.addr);   // finalize_failed DOES it
```
`mark_done` (`threading.rs:451-465`) sets the `done` atom that is the join predicate;
`notify_join_waiters` only wakes the CV, and the parked joiner re-checks the still-false
predicate. The comment at `scheduler.rs:670-672` claims the panic branch "completes the
registry protocol (done flip + wake joiners)" — the flip is missing.
**Provenance:** NEW (file did not exist at base).
**Fix:** call `finalize_failed(task)` on the panic branch, or add the idempotent
`mark_done_pub(task.spec.addr)` to `finalize_done`.
**Coverage:** no live probe was run. Requires a Rust-level panic (not a Python raise),
so it is an abnormal-path liveness bug.

### H4. `steal_half_from` holds two queue mutexes in victim-then-self order — AB/BA deadlock — VERIFIED
**File:line (HEAD):** `crates/ap-run/src/scheduler.rs:388-407` (locks `:389`, `:395`);
caller `:527`.
**Trigger:** ≥2 workers with empty own queues and ≥2 queued tasks on each other's
queues. Worker A locks queue B then queue A while worker B locks queue A then queue B.
Reachable under any `Thread.start()` burst.
**Evidence:**
```
scheduler.rs:389  let mut v = victim.inner.lock()...;      // victim lock
scheduler.rs:395  let mut mine = self.inner.lock()...;     // self lock, held WITH victim
scheduler.rs:527  p.queues[qidx].steal_half_from(victim);
```
Classic two-lock inversion; the pool can wedge.
**Provenance:** NEW.
**Fix:** never hold both — pop the victim's tail under only the victim lock into a local
`Vec`, release, then lock self and push; or impose a global queue-index lock order.
**Coverage:** no live probe was run.

---

## MEDIUM

### M1. `transient_ce_clear()` has no caller — unbounded table growth + permanent seed-skip poisoning — VERIFIED
**File:line (HEAD):** definition `crates/ap-gc/src/gcmod.rs:2096-2101`; re-export
`crates/ap-gc/src/lib.rs:54`. Repo-wide grep returns exactly these two hits — no call
site.
**Trigger:** every CE projection of an `Opaque` payload inserts the target address
(`transient_ce_note`, `gcmod.rs:2073`); entries are never removed.
**Evidence:** doc comment at `gcmod.rs:2094-2095` asserts "called at each collect
sweep"; the assertion is false at HEAD. Consequences: (1) unbounded `HashSet` growth;
(2) a stale address permanently suppresses seeding, so if the Arc address is recycled
by a new live object held only by a frame local, that successor is wrongly
seed-skipped (same failure mode as H2).
**Provenance:** NEW.
**Fix:** call `transient_ce_clear()` from the sweep, or key the table on the handle
address and drop entries when the emulated handle refcount returns to baseline.
**Coverage:** no live probe was run.

### M2. `flush_pending`'s `FLUSHING` gate silently drops a detached batch on re-entry — VERIFIED
**File:line (HEAD):** gate `crates/ap-gc/src/gcmod.rs:430-432`; detach
`:295-310` (`gc_register`) and `:386-393` (`flush_all_pending`); collect order
`:1350-1355`.
**Trigger:** an allocation-triggered auto-collect (the ladder lives inside
`flush_pending`) while a worker has ≥ `PENDING_BATCH` (2048) registrations queued;
`gc_bridge_drain()` at `gcmod.rs:1355` calls `gc_register` per drained object on the
collecting thread while `FLUSHING` is still true, the batch boundary is crossed, and
`flush_pending` returns early — the detached rows are dropped.
**Evidence:**
```
gcmod.rs:308  if let Some(batch) = batch { flush_pending(&batch); }
gcmod.rs:430  if FLUSHING.with(|f| f.get()) { return; }   // batch already taken -> lost
gcmod.rs:1350 flush_all_pending();
gcmod.rs:1355 crate::gc_bridge_drain();
```
**Impact:** drained objects become invisible to the collector (leaked cycles,
never-fired `__del__`, `gc.get_objects` under-count).
**Provenance:** NEW (ledger + gate added in this window).
**Fix:** on re-entry re-queue the batch onto `PENDING` instead of dropping, or take the
batch only after winning the `FLUSHING` token, or drain workers before
`flush_all_pending`.
**Coverage:** no live probe was run.

### M3. `FLUSHING` / `COLLECTING` thread-local gates are not cleared on unwind — VERIFIED
**File:line (HEAD):** `FLUSHING` set `crates/ap-gc/src/gcmod.rs:433`, cleared only at
`:522`, `:533`, `:559`; `COLLECTING` set `:1339`, cleared `:1341` with no unwind guard.
**Trigger:** a `__del__` / capsule destructor / `gc.callback` that panics during a
collect. After unwind, `COLLECTING` stays true so every later `collect_gen` on that
thread returns 0, and `FLUSHING` stays true so every later `flush_pending` returns
early — silent, permanent GC/registration disable on that thread.
**Evidence:** `collect_gen_guarded` runs user finalizers (`:1537-1540`) between the
set and the clear; a panic skips the clear.
**Provenance:** NEW.
**Fix:** RAII drop-guard for both flags (or `catch_unwind` + clear in all paths).
**Coverage:** no live probe was run.

### M4. Compensation-lane spawner overshoots the temp-worker cap — VERIFIED
**File:line (HEAD):** `crates/ap-run/src/scheduler.rs:773-793`; counter increment
`:510`.
**Trigger:** ≥2 concurrent `ParkGuard::new()` calls both load the same stale
`TEMP_WORKERS` value (it is only incremented asynchronously inside `worker_main` at
`:510`), compute the same `want`, and spawn the same `cur..want` index range —
duplicate `ap-temp-{i}` names and up to concurrency×cap temp workers, defeating
`APX_COMP_CAP`.
**Evidence:** `:775 let cur = TEMP_WORKERS.load(...);` then `:780 for i in cur..want`
with no reservation.
**Provenance:** NEW.
**Fix:** atomically reserve the slots (CAS `TEMP_WORKERS` to `want`) before spawning,
and have the spawned worker not re-increment.
**Coverage:** no live probe was run.

### M5. `default_repr` dict-view fallback re-locks `self.attrs` while the first guard is held — self-deadlock (latent) — VERIFIED
**File:line (HEAD):** `crates/ap-obj/src/object.rs:301-334` (re-lock at `:325-328`).
**Trigger:** a dict-view Opaque whose `<dict>` attr is absent or not a `Value::Dict`.
Today the only `<payload>`-only creator is `make_dict_view_of(..., None)` (dead code,
`#[allow(dead_code)]`), so it does not fire now — but the pattern is the exact one the
codebase already fixed in `hash.rs:121-135`.
**Evidence:**
```
object.rs:301  let items = self.attrs.lock()...get(&"<dict>")...   // guard lives to end of stmt
object.rs:324      .unwrap_or_else(|| {
object.rs:325          self.attrs.lock()...                       // re-lock SAME non-reentrant Mutex
```
**Provenance:** NEW (dict-view back-pointer landed in this window).
**Fix:** split into two statements so the first guard drops before the second lock.
**Coverage:** no live probe was run.

---

## LOW

### L1. `is_pool_worker()` tests the global pool, not thread-local state — VERIFIED
`crates/ap-run/src/scheduler.rs:117-119` returns `POOL.get().is_some()`; used at
`threading.rs:982` as the sole gate for the end-of-body census uninstall. Once the pool
initializes it returns true on *any* thread, so a non-pool caller's uninstall is
skipped. Latent today (the legacy direct-call path is unused) but contradicts the
documented contract (`:112-115`). Fix: back it with a `thread_local!` set in
`worker_main`. NEW.

### L2. Ledger projection inconsistencies
`crates/ap-gc/src/gcmod.rs`: `gc_tracked_len` (`:562-569`) double-counts a
re-registered address (pending row + registry row); `get_object_by_addr` (`:1861-1863`)
clones a dead pending row's `Value`, bumping its strong count and defeating the
dying-young shortcut (`:485`); `pending_contains` (`:352-357`) is an O(batch) linear
scan per untracked edge. NEW, low impact. No live probe was run.

### L3. Lock-order inversion between `FROZEN` and `REG_STATE` (latent ABBA)
`crates/ap-gc/src/gcmod.rs:1446-1447` (FROZEN→REG_STATE) vs `:1600-1608`
(REG_STATE→FROZEN, re-locking FROZEN per registry entry). Not reachable at HEAD
(serialized by the COLLECT mutex; `freeze`/`unfreeze` never hold both), but a hazard
for future callers. **PRE-EXISTING** (both orderings exist at base). No live probe was
run.

### L4. `int::pow` truncates the exponent with `e as u32` — silently wrong result — VERIFIED
`crates/ap-obj/src/int.rs:365,369` (`b.pow(e as u32)`); reachable via `ops.rs:266`
`x.pow(&y).expect(...)` for `BinOp::Pow`. `2 ** 4294967296` → `e as u32 == 0` →
returns `1`; CPython raises `MemoryError`. **PRE-EXISTING** (the `pow` body is
untouched by the `7a6d1365..HEAD` diff — confirmed via `git diff`; introduced earlier).
Not filed. Fix: reject `e >= 2^32` (return `None`) instead of the cast.
No live probe was run.

### L5. `worker_stack_bytes` left-shift is unchecked against overflow
`crates/ap-run/src/scheduler.rs:451-457`: `mb.max(4) << 20`. `APX_WORKER_STACK_MB`
above ~2^44 panics in debug / wraps in release. Trusted env knob. NEW, low.

### L6. `gc_gate` hook install changed to first-install-wins (`OnceLock`) — VERIFIED
`crates/ap-obj/src/gc_gate.rs:29-34` (`HOOK`) and `:43-48` (`FREE_HOOK`): a second
`set_hook` is silently ignored. Safe under the documented single-hook invariant;
hazard only if a test/bench binary installs two different hooks. NEW.

### L7. Dead park-table bookkeeping
`crates/ap-run/src/scheduler.rs`: `ParkKey::Join` is registered (`threading.rs:1081`)
but never drained; `ParkKey::TimerCancel` / `DaemonDrain` are never used; `Task.park_seq`
(`:276`, set `:739`) is never read. A joiner that dies mid-wait leaks a stale row keyed
by a recycled flag address. NEW, no correctness failure observed. No live probe was run.

### L8. `drain_into` has the same self-then-dst lock inversion (dead code)
`crates/ap-run/src/scheduler.rs:408-417` locks `self.inner` (`:409`) then `dst.push`
(locks `dst.inner`, `:413`). No in-tree caller. NEW, latent.

---

## Files reviewed (all at HEAD `1ed079e0`)

ap-gc: `src/gcmod.rs`, `src/lib.rs`, `src/rootscan.rs`, `src/weakbridge.rs`,
`tests/gc_invariants.rs`, `tests/capsule_seam.rs`.
ap-obj: `src/dict.rs`, `src/int.rs`, `src/object.rs`, `src/hash.rs`, `src/namehash.rs`,
`src/value.rs`, `src/ops.rs`, `src/markers.rs`, `src/str_repr.rs`, `src/wtf8.rs`,
`src/gc_gate.rs`, `src/lib.rs`.
ap-run: `src/scheduler.rs` (full), `src/threading.rs` (905-985, 444-473, 1888-1917,
1075-1085), `src/gcsupport.rs` (1940-1958), `src/builtins.rs` (42-270, 4232-4249),
`src/capsules.rs`, `src/threading_call.rs`.

## Verified sound (no finding)

`int.rs` `to_bytes_exact` / `from_bytes_exact` limb arithmetic and the one
`unsafe { slice::from_raw_parts }` (bounds- and alignment-correct); `dict.rs`
`resize_to`/`reserve` load accounting and the `str_key_hash` −1→−2 remap matching
`PyString::py_hash`; `namehash.rs` Eq/Hash consistency; `wtf8.rs` `push_cp`/`decode_at`
(no valid-UTF-8 false positive); `object.rs` `PyObject::drop` `notify_free` address key
vs `Arc::as_ptr`; `lib.rs` `BRIDGE_DRAIN` `OnceLock<fn()>` conversion; `rootscan.rs`
changes are SAFETY-comment-only.

## Unreviewed risk areas

- Runtime mutex-poisoning recovery in `ap-run` outside the scheduler (threading tables,
  `runtime_state` rows) — not exhaustively swept.
- CE bridge internals (`ap-ce`) except the `value_conv`/`state` seams referenced above
  (covered by the separate ce report).
- AOT / wasm lowering of the same object/GC paths — out of scope here.
- No live probe, build, or test was run anywhere in this audit; every "would fail"
  claim is a source argument, not an observed failure. The two HIGH scheduler findings
  (H3, H4) and the GC HIGHs (H1, H2) are the ones worth reproducing first under a
  quiet-window run.

## Provenance notes

- New in window (per `git log 7a6d1365..HEAD` / file existence): all of `scheduler.rs`,
  `wtf8.rs`, `namehash.rs`, the `gcmod.rs` ledger/FLUSHING/COLLECTING/transient-CE
  machinery, the capsule seed-skip, the `value.rs` `Wtf8` panic branch, `gc_gate.rs`
  `OnceLock` conversion, `object.rs` dict-view back-pointer.
- Pre-existing (not in window): `int.rs` `pow` cast (L4), `popitem` index-table edge,
  `FROZEN`/`REG_STATE` ordering (L3).
