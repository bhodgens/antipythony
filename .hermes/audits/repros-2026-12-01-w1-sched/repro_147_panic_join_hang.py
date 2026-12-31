# REPRO #147 (H3) — NOT RUN (source-only fix wave; requires a rebuilt binary)
# Thread.join() hangs forever when the task fiber body panics at the Rust
# level: run_slice's Err(_panic) arm called finalize_done, which flipped
# task.state to Done and notified the CV, but never flipped the registry
# done ATOM (threading.rs mark_done) — the join predicate. The parked joiner
# wakes, re-reads flag == false, and re-parks forever.
#
# A pure-Python `raise` does NOT trigger this (it goes through Flow::Raise ->
# invoke_excepthook -> the body returns normally and marks itself done). The
# panic must escape from Rust code inside the fiber body. On this tree the
# reachable seams are any `.unwrap()`/index panic inside call_value_pub /
# invoke_excepthook / the pre-target timer wait. The deterministic form needs
# a test hook; the shape to drive once such a hook (or a known panicking
# builtin, e.g. the historic h_call arity panic class) exists is:
import threading, sys

def body():
    # force a Rust-side panic path; placeholder for the injected panic hook
    # e.g. APX_TEST_PANIC_IN_BODY=1 makes worker_bootstrap panic after entry.
    raise SystemExit  # never reached if panic injection is active

t = threading.Thread(target=body)
t.start()
t.join(timeout=5)   # pre-fix: hangs past timeout ONLY if timeout given; the
                    # no-timeout join used by wait_for_non_daemons blocks the
                    # process exit forever. With timeout=None this wedges.
print("JOINED", not t.is_alive(), file=sys.stderr)
assert not t.is_alive()
# Expect post-fix: join returns (done atom flipped by mark_done_pub inside
# finalize_done; idempotent with the body's own mark_done on the normal path).
