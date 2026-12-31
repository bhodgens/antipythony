# REPRO #152 (M4) — NOT RUN (source-only fix wave)
# Compensation-lane overshoot: TEMP_WORKERS was incremented asynchronously
# inside worker_main AFTER spawn, while ParkGuard::new read the stale count
# to decide how many temps to spawn. K concurrent parked workers all saw
# cur=0, all computed want=min(cap, pending), all spawned indices 0..want —
# duplicate ap-temp-{i} thread names and up to K*cap temp workers,
# defeating APX_COMP_CAP.
#
# Trigger: P pool workers all parked in a barrier/event rendezvous with
# parties > P (the T113 shape), plus queued unstarted tasks so several
# ParkGuard::new() calls fire the compensation branch simultaneously.
import threading, os, subprocess
os.environ.setdefault("APX_GOMAXPROCS", "2")
os.environ.setdefault("APX_COMP_CAP", "8")

BARRIER = threading.Barrier(6)  # parties > P: forces the compensation lane
def body():
    try:
        BARRIER.wait(timeout=30)
    except threading.BrokenBarrierError:
        pass

ts = [threading.Thread(target=body) for _ in range(24)]
for t in ts: t.start()
for t in ts: t.join(timeout=60)

# Observation channel: APX_SCHED_TRACE=1 prints "temp worker up qN" lines and
# thread names ap-temp-{i}; count DISTINCT ap-temp names in a live pid's
# thread list (or count trace lines before any idle-exit). Pre-fix on
# bdd2b191: > APX_COMP_CAP (8) concurrent temp workers and repeated
# "temp worker up" bursts with duplicate indices. Post-fix: CAS reservation
# in ParkGuard::new claims disjoint ranges; cap is a hard ceiling; spawn
# failures roll the reservation back (fetch_sub of the unspawned tail).
print("done — check [SCHED] trace for temp count > APX_COMP_CAP")
