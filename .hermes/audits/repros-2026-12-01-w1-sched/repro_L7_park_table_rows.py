# REPRO L7 (dead park-table rows) — NOT RUN (source-only fix wave)
# Pre-fix, park_unregister() removed the (task_id, seq) record but left the
# key mapped to an EMPTY Vec forever, and ParkKey::Join rows were registered
# per join but never drained (join uses the JOIN_CV path, not park_drain).
# Every unique (addr, serial) / recycled flag address therefore leaked one
# permanently-dead row: PARK_TABLE grows monotonically with the number of
# distinct prims/joins in the process lifetime.
#
# Observation: run a long loop creating and joining short-lived threads (or
# Lock acquire/release churn) with APX_SCHED_TRACE and watch the park_table
# HashMap size via a debug counter, or RSS growth in scheduler tables
# (memperf class M1). Post-fix (this wave): park_unregister removes the row
# once it empties, and Task.park_seq (never read) + the unused
# ParkKey::TimerCancel/DaemonDrain variants were deleted.
#
# NOTE residual: a Join-keyed record from a joiner that dies mid-wait (panic
# unwind through join_wait_flag without unregister) can still leave a
# one-entry row — the row only self-cleans when the LAST record unregisters.
# Bounded by live parkers; no longer grows with recycled addresses.
import threading
for i in range(20000):
    t = threading.Thread(target=lambda: None)
    t.start(); t.join()
print("done — check PARK_TABLE map size stays ~0")
