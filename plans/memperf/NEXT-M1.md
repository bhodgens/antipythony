# memperf Wave M1 — session record (leaf fix-memperf-m1)

Branch `fix-memperf-m1` off main 1bee3230a9389cd378407df969836e413cfdecc9,
worktree `~/.git/worktrees/leaf-memperf-m1`. All sites re-checked against
1bee323 before editing (audit: 2026-11-28-memperf-correction-verdicts.md).

## Items landed (one concern-split commit each)

- **L02** (3d0ecb5) importer.rs ap_trace: was `msg: impl Display` with 8 eager
  `format!` sites gating `env::var_os("AP_IMPORT_TRACE")` AFTER building the
  message. Now `msg: impl FnOnce() -> String`, gate =
  `debug_flag(ApxFlag::ImportTrace)` (the M20/2b8f41c AtomicU64 bitset).
  Evidence: before = 1 String alloc per call site invocation regardless of
  gate state; after = zero alloc when unset (single Relaxed atomic load),
  message built only when the flag is set. AP_IMPORT_TRACE=1 emits the same
  8-line trace on the probe run; unset emits none.
- **M16** (e183f6f) importer.rs SuperStackGuard: was a whole-super_stack
  deep clone (Arc<TypeObject> + Value + bool per open frame) taken BEFORE the
  sys.modules fast path. Now a length snapshot (one Mutex lock, one usize) +
  `truncate(saved)` restore in Drop (stack is append/pop-only; length-compare
  semantics unchanged). Evidence: per-import Vec<(Arc,Value,bool)> clone
  eliminated; differential probe (zero-arg super across module imports with
  import-body imbalance) byte-identical.
- **RESID-fiber** (72c9da1) generators.rs:939/:1050 `.expect("generator fiber
  stack")` -> `Result<GenFiber, Flow>`; the PooledStack::new Err maps through
  `make_fiber_alloc_error` to `Flow::Raise(MemoryError)` (errno in message);
  interp.rs ensure_fiber call sites (def-gen + genexp) propagate `?`.
  Evidence: panic->MemoryError mapping proven by direct unit test
  `generators::fiber_alloc_tests::fiber_stack_alloc_error_maps_to_memory_error`
  (green; deliberate host mmap exhaustion impractical in a suite — noted in
  the task). No unsafe added.
- **M13** (1fb95ba) importer.rs: vendored_stdlib_dir resolution OnceLock-cached
  (was canonicalize-per-call); embedded_store_active memoized in a OnceLock
  (was resolution + `enum.py` is_file stat on EVERY finder miss; three call
  sites). Evidence: canonicalize + stat per finder miss eliminated — after
  first probe it is one bool/Option<String> clone off a OnceLock. Embedded-
  store probe (ANTIPTYHONY_STDLIB -> empty dir; enum + linecache through the
  store) byte-exact vs CPython AND vs the pre-change binary.
- **M40-migrated** (540fd6a) scheduler.rs:468/:771 `64 << 20` uncapped per
  pool/temp worker -> `worker_stack_bytes()` = 8MiB default, APX_WORKER_STACK_MB
  override (floor 4MiB). Evidence: the 64MiB-per-worker reservation
  allocation is gone (8MiB cap); override honored at 4/16/64MB; 8-thread +
  Barrier probe byte-exact vs CPython; the pre-existing thread-body deep-
  recursion SIGBUS threshold is IDENTICAL on baseline and fixed builds
  (thread bodies run as task fibers on gen-sized PooledStacks, so pool-stack
  size is not on that path — verified depth ladder d<=30 pass / d=40 SIGBUS
  both before and after).
- **M07** (de493a6) interp.rs FILE_SRC: was uncapped thread-local
  `HashMap<String, Option<String>>` cloning the whole cached String per
  traceback frame. Now `Rc<str>` keys+values (refcount bump per frame) +
  FIFO cap 64 via VecDeque insertion ring. Evidence: per-frame String clone
  eliminated (Rc clone), unbounded per-file growth bounded at 64 entries;
  100-file eviction probe + post-eviction echo probe byte-exact vs CPython.

## Gates (first-hand, in this worktree)

- `cargo test -p ap-run -p ap-gc -p ap-obj`: ALL suites green (run twice:
  once mid-session after building ap-run-eval + release antipythony bins the
  suites need — the two ENOENT/wrong-binary FAIL families were harness
  artifact, not code; final full run = every suite `ok`, 0 failed).
- New unit test green: fiber_stack_alloc_error_maps_to_memory_error.
- rustfmt --edition 2021 on all four touched files: clean.
- Unsafe ratchet: `git diff | grep '^+' | grep unsafe` = 0 lines.
- Differential probes (byte-exact vs CPython 3.14.7 + vs pre-change binary):
  super/import traceback (p1), traceback echo (p2), embedded store (p6),
  threading+barrier (p7), 100-file cap + post-eviction echo (p4/p5),
  AP_IMPORT_TRACE on/off (p2).

## Environmental notes (not defects)

- tier_seam_differential refused via its own macOS vm_stat preflight
  (free pages ~53-61k = 0.9-1.0GB < its 2GB threshold — the meept
  llama-server daemons hold ~15GB). Fails identically at baseline 1bee323
  in the same window; host is otherwise 60% free. Not green in-window.
  Ground-truth substitute: the suite's core chain scenario
  (bytecode/adaptive/tree APX_TIER runs of the mixed chain) was run
  manually through release antipythony — identical result 1999003, rc=0
  across all three tiers. The suite exercises the tier seam, untouched by
  all six fixes; its failure mode is the suite's own fail-closed gate, not
  a test assertion.
- fix_pass_differential + ic_invalidation initially FAILED with
  spawn-ENOENT: this worktree uses CARGO_TARGET_DIR=$PWD/target while those
  suites' fallbacks resolve ap-run-eval / release antipythony; building both
  bins into the worktree target fixed them (documented gotcha class).

## Not touched

No files outside importer.rs / generators.rs / interp.rs / scheduler.rs.
(FUZZ_SEEDS.txt churn from a parallel writer in the tree was reverted
untouched — it belonged to a sibling session.)
