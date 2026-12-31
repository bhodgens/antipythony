# gh #591 abc-band linux futex wedge — code-level bisect report

## VERDICT ON THE NARROWED WINDOW (8e578591 good / 49528345 bad): UNSOUND

The window "introduced between 8e578591 and 49528345" does NOT hold. Linux CI
never executed the abc band at either commit:

- `cargo test --workspace` runs test binaries in crate-alphabetical order:
  ap-cli (ast_getattr_fence, build_ext_gate, ...) comes BEFORE ap-run (where
  abc_coroutine_hook_differential lives).
- build_ext_gate FAILED -Werror (`PyImport_Import(const char*)` vs the
  CPython 3.14.7 header's `PyObject*`) on EVERY linux rust job until
  6876faac (2026-12-23 10:07 PT, "fix(tests) ci: cast PyImport_Import arg").
- Verified from job logs:
  - run 51368211248 @ 8e578591: rust job ran only 26 suites, died at
    build_ext_gate ("CPython-arm cc failed ... incompatible pointer type").
    abc band NEVER ran. Not evidence of health.
  - run 51374744989 @ 49528345: identical failure mode, 26 suites, no abc.
    The "pytest-linux fails with NO test failures = hang" reading is also
    wrong: its ubuntu pytest job actually completed with
    "1 failed, 2603 passed ... in 3004s" — the single failure is
    tests/t10_threading.py::test_scaling_gate_3x_on_4cores_antipythony
    (release timing gate, 0.74x < 1.0x floor), NOT a hang and NOT the abc band.
  - First linux CI execution of the abc band is >= 6876faac, i.e. after
    5d891f9c (#578), 3916db23 (#569), b211a273 all landed. Every linux
    observation of the wedge therefore postdates ALL suspect commits.
  - run 51497179530 @ a5a5b1b1 (first full abc execution found): suite
    "12 passed; 3 failed ... finished in 728.30s" — the three fence-killed
    tests are exactly abc_class_identity_and_slot_posture /
    abc_isinstance_matrix / abc_issubclass_matrix, each >60s then 240s-fenced.

No linux CI bisect signal for the abc band exists at all. The bisect must be
done by running the suite on a linux box per commit (as the issue already
notes), not from CI history.

## 49528345 (#617) MECHANISM REVIEW — cannot produce a futex wedge

Every edit in 49528345 is value-layer, single-threaded, and lock-short:

- classes.rs `instantiate`: adds attrs.set("__ap_set__", ...) — Mutex<Gc<PyDict>>
  lock, statement-scoped, released immediately. No nesting.
- New readers (is_tuple/set/list_derived_instance, set_backing,
  container_derived_repr_items) each take ONE lock at a time
  (type_ref RwLock read, released via statement temporaries BEFORE
  mro.lock(); the two-mutex sequencing discipline is explicitly applied —
  the same ABC-TOP note pattern).
- interp.rs: new BuiltinFn markers (__tuple__new__/__list__new__ minted in
  attr_get metaclass-scan + subject-MRO arms) and their dispatch arm in
  call_marker: attrs lock set/clone only, no guard held across a re-entering
  call.
- unpack path (assign_comp_target): is_tuple_derived_instance ->
  tuple_backing_or_new (attrs lock, drop, attrs lock) — no lock overlap.
- The new gh617 pin suite (ap-cli/tests/gh617_tuple_unpack_differential.rs)
  exercises exactly these shapes through ap-run-eval; it is not in the abc
  surface (no asyncio import in the pin).
- Critically: the abc probes' wedge shows wchan=futex_do_wait with ~0.5s CPU
  — a futex PARK, i.e. a std Mutex/RwLock/Condvar or a parking syscall.
  Nothing in 49528345 introduces a new wait primitive. The only futex-park
  surfaces in the runtime remain: PyDict state Mutex (with the #172/#175
  bounded-spin + abstain/replay protocol), PyObject attrs Mutex, TypeRef
  mro Mutex, type_ref RwLock, PRIMS/JOIN_CV, and ap-ce PayloadSlot RwLock —
  none of which 49528345 changes in hold-across-call shape.

## RANKED SUSPECTS (mechanism-based, since CI cannot rank)

1. 5d891f9c (#578 module-level bytecode entry) — most likely, but NOT via a
   lock. The plausible wedge is a STARTUP-PATH CHANGE that shifts WHERE the
   first GC auto-collect lands relative to the scheduler pool's worker
   spawn (`scheduler::pool()` spawns P worker threads via OnceLock
   get_or_init at first submit_task/pool()). The module lane changes
   allocation volume/timing at startup (comprehensions inlined into the
   module frame, new ClearFast/ExecTree machinery, BC_CACHE thread-local),
   which can pull the first threshold collect (7000 objects) into the
   window where worker_main threads are being spawned and
   gcsupport::install_worker_thread registers them via
   worker_regs().lock() + mpsc. A collect that drains worker registrations
   (drain_worker_registrations under worker_regs Mutex) while a worker is
   mid-spawn (inside install_worker_thread's worker_regs().lock()) is a
   lock-vs-queue interaction that is timing-dependent and plausibly
   linux-scheduling sensitive. Weakness: no concrete lost-wakeup site found
   by reading; needs the linux gdb capture the issue already prescribes.
   Note b4fc6bbb already fixed one 5d891f9c-shaped linux-only breakage
   (lowerer state leak), and f5f9d0fd fixed another (gc liveness) — both
   were linux-CI-visible first. 5d891f9c has form.

2. f5f9d0fd (#623 ClearFast) — sets locals[slot] = None for hidden slots.
   Pure Vec write, no locks. Cannot park. Only relevant as evidence of the
   module-lane gc surface (its own commit message names gc013/gc020 CI reds
   on ubuntu, i.e. this lane keeps producing linux-first gc interactions).

3. 3916db23 / b211a273 (#569 faces) — new user_hash_pub/user_compare paths
   call special_lookup (type_ref read + mro lock, sequenced) and call_value
   (enter/exit_call). All single-threaded shapes on the main thread at
   startup; no new wait. The __set_name__ hook seam (run_set_name_hooks_pub)
   fires during enum construction inside the _collections_abc import —
   worth a linux stack capture check only after 5d891f9c is excluded.

4. 49528345 (#617) — cleared: value-layer only, no wait primitives, no
   hold-across-reentry introduced; its pin suite doesn't touch asyncio.

## WHAT WOULD CONFIRM (minimal patches — NOT committed)

A. Kill-switch A/B on linux (cheapest, zero code risk):
   APX_NO_MODULE_BC=1 cargo test -p ap-run --test abc_coroutine_hook_differential
   If the trio passes with the module lane off, the wedge is 5d891f9c's
   surface, and the bisect refines to 5d891f9c..f5f9d0fd (b4fc6bbb/f5f9d0fd).

B. If A still wedges: run the probe under strace -f -e trace=futex and gdb
   `thread apply all bt` per the issue recipe; park site will name the
   mutex. Diff sketch for the suspected init-window interaction (only if
   the capture shows collect-vs-worker-spawn):

   ```diff
   --- a/crates/ap-run/src/interp.rs
   +++ b/crates/ap-run/src/interp.rs
   @@ run_module, after gcsupport::install(&interp)
   -    crate::gcsupport::install(&interp);
   +    crate::gcsupport::install(&interp);
   +    // gh #591: pre-warm the scheduler pool BEFORE the module body can
   +    // trigger the first auto-collect, so worker registration (worker_regs
   +    // Mutex) can never interleave with a collect's bridge-drain on linux.
   +    #[cfg(target_os = "linux")]
   +    crate::scheduler::worker_count();
   ```

   If instead the capture shows a PayloadSlot RwLock read_contended (the
   gh #474/#572 family), the confirming patch is a one-line gate at the
   named borrow site mirroring 03ab2db2 (route through module_payload_any /
   is_non_ce_layout_block before payload.borrow()).

## Files produced

- /Volumes/tmp/apwt/gh591-bisect — fresh worktree off origin/main (f5f9d0fd),
  read-only use, nothing modified or committed.
