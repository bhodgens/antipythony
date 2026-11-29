# G5 driver — 4 threads sharing ONE C dict handle.
#
# RED (pre-fix): the payload was a RefCell, so overlapping PyDict_SetItemString
# calls from two threads aborted the process:
#   thread '<unnamed>' panicked at crates/ap-ce/src/state.rs: ...
#   already borrowed: BorrowMutError
#   fatal runtime error: failed to initiate panic ... (rc 134)
# GREEN (post-fix): every worker completes with no exception, the dict holds
# the written key, and the emulated refcount is still sane.
#
# Differential: this driver also runs on CPython 3.14 (there the GIL
# serializes the calls), so expected/g5_sharedhandle_cpython314_stdout.txt is
# the byte-exact oracle.
import sys
import threading

import g5_sharedhandle as m


def say(*row):
    print(*row, flush=True)


d = m.mk()
say("dict type:", type(d).__name__)

errs = []
done = []


def writer():
    try:
        m.hammer(20000)
        done.append("w")
    except BaseException as e:  # noqa: BLE001 — the RED shape is the point
        errs.append(type(e).__name__)


def refbumper():
    try:
        m.incref_hammer(200000)
        done.append("r")
    except BaseException as e:  # noqa: BLE001
        errs.append(type(e).__name__)


ts = [threading.Thread(target=writer) for _ in range(4)] + [
    threading.Thread(target=refbumper) for _ in range(2)
]
for t in ts:
    t.start()
for t in ts:
    t.join(timeout=60)
say("workers done:", len(done), "of", len(ts))
say("errors:", errs)
say("dict size:", len(d))
say("dict k is int:", isinstance(d.get("k"), int))
say("refcnt positive:", m.shared_refcnt() > 0)
sys.stdout.flush()
