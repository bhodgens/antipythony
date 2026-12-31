import time

N = 100_000
ks = list(range(N))

def loop_list():
    s = 0
    for k in ks:
        s += 1
    return s

def loop_range():
    s = 0
    for k in range(N):
        s += 1
    return s

def once(fn):
    fn()
    runs = []
    for _ in range(5):
        t0 = time.perf_counter()
        c = fn()
        t1 = time.perf_counter()
        runs.append(t1 - t0)
    return sorted(runs)[2], c

ml, cl = once(loop_list)
mr, cr = once(loop_range)
print("LIST_LOOP_MED %.9f check %d" % (ml, cl))
print("RANGE_LOOP_MED %.9f check %d" % (mr, cr))
