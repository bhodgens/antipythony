# REPRO #148 (H4) — NOT RUN (source-only fix wave)
# steal_half_from held the victim queue mutex while locking its own queue
# (victim-then-self). Two workers whose queues each hold >=2 unstarted tasks
# and both go empty simultaneously: A locks qB then qA, B locks qA then qB —
# classic AB/BA wedge of the whole pool (all tasks stop making progress; the
# main thread's join never returns).
#
# Trigger shape: start more threads than APX_GOMAXPROCS in a burst so
# round-robin birth places >=2 unstarted tasks on >=2 queues, and make each
# thread's body short so workers drain to empty and enter the steal loop at
# nearly the same instant. Repeat until the two-steal interleaving lands.
import threading, os
os.environ.setdefault("APX_GOMAXPROCS", "2")

N = 200
def body():
    x = sum(range(50))  # trivial, finishes fast -> worker hits steal loop

for r in range(30):  # rounds; the race window is narrow pre-fix
    ts = [threading.Thread(target=body) for _ in range(N)]
    for t in ts: t.start()
    for t in ts: t.join(timeout=10)
    alive = [t for t in ts if t.is_alive()]
    if alive:
        print(f"ROUND {r}: POOL WEDGED, {len(alive)} threads never ran", flush=True)
        raise SystemExit(1)
print("no wedge observed")
# Pre-fix expectation (at bdd2b191): intermittent hang — join(timeout) fires
# with threads stuck Unstarted because both pool workers are deadlocked in
# steal_half_from. Post-fix: one lock at a time (split_off under victim lock,
# push under self lock), never both held.
