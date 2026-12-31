# REPRO L1/L5/L8 — NOT RUN (source-only fix wave; these are latent/low)
#
# L1 (is_pool_worker global-vs-thread-local):
#   Pre-fix, scheduler.rs:117 returned POOL.get().is_some() — true on EVERY
#   OS thread once the pool booted. threading.rs:982 gates the end-of-body
#   census uninstall on !is_pool_worker(), so a NON-pool caller running a
#   task body directly (legacy direct-call path) had its
#   gcsupport::uninstall_worker_thread() skipped -> its census registration
#   row leaks on that thread forever.
#   Repro: on a thread spawned OUTSIDE the pool (legacy path), run a body,
#   then assert the gcsupport census for that os-tid is gone.
#   Fix: thread_local IS_POOL_WORKER set in worker_main (covers permanent
#   and temp workers); is_pool_worker() reads the TLS.
#
# L5 (unchecked <<20 in worker_stack_bytes):
#   APX_WORKER_STACK_MB=1099511627776 (2^40) -> mb.max(4) << 20 overflows:
#   debug panic at pool init, release wraps to a small (or zero) stack ->
#   workers SIGBUS almost immediately. Repro: APX_WORKER_STACK_MB=18014398509481984
#   (2^54) python -c "import threading; threading.Thread(target=lambda:1).start().join()".
#   Fix: saturating_mul(1<<20) -> usize::MAX, which thread::Builder
#   .stack_size rejects with a loud Err (the pool spawn expect names it)
#   instead of silently wrapping.
#
# L8 (drain_into lock inversion, dead code):
#   No caller existed, so no runtime repro; a unit test would need
#   RunQueue::drain_into exposed. The fn was deleted with a comment
#   preserving the required one-lock-at-a-time shape.
