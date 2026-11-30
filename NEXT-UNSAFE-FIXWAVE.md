# Unsafe-soundness fixwave — session record (2026-11-28)

Worktree: ~/git/anticoagulant-unsafefix, branch fixwave-unsafe-soundness,
commit 8af9b9f (parent f11795d). Main checkout untouched (93 staged files
from siblings left alone).

## All 7 UNSOUND findings fixed

1+2. select negative-fd (builtins_modules.rs to_fdlist): reject fd < 0
   before FD_SET. Two messages kept CPython-byte-exact: negative ->
   "file descriptor cannot be a negative integer (N)", big ->
   "filedescriptor out of range in select()". Corpus case s050 added
   (tests/corpus/stdlib/s050_select_fd_validation.py + expected/).
3. PyFloat_AsDouble NULL -> NaN + SystemError (exports.rs).
4. PyUnicode_AsUTF8AndSize NULL -> NULL + size_out=-1 + SystemError.
5. PyUnicode_FromStringAndSize n<0 -> strlen path via CStr (was `as
   usize` wrap -> giant len OOB read).
6. PyMutex_Lock self-deadlock (exports_method_mem.rs): registry map now
   HashMap<usize, Arc<PyMutexState>>; one guard acquisition installs +
   clones the Arc, then the parking loop touches ONLY the Arc'd state
   (atomic swap + own condvar, wait_timeout 1ms). No guard held across
   the loop. New contention gate: pymutex_contended_lock_across_threads
   (8 threads x 25 rounds) in ce_s1_1006_units.
7. Capture-point unwind leak: crates/ap-run/src/capture_guard.rs —
   CapturePointGuard (aot seam) + CaptureAndMirrorGuard (jit_hook seam,
   clears CAPTURE_POINT + 02.09b census mirror on Drop). Wired after
   set_capture_point in aot_runtime.rs:151 and jit_hook.rs:1300. Unit
   tests incl. catch_unwind path (guard_clears_on_unwind).

## Bonus: ap-aot-crt alignment-proof manifest walk

register_manifest ported to hybrid crate's word-by-word read_unaligned;
the from_raw_parts row cast needed 8-byte alignment cranelift-object
align-1 symbols don't guarantee (hybrid measured ...f address).

## Mechanical unblock (pre-existing dcc53ba WIP breakage)

ap-conform lib.rs signal-kill summary built after exp/act moved into the
struct — reordered into a local first. Was a hard compile error blocking
every ap-conform gate.

## GOTCHAS hit

- unsafe ratchet --diff greps the word 'unsafe' in ADDED lines INCLUDING
  comments — a comment saying "no unsafe" trips it. Reword comments.
- commit-msg hook requires the [unsafe-ok: reason] tag ON ONE LINE.
- The audit said plain ap-aot-crt used from_raw_parts; actually only the
  row-array cast did (count word was already read_unaligned).
- ic_invalidation + hybrid/wasm gates need RELEASE binaries in
  target-0304c (antipythony, ap-host, ap-run-probe); they spawn them by
  path and fail NotFound on a fresh worktree. Build first:
  cargo build --release -p ap-cli --bin antipythony
  cargo build -p ap-cli -p ap-host -p ap-aot-crt -p ap-aot-crt-hybrid
  cargo build -p ap-run --bin ap-run-probe --release
- tier_seam_differential preflight needs >2GB FREE pages (vm_stat "Pages
  free" x 16KB); REFUSES (not fails) below that. Sibling release lanes
  keep the machine under the bar for most of the day.
- Machine policy: sibling sessions (leaf-classx-tb, leaf-plan10-caps)
  ran release cargo lanes for most of the session; queued behind them.

## Gate results (this branch)

GREEN: ap-ce 43/43 tests (9 orig + 4 new), ap-run --tests 22 suites ok /
1 refused (tier_seam preflight only), ap-cli all 9 suites (incl.
stdlib_modules 48/48, osr_gate 3/3, tier_mode 2/2, hybrid 7/7, ast_
getattr_fence 2/2 with release probe), ap-conform stdlib slice 50/50
ref + 50/50 impl, capture_guard 2/2, ap-aot-crt + hybrid green,
codegen-native 16/16, gc/rootscan 6/6, ic_invalidation 9/9.
unsafe --clippy ratchet: 0 undocumented (baseline 0).
unsafe --diff: clean except aot-crt read_unaligned + test FFI calls
(genuine, SAFETY-commented; ALLOW_UNSAFE=1 rc=0; ALLOW_UNSAFE_COMMIT=1 +
one-line [unsafe-ok:] tag for the commit).

PRE-EXISTING (NOT this wave): xtask pins::check_flags_pin_drift_for_
current_host fails — dcc53ba's H10 change (match hash against EVERY pin
file) updated check() but left its unit test asserting the OLD shape
(got=sha256_hex). Owner session owes test update.

## Left for owners

- 92 NEEDS-PROOF obligations from the audit (worker-serialization proof,
  ap-gc PENDING_MAP re-key, ic_len byte-vs-cell-count, ob_refcnt
  non-atomic) — none addressed here; this wave was the 7 UNSOUND only.
- tier_seam_differential needs a quiet window (free pages > 2GB) to run.

## WAVE 2 (2026-11-28 later): compiler-proven Send/Sync (commit ed8564e + 3d08819)

All audit weak-types fixed where the fix costs no hot-path performance:
- PyList.allocated Cell -> AtomicUsize; ob_refcnt isize -> AtomicIsize
  (data-race item); SharedDoc/WeakDoc/LxDoc Arc<RefCell> -> Arc<Mutex>
  (the DOCS-Mutex claim was false for all 37 borrow sites);
  ThreadEntry/EntryArc RefCell -> Mutex; CellSlotHandle RefCell -> Mutex
  (17 sites); active_gen_sink inner RefCell -> Mutex.
- 23 staged unsafe impl Send/Sync markers DELETED (15 ap-obj, 8 lxml/
  threading/cell_slot) — all those types are now auto-trait, compiler-
  proven. ap-obj/markers.rs is a documentation ledger.
- h_osr_load: release-mode bounds guard (was debug_assert-only).
- ExecCtx.ic_len: byte->cell normalization at AoT setup (32x-lax guard).
- PyBytes_FromStringAndSize n<0: strlen parity.
- NOT converted (documented): Frame.locals/line Cells (hot path, ~15ns/
  access tax), ap-gc dormant feeds, static mut Py_Version (FFI keep).

## MERGE PROCEDURE (main is intentionally unmoved at f11795d)

`git merge --ff-only fixwave-unsafe-soundness` in ~/git/antipythony
REFUSES: sibling sessions hold ~1150 staged diff lines on 7 files the
branch also touches (interp.rs 549, builtins_modules.rs 354, builtins.rs
100, classes.rs 83, bytecode_interp.rs 44, frame.rs 17, lib.rs 3).
Once those sessions commit their work:
  cd ~/git/antipythony
  git merge --ff-only fixwave-unsafe-soundness
(Still a fast-forward — the branch is strictly ahead of f11795d. If the
siblings' commits land first, a regular merge resolves the 7-file overlap;
expect conflicts near interp.rs 3.6-4.2k and 10.6-11k regions.)
