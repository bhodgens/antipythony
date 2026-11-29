# G2 driver — PyMutex contention / self-deadlock.
#
# RED (pre-fix): the second row HANGS. PyMutex_Lock on the contended mutex
# self-deadlocks inside the registry guard (exports_method_mem.rs), so main's
# Unlock can never run and the join never returns -> the whole process must be
# killed (run under `timeout 20`; rc 124).
# GREEN (post-fix): the handoff completes and 4 threads x 5000 pure-C
# lock/unlock iterations finish far inside the 5s budget.
#
# Every row is flushed so a RED run still shows the rows it reached.
import os
import sys
import threading
import time

import g2_mutex_stress as m


def say(*row):
    print(*row, flush=True)
    if os.environ.get("G2_TRACE"):
        # The runtime's stdout is block-buffered until exit, so a RED (hung)
        # run loses every row. G2_TRACE=1 mirrors them to the unbuffered
        # stderr stream so the RED run still shows how far it got.
        print(*row, file=sys.stderr, flush=True)


# 1. uncontended lock/unlock (worked pre-fix — the control row)
m.lock()
say("locked:", bool(m.is_locked()))
m.unlock()
say("after unlock:", bool(m.is_locked()))

# 2. contended handoff: main holds, worker blocks in PyMutex_Lock,
#    main unlocks -> worker must acquire.
m.lock()
done = []


def b():
    m.lock()
    done.append(1)
    m.unlock()


t = threading.Thread(target=b)
t.start()
time.sleep(0.2)  # let the worker reach PyMutex_Lock
m.unlock()
t.join(timeout=10)
say("contended handoff:", "ACQUIRED" if done else "TIMEOUT")

# 3. stress: 4 threads x 5000 lock/unlock iterations must terminate.
errs = []


def w():
    try:
        m.stress(5000)
    except BaseException as e:  # noqa: BLE001 — the RED shape is the point
        errs.append(type(e).__name__)


t0 = time.monotonic()
ts = [threading.Thread(target=w) for _ in range(4)]
for t in ts:
    t.start()
for t in ts:
    t.join(timeout=30)
elapsed = time.monotonic() - t0
say("stress errors:", errs)
say("stress finished:", not any(t.is_alive() for t in ts))
say("stress under 5s:", elapsed < 5.0)
say("final is_locked:", bool(m.is_locked()))
sys.stdout.flush()
